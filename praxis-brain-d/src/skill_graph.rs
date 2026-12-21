use crate::frontmatter::{sha256_hex, split_frontmatter_full};
use crate::write_queue::SkillMetaPayload;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillNode {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub file_path: String,
    pub content_sha256: String,
    pub parents: Vec<String>,
    pub related: Vec<String>,
    pub token_est: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedSkill {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub file_path: String,
    pub content_sha256: String,
    pub token_est: usize,
    pub role: String, // "prerequisite" or "target"
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillResolveOutput {
    pub full_chain_slugs: Vec<String>,
    pub skipped_intact_slugs: Vec<String>,
    pub stale_or_missing_slugs: Vec<String>,
    pub skills_to_inject: Vec<ResolvedSkill>,
}

#[derive(Default, Clone)]
pub struct SkillGraph {
    nodes: Arc<RwLock<HashMap<String, SkillNode>>>,
}

impl SkillGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.nodes.read().map(|m| m.len()).unwrap_or(0)
    }

    #[allow(dead_code)]
    pub fn list_nodes(&self) -> Vec<SkillNode> {
        self.nodes
            .read()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn replace_all(&self, nodes: HashMap<String, SkillNode>) {
        if let Ok(mut w) = self.nodes.write() {
            *w = nodes;
        }
    }

    pub fn upsert_node(&self, node: SkillNode) {
        if let Ok(mut w) = self.nodes.write() {
            w.insert(node.slug.clone(), node);
        }
    }

    /// Parse a single SKILL.md into SkillNode + SQLite row payload.
    pub fn parse_skill_file(slug: &str, path: &Path, raw: &str, updated_at: i64) -> (SkillNode, SkillMetaPayload) {
        let content_sha256 = sha256_hex(raw.as_bytes());
        let mut name = slug.to_string();
        let mut description = String::new();
        let mut category = String::new();
        let mut parents: Vec<String> = Vec::new();
        let mut related: Vec<String> = Vec::new();

        // Parse YAML frontmatter + metadata.hermes.parents / related_skills
        if let Some((fm, _body)) = split_frontmatter_full(raw) {
            if let Some(n) = fm.fields.get("name") {
                if !n.is_empty() {
                    name = n.clone();
                }
            }
            if let Some(d) = fm.fields.get("description") {
                description = d.clone();
            }
        }

        // Parse nested YAML lines inside frontmatter (e.g., `parents: [a, b]` or `- a`, `category: ...`)
        if let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) {
            if let Some(end) = rest.find("\n---") {
                let fm_text = &rest[..end];
                let mut cur_list_key: Option<&str> = None;
                for line in fm_text.lines() {
                    let t = line.trim();
                    if t.starts_with("- ") && cur_list_key.is_some() {
                        let item = t[2..].trim().trim_matches(|c| c == '"' || c == '\'');
                        match cur_list_key {
                            Some("parents") => push_unique(&mut parents, item),
                            Some("related") => push_unique(&mut related, item),
                            _ => {}
                        }
                        continue;
                    }
                    if let Some((k, v)) = t.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        cur_list_key = None;
                        if key == "category" && !val.is_empty() {
                            category = val.trim_matches(|c| c == '"' || c == '\'').to_string();
                        } else if key == "parents" {
                            if val.is_empty() {
                                cur_list_key = Some("parents");
                            } else {
                                for item in parse_inline_list(val) {
                                    push_unique(&mut parents, &item);
                                }
                            }
                        } else if key == "related_skills" || key == "requires" || key == "prerequisites" {
                            if val.is_empty() {
                                cur_list_key = Some("related");
                            } else {
                                for item in parse_inline_list(val) {
                                    push_unique(&mut related, &item);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Also detect `get_skill("slug")` mentions inside Upstream/Prerequisite/Routing sections if no explicit parents
        for line in raw.lines() {
            if line.contains("get_skill(\"") {
                let lower = line.to_ascii_lowercase();
                if lower.contains("parent")
                    || lower.contains("upstream")
                    || lower.contains("prereq")
                    || lower.contains("before")
                    || lower.contains("must load")
                    || lower.contains("required")
                {
                    let mut rest = line;
                    while let Some(pos) = rest.find("get_skill(\"") {
                        let after = &rest[pos + 11..];
                        if let Some(endq) = after.find('"') {
                            let target = &after[..endq];
                            if target != slug && !target.is_empty() {
                                push_unique(&mut parents, target);
                            }
                            rest = &after[endq + 1..];
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        let token_est = (raw.chars().count() / 3).max(1);
        let node = SkillNode {
            slug: slug.to_string(),
            name: name.clone(),
            description: description.clone(),
            category: category.clone(),
            file_path: path.to_string_lossy().to_string(),
            content_sha256: content_sha256.clone(),
            parents: parents.clone(),
            related: related.clone(),
            token_est,
        };
        let payload = SkillMetaPayload {
            slug: slug.to_string(),
            name,
            description,
            category,
            file_path: node.file_path.clone(),
            content_sha256,
            parents_json: serde_json::to_string(&parents).unwrap_or_else(|_| "[]".into()),
            related_json: serde_json::to_string(&related).unwrap_or_else(|_| "[]".into()),
            token_est: token_est as i64,
            updated_at,
        };
        (node, payload)
    }

    /// Resolve exact ordered prerequisite chain (root -> ... -> leaf) with cycle guard,
    /// then subtract any skill whose `content_sha256` already matches an intact entry in `loaded_hashes`.
    pub fn resolve_chain(
        &self,
        target_slugs: &[String],
        loaded_hashes: &HashMap<String, String>,
    ) -> SkillResolveOutput {
        let Ok(nodes) = self.nodes.read() else {
            return SkillResolveOutput {
                full_chain_slugs: vec![],
                skipped_intact_slugs: vec![],
                stale_or_missing_slugs: vec![],
                skills_to_inject: vec![],
            };
        };

        let target_set: HashSet<String> = target_slugs.iter().cloned().collect();
        let mut visiting: HashSet<String> = HashSet::new();
        let mut visited: HashSet<String> = HashSet::new();
        let mut ordered: Vec<String> = Vec::new();

        fn dfs(
            slug: &str,
            nodes: &HashMap<String, SkillNode>,
            visiting: &mut HashSet<String>,
            visited: &mut HashSet<String>,
            ordered: &mut Vec<String>,
        ) {
            if visited.contains(slug) || visiting.contains(slug) {
                return;
            }
            let Some(node) = nodes.get(slug) else {
                return;
            };
            visiting.insert(slug.to_string());
            for p in &node.parents {
                dfs(p, nodes, visiting, visited, ordered);
            }
            visiting.remove(slug);
            visited.insert(slug.to_string());
            ordered.push(slug.to_string());
        }

        for t in target_slugs {
            dfs(t, &nodes, &mut visiting, &mut visited, &mut ordered);
        }

        let mut skipped_intact_slugs = Vec::new();
        let mut stale_or_missing_slugs = Vec::new();
        let mut skills_to_inject = Vec::new();

        for slug in &ordered {
            let Some(node) = nodes.get(slug) else {
                continue;
            };
            let is_intact = loaded_hashes
                .get(slug)
                .is_some_and(|h| h == &node.content_sha256);

            if is_intact {
                skipped_intact_slugs.push(slug.clone());
                continue;
            }
            stale_or_missing_slugs.push(slug.clone());
            if let Ok(content) = fs::read_to_string(&node.file_path) {
                skills_to_inject.push(ResolvedSkill {
                    slug: node.slug.clone(),
                    name: node.name.clone(),
                    description: node.description.clone(),
                    file_path: node.file_path.clone(),
                    content_sha256: node.content_sha256.clone(),
                    token_est: node.token_est,
                    role: if target_set.contains(slug) {
                        "target".to_string()
                    } else {
                        "prerequisite".to_string()
                    },
                    content,
                });
            }
        }

        SkillResolveOutput {
            full_chain_slugs: ordered,
            skipped_intact_slugs,
            stale_or_missing_slugs,
            skills_to_inject,
        }
    }
}

fn push_unique(vec: &mut Vec<String>, s: &str) {
    let trimmed = s.trim();
    if !trimmed.is_empty() && !vec.iter().any(|x| x == trimmed) {
        vec.push(trimmed.to_string());
    }
}

fn parse_inline_list(val: &str) -> Vec<String> {
    let inner = val.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .map(|p| p.trim().trim_matches(|c| c == '"' || c == '\''))
        .filter(|p| !p.is_empty())
        .map(|p| p.to_string())
        .collect()
}
