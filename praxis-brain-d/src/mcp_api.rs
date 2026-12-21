use crate::frontmatter::{atomic_write_md, slugify, yaml_escape};
use crate::indexer::{build_doc_payload, now_ms, sync_all_roots, WorkspaceRoots};
use crate::recall_engine::{RecallEngine, RecallRequest};
use crate::retain_worker::{RetainJob, RetainWorker};
use crate::schema::configure_readonly;
use crate::skill_graph::SkillGraph;
use crate::vector_index::VectorIndex;
use crate::write_queue::{WriteOp, WriteQueue};
use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db_path: PathBuf,
    pub roots: WorkspaceRoots,
    pub wq: WriteQueue,
    pub vec_idx: VectorIndex,
    pub skill_graph: SkillGraph,
    pub recall: RecallEngine,
    pub retain: RetainWorker,
    pub auth_token: String,
    pub embed_model: String,
    pub llm_model: String,
}

#[derive(Deserialize)]
pub struct WriteNoteReq {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub doc_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default = "default_domain")]
    pub domain: String,
    #[serde(default)]
    pub db_id: Option<String>,
    pub content: String,
    #[serde(default)]
    pub append: bool,
    #[serde(default)]
    pub retain: bool,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

fn default_domain() -> String {
    "memory".into()
}

#[derive(Serialize)]
pub struct WriteNoteResp {
    pub ok: bool,
    pub doc_id: String,
    pub path: String,
    pub sha256: String,
    pub chunks: usize,
    pub retain_queued: bool,
}

#[derive(Deserialize)]
pub struct SkillResolveReq {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub slugs: Vec<String>,
    #[serde(default)]
    pub loaded_hashes: HashMap<String, String>,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
}

fn default_top_k() -> usize {
    3
}

#[derive(Deserialize)]
pub struct ReindexReq {
    #[serde(default)]
    #[allow(dead_code)]
    pub force: bool,
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(handle_health))
        .route("/v1/recall", post(handle_recall))
        .route("/v1/write", post(handle_write))
        .route("/v1/skills/resolve", post(handle_skills_resolve))
        .route("/v1/reindex", post(handle_reindex))
        .route("/mcp", post(handle_mcp))
        .route("/mcp/{bank_id}", post(handle_mcp_bank))
        .route("/mcp/{bank_id}/", post(handle_mcp_bank))
        // Hindsight REST compatibility layer so existing Hermes/Antigravity plugins cut over seamlessly
        .route("/v1/default/banks/{bank_id}/memories/recall", post(handle_hs_recall))
        .route("/v1/default/banks/{bank_id}/memories", post(handle_hs_retain))
        .route("/v1/default/banks/{bank_id}/memories/list", get(handle_hs_list_memories))
        .route("/v1/default/banks/{bank_id}/documents", get(handle_hs_list_docs))
        .route("/v1/default/banks/{bank_id}/documents/{doc_id}", get(handle_hs_get_doc))
        .route("/v1/default/banks/{bank_id}/pages/search", get(handle_hs_search_pages))
        .route("/v1/default/banks/{bank_id}/pages/tree", get(handle_hs_page_tree))
        .with_state(state)
}

fn check_auth(state: &AppState, headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    if state.auth_token.is_empty() {
        return Ok(());
    }
    let got = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .strip_prefix("Bearer ")
        .unwrap_or("");
    if got == state.auth_token {
        Ok(())
    } else {
        Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        ))
    }
}

async fn handle_health(State(st): State<Arc<AppState>>) -> Json<Value> {
    let db_path = st.db_path.clone();
    let stats = tokio::task::spawn_blocking(move || {
        let mut docs_total = 0i64;
        let mut chunks_total = 0i64;
        let mut chunks_embedded = 0i64;
        let mut memory_units = 0i64;
        let mut entities = 0i64;
        let mut edges = 0i64;
        let mut db_bytes = 0u64;
        if let Ok(m) = fs::metadata(&db_path) {
            db_bytes = m.len();
        }
        if let Ok(conn) = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            let _ = configure_readonly(&conn);
            docs_total = conn
                .query_row("SELECT COUNT(*) FROM documents WHERE deleted = 0", [], |r| r.get(0))
                .unwrap_or(0);
            chunks_total = conn
                .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))
                .unwrap_or(0);
            chunks_embedded = conn
                .query_row("SELECT COUNT(*) FROM chunks WHERE embedding IS NOT NULL", [], |r| r.get(0))
                .unwrap_or(0);
            memory_units = conn
                .query_row("SELECT COUNT(*) FROM memory_units", [], |r| r.get(0))
                .unwrap_or(0);
            entities = conn
                .query_row("SELECT COUNT(*) FROM entities", [], |r| r.get(0))
                .unwrap_or(0);
            edges = conn
                .query_row("SELECT COUNT(*) FROM graph_edges", [], |r| r.get(0))
                .unwrap_or(0);
        }
        json!({
            "docs_total": docs_total,
            "chunks_total": chunks_total,
            "chunks_embedded": chunks_embedded,
            "memory_units": memory_units,
            "entities": entities,
            "graph_edges": edges,
            "db_bytes": db_bytes,
        })
    })
    .await
    .unwrap_or_else(|_| json!({}));

    Json(json!({
        "status": "ok",
        "service": "praxis-brain-d",
        "vector_index_entries": st.vec_idx.len(),
        "skills_count": st.skill_graph.count(),
        "write_queue_pending": st.wq.pending_count(),
        "embed_model": st.embed_model,
        "llm_model": st.llm_model,
        "stats": stats,
    }))
}

async fn handle_recall(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<RecallRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    match st.recall.recall(req).await {
        Ok(resp) => Ok(Json(json!(resp))),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e })))),
    }
}

async fn execute_write(st: &AppState, req: WriteNoteReq) -> Result<WriteNoteResp, String> {
    let now = now_ms();
    let domain = req.domain.trim().to_string();
    let (base_root, dom_label) = match domain.as_str() {
        "system" => (st.roots.system_dir.clone(), "system"),
        "skill" => (st.roots.skills_dir.clone(), "skill"),
        "workspace" => (st.roots.workspaces_dir.clone(), "workspace"),
        _ => (st.roots.notes_dir.clone(), "notes"),
    };

    let target_path: PathBuf = if let Some(ref rel) = req.path {
        let p = PathBuf::from(rel);
        if p.is_absolute() {
            // Restrict absolute paths strictly inside known roots for safety
            if p.starts_with(&st.roots.notes_dir)
                || p.starts_with(&st.roots.system_dir)
                || p.starts_with(&st.roots.skills_dir)
                || p.starts_with(&st.roots.workspaces_dir)
            {
                p
            } else {
                return Err("path must stay inside The-Praxis-Universe or The-Praxis-Workspaces".into());
            }
        } else {
            let clean = rel.trim_start_matches('/');
            base_root.join(clean)
        }
    } else {
        let doc_uuid = req
            .doc_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let title = req
            .title
            .clone()
            .unwrap_or_else(|| format!("Memory {}", &doc_uuid[..8]));
        let slug = slugify(&title);
        if domain == "memory" {
            st.roots
                .notes_dir
                .join("Mack-Dashboard")
                .join("Memories")
                .join(format!("{slug}__{doc_uuid}.md"))
        } else {
            base_root.join(format!("{slug}__{doc_uuid}.md"))
        }
    };

    let doc_id = req.doc_id.clone().unwrap_or_else(|| {
        target_path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once("__").map(|(_, id)| id.to_string()))
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    });

    let final_md = if req.append && target_path.exists() {
        let existing = fs::read_to_string(&target_path).unwrap_or_default();
        if existing.ends_with('\n') {
            format!("{existing}\n{}\n", req.content.trim_end())
        } else {
            format!("{existing}\n\n{}\n", req.content.trim_end())
        }
    } else if req.content.lstrip_check() {
        req.content.clone()
    } else {
        let title = req.title.clone().unwrap_or_else(|| "Untitled".into());
        let db_line = req
            .db_id
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|d| format!("db_id: {}\n", yaml_escape(d)))
            .unwrap_or_default();
        let tags_line = if req.tags.is_empty() {
            String::new()
        } else {
            format!(
                "tags: {}\n",
                serde_json::to_string(&req.tags).unwrap_or_else(|_| "[]".into())
            )
        };
        format!(
            "---\nid: {}\ntitle: {}\n{}created_at: {}\nupdated_at: {}\n{}---\n\n{}\n",
            yaml_escape(&doc_id),
            yaml_escape(&title),
            db_line,
            now,
            now,
            tags_line,
            req.content.trim_end()
        )
    };

    let sha = atomic_write_md(&target_path, &final_md).map_err(|e| format!("write md err: {e}"))?;

    if let Some((doc_payload, skill_pair)) = build_doc_payload(&base_root, &target_path, dom_label) {
        let chunks = doc_payload.chunks.len();
        let resolved_title = doc_payload.title.clone();
        let resolved_db = doc_payload.db_id.clone();
        let resolved_domain = doc_payload.domain.clone();
        let doc_id_real = doc_payload.id.clone();
        st.wq.submit(WriteOp::UpsertDoc(doc_payload)).await?;
        if let Some((snode, spayload)) = skill_pair {
            st.skill_graph.upsert_node(snode);
            st.wq.submit(WriteOp::UpsertSkills(vec![spayload])).await?;
        }
        let retain_queued = if req.retain {
            st.retain
                .enqueue(RetainJob {
                    doc_id: doc_id_real.clone(),
                    domain: resolved_domain,
                    db_id: resolved_db,
                    title: resolved_title,
                    content: final_md,
                    context: req.context.unwrap_or_default(),
                })
                .await
        } else {
            false
        };
        return Ok(WriteNoteResp {
            ok: true,
            doc_id: doc_id_real,
            path: target_path.to_string_lossy().to_string(),
            sha256: sha,
            chunks,
            retain_queued,
        });
    }

    Ok(WriteNoteResp {
        ok: true,
        doc_id,
        path: target_path.to_string_lossy().to_string(),
        sha256: sha,
        chunks: 0,
        retain_queued: false,
    })
}

trait FrontmatterStartsWith {
    fn lstrip_check(&self) -> bool;
}
impl FrontmatterStartsWith for String {
    fn lstrip_check(&self) -> bool {
        self.starts_with("---\n") || self.starts_with("---\r\n")
    }
}

async fn handle_write(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<WriteNoteReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    match execute_write(&st, req).await {
        Ok(resp) => Ok(Json(json!(resp))),
        Err(e) => Err((StatusCode::BAD_REQUEST, Json(json!({ "error": e })))),
    }
}

async fn resolve_skills_inner(st: &AppState, req: SkillResolveReq) -> Result<Value, String> {
    let mut target_slugs = req.slugs.clone();
    if target_slugs.is_empty() && !req.query.trim().is_empty() {
        let recall_res = st
            .recall
            .recall(RecallRequest {
                query: req.query.clone(),
                domains: Some(vec!["skill".into()]),
                db_ids: None,
                fact_types: None,
                limit: req.top_k.clamp(1, 10) * 3,
                include_chunks: Some(true),
            })
            .await?;

        let mut seen = std::collections::HashSet::new();
        for hit in recall_res.hits {
            if let Some(slug) = std::path::Path::new(&hit.path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
            {
                if seen.insert(slug.to_string()) {
                    target_slugs.push(slug.to_string());
                    if target_slugs.len() >= req.top_k.clamp(1, 8) {
                        break;
                    }
                }
            }
        }
    }

    let resolved = st.skill_graph.resolve_chain(&target_slugs, &req.loaded_hashes);
    Ok(json!({
        "target_slugs": target_slugs,
        "resolved": resolved,
    }))
}

async fn handle_skills_resolve(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<SkillResolveReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    match resolve_skills_inner(&st, req).await {
        Ok(val) => Ok(Json(val)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e })))),
    }
}

async fn handle_reindex(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(_req): Json<ReindexReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    match sync_all_roots(&st.roots, &st.db_path, &st.wq, &st.skill_graph).await {
        Ok((scanned, updated)) => Ok(Json(json!({
            "ok": true,
            "scanned_files": scanned,
            "updated_docs": updated,
            "skills_count": st.skill_graph.count(),
        }))),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e })))),
    }
}

async fn handle_mcp_bank(
    state: State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    payload: Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    handle_mcp(state, headers, payload).await
}

async fn handle_hs_recall(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let query = body.get("query").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let max_tokens = body.get("max_tokens").and_then(|v| v.as_u64()).unwrap_or(2048) as usize;
    let limit = (max_tokens / 180).clamp(5, 30);
    let types = body.get("types").and_then(|v| v.as_array()).map(|arr| {
        arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<_>>()
    });
    let resp = st
        .recall
        .recall(RecallRequest {
            query,
            domains: None,
            db_ids: None,
            fact_types: types,
            limit,
            include_chunks: Some(true),
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))))?;

    let results: Vec<Value> = resp
        .hits
        .into_iter()
        .map(|h| {
            json!({
                "id": h.item_id,
                "text": h.content,
                "type": if h.fact_type.is_empty() { h.domain.clone() } else { h.fact_type.clone() },
                "context": h.heading,
                "occurred_start": h.occurred_at,
                "document_id": h.doc_id,
                "metadata": {
                    "title": h.title,
                    "path": h.path,
                    "domain": h.domain,
                    "db_id": h.db_id,
                    "rrf_score": h.rrf_score,
                    "channels": h.channels,
                }
            })
        })
        .collect();
    Ok(Json(json!({ "results": results, "elapsed_ms": resp.elapsed_ms })))
}

async fn handle_hs_retain(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut ids = Vec::new();
    for item in items {
        let content = item.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if content.trim().is_empty() {
            continue;
        }
        let doc_id = item.get("document_id").and_then(|v| v.as_str()).map(|s| s.to_string());
        let ctx = item.get("context").and_then(|v| v.as_str()).map(|s| s.to_string());
        let tags: Vec<String> = item
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let append = item.get("update_mode").and_then(|v| v.as_str()) == Some("append");
        let title = doc_id.clone().or_else(|| ctx.clone());
        let resp = execute_write(
            &st,
            WriteNoteReq {
                path: None,
                doc_id,
                title,
                domain: "memory".into(),
                db_id: None,
                content,
                append,
                retain: true,
                context: ctx,
                tags,
            },
        )
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;
        ids.push(resp.doc_id);
    }
    Ok(Json(json!({ "success": true, "operation_id": uuid::Uuid::new_v4().to_string(), "doc_ids": ids })))
}

async fn handle_hs_list_memories(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let query_txt = q.get("q").cloned().unwrap_or_default();
    let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(50).clamp(1, 200);
    if !query_txt.trim().is_empty() {
        let resp = st
            .recall
            .recall(RecallRequest {
                query: query_txt,
                domains: Some(vec!["memory".into()]),
                db_ids: None,
                fact_types: None,
                limit,
                include_chunks: Some(false),
            })
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))))?;
        return Ok(Json(json!({ "items": resp.hits })));
    }
    let db_path = st.db_path.clone();
    let items = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
            let _ = configure_readonly(&conn);
            if let Ok(mut st) = conn.prepare("SELECT id, fact_type, text, context, source_doc_id, occurred_at FROM memory_units ORDER BY created_at DESC LIMIT ?1") {
                if let Ok(rows) = st.query_map(params![limit as i64], |r| {
                    Ok(json!({
                        "id": r.get::<_, String>(0)?,
                        "fact_type": r.get::<_, String>(1)?,
                        "text": r.get::<_, String>(2)?,
                        "context": r.get::<_, String>(3)?,
                        "document_id": r.get::<_, String>(4)?,
                        "occurred_at": r.get::<_, String>(5)?,
                    }))
                }) {
                    for row in rows.flatten() { out.push(row); }
                }
            }
        }
        out
    }).await.unwrap_or_default();
    Ok(Json(json!({ "items": items })))
}

async fn handle_hs_list_docs(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(50).clamp(1, 200);
    let needle = q.get("q").cloned().unwrap_or_default();
    let db_path = st.db_path.clone();
    let items = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
            let _ = configure_readonly(&conn);
            let sql = if needle.is_empty() {
                "SELECT id, title, path, domain, updated_at FROM documents WHERE deleted=0 ORDER BY updated_at DESC LIMIT ?1"
            } else {
                "SELECT id, title, path, domain, updated_at FROM documents WHERE deleted=0 AND (title LIKE ?2 OR path LIKE ?2) ORDER BY updated_at DESC LIMIT ?1"
            };
            let map_doc = |r: &rusqlite::Row<'_>| -> rusqlite::Result<Value> {
                Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"domain":r.get::<_,String>(3)?,"updated_at":r.get::<_,i64>(4)?}))
            };
            if let Ok(mut st) = conn.prepare(sql) {
                let pat = format!("%{needle}%");
                let rows = if needle.is_empty() {
                    st.query_map(params![limit], map_doc)
                } else {
                    st.query_map(params![limit, pat], map_doc)
                };
                if let Ok(iter) = rows {
                    for row in iter.flatten() { out.push(row); }
                }
            }
        }
        out
    }).await.unwrap_or_default();
    Ok(Json(json!({ "items": items })))
}

async fn handle_hs_get_doc(
    State(st): State<Arc<AppState>>,
    AxumPath((_bank, doc_id)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let db_path = st.db_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
            let _ = configure_readonly(&conn);
            if let Ok((id, title, path)) = conn.query_row(
                "SELECT id, title, path FROM documents WHERE id = ?1 OR path LIKE ?2 LIMIT 1",
                params![&doc_id, format!("%{doc_id}%")],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            ) {
                let text = fs::read_to_string(&path).unwrap_or_default();
                return Some(json!({ "id": id, "title": title, "path": path, "original_text": text }));
            }
        }
        None
    }).await.ok().flatten();
    match res {
        Some(v) => Ok(Json(v)),
        None => Err((StatusCode::NOT_FOUND, Json(json!({ "error": "document not found" })))),
    }
}

async fn handle_hs_search_pages(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let query = q.get("q").cloned().unwrap_or_default();
    let resp = st
        .recall
        .recall(RecallRequest {
            query,
            domains: None,
            db_ids: None,
            fact_types: None,
            limit: 15,
            include_chunks: Some(true),
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))))?;
    Ok(Json(json!({ "pages": resp.hits })))
}

async fn handle_hs_page_tree(
    State(st): State<Arc<AppState>>,
    _bank: AxumPath<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let db_path = st.db_path.clone();
    let tree = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
            let _ = configure_readonly(&conn);
            if let Ok(mut st) = conn.prepare("SELECT id, title, domain, db_id, path FROM documents WHERE deleted=0 AND (kind='database' OR domain IN ('memory','kb','system')) LIMIT 200") {
                if let Ok(rows) = st.query_map([], |r| Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"domain":r.get::<_,String>(2)?,"db_id":r.get::<_,String>(3)?,"path":r.get::<_,String>(4)?}))) {
                    for row in rows.flatten() { out.push(row); }
                }
            }
        }
        out
    }).await.unwrap_or_default();
    Ok(Json(json!({ "items": tree })))
}

async fn handle_mcp(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&st, &headers)?;
    let id = payload.get("id").cloned().unwrap_or(Value::Null);
    let method = payload
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let params = payload.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "praxis-brain-d", "version": "0.1.0" }
        }),
        "notifications/initialized" => json!({}),
        "tools/list" => json!({
            "tools": [
                {
                    "name": "recall",
                    "description": "4-way partitioned hybrid recall (Vector + BM25 FTS5 + Memory Units + Graph Traversal) over Praxis Desk Markdown, Knowledge Base, Memories, System instructions, and Skills.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "domains": { "type": "array", "items": { "type": "string" } },
                            "db_ids": { "type": "array", "items": { "type": "string" } },
                            "fact_types": { "type": "array", "items": { "type": "string" } },
                            "limit": { "type": "integer", "default": 12 }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "retain",
                    "description": "Write a canonical Markdown memory/note file and immediately index it into the Fast Lane while queuing LLM entity/graph extraction.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string" },
                            "title": { "type": "string" },
                            "context": { "type": "string" },
                            "domain": { "type": "string", "default": "memory" },
                            "path": { "type": "string" }
                        },
                        "required": ["content"]
                    }
                },
                {
                    "name": "write_note",
                    "description": "Create, overwrite, or append to a canonical Markdown note inside Praxis Desk / System / Skills and immediately re-index.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "title": { "type": "string" },
                            "domain": { "type": "string", "default": "notes" },
                            "content": { "type": "string" },
                            "append": { "type": "boolean", "default": false },
                            "retain": { "type": "boolean", "default": false }
                        },
                        "required": ["content"]
                    }
                },
                {
                    "name": "resolve_skills",
                    "description": "Discover skills for a query/slug list, expand full prerequisite parent DAG topologically, and return only missing or hash-mismatched skills.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "slugs": { "type": "array", "items": { "type": "string" } },
                            "loaded_hashes": { "type": "object" },
                            "top_k": { "type": "integer", "default": 3 }
                        }
                    }
                },
                {
                    "name": "get_note",
                    "description": "Read a canonical Markdown file verbatim by doc_id or relative path.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "doc_id": { "type": "string" },
                            "path": { "type": "string" }
                        }
                    }
                }
            ]
        }),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match name {
                "recall" => {
                    let req: RecallRequest = serde_json::from_value(args).map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":e.to_string()}})),
                        )
                    })?;
                    let res = st.recall.recall(req).await.map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":e}})),
                        )
                    })?;
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&res).unwrap_or_default() }] })
                }
                "retain" | "write_note" => {
                    let mut req: WriteNoteReq = serde_json::from_value(args).map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":e.to_string()}})),
                        )
                    })?;
                    if name == "retain" {
                        req.retain = true;
                    }
                    let res = execute_write(&st, req).await.map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":e}})),
                        )
                    })?;
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&res).unwrap_or_default() }] })
                }
                "resolve_skills" => {
                    let req: SkillResolveReq = serde_json::from_value(args).map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":e.to_string()}})),
                        )
                    })?;
                    let res = resolve_skills_inner(&st, req).await.map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":e}})),
                        )
                    })?;
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&res).unwrap_or_default() }] })
                }
                "get_note" => {
                    let doc_id = args.get("doc_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let rel_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let db_path = st.db_path.clone();
                    let file_path = tokio::task::spawn_blocking(move || -> Option<String> {
                        if !doc_id.is_empty() {
                            if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX) {
                                if let Ok(p) = conn.query_row("SELECT path FROM documents WHERE id = ?1", params![doc_id], |r| r.get::<_, String>(0)) {
                                    return Some(p);
                                }
                            }
                        }
                        if !rel_path.is_empty() {
                            return Some(rel_path);
                        }
                        None
                    }).await.ok().flatten();
                    let text = match file_path {
                        Some(fp) => fs::read_to_string(&fp).unwrap_or_else(|e| format!("read error: {e}")),
                        None => "document not found".to_string(),
                    };
                    json!({ "content": [{ "type": "text", "text": text }] })
                }
                other => {
                    return Ok(Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32601, "message": format!("unknown tool: {other}") }
                    })));
                }
            }
        }
        other => {
            return Ok(Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") }
            })));
        }
    };

    Ok(Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })))
}
