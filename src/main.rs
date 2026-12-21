mod api;
mod fs_store;
mod index_db;
mod models;
mod watcher;

use crate::api::{api_router, AppState};
use crate::fs_store::scan_vault;
use crate::index_db::IndexDb;
use crate::watcher::start_watcher;
use anyhow::Result;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;

#[derive(Embed)]
#[folder = "web/dist"]
struct WebAssets;

struct CliArgs {
    vault: PathBuf,
    bind: String,
    port: u16,
    brain_url: Option<String>,
}

fn parse_args() -> CliArgs {
    let mut vault = std::env::var("PRAXIS_VAULT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./Starter-Vault"));
    let mut bind = std::env::var("PRAXIS_BIND").unwrap_or_else(|_| "127.0.0.1".to_string());
    let mut port: u16 = std::env::var("PRAXIS_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3240);
    let mut brain_url = std::env::var("PRAXIS_BRAIN_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--vault" if i + 1 < args.len() => {
                vault = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--bind" if i + 1 < args.len() => {
                bind = args[i + 1].clone();
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse() {
                    port = p;
                }
                i += 2;
            }
            "--brain-url" if i + 1 < args.len() => {
                brain_url = Some(args[i + 1].clone()).filter(|s| !s.trim().is_empty());
                i += 2;
            }
            "--help" | "-h" => {
                println!(
                    "Praxis Workstation v{} (MIT)\n\
                     Usage: praxis-workstation [--vault DIR] [--bind IP] [--port PORT] [--brain-url URL]",
                    env!("CARGO_PKG_VERSION")
                );
                std::process::exit(0);
            }
            _ => i += 1,
        }
    }
    CliArgs {
        vault,
        bind,
        port,
        brain_url,
    }
}

async fn static_handler(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some(content) = WebAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return (
            [(header::CONTENT_TYPE, mime.as_ref().to_string())],
            content.data.into_owned(),
        )
            .into_response();
    }

    // SPA fallback for /p/:id and client routes
    if let Some(index) = WebAssets::get("index.html") {
        return (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
            index.data.into_owned(),
        )
            .into_response();
    }

    (StatusCode::NOT_FOUND, "UI assets not embedded").into_response()
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = parse_args();
    if !args.vault.exists() {
        std::fs::create_dir_all(&args.vault)?;
    }
    let vault_dir = args.vault.canonicalize().unwrap_or(args.vault);
    let index_path = vault_dir.join(".praxis-workstation").join("index.db");
    let index = Arc::new(IndexDb::open(&index_path)?);

    let (pages, dbs) = scan_vault(&vault_dir)?;
    index.rebuild(&pages, &dbs)?;
    println!(
        "[praxis-workstation] indexed {} pages, {} databases from {}",
        pages.len(),
        dbs.len(),
        vault_dir.display()
    );

    let (events_tx, _) = broadcast::channel(64);
    let _watcher = match start_watcher(vault_dir.clone(), index.clone(), events_tx.clone()) {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("[praxis-workstation] watcher warning: {}", e);
            None
        }
    };

    let state = AppState {
        vault_dir,
        index,
        events_tx,
        brain_url: args.brain_url,
        http: reqwest::Client::new(),
    };

    let app = api_router(state)
        .fallback(static_handler)
        .layer(CorsLayer::permissive());

    let addr: SocketAddr = format!("{}:{}", args.bind, args.port).parse()?;
    println!(
        "[praxis-workstation] listening on http://{} (MIT License)",
        addr
    );
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
