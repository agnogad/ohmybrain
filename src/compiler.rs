use crate::model::{BrainSnapshot, CompiledContext, CompiledSection};
use crate::parser::{normalize_text, tokenize};
use crate::search::hybrid_search;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        (text.len() as f64 / 3.8).ceil() as usize
    }
}

fn resolve_domain_id(snapshot: &BrainSnapshot, input: Option<&str>) -> Option<String> {
    let raw = input?.trim();
    if raw.is_empty() || raw == "all" {
        return None;
    }
    let q = normalize_text(raw);
    if let Some(exact) = snapshot.domains.iter().find(|d| normalize_text(&d.id) == q) {
        return Some(exact.id.clone());
    }
    if let Some(partial) = snapshot.domains.iter().find(|d| {
        normalize_text(&d.id).contains(&q)
            || normalize_text(&d.short).contains(&q)
            || normalize_text(&d.label).contains(&q)
    }) {
        return Some(partial.id.clone());
    }
    Some(raw.to_string())
}

fn role_priority(role: &str) -> f64 {
    match role {
        "playbook" => 1.35,
        "decisions" => 1.30,
        "state" => 1.25,
        "handoff" => 1.15,
        "principles" => 1.10,
        "task" => 1.08,
        "note" => 1.00,
        "raw-capture" => 0.78,
        _ => 0.85,
    }
}

fn role_order(role: &str) -> u8 {
    match role {
        "playbook" => 0,
        "decisions" => 1,
        "state" => 2,
        "handoff" => 3,
        "principles" => 4,
        "task" => 5,
        "note" => 6,
        "raw-capture" => 7,
        _ => 8,
    }
}

fn filter_scoped_lines(text: &str, domain_id: Option<&str>) -> String {
    let Some(dom) = domain_id else {
        return text.to_string();
    };
    let norm_dom = normalize_text(dom);
    let short_dom = norm_dom
        .split('-')
        .skip_while(|p| p.chars().all(|c| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join("-");

    let mut out = Vec::new();
    for line in text.lines() {
        let lower = normalize_text(line);
        let tag_pos = lower.find("[kapsam:").or_else(|| lower.find("[scope:"));
        if let Some(pos) = tag_pos {
            if let Some(end) = lower[pos..].find(']') {
                let inner = &lower[pos..pos + end];
                let val = inner.split(':').nth(1).unwrap_or("").trim();
                let matches = val.split(',').any(|part| {
                    let p = part.trim();
                    p == "genel"
                        || p == "global"
                        || p == norm_dom
                        || (!short_dom.is_empty() && (p == short_dom || norm_dom.contains(p)))
                });
                if !matches {
                    continue;
                }
            }
        }
        out.push(line);
    }
    out.join("\n")
}

struct Candidate {
    node_id: String,
    path: String,
    heading: String,
    role: String,
    updated: String,
    freshness_pct: u64,
    text: String,
    score: f64,
    rendered: String,
    tokens: usize,
}

fn format_block(path: &str, heading: &str, updated: &str, text: &str) -> String {
    format!(
        "### {} · `{}`\n[source: {}#{}, updated: {}]\n\n{}\n",
        heading, path, path, heading, updated, text
    )
}

fn collect_candidates(
    snapshot: &BrainSnapshot,
    domain: Option<&str>,
    query: Option<&str>,
    max_tokens: usize,
    include_core: bool,
    include_raw: bool,
) -> (String, String, usize, Vec<Candidate>) {
    let budget = max_tokens.clamp(250, 8000);
    let q_str = query.unwrap_or("").trim().to_string();
    let domain_id = resolve_domain_id(snapshot, domain);

    let query_terms = tokenize(&q_str);
    let mut search_boost: HashMap<String, f64> = HashMap::new();
    if !q_str.is_empty() {
        let sr = hybrid_search(snapshot, &q_str, domain_id.as_deref(), 16);
        for hit in sr.hits {
            search_boost.insert(hit.id, hit.score);
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();

    for node in &snapshot.nodes {
        // Privacy, untrusted & rejected isolation
        if node.visibility == "private" || node.visibility == "untrusted" || node.validity == "rejected" {
            continue;
        }
        if !include_raw && node.layer == "raw" {
            continue;
        }

        let in_domain = match &domain_id {
            Some(dom) => {
                (node.layer == "compiled" && node.cluster == *dom)
                    || node.domains.iter().any(|d| d == dom)
                    || (include_core && node.layer == "core")
            }
            None => true,
        };
        if !in_domain {
            continue;
        }

        let Some(doc) = snapshot.docs.get(&node.id) else {
            continue;
        };
        let boost = search_boost.get(&node.id).copied().unwrap_or(0.0);

        for sec in &doc.sections {
            let scoped_text = filter_scoped_lines(&sec.text, domain_id.as_deref());
            if scoped_text.trim().is_empty() {
                continue;
            }
            let norm_sec = normalize_text(&format!("{} {}", sec.heading, scoped_text));
            let term_hits = query_terms
                .iter()
                .filter(|t| norm_sec.contains(t.as_str()))
                .count() as f64;

            let domain_bonus = if domain_id.as_ref().map(|d| node.cluster == *d).unwrap_or(false) {
                1.4
            } else {
                1.0
            };
            let entity_hits = query_terms
                .iter()
                .filter(|t| node.entities.iter().any(|e| e.contains(t.as_str())))
                .count() as f64;
            let conf_mult = 0.70 + 0.30 * node.confidence;

            let score = ((role_priority(&node.role) * domain_bonus * (0.6 + 0.4 * node.freshness))
                + boost * 0.45
                + term_hits * 0.8
                + entity_hits * 1.1)
                * conf_mult
                * node.feedback_score;

            let rendered = format_block(&node.path, &sec.heading, &node.updated, &scoped_text);
            let tokens = estimate_tokens(&rendered);

            candidates.push(Candidate {
                node_id: node.id.clone(),
                path: node.path.clone(),
                heading: sec.heading.clone(),
                role: node.role.clone(),
                updated: node.updated.clone(),
                freshness_pct: node.freshness_pct,
                text: scoped_text,
                score,
                rendered,
                tokens,
            });
        }
    }

    candidates.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let dom_label = domain_id.unwrap_or_else(|| "global".into());
    (dom_label, q_str, budget, candidates)
}

pub fn compile_context(
    snapshot: &BrainSnapshot,
    domain: Option<&str>,
    query: Option<&str>,
    max_tokens: usize,
    include_core: bool,
    include_raw: bool,
) -> CompiledContext {
    let t0 = Instant::now();
    let (dom_label, q_str, budget, candidates) =
        collect_candidates(snapshot, domain, query, max_tokens, include_core, include_raw);
    let header = format!(
        "# Context Brief (`{}`)\n> Budget: {} tokens · Query: {}\n\n",
        dom_label,
        budget,
        if q_str.is_empty() { "overview" } else { &q_str }
    );
    let mut used_tokens = estimate_tokens(&header);
    let mut packed: Vec<Candidate> = Vec::new();
    let mut included_set: HashSet<String> = HashSet::new();
    let mut omitted_count = 0usize;

    // Honcho-style active peer conclusions (when include_core is enabled & budget allows)
    let mut conclusion_block = String::new();
    if include_core && budget >= 500 {
        if let Ok(conclusions) = crate::db::list_conclusions(&snapshot.root, Some("user")) {
            let high_conf: Vec<_> = conclusions
                .into_iter()
                .filter(|c| c.confidence >= 0.75)
                .take(5)
                .collect();
            if !high_conf.is_empty() {
                let mut blk = String::from("### Peer Conclusions (`user`)\n");
                for c in high_conf {
                    blk.push_str(&format!("- [{} | {:.0}%] {}\n", c.category, c.confidence * 100.0, c.statement));
                }
                blk.push('\n');
                let tok = estimate_tokens(&blk);
                if used_tokens + tok <= (budget / 3).max(160) {
                    used_tokens += tok;
                    conclusion_block = blk;
                }
            }
        }
    }

    for cand in candidates {
        if used_tokens + cand.tokens <= budget {
            used_tokens += cand.tokens;
            included_set.insert(cand.node_id.clone());
            packed.push(cand);
        } else if packed.is_empty() || budget.saturating_sub(used_tokens) > 90 {
            let remain_tokens = budget.saturating_sub(used_tokens).saturating_sub(30);
            let avail_chars = (remain_tokens as f64 * 3.4) as usize;
            if avail_chars >= 60 {
                let clipped: String = cand.text.chars().take(avail_chars).collect();
                let trimmed_text = format!("{}\n…[trimmed to token budget]", clipped.trim_end());
                let rendered = format_block(&cand.path, &cand.heading, &cand.updated, &trimmed_text);
                let tokens = estimate_tokens(&rendered);
                if used_tokens + tokens <= budget {
                    used_tokens += tokens;
                    included_set.insert(cand.node_id.clone());
                    packed.push(Candidate {
                        rendered,
                        tokens,
                        text: trimmed_text,
                        ..cand
                    });
                    continue;
                }
            }
            omitted_count += 1;
        } else {
            omitted_count += 1;
        }
    }

    packed.sort_by_key(|c| role_order(&c.role));

    let mut markdown = header;
    if !conclusion_block.is_empty() {
        markdown.push_str(&conclusion_block);
    }
    for c in &packed {
        markdown.push_str(&c.rendered);
        markdown.push('\n');
    }

    let included_nodes: Vec<String> = included_set.into_iter().collect();
    let included_sections = packed
        .into_iter()
        .map(|p| CompiledSection {
            node_id: p.node_id,
            path: p.path,
            heading: p.heading,
            role: p.role,
            tokens: p.tokens,
            freshness_pct: p.freshness_pct,
            updated: p.updated,
        })
        .collect();

    let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    CompiledContext {
        used_tokens: estimate_tokens(&markdown),
        max_tokens: budget,
        domain: dom_label,
        query: q_str,
        markdown,
        included_nodes,
        included_sections,
        omitted_count,
        elapsed_ms,
    }
}

/// Progressive-disclosure index: returns compact entries with token cost so agents
/// only pull full sections via `brain_section` when needed.
pub fn compile_context_index(
    snapshot: &BrainSnapshot,
    domain: Option<&str>,
    query: Option<&str>,
    max_tokens: usize,
    include_core: bool,
    include_raw: bool,
) -> CompiledContext {
    let t0 = Instant::now();
    let (dom_label, q_str, budget, candidates) =
        collect_candidates(snapshot, domain, query, max_tokens, include_core, include_raw);

    let header = format!(
        "# Context Index (`{}`)\n> Budget: {} tokens · Query: {} · Use `brain_section` to fetch full text.\n\n",
        dom_label,
        budget,
        if q_str.is_empty() { "overview" } else { &q_str }
    );
    let mut markdown = header;
    let mut used_tokens = estimate_tokens(&markdown);
    let mut included_set: HashSet<String> = HashSet::new();
    let mut included_sections: Vec<CompiledSection> = Vec::new();
    let mut omitted_count = 0usize;

    for cand in candidates {
        let line = format!(
            "- **{}** · `{}` [{} · {}% · ~{} tok · {}]\n",
            cand.heading, cand.path, cand.role, cand.freshness_pct, cand.tokens, cand.updated
        );
        let line_tokens = estimate_tokens(&line);
        if used_tokens + line_tokens <= budget {
            used_tokens += line_tokens;
            markdown.push_str(&line);
            included_set.insert(cand.node_id.clone());
            included_sections.push(CompiledSection {
                node_id: cand.node_id,
                path: cand.path,
                heading: cand.heading,
                role: cand.role,
                tokens: cand.tokens,
                freshness_pct: cand.freshness_pct,
                updated: cand.updated,
            });
        } else {
            omitted_count += 1;
        }
    }

    let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    CompiledContext {
        used_tokens: estimate_tokens(&markdown),
        max_tokens: budget,
        domain: dom_label,
        query: q_str,
        markdown,
        included_nodes: included_set.into_iter().collect(),
        included_sections,
        omitted_count,
        elapsed_ms,
    }
}

/// Fetch a single note or heading section from the snapshot, enforcing visibility isolation.
pub fn read_section(snapshot: &BrainSnapshot, path: &str, heading: Option<&str>) -> Result<String, String> {
    let target = path.trim().replace('\\', "/");
    let target_no_ext = target.trim_end_matches(".md");
    let node = snapshot
        .nodes
        .iter()
        .find(|n| n.path == target || n.id == target_no_ext || n.path.trim_end_matches(".md") == target_no_ext)
        .ok_or_else(|| format!("Note not found: {}", path))?;

    if node.visibility == "private" || node.visibility == "untrusted" {
        return Err(format!("Access denied: '{}' is {}", node.path, node.visibility));
    }

    let doc = snapshot
        .docs
        .get(&node.id)
        .ok_or_else(|| format!("Document content unavailable for {}", node.path))?;

    if let Some(h) = heading.map(str::trim).filter(|s| !s.is_empty()) {
        let norm_h = normalize_text(h);
        let matched = doc
            .sections
            .iter()
            .find(|s| normalize_text(&s.heading) == norm_h)
            .or_else(|| doc.sections.iter().find(|s| normalize_text(&s.heading).contains(&norm_h)))
            .ok_or_else(|| format!("Section '{}' not found in {}", h, node.path))?;
        return Ok(format_block(&node.path, &matched.heading, &node.updated, &matched.text));
    }

    let mut out = format!("# {} · `{}`\n[updated: {}, role: {}]\n\n", node.title, node.path, node.updated, node.role);
    for sec in &doc.sections {
        out.push_str(&format!("## {}\n{}\n\n", sec.heading, sec.text));
    }
    Ok(out)
}
