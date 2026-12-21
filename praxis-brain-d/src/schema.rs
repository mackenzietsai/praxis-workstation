use rusqlite::{Connection, Result};
use std::path::Path;

pub fn configure_connection(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 10000;
        PRAGMA temp_store = MEMORY;
        PRAGMA foreign_keys = OFF;
        PRAGMA cache_size = -65536;
        PRAGMA mmap_size = 1073741824;
        ",
    )
}

pub fn configure_readonly(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA busy_timeout = 10000;
        PRAGMA temp_store = MEMORY;
        PRAGMA cache_size = -32768;
        PRAGMA mmap_size = 1073741824;
        PRAGMA query_only = ON;
        ",
    )
}

pub fn init_db(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let conn = Connection::open(db_path)?;
    configure_connection(&conn)?;
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS documents (
            id              TEXT PRIMARY KEY,
            path            TEXT UNIQUE NOT NULL,
            domain          TEXT NOT NULL,
            db_id           TEXT NOT NULL DEFAULT '',
            title           TEXT NOT NULL DEFAULT '',
            kind            TEXT NOT NULL DEFAULT 'page',
            content_sha256  TEXT NOT NULL,
            mtime_ns        INTEGER NOT NULL DEFAULT 0,
            size_bytes      INTEGER NOT NULL DEFAULT 0,
            updated_at      INTEGER NOT NULL DEFAULT 0,
            tags_json       TEXT NOT NULL DEFAULT '[]',
            props_json      TEXT NOT NULL DEFAULT '{}',
            deleted         INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_docs_domain_db ON documents(domain, db_id, deleted);
        CREATE INDEX IF NOT EXISTS idx_docs_path ON documents(path);

        CREATE TABLE IF NOT EXISTS chunks (
            chunk_id        TEXT PRIMARY KEY,
            doc_id          TEXT NOT NULL,
            domain          TEXT NOT NULL,
            db_id           TEXT NOT NULL DEFAULT '',
            chunk_index     INTEGER NOT NULL,
            heading         TEXT NOT NULL DEFAULT '',
            content         TEXT NOT NULL,
            content_fts     TEXT NOT NULL,
            chunk_hash      TEXT NOT NULL,
            embedding       BLOB,
            token_est       INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_chunks_doc ON chunks(doc_id);
        CREATE INDEX IF NOT EXISTS idx_chunks_domain_db ON chunks(domain, db_id);
        CREATE INDEX IF NOT EXISTS idx_chunks_hash ON chunks(chunk_hash);

        CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
            content_fts,
            title,
            heading,
            domain,
            db_id,
            chunk_id UNINDEXED,
            doc_id UNINDEXED,
            tokenize='unicode61'
        );

        CREATE TABLE IF NOT EXISTS memory_units (
            id              TEXT PRIMARY KEY,
            domain          TEXT NOT NULL DEFAULT 'memory',
            db_id           TEXT NOT NULL DEFAULT '',
            bank_id         TEXT NOT NULL DEFAULT 'the-praxis-memory',
            fact_type       TEXT NOT NULL DEFAULT 'world',
            text            TEXT NOT NULL,
            text_fts        TEXT NOT NULL DEFAULT '',
            context         TEXT NOT NULL DEFAULT '',
            entity_names    TEXT NOT NULL DEFAULT '[]',
            source_doc_id   TEXT NOT NULL DEFAULT '',
            occurred_at     TEXT NOT NULL DEFAULT '',
            created_at      INTEGER NOT NULL DEFAULT 0,
            embedding       BLOB
        );
        CREATE INDEX IF NOT EXISTS idx_mu_domain_type ON memory_units(domain, fact_type, db_id);
        CREATE INDEX IF NOT EXISTS idx_mu_doc ON memory_units(source_doc_id);

        CREATE VIRTUAL TABLE IF NOT EXISTS memory_units_fts USING fts5(
            text_fts,
            context,
            fact_type,
            id UNINDEXED,
            domain UNINDEXED,
            db_id UNINDEXED,
            tokenize='unicode61'
        );

        CREATE TABLE IF NOT EXISTS entities (
            id              TEXT PRIMARY KEY,
            canonical_name  TEXT NOT NULL,
            entity_type     TEXT NOT NULL DEFAULT 'concept',
            domain          TEXT NOT NULL DEFAULT 'memory',
            db_id           TEXT NOT NULL DEFAULT '',
            mention_count   INTEGER NOT NULL DEFAULT 1,
            metadata_json   TEXT NOT NULL DEFAULT '{}',
            last_seen_at    INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_entities_name ON entities(canonical_name);

        CREATE TABLE IF NOT EXISTS graph_edges (
            id              TEXT PRIMARY KEY,
            from_id         TEXT NOT NULL,
            to_id           TEXT NOT NULL,
            relation_type   TEXT NOT NULL,
            weight          REAL NOT NULL DEFAULT 1.0,
            source_doc_id   TEXT NOT NULL DEFAULT '',
            domain          TEXT NOT NULL DEFAULT 'memory'
        );
        CREATE INDEX IF NOT EXISTS idx_edges_from ON graph_edges(from_id);
        CREATE INDEX IF NOT EXISTS idx_edges_to ON graph_edges(to_id);
        CREATE INDEX IF NOT EXISTS idx_edges_doc ON graph_edges(source_doc_id);

        CREATE TABLE IF NOT EXISTS skills_meta (
            slug            TEXT PRIMARY KEY,
            name            TEXT NOT NULL,
            description     TEXT NOT NULL DEFAULT '',
            category        TEXT NOT NULL DEFAULT '',
            file_path       TEXT NOT NULL,
            content_sha256  TEXT NOT NULL,
            parents_json    TEXT NOT NULL DEFAULT '[]',
            related_json    TEXT NOT NULL DEFAULT '[]',
            token_est       INTEGER NOT NULL DEFAULT 0,
            updated_at      INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS kv_meta (
            key             TEXT PRIMARY KEY,
            value           TEXT NOT NULL
        );
        ",
    )?;
    Ok(conn)
}
