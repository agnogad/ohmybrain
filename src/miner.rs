use crate::db::{open_db, upsert_conclusion, BrainError};
use crate::parser::{jaccard_tokens, normalize_text};
use crate::setup::home_dir;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinedHabit {
    pub cluster_key: String,
    pub category: String,
    pub sample: String,
    pub session_count: usize,
    pub is_durable: bool,
    pub confidence: f64,
    pub harnesses: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MineReport {
    pub files_scanned: usize,
    pub files_skipped: usize,
    pub messages_parsed: usize,
    pub habits_found: usize,
    pub chores_filtered: usize,
    pub applied_conclusions: usize,
    pub habits: Vec<MinedHabit>,
}

struct Patterns {
    correction: Option<Regex>,
    rule: Option<Regex>,
    durable: Option<Regex>,
    style: Option<Regex>,
    noise: Option<Regex>,
    paste: Option<Regex>,
    secret: Option<Regex>,
}

fn patterns() -> &'static Patterns {
    static PATS: OnceLock<Patterns> = OnceLock::new();
    PATS.get_or_init(|| Patterns {
        correction: Regex::new(
            r"(?i)\b(no[,.!]|nope|wrong|not what|i said|i meant|instead|actually|undo|revert|stop|don'?t|do not|shouldn'?t|why did you|that'?s not|didn'?t ask|too (long|short|verbose|much)|yanlis|yanlış|hayir|hayır|bunun yerine|yapma|istemiyorum)\b",
        )
        .ok(),
        rule: Regex::new(
            r"(?i)\b(always|never|prefer|i like|i want|i hate|make sure|from now on|every time|by default|please use|keep it|remember|her zaman|asla|tercih|bundan sonra|varsayilan|varsayılan|unutma)\b",
        )
        .ok(),
        durable: Regex::new(
            r"(?i)\b(from now on|going forward|by default|in (the )?future|remember (that|to)|as a rule|bundan sonra|bundan boyle|bundan böyle|kural olarak)\b",
        )
        .ok(),
        style: Regex::new(
            r"(?i)\b(brief|concise|short|detailed|explain|comments?|tests?|typescript|python|rust|go|tabs|spaces|naming|format|style|commit|branch|pr\b|readme|docs?|emoji|markdown|bullet|ozet|özet|kisa|kısa|turkce|türkçe|ingilizce)\b",
        )
        .ok(),
        noise: Regex::new(
            r"(?i)^\s*(<command-|<local-command|<system-reminder|<user-prompt|<[a-z][a-z0-9-]*-command>|caveat:|\[request interrupted)",
        )
        .ok(),
        paste: Regex::new(r"(?is)<pasted_content[^>]*>.*?(</pasted_content[^>]*>|$)").ok(),
        secret: Regex::new(
            r"(sk-[A-Za-z0-9_\-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9\-]{10,}|eyJ[A-Za-z0-9_\-]{20,}\.[A-Za-z0-9_\-]{10,}|[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[a-z]{2,})",
        )
        .ok(),
    })
}

pub fn redact_secrets(input: &str) -> String {
    match patterns().secret.as_ref() {
        Some(re) => re.replace_all(input, "[REDACTED]").into_owned(),
        None => input.to_string(),
    }
}

fn clean_user_text(raw: &str) -> String {
    let pats = patterns();
    let no_paste = pats
        .paste
        .as_ref()
        .map(|re| re.replace_all(raw, " "))
        .unwrap_or_else(|| std::borrow::Cow::Borrowed(raw));
    let trimmed = no_paste.trim();
    if trimmed.is_empty()
        || pats.noise.as_ref().is_some_and(|re| re.is_match(trimmed))
    {
        return String::new();
    }
    let single_line: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    redact_secrets(&single_line)
}

fn extract_text_from_content(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            let mut parts = Vec::new();
            for item in arr {
                match item {
                    Value::String(s) => parts.push(s.as_str()),
                    Value::Object(obj) => {
                        let t = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if matches!(t, "tool_result" | "function_call_output" | "image" | "input_image") {
                            continue;
                        }
                        if let Some(txt) = obj.get("text").and_then(|v| v.as_str()) {
                            parts.push(txt);
                        }
                    }
                    _ => {}
                }
            }
            parts.join("\n")
        }
        _ => String::new(),
    }
}

fn extract_user_messages(val: &Value, default_session: &str, out: &mut Vec<(String, String)>) {
    let Some(obj) = val.as_object() else {
        if let Some(arr) = val.as_array() {
            for item in arr {
                extract_user_messages(item, default_session, out);
            }
        }
        return;
    };

    // Claude Code: {"type":"user","message":{"role":"user","content":...}}
    if obj.get("type").and_then(|v| v.as_str()) == Some("user") {
        if obj.get("isMeta").and_then(|v| v.as_bool()).unwrap_or(false)
            || obj.get("isSidechain").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            return;
        }
        if let Some(msg) = obj.get("message").and_then(|v| v.as_object()) {
            let sid = obj
                .get("sessionId")
                .and_then(|v| v.as_str())
                .unwrap_or(default_session)
                .to_string();
            if let Some(c) = msg.get("content") {
                out.push((sid, extract_text_from_content(c)));
            }
            return;
        }
    }

    // Codex response_item / user_message
    if let Some(payload) = obj.get("payload").and_then(|v| v.as_object()) {
        let ptype = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ptype == "message" && payload.get("role").and_then(|v| v.as_str()) == Some("user") {
            if let Some(c) = payload.get("content") {
                out.push((default_session.to_string(), extract_text_from_content(c)));
            }
        } else if ptype == "user_message" {
            if let Some(m) = payload.get("message").and_then(|v| v.as_str()) {
                out.push((default_session.to_string(), m.to_string()));
            }
        }
        return;
    }

    // Codex history.jsonl: {"session_id", "ts", "text"}
    if let (Some(sid), Some(txt)) = (
        obj.get("session_id").and_then(|v| v.as_str()),
        obj.get("text").and_then(|v| v.as_str()),
    ) {
        out.push((sid.to_string(), txt.to_string()));
        return;
    }

    // Generic / Gemini CLI: {"role":"user"|"human","content"|"text"|"parts":...}
    if matches!(
        obj.get("role").and_then(|v| v.as_str()),
        Some("user" | "human")
    ) {
        if let Some(c) = obj
            .get("content")
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("parts"))
        {
            out.push((default_session.to_string(), extract_text_from_content(c)));
            return;
        }
    }

    for v in obj.values() {
        if v.is_object() || v.is_array() {
            extract_user_messages(v, default_session, out);
        }
    }
}

fn default_session_sources() -> Vec<(String, PathBuf)> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    vec![
        ("claude-code".to_string(), home.join(".claude/projects")),
        ("codex".to_string(), home.join(".codex/sessions")),
        ("codex".to_string(), home.join(".codex/history.jsonl")),
        ("gemini-cli".to_string(), home.join(".gemini/tmp")),
    ]
}

fn collect_session_files(extra_paths: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let roots: Vec<(String, PathBuf)> = if extra_paths.is_empty() {
        default_session_sources()
    } else {
        extra_paths
            .iter()
            .map(|p| ("custom".to_string(), p.clone()))
            .collect()
    };

    for (harness, root_path) in roots {
        if !root_path.exists() {
            continue;
        }
        if root_path.is_file() {
            out.push((harness, root_path));
            continue;
        }
        for entry in WalkDir::new(&root_path)
            .max_depth(6)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let ext = entry
                .path()
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if matches!(ext, "jsonl" | "json") {
                out.push((harness.clone(), entry.path().to_path_buf()));
            }
        }
    }
    out
}

fn cluster_signature(text: &str) -> Option<(String, &'static str, bool)> {
    let pats = patterns();
    let has_corr = pats.correction.as_ref().is_some_and(|re| re.is_match(text));
    let has_rule = pats.rule.as_ref().is_some_and(|re| re.is_match(text));
    let has_style = pats.style.as_ref().is_some_and(|re| re.is_match(text));
    let is_durable = pats.durable.as_ref().is_some_and(|re| re.is_match(text));

    if !has_corr && !has_rule && !is_durable && !has_style {
        return None;
    }
    if text.len() < 12 || text.len() > 600 {
        return None;
    }

    let category = if is_durable || has_rule {
        "preference"
    } else if has_style {
        "style"
    } else {
        "constraint"
    };

    let stop: HashSet<&str> = [
        "the", "and", "for", "with", "that", "this", "from", "into", "your", "you", "are", "was",
        "were", "have", "has", "not", "but", "just", "please", "pls", "can", "could", "would",
        "should", "will", "use", "using", "make", "sure", "also", "again", "too", "very", "really",
        "redacted", "key", "bir", "icin", "ile", "olan", "gibi", "daha", "cok", "ama", "veya",
        "bu", "su", "o",
    ]
    .into_iter()
    .collect();

    let norm = normalize_text(text);
    let mut tokens: Vec<String> = norm
        .split_whitespace()
        .filter(|w| w.len() >= 3 && !stop.contains(*w))
        .map(String::from)
        .collect();
    if tokens.len() < 2 {
        return None;
    }
    tokens.sort();
    tokens.dedup();
    tokens.truncate(8);
    Some((tokens.join(" "), category, is_durable))
}

struct ClusterAcc {
    key: String,
    category: &'static str,
    sample: String,
    sessions: HashSet<String>,
    harnesses: HashSet<String>,
    is_durable: bool,
}

pub fn mine_sessions(
    root: &Path,
    extra_paths: &[PathBuf],
    min_sessions: usize,
    full: bool,
    apply: bool,
) -> Result<MineReport, BrainError> {
    let mut conn = open_db(root)?;
    let mut prev_state: HashMap<String, (i64, i64)> = HashMap::new();
    if !full {
        let mut stmt = conn.prepare("SELECT path, mtime_ms, size FROM miner_state")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (p, m, s) = row?;
            prev_state.insert(p, (m, s));
        }
    }

    let files = collect_session_files(extra_paths);
    let mut files_scanned = 0usize;
    let mut files_skipped = 0usize;
    let mut messages_parsed = 0usize;
    let mut clusters: Vec<ClusterAcc> = Vec::new();
    let mut new_states: Vec<(String, i64, i64)> = Vec::new();

    for (harness, path) in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let size = meta.len() as i64;
        let path_str = path.to_string_lossy().into_owned();

        if !full && prev_state.get(&path_str) == Some(&(mtime_ms, size)) {
            files_skipped += 1;
            continue;
        }
        files_scanned += 1;
        new_states.push((path_str.clone(), mtime_ms, size));

        let default_sid = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("session")
            .to_string();

        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let mut raw_msgs: Vec<(String, String)> = Vec::new();
        if ext == "jsonl" {
            if let Ok(f) = fs::File::open(&path) {
                for line in BufReader::new(f).lines().map_while(Result::ok) {
                    let t = line.trim();
                    if t.is_empty() {
                        continue;
                    }
                    if let Ok(val) = serde_json::from_str::<Value>(t) {
                        extract_user_messages(&val, &default_sid, &mut raw_msgs);
                    }
                }
            }
        } else if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                extract_user_messages(&val, &default_sid, &mut raw_msgs);
            }
        }

        for (sid, raw_text) in raw_msgs {
            let cleaned = clean_user_text(&raw_text);
            if cleaned.is_empty() {
                continue;
            }
            messages_parsed += 1;
            if let Some((sig, cat, durable)) = cluster_signature(&cleaned) {
                let sample: String = cleaned.chars().take(180).collect();
                let matched_idx = clusters
                    .iter()
                    .position(|c| jaccard_tokens(&c.key, &sig) >= 0.45);
                if let Some(idx) = matched_idx {
                    let entry = &mut clusters[idx];
                    entry.sessions.insert(sid);
                    entry.harnesses.insert(harness.clone());
                    if durable {
                        entry.is_durable = true;
                    }
                } else {
                    let mut sessions = HashSet::new();
                    sessions.insert(sid);
                    let mut harnesses = HashSet::new();
                    harnesses.insert(harness.clone());
                    clusters.push(ClusterAcc {
                        key: sig,
                        category: cat,
                        sample,
                        sessions,
                        harnesses,
                        is_durable: durable,
                    });
                }
            }
        }
    }

    if !new_states.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO miner_state(path, mtime_ms, size) VALUES(?1, ?2, ?3)
                 ON CONFLICT(path) DO UPDATE SET mtime_ms=excluded.mtime_ms, size=excluded.size",
            )?;
            for (p, m, s) in new_states {
                stmt.execute(rusqlite::params![p, m, s])?;
            }
        }
        tx.commit()?;
    }

    let min_sess = min_sessions.max(1);
    let mut habits = Vec::new();
    let mut chores_filtered = 0usize;
    let mut applied_conclusions = 0usize;

    for acc in clusters {
        let sc = acc.sessions.len();
        if sc >= min_sess || acc.is_durable {
            let conf = if acc.is_durable {
                0.90
            } else {
                (0.65 + (sc as f64 * 0.08)).min(0.95)
            };
            let mut harnesses: Vec<String> = acc.harnesses.into_iter().collect();
            harnesses.sort();
            if apply && upsert_conclusion(root, "user", &acc.sample, acc.category, conf, &[]).is_ok()
            {
                applied_conclusions += 1;
            }
            habits.push(MinedHabit {
                cluster_key: acc.key,
                category: acc.category.to_string(),
                sample: acc.sample,
                session_count: sc,
                is_durable: acc.is_durable,
                confidence: (conf * 100.0).round() / 100.0,
                harnesses,
            });
        } else {
            chores_filtered += 1;
        }
    }

    habits.sort_by(|a, b| {
        b.session_count
            .cmp(&a.session_count)
            .then_with(|| b.is_durable.cmp(&a.is_durable))
    });
    habits.truncate(25);

    Ok(MineReport {
        files_scanned,
        files_skipped,
        messages_parsed,
        habits_found: habits.len(),
        chores_filtered,
        applied_conclusions,
        habits,
    })
}
