use crate::compiler::compile_context;
use crate::db::{
    list_conclusions, list_recap, list_tasks, open_db, submit_receipt, sync_vault,
    upsert_conclusion, BrainError, IGNORE_DIRS,
};
use crate::lint::lint_brain;
use crate::model::{
    BrainSnapshot, ContradictionAlert, ReflectCluster, ReflectReport,
};
use crate::parser::{sha256_hex, tokenize};
use crate::setup::home_dir;
use chrono::Utc;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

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

/// Hindsight + Honcho reflection pass: entity-based clustering, contradiction detection,
/// and peer conclusion synthesis.
pub fn reflect_vault(
    root: &Path,
    snapshot: &BrainSnapshot,
    domain: Option<&str>,
    peer: Option<&str>,
    apply: bool,
) -> Result<ReflectReport, BrainError> {
    use std::collections::HashMap;

    let domain_filter = domain.filter(|d| !d.is_empty() && *d != "all");
    let target_peer = peer.unwrap_or("user").trim().to_lowercase();
    let today = Utc::now().format("%Y-%m-%d").to_string();

    let eligible: Vec<&crate::model::Node> = snapshot
        .nodes
        .iter()
        .filter(|n| {
            n.visibility != "private"
                && n.visibility != "untrusted"
                && n.validity != "rejected"
        })
        .filter(|n| {
            if let Some(df) = domain_filter {
                n.cluster == df || n.domains.iter().any(|d| d == df)
            } else {
                true
            }
        })
        .collect();

    // 1. Entity-based clustering across raw captures
    let mut by_entity: HashMap<(String, String), Vec<&crate::model::Node>> = HashMap::new();
    for n in &eligible {
        if n.layer != "raw" || n.path.contains("/dream-") || n.path.contains("/reflect-") {
            continue;
        }
        let dom = n.domains.first().cloned().unwrap_or_else(|| "general".to_string());
        for ent in &n.entities {
            by_entity.entry((dom.clone(), ent.clone())).or_default().push(n);
        }
    }

    let mut ent_keys: Vec<(String, String)> = by_entity
        .iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|(k, _)| k.clone())
        .collect();
    ent_keys.sort();

    let mut clusters = Vec::new();
    let mut drafts_written = 0usize;
    let mut seen_cluster_sigs: HashSet<String> = HashSet::new();

    for (dom, ent) in ent_keys {
        let nodes = &by_entity[&(dom.clone(), ent.clone())];
        let mut paths: Vec<String> = nodes.iter().map(|n| n.path.clone()).collect();
        paths.sort();
        let sig = paths.join("|");
        if !seen_cluster_sigs.insert(sig) {
            continue;
        }

        let titles: Vec<String> = nodes.iter().map(|n| n.title.clone()).collect();
        let mut ent_freq: HashMap<String, usize> = HashMap::new();
        for n in nodes {
            for e in &n.entities {
                *ent_freq.entry(e.clone()).or_insert(0) += 1;
            }
        }
        let mut shared_entities: Vec<(String, usize)> =
            ent_freq.into_iter().filter(|(_, c)| *c >= 2).collect();
        shared_entities.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let shared_list: Vec<String> = shared_entities.into_iter().take(6).map(|(e, _)| e).collect();

        let mut draft_path = None;
        if apply {
            let safe_ent: String = ent
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
                .collect();
            let rel = format!("raw/captures/reflect-{}-{}.md", safe_ent, today);
            let full = root.join(&rel);
            if !full.exists() {
                if let Some(parent) = full.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut md = format!(
                    "---\ntitle: \"Reflect Observation · {} ({})\"\nupdated: {}\nrole: raw-capture\nmemory_type: observation\nconfidence: 0.88\ndomains: [{}]\ntags: [reflect, observation]\nentities: [{}]\n---\n\n## Synthesized Entity Cluster: `{}`\n",
                    ent,
                    dom,
                    today,
                    dom,
                    shared_list.join(", "),
                    ent
                );
                for n in nodes {
                    let link_target = n.path.trim_end_matches(".md");
                    md.push_str(&format!("- [[{}]] — {} ({})\n", link_target, n.title, n.memory_type));
                }
                fs::write(&full, md)?;
                drafts_written += 1;
                draft_path = Some(rel);
            }
        }

        clusters.push(ReflectCluster {
            domain: dom,
            anchor_entity: ent,
            node_paths: paths,
            node_titles: titles,
            shared_entities: shared_list,
            draft_path,
        });
    }

    // 2. Contradiction / supersession detection
    let mut contradictions = Vec::new();
    for i in 0..eligible.len() {
        for j in (i + 1)..eligible.len() {
            let a = eligible[i];
            let b = eligible[j];
            if a.cluster != b.cluster {
                continue;
            }
            let set_a: HashSet<&String> = a.entities.iter().collect();
            let shared: Vec<String> = b
                .entities
                .iter()
                .filter(|e| set_a.contains(e))
                .cloned()
                .collect();
            if shared.len() < 2 {
                continue;
            }
            let a_has_neg = a.decisions.superseded > 0 || a.decisions.rejected > 0;
            let b_has_neg = b.decisions.superseded > 0 || b.decisions.rejected > 0;
            let both_active_beliefs = a.memory_type == "belief"
                && b.memory_type == "belief"
                && (a_has_neg || b_has_neg);
            if both_active_beliefs && contradictions.len() < 12 {
                contradictions.push(ContradictionAlert {
                    domain: a.cluster.clone(),
                    node_a: a.path.clone(),
                    node_b: b.path.clone(),
                    shared_entities: shared.into_iter().take(5).collect(),
                    reason: "Overlapping entities with superseded/rejected decision markers".to_string(),
                });
            }
        }
    }

    // 3. Honcho-style conclusion synthesis from belief/experience notes
    let mut conclusions_synthesized = 0usize;
    for n in &eligible {
        let peer_match = n.peer.as_deref() == Some(target_peer.as_str())
            || (target_peer == "user" && (n.role == "profile" || n.role == "principles" || n.memory_type == "belief"));
        if !peer_match {
            continue;
        }
        if let Some(doc) = snapshot.docs.get(&n.id) {
            for line in doc.body.lines() {
                let t = line.trim();
                if t.starts_with("- [ACTIVE]") || t.starts_with("- **") {
                    let clean = t.trim_start_matches("- ").trim();
                    if clean.len() > 12 && clean.len() < 220 {
                        if apply {
                            let cat = if n.role == "profile" { "preference" } else { "belief" };
                            let _ = upsert_conclusion(
                                root,
                                &target_peer,
                                clean,
                                cat,
                                n.confidence,
                                &[n.path.clone()],
                            );
                        }
                        conclusions_synthesized += 1;
                    }
                }
            }
        }
    }

    if drafts_written > 0 {
        let _ = sync_vault(root)?;
    }

    Ok(ReflectReport {
        clusters_found: clusters.len(),
        drafts_written,
        conclusions_synthesized,
        contradictions,
        clusters,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffPacket {
    pub target_agent: String,
    pub domain: Option<String>,
    pub generated_at: String,
    pub saved_path: Option<String>,
    pub markdown: String,
}

pub fn handoff_vault(
    root: &Path,
    snapshot: &BrainSnapshot,
    target_agent: Option<&str>,
    domain: Option<&str>,
    notes: Option<&str>,
    max_tokens: usize,
    save: bool,
) -> Result<HandoffPacket, BrainError> {
    let target = target_agent.unwrap_or("next-agent").trim();
    let now = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let budget = max_tokens.clamp(400, 4000);
    let ctx = compile_context(snapshot, domain, None, budget.saturating_sub(250), true, false);
    let tasks = list_tasks(root).unwrap_or_default();
    let open_tasks: Vec<_> = tasks
        .into_iter()
        .filter(|t| {
            let st = t.status.to_ascii_lowercase();
            st != "done" && st != "completed" && st != "cancelled"
        })
        .filter(|t| domain.map(|d| t.domain == d).unwrap_or(true))
        .take(8)
        .collect();
    let receipts = list_recap(root, 7).unwrap_or_default();
    let conclusions = list_conclusions(root, Some("user")).unwrap_or_default();

    let mut md = String::new();
    md.push_str(&format!(
        "---\ntitle: Cross-Agent Handoff ({})\nupdated: {}\n---\n\n# Session Handoff -> `{}`\n> Generated: {} · Domain: `{}`\n\n",
        target,
        Utc::now().format("%Y-%m-%d"),
        target,
        now,
        domain.unwrap_or("global")
    ));

    if let Some(n) = notes.map(str::trim).filter(|s| !s.is_empty()) {
        md.push_str("## Handoff Notes\n");
        md.push_str(n);
        md.push_str("\n\n");
    }

    if !open_tasks.is_empty() {
        md.push_str("## Open Tasks\n");
        for t in &open_tasks {
            md.push_str(&format!(
                "- `{}` [{}] {} (domain: {}, rev: {})\n",
                t.id, t.status, t.title, t.domain, t.revision
            ));
        }
        md.push('\n');
    }

    if !conclusions.is_empty() {
        md.push_str("## Active User Preferences\n");
        for c in conclusions.iter().take(6) {
            md.push_str(&format!("- [{} | {:.2}] {}\n", c.category, c.confidence, c.statement));
        }
        md.push('\n');
    }

    if !receipts.is_empty() {
        md.push_str("## Recent Receipts (7d)\n");
        for r in receipts.iter().take(4) {
            md.push_str(&format!("- [{} / {}] {}\n", r.harness, r.created_at, r.summary));
        }
        md.push('\n');
    }

    md.push_str("## Compiled Vault Context\n");
    md.push_str(&ctx.markdown);

    let saved_path = if save {
        let rel = "core/handoff.md";
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full, &md)?;
        let _ = sync_vault(root)?;
        let ev_id = format!("handoff-{}", Utc::now().format("%Y%m%d%H%M%S"));
        let _ = submit_receipt(
            root,
            &ev_id,
            "ohmybrain",
            target,
            &format!("Handoff packet compiled for {}", target),
            &[rel.to_string()],
        );
        Some(rel.to_string())
    } else {
        None
    };

    Ok(HandoffPacket {
        target_agent: target.to_string(),
        domain: domain.map(String::from),
        generated_at: now,
        saved_path,
        markdown: md,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupFileEntry {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupManifest {
    format: u32,
    created_at: String,
    vault: String,
    file_count: usize,
    files: Vec<BackupFileEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub backup_dir: String,
    pub manifest_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub pruned: usize,
}

pub fn backup_vault(
    root: &Path,
    out_dir: Option<&Path>,
    keep: usize,
) -> Result<BackupReport, BrainError> {
    let dest_root = out_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".ohmybrain/backups"));
    fs::create_dir_all(&dest_root)?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let final_name = format!("ohmybrain-backup-{}", stamp);
    let staging_dir = dest_root.join(format!("{}.part", final_name));
    let final_dir = dest_root.join(&final_name);
    if staging_dir.exists() {
        fs::remove_dir_all(&staging_dir)?;
    }
    fs::create_dir_all(&staging_dir)?;

    let mut entries = Vec::new();
    let mut total_bytes = 0u64;

    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !IGNORE_DIRS.iter().any(|d| *d == name)
        })
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.is_empty() {
            continue;
        }
        let target_file = staging_dir.join(rel);
        if let Some(parent) = target_file.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = fs::read(path)?;
        let size = bytes.len() as u64;
        total_bytes += size;
        let sha256 = sha256_hex(&String::from_utf8_lossy(&bytes));
        fs::write(&target_file, &bytes)?;
        entries.push(BackupFileEntry {
            path: rel_str,
            size,
            sha256,
        });
    }

    let manifest = BackupManifest {
        format: 1,
        created_at: Utc::now().to_rfc3339(),
        vault: root.to_string_lossy().into_owned(),
        file_count: entries.len(),
        files: entries,
    };
    let manifest_path = staging_dir.join("manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| BrainError::Io(e.to_string()))?;
    fs::write(&manifest_path, manifest_json)?;

    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)?;
    }
    fs::rename(&staging_dir, &final_dir)?;

    // Prune older backups beyond `keep`, always keeping at least 1.
    let keep_n = keep.max(1);
    let mut existing: Vec<PathBuf> = fs::read_dir(&dest_root)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .map(|n| n.starts_with("ohmybrain-backup-") && !n.ends_with(".part"))
                    .unwrap_or(false)
        })
        .collect();
    existing.sort();
    let mut pruned = 0usize;
    if existing.len() > keep_n {
        let to_remove = existing.len() - keep_n;
        for old_dir in existing.into_iter().take(to_remove) {
            if fs::remove_dir_all(&old_dir).is_ok() {
                pruned += 1;
            }
        }
    }

    Ok(BackupReport {
        backup_dir: final_dir.to_string_lossy().into_owned(),
        manifest_path: final_dir.join("manifest.json").to_string_lossy().into_owned(),
        file_count: manifest.file_count,
        total_bytes,
        pruned,
    })
}
