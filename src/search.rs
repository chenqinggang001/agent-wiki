use crate::wiki::{Note, WikiStore};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub slug: String,
    pub project: Option<String>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub updated: String,
    pub score: f64,
    pub content: String,
}

pub fn search(
    store: &WikiStore,
    query: &str,
    project: Option<&str>,
    top_k: usize,
) -> Result<Vec<SearchHit>, String> {
    let query_tokens = tokenize(query);
    if query_tokens.is_empty() {
        return Ok(Vec::new());
    }

    let scopes = store.resolve_query_scopes(project)?;
    let mut docs: Vec<Note> = Vec::new();
    for scope in scopes {
        docs.extend(store.list_notes_in_scope(&scope)?);
    }
    if docs.is_empty() {
        return Ok(Vec::new());
    }

    // Pre-tokenize fields and compute document frequency (DF)
    struct DocTokens {
        slug_tf: HashMap<String, usize>,
        summary_tf: HashMap<String, usize>,
        body_tf: HashMap<String, usize>,
        len: usize,
    }

    let mut parsed: Vec<DocTokens> = Vec::with_capacity(docs.len());
    let mut df: HashMap<String, usize> = HashMap::new();
    let mut total_len = 0usize;

    for note in &docs {
        let slug_toks = tokenize(&note.slug);
        let summary_toks = tokenize(&note.summary);
        let body_toks = tokenize(&note.content);
        let len = (slug_toks.len() + summary_toks.len() + body_toks.len()).max(1);
        total_len += len;

        let mut unique: HashSet<String> = HashSet::new();
        let mut slug_tf = HashMap::new();
        for t in slug_toks {
            unique.insert(t.clone());
            *slug_tf.entry(t).or_insert(0) += 1;
        }
        let mut summary_tf = HashMap::new();
        for t in summary_toks {
            unique.insert(t.clone());
            *summary_tf.entry(t).or_insert(0) += 1;
        }
        let mut body_tf = HashMap::new();
        for t in body_toks {
            unique.insert(t.clone());
            *body_tf.entry(t).or_insert(0) += 1;
        }
        for t in unique {
            *df.entry(t).or_insert(0) += 1;
        }
        parsed.push(DocTokens {
            slug_tf,
            summary_tf,
            body_tf,
            len,
        });
    }

    let n = docs.len() as f64;
    let avg_dl = (total_len as f64 / n).max(1.0);
    let k1 = 1.5;
    let b = 0.75;
    let query_lower = query.trim().to_lowercase();
    let unique_query_tokens: Vec<String> = {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for t in query_tokens {
            if seen.insert(t.clone()) {
                out.push(t);
            }
        }
        out
    };

    let mut hits: Vec<SearchHit> = Vec::new();
    for (note, dt) in docs.into_iter().zip(parsed.into_iter()) {
        let dl = dt.len as f64;
        let norm = k1 * (1.0 - b + b * (dl / avg_dl));
        let mut score = 0.0f64;

        for qt in &unique_query_tokens {
            let Some(&doc_freq) = df.get(qt) else {
                continue;
            };
            let idf = ((n - doc_freq as f64 + 0.5) / (doc_freq as f64 + 0.5) + 1.0).ln();
            let weighted_tf = (*dt.slug_tf.get(qt).unwrap_or(&0) as f64) * 3.5
                + (*dt.summary_tf.get(qt).unwrap_or(&0) as f64) * 2.2
                + (*dt.body_tf.get(qt).unwrap_or(&0) as f64);
            if weighted_tf > 0.0 {
                score += idf * ((weighted_tf * (k1 + 1.0)) / (weighted_tf + norm));
            }
        }

        // Exact substring bonus on slug/summary/body for crisp phrase matches
        if !query_lower.is_empty() {
            if note.slug.to_lowercase().contains(&query_lower) {
                score += 6.0;
            } else if note.summary.to_lowercase().contains(&query_lower) {
                score += 3.5;
            } else if note.content.to_lowercase().contains(&query_lower) {
                score += 1.5;
            }
        }

        // Slight preference for matching project scope over global when project filter is set
        if let Some(target_proj) = project.map(str::trim).filter(|s| !s.is_empty()) {
            if note.project.as_deref() == Some(target_proj) && score > 0.0 {
                score *= 1.15;
            }
        }

        if score > 0.0 {
            hits.push(SearchHit {
                slug: note.slug,
                project: note.project,
                summary: note.summary,
                category: note.category,
                updated: note.updated,
                score: (score * 1000.0).round() / 1000.0,
                content: note.content,
            });
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.slug.cmp(&b.slug))
    });
    hits.truncate(top_k.max(1));
    Ok(hits)
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// Tokenize mixed English/code identifiers and CJK text:
/// - ASCII/Latin/digit runs are lowercased; hyphenated/underscored identifiers emit both full and split parts.
/// - CJK runs emit bigrams (for precision) and unigrams (for short single-char recall).
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii_buf = String::new();
    let mut cjk_buf: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let full = buf.to_lowercase();
        let trimmed = full.trim_matches(|c| c == '-' || c == '_' || c == '.');
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
            if trimmed.contains(['-', '_', '.']) {
                for part in trimmed.split(['-', '_', '.']) {
                    if part.len() >= 2 {
                        out.push(part.to_string());
                    }
                }
            }
        }
        buf.clear();
    };

    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        for &ch in buf.iter() {
            out.push(ch.to_string());
        }
        for pair in buf.windows(2) {
            let mut s = String::with_capacity(8);
            s.push(pair[0]);
            s.push(pair[1]);
            out.push(s);
        }
        buf.clear();
    };

    for ch in text.chars() {
        if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_buf.push(ch);
        } else if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            flush_cjk(&mut cjk_buf, &mut tokens);
            ascii_buf.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens);
            flush_cjk(&mut cjk_buf, &mut tokens);
        }
    }
    flush_ascii(&mut ascii_buf, &mut tokens);
    flush_cjk(&mut cjk_buf, &mut tokens);
    tokens
}
