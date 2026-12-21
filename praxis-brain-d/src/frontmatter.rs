use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct FrontmatterData {
    pub fields: HashMap<String, String>,
    pub row_props: Vec<(String, Value)>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn decode_yaml_scalar(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        if let Ok(s) = serde_json::from_str::<String>(t) {
            return s;
        }
        return t[1..t.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\");
    }
    if t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2 {
        return t[1..t.len() - 1].replace("''", "'");
    }
    t.to_string()
}

fn decode_yaml_value(raw: &str) -> Value {
    let t = raw.trim();
    if t.is_empty() || t == "null" || t == "~" {
        return Value::Null;
    }
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return v;
    }
    Value::String(decode_yaml_scalar(t))
}

fn split_yaml_kv(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut in_dq = false;
    let mut in_sq = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if esc {
            esc = false;
            continue;
        }
        if in_dq {
            if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_dq = false;
            }
            continue;
        }
        if in_sq {
            if b == b'\'' {
                in_sq = false;
            }
            continue;
        }
        match b {
            b'"' => in_dq = true,
            b'\'' => in_sq = true,
            b':' => return Some((&line[..i], &line[i + 1..])),
            _ => {}
        }
    }
    None
}

pub fn split_frontmatter_full(raw: &str) -> Option<(FrontmatterData, &str)> {
    let trimmed = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n"))?;
    let (fm_block, rest_start) = if let Some(end) = trimmed.find("\n---\n") {
        (&trimmed[..end], end + 5)
    } else if let Some(end) = trimmed.find("\r\n---\r\n") {
        (&trimmed[..end], end + 7)
    } else if trimmed.ends_with("\n---") {
        let end = trimmed.len() - 4;
        (&trimmed[..end], trimmed.len())
    } else if trimmed.ends_with("\r\n---") {
        let end = trimmed.len() - 5;
        (&trimmed[..end], trimmed.len())
    } else {
        return None;
    };

    let body = &trimmed[rest_start..];
    let mut data = FrontmatterData::default();
    let mut lines = fm_block.lines().peekable();
    let mut in_props = false;

    while let Some(line) = lines.next() {
        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if in_props && is_indented {
            if let Some((k, v)) = split_yaml_kv(line.trim()) {
                let key = decode_yaml_scalar(k.trim());
                let val = decode_yaml_value(v.trim());
                data.row_props.push((key, val));
            }
            continue;
        }
        in_props = false;
        if let Some((k, v)) = split_yaml_kv(line) {
            let key = decode_yaml_scalar(k.trim());
            let raw_v = v.trim();
            if key == "properties" && raw_v.is_empty() {
                in_props = true;
                continue;
            }
            if raw_v.starts_with('"')
                && !(raw_v.len() >= 2 && raw_v.ends_with('"') && !raw_v.ends_with("\\\""))
            {
                let mut buf = raw_v[1..].to_string();
                for cont in lines.by_ref() {
                    let ct = cont.trim_end();
                    if ct.ends_with('"') && !ct.ends_with("\\\"") {
                        buf.push('\n');
                        buf.push_str(&ct[..ct.len() - 1]);
                        break;
                    }
                    buf.push('\n');
                    buf.push_str(ct);
                }
                data.fields
                    .insert(key, buf.replace("\\\"", "\"").replace("\\\\", "\\"));
            } else {
                data.fields.insert(key, decode_yaml_scalar(raw_v));
            }
        }
    }
    Some((data, body))
}

pub fn yaml_escape(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let ambiguous = matches!(
        lower.as_str(),
        "true" | "false" | "null" | "yes" | "no" | "on" | "off"
    ) || s == "~"
        || s.parse::<f64>().is_ok();
    if ambiguous
        || s.is_empty()
        || s.contains(':')
        || s.contains('#')
        || s.contains('"')
        || s.contains('\'')
        || s.contains('\n')
        || s.contains('\r')
        || s.starts_with(' ')
        || s.ends_with(' ')
        || s.starts_with('[')
        || s.starts_with('{')
    {
        serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace('"', "\\\"")))
    } else {
        s.to_string()
    }
}

pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.trim().chars() {
        if ch.is_ascii_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

pub fn clean_stem(stem: &str) -> &str {
    if let Some((base, suffix)) = stem.rsplit_once("__") {
        let is_hex8 = suffix.len() == 8 && suffix.chars().all(|c| c.is_ascii_hexdigit());
        let is_uuid36 =
            suffix.len() == 36 && suffix.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if is_hex8 || is_uuid36 {
            return base;
        }
    }
    stem
}

pub fn atomic_write_md(path: &Path, content: &str) -> std::io::Result<String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let hash = sha256_hex(content.as_bytes());
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "note.md".to_string());
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, content.as_bytes())?;
    fs::rename(&tmp, path)?;
    Ok(hash)
}
