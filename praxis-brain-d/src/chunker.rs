use crate::frontmatter::sha256_hex;

#[derive(Debug, Clone)]
pub struct TextChunk {
    pub chunk_index: usize,
    pub heading: String,
    pub content: String,
    pub content_fts: String,
    pub chunk_hash: String,
    pub token_est: usize,
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

/// Tokenize text for FTS5 so both Latin words and CJK sequences (bigrams + single chars) match reliably.
pub fn tokenize_for_fts(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 32);
    let mut cjk_run: Vec<char> = Vec::new();
    let mut word = String::new();

    let flush_word = |w: &mut String, dest: &mut String| {
        if !w.is_empty() {
            if !dest.is_empty() {
                dest.push(' ');
            }
            dest.push_str(&w.to_ascii_lowercase());
            w.clear();
        }
    };

    let flush_cjk = |run: &mut Vec<char>, dest: &mut String| {
        if run.is_empty() {
            return;
        }
        if run.len() == 1 {
            if !dest.is_empty() {
                dest.push(' ');
            }
            dest.push(run[0]);
        } else {
            for win in run.windows(2) {
                if !dest.is_empty() {
                    dest.push(' ');
                }
                dest.push(win[0]);
                dest.push(win[1]);
            }
            for &ch in run.iter() {
                dest.push(' ');
                dest.push(ch);
            }
        }
        run.clear();
    };

    for ch in input.chars() {
        if is_cjk(ch) {
            flush_word(&mut word, &mut out);
            cjk_run.push(ch);
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            flush_cjk(&mut cjk_run, &mut out);
            word.push(ch);
        } else {
            flush_word(&mut word, &mut out);
            flush_cjk(&mut cjk_run, &mut out);
        }
    }
    flush_word(&mut word, &mut out);
    flush_cjk(&mut cjk_run, &mut out);
    out
}

/// Build a safe SQLite FTS5 MATCH query from arbitrary user input (never throws syntax error).
pub fn build_safe_fts5_query(query: &str) -> Option<String> {
    let toks = tokenize_for_fts(query);
    let mut terms: Vec<String> = Vec::new();
    for tok in toks.split_whitespace() {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if !terms.iter().any(|x| x == t) {
            terms.push(t.to_string());
        }
        if terms.len() >= 24 {
            break;
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(
            terms
                .into_iter()
                .map(|t| format!("\"{}\"", t.replace('"', "")))
                .collect::<Vec<_>>()
                .join(" OR "),
        )
    }
}

pub fn chunk_markdown(title: &str, body: &str, max_chars: usize) -> Vec<TextChunk> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut cur_heading = title.to_string();
    let mut cur_buf = String::new();

    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            if hashes <= 4 && trimmed.chars().nth(hashes) == Some(' ') {
                if !cur_buf.trim().is_empty() {
                    sections.push((cur_heading.clone(), cur_buf.trim().to_string()));
                    cur_buf.clear();
                }
                cur_heading = trimmed[hashes..].trim().to_string();
                continue;
            }
        }
        cur_buf.push_str(line);
        cur_buf.push('\n');
    }
    if !cur_buf.trim().is_empty() {
        sections.push((cur_heading.clone(), cur_buf.trim().to_string()));
    }
    if sections.is_empty() && !title.trim().is_empty() {
        sections.push((title.to_string(), title.to_string()));
    }

    let mut chunks = Vec::new();
    let overlap_chars = 160usize;
    let bound = max_chars.max(400);

    for (heading, sec_text) in sections {
        let prefixed = if heading.is_empty() || sec_text.starts_with(&heading) {
            sec_text
        } else {
            format!("## {heading}\n{sec_text}")
        };

        let chars: Vec<char> = prefixed.chars().collect();
        if chars.len() <= bound {
            push_chunk(&mut chunks, &heading, prefixed);
        } else {
            let step = bound.saturating_sub(overlap_chars).max(200);
            let mut start = 0;
            while start < chars.len() {
                let end = (start + bound).min(chars.len());
                let slice: String = chars[start..end].iter().collect();
                push_chunk(&mut chunks, &heading, slice);
                if end == chars.len() {
                    break;
                }
                start += step;
            }
        }
    }
    chunks
}

fn push_chunk(chunks: &mut Vec<TextChunk>, heading: &str, content: String) {
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        return;
    }
    let chunk_hash = sha256_hex(trimmed.as_bytes());
    let content_fts = tokenize_for_fts(&trimmed);
    let token_est = (trimmed.chars().count() / 3).max(1);
    let idx = chunks.len();
    chunks.push(TextChunk {
        chunk_index: idx,
        heading: heading.to_string(),
        content: trimmed,
        content_fts,
        chunk_hash,
        token_est,
    });
}
