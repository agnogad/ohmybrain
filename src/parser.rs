use crate::model::{DecisionItem, NodeDecisions, Section, TypedLink};
use chrono::{NaiveDate, Utc};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub fn sha256_hex(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'ç' | 'Ç' => 'c',
            'ğ' | 'Ğ' => 'g',
            'ı' | 'İ' => 'i',
            'ö' | 'Ö' => 'o',
            'ş' | 'Ş' => 's',
            'ü' | 'Ü' => 'u',
            'â' | 'Â' => 'a',
            'î' | 'Î' => 'i',
            'û' | 'Û' => 'u',
            other => other,
        };
        for lc in mapped.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

pub fn tokenize(input: &str) -> Vec<String> {
    static STOP_WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    let stops = STOP_WORDS.get_or_init(|| {
        [
            "the", "and", "for", "with", "that", "this", "from", "into", "are", "was", "were",
            "have", "has", "had", "not", "but", "you", "your", "our", "can", "will", "all", "any",
            "ve", "veya", "ile", "bir", "bu", "su", "icin", "gibi", "ama", "fakat", "daha", "cok",
            "olarak", "olan", "kadar", "sonra", "once", "her", "hem", "ise", "de", "da", "mi", "mu",
        ]
        .into_iter()
        .collect()
    });
    static WORD_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = WORD_RE.get_or_init(|| Regex::new(r"[a-z0-9]+").ok()).as_ref() else {
        return Vec::new();
    };

    let norm = normalize_text(input);
    re.find_iter(&norm)
        .map(|m| m.as_str().to_string())
        .filter(|t| t.len() >= 2 && !stops.contains(t.as_str()))
        .collect()
}

#[derive(Debug, Default, Clone)]
pub struct Frontmatter {
    pub scalars: HashMap<String, String>,
    pub lists: HashMap<String, Vec<String>>,
}

impl Frontmatter {
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.scalars.get(key).map(|s| s.as_str())
    }

    pub fn get_list(&self, key: &str) -> Vec<String> {
        if let Some(v) = self.lists.get(key) {
            return v.clone();
        }
        if let Some(s) = self.scalars.get(key) {
            let trimmed = s.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                return trimmed[1..trimmed.len() - 1]
                    .split(',')
                    .map(|x| x.trim().trim_matches('"').trim_matches('\'').to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
            }
            if !trimmed.is_empty() {
                return vec![trimmed.to_string()];
            }
        }
        Vec::new()
    }
}

pub fn parse_frontmatter(raw: &str) -> (Frontmatter, String) {
    let normalized = raw.replace("\r\n", "\n");
    if !normalized.starts_with("---\n") {
        return (Frontmatter::default(), normalized);
    }
    let rest = &normalized[4..];
    let Some(end_idx) = rest.find("\n---\n").or_else(|| {
        if rest.ends_with("\n---") {
            Some(rest.len() - 4)
        } else {
            None
        }
    }) else {
        return (Frontmatter::default(), normalized);
    };

    let yaml_block = &rest[..end_idx];
    let body_start = if rest[end_idx..].starts_with("\n---\n") {
        end_idx + 5
    } else {
        rest.len()
    };
    let body = rest[body_start..].to_string();

    let mut fm = Frontmatter::default();
    let mut current_list_key: Option<String> = None;

    for line in yaml_block.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            if let Some(ref key) = current_list_key {
                let item = rest
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string();
                if !item.is_empty() {
                    fm.lists.entry(key.clone()).or_default().push(item);
                }
            }
            continue;
        }
        if let Some(colon_pos) = trimmed.find(':') {
            let key = trimmed[..colon_pos].trim().to_string();
            let val = trimmed[colon_pos + 1..]
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if val.is_empty() {
                current_list_key = Some(key);
            } else {
                current_list_key = None;
                fm.scalars.insert(key, val);
            }
        }
    }

    (fm, body)
}

pub struct NodeClass {
    pub cluster: String,
    pub layer: String,
    pub role: String,
}

pub fn classify_node(rel_path: &str, fm: &Frontmatter) -> NodeClass {
    let lower = rel_path.to_lowercase();
    let explicit_role = fm.get_str("role").map(|s| s.to_lowercase());

    if lower.starts_with("domains/") {
        let parts: Vec<&str> = rel_path.split('/').collect();
        let cluster = parts.get(1).copied().unwrap_or("domains").to_string();
        let file = parts.last().copied().unwrap_or("");
        let role = explicit_role.unwrap_or_else(|| match file.to_uppercase().as_str() {
            "STATE.MD" => "state".to_string(),
            "PLAYBOOK.MD" => "playbook".to_string(),
            "DECISIONS.MD" => "decisions".to_string(),
            _ => "note".to_string(),
        });
        return NodeClass {
            cluster,
            layer: "compiled".to_string(),
            role,
        };
    }

    if lower.starts_with("raw/") {
        let role = explicit_role.unwrap_or_else(|| {
            if lower.contains("inbox") {
                "raw-inbox".to_string()
            } else {
                "raw-capture".to_string()
            }
        });
        return NodeClass {
            cluster: "raw".to_string(),
            layer: "raw".to_string(),
            role,
        };
    }

    if lower.starts_with("tasks/") {
        return NodeClass {
            cluster: "tasks".to_string(),
            layer: "compiled".to_string(),
            role: explicit_role.unwrap_or_else(|| "task".to_string()),
        };
    }

    if lower.starts_with("core/") {
        let role = explicit_role.unwrap_or_else(|| {
            if lower.contains("handoff") {
                "handoff".to_string()
            } else if lower.contains("principles") || lower.contains("kurallar") {
                "principles".to_string()
            } else if lower.contains("profile") {
                "profile".to_string()
            } else {
                "core".to_string()
            }
        });
        return NodeClass {
            cluster: "core".to_string(),
            layer: "core".to_string(),
            role,
        };
    }

    NodeClass {
        cluster: "core".to_string(),
        layer: "core".to_string(),
        role: explicit_role.unwrap_or_else(|| "note".to_string()),
    }
}

pub fn extract_title(rel_path: &str, fm: &Frontmatter, body: &str) -> String {
    if let Some(t) = fm.get_str("title") {
        if !t.trim().is_empty() {
            return t.trim().to_string();
        }
    }
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let clean = rest.trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    rel_path
        .rsplit('/')
        .next()
        .unwrap_or(rel_path)
        .trim_end_matches(".md")
        .to_string()
}

pub fn extract_excerpt(body: &str, max_len: usize) -> String {
    let mut parts = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('>') {
            continue;
        }
        parts.push(trimmed);
        if parts.join(" ").len() >= max_len {
            break;
        }
    }
    let joined = parts.join(" ");
    if joined.chars().count() <= max_len {
        joined
    } else {
        let truncated: String = joined.chars().take(max_len).collect();
        format!("{}…", truncated.trim_end())
    }
}

pub fn extract_sections(body: &str, fallback_heading: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut current_heading = fallback_heading.to_string();
    let mut current_lines: Vec<String> = Vec::new();

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## ") || trimmed.starts_with("### ") || trimmed.starts_with("# ") {
            let text = current_lines.join("\n").trim().to_string();
            if !text.is_empty() {
                sections.push(Section {
                    heading: current_heading.clone(),
                    text,
                });
            }
            current_heading = trimmed.trim_start_matches('#').trim().to_string();
            current_lines.clear();
        } else {
            current_lines.push(line.to_string());
        }
    }

    let tail = current_lines.join("\n").trim().to_string();
    if !tail.is_empty() {
        sections.push(Section {
            heading: current_heading,
            text: tail,
        });
    }

    if sections.is_empty() && !body.trim().is_empty() {
        sections.push(Section {
            heading: fallback_heading.to_string(),
            text: body.trim().to_string(),
        });
    }

    sections
}

fn strip_code_spans(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut in_fence = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push('\n');
            continue;
        }
        let mut in_inline = false;
        for ch in line.chars() {
            if ch == '`' {
                in_inline = !in_inline;
            } else if !in_inline {
                out.push(ch);
            }
        }
        out.push('\n');
    }
    out
}

pub fn extract_links(content: &str) -> (Vec<TypedLink>, Vec<String>) {
    static TYPED_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static PLAIN_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let typed_re = TYPED_RE.get_or_init(|| {
        Regex::new(r"(?m)(?:^|\s)([a-zA-Z_-]+)::\s*\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|[^\]]+)?\]\]").ok()
    });
    let plain_re =
        PLAIN_RE.get_or_init(|| Regex::new(r"\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|[^\]]+)?\]\]").ok());

    let clean_content = strip_code_spans(content);
    let mut typed = Vec::new();
    let mut typed_targets = HashSet::new();

    if let Some(typed_re) = typed_re {
        for cap in typed_re.captures_iter(&clean_content) {
        let relation = cap[1].trim().to_lowercase();
        let target = cap[2].trim().trim_end_matches(".md").to_string();
        if !target.is_empty() && !target.contains("...") {
            typed_targets.insert(target.clone());
            typed.push(TypedLink { target, relation });
        }
        }
    }

    let mut plain = Vec::new();
    let mut seen_plain = HashSet::new();
    if let Some(plain_re) = plain_re {
        for cap in plain_re.captures_iter(&clean_content) {
            let target = cap[1].trim().trim_end_matches(".md").to_string();
            if !target.is_empty()
                && !target.contains("...")
                && !typed_targets.contains(&target)
                && seen_plain.insert(target.clone())
            {
                plain.push(target);
            }
        }
    }

    (typed, plain)
}

pub fn parse_decisions(node_id: &str, rel_path: &str, body: &str, role: &str) -> (NodeDecisions, Vec<DecisionItem>) {
    static DEC_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = DEC_RE.get_or_init(|| {
        Regex::new(r"\[(ACTIVE|HYPOTHESIS|SUPERSEDED|REJECTED|DEAD-END)\]\s*(?:\*\*([^*]+)\*\*)?(.*)").ok()
    }).as_ref() else {
        return (NodeDecisions::default(), Vec::new());
    };

    let mut counts = NodeDecisions::default();
    let mut items = Vec::new();

    if role != "decisions"
        && !body.contains("[ACTIVE]")
        && !body.contains("[REJECTED]")
        && !body.contains("[SUPERSEDED]")
        && !body.contains("[HYPOTHESIS]")
        && !body.contains("[DEAD-END]")
    {
        return (counts, items);
    }

    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(cap) = re.captures(trimmed) {
            let status = cap[1].to_lowercase();
            match status.as_str() {
                "active" => counts.active += 1,
                "hypothesis" => counts.hypothesis += 1,
                "superseded" => counts.superseded += 1,
                "rejected" => counts.rejected += 1,
                "dead-end" => counts.dead_end += 1,
                _ => {}
            }
            let raw_head = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let tail = cap.get(3).map(|m| m.as_str().trim().trim_start_matches(':').trim()).unwrap_or("");
            let (date, title) = if let Some((d, t)) = raw_head.split_once('·') {
                (d.trim().to_string(), t.trim().to_string())
            } else if !raw_head.is_empty() {
                (String::new(), raw_head.to_string())
            } else {
                (String::new(), tail.chars().take(60).collect())
            };
            items.push(DecisionItem {
                status,
                title,
                date,
                node_id: node_id.to_string(),
                path: rel_path.to_string(),
                text: tail.to_string(),
            });
        }
    }

    (counts, items)
}

pub fn compute_freshness(
    updated_str: &str,
    mtime_ms: u64,
    role: &str,
    layer: &str,
    stale_days: u64,
) -> (f64, u64, f64, bool) {
    let now = Utc::now();
    let age_days = if let Ok(date) = NaiveDate::parse_from_str(updated_str.trim(), "%Y-%m-%d") {
        let today = now.date_naive();
        (today - date).num_days().max(0) as f64
    } else {
        let now_ms = now.timestamp_millis().max(0) as f64;
        ((now_ms - mtime_ms as f64).max(0.0)) / 86_400_000.0
    };

    let half_life = if role == "state" || role == "handoff" {
        stale_days.max(1) as f64
    } else if layer == "raw" {
        (stale_days.max(1) as f64) * 2.0
    } else {
        (stale_days.max(1) as f64) * 3.0
    };

    let freshness = (-age_days / half_life).exp().clamp(0.12, 1.0);
    let freshness_pct = (freshness * 100.0).round() as u64;
    let is_stale = (role == "state" || role == "handoff") && age_days > stale_days as f64;

    (freshness, freshness_pct, (age_days * 10.0).round() / 10.0, is_stale)
}

/// Infer Hindsight-style memory taxonomy (`world` | `experience` | `observation` | `belief`).
pub fn infer_memory_type(role: &str, tags: &[String], fm: &Frontmatter, body: &str) -> String {
    if let Some(explicit) = fm.get_str("memory_type").or_else(|| fm.get_str("memoryType")) {
        let norm = explicit.trim().to_lowercase();
        if matches!(norm.as_str(), "world" | "experience" | "observation" | "belief") {
            return norm;
        }
    }
    let lower_tags: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
    if lower_tags.iter().any(|t| matches!(t.as_str(), "experience" | "bug" | "fix" | "lesson" | "error" | "correction")) {
        return "experience".to_string();
    }
    if lower_tags.iter().any(|t| matches!(t.as_str(), "belief" | "hypothesis" | "preference" | "mental-model")) {
        return "belief".to_string();
    }
    if lower_tags.iter().any(|t| matches!(t.as_str(), "observation" | "synthesis" | "dream" | "summary")) {
        return "observation".to_string();
    }

    match role {
        "decisions" | "principles" | "profile" => "belief".to_string(),
        "state" | "handoff" => "observation".to_string(),
        "task" | "receipt" => "experience".to_string(),
        "raw-capture" | "raw-inbox" => {
            let lower = body.to_lowercase();
            if lower.contains("hata") || lower.contains("error") || lower.contains("fix")
                || lower.contains("bug") || lower.contains("correction") || lower.contains("düzel")
            {
                "experience".to_string()
            } else if lower.contains("[hypothesis]") || lower.contains("tercih") || lower.contains("prefer") {
                "belief".to_string()
            } else {
                "world".to_string()
            }
        }
        _ => "world".to_string(),
    }
}

/// Deterministic, zero-LLM entity extraction: frontmatter `entities`, `[[wikilinks]]`,
/// `@peer` mentions, backticked identifiers, and CamelCase/PascalCase terms.
pub fn extract_entities(title: &str, body: &str, fm: &Frontmatter, links: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push_ent = |raw: &str| {
        let trimmed = raw.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_' && c != '/');
        if trimmed.len() < 3 || trimmed.len() > 48 {
            return;
        }
        let key = normalize_text(trimmed);
        if key.len() < 3 || matches!(key.as_str(), "true" | "false" | "null" | "none" | "todo" | "note" | "http" | "https") {
            return;
        }
        if seen.insert(key.clone()) {
            out.push(key);
        }
    };

    for e in fm.get_list("entities") {
        push_ent(&e);
    }
    for l in links {
        let stem = l.rsplit('/').next().unwrap_or(l).trim_end_matches(".md");
        push_ent(stem);
    }

    let stripped = strip_code_spans(body);
    let combined = format!("{} {}", title, stripped);

    // @peer mentions and backticked technical identifiers in original body
    if let Ok(re_at) = Regex::new(r"@([a-zA-Z0-9_-]{2,32})") {
        for cap in re_at.captures_iter(&combined) {
            if let Some(m) = cap.get(1) {
                push_ent(m.as_str());
            }
        }
    }
    if let Ok(re_bt) = Regex::new(r"`([a-zA-Z0-9_./:-]{3,42})`") {
        for cap in re_bt.captures_iter(body) {
            if let Some(m) = cap.get(1) {
                let val = m.as_str();
                if !val.contains(' ') {
                    push_ent(val);
                }
            }
        }
    }
    // PascalCase / CamelCase / snake_case identifiers
    if let Ok(re_ident) = Regex::new(r"\b([A-Z][a-z0-9]+[A-Z][a-zA-Z0-9]+|[a-z]{2,}_[a-z0-9_]{2,})\b") {
        for cap in re_ident.captures_iter(&combined) {
            if let Some(m) = cap.get(1) {
                push_ent(m.as_str());
            }
        }
    }

    out.truncate(24);
    out
}

pub fn char_trigrams(text: &str) -> HashSet<String> {
    let norm = normalize_text(text);
    let mut set = HashSet::new();
    let chars: Vec<char> = norm.chars().collect();
    if chars.len() < 3 {
        if !norm.is_empty() {
            set.insert(norm);
        }
        return set;
    }
    for w in chars.windows(3) {
        let g: String = w.iter().collect();
        if !g.trim().is_empty() {
            set.insert(g);
        }
    }
    set
}

pub fn trigram_similarity(a: &str, b: &str) -> f64 {
    let ta = char_trigrams(a);
    let tb = char_trigrams(b);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = (ta.len() + tb.len()) as f64 - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

pub fn jaccard_tokens(a: &str, b: &str) -> f64 {
    let ta: HashSet<String> = tokenize(a).into_iter().collect();
    let tb: HashSet<String> = tokenize(b).into_iter().collect();
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = (ta.len() + tb.len()) as f64 - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// Extract optional `(since, until)` YYYY-MM-DD bounds from natural temporal hints in a query.
pub fn extract_temporal_hint(query: &str) -> Option<(String, String)> {
    let q = normalize_text(query);
    let today = Utc::now().date_naive();
    let fmt = |d: NaiveDate| d.format("%Y-%m-%d").to_string();

    if q.contains("today") || q.contains("bugun") {
        let d = fmt(today);
        return Some((d.clone(), d));
    }
    if q.contains("yesterday") || q.contains("dun") {
        let y = fmt(today - chrono::Duration::days(1));
        return Some((y.clone(), y));
    }
    if q.contains("last 7 days") || q.contains("son 7 gun") || q.contains("last week") || q.contains("gecen hafta") {
        return Some((fmt(today - chrono::Duration::days(7)), fmt(today)));
    }
    if q.contains("last 30 days") || q.contains("son 30 gun") || q.contains("last month") || q.contains("gecen ay") {
        return Some((fmt(today - chrono::Duration::days(30)), fmt(today)));
    }
    None
}
