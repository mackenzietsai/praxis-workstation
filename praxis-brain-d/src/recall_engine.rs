use crate::chunker::build_safe_fts5_query;
use crate::embed_client::EmbedClient;
use crate::schema::configure_readonly;
use crate::vector_index::VectorIndex;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct RecallRequest {
    pub query: String,
    #[serde(default)]
    pub domains: Option<Vec<String>>,
    #[serde(default)]
    pub db_ids: Option<Vec<String>>,
    #[serde(default)]
    pub fact_types: Option<Vec<String>>,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub include_chunks: Option<bool>,
}

fn default_limit() -> usize {
    12
}

#[derive(Debug, Clone, Serialize)]
pub struct RecallHit {
    pub item_id: String,
    pub doc_id: String,
    pub domain: String,
    pub db_id: String,
    pub kind: String, // "chunk" | "memory_unit"
    pub title: String,
    pub heading: String,
    pub path: String,
    pub content: String,
    pub fact_type: String,
    pub occurred_at: String,
    pub rrf_score: f64,
    pub channels: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecallResponse {
    pub query: String,
    pub hits: Vec<RecallHit>,
    pub elapsed_ms: u64,
    pub vector_used: bool,
}

#[derive(Clone)]
pub struct RecallEngine {
    db_path: PathBuf,
    vec_idx: VectorIndex,
    embed: EmbedClient,
}

struct CandidateMeta {
    doc_id: String,
    domain: String,
    db_id: String,
    kind: String,
    title: String,
    heading: String,
    path: String,
    content: String,
    fact_type: String,
    occurred_at: String,
    rrf_score: f64,
    channels: Vec<String>,
}

impl RecallEngine {
    pub fn new(db_path: PathBuf, vec_idx: VectorIndex, embed: EmbedClient) -> Self {
        Self {
            db_path,
            vec_idx,
            embed,
        }
    }

    pub async fn recall(&self, req: RecallRequest) -> Result<RecallResponse, String> {
        let t0 = std::time::Instant::now();
        let limit = req.limit.clamp(1, 100);
        let q = req.query.trim().to_string();
        if q.is_empty() {
            return Ok(RecallResponse {
                query: q,
                hits: vec![],
                elapsed_ms: 0,
                vector_used: false,
            });
        }

        // Way 1: Dense Vector Semantic Search (if embed API configured & vector index non-empty)
        let mut vector_used = false;
        let vec_hits = if self.vec_idx.len() > 0 && self.embed.is_configured() {
            match self.embed.embed_batch(std::slice::from_ref(&q)).await {
                Ok(mut embs) if !embs.is_empty() => {
                    vector_used = true;
                    let qvec = embs.remove(0);
                    self.vec_idx.search(
                        &qvec,
                        req.domains.as_deref(),
                        req.db_ids.as_deref(),
                        limit * 3,
                    )
                }
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        // Ways 2, 3, 4 run on read-only WAL SQLite connection cleanly in blocking pool
        let db_path = self.db_path.clone();
        let req_clone = req.clone();
        let hits = tokio::task::spawn_blocking(move || -> Result<Vec<RecallHit>, String> {
            let conn = Connection::open_with_flags(
                &db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|e| format!("open db failed: {e}"))?;
            configure_readonly(&conn).map_err(|e| e.to_string())?;

            let mut candidates: HashMap<String, CandidateMeta> = HashMap::new();
            let k_rrf = 60.0f64;

            let mut add_hit = |item_id: String,
                               meta: CandidateMeta,
                               channel: &str,
                               rank_0: usize| {
                let add_score = 1.0f64 / (k_rrf + (rank_0 as f64) + 1.0);
                candidates
                    .entry(item_id)
                    .and_modify(|existing| {
                        existing.rrf_score += add_score;
                        if !existing.channels.iter().any(|c| c == channel) {
                            existing.channels.push(channel.to_string());
                        }
                    })
                    .or_insert_with(|| {
                        let mut m = meta;
                        m.rrf_score = add_score;
                        m.channels = vec![channel.to_string()];
                        m
                    });
            };

            let allow_partition = |dom: &str, db: &str, ft: &str| -> bool {
                if let Some(ref doms) = req_clone.domains {
                    if !doms.is_empty() && !doms.iter().any(|d| d == dom) {
                        return false;
                    }
                }
                if let Some(ref dbs) = req_clone.db_ids {
                    if !dbs.is_empty() && !dbs.iter().any(|d| d == db) {
                        return false;
                    }
                }
                if let Some(ref fts) = req_clone.fact_types {
                    if !fts.is_empty() && !ft.is_empty() && !fts.iter().any(|f| f == ft) {
                        return false;
                    }
                }
                true
            };

            // Hydrate Way 1: Vector hits (chunks and memory_units prefixed with `mu:`)
            if !vec_hits.is_empty() {
                let mut st = conn
                    .prepare_cached(
                        "SELECT c.doc_id, c.domain, c.db_id, c.heading, c.content, d.title, d.path
                         FROM chunks c
                         LEFT JOIN documents d ON d.id = c.doc_id
                         WHERE c.chunk_id = ?1",
                    )
                    .map_err(|e| e.to_string())?;
                let mut st_mu_vec = conn
                    .prepare_cached(
                        "SELECT m.domain, m.db_id, m.fact_type, m.text, m.context, m.source_doc_id, m.occurred_at, d.path, d.title
                         FROM memory_units m
                         LEFT JOIN documents d ON d.id = m.source_doc_id
                         WHERE m.id = ?1",
                    )
                    .map_err(|e| e.to_string())?;
                for (rank, vh) in vec_hits.iter().enumerate() {
                    if let Some(mu_id) = vh.chunk_id.strip_prefix("mu:") {
                        if let Ok(row) = st_mu_vec.query_row(params![mu_id], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, String>(5)?,
                                r.get::<_, String>(6)?,
                                r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                                r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                            ))
                        }) {
                            if !allow_partition(&row.0, &row.1, &row.2) {
                                continue;
                            }
                            add_hit(
                                vh.chunk_id.clone(),
                                CandidateMeta {
                                    doc_id: row.5,
                                    domain: row.0,
                                    db_id: row.1,
                                    kind: "memory_unit".into(),
                                    title: if row.8.is_empty() { row.4.clone() } else { row.8 },
                                    heading: row.4,
                                    path: row.7,
                                    content: row.3,
                                    fact_type: row.2,
                                    occurred_at: row.6,
                                    rrf_score: 0.0,
                                    channels: vec![],
                                },
                                "vector",
                                rank,
                            );
                        }
                    } else if let Ok(row) = st.query_row(params![&vh.chunk_id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                            r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                        ))
                    }) {
                        add_hit(
                            vh.chunk_id.clone(),
                            CandidateMeta {
                                doc_id: row.0,
                                domain: row.1,
                                db_id: row.2,
                                kind: "chunk".into(),
                                title: row.5,
                                heading: row.3,
                                path: row.6,
                                content: row.4,
                                fact_type: String::new(),
                                occurred_at: String::new(),
                                rrf_score: 0.0,
                                channels: vec![],
                            },
                            "vector",
                            rank,
                        );
                    }
                }
            }

            // Way 2: BM25 Lexical FTS5 on chunks_fts and memory_units_fts
            if let Some(fts_q) = build_safe_fts5_query(&req_clone.query) {
                let mut st_fts = conn
                    .prepare_cached(
                        "SELECT f.chunk_id, f.doc_id, f.domain, f.db_id, f.title, f.heading, c.content, d.path
                         FROM chunks_fts f
                         JOIN chunks c ON c.chunk_id = f.chunk_id
                         LEFT JOIN documents d ON d.id = f.doc_id
                         WHERE chunks_fts MATCH ?1
                         ORDER BY bm25(chunks_fts)
                         LIMIT ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = st_fts
                    .query_map(params![&fts_q, (limit * 4) as i64], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                let mut rank = 0usize;
                for row in rows.flatten() {
                    if !allow_partition(&row.2, &row.3, "") {
                        continue;
                    }
                    add_hit(
                        row.0,
                        CandidateMeta {
                            doc_id: row.1,
                            domain: row.2,
                            db_id: row.3,
                            kind: "chunk".into(),
                            title: row.4,
                            heading: row.5,
                            path: row.7,
                            content: row.6,
                            fact_type: String::new(),
                            occurred_at: String::new(),
                            rrf_score: 0.0,
                            channels: vec![],
                        },
                        "bm25",
                        rank,
                    );
                    rank += 1;
                }

                // Way 3: Structured memory_units_fts
                let mut st_mu = conn
                    .prepare_cached(
                        "SELECT m.id, m.domain, m.db_id, m.fact_type, m.text, m.context, m.source_doc_id, m.occurred_at, d.path, d.title
                         FROM memory_units_fts mf
                         JOIN memory_units m ON m.id = mf.id
                         LEFT JOIN documents d ON d.id = m.source_doc_id
                         WHERE memory_units_fts MATCH ?1
                         ORDER BY bm25(memory_units_fts)
                         LIMIT ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let mu_rows = st_mu
                    .query_map(params![&fts_q, (limit * 4) as i64], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, String>(7)?,
                            r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                            r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                let mut mu_rank = 0usize;
                for row in mu_rows.flatten() {
                    if !allow_partition(&row.1, &row.2, &row.3) {
                        continue;
                    }
                    add_hit(
                        format!("mu:{}", row.0),
                        CandidateMeta {
                            doc_id: row.6,
                            domain: row.1,
                            db_id: row.2,
                            kind: "memory_unit".into(),
                            title: if row.9.is_empty() { row.5.clone() } else { row.9 },
                            heading: row.5,
                            path: row.8,
                            content: row.4,
                            fact_type: row.3,
                            occurred_at: row.7,
                            rrf_score: 0.0,
                            channels: vec![],
                        },
                        "memory_unit",
                        mu_rank,
                    );
                    mu_rank += 1;
                }
            }

            // Way 4: Entity & 1-2 Hop Graph Edge Traversal
            let mut matched_entity_ids: Vec<String> = Vec::new();
            let q_lower = req_clone.query.to_ascii_lowercase();
            {
                let mut st_ent = conn
                    .prepare_cached("SELECT id, canonical_name, domain, db_id FROM entities")
                    .map_err(|e| e.to_string())?;
                let rows = st_ent
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                for row in rows.flatten() {
                    if row.1.len() >= 2
                        && (q_lower.contains(&row.1.to_ascii_lowercase())
                            || req_clone.query.contains(&row.1))
                        && allow_partition(&row.2, &row.3, "")
                    {
                        matched_entity_ids.push(row.0);
                        if matched_entity_ids.len() >= 12 {
                            break;
                        }
                    }
                }
            }

            if !matched_entity_ids.is_empty() {
                let mut frontier: HashSet<String> = matched_entity_ids.into_iter().collect();
                let mut visited_docs: HashSet<String> = HashSet::new();
                let mut st_edges = conn
                    .prepare_cached(
                        "SELECT to_id, source_doc_id FROM graph_edges WHERE from_id = ?1
                         UNION
                         SELECT from_id, source_doc_id FROM graph_edges WHERE to_id = ?1
                         LIMIT 32",
                    )
                    .map_err(|e| e.to_string())?;
                for _hop in 0..2 {
                    let mut next_frontier: HashSet<String> = HashSet::new();
                    for node in &frontier {
                        if let Ok(rows) = st_edges.query_map(params![node], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                        }) {
                            for (nbr, src_doc) in rows.flatten() {
                                next_frontier.insert(nbr);
                                if !src_doc.is_empty() {
                                    visited_docs.insert(src_doc);
                                }
                            }
                        }
                    }
                    frontier = next_frontier;
                    if frontier.is_empty() || visited_docs.len() >= limit * 2 {
                        break;
                    }
                }

                if !visited_docs.is_empty() {
                    let mut st_doc = conn
                        .prepare_cached(
                            "SELECT c.chunk_id, c.doc_id, c.domain, c.db_id, c.heading, c.content, d.title, d.path
                             FROM chunks c
                             JOIN documents d ON d.id = c.doc_id
                             WHERE c.doc_id = ?1
                             ORDER BY c.chunk_index ASC
                             LIMIT 2",
                        )
                        .map_err(|e| e.to_string())?;
                    let mut gr_rank = 0usize;
                    for doc_id in visited_docs {
                        if let Ok(rows) = st_doc.query_map(params![&doc_id], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, String>(5)?,
                                r.get::<_, String>(6)?,
                                r.get::<_, String>(7)?,
                            ))
                        }) {
                            for row in rows.flatten() {
                                if !allow_partition(&row.2, &row.3, "") {
                                    continue;
                                }
                                add_hit(
                                    row.0,
                                    CandidateMeta {
                                        doc_id: row.1,
                                        domain: row.2,
                                        db_id: row.3,
                                        kind: "chunk".into(),
                                        title: row.6,
                                        heading: row.4,
                                        path: row.7,
                                        content: row.5,
                                        fact_type: String::new(),
                                        occurred_at: String::new(),
                                        rrf_score: 0.0,
                                        channels: vec![],
                                    },
                                    "graph",
                                    gr_rank,
                                );
                                gr_rank += 1;
                            }
                        }
                    }
                }
            }

            let mut out: Vec<RecallHit> = candidates
                .into_iter()
                .filter(|(_, m)| {
                    req_clone.include_chunks.unwrap_or(true) || m.kind != "chunk"
                })
                .map(|(item_id, m)| RecallHit {
                    item_id,
                    doc_id: m.doc_id,
                    domain: m.domain,
                    db_id: m.db_id,
                    kind: m.kind,
                    title: m.title,
                    heading: m.heading,
                    path: m.path,
                    content: m.content,
                    fact_type: m.fact_type,
                    occurred_at: m.occurred_at,
                    rrf_score: m.rrf_score,
                    channels: m.channels,
                })
                .collect();

            out.sort_by(|a, b| {
                b.rrf_score
                    .partial_cmp(&a.rrf_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            out.truncate(limit);
            Ok(out)
        })
        .await
        .map_err(|e| format!("join error: {e}"))??;

        Ok(RecallResponse {
            query: q,
            hits,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            vector_used,
        })
    }
}
