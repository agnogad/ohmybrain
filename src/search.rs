use crate::db::fts_candidates;
use crate::model::{BrainSnapshot, Node, SearchHit, SearchResult};
use crate::parser::{normalize_text, tokenize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

fn role_weight(role: &str) -> f64 {
    match role {
        "decisions" => 1.24,
        "playbook" => 1.22,
        "state" => 1.18,
        "handoff" => 1.16,
        "principles" => 1.14,
        "profile" => 1.12,
        "task" => 1.10,
        "note" => 1.02,
        "raw-capture" => 0.92,
        "raw-inbox" => 0.88,
        _ => 1.0,
    }
}

fn is_searchable(node: &Node) -> bool {
    node.visibility != "private" && node.visibility != "untrusted" && node.validity != "rejected"
}

fn make_snippet(body: &str, terms: &[String]) -> String {
    let clean = body.replace('\r', "");
    let norm = normalize_text(&clean);
    let mut best_byte_idx: Option<usize> = None;

    for t in terms {
        if let Some(idx) = norm.find(t.as_str()) {
            if best_byte_idx.map(|b| idx < b).unwrap_or(true) {
                best_byte_idx = Some(idx);
            }
        }
    }

    let chars: Vec<char> = clean.chars().collect();
    if best_byte_idx.is_none() || chars.is_empty() {
        let plain: String = clean
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join(" ");
        return plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(175).collect();
    }

    // Approximate char position from normalized byte offset
    let byte_idx = best_byte_idx.unwrap();
    let char_pos = norm[..byte_idx.min(norm.len())].chars().count().min(chars.len());
    let start = char_pos.saturating_sub(60);
    let end = (char_pos + 125).min(chars.len());
    let mid: String = chars[start..end].iter().collect();
    let compact = mid.split_whitespace().collect::<Vec<_>>().join(" ");
    match (start > 0, end < chars.len()) {
        (true, true) => format!("…{}…", compact),
        (true, false) => format!("…{}", compact),
        (false, true) => format!("{}…", compact),
        (false, false) => compact,
    }
}

pub fn hybrid_search(
    snapshot: &BrainSnapshot,
    query: &str,
    domain: Option<&str>,
    limit: usize,
) -> SearchResult {
    let t0 = Instant::now();
    let raw_query = query.trim();
    if raw_query.is_empty() {
        return SearchResult {
            query: String::new(),
            terms: Vec::new(),
            elapsed_ms: 0.0,
            hits: Vec::new(),
        };
    }

    let mut terms: Vec<String> = Vec::new();
    let mut seen_t = HashSet::new();
    for t in tokenize(raw_query) {
        if seen_t.insert(t.clone()) {
            terms.push(t);
        }
    }
    if terms.is_empty() {
        terms.push(normalize_text(raw_query));
    }

    let domain_filter = domain.filter(|d| !d.is_empty() && *d != "all");
    let eligible: Vec<&Node> = snapshot
        .nodes
        .iter()
        .filter(|n| is_searchable(n))
        .filter(|n| {
            if let Some(df) = domain_filter {
                n.cluster == df || n.domains.iter().any(|d| d == df)
            } else {
                true
            }
        })
        .collect();

    if eligible.is_empty() {
        return SearchResult {
            query: raw_query.to_string(),
            terms,
            elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            hits: Vec::new(),
        };
    }

    // Fast path: pull top BM25 candidates from SQLite FTS5 index first (O(log N))
    let fts_map = fts_candidates(&snapshot.root, &terms, (limit * 4).max(32));
    let use_fts_subset = !fts_map.is_empty() && eligible.len() > 64;

    // Precompute term frequencies only on FTS candidates (or all nodes for small vaults)
    struct DocTokens {
        tf: HashMap<String, f64>,
        len: f64,
    }

    let mut doc_tokens: HashMap<String, DocTokens> = HashMap::new();
    let mut df_map: HashMap<String, usize> = HashMap::new();
    let mut total_len = 0.0f64;

    let scoring_pool: Vec<&Node> = if use_fts_subset {
        eligible
            .iter()
            .copied()
            .filter(|n| fts_map.contains_key(&n.id))
            .collect()
    } else {
        eligible.clone()
    };

    for node in &scoring_pool {
        let doc = snapshot.docs.get(&node.id);
        let body = doc.map(|d| d.body.as_str()).unwrap_or("");
        let mut tf: HashMap<String, f64> = HashMap::new();

        for t in tokenize(&node.title) {
            *tf.entry(t).or_insert(0.0) += 3.0;
        }
        for t in tokenize(&node.path) {
            *tf.entry(t).or_insert(0.0) += 2.0;
        }
        for tag in &node.tags {
            for t in tokenize(tag) {
                *tf.entry(t).or_insert(0.0) += 2.2;
            }
        }
        for alias in &node.aliases {
            for t in tokenize(alias) {
                *tf.entry(t).or_insert(0.0) += 2.6;
            }
        }
        for t in tokenize(body) {
            *tf.entry(t).or_insert(0.0) += 1.0;
        }

        let len = tf.values().sum::<f64>().max(1.0);
        total_len += len;

        for term in &terms {
            if tf.contains_key(term) {
                *df_map.entry(term.clone()).or_insert(0) += 1;
            }
        }
        doc_tokens.insert(node.id.clone(), DocTokens { tf, len });
    }

    let n_docs = scoring_pool.len().max(1) as f64;
    let avg_dl = (total_len / n_docs).max(1.0);
    let k1 = 1.5;
    let b = 0.75;

    let mut bm25_scores: HashMap<String, f64> = HashMap::new();
    let mut matched_terms_map: HashMap<String, Vec<String>> = HashMap::new();

    for node in &scoring_pool {
        let dt = &doc_tokens[&node.id];
        let mut score = fts_map.get(&node.id).copied().unwrap_or(0.0) * 0.25;
        let mut matched = Vec::new();

        for term in &terms {
            let f = dt.tf.get(term).copied().unwrap_or(0.0);
            if f > 0.0 {
                matched.push(term.clone());
                let df = df_map.get(term).copied().unwrap_or(0) as f64;
                let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln();
                let num = f * (k1 + 1.0);
                let den = f + k1 * (1.0 - b + b * (dt.len / avg_dl));
                score += idf * (num / den);
            }
        }

        // Exact phrase boost
        let norm_title = normalize_text(&node.title);
        let norm_q = normalize_text(raw_query);
        if norm_title.contains(&norm_q) {
            score += 2.5;
        }

        if score > 0.0 {
            bm25_scores.insert(node.id.clone(), score);
            matched_terms_map.insert(node.id.clone(), matched);
        }
    }

    // 1-hop graph expansion from top BM25 hits
    let eligible_ids: HashSet<String> = eligible.iter().map(|n| n.id.clone()).collect();
    let mut graph_boost_map: HashMap<String, f64> = HashMap::new();

    let mut top_seeds: Vec<(&String, &f64)> = bm25_scores.iter().collect();
    top_seeds.sort_by(|a, b| b.1.partial_cmp(a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (seed_id, seed_score) in top_seeds.into_iter().take(5) {
        let prop = seed_score * 0.28;
        for edge in &snapshot.edges {
            let neighbor = if edge.source == *seed_id {
                Some(&edge.target)
            } else if edge.target == *seed_id {
                Some(&edge.source)
            } else {
                None
            };
            if let Some(nb) = neighbor {
                if eligible_ids.contains(nb) {
                    let mult = match edge.kind.as_str() {
                        "typed" | "wikilink" => 1.0,
                        "provenance" => 0.85,
                        _ => 0.6,
                    };
                    let entry = graph_boost_map.entry(nb.clone()).or_insert(0.0);
                    *entry = (*entry).max(prop * mult);
                }
            }
        }
    }

    let mut hits: Vec<SearchHit> = Vec::new();
    for node in &eligible {
        let bm25 = bm25_scores.get(&node.id).copied().unwrap_or(0.0);
        let g_boost = graph_boost_map.get(&node.id).copied().unwrap_or(0.0);
        if bm25 == 0.0 && g_boost == 0.0 {
            continue;
        }

        let fresh_mult = 0.75 + 0.25 * node.freshness;
        let total = (bm25 + g_boost) * role_weight(&node.role) * fresh_mult * node.feedback_score;

        let doc = snapshot.docs.get(&node.id);
        let best_section = doc
            .and_then(|d| {
                d.sections
                    .iter()
                    .find(|s| {
                        let ns = normalize_text(&s.text);
                        terms.iter().any(|t| ns.contains(t.as_str()))
                    })
                    .or_else(|| d.sections.first())
                    .map(|s| s.heading.clone())
            })
            .unwrap_or_else(|| node.title.clone());

        let snippet = doc
            .map(|d| make_snippet(&d.body, &terms))
            .unwrap_or_else(|| node.excerpt.clone());

        hits.push(SearchHit {
            id: node.id.clone(),
            path: node.path.clone(),
            title: node.title.clone(),
            cluster: node.cluster.clone(),
            layer: node.layer.clone(),
            role: node.role.clone(),
            updated: node.updated.clone(),
            freshness_pct: node.freshness_pct,
            score: (total * 100.0).round() / 100.0,
            bm25: (bm25 * 100.0).round() / 100.0,
            graph_boost: (g_boost * 100.0).round() / 100.0,
            matched_terms: matched_terms_map.get(&node.id).cloned().unwrap_or_default(),
            via_graph: bm25 == 0.0 && g_boost > 0.0,
            best_section,
            snippet,
        });
    }

    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(limit.max(1));

    let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    SearchResult {
        query: raw_query.to_string(),
        terms,
        elapsed_ms,
        hits,
    }
}
