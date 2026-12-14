use crate::model::{BrainSnapshot, LintIssue, LintReport, LintSummary};
use std::collections::{HashMap, HashSet};

pub fn lint_brain(snapshot: &BrainSnapshot) -> LintReport {
    let is_tr = snapshot.config.lang.eq_ignore_ascii_case("tr");
    let stale_days = snapshot.config.stale_days;

    let mut issues: Vec<LintIssue> = Vec::new();
    let mut node_issue_map: HashMap<String, Vec<LintIssue>> = HashMap::new();
    let node_map: HashMap<&str, _> = snapshot.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    let mut push_issue = |issue: LintIssue| {
        node_issue_map
            .entry(issue.node_id.clone())
            .or_default()
            .push(issue.clone());
        issues.push(issue);
    };

    // 1. Broken [[wikilinks]]
    for (idx, bl) in snapshot.broken_links.iter().enumerate() {
        let src = node_map.get(bl.source.as_str());
        let title = src.map(|n| n.title.clone()).unwrap_or_else(|| bl.source.clone());
        let path = src.map(|n| n.path.clone()).unwrap_or_else(|| bl.source.clone());
        push_issue(LintIssue {
            id: format!("broken-{}-{}", bl.source, idx),
            severity: "error".into(),
            kind: "broken_link".into(),
            node_id: bl.source.clone(),
            path,
            title,
            target: Some(bl.target.clone()),
            message: if is_tr {
                format!("Kırık bağlantı: [[{}]] hedefi bulunamadı", bl.target)
            } else {
                format!("Broken wikilink: target [[{}]] not found", bl.target)
            },
        });
    }

    // 2. Stale STATE / Handoff
    for node in &snapshot.nodes {
        if (node.role == "state" || node.role == "handoff") && node.age_days > stale_days as f64 {
            push_issue(LintIssue {
                id: format!("stale-{}", node.id),
                severity: "warn".into(),
                kind: "stale_state".into(),
                node_id: node.id.clone(),
                path: node.path.clone(),
                title: node.title.clone(),
                target: None,
                message: if is_tr {
                    format!(
                        "Bayat durum: {} gündür güncellenmedi (eşik: {}g)",
                        node.age_days.round() as u64,
                        stale_days
                    )
                } else {
                    format!(
                        "Stale state: untouched for {}d (threshold: {}d)",
                        node.age_days.round() as u64,
                        stale_days
                    )
                },
            });
        }
    }

    // 3. Orphaned raw captures
    let mut linked_nodes: HashSet<&str> = HashSet::new();
    for e in &snapshot.edges {
        if e.kind != "structure" {
            linked_nodes.insert(e.source.as_str());
            linked_nodes.insert(e.target.as_str());
        }
    }
    for node in &snapshot.nodes {
        if node.layer == "raw" && node.role == "raw-capture" {
            let has_valid_dom = node
                .domains
                .iter()
                .any(|d| node_map.contains_key(format!("domains/{}/STATE", d).as_str()));
            if !has_valid_dom && !linked_nodes.contains(node.id.as_str()) {
                push_issue(LintIssue {
                    id: format!("orphan-{}", node.id),
                    severity: "info".into(),
                    kind: "orphan_capture".into(),
                    node_id: node.id.clone(),
                    path: node.path.clone(),
                    title: node.title.clone(),
                    target: None,
                    message: if is_tr {
                        "Sentezlenmemiş ham kayıt: hiçbir aktif alana bağlanmamış".into()
                    } else {
                        "Orphaned raw capture: not referenced by any compiled domain".into()
                    },
                });
            }
        }
    }

    // 4. Incomplete domain scaffolds
    for dom in &snapshot.domains {
        for (req_id, fname) in [
            (&dom.state_id, "STATE.md"),
            (&dom.playbook_id, "PLAYBOOK.md"),
            (&dom.decisions_id, "DECISIONS.md"),
        ] {
            if !node_map.contains_key(req_id.as_str()) {
                push_issue(LintIssue {
                    id: format!("scaffold-{}-{}", dom.id, fname),
                    severity: "warn".into(),
                    kind: "incomplete_domain".into(),
                    node_id: dom.state_id.clone(),
                    path: format!("domains/{}/{}", dom.id, fname),
                    title: dom.label.clone(),
                    target: None,
                    message: if is_tr {
                        format!("Eksik alan dosyası: {} bulunamadı", fname)
                    } else {
                        format!("Missing domain scaffold file: {}", fname)
                    },
                });
            }
        }
    }

    // 5. Contradiction edges
    for (idx, e) in snapshot.edges.iter().enumerate() {
        if let Some(ref rel) = e.relation {
            if rel == "contradicts" || rel == "conflicts" {
                let src = node_map.get(e.source.as_str());
                let tgt = node_map.get(e.target.as_str());
                push_issue(LintIssue {
                    id: format!("conflict-{}-{}", e.source, idx),
                    severity: "warn".into(),
                    kind: "contradiction".into(),
                    node_id: e.source.clone(),
                    path: src.map(|n| n.path.clone()).unwrap_or_else(|| e.source.clone()),
                    title: src.map(|n| n.title.clone()).unwrap_or_else(|| e.source.clone()),
                    target: Some(e.target.clone()),
                    message: if is_tr {
                        format!(
                            "Çelişki işareti: {} ile çelişiyor — Reweave gerekli",
                            tgt.map(|n| n.title.as_str()).unwrap_or(&e.target)
                        )
                    } else {
                        format!(
                            "Marked contradiction with {} — Reweave recommended",
                            tgt.map(|n| n.title.as_str()).unwrap_or(&e.target)
                        )
                    },
                });
            }
        }
    }

    // 6. Bi-temporal chain: [SUPERSEDED] decisions must point to a replacement via [[...|supersedes]] or [[...]]
    for (idx, dec) in snapshot.decisions.items.iter().enumerate() {
        if dec.status == "superseded" {
            let has_link_in_text = dec.text.contains("[[");
            let has_typed_supersedes = node_map
                .get(dec.node_id.as_str())
                .map(|n| n.typed_links.iter().any(|l| l.relation == "supersedes" || l.relation == "superseded_by"))
                .unwrap_or(false);
            if !has_link_in_text && !has_typed_supersedes {
                push_issue(LintIssue {
                    id: format!("superseded-nolink-{}-{}", dec.node_id, idx),
                    severity: "warn".into(),
                    kind: "missing_supersedes_link".into(),
                    node_id: dec.node_id.clone(),
                    path: dec.path.clone(),
                    title: dec.title.clone(),
                    target: None,
                    message: if is_tr {
                        format!("SUPERSEDED karar '{}' yerine geçen [[hedef|supersedes]] bağlantısı içermiyor", dec.title)
                    } else {
                        format!("SUPERSEDED decision '{}' is missing a [[replacement|supersedes]] link", dec.title)
                    },
                });
            }
        }
    }

    // 7. Code-drift: referenced local source files modified after the note's mtime
    for node in &snapshot.nodes {
        if node.layer != "compiled" && node.role != "task" {
            continue;
        }
        let Some(doc) = snapshot.docs.get(&node.id) else {
            continue;
        };
        let mut checked_paths: HashSet<String> = HashSet::new();
        for segment in doc.body.split('`').skip(1).step_by(2) {
            let cand = segment.trim();
            if cand.is_empty()
                || cand.len() > 140
                || cand.contains(' ')
                || !cand.contains('/')
                || cand.starts_with("http")
                || !checked_paths.insert(cand.to_string())
            {
                continue;
            }
            let full = snapshot.root.join(cand);
            if let Ok(meta) = std::fs::metadata(&full) {
                if let Ok(modified) = meta.modified() {
                    if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                        let file_ms = dur.as_millis() as u64;
                        if file_ms > node.mtime_ms.saturating_add(60_000) {
                            push_issue(LintIssue {
                                id: format!("drift-{}-{}", node.id, checked_paths.len()),
                                severity: "warn".into(),
                                kind: "code_drift".into(),
                                node_id: node.id.clone(),
                                path: node.path.clone(),
                                title: node.title.clone(),
                                target: Some(cand.to_string()),
                                message: if is_tr {
                                    format!("Kod kayması: `{}` dosyası bu nottan sonra değişmiş", cand)
                                } else {
                                    format!("Code drift: `{}` was modified after this note", cand)
                                },
                            });
                        }
                    }
                }
            }
        }
    }

    // 7. Low-confidence stale beliefs
    for node in &snapshot.nodes {
        if node.visibility == "private" || node.visibility == "untrusted" || node.validity == "rejected" {
            continue;
        }
        if node.memory_type == "belief" && node.confidence < 0.55 && node.age_days > stale_days as f64 {
            push_issue(LintIssue {
                id: format!("low-conf-{}", node.id),
                severity: "info".into(),
                kind: "low_confidence_belief".into(),
                node_id: node.id.clone(),
                path: node.path.clone(),
                title: node.title.clone(),
                target: None,
                message: if is_tr {
                    format!("Düşük güvenli ({:.0}%) ve bayat inanç/karar notu", node.confidence * 100.0)
                } else {
                    format!("Low-confidence ({:.0}%) stale belief note", node.confidence * 100.0)
                },
            });
        }
    }

    let errors = issues.iter().filter(|i| i.severity == "error").count();
    let warnings = issues.iter().filter(|i| i.severity == "warn").count();
    let infos = issues.iter().filter(|i| i.severity == "info").count();

    let penalty = (errors * 6).min(40) + (warnings * 4).min(35) + (infos * 2).min(15);
    let score = (100usize.saturating_sub(penalty)).clamp(12, 100) as u64;
    let grade = match score {
        92..=100 => "A+",
        85..=91 => "A",
        75..=84 => "B",
        60..=74 => "C",
        _ => "D",
    }
    .to_string();

    let freshness_avg = if snapshot.nodes.is_empty() {
        100
    } else {
        (snapshot.nodes.iter().map(|n| n.freshness).sum::<f64>() / snapshot.nodes.len() as f64
            * 100.0)
            .round() as u64
    };

    LintReport {
        score,
        grade,
        freshness_avg,
        summary: LintSummary {
            total: issues.len(),
            errors,
            warnings,
            infos,
        },
        decisions: snapshot.decisions.clone(),
        issues,
        node_issue_map,
    }
}
