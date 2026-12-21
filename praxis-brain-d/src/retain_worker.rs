use crate::chunker::tokenize_for_fts;
use crate::embed_client::{encode_f16_vec, EmbedClient};
use crate::frontmatter::sha256_hex;
use crate::write_queue::{EntityPayload, GraphEdgePayload, MemoryUnitPayload, WriteOp, WriteQueue};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct RetainJob {
    pub doc_id: String,
    pub domain: String,
    pub db_id: String,
    pub title: String,
    pub content: String,
    pub context: String,
}

#[derive(Clone)]
pub struct RetainWorker {
    tx: mpsc::Sender<RetainJob>,
}

#[derive(Serialize)]
struct ChatReq<'a> {
    model: &'a str,
    temperature: f32,
    messages: Vec<ChatMsg<'a>>,
    response_format: serde_json::Value,
}

#[derive(Serialize)]
struct ChatMsg<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResp {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMsgOut,
}

#[derive(Deserialize)]
struct ChatMsgOut {
    content: String,
}

#[derive(Deserialize, Default)]
struct RetainExtracted {
    #[serde(default)]
    facts: Vec<ExtractedFact>,
    #[serde(default)]
    entities: Vec<ExtractedEntity>,
    #[serde(default)]
    edges: Vec<ExtractedEdge>,
}

#[derive(Deserialize)]
struct ExtractedFact {
    #[serde(default = "default_fact_type")]
    fact_type: String,
    text: String,
    #[serde(default)]
    occurred_at: String,
    #[serde(default)]
    entities: Vec<String>,
}

#[derive(Deserialize)]
struct ExtractedEntity {
    name: String,
    #[serde(default = "default_ent_type")]
    entity_type: String,
}

#[derive(Deserialize)]
struct ExtractedEdge {
    from: String,
    to: String,
    relation: String,
}

fn default_fact_type() -> String {
    "world".into()
}
fn default_ent_type() -> String {
    "concept".into()
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl RetainWorker {
    pub fn spawn(
        llm_base_url: String,
        llm_api_key: String,
        llm_model: String,
        embed: EmbedClient,
        wq: WriteQueue,
    ) -> Self {
        let (tx, mut rx) = mpsc::channel::<RetainJob>(512);
        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| Client::new());

        tokio::spawn(async move {
            let base = llm_base_url.trim_end_matches('/').to_string();
            while let Some(job) = rx.recv().await {
                if llm_api_key.trim().is_empty() || base.is_empty() || job.content.trim().len() < 16 {
                    continue;
                }
                let _ = process_retain_job(&http, &base, &llm_api_key, &llm_model, &embed, &wq, job).await;
            }
        });

        Self { tx }
    }

    pub async fn enqueue(&self, job: RetainJob) -> bool {
        self.tx.try_send(job).is_ok()
    }
}

pub async fn process_retain_job(
    http: &Client,
    llm_base_url: &str,
    llm_api_key: &str,
    llm_model: &str,
    embed: &EmbedClient,
    wq: &WriteQueue,
    job: RetainJob,
) -> Result<usize, String> {
    let snippet: String = job.content.chars().take(6000).collect();
    let sys_prompt = "Extract durable factual memory units, named entities, and directed causal/semantic relations as strict JSON: {\"facts\":[{\"fact_type\":\"world|experience|observation\",\"text\":\"...\",\"occurred_at\":\"YYYY-MM-DD or empty\",\"entities\":[\"Name\"]}],\"entities\":[{\"name\":\"Name\",\"entity_type\":\"person|system|project|concept\"}],\"edges\":[{\"from\":\"NameA\",\"to\":\"NameB\",\"relation\":\"uses|causes|depends_on|owns\"}]}. Extract only factual assertions present in the text; concise, self-contained statements.";
    let user_prompt = format!("Title: {}\nContext: {}\n\nContent:\n{}", job.title, job.context, snippet);

    let url = format!("{}/chat/completions", llm_base_url.trim_end_matches('/'));
    let resp = http
        .post(&url)
        .bearer_auth(llm_api_key)
        .json(&ChatReq {
            model: llm_model,
            temperature: 0.1,
            messages: vec![
                ChatMsg {
                    role: "system",
                    content: sys_prompt,
                },
                ChatMsg {
                    role: "user",
                    content: &user_prompt,
                },
            ],
            response_format: serde_json::json!({ "type": "json_object" }),
        })
        .send()
        .await
        .map_err(|e| format!("retain llm request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("retain llm status {}", resp.status()));
    }
    let parsed: ChatResp = resp.json().await.map_err(|e| format!("retain json err: {e}"))?;
    let raw_json = parsed
        .choices
        .first()
        .map(|c| c.message.content.as_str())
        .unwrap_or("{}");
    let cleaned = raw_json
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let extracted: RetainExtracted = serde_json::from_str(cleaned).unwrap_or_default();

    let now = now_unix_ms();
    let fact_texts: Vec<String> = extracted.facts.iter().map(|f| f.text.clone()).collect();
    let embeddings = if !fact_texts.is_empty() && embed.is_configured() {
        embed.embed_batch(&fact_texts).await.ok()
    } else {
        None
    };

    let mut units = Vec::new();
    for (i, f) in extracted.facts.into_iter().enumerate() {
        if f.text.trim().is_empty() {
            continue;
        }
        let id = format!("mu_{}", &sha256_hex(format!("{}:{}", job.doc_id, f.text).as_bytes())[..20]);
        let emb_f16 = embeddings
            .as_ref()
            .and_then(|v| v.get(i))
            .map(|e| encode_f16_vec(e));
        units.push(MemoryUnitPayload {
            id,
            domain: job.domain.clone(),
            db_id: job.db_id.clone(),
            bank_id: "the-praxis-memory".into(),
            fact_type: f.fact_type,
            text_fts: tokenize_for_fts(&f.text),
            text: f.text,
            context: job.context.clone(),
            entity_names_json: serde_json::to_string(&f.entities).unwrap_or_else(|_| "[]".into()),
            source_doc_id: job.doc_id.clone(),
            occurred_at: f.occurred_at,
            created_at: now,
            embedding_f16: emb_f16,
        });
    }

    let mut entities = Vec::new();
    for e in extracted.entities {
        if e.name.trim().is_empty() {
            continue;
        }
        let eid = format!("ent_{}", &sha256_hex(e.name.trim().to_ascii_lowercase().as_bytes())[..16]);
        entities.push(EntityPayload {
            id: eid,
            canonical_name: e.name.trim().to_string(),
            entity_type: e.entity_type,
            domain: job.domain.clone(),
            db_id: job.db_id.clone(),
            mention_count: 1,
            metadata_json: "{}".into(),
            last_seen_at: now,
        });
    }

    let mut edges = Vec::new();
    for ed in extracted.edges {
        if ed.from.trim().is_empty() || ed.to.trim().is_empty() {
            continue;
        }
        let from_id = format!("ent_{}", &sha256_hex(ed.from.trim().to_ascii_lowercase().as_bytes())[..16]);
        let to_id = format!("ent_{}", &sha256_hex(ed.to.trim().to_ascii_lowercase().as_bytes())[..16]);
        let id = format!(
            "edge_{}",
            &sha256_hex(format!("{}:{}:{}:{}", from_id, ed.relation, to_id, job.doc_id).as_bytes())[..20]
        );
        edges.push(GraphEdgePayload {
            id,
            from_id,
            to_id,
            relation_type: ed.relation,
            weight: 1.0,
            source_doc_id: job.doc_id.clone(),
            domain: job.domain.clone(),
        });
    }

    let total = units.len();
    if !units.is_empty() || !entities.is_empty() || !edges.is_empty() {
        wq.submit(WriteOp::UpsertRetain {
            units,
            entities,
            edges,
        })
        .await?;
    }
    Ok(total)
}
