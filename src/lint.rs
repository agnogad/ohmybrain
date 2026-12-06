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
