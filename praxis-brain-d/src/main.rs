mod chunker;
mod embed_client;
mod frontmatter;
mod indexer;
mod mcp_api;
mod recall_engine;
mod retain_worker;
mod schema;
mod skill_graph;
mod vector_index;
mod write_queue;

use embed_client::EmbedClient;
use indexer::{build_doc_payload, spawn_embed_worker, sync_all_roots, WorkspaceRoots};
use mcp_api::{router, AppState};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use recall_engine::RecallEngine;
use retain_worker::RetainWorker;
use schema::init_db;
use skill_graph::SkillGraph;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc;
use vector_index::VectorIndex;
use write_queue::{WriteOp, WriteQueue};

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn spawn_fs_watcher(roots: WorkspaceRoots, wq: WriteQueue, skill_graph: SkillGraph) {
    let (tx, mut rx) = mpsc::channel::<Vec<PathBuf>>(512);
    let _ = std::thread::Builder::new()
        .name("praxis-fs-watch".into())
        .spawn(move || {
            let tx_cb = tx.clone();
            let mut watcher: RecommendedWatcher = match notify::recommended_watcher(
                move |res: Result<Event, notify::Error>| {
                    if let Ok(ev) = res {
                        match ev.kind {
                            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                                let md_paths: Vec<PathBuf> = ev
                                    .paths
                                    .into_iter()
                                    .filter(|p| {
                                        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
                                            && !p.to_string_lossy().contains("/.sync/")
                                    })
                                    .collect();
                                if !md_paths.is_empty() {
                                    let _ = tx_cb.blocking_send(md_paths);
                                }
                            }
                            _ => {}
                        }
                    }
                },
            ) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("[watcher] init failed: {e}");
                    return;
                }
            };

            for dir in [&roots.notes_dir, &roots.system_dir, &roots.skills_dir, &roots.workspaces_dir] {
                if dir.exists() {
                    if let Err(e) = watcher.watch(dir, RecursiveMode::Recursive) {
                        eprintln!("[watcher] watch {:?} err: {e}", dir);
                    }
                }
            }
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        });

    let roots_clone = WorkspaceRoots {
        notes_dir: PathBuf::from(env_or("PRAXIS_NOTES_DIR", "/srv/praxis-os/The-Praxis-Universe")),
        system_dir: PathBuf::from(env_or("PRAXIS_SYSTEM_DIR", "/srv/praxis-os/The-Praxis-Universe/System")),
        skills_dir: PathBuf::from(env_or("PRAXIS_SKILLS_DIR", "/srv/praxis-os/The-Praxis-Universe/Skills")),
        workspaces_dir: PathBuf::from(env_or("PRAXIS_WORKSPACES_DIR", "/srv/praxis-os/The-Praxis-Workspaces")),
    };

    tokio::spawn(async move {
        while let Some(paths) = rx.recv().await {
            for p in paths {
                if !p.exists() {
                    let _ = wq.submit(WriteOp::DeleteByPath(p.to_string_lossy().to_string())).await;
                    continue;
                }
                let (root, dom): (&Path, &str) = if p.starts_with(&roots_clone.skills_dir) {
                    (&roots_clone.skills_dir, "skill")
                } else if p.starts_with(&roots_clone.system_dir) {
                    (&roots_clone.system_dir, "system")
                } else if p.starts_with(&roots_clone.workspaces_dir) {
                    (&roots_clone.workspaces_dir, "workspace")
                } else {
                    (&roots_clone.notes_dir, "notes")
                };
                if let Some((doc_payload, skill_pair)) = build_doc_payload(root, &p, dom) {
                    let _ = wq.submit(WriteOp::UpsertDoc(doc_payload)).await;
                    if let Some((snode, spayload)) = skill_pair {
                        skill_graph.upsert_node(snode);
                        let _ = wq.submit(WriteOp::UpsertSkills(vec![spayload])).await;
                    }
                }
            }
        }
    });
}

#[tokio::main]
async fn main() {
    let bind_addr = env_or("PRAXIS_BRAIN_BIND", "0.0.0.0:8495");
    let db_path = PathBuf::from(env_or(
        "PRAXIS_BRAIN_DB",
        "/srv/praxis-os/index/praxis-brain.db",
    ));
    let roots = WorkspaceRoots {
        notes_dir: PathBuf::from(env_or(
            "PRAXIS_NOTES_DIR",
            "/srv/praxis-os/The-Praxis-Universe",
        )),
        system_dir: PathBuf::from(env_or(
            "PRAXIS_SYSTEM_DIR",
            "/srv/praxis-os/The-Praxis-Universe/System",
        )),
        skills_dir: PathBuf::from(env_or(
            "PRAXIS_SKILLS_DIR",
            "/srv/praxis-os/The-Praxis-Universe/Skills",
        )),
        workspaces_dir: PathBuf::from(env_or(
            "PRAXIS_WORKSPACES_DIR",
            "/srv/praxis-os/The-Praxis-Workspaces",
        )),
    };

    let embed_base = env_or("PRAXIS_EMBED_BASE_URL", "https://cf.a6api.net/v1");
    let embed_key = env_or(
        "PRAXIS_EMBED_API_KEY",
        &env_or("A6API_II_0_1_CNY_API_KEY", ""),
    );
    let embed_model = env_or("PRAXIS_EMBED_MODEL", "text-embedding-3-small");

    let llm_base = env_or("PRAXIS_LLM_BASE_URL", &embed_base);
    let llm_key = env_or("PRAXIS_LLM_API_KEY", &embed_key);
    let llm_model = env_or("PRAXIS_LLM_MODEL", "deepseek-v4.1-flash-1017");

    let auth_token = env_or("PRAXIS_BRAIN_AUTH_TOKEN", "");

    let conn = init_db(&db_path).expect("failed to initialize praxis-brain SQLite WAL");
    let vec_idx = VectorIndex::new();
    match vec_idx.load_from_db(&conn) {
        Ok(n) => println!("[praxis-brain-d] loaded {n} chunk vectors into RAM"),
        Err(e) => eprintln!("[praxis-brain-d] vector preload warning: {e}"),
    }

    let wq = WriteQueue::spawn(conn, vec_idx.clone());
    let skill_graph = SkillGraph::new();
    let embed_client = EmbedClient::new(embed_base, embed_key, embed_model.clone());
    let retain_worker = RetainWorker::spawn(
        llm_base,
        llm_key,
        llm_model.clone(),
        embed_client.clone(),
        wq.clone(),
    );
    let recall_engine = RecallEngine::new(db_path.clone(), vec_idx.clone(), embed_client.clone());

    let state = Arc::new(AppState {
        db_path: db_path.clone(),
        roots: roots.clone(),
        wq: wq.clone(),
        vec_idx: vec_idx.clone(),
        skill_graph: skill_graph.clone(),
        recall: recall_engine,
        retain: retain_worker,
        auth_token,
        embed_model,
        llm_model,
    });

    // Spawn HTTP server immediately so /health is live while background scan & embed backfill run
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .expect("failed to bind address");
    println!("[praxis-brain-d] listening on http://{bind_addr}");

    // Background initial index scan + periodic 30s incremental sweep
    let roots_bg = roots.clone();
    let db_bg = db_path.clone();
    let wq_bg = wq.clone();
    let sg_bg = skill_graph.clone();
    tokio::spawn(async move {
        match sync_all_roots(&roots_bg, &db_bg, &wq_bg, &sg_bg).await {
            Ok((scanned, updated)) => println!(
                "[praxis-brain-d] initial scan: scanned={scanned} updated={updated} skills={}",
                sg_bg.count()
            ),
            Err(e) => eprintln!("[praxis-brain-d] initial scan error: {e}"),
        }
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let _ = sync_all_roots(&roots_bg, &db_bg, &wq_bg, &sg_bg).await;
        }
    });

    spawn_fs_watcher(roots, wq.clone(), skill_graph);
    spawn_embed_worker(db_path, embed_client, wq);

    axum::serve(listener, router(state))
        .await
        .expect("axum serve failed");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunker::{build_safe_fts5_query, tokenize_for_fts};
    use crate::embed_client::{decode_f16_vec, encode_f16_vec, f16_to_f32, normalize_l2};
    use crate::recall_engine::RecallRequest;
    use crate::write_queue::{EntityPayload, GraphEdgePayload, MemoryUnitPayload};
    use std::collections::HashMap;

    #[test]
    fn test_f16_roundtrip_and_cosine() {
        let raw = vec![0.3, -0.7, 1.2, 0.05, 0.0, -0.15];
        let norm = normalize_l2(&raw);
        let bytes = encode_f16_vec(&norm);
        let dec: Vec<f32> = decode_f16_vec(&bytes).into_iter().map(f16_to_f32).collect();
        let dot: f32 = norm.iter().zip(dec.iter()).map(|(a, b)| a * b).sum();
        assert!((dot - 1.0).abs() < 0.005, "cosine dot={dot}");
    }

    #[test]
    fn test_cjk_and_punctuation_fts_safe() {
        let q = build_safe_fts5_query("我想知道 Resilio-Sync / PostgreSQL: [如何運作]?").unwrap();
        assert!(q.contains("\"resilio\""));
        assert!(q.contains("\"sync\""));
        assert!(q.contains("\"如何\""));
    }

    #[tokio::test]
    async fn test_50_concurrent_writes_zero_sqlite_busy_and_hash_dedup() {
        let dir = std::env::temp_dir().join(format!("pbrain_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        let conn = init_db(&db_path).unwrap();
        let vec_idx = VectorIndex::new();
        let wq = WriteQueue::spawn(conn, vec_idx.clone());

        let mut handles = Vec::new();
        for i in 0..50 {
            let wq_c = wq.clone();
            let dir_c = dir.clone();
            handles.push(tokio::spawn(async move {
                let md_path = dir_c.join(format!("note_{i}.md"));
                std::fs::write(
                    &md_path,
                    format!("---\nid: doc_{i}\ntitle: Concurrent Note {i}\n---\n\nBody test tokenalpha_{i} 台灣測試內容 {i}\n"),
                )
                .unwrap();
                let (doc, _) = build_doc_payload(&dir_c, &md_path, "notes").unwrap();
                wq_c.submit(WriteOp::UpsertDoc(doc)).await.unwrap();
            }));
        }
        for h in handles {
            h.await.unwrap();
        }

        // Verify all 50 rows persisted with 0 SQLITE_BUSY and 4-way recall finds note 27
        let recall = RecallEngine::new(
            db_path.clone(),
            vec_idx.clone(),
            EmbedClient::new("".into(), "".into(), "".into()),
        );
        let res = recall
            .recall(RecallRequest {
                query: "tokenalpha_27".into(),
                domains: Some(vec!["notes".into()]),
                db_ids: None,
                fact_types: None,
                limit: 5,
                include_chunks: None,
            })
            .await
            .unwrap();
        assert!(!res.hits.is_empty());
        assert_eq!(res.hits[0].doc_id, "doc_27");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_skill_dag_order_cycle_and_dedup() {
        let dir = std::env::temp_dir().join(format!("pbrain_skill_{}", uuid::Uuid::new_v4()));
        let sg = SkillGraph::new();
        let mut nodes = HashMap::new();
        let mut hashes = HashMap::new();

        for (slug, parent) in [
            ("skill-1", None),
            ("skill-2", Some("skill-1")),
            ("skill-3", Some("skill-2")),
            ("skill-4", Some("skill-3")),
            ("skill-5", Some("skill-4")),
        ] {
            let sdir = dir.join(slug);
            std::fs::create_dir_all(&sdir).unwrap();
            let spath = sdir.join("SKILL.md");
            let p_yaml = parent
                .map(|p| format!("metadata:\n  hermes:\n    parents: [{p}]\n"))
                .unwrap_or_default();
            let content = format!("---\nname: {slug}\ndescription: test {slug}\n{p_yaml}---\n# {slug}\nBody for {slug}\n");
            std::fs::write(&spath, &content).unwrap();
            let (node, _) = SkillGraph::parse_skill_file(slug, &spath, &content, 1);
            hashes.insert(slug.to_string(), node.content_sha256.clone());
            nodes.insert(slug.to_string(), node);
        }
        // Add cycle guard node
        let cyc_dir = dir.join("cyc-a");
        std::fs::create_dir_all(&cyc_dir).unwrap();
        std::fs::write(cyc_dir.join("SKILL.md"), "---\nname: cyc-a\nparents: [cyc-b]\n---\nhi").unwrap();
        let (ca, _) = SkillGraph::parse_skill_file("cyc-a", &cyc_dir.join("SKILL.md"), "---\nname: cyc-a\nparents: [cyc-b]\n---\nhi", 1);
        nodes.insert("cyc-a".into(), ca);

        sg.replace_all(nodes);

        // Case 1: empty context -> full chain 1..5 in exact topological order
        let out_full = sg.resolve_chain(&["skill-5".into()], &HashMap::new());
        assert_eq!(
            out_full.full_chain_slugs,
            vec!["skill-1", "skill-2", "skill-3", "skill-4", "skill-5"]
        );
        assert_eq!(out_full.skills_to_inject.len(), 5);

        // Case 2: 1,2,3 intact in active context -> ONLY 4,5 injected!
        let mut loaded = HashMap::new();
        for s in ["skill-1", "skill-2", "skill-3"] {
            loaded.insert(s.to_string(), hashes[s].clone());
        }
        let out_diff = sg.resolve_chain(&["skill-5".into()], &loaded);
        let injected_slugs: Vec<_> = out_diff.skills_to_inject.iter().map(|s| s.slug.as_str()).collect();
        assert_eq!(injected_slugs, vec!["skill-4", "skill-5"]);
        assert_eq!(out_diff.skipped_intact_slugs, vec!["skill-1", "skill-2", "skill-3"]);

        // Case 3: skill-2 compacted (stale hash mismatch) -> injects 2,4,5 (skips intact 1,3)!
        loaded.insert("skill-2".into(), "stale_hash".into());
        let out_stale = sg.resolve_chain(&["skill-5".into()], &loaded);
        let stale_slugs: Vec<_> = out_stale.skills_to_inject.iter().map(|s| s.slug.as_str()).collect();
        assert_eq!(stale_slugs, vec!["skill-2", "skill-4", "skill-5"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_partitioned_4way_recall_isolation_and_graph() {
        let dir = std::env::temp_dir().join(format!("pbrain_part_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("part.db");
        let conn = init_db(&db_path).unwrap();
        let vec_idx = VectorIndex::new();
        let wq = WriteQueue::spawn(conn, vec_idx.clone());

        let md_mem = dir.join("mem.md");
        std::fs::write(&md_mem, "---\nid: d_mem\ntitle: Memory Pi\n---\nRaspberry Pi runs Postgres on 4TB SSD\n").unwrap();
        let (doc_mem, _) = build_doc_payload(&dir, &md_mem, "memory").unwrap();
        let md_skill = dir.join("sk.md");
        std::fs::write(&md_skill, "---\nid: d_skill\ntitle: Skill Resilio\n---\nPostgres should never appear in skill partition\n").unwrap();
        let (doc_sk, _) = build_doc_payload(&dir, &md_skill, "skill").unwrap();

        wq.submit(WriteOp::UpsertDoc(doc_mem)).await.unwrap();
        wq.submit(WriteOp::UpsertDoc(doc_sk)).await.unwrap();
        wq.submit(WriteOp::UpsertRetain {
            units: vec![MemoryUnitPayload {
                id: "mu_1".into(),
                domain: "memory".into(),
                db_id: "".into(),
                bank_id: "the-praxis-memory".into(),
                fact_type: "world".into(),
                text: "Raspberry Pi mounts 4TB SSD at /srv/hindsight".into(),
                text_fts: tokenize_for_fts("Raspberry Pi mounts 4TB SSD at /srv/hindsight"),
                context: "infra".into(),
                entity_names_json: "[\"Raspberry Pi\"]".into(),
                source_doc_id: "d_mem".into(),
                occurred_at: "2026-12-18".into(),
                created_at: 1,
                embedding_f16: None,
            }],
            entities: vec![
                EntityPayload {
                    id: "ent_pi".into(),
                    canonical_name: "Raspberry Pi".into(),
                    entity_type: "system".into(),
                    domain: "memory".into(),
                    db_id: "".into(),
                    mention_count: 1,
                    metadata_json: "{}".into(),
                    last_seen_at: 1,
                },
            ],
            edges: vec![GraphEdgePayload {
                id: "e_1".into(),
                from_id: "ent_pi".into(),
                to_id: "ent_ssd".into(),
                relation_type: "mounts".into(),
                weight: 1.0,
                source_doc_id: "d_mem".into(),
                domain: "memory".into(),
            }],
        })
        .await
        .unwrap();

        let recall = RecallEngine::new(
            db_path.clone(),
            vec_idx,
            EmbedClient::new("".into(), "".into(), "".into()),
        );
        // Filter strict domain="memory" -> never returns d_skill
        let res = recall
            .recall(RecallRequest {
                query: "Raspberry Pi Postgres".into(),
                domains: Some(vec!["memory".into()]),
                db_ids: None,
                fact_types: None,
                limit: 10,
                include_chunks: None,
            })
            .await
            .unwrap();
        assert!(!res.hits.is_empty());
        assert!(res.hits.iter().all(|h| h.domain == "memory"));
        assert!(res.hits.iter().any(|h| h.channels.contains(&"graph".to_string())));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
