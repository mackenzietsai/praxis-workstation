use crate::embed_client::{decode_f16_vec, encode_f16_vec, f16_to_f32};
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct VecEntry {
    pub chunk_id: String,
    pub doc_id: String,
    pub domain: String,
    pub db_id: String,
    pub dims: usize,
    pub f16_data: Vec<u16>,
}

#[derive(Default)]
struct IndexInner {
    entries: Vec<VecEntry>,
    by_chunk: HashMap<String, usize>,
    by_doc: HashMap<String, Vec<usize>>,
}

#[derive(Clone, Default)]
pub struct VectorIndex {
    inner: Arc<RwLock<IndexInner>>,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct VecHit {
    pub chunk_id: String,
    pub doc_id: String,
    pub domain: String,
    pub db_id: String,
    pub score: f32,
}

impl VectorIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.inner.read().map(|g| g.entries.len()).unwrap_or(0)
    }

    pub fn load_from_db(&self, conn: &Connection) -> rusqlite::Result<usize> {
        let mut stmt = conn.prepare(
            "SELECT chunk_id, doc_id, domain, db_id, embedding FROM chunks WHERE embedding IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |row| {
            let chunk_id: String = row.get(0)?;
            let doc_id: String = row.get(1)?;
            let domain: String = row.get(2)?;
            let db_id: String = row.get(3)?;
            let blob: Vec<u8> = row.get(4)?;
            Ok((chunk_id, doc_id, domain, db_id, blob))
        })?;

        let mut next = IndexInner::default();
        for item in rows.flatten() {
            let (chunk_id, doc_id, domain, db_id, blob) = item;
            if blob.len() < 4 || blob.len() % 2 != 0 {
                continue;
            }
            let f16_data = decode_f16_vec(&blob);
            let dims = f16_data.len();
            let idx = next.entries.len();
            next.by_chunk.insert(chunk_id.clone(), idx);
            next.by_doc.entry(doc_id.clone()).or_default().push(idx);
            next.entries.push(VecEntry {
                chunk_id,
                doc_id,
                domain,
                db_id,
                dims,
                f16_data,
            });
        }

        // Also preload migrated / extracted memory_units embeddings as `mu:<id>`
        if let Ok(mut mu_stmt) = conn.prepare(
            "SELECT id, source_doc_id, domain, db_id, embedding FROM memory_units WHERE embedding IS NOT NULL",
        ) {
            if let Ok(mu_rows) = mu_stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                ))
            }) {
                for item in mu_rows.flatten() {
                    let (mu_id, doc_id, domain, db_id, blob) = item;
                    if blob.len() < 4 || blob.len() % 2 != 0 {
                        continue;
                    }
                    let key = format!("mu:{mu_id}");
                    let f16_data = decode_f16_vec(&blob);
                    let dims = f16_data.len();
                    let idx = next.entries.len();
                    next.by_chunk.insert(key.clone(), idx);
                    if !doc_id.is_empty() {
                        next.by_doc.entry(doc_id.clone()).or_default().push(idx);
                    }
                    next.entries.push(VecEntry {
                        chunk_id: key,
                        doc_id,
                        domain,
                        db_id,
                        dims,
                        f16_data,
                    });
                }
            }
        }
        let total = next.entries.len();
        if let Ok(mut w) = self.inner.write() {
            *w = next;
        }
        Ok(total)
    }

    #[allow(dead_code)]
    pub fn upsert_f32(&self, chunk_id: String, doc_id: String, domain: String, db_id: String, vec: &[f32]) {
        let bytes = encode_f16_vec(vec);
        let f16_data = decode_f16_vec(&bytes);
        self.upsert_f16(chunk_id, doc_id, domain, db_id, f16_data);
    }

    pub fn upsert_f16(&self, chunk_id: String, doc_id: String, domain: String, db_id: String, f16_data: Vec<u16>) {
        if f16_data.is_empty() {
            return;
        }
        let dims = f16_data.len();
        if let Ok(mut w) = self.inner.write() {
            if let Some(&existing_idx) = w.by_chunk.get(&chunk_id) {
                w.entries[existing_idx] = VecEntry {
                    chunk_id,
                    doc_id,
                    domain,
                    db_id,
                    dims,
                    f16_data,
                };
            } else {
                let idx = w.entries.len();
                w.by_chunk.insert(chunk_id.clone(), idx);
                w.by_doc.entry(doc_id.clone()).or_default().push(idx);
                w.entries.push(VecEntry {
                    chunk_id,
                    doc_id,
                    domain,
                    db_id,
                    dims,
                    f16_data,
                });
            }
        }
    }

    pub fn remove_doc(&self, doc_id: &str) {
        if let Ok(mut w) = self.inner.write() {
            if let Some(indices) = w.by_doc.remove(doc_id) {
                let mut dead_chunks = Vec::new();
                for idx in indices {
                    if let Some(e) = w.entries.get_mut(idx) {
                        dead_chunks.push(std::mem::take(&mut e.chunk_id));
                        e.f16_data.clear();
                        e.dims = 0;
                    }
                }
                for cid in dead_chunks {
                    w.by_chunk.remove(&cid);
                }
            }
        }
    }

    pub fn search(
        &self,
        query_vec: &[f32],
        domains: Option<&[String]>,
        db_ids: Option<&[String]>,
        top_k: usize,
    ) -> Vec<VecHit> {
        if query_vec.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let Ok(r) = self.inner.read() else {
            return Vec::new();
        };
        let qlen = query_vec.len();
        let mut scored: Vec<(f32, usize)> = Vec::with_capacity(256);

        for (idx, e) in r.entries.iter().enumerate() {
            if e.dims != qlen || e.f16_data.is_empty() {
                continue;
            }
            if let Some(doms) = domains {
                if !doms.is_empty() && !doms.iter().any(|d| d == &e.domain) {
                    continue;
                }
            }
            if let Some(dbs) = db_ids {
                if !dbs.is_empty() && !dbs.iter().any(|d| d == &e.db_id) {
                    continue;
                }
            }
            let mut dot = 0.0f32;
            for (&h, &q) in e.f16_data.iter().zip(query_vec.iter()) {
                dot += f16_to_f32(h) * q;
            }
            if dot > 0.05 {
                scored.push((dot, idx));
            }
        }

        if scored.len() > top_k {
            scored.select_nth_unstable_by(top_k - 1, |a, b| {
                b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)
            });
            scored.truncate(top_k);
        }
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        scored
            .into_iter()
            .map(|(score, idx)| {
                let e = &r.entries[idx];
                VecHit {
                    chunk_id: e.chunk_id.clone(),
                    doc_id: e.doc_id.clone(),
                    domain: e.domain.clone(),
                    db_id: e.db_id.clone(),
                    score,
                }
            })
            .collect()
    }
}
