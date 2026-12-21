use crate::models::{BacklinkItem, DatabaseSchema, PageMeta, SearchHit};
use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub struct IndexDb {
    conn: Mutex<Connection>,
}

fn wikilink_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[\[([^\]|]+)(?:\|[^\]]+)?\]\]").unwrap())
}

impl IndexDb {
    pub fn open(index_path: &Path) -> Result<Self> {
        if let Some(parent) = index_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(index_path)?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS pages (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                rel_path TEXT NOT NULL,
                abs_path TEXT NOT NULL,
                icon TEXT NOT NULL DEFAULT '',
                cover TEXT NOT NULL DEFAULT '',
                parent_id TEXT,
                database_id TEXT,
                sort_key TEXT NOT NULL DEFAULT 'a0',
                tags_json TEXT NOT NULL DEFAULT '[]',
                favorite INTEGER NOT NULL DEFAULT 0,
                full_width INTEGER NOT NULL DEFAULT 0,
                external_managed INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0,
                properties_json TEXT NOT NULL DEFAULT '{}',
                word_count INTEGER NOT NULL DEFAULT 0,
                body TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS databases (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                rel_path TEXT NOT NULL,
                schema_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS links (
                src_id TEXT NOT NULL,
                target_text TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_links_target ON links(target_text);

            CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(
                id UNINDEXED,
                title,
                tags,
                body
            );
            "#,
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn rebuild(&self, pages: &[(PageMeta, String)], dbs: &[DatabaseSchema]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM pages", [])?;
        tx.execute("DELETE FROM databases", [])?;
        tx.execute("DELETE FROM links", [])?;
        tx.execute("DELETE FROM pages_fts", [])?;

        for db in dbs {
            tx.execute(
                "INSERT OR REPLACE INTO databases (id, title, rel_path, schema_json) VALUES (?1, ?2, ?3, ?4)",
                params![db.id, db.title, db.rel_path, serde_json::to_string(db)?],
            )?;
        }

        let re = wikilink_re();
        for (meta, body) in pages {
            tx.execute(
                r#"INSERT OR REPLACE INTO pages
                   (id, title, rel_path, abs_path, icon, cover, parent_id, database_id, sort_key,
                    tags_json, favorite, full_width, external_managed, created_at, updated_at,
                    properties_json, word_count, body)
                   VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)"#,
                params![
                    meta.id,
                    meta.title,
                    meta.rel_path,
                    meta.abs_path,
                    meta.icon,
                    meta.cover,
                    meta.parent_id,
                    meta.database_id,
                    meta.sort_key,
                    serde_json::to_string(&meta.tags)?,
                    meta.favorite as i64,
                    meta.full_width as i64,
                    meta.external_managed as i64,
                    meta.created_at,
                    meta.updated_at,
                    serde_json::to_string(&meta.properties)?,
                    meta.word_count as i64,
                    body,
                ],
            )?;
            tx.execute(
                "INSERT INTO pages_fts (id, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
                params![meta.id, meta.title, meta.tags.join(" "), body],
            )?;
            for cap in re.captures_iter(body) {
                if let Some(m) = cap.get(1) {
                    tx.execute(
                        "INSERT INTO links (src_id, target_text) VALUES (?1, ?2)",
                        params![meta.id, m.as_str().trim().to_lowercase()],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_page(&self, meta: &PageMeta, body: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            r#"INSERT OR REPLACE INTO pages
               (id, title, rel_path, abs_path, icon, cover, parent_id, database_id, sort_key,
                tags_json, favorite, full_width, external_managed, created_at, updated_at,
                properties_json, word_count, body)
               VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)"#,
            params![
                meta.id,
                meta.title,
                meta.rel_path,
                meta.abs_path,
                meta.icon,
                meta.cover,
                meta.parent_id,
                meta.database_id,
                meta.sort_key,
                serde_json::to_string(&meta.tags)?,
                meta.favorite as i64,
                meta.full_width as i64,
                meta.external_managed as i64,
                meta.created_at,
                meta.updated_at,
                serde_json::to_string(&meta.properties)?,
                meta.word_count as i64,
                body,
            ],
        )?;
        tx.execute("DELETE FROM pages_fts WHERE id = ?1", params![meta.id])?;
        tx.execute(
            "INSERT INTO pages_fts (id, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            params![meta.id, meta.title, meta.tags.join(" "), body],
        )?;
        tx.execute("DELETE FROM links WHERE src_id = ?1", params![meta.id])?;
        for cap in wikilink_re().captures_iter(body) {
            if let Some(m) = cap.get(1) {
                tx.execute(
                    "INSERT INTO links (src_id, target_text) VALUES (?1, ?2)",
                    params![meta.id, m.as_str().trim().to_lowercase()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_page(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM pages WHERE id = ?1", params![id])?;
        conn.execute("DELETE FROM pages_fts WHERE id = ?1", params![id])?;
        conn.execute("DELETE FROM links WHERE src_id = ?1", params![id])?;
        Ok(())
    }

    pub fn upsert_database(&self, db: &DatabaseSchema) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO databases (id, title, rel_path, schema_json) VALUES (?1, ?2, ?3, ?4)",
            params![db.id, db.title, db.rel_path, serde_json::to_string(db)?],
        )?;
        Ok(())
    }

    pub fn list_pages(&self) -> Result<Vec<PageMeta>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, rel_path, abs_path, icon, cover, parent_id, database_id, sort_key,
                    tags_json, favorite, full_width, external_managed, created_at, updated_at,
                    properties_json, word_count
             FROM pages ORDER BY favorite DESC, sort_key ASC, lower(title) ASC",
        )?;
        let rows = stmt.query_map([], row_to_meta)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_page(&self, id: &str) -> Result<Option<(PageMeta, String, Vec<BacklinkItem>)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, rel_path, abs_path, icon, cover, parent_id, database_id, sort_key,
                    tags_json, favorite, full_width, external_managed, created_at, updated_at,
                    properties_json, word_count, body
             FROM pages WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let meta = row_to_meta(row)?;
        let body: String = row.get(17)?;
        let title_lower = meta.title.to_lowercase();
        let stem_lower = Path::new(&meta.rel_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let id_lower = meta.id.to_lowercase();

        let mut bl_stmt = conn.prepare(
            "SELECT DISTINCT p.id, p.title, p.icon, p.rel_path
             FROM links l JOIN pages p ON p.id = l.src_id
             WHERE l.src_id != ?1 AND (l.target_text = ?2 OR l.target_text = ?3 OR l.target_text = ?4)
             ORDER BY lower(p.title) ASC",
        )?;
        let bl_rows = bl_stmt.query_map(params![id, title_lower, stem_lower, id_lower], |r| {
            Ok(BacklinkItem {
                id: r.get(0)?,
                title: r.get(1)?,
                icon: r.get(2)?,
                rel_path: r.get(3)?,
            })
        })?;
        let mut backlinks = Vec::new();
        for b in bl_rows {
            backlinks.push(b?);
        }
        Ok(Some((meta, body, backlinks)))
    }

    pub fn list_databases(&self) -> Result<Vec<DatabaseSchema>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT schema_json FROM databases ORDER BY lower(title) ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            if let Ok(db) = serde_json::from_str::<DatabaseSchema>(&r?) {
                out.push(db);
            }
        }
        Ok(out)
    }

    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let conn = self.conn.lock().unwrap();
        let trimmed = q.trim();
        if trimmed.is_empty() {
            let mut stmt = conn.prepare(
                "SELECT id, title, icon, rel_path, substr(body, 1, 140)
                 FROM pages ORDER BY updated_at DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit as i64], |r| {
                Ok(SearchHit {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    icon: r.get(2)?,
                    rel_path: r.get(3)?,
                    snippet: r.get::<_, String>(4)?.replace('\n', " "),
                    source: "local".to_string(),
                    score: 1.0,
                })
            })?;
            return rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into);
        }

        // Safe FTS5 prefix query with fallback to LIKE for CJK/punctuation strings
        let fts_query: String = trimmed
            .split_whitespace()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");

        let mut hits = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT p.id, p.title, p.icon, p.rel_path,
                    snippet(pages_fts, 3, '', '', '…', 18),
                    bm25(pages_fts)
             FROM pages_fts JOIN pages p ON p.id = pages_fts.id
             WHERE pages_fts MATCH ?1
             ORDER BY bm25(pages_fts)
             LIMIT ?2",
        ) {
            if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
                Ok(SearchHit {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    icon: r.get(2)?,
                    rel_path: r.get(3)?,
                    snippet: r.get::<_, String>(4)?.replace('\n', " "),
                    source: "fts5".to_string(),
                    score: -r.get::<_, f64>(5)?,
                })
            }) {
                for r in rows.flatten() {
                    hits.push(r);
                }
            }
        }

        if hits.is_empty() {
            let pat = format!("%{}%", trimmed);
            let mut stmt = conn.prepare(
                "SELECT id, title, icon, rel_path, substr(body, 1, 140)
                 FROM pages
                 WHERE title LIKE ?1 OR body LIKE ?1 OR tags_json LIKE ?1
                 ORDER BY updated_at DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![pat, limit as i64], |r| {
                Ok(SearchHit {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    icon: r.get(2)?,
                    rel_path: r.get(3)?,
                    snippet: r.get::<_, String>(4)?.replace('\n', " "),
                    source: "like".to_string(),
                    score: 0.5,
                })
            })?;
            for r in rows.flatten() {
                hits.push(r);
            }
        }
        Ok(hits)
    }

    pub fn counts(&self) -> Result<(usize, usize)> {
        let conn = self.conn.lock().unwrap();
        let pc: i64 = conn.query_row("SELECT COUNT(*) FROM pages", [], |r| r.get(0))?;
        let dc: i64 = conn.query_row("SELECT COUNT(*) FROM databases", [], |r| r.get(0))?;
        Ok((pc as usize, dc as usize))
    }
}

fn row_to_meta(r: &rusqlite::Row<'_>) -> rusqlite::Result<PageMeta> {
    let tags_json: String = r.get(9)?;
    let props_json: String = r.get(15)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    let properties: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&props_json).unwrap_or_default();
    Ok(PageMeta {
        id: r.get(0)?,
        title: r.get(1)?,
        rel_path: r.get(2)?,
        abs_path: r.get(3)?,
        icon: r.get(4)?,
        cover: r.get(5)?,
        parent_id: r.get(6)?,
        database_id: r.get(7)?,
        sort_key: r.get(8)?,
        tags,
        favorite: r.get::<_, i64>(10)? != 0,
        full_width: r.get::<_, i64>(11)? != 0,
        external_managed: r.get::<_, i64>(12)? != 0,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
        properties,
        word_count: r.get::<_, i64>(16)? as usize,
    })
}
