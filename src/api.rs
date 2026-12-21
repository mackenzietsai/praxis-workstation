use crate::fs_store::{
    create_database_files, create_page_file, delete_page_file, save_database_schema, scan_vault,
    safe_join, update_page_file, EXTERNAL_MANAGED_PREFIXES,
};
use crate::index_db::IndexDb;
use crate::models::{
    ConfigInfo, CreateDatabaseReq, CreatePageReq, DatabaseSchema, PageFull, SearchHit,
    UpdatePageReq,
};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::stream::Stream;
use serde::Deserialize;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

#[derive(Clone)]
pub struct AppState {
    pub vault_dir: PathBuf,
    pub index: Arc<IndexDb>,
    pub events_tx: broadcast::Sender<String>,
    pub brain_url: Option<String>,
    pub http: reqwest::Client,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub limit: Option<usize>,
    pub semantic: Option<bool>,
}

pub fn api_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/config", get(get_config))
        .route("/api/pages", get(list_pages).post(create_page))
        .route(
            "/api/pages/{id}",
            get(get_page).patch(update_page).delete(delete_page),
        )
        .route("/api/databases", get(list_databases).post(create_database))
        .route("/api/databases/{id}", put(update_database))
        .route("/api/search", get(search))
        .route("/api/reindex", post(reindex))
        .route("/api/events", get(events_sse))
        .route("/api/assets/{*path}", get(serve_asset))
        .with_state(state)
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

async fn health(State(s): State<AppState>) -> impl IntoResponse {
    let (pages, dbs) = s.index.counts().unwrap_or((0, 0));
    Json(serde_json::json!({
        "status": "ok",
        "service": "praxis-workstation",
        "license": "MIT",
        "version": env!("CARGO_PKG_VERSION"),
        "vault_dir": s.vault_dir.to_string_lossy(),
        "pages": pages,
        "databases": dbs,
        "brain_configured": s.brain_url.is_some(),
    }))
}

async fn get_config(State(s): State<AppState>) -> Response {
    let (page_count, database_count) = s.index.counts().unwrap_or((0, 0));
    Json(ConfigInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        license: "MIT".to_string(),
        vault_dir: s.vault_dir.to_string_lossy().to_string(),
        brain_url: s.brain_url.clone(),
        external_managed_prefixes: EXTERNAL_MANAGED_PREFIXES
            .iter()
            .map(|p| p.to_string())
            .collect(),
        page_count,
        database_count,
    })
    .into_response()
}

async fn list_pages(State(s): State<AppState>) -> Response {
    match s.index.list_pages() {
        Ok(pages) => Json(pages).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_page(State(s): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match s.index.get_page(&id) {
        Ok(Some((meta, body, backlinks))) => {
            Json(PageFull { meta, body, backlinks }).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "page not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn create_page(State(s): State<AppState>, Json(req): Json<CreatePageReq>) -> Response {
    let dbs = s.index.list_databases().unwrap_or_default();
    match create_page_file(&s.vault_dir, &dbs, req) {
        Ok((meta, body)) => {
            if let Err(e) = s.index.upsert_page(&meta, &body) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
            }
            let _ = s.events_tx.send(
                serde_json::json!({ "type": "page-updated", "id": meta.id }).to_string(),
            );
            (
                StatusCode::CREATED,
                Json(PageFull {
                    meta,
                    body,
                    backlinks: vec![],
                }),
            )
                .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn update_page(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<UpdatePageReq>,
) -> Response {
    let existing = match s.index.get_page(&id) {
        Ok(Some(v)) => v,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "page not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    match update_page_file(&s.vault_dir, &existing.0.rel_path, req) {
        Ok((meta, body)) => {
            if let Err(e) = s.index.upsert_page(&meta, &body) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
            }
            let _ = s.events_tx.send(
                serde_json::json!({ "type": "page-updated", "id": meta.id }).to_string(),
            );
            Json(PageFull {
                meta,
                body,
                backlinks: existing.2,
            })
            .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn delete_page(State(s): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    let existing = match s.index.get_page(&id) {
        Ok(Some(v)) => v,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "page not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if let Err(e) = delete_page_file(&s.vault_dir, &existing.0.rel_path) {
        return err_resp(StatusCode::FORBIDDEN, e.to_string());
    }
    let _ = s.index.remove_page(&id);
    let _ = s.events_tx.send(
        serde_json::json!({ "type": "page-deleted", "id": id }).to_string(),
    );
    Json(serde_json::json!({ "deleted": id })).into_response()
}

async fn list_databases(State(s): State<AppState>) -> Response {
    match s.index.list_databases() {
        Ok(dbs) => Json(dbs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn create_database(
    State(s): State<AppState>,
    Json(req): Json<CreateDatabaseReq>,
) -> Response {
    match create_database_files(&s.vault_dir, req) {
        Ok(schema) => {
            if let Err(e) = s.index.upsert_database(&schema) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
            }
            let _ = s
                .events_tx
                .send(serde_json::json!({ "type": "db-updated", "id": schema.id }).to_string());
            (StatusCode::CREATED, Json(schema)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn update_database(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(mut schema): Json<DatabaseSchema>,
) -> Response {
    let dbs = s.index.list_databases().unwrap_or_default();
    let Some(existing) = dbs.iter().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "database not found");
    };
    schema.id = existing.id.clone();
    schema.rel_path = existing.rel_path.clone();
    if let Err(e) = save_database_schema(&s.vault_dir, &schema) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let _ = s.index.upsert_database(&schema);
    let _ = s
        .events_tx
        .send(serde_json::json!({ "type": "db-updated", "id": schema.id }).to_string());
    Json(schema).into_response()
}

async fn search(State(s): State<AppState>, Query(query): Query<SearchQuery>) -> Response {
    let q = query.q.unwrap_or_default();
    let limit = query.limit.unwrap_or(25).min(100);
    let mut hits = match s.index.search(&q, limit) {
        Ok(h) => h,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    // Optional praxis-brain-d semantic vector augmentation over HTTP/Tailscale.
    if query.semantic.unwrap_or(false) && !q.trim().is_empty() {
        if let Some(ref brain_url) = s.brain_url {
            let url = format!("{}/recall", brain_url.trim_end_matches('/'));
            if let Ok(resp) = s
                .http
                .post(url)
                .json(&serde_json::json!({ "query": q, "limit": 10 }))
                .timeout(std::time::Duration::from_secs(5))
                .send()
                .await
            {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(arr) = val
                        .get("results")
                        .or_else(|| val.get("memories"))
                        .and_then(|v| v.as_array())
                    {
                        for item in arr {
                            let rel = item
                                .get("rel_path")
                                .or_else(|| item.get("path"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let title = item
                                .get("title")
                                .and_then(|v| v.as_str())
                                .unwrap_or(&rel)
                                .to_string();
                            let snippet = item
                                .get("snippet")
                                .or_else(|| item.get("content"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .chars()
                                .take(160)
                                .collect::<String>();
                            let score = item
                                .get("score")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.5);
                            hits.push(SearchHit {
                                id: item
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&rel)
                                    .to_string(),
                                title,
                                icon: "🧠".to_string(),
                                rel_path: rel,
                                snippet,
                                source: "brain".to_string(),
                                score,
                            });
                        }
                    }
                }
            }
        }
    }

    Json(hits).into_response()
}

async fn reindex(State(s): State<AppState>) -> Response {
    match scan_vault(&s.vault_dir) {
        Ok((pages, dbs)) => match s.index.rebuild(&pages, &dbs) {
            Ok(()) => {
                let _ = s.events_tx.send(r#"{"type":"vault-changed"}"#.to_string());
                Json(serde_json::json!({
                    "ok": true,
                    "pages": pages.len(),
                    "databases": dbs.len()
                }))
                .into_response()
            }
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn events_sse(
    State(s): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = s.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| {
        msg.ok()
            .map(|data| Ok(Event::default().event("message").data(data)))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn serve_asset(
    State(s): State<AppState>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    let abs = match safe_join(&s.vault_dir, &path) {
        Ok(p) => p,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if !abs.is_file() {
        return err_resp(StatusCode::NOT_FOUND, "asset not found");
    }
    match tokio::fs::read(&abs).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&abs).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref().to_string())], bytes).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
