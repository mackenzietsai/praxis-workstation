use crate::models::{
    CreateDatabaseReq, CreatePageReq, DatabaseSchema, DbViewDef, Frontmatter, PageMeta,
    PropertyDef, PropertyOption, UpdatePageReq,
};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

pub const EXTERNAL_MANAGED_PREFIXES: &[&str] = &[
    "System/",
    "Skills/",
    "The-Praxis-Workspaces/",
];

pub fn is_external_managed_rel(rel: &str) -> bool {
    let norm = rel.replace('\\', "/");
    let trimmed = norm.trim_start_matches("./").trim_start_matches('/');
    EXTERNAL_MANAGED_PREFIXES.iter().any(|p| {
        trimmed == p.trim_end_matches('/') || trimmed.starts_with(p)
    })
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() && (ch.is_whitespace() || ch == '-' || ch == '_') {
            out.push('-');
            last_dash = true;
        }
    }
    let cleaned = out.trim_matches('-').to_string();
    if cleaned.is_empty() {
        "untitled".to_string()
    } else {
        cleaned.chars().take(64).collect()
    }
}

pub fn deterministic_id_for_rel(rel: &str) -> String {
    // Stable pseudo-UUID derived from path bytes so externally managed files
    // never need their filename or YAML frontmatter mutated.
    let mut hash: u128 = 0xcbf29ce484222325_u128;
    for b in rel.bytes() {
        hash ^= b as u128;
        hash = hash.wrapping_mul(0x100000001b3_u128);
    }
    let hex = format!("{:032x}", hash);
    format!(
        "{}-{}-4{}-a{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

pub fn split_frontmatter(raw: &str) -> (Frontmatter, String) {
    let normalized = raw.replace("\r\n", "\n");
    if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end_idx) = rest.find("\n---\n") {
            let yaml_part = &rest[..end_idx];
            let body_part = &rest[end_idx + 5..];
            if let Ok(fm) = serde_yaml::from_str::<Frontmatter>(yaml_part) {
                return (fm, body_part.to_string());
            }
        } else if let Some(yaml_part) = rest.strip_suffix("\n---") {
            if let Ok(fm) = serde_yaml::from_str::<Frontmatter>(yaml_part) {
                return (fm, String::new());
            }
        }
    }
    (Frontmatter::default(), normalized)
}

pub fn serialize_frontmatter_and_body(fm: &Frontmatter, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(fm)?;
    let yaml_trimmed = yaml.trim_end();
    if body.is_empty() {
        Ok(format!("---\n{}\n---\n", yaml_trimmed))
    } else {
        Ok(format!("---\n{}\n---\n\n{}", yaml_trimmed, body.trim_start_matches('\n')))
    }
}

pub fn title_from_path_and_body(rel: &str, fm: &Frontmatter, body: &str) -> String {
    if !fm.title.trim().is_empty() {
        return fm.title.trim().to_string();
    }
    for line in body.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("# ") {
            let h = h.trim();
            if !h.is_empty() {
                return h.to_string();
            }
        }
    }
    Path::new(rel)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .replace('-', " ")
}

pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf> {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return Err(anyhow!("unsafe path component in {}", rel)),
        }
    }
    Ok(out)
}

pub fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".sync" | ".praxis-workstation" | "node_modules" | "target" | "__pycache__" | ".obsidian"
    )
}

pub fn scan_vault(vault: &Path) -> Result<(Vec<(PageMeta, String)>, Vec<DatabaseSchema>)> {
    let mut pages = Vec::new();
    let mut dbs = Vec::new();

    for entry in WalkDir::new(vault)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                return !should_skip_dir(&name);
            }
            true
        })
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let abs = entry.path();
        let rel = match abs.strip_prefix(vault) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        let fname = entry.file_name().to_string_lossy();
        if fname == "_database.yaml" || fname == "_database.yml" {
            let raw = fs::read_to_string(abs).with_context(|| format!("read db yaml {}", rel))?;
            if let Ok(mut schema) = serde_yaml::from_str::<DatabaseSchema>(&raw) {
                if schema.id.is_empty() {
                    schema.id = deterministic_id_for_rel(&rel);
                }
                schema.rel_path = rel;
                dbs.push(schema);
            }
            continue;
        }
        if !rel.ends_with(".md") {
            continue;
        }
        let raw = match fs::read_to_string(abs) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let (fm, body) = split_frontmatter(&raw);
        let external = is_external_managed_rel(&rel);
        let id = if fm.id.trim().is_empty() {
            deterministic_id_for_rel(&rel)
        } else {
            fm.id.trim().to_string()
        };
        let title = title_from_path_and_body(&rel, &fm, &body);
        let word_count = body.split_whitespace().count();
        let file_mtime = fs::metadata(abs)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let meta = PageMeta {
            id,
            title,
            rel_path: rel,
            abs_path: abs.to_string_lossy().to_string(),
            icon: fm.icon.clone().unwrap_or_default(),
            cover: fm.cover.clone().unwrap_or_default(),
            parent_id: fm.parent_id.clone().filter(|s| !s.is_empty()),
            database_id: fm.database_id.clone().filter(|s| !s.is_empty()),
            sort_key: fm.sort_key.clone().unwrap_or_else(|| "a0".to_string()),
            tags: fm.tags.clone(),
            favorite: fm.favorite,
            full_width: fm.full_width,
            external_managed: external,
            created_at: if fm.created_at > 0 { fm.created_at } else { file_mtime },
            updated_at: if fm.updated_at > 0 { fm.updated_at } else { file_mtime },
            properties: fm.properties.clone(),
            word_count,
        };
        pages.push((meta, body));
    }

    dbs.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    pages.sort_by(|a, b| {
        a.0.sort_key
            .cmp(&b.0.sort_key)
            .then_with(|| a.0.title.to_lowercase().cmp(&b.0.title.to_lowercase()))
    });
    Ok((pages, dbs))
}

pub fn create_page_file(
    vault: &Path,
    dbs: &[DatabaseSchema],
    req: CreatePageReq,
) -> Result<(PageMeta, String)> {
    let id = Uuid::new_v4().to_string();
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled")
        .to_string();
    let now = now_ms();

    let dir_rel = if let Some(ref db_id) = req.database_id {
        if let Some(db) = dbs.iter().find(|d| &d.id == db_id) {
            Path::new(&db.rel_path)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let base_slug = slugify(&title);
    let mut rel = if dir_rel.is_empty() {
        format!("{}.md", base_slug)
    } else {
        format!("{}/{}.md", dir_rel, base_slug)
    };
    let mut counter = 2usize;
    while safe_join(vault, &rel)?.exists() {
        rel = if dir_rel.is_empty() {
            format!("{}-{}.md", base_slug, counter)
        } else {
            format!("{}/{}-{}.md", dir_rel, base_slug, counter)
        };
        counter += 1;
    }

    let fm = Frontmatter {
        id: id.clone(),
        title: title.clone(),
        icon: req.icon.filter(|s| !s.is_empty()),
        cover: req.cover.filter(|s| !s.is_empty()),
        parent_id: req.parent_id.filter(|s| !s.is_empty()),
        database_id: req.database_id.filter(|s| !s.is_empty()),
        sort_key: Some(format!("z{:010}", now / 1000)),
        tags: req.tags.unwrap_or_default(),
        favorite: false,
        full_width: false,
        created_at: now,
        updated_at: now,
        properties: req.properties.unwrap_or_default(),
        extra: BTreeMap::new(),
    };
    let body = req.body.unwrap_or_default();
    let abs = safe_join(vault, &rel)?;
    if let Some(parent) = abs.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = serialize_frontmatter_and_body(&fm, &body)?;
    fs::write(&abs, content)?;

    let meta = PageMeta {
        id,
        title,
        rel_path: rel,
        abs_path: abs.to_string_lossy().to_string(),
        icon: fm.icon.unwrap_or_default(),
        cover: fm.cover.unwrap_or_default(),
        parent_id: fm.parent_id,
        database_id: fm.database_id,
        sort_key: fm.sort_key.unwrap_or_else(|| "a0".to_string()),
        tags: fm.tags,
        favorite: false,
        full_width: false,
        external_managed: false,
        created_at: now,
        updated_at: now,
        properties: fm.properties,
        word_count: body.split_whitespace().count(),
    };
    Ok((meta, body))
}

pub fn update_page_file(vault: &Path, rel: &str, req: UpdatePageReq) -> Result<(PageMeta, String)> {
    let abs = safe_join(vault, rel)?;
    let raw = fs::read_to_string(&abs).with_context(|| format!("read {}", rel))?;
    let (mut fm, old_body) = split_frontmatter(&raw);
    let external = is_external_managed_rel(rel);

    // For externally managed files (System/, Skills/, The-Praxis-Workspaces/),
    // only allow explicit body edits without rewriting/stripping arbitrary YAML keys.
    if external {
        let new_body = req.body.unwrap_or(old_body);
        if let Some(ref raw_rest) = raw.replace("\r\n", "\n").strip_prefix("---\n") {
            if let Some(end_idx) = raw_rest.find("\n---\n") {
                let header = &raw_rest[..end_idx];
                let out = format!("---\n{}\n---\n\n{}", header, new_body.trim_start_matches('\n'));
                fs::write(&abs, out)?;
            } else {
                fs::write(&abs, &new_body)?;
            }
        } else {
            fs::write(&abs, &new_body)?;
        }
        let meta = PageMeta {
            id: if fm.id.trim().is_empty() {
                deterministic_id_for_rel(rel)
            } else {
                fm.id.trim().to_string()
            },
            title: title_from_path_and_body(rel, &fm, &new_body),
            rel_path: rel.to_string(),
            abs_path: abs.to_string_lossy().to_string(),
            icon: fm.icon.unwrap_or_default(),
            cover: fm.cover.unwrap_or_default(),
            parent_id: fm.parent_id.filter(|s| !s.is_empty()),
            database_id: fm.database_id.filter(|s| !s.is_empty()),
            sort_key: fm.sort_key.unwrap_or_else(|| "a0".to_string()),
            tags: fm.tags,
            favorite: fm.favorite,
            full_width: fm.full_width,
            external_managed: true,
            created_at: fm.created_at,
            updated_at: now_ms(),
            properties: fm.properties,
            word_count: new_body.split_whitespace().count(),
        };
        return Ok((meta, new_body));
    }

    if fm.id.trim().is_empty() {
        fm.id = deterministic_id_for_rel(rel);
    }
    if let Some(title) = req.title {
        fm.title = title;
    }
    if let Some(icon) = req.icon {
        fm.icon = if icon.is_empty() { None } else { Some(icon) };
    }
    if let Some(cover) = req.cover {
        fm.cover = if cover.is_empty() { None } else { Some(cover) };
    }
    if let Some(parent_id) = req.parent_id {
        fm.parent_id = if parent_id.is_empty() {
            None
        } else {
            Some(parent_id)
        };
    }
    if let Some(sort_key) = req.sort_key {
        fm.sort_key = Some(sort_key);
    }
    if let Some(tags) = req.tags {
        fm.tags = tags;
    }
    if let Some(fav) = req.favorite {
        fm.favorite = fav;
    }
    if let Some(fw) = req.full_width {
        fm.full_width = fw;
    }
    if let Some(props) = req.properties {
        for (k, v) in props {
            if v.is_null() {
                fm.properties.remove(&k);
            } else {
                fm.properties.insert(k, v);
            }
        }
    }
    let now = now_ms();
    if fm.created_at <= 0 {
        fm.created_at = now;
    }
    fm.updated_at = now;

    let new_body = req.body.unwrap_or(old_body);
    let content = serialize_frontmatter_and_body(&fm, &new_body)?;
    fs::write(&abs, content)?;

    let title = title_from_path_and_body(rel, &fm, &new_body);
    let meta = PageMeta {
        id: fm.id,
        title,
        rel_path: rel.to_string(),
        abs_path: abs.to_string_lossy().to_string(),
        icon: fm.icon.unwrap_or_default(),
        cover: fm.cover.unwrap_or_default(),
        parent_id: fm.parent_id.filter(|s| !s.is_empty()),
        database_id: fm.database_id.filter(|s| !s.is_empty()),
        sort_key: fm.sort_key.unwrap_or_else(|| "a0".to_string()),
        tags: fm.tags,
        favorite: fm.favorite,
        full_width: fm.full_width,
        external_managed: false,
        created_at: fm.created_at,
        updated_at: fm.updated_at,
        properties: fm.properties,
        word_count: new_body.split_whitespace().count(),
    };
    Ok((meta, new_body))
}

pub fn delete_page_file(vault: &Path, rel: &str) -> Result<()> {
    if is_external_managed_rel(rel) {
        return Err(anyhow!("cannot delete externally managed file: {}", rel));
    }
    let abs = safe_join(vault, rel)?;
    if abs.exists() {
        fs::remove_file(abs)?;
    }
    Ok(())
}

pub fn create_database_files(vault: &Path, req: CreateDatabaseReq) -> Result<DatabaseSchema> {
    let id = Uuid::new_v4().to_string();
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(anyhow!("database title cannot be empty"));
    }
    let mut folder = slugify(&title);
    let mut counter = 2usize;
    while safe_join(vault, &folder)?.exists() {
        folder = format!("{}-{}", slugify(&title), counter);
        counter += 1;
    }
    let rel = format!("{}/_database.yaml", folder);
    let schema = DatabaseSchema {
        id,
        title,
        icon: req.icon.unwrap_or_else(|| "🗂️".to_string()),
        cover: String::new(),
        description: req.description.unwrap_or_default(),
        properties: vec![
            PropertyDef {
                id: "status".to_string(),
                name: "Status".to_string(),
                prop_type: "select".to_string(),
                options: vec![
                    PropertyOption {
                        id: "backlog".to_string(),
                        name: "Backlog".to_string(),
                        color: "slate".to_string(),
                    },
                    PropertyOption {
                        id: "in-progress".to_string(),
                        name: "In Progress".to_string(),
                        color: "blue".to_string(),
                    },
                    PropertyOption {
                        id: "done".to_string(),
                        name: "Done".to_string(),
                        color: "green".to_string(),
                    },
                ],
                target_database: None,
            },
            PropertyDef {
                id: "due".to_string(),
                name: "Due".to_string(),
                prop_type: "date".to_string(),
                options: vec![],
                target_database: None,
            },
            PropertyDef {
                id: "tags".to_string(),
                name: "Tags".to_string(),
                prop_type: "multiSelect".to_string(),
                options: vec![],
                target_database: None,
            },
            PropertyDef {
                id: "done".to_string(),
                name: "Done".to_string(),
                prop_type: "checkbox".to_string(),
                options: vec![],
                target_database: None,
            },
        ],
        views: vec![
            DbViewDef {
                id: "table".to_string(),
                name: "Table".to_string(),
                view_type: "table".to_string(),
                sort_by: None,
                sort_dir: None,
                group_by: None,
                date_prop: None,
                filter_prop: None,
                filter_value: None,
            },
            DbViewDef {
                id: "gallery".to_string(),
                name: "Gallery".to_string(),
                view_type: "gallery".to_string(),
                sort_by: None,
                sort_dir: None,
                group_by: None,
                date_prop: None,
                filter_prop: None,
                filter_value: None,
            },
            DbViewDef {
                id: "board".to_string(),
                name: "Board".to_string(),
                view_type: "board".to_string(),
                sort_by: None,
                sort_dir: None,
                group_by: Some("status".to_string()),
                date_prop: None,
                filter_prop: None,
                filter_value: None,
            },
            DbViewDef {
                id: "list".to_string(),
                name: "List".to_string(),
                view_type: "list".to_string(),
                sort_by: None,
                sort_dir: None,
                group_by: None,
                date_prop: None,
                filter_prop: None,
                filter_value: None,
            },
            DbViewDef {
                id: "calendar".to_string(),
                name: "Calendar".to_string(),
                view_type: "calendar".to_string(),
                sort_by: None,
                sort_dir: None,
                group_by: None,
                date_prop: Some("due".to_string()),
                filter_prop: None,
                filter_value: None,
            },
        ],
        rel_path: rel.clone(),
    };
    save_database_schema(vault, &schema)?;
    Ok(schema)
}

pub fn save_database_schema(vault: &Path, schema: &DatabaseSchema) -> Result<()> {
    let abs = safe_join(vault, &schema.rel_path)?;
    if let Some(parent) = abs.parent() {
        fs::create_dir_all(parent)?;
    }
    let yaml = serde_yaml::to_string(schema)?;
    fs::write(abs, yaml)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_managed_guard_matches_expected_prefixes() {
        assert!(is_external_managed_rel("System/SOUL.md"));
        assert!(is_external_managed_rel("Skills/agent-building/SKILL.md"));
        assert!(is_external_managed_rel("The-Praxis-Workspaces/demo/README.md"));
        assert!(!is_external_managed_rel("Mack-Dashboard/Welcome.md"));
        assert!(!is_external_managed_rel("Projects/ship-v01.md"));
    }

    #[test]
    fn frontmatter_roundtrip_preserves_extra_keys() {
        let input = "---\nid: abc-123\ntitle: Skill Demo\ncustom_key: keep-me\n---\n\n# Heading\nBody text.\n";
        let (fm, body) = split_frontmatter(input);
        assert_eq!(fm.id, "abc-123");
        assert_eq!(fm.title, "Skill Demo");
        assert!(fm.extra.contains_key("custom_key"));
        assert!(body.contains("Body text."));
        let out = serialize_frontmatter_and_body(&fm, &body).unwrap();
        assert!(out.contains("custom_key: keep-me"));
    }
}
