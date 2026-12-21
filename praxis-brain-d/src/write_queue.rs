use crate::chunker::TextChunk;
use crate::vector_index::VectorIndex;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone)]
pub struct DocUpsertPayload {
    pub id: String,
    pub path: String,
    pub domain: String,
    pub db_id: String,
    pub title: String,
    pub kind: String,
    pub content_sha256: String,
    pub mtime_ns: i64,
    pub size_bytes: i64,
    pub updated_at: i64,
    pub tags_json: String,
    pub props_json: String,
    pub chunks: Vec<TextChunk>,
}

#[derive(Debug, Clone)]
pub struct ChunkEmbeddingUpdate {
    pub chunk_id: String,
    pub doc_id: String,
    pub domain: String,
    pub db_id: String,
    pub embedding_f16: Vec<u8>,
    pub embedding_u16: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct SkillMetaPayload {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub file_path: String,
    pub content_sha256: String,
    pub parents_json: String,
    pub related_json: String,
    pub token_est: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct MemoryUnitPayload {
    pub id: String,
    pub domain: String,
    pub db_id: String,
    pub bank_id: String,
    pub fact_type: String,
    pub text: String,
    pub text_fts: String,
    pub context: String,
    pub entity_names_json: String,
    pub source_doc_id: String,
    pub occurred_at: String,
    pub created_at: i64,
    pub embedding_f16: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct EntityPayload {
    pub id: String,
    pub canonical_name: String,
    pub entity_type: String,
    pub domain: String,
    pub db_id: String,
    pub mention_count: i64,
    pub metadata_json: String,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone)]
pub struct GraphEdgePayload {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    pub relation_type: String,
    pub weight: f64,
    pub source_doc_id: String,
    pub domain: String,
}

pub enum WriteOp {
    UpsertDoc(DocUpsertPayload),
    UpsertDocBatch(Vec<DocUpsertPayload>),
    UpdateEmbeddings(Vec<ChunkEmbeddingUpdate>),
    UpsertSkills(Vec<SkillMetaPayload>),
    UpsertRetain {
        units: Vec<MemoryUnitPayload>,
        entities: Vec<EntityPayload>,
        edges: Vec<GraphEdgePayload>,
    },
    DeleteByPath(String),
    #[allow(dead_code)]
    SetKv(String, String),
}

struct Envelope {
    op: WriteOp,
    ack: oneshot::Sender<Result<(), String>>,
}

#[derive(Clone)]
pub struct WriteQueue {
    tx: mpsc::Sender<Envelope>,
    pending: Arc<AtomicUsize>,
}

impl WriteQueue {
    pub fn spawn(mut conn: Connection, vec_idx: VectorIndex) -> Self {
        let (tx, mut rx) = mpsc::channel::<Envelope>(4096);
        let pending = Arc::new(AtomicUsize::new(0));
        let pending_bg = pending.clone();

        tokio::task::spawn_blocking(move || {
            let mut batch: Vec<Envelope> = Vec::with_capacity(64);
            while let Some(first) = rx.blocking_recv() {
                batch.push(first);
                let deadline = std::time::Instant::now() + Duration::from_millis(20);
                while batch.len() < 128 && std::time::Instant::now() < deadline {
                    match rx.try_recv() {
                        Ok(item) => batch.push(item),
                        Err(_) => break,
                    }
                }
                let drained: Vec<Envelope> = std::mem::take(&mut batch);
                let count = drained.len();
                let res = apply_batch(&mut conn, &vec_idx, &drained);
                pending_bg.fetch_sub(count, Ordering::Relaxed);
                match res {
                    Ok(()) => {
                        for env in drained {
                            let _ = env.ack.send(Ok(()));
                        }
                    }
                    Err(err) => {
                        for env in drained {
                            let _ = env.ack.send(Err(err.clone()));
                        }
                    }
                }
            }
        });

        Self { tx, pending }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.load(Ordering::Relaxed)
    }

    pub async fn submit(&self, op: WriteOp) -> Result<(), String> {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.pending.fetch_add(1, Ordering::Relaxed);
        if self.tx.send(Envelope { op, ack: ack_tx }).await.is_err() {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            return Err("write queue closed".into());
        }
        ack_rx
            .await
            .unwrap_or_else(|_| Err("write queue dropped ack".into()))
    }
}

fn apply_batch(conn: &mut Connection, vec_idx: &VectorIndex, batch: &[Envelope]) -> Result<(), String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| format!("begin immediate failed: {e}"))?;

    let mut vec_updates: Vec<(String, String, String, String, Vec<u16>)> = Vec::new();
    let mut vec_removals: Vec<String> = Vec::new();

    for env in batch {
        match &env.op {
            WriteOp::UpsertDoc(doc) => {
                upsert_one_doc(&tx, doc, &mut vec_updates, &mut vec_removals)?;
            }
            WriteOp::UpsertDocBatch(docs) => {
                for doc in docs {
                    upsert_one_doc(&tx, doc, &mut vec_updates, &mut vec_removals)?;
                }
            }
            WriteOp::UpdateEmbeddings(items) => {
                let mut st = tx
                    .prepare_cached("UPDATE chunks SET embedding = ?1 WHERE chunk_id = ?2")
                    .map_err(|e| e.to_string())?;
                for u in items {
                    st.execute(params![&u.embedding_f16, &u.chunk_id])
                        .map_err(|e| e.to_string())?;
                    vec_updates.push((
                        u.chunk_id.clone(),
                        u.doc_id.clone(),
                        u.domain.clone(),
                        u.db_id.clone(),
                        u.embedding_u16.clone(),
                    ));
                }
            }
            WriteOp::UpsertSkills(items) => {
                let mut st = tx
                    .prepare_cached(
                        "INSERT INTO skills_meta (slug, name, description, category, file_path, content_sha256, parents_json, related_json, token_est, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                         ON CONFLICT(slug) DO UPDATE SET
                            name=excluded.name,
                            description=excluded.description,
                            category=excluded.category,
                            file_path=excluded.file_path,
                            content_sha256=excluded.content_sha256,
                            parents_json=excluded.parents_json,
                            related_json=excluded.related_json,
                            token_est=excluded.token_est,
                            updated_at=excluded.updated_at",
                    )
                    .map_err(|e| e.to_string())?;
                for s in items {
                    st.execute(params![
                        &s.slug,
                        &s.name,
                        &s.description,
                        &s.category,
                        &s.file_path,
                        &s.content_sha256,
                        &s.parents_json,
                        &s.related_json,
                        s.token_est,
                        s.updated_at,
                    ])
                    .map_err(|e| e.to_string())?;
                }
            }
            WriteOp::UpsertRetain {
                units,
                entities,
                edges,
            } => {
                let mut st_mu = tx
                    .prepare_cached(
                        "INSERT INTO memory_units (id, domain, db_id, bank_id, fact_type, text, text_fts, context, entity_names, source_doc_id, occurred_at, created_at, embedding)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                         ON CONFLICT(id) DO UPDATE SET
                            text=excluded.text,
                            text_fts=excluded.text_fts,
                            context=excluded.context,
                            entity_names=excluded.entity_names,
                            embedding=COALESCE(excluded.embedding, memory_units.embedding)",
                    )
                    .map_err(|e| e.to_string())?;
                let mut st_mu_del = tx
                    .prepare_cached("DELETE FROM memory_units_fts WHERE id = ?1")
                    .map_err(|e| e.to_string())?;
                let mut st_mu_fts = tx
                    .prepare_cached(
                        "INSERT INTO memory_units_fts (text_fts, context, fact_type, id, domain, db_id)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    )
                    .map_err(|e| e.to_string())?;
                for mu in units {
                    st_mu
                        .execute(params![
                            &mu.id,
                            &mu.domain,
                            &mu.db_id,
                            &mu.bank_id,
                            &mu.fact_type,
                            &mu.text,
                            &mu.text_fts,
                            &mu.context,
                            &mu.entity_names_json,
                            &mu.source_doc_id,
                            &mu.occurred_at,
                            mu.created_at,
                            &mu.embedding_f16,
                        ])
                        .map_err(|e| e.to_string())?;
                    st_mu_del.execute(params![&mu.id]).map_err(|e| e.to_string())?;
                    st_mu_fts
                        .execute(params![
                            &mu.text_fts,
                            &mu.context,
                            &mu.fact_type,
                            &mu.id,
                            &mu.domain,
                            &mu.db_id,
                        ])
                        .map_err(|e| e.to_string())?;
                }

                let mut st_ent = tx
                    .prepare_cached(
                        "INSERT INTO entities (id, canonical_name, entity_type, domain, db_id, mention_count, metadata_json, last_seen_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(id) DO UPDATE SET
                            mention_count=entities.mention_count + excluded.mention_count,
                            last_seen_at=excluded.last_seen_at",
                    )
                    .map_err(|e| e.to_string())?;
                for ent in entities {
                    st_ent
                        .execute(params![
                            &ent.id,
                            &ent.canonical_name,
                            &ent.entity_type,
                            &ent.domain,
                            &ent.db_id,
                            ent.mention_count,
                            &ent.metadata_json,
                            ent.last_seen_at,
                        ])
                        .map_err(|e| e.to_string())?;
                }

                let mut st_edge = tx
                    .prepare_cached(
                        "INSERT INTO graph_edges (id, from_id, to_id, relation_type, weight, source_doc_id, domain)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(id) DO UPDATE SET weight=excluded.weight",
                    )
                    .map_err(|e| e.to_string())?;
                for edge in edges {
                    st_edge
                        .execute(params![
                            &edge.id,
                            &edge.from_id,
                            &edge.to_id,
                            &edge.relation_type,
                            edge.weight,
                            &edge.source_doc_id,
                            &edge.domain,
                        ])
                        .map_err(|e| e.to_string())?;
                }
            }
            WriteOp::DeleteByPath(path) => {
                let doc_id: Option<String> = tx
                    .query_row(
                        "SELECT id FROM documents WHERE path = ?1",
                        params![path],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(id) = doc_id {
                    tx.execute("DELETE FROM chunks_fts WHERE doc_id = ?1", params![&id])
                        .map_err(|e| e.to_string())?;
                    tx.execute("DELETE FROM chunks WHERE doc_id = ?1", params![&id])
                        .map_err(|e| e.to_string())?;
                    tx.execute("UPDATE documents SET deleted = 1 WHERE id = ?1", params![&id])
                        .map_err(|e| e.to_string())?;
                    vec_removals.push(id);
                }
            }
            WriteOp::SetKv(k, v) => {
                tx.execute(
                    "INSERT INTO kv_meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![k, v],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    tx.commit().map_err(|e| format!("commit failed: {e}"))?;

    for doc_id in vec_removals {
        vec_idx.remove_doc(&doc_id);
    }
    for (chunk_id, doc_id, domain, db_id, u16s) in vec_updates {
        vec_idx.upsert_f16(chunk_id, doc_id, domain, db_id, u16s);
    }

    Ok(())
}

fn upsert_one_doc(
    tx: &rusqlite::Transaction<'_>,
    doc: &DocUpsertPayload,
    vec_updates: &mut Vec<(String, String, String, String, Vec<u16>)>,
    vec_removals: &mut Vec<String>,
) -> Result<(), String> {
    let mut existing_emb: HashMap<String, Vec<u8>> = HashMap::new();
    {
        let mut st = tx
            .prepare_cached(
                "SELECT chunk_hash, embedding FROM chunks WHERE doc_id = ?1 AND embedding IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![&doc.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            existing_emb.insert(r.0, r.1);
        }
    }

    tx.execute("DELETE FROM chunks_fts WHERE doc_id = ?1", params![&doc.id])
        .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM chunks WHERE doc_id = ?1", params![&doc.id])
        .map_err(|e| e.to_string())?;

    tx.execute(
        "INSERT INTO documents (id, path, domain, db_id, title, kind, content_sha256, mtime_ns, size_bytes, updated_at, tags_json, props_json, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0)
         ON CONFLICT(path) DO UPDATE SET
            id=excluded.id,
            domain=excluded.domain,
            db_id=excluded.db_id,
            title=excluded.title,
            kind=excluded.kind,
            content_sha256=excluded.content_sha256,
            mtime_ns=excluded.mtime_ns,
            size_bytes=excluded.size_bytes,
            updated_at=excluded.updated_at,
            tags_json=excluded.tags_json,
            props_json=excluded.props_json,
            deleted=0",
        params![
            &doc.id,
            &doc.path,
            &doc.domain,
            &doc.db_id,
            &doc.title,
            &doc.kind,
            &doc.content_sha256,
            doc.mtime_ns,
            doc.size_bytes,
            doc.updated_at,
            &doc.tags_json,
            &doc.props_json,
        ],
    )
    .map_err(|e| e.to_string())?;

    vec_removals.push(doc.id.clone());

    let mut ins_chunk = tx
        .prepare_cached(
            "INSERT INTO chunks (chunk_id, doc_id, domain, db_id, chunk_index, heading, content, content_fts, chunk_hash, embedding, token_est)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .map_err(|e| e.to_string())?;
    let mut ins_fts = tx
        .prepare_cached(
            "INSERT INTO chunks_fts (content_fts, title, heading, domain, db_id, chunk_id, doc_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .map_err(|e| e.to_string())?;

    for ch in &doc.chunks {
        let chunk_id = format!("{}#{}", doc.id, ch.chunk_index);
        let reused_blob = existing_emb.get(&ch.chunk_hash).cloned();
        if let Some(ref b) = reused_blob {
            let u16s = crate::embed_client::decode_f16_vec(b);
            vec_updates.push((
                chunk_id.clone(),
                doc.id.clone(),
                doc.domain.clone(),
                doc.db_id.clone(),
                u16s,
            ));
        }
        ins_chunk
            .execute(params![
                &chunk_id,
                &doc.id,
                &doc.domain,
                &doc.db_id,
                ch.chunk_index as i64,
                &ch.heading,
                &ch.content,
                &ch.content_fts,
                &ch.chunk_hash,
                reused_blob,
                ch.token_est as i64,
            ])
            .map_err(|e| e.to_string())?;

        ins_fts
            .execute(params![
                &ch.content_fts,
                &doc.title,
                &ch.heading,
                &doc.domain,
                &doc.db_id,
                &chunk_id,
                &doc.id,
            ])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
