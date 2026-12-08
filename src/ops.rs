use crate::db::{list_recap, open_db, sync_vault, BrainError};
use crate::lint::lint_brain;
use crate::model::BrainSnapshot;
use crate::parser::tokenize;
use crate::setup::home_dir;
use chrono::Utc;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactResult {
    pub compacted: Vec<String>,
    pub archive_path: Option<String>,
}

pub fn compact_vault(root: &Path, max_chars: usize) -> Result<CompactResult, BrainError> {
    let limit = max_chars.max(800);
    let month = Utc::now().format("%Y-%m").to_string();
    let archive_rel = format!("archive/{}.md", month);
    let archive_full = root.join(&archive_rel);
    let mut compacted = Vec::new();
    let mut archived_chunks = Vec::new();

    // 1. Compact log.md (keep newest 25 bullet lines if over limit)
    let log_path = root.join("log.md");
    if log_path.exists() {
        let raw = fs::read_to_string(&log_path)?;
        if raw.len() > limit {
            let lines: Vec<&str> = raw.lines().collect();
            let split_at = lines.len().saturating_sub(25);
            if split_at > 2 {
                let older = lines[..split_at].join("\n");
                let newer = lines[split_at..].join("\n");
                archived_chunks.push(format!("## log.md ({})\n\n{}\n", Utc::now().format("%Y-%m-%d"), older));
                let updated_log = format!(
                    "# Brain Log\n\n> Older entries archived verbatim to [[{}]].\n\n{}\n",
                    archive_rel.trim_end_matches(".md"),
                    newer
                );
                fs::write(&log_path, updated_log)?;
                compacted.push("log.md".to_string());
            }
        }
    }

    // 2. Compact core/handoff.md (keep top half / latest sections if over limit)
    let handoff_path = root.join("core/handoff.md");
    if handoff_path.exists() {
        let raw = fs::read_to_string(&handoff_path)?;
        if raw.len() > limit {
            let lines: Vec<&str> = raw.lines().collect();
            let keep = (lines.len() / 2).max(20).min(lines.len());
            if keep < lines.len() {
                let kept = lines[..keep].join("\n");
                let moved = lines[keep..].join("\n");
                archived_chunks.push(format!(
                    "## core/handoff.md ({})\n\n{}\n",
                    Utc::now().format("%Y-%m-%d"),
                    moved
                ));
                let updated = format!(
                    "{}\n\n> Older handoff lines archived verbatim to [[{}]].\n",
                    kept,
                    archive_rel.trim_end_matches(".md")
                );
                fs::write(&handoff_path, updated)?;
                compacted.push("core/handoff.md".to_string());
            }
        }
    }

    if !archived_chunks.is_empty() {
        if let Some(p) = archive_full.parent() {
            fs::create_dir_all(p)?;
        }
        let body_add = archived_chunks.join("\n---\n\n");
        if archive_full.exists() {
            let mut prev = fs::read_to_string(&archive_full)?;
            prev.push_str("\n---\n\n");
            prev.push_str(&body_add);
            fs::write(&archive_full, prev)?;
        } else {
            let header = format!(
                "---\ntitle: \"Archive {}\"\nupdated: {}\nvisibility: private\nrole: archive\n---\n\n# Archive {}\n\n",
                month,
                Utc::now().format("%Y-%m-%d"),
                month
            );
            fs::write(&archive_full, format!("{}{}", header, body_add))?;
        }
        let _ = sync_vault(root)?;
        Ok(CompactResult {
            compacted,
            archive_path: Some(archive_rel),
        })
    } else {
        Ok(CompactResult {
            compacted,
            archive_path: None,
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePair {
    pub a: String,
    pub b: String,
    pub similarity: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub health_score: u64,
    pub grade: String,
    pub near_duplicates: Vec<DuplicatePair>,
    pub stale_nodes: Vec<String>,
    pub rejected_nodes: Vec<String>,
    pub broken_links_count: usize,
}

pub fn audit_vault(snapshot: &BrainSnapshot) -> AuditReport {
    let lint = lint_brain(snapshot);
    let mut token_sets: Vec<(&str, HashSet<String>)> = Vec::new();
    for node in &snapshot.nodes {
        if node.visibility == "private" {
            continue;
        }
        let body = snapshot
            .docs
            .get(&node.id)
            .map(|d| d.body.as_str())
            .unwrap_or("");
        let set: HashSet<String> = tokenize(&format!("{} {}", node.title, body))
            .into_iter()
            .take(120)
            .collect();
        if set.len() >= 8 {
            token_sets.push((node.path.as_str(), set));
        }
    }

    let mut near_duplicates = Vec::new();
    for i in 0..token_sets.len() {
        for j in (i + 1)..token_sets.len() {
            let (pa, sa) = &token_sets[i];
            let (pb, sb) = &token_sets[j];
            let inter = sa.intersection(sb).count();
            if inter == 0 {
                continue;
            }
            let union = sa.union(sb).count();
            let sim = inter as f64 / union as f64;
            if sim >= 0.70 {
                near_duplicates.push(DuplicatePair {
                    a: (*pa).to_string(),
                    b: (*pb).to_string(),
                    similarity: (sim * 100.0).round() / 100.0,
                });
            }
        }
    }

    let stale_nodes = snapshot
        .nodes
        .iter()
        .filter(|n| n.is_stale)
        .map(|n| n.path.clone())
        .collect();
    let rejected_nodes = snapshot
        .nodes
        .iter()
        .filter(|n| n.validity == "rejected")
        .map(|n| n.path.clone())
        .collect();

    AuditReport {
        health_score: lint.score,
        grade: lint.grade,
        near_duplicates,
        stale_nodes,
        rejected_nodes,
        broken_links_count: snapshot.broken_links.len(),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub version: String,
    pub vault: String,
    pub indexed_files: i64,
    pub fts_entries: i64,
    pub tasks: usize,
    pub recent_receipts_7d: usize,
    pub health_score: u64,
    pub grade: String,
    pub installed_skills: Vec<String>,
    pub registered_mcp_clients: Vec<String>,
}

pub fn doctor_report(root: &Path, snapshot: &BrainSnapshot) -> Result<DoctorReport, BrainError> {
    let conn = open_db(root)?;
    let indexed_files: i64 = conn
        .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
        .unwrap_or(0);
    let fts_entries: i64 = conn
        .query_row("SELECT COUNT(*) FROM files_fts", [], |r| r.get(0))
        .unwrap_or(0);
    let receipts = list_recap(root, 7).unwrap_or_default();
    let lint = lint_brain(snapshot);

    let mut installed_skills = Vec::new();
    if root.join(".agents/skills/ohmybrain/SKILL.md").exists() {
        installed_skills.push("vault:.agents/skills/ohmybrain/SKILL.md".into());
    }
    let mut registered_mcp_clients = Vec::new();

    if let Some(home) = home_dir() {
        for label in [
            ".agents/skills/ohmybrain/SKILL.md",
            ".gemini/skills/ohmybrain/SKILL.md",
            ".claude/skills/ohmybrain/SKILL.md",
            ".codex/skills/ohmybrain/SKILL.md",
            ".kiro/skills/ohmybrain/SKILL.md",
            ".config/opencode/skills/ohmybrain/SKILL.md",
        ] {
            if home.join(label).exists() {
                installed_skills.push(format!("~/{}", label));
            }
        }
        for (name, rel) in [
            ("Claude Code", ".claude.json"),
            ("Gemini CLI", ".gemini/settings.json"),
            ("Antigravity CLI", ".gemini/antigravity-cli/settings.json"),
            ("Antigravity", ".gemini/antigravity/mcp_config.json"),
            ("Cursor", ".cursor/mcp.json"),
            ("Windsurf", ".codeium/windsurf/mcp_config.json"),
            ("Codex", ".codex/config.toml"),
            ("OpenCode", ".config/opencode/opencode.json"),
        ] {
            let p = home.join(rel);
            if let Ok(raw) = fs::read_to_string(&p) {
                if raw.contains("ohmybrain") {
                    registered_mcp_clients.push(name.to_string());
                }
            }
        }
    }

    Ok(DoctorReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        vault: root.display().to_string(),
        indexed_files,
        fts_entries,
        tasks: snapshot.stats.tasks,
        recent_receipts_7d: receipts.len(),
        health_score: lint.score,
        grade: lint.grade,
        installed_skills,
        registered_mcp_clients,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DreamCluster {
    pub domain: String,
    pub node_paths: Vec<String>,
    pub node_titles: Vec<String>,
    pub shared_keywords: Vec<String>,
    pub draft_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DreamReport {
    pub clusters_found: usize,
    pub drafts_written: usize,
    pub clusters: Vec<DreamCluster>,
}

/// Deterministic offline consolidation: groups raw captures by domain, surfaces shared
/// keywords, and optionally writes `[HYPOTHESIS]` synthesis drafts linking them.
pub fn dream_vault(
    root: &Path,
    snapshot: &BrainSnapshot,
    min_cluster: usize,
    apply: bool,
) -> Result<DreamReport, BrainError> {
    use std::collections::HashMap;

    let min_size = min_cluster.max(2);
    let mut by_domain: HashMap<String, Vec<&crate::model::Node>> = HashMap::new();

    for node in &snapshot.nodes {
        if node.layer != "raw"
            || node.role != "raw-capture"
            || node.visibility == "private"
            || node.visibility == "untrusted"
            || node.validity == "rejected"
            || node.path.contains("/dream-")
        {
            continue;
        }
        let dom = node
            .domains
            .first()
            .cloned()
            .unwrap_or_else(|| "general".to_string());
        by_domain.entry(dom).or_default().push(node);
    }

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let mut clusters = Vec::new();
    let mut drafts_written = 0usize;

    let mut domains_sorted: Vec<String> = by_domain.keys().cloned().collect();
    domains_sorted.sort();

    for dom in domains_sorted {
        let nodes = &by_domain[&dom];
        if nodes.len() < min_size {
            continue;
        }

        let mut freq: HashMap<String, usize> = HashMap::new();
        for n in nodes {
            let mut seen = HashSet::new();
            let text = snapshot
                .docs
                .get(&n.id)
                .map(|d| d.body.as_str())
                .unwrap_or(&n.excerpt);
            for tok in tokenize(&format!("{} {}", n.title, text)) {
                if tok.len() >= 4 && seen.insert(tok.clone()) {
                    *freq.entry(tok).or_insert(0) += 1;
                }
            }
        }

        let mut kw: Vec<(String, usize)> = freq
            .into_iter()
            .filter(|(_, c)| *c >= 2)
            .collect();
        kw.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let shared_keywords: Vec<String> = kw.into_iter().take(6).map(|(k, _)| k).collect();

        let node_paths: Vec<String> = nodes.iter().map(|n| n.path.clone()).collect();
        let node_titles: Vec<String> = nodes.iter().map(|n| n.title.clone()).collect();

        let mut draft_path = None;
        if apply {
            let safe_dom: String = dom
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
                .collect();
            let rel = format!("raw/captures/dream-{}-{}.md", safe_dom, today);
            let full = root.join(&rel);
            if !full.exists() {
                if let Some(parent) = full.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut md = format!(
                    "---\ntitle: \"Dream Synthesis · {}\"\nupdated: {}\nrole: raw-capture\ndomains: [{}]\ntags: [dream, synthesis]\n---\n\n## Consolidated Captures ({})\n",
                    dom,
                    today,
                    dom,
                    nodes.len()
                );
                for n in nodes {
                    let link_target = n.path.trim_end_matches(".md");
                    md.push_str(&format!("- [[{}]] — {}\n", link_target, n.title));
                }
                if !shared_keywords.is_empty() {
                    md.push_str(&format!(
                        "\n## Recurring Themes\n- [HYPOTHESIS] **{}**: Shared across {} captures ({}).\n",
                        shared_keywords.join(", "),
                        nodes.len(),
                        today
                    ));
                }
                fs::write(&full, md)?;
                drafts_written += 1;
                draft_path = Some(rel);
            }
        }

        clusters.push(DreamCluster {
            domain: dom,
            node_paths,
            node_titles,
            shared_keywords,
            draft_path,
        });
    }

    if drafts_written > 0 {
        let _ = sync_vault(root);
    }

    Ok(DreamReport {
        clusters_found: clusters.len(),
        drafts_written,
        clusters,
    })
}
