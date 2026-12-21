use crate::chunker::chunk_markdown;
use crate::embed_client::{decode_f16_vec, encode_f16_vec, EmbedClient};
use crate::frontmatter::{clean_stem, sha256_hex, split_frontmatter_full};
use crate::schema::configure_readonly;
use crate::skill_graph::SkillGraph;
use crate::write_queue::{ChunkEmbeddingUpdate, DocUpsertPayload, SkillMetaPayload, WriteOp, WriteQueue};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct WorkspaceRoots {
    pub notes_dir: PathBuf,
    pub system_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub workspaces_dir: PathBuf,
}

fn is_ignored_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules"
                | "target"
                | "dist"
                | "build"
                | "__pycache__"
                | "Archive"
                | "backups"
                | "logs"
                | "Temporary"
                | "hermes-Temporary"
                | "Notion-Mirror"
                | "local-notion-worktrees"
        )
}

fn infer_domain(rel_path: &str, db_id: &str, kind: &str, default_domain: &str) -> String {
    if matches!(default_domain, "skill" | "system" | "memory" | "kb" | "workspace") {
        return default_domain.to_string();
    }
    if rel_path.contains("Memories") || db_id.starts_with("mem_") {
        return "memory".into();
    }
    if rel_path.contains("Knowledge") || rel_path.contains("Video-Transcript") {
        return "kb".into();
    }
    if kind == "skill" {
        return "skill".into();
    }
    "notes".into()
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn file_mtime_ns_and_size(path: &Path) -> (i64, i64) {
    match fs::metadata(path) {
        Ok(m) => {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64)
                .unwrap_or(0);
            (mtime, m.len() as i64)
        }
        Err(_) => (0, 0),
    }
}

pub fn build_doc_payload(root: &Path, path: &Path, default_domain: &str) -> Option<(DocUpsertPayload, Option<(crate::skill_graph::SkillNode, SkillMetaPayload)>)> {
    let raw = fs::read_to_string(path).ok()?;
    let content_sha256 = sha256_hex(raw.as_bytes());
    let (mtime_ns, size_bytes) = file_mtime_ns_and_size(path);
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");

    let (fm_opt, body) = match split_frontmatter_full(&raw) {
        Some((fm, b)) => (Some(fm), b),
        None => (None, raw.as_str()),
    };

    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let default_title = clean_stem(&stem).replace('-', " ");

    let id = fm_opt
        .as_ref()
        .and_then(|f| f.fields.get("id"))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("doc_{}", &sha256_hex(rel.as_bytes())[..20]));

    let title = fm_opt
        .as_ref()
        .and_then(|f| f.fields.get("title").or_else(|| f.fields.get("name")))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or(default_title);

    let db_id = fm_opt
        .as_ref()
        .and_then(|f| f.fields.get("db_id"))
        .cloned()
        .unwrap_or_default();

    let kind = fm_opt
        .as_ref()
        .and_then(|f| f.fields.get("kind"))
        .cloned()
        .unwrap_or_else(|| {
            if default_domain == "skill" {
                "skill".into()
            } else {
                "page".into()
            }
        });

    let domain = infer_domain(&rel, &db_id, &kind, default_domain);
    let tags_json = fm_opt
        .as_ref()
        .and_then(|f| f.fields.get("tags"))
        .cloned()
        .unwrap_or_else(|| "[]".into());
    let props_json = fm_opt
        .as_ref()
        .map(|f| {
            let map: serde_json::Map<String, serde_json::Value> =
                f.row_props.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            json!(map).to_string()
        })
        .unwrap_or_else(|| "{}".into());

    let chunks = chunk_markdown(&title, body, 1500);
    let updated_at = now_ms();

    let doc_payload = DocUpsertPayload {
        id,
        path: path.to_string_lossy().to_string(),
        domain,
        db_id,
        title,
        kind,
        content_sha256,
        mtime_ns,
        size_bytes,
        updated_at,
        tags_json,
        props_json,
        chunks,
    };

    let skill_pair = if default_domain == "skill"
        && path.file_name().is_some_and(|n| n == "SKILL.md")
    {
        let slug = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !slug.is_empty() {
            Some(SkillGraph::parse_skill_file(&slug, path, &raw, updated_at))
        } else {
            None
        }
    } else {
        None
    };

    Some((doc_payload, skill_pair))
}

fn collect_md_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !is_ignored_dir(&name) {
                collect_md_files(&p, out);
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
            out.push(p);
        }
    }
}

pub async fn sync_all_roots(
    roots: &WorkspaceRoots,
    db_path: &Path,
    wq: &WriteQueue,
    skill_graph: &SkillGraph,
) -> Result<(usize, usize), String> {
    let existing_stats: HashMap<String, (i64, i64)> = {
        let p = db_path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let mut m = HashMap::new();
            if let Ok(conn) = Connection::open_with_flags(
                &p,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) {
                let _ = configure_readonly(&conn);
                if let Ok(mut st) = conn.prepare("SELECT path, mtime_ns, size_bytes FROM documents WHERE deleted = 0") {
                    if let Ok(rows) = st.query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    }) {
                        for row in rows.flatten() {
                            m.insert(row.0, (row.1, row.2));
                        }
                    }
                }
            }
            m
        })
        .await
        .unwrap_or_default()
    };

    let root_list = vec![
        (roots.skills_dir.clone(), "skill"),
        (roots.system_dir.clone(), "system"),
        (roots.notes_dir.clone(), "notes"),
        (roots.workspaces_dir.clone(), "workspace"),
    ];

    let mut total_scanned = 0usize;
    let mut updated_count = 0usize;
    let mut new_skills: HashMap<String, crate::skill_graph::SkillNode> = HashMap::new();
    let mut skill_payloads: Vec<SkillMetaPayload> = Vec::new();

    for (root, dom) in root_list {
        if !root.exists() {
            continue;
        }
        let mut files = Vec::new();
        collect_md_files(&root, &mut files);
        if dom == "notes" {
            // Skip nested canonical subtrees scanned under their own domain.
            files.retain(|p| {
                !p.starts_with(&roots.skills_dir)
                    && !p.starts_with(&roots.system_dir)
                    && !p.starts_with(&roots.workspaces_dir)
                    && !p.starts_with(roots.notes_dir.join("The-Praxis-Workspaces"))
            });
        }
        total_scanned += files.len();

        let mut doc_batch: Vec<DocUpsertPayload> = Vec::with_capacity(250);
        for p in files {
            let path_str = p.to_string_lossy().to_string();
            let (mtime, size) = file_mtime_ns_and_size(&p);
            let is_skill = dom == "skill" && p.file_name().is_some_and(|n| n == "SKILL.md");

            // Always rebuild in-memory skill_graph at startup/reindex, even if doc is unchanged in DB
            let unchanged = existing_stats
                .get(&path_str)
                .is_some_and(|&(em, es)| em == mtime && es == size);

            if unchanged && !is_skill {
                continue;
            }
            if let Some((doc_payload, skill_pair)) = build_doc_payload(&root, &p, dom) {
                if let Some((snode, spayload)) = skill_pair {
                    new_skills.insert(snode.slug.clone(), snode);
                    skill_payloads.push(spayload);
                }
                if !unchanged {
                    doc_batch.push(doc_payload);
                    updated_count += 1;
                    if doc_batch.len() >= 250 {
                        wq.submit(WriteOp::UpsertDocBatch(std::mem::take(&mut doc_batch)))
                            .await?;
                    }
                }
            }
        }
        if !doc_batch.is_empty() {
            wq.submit(WriteOp::UpsertDocBatch(doc_batch)).await?;
        }
        if dom == "skill" && !new_skills.is_empty() {
            skill_graph.replace_all(std::mem::take(&mut new_skills));
            wq.submit(WriteOp::UpsertSkills(std::mem::take(&mut skill_payloads)))
                .await?;
        }
    }

    Ok((total_scanned, updated_count))
}

pub fn spawn_embed_worker(db_path: PathBuf, embed: EmbedClient, wq: WriteQueue) {
    tokio::spawn(async move {
        loop {
            if !embed.is_configured() {
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                continue;
            }
            let p = db_path.clone();
            let batch: Vec<(String, String, String, String, String)> =
                tokio::task::spawn_blocking(move || {
                    let mut items = Vec::new();
                    if let Ok(conn) = Connection::open_with_flags(
                        &p,
                        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                    ) {
                        let _ = configure_readonly(&conn);
                        if let Ok(mut st) = conn.prepare(
                            // Prioritize skills and system docs first, then memories & notes
                            "SELECT chunk_id, doc_id, domain, db_id, content
                             FROM chunks
                             WHERE embedding IS NULL
                             ORDER BY CASE domain WHEN 'skill' THEN 0 WHEN 'system' THEN 1 WHEN 'memory' THEN 2 WHEN 'kb' THEN 3 ELSE 4 END, rowid ASC
                             LIMIT 64",
                        ) {
                            if let Ok(rows) = st.query_map([], |r| {
                                Ok((
                                    r.get::<_, String>(0)?,
                                    r.get::<_, String>(1)?,
                                    r.get::<_, String>(2)?,
                                    r.get::<_, String>(3)?,
                                    r.get::<_, String>(4)?,
                                ))
                            }) {
                                for r in rows.flatten() {
                                    items.push(r);
                                }
                            }
                        }
                    }
                    items
                })
                .await
                .unwrap_or_default();

            if batch.is_empty() {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                continue;
            }

            let texts: Vec<String> = batch
                .iter()
                .map(|b| b.4.chars().take(6000).collect())
                .collect();
            match embed.embed_batch(&texts).await {
                Ok(embs) => {
                    let updates: Vec<ChunkEmbeddingUpdate> = batch
                        .into_iter()
                        .zip(embs.into_iter())
                        .map(|((chunk_id, doc_id, domain, db_id, _), vec)| {
                            let bytes = encode_f16_vec(&vec);
                            let u16s = decode_f16_vec(&bytes);
                            ChunkEmbeddingUpdate {
                                chunk_id,
                                doc_id,
                                domain,
                                db_id,
                                embedding_f16: bytes,
                                embedding_u16: u16s,
                            }
                        })
                        .collect();
                    let _ = wq.submit(WriteOp::UpdateEmbeddings(updates)).await;
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                }
                Err(e) => {
                    eprintln!("[embed_worker] batch error: {e}");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        }
    });
}
