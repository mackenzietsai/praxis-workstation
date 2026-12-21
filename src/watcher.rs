use crate::fs_store::{scan_vault, should_skip_dir};
use crate::index_db::IndexDb;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub fn start_watcher(
    vault: PathBuf,
    index: Arc<IndexDb>,
    tx: broadcast::Sender<String>,
) -> notify::Result<RecommendedWatcher> {
    let (evt_tx, mut evt_rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            let _ = evt_tx.send(event);
        }
    })?;
    watcher.watch(&vault, RecursiveMode::Recursive)?;

    tokio::spawn(async move {
        let mut pending = false;
        let mut last_event = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        loop {
            tokio::select! {
                Some(ev) = evt_rx.recv() => {
                    let relevant = ev.paths.iter().any(|p| {
                        let skip = p.components().any(|c| should_skip_dir(&c.as_os_str().to_string_lossy()));
                        if skip { return false; }
                        let s = p.to_string_lossy();
                        s.ends_with(".md") || s.ends_with("_database.yaml") || s.ends_with("_database.yml")
                    });
                    if relevant {
                        pending = true;
                        last_event = Instant::now();
                    }
                }
                _ = tick.tick() => {
                    if pending && last_event.elapsed() >= Duration::from_millis(350) {
                        pending = false;
                        // Read-only re-index: never writes back to .md files or renames anything.
                        if let Ok((pages, dbs)) = scan_vault(&vault) {
                            if index.rebuild(&pages, &dbs).is_ok() {
                                let _ = tx.send(r#"{"type":"vault-changed"}"#.to_string());
                            }
                        }
                    }
                }
            }
        }
    });

    Ok(watcher)
}
