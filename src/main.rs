mod compiler;
mod db;
mod init;
mod lint;
mod mcp;
mod model;
mod ops;
mod parser;
mod search;
mod server;
mod setup;
mod updater;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(name = "ohmybrain", version, about = "Rust-powered Local-First Cognitive OS, MCP Server & 3D Cortex")]
struct Cli {
    #[arg(long, env = "BRAIN_ROOT")]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new ohmybrain vault
    Init {
        #[arg(long, default_value = "tr")]
        lang: String,
    },
    /// Incrementally sync markdown files into SQLite FTS5 index
    Sync,
    /// Hybrid BM25 + 1-hop graph search
    Search {
        query: String,
        #[arg(long)]
        domain: Option<String>,
        #[arg(long, default_value_t = 8)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Compile token-budgeted isolated context brief
    Context {
        #[arg(long)]
        domain: Option<String>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long, default_value_t = 1400)]
        max_tokens: usize,
        #[arg(long)]
        include_raw: bool,
        #[arg(long, default_value = "brief")]
        mode: String,
        #[arg(long)]
        json: bool,
    },
    /// Run anti-rot health diagnostics (0-100 score)
    Lint {
        #[arg(long)]
        json: bool,
    },
    /// Capture an immutable raw note into raw/captures/
    Capture {
        text: String,
        #[arg(long)]
        domain: Option<String>,
        #[arg(long)]
        title: Option<String>,
    },
    /// Edit a note safely with optional SHA-256 optimistic lock
    Edit {
        path: String,
        #[arg(long)]
        old: String,
        #[arg(long)]
        new: String,
        #[arg(long)]
        expected_sha256: Option<String>,
    },
    /// Create or update revision-tracked tasks
    Task {
        #[command(subcommand)]
        action: TaskCmd,
    },
    /// Start stdio JSON-RPC 2.0 MCP server
    Mcp {
        #[arg(long, default_value_t = 4173)]
        viewer_port: u16,
    },
    /// Start HTTP + SSE 3D Cortex web server
    Serve {
        #[arg(long, default_value_t = 4173)]
        port: u16,
        #[arg(long)]
        web_dir: Option<PathBuf>,
    },
    /// Check for or install the latest GitHub release
    Update {
        #[arg(long)]
        check: bool,
        #[arg(long)]
        repo: Option<String>,
    },
    /// Submit an idempotent source-linked session receipt
    Receipt {
        #[arg(long)]
        event_id: String,
        #[arg(long, default_value = "cli")]
        harness: String,
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long)]
        summary: String,
        #[arg(long = "ref")]
        refs: Vec<String>,
    },
    /// Show source-linked session receipts from the last N days
    Recap {
        #[arg(long, default_value_t = 7)]
        days: i64,
        #[arg(long)]
        json: bool,
    },
    /// Record retrieval feedback (ok | wrong | stale) for a note
    Feedback {
        path: String,
        rating: String,
    },
    /// Auto-create vault if missing, install SKILL.md & register MCP across clients (Win/Mac/Linux)
    Setup {
        #[arg(long, default_value = "en")]
        lang: String,
    },
    /// Archive older handoff/log entries verbatim into private monthly archives
    Compact {
        #[arg(long, default_value_t = 4000)]
        max_chars: usize,
    },
    /// Detect near-duplicate notes, staleness, and rejected entries
    Audit {
        #[arg(long)]
        json: bool,
    },
    /// Check database, FTS5 index, skills, and registered MCP clients
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Output compact SessionStart context for AI client hooks
    Hook {
        #[arg(default_value = "session-start")]
        event: String,
    },
    /// Deterministic offline consolidation of raw captures into [HYPOTHESIS] drafts
    Dream {
        #[arg(long, default_value_t = 2)]
        min_cluster: usize,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum TaskCmd {
    Create {
        id: String,
        title: String,
        #[arg(long, default_value = "user")]
        owner: String,
        #[arg(long, default_value = "global")]
        domain: String,
        #[arg(long, default_value = "")]
        body: String,
    },
    Update {
        id: String,
        #[arg(long)]
        expected_revision: i64,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long = "evidence-ref")]
        evidence_refs: Vec<String>,
    },
    List,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let root_was_default = cli.root.is_none();
    let raw_root = cli.root.unwrap_or_else(|| PathBuf::from("."));
    let root = raw_root.canonicalize().unwrap_or(raw_root);

    match cli.command {
        Commands::Init { lang } => {
            if let Err(e) = init::init_vault(&root, &lang) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
            println!("Initialized ohmybrain vault at {}", root.display());
        }
        Commands::Sync => match db::sync_vault(&root) {
            Ok((upd, unch, rem)) => {
                println!("Synced: {} updated, {} unchanged, {} removed", upd, unch, rem);
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Search {
            query,
            domain,
            limit,
            json,
        } => match db::load_snapshot(&root) {
            Ok(snap) => {
                let res = search::hybrid_search(&snap, &query, domain.as_deref(), limit);
                if json {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap());
                } else {
                    println!("Query: '{}' ({} hits, {}ms)", res.query, res.hits.len(), res.elapsed_ms);
                    for h in res.hits {
                        println!(
                            "- [{:.2}] {} ({}) · {}",
                            h.score,
                            h.title,
                            h.path,
                            if h.via_graph { "1-hop graph" } else { "bm25" }
                        );
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Context {
            domain,
            query,
            max_tokens,
            include_raw,
            mode,
            json,
        } => match db::load_snapshot(&root) {
            Ok(snap) => {
                let compiled = if mode == "index" {
                    compiler::compile_context_index(
                        &snap,
                        domain.as_deref(),
                        query.as_deref(),
                        max_tokens,
                        true,
                        include_raw,
                    )
                } else {
                    compiler::compile_context(
                        &snap,
                        domain.as_deref(),
                        query.as_deref(),
                        max_tokens,
                        true,
                        include_raw,
                    )
                };
                if json {
                    if let Ok(s) = serde_json::to_string_pretty(&compiled) {
                        println!("{}", s);
                    }
                } else {
                    println!("{}", compiled.markdown);
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Lint { json } => match db::load_snapshot(&root) {
            Ok(snap) => {
                let rep = lint::lint_brain(&snap);
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap());
                } else {
                    println!(
                        "Health: {}/100 ({}) · Avg Freshness: {}% · Issues: {} (err: {}, warn: {}, info: {})",
                        rep.score,
                        rep.grade,
                        rep.freshness_avg,
                        rep.summary.total,
                        rep.summary.errors,
                        rep.summary.warnings,
                        rep.summary.infos
                    );
                    for i in rep.issues {
                        println!("  [{}] {} — {}", i.severity.to_uppercase(), i.path, i.message);
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Capture {
            text,
            domain,
            title,
        } => match db::capture_memory(&root, &text, domain.as_deref(), title.as_deref(), &[]) {
            Ok((_, path, _, t)) => println!("Captured '{}' -> {}", t, path),
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Edit {
            path,
            old,
            new,
            expected_sha256,
        } => match db::note_edit(&root, &path, expected_sha256.as_deref(), &old, &new) {
            Ok((rel, sha)) => println!("Updated {} (sha256: {})", rel, sha),
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Task { action } => match action {
            TaskCmd::Create {
                id,
                title,
                owner,
                domain,
                body,
            } => match db::create_task(&root, &id, &title, &owner, &domain, &body) {
                Ok(t) => println!("{}", serde_json::to_string_pretty(&t).unwrap()),
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            },
            TaskCmd::Update {
                id,
                expected_revision,
                status,
                owner,
                evidence_refs,
            } => {
                let ev_opt = if evidence_refs.is_empty() {
                    None
                } else {
                    Some(evidence_refs.as_slice())
                };
                match db::update_task(&root, &id, expected_revision, status.as_deref(), owner.as_deref(), ev_opt) {
                    Ok(t) => println!("{}", serde_json::to_string_pretty(&t).unwrap()),
                    Err(e) => {
                        eprintln!("Error: {}", e);
                        process::exit(1);
                    }
                }
            }
            TaskCmd::List => match db::list_tasks(&root) {
                Ok(tasks) => println!("{}", serde_json::to_string_pretty(&tasks).unwrap()),
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            },
        },
        Commands::Mcp { viewer_port } => {
            if let Err(e) = mcp::run_mcp_stdio(&root, viewer_port) {
                eprintln!("MCP error: {}", e);
                process::exit(1);
            }
        }
        Commands::Serve { port, web_dir } => {
            let root_clone = root.clone();
            std::thread::spawn(move || updater::maybe_notify_update(&root_clone));
            if let Err(e) = server::serve(root, web_dir, port).await {
                eprintln!("Serve error: {}", e);
                process::exit(1);
            }
        }
        Commands::Update { check, repo } => {
            if let Err(e) = updater::run_update(check, repo.as_deref()) {
                eprintln!("Update error: {}", e);
                process::exit(1);
            }
        }
        Commands::Receipt {
            event_id,
            harness,
            session,
            summary,
            refs,
        } => match db::submit_receipt(&root, &event_id, &harness, &session, &summary, &refs) {
            Ok((item, created)) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "created": created, "receipt": item })).unwrap()
                );
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Recap { days, json } => match db::list_recap(&root, days) {
            Ok(items) => {
                if json {
                    println!("{}", serde_json::to_string_pretty(&items).unwrap());
                } else if items.is_empty() {
                    println!("No receipts in the last {} days.", days);
                } else {
                    for r in items {
                        println!(
                            "- [{}] ({}/{}) {} · refs: {}",
                            &r.created_at[..10.min(r.created_at.len())],
                            r.harness,
                            r.session,
                            r.summary,
                            r.refs.join(", ")
                        );
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Feedback { path, rating } => match db::record_feedback(&root, &path, &rating) {
            Ok(score) => println!("Feedback recorded for {} -> multiplier {:.2}", path, score),
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Setup { lang } => {
            let target_vault = setup::default_vault_path(&root, root_was_default);
            if let Err(e) = setup::run_setup(&target_vault, &lang) {
                eprintln!("Setup error: {}", e);
                process::exit(1);
            }
        }
        Commands::Compact { max_chars } => match ops::compact_vault(&root, max_chars) {
            Ok(res) => {
                if res.compacted.is_empty() {
                    println!("Nothing to compact (all files within {} chars).", max_chars);
                } else {
                    println!(
                        "Compacted [{}] -> {}",
                        res.compacted.join(", "),
                        res.archive_path.unwrap_or_default()
                    );
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Audit { json } => match db::load_snapshot(&root) {
            Ok(snap) => {
                let rep = ops::audit_vault(&snap);
                if json {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap());
                } else {
                    println!(
                        "Audit: {}/100 ({}) · Broken links: {} · Stale: {} · Near-duplicates: {}",
                        rep.health_score,
                        rep.grade,
                        rep.broken_links_count,
                        rep.stale_nodes.len(),
                        rep.near_duplicates.len()
                    );
                    for d in rep.near_duplicates {
                        println!("  [DUP {:.0}%] {} <-> {}", d.similarity * 100.0, d.a, d.b);
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Doctor { json } => match db::load_snapshot(&root) {
            Ok(snap) => match ops::doctor_report(&root, &snap) {
                Ok(doc) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&doc).unwrap());
                    } else {
                        println!(
                            "ohmybrain v{} · Vault: {}\n  Health: {}/100 ({}) · Indexed: {} files ({} in FTS5) · Tasks: {} · Receipts (7d): {}\n  Skills ({}): {}\n  MCP Clients ({}): {}",
                            doc.version,
                            doc.vault,
                            doc.health_score,
                            doc.grade,
                            doc.indexed_files,
                            doc.fts_entries,
                            doc.tasks,
                            doc.recent_receipts_7d,
                            doc.installed_skills.len(),
                            doc.installed_skills.join(", "),
                            doc.registered_mcp_clients.len(),
                            doc.registered_mcp_clients.join(", ")
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        Commands::Hook { event } => {
            let ev = event.trim().to_ascii_lowercase();
            match ev.as_str() {
                "stop" | "session-end" => {
                    use std::io::{IsTerminal, Read};
                    if !std::io::stdin().is_terminal() {
                        let mut raw_in = String::new();
                        if std::io::stdin().read_to_string(&mut raw_in).is_ok() && !raw_in.trim().is_empty() {
                            if let Err(e) = process_stop_hook_json(&root, &raw_in) {
                                eprintln!("Hook warning: {}", e);
                            }
                        }
                    }
                }
                _ => {
                    if let Ok(snap) = db::load_snapshot(&root) {
                        let profile_body = std::fs::read_to_string(root.join("core/profile.md"))
                            .unwrap_or_default();
                        let ctx = compiler::compile_context_index(&snap, None, None, 650, true, false);
                        println!(
                            "[ohmybrain active · vault: {}]\nProactive rule: Use ohmybrain MCP (`brain_search`, `brain_context`, `brain_section`, `brain_capture`, `brain_edit`, `brain_receipt`) automatically without waiting for the user.\n\n## Core Profile\n{}\n\n{}",
                            root.display(),
                            profile_body.trim(),
                            ctx.markdown
                        );
                    }
                }
            }
        }
        Commands::Dream {
            min_cluster,
            apply,
            json,
        } => match db::load_snapshot(&root) {
            Ok(snap) => match ops::dream_vault(&root, &snap, min_cluster, apply) {
                Ok(rep) => {
                    if json {
                        if let Ok(s) = serde_json::to_string_pretty(&rep) {
                            println!("{}", s);
                        }
                    } else {
                        println!(
                            "Dream consolidation: {} cluster(s), {} draft(s) written.",
                            rep.clusters_found, rep.drafts_written
                        );
                        for c in rep.clusters {
                            println!(
                                "  - [{}] {} captures · keywords: {}{}",
                                c.domain,
                                c.node_paths.len(),
                                if c.shared_keywords.is_empty() {
                                    "none".to_string()
                                } else {
                                    c.shared_keywords.join(", ")
                                },
                                c.draft_path
                                    .map(|p| format!(" -> {}", p))
                                    .unwrap_or_default()
                            );
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
    }
}

fn process_stop_hook_json(root: &std::path::Path, raw_json: &str) -> Result<bool, String> {
    use sha2::{Digest, Sha256};

    let val: serde_json::Value = serde_json::from_str(raw_json).map_err(|e| e.to_string())?;
    let summary_raw = val
        .get("summary")
        .or_else(|| val.get("last_assistant_message"))
        .or_else(|| val.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if summary_raw.is_empty() {
        return Ok(false);
    }

    let summary: String = summary_raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(240).collect();
    let session = val
        .get("session_id")
        .or_else(|| val.get("sessionId"))
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let harness = val
        .get("harness")
        .or_else(|| val.get("client"))
        .and_then(|v| v.as_str())
        .unwrap_or("hook");

    let mut hasher = Sha256::new();
    hasher.update(session.as_bytes());
    hasher.update(b":");
    hasher.update(summary.as_bytes());
    let digest = hex::encode(hasher.finalize());
    let event_id = format!("hook-{}", &digest[..16]);

    let (_, created) = db::submit_receipt(root, &event_id, harness, session, &summary, &[])
        .map_err(|e| e.to_string())?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_vault(name: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("ohmybrain_test_{}_{}", name, nanos));
        fs::create_dir_all(&dir).unwrap();
        init::init_vault(&dir, "en").unwrap();
        dir
    }

    #[test]
    fn test_privacy_isolation_in_search_and_compiler() {
        let dir = temp_vault("privacy");
        let secret_note = "---\ntitle: \"Top Secret Key\"\nvisibility: private\nupdated: 2026-12-06\n---\n\n# Secret\n\nzyxultrasecret9911q\n";
        fs::write(dir.join("domains/01-main/SECRET.md"), secret_note).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        let sr = search::hybrid_search(&snap, "zyxultrasecret9911q", None, 10);
        assert!(sr.hits.is_empty(), "private note leaked into search");

        let ctx = compiler::compile_context(&snap, Some("01-main"), Some("zyxultrasecret9911q"), 1400, true, false);
        assert!(!ctx.included_nodes.iter().any(|id| id.contains("SECRET")), "private note leaked into context nodes");
        assert!(!ctx.markdown.contains("SECRET.md"), "private note path leaked into context markdown");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_sha256_conflict_on_note_edit() {
        let dir = temp_vault("sha_conflict");
        let res = db::note_edit(&dir, "domains/01-main/STATE.md", Some("deadbeef"), "Initialized", "Updated");
        assert!(matches!(res, Err(db::BrainError::Conflict(_))));

        let content = fs::read_to_string(dir.join("domains/01-main/STATE.md")).unwrap();
        let sha = parser::sha256_hex(&content);
        let ok = db::note_edit(&dir, "domains/01-main/STATE.md", Some(&sha), "Initialized", "Updated");
        assert!(ok.is_ok());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_token_budget_strict_cap() {
        let dir = temp_vault("budget");
        let big = format!("---\ntitle: \"Big\"\nupdated: 2026-12-06\n---\n\n# Big\n\n{}", "word ".repeat(2000));
        fs::write(dir.join("domains/01-main/BIG.md"), big).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        let ctx = compiler::compile_context(&snap, Some("01-main"), None, 400, true, false);
        assert!(ctx.used_tokens <= 400, "used_tokens {} exceeded 400", ctx.used_tokens);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_task_revision_optimistic_lock() {
        let dir = temp_vault("task_rev");
        let t = db::create_task(&dir, "T-1", "Build Rust core", "agno", "01-main", "details").unwrap();
        assert_eq!(t.revision, 1);

        let bad = db::update_task(&dir, "T-1", 99, Some("done"), None, None);
        assert!(matches!(bad, Err(db::BrainError::Conflict(_))));

        let good = db::update_task(&dir, "T-1", 1, Some("done"), None, None).unwrap();
        assert_eq!(good.revision, 2);
        assert_eq!(good.status, "done");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_updater_semver_comparison() {
        assert!(updater::is_newer("v0.2.0", "0.1.0"));
        assert!(updater::is_newer("0.1.1", "0.1.0"));
        assert!(!updater::is_newer("v0.1.0", "0.1.0"));
        assert!(!updater::is_newer("0.0.9", "0.1.0"));
    }

    #[test]
    fn test_code_block_wikilinks_ignored() {
        let dir = temp_vault("code_links");
        let note = "---\ntitle: \"Syntax\"\nupdated: 2026-12-07\n---\n\nInline `[[fake.tldr]]` and:\n\n```\n[[also_fake]]\n```\n\nReal: [[core/handoff]]\n";
        fs::write(dir.join("domains/01-main/SYNTAX.md"), note).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        let rep = lint::lint_brain(&snap);
        assert_eq!(rep.summary.errors, 0, "code-block wikilinks should not trigger broken link errors");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_aliases_and_rejected_validity() {
        let dir = temp_vault("aliases_rejected");
        let person = "---\ntitle: \"Ayse Yilmaz\"\naliases: [\"Ayse Hoca\", \"mentor\"]\nupdated: 2026-12-07\n---\n\n# Ayse Yilmaz\n\nDanisman.\n";
        let rejected = "---\ntitle: \"Bad Guess\"\nvalidity: rejected\nupdated: 2026-12-07\n---\n\n# Bad Guess\n\nuniqrejectedtoken99\n";
        fs::write(dir.join("domains/01-main/PERSON.md"), person).unwrap();
        fs::write(dir.join("domains/01-main/REJECTED.md"), rejected).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        let hit_alias = search::hybrid_search(&snap, "mentor", None, 5);
        assert!(hit_alias.hits.iter().any(|h| h.id == "domains/01-main/PERSON"));

        let hit_rej = search::hybrid_search(&snap, "uniqrejectedtoken99", None, 5);
        assert!(hit_rej.hits.is_empty(), "rejected note must be excluded from search");

        let ctx = compiler::compile_context(&snap, Some("01-main"), Some("uniqrejectedtoken99"), 1400, true, false);
        assert!(!ctx.included_nodes.iter().any(|id| id.contains("REJECTED")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_receipt_recap_feedback_and_strict_evidence() {
        let dir = temp_vault("receipt_ev");
        let (r1, created1) = db::submit_receipt(
            &dir,
            "ev-100",
            "claude",
            "sess-1",
            "Verified core",
            &["domains/01-main/STATE.md".into()],
        )
        .unwrap();
        assert!(created1);
        let (r2, created2) = db::submit_receipt(
            &dir,
            "ev-100",
            "claude",
            "sess-1",
            "Duplicate",
            &["domains/01-main/STATE.md".into()],
        )
        .unwrap();
        assert!(!created2);
        assert_eq!(r1.summary, r2.summary);

        let recap = db::list_recap(&dir, 7).unwrap();
        assert_eq!(recap.len(), 1);

        let fb_up = db::record_feedback(&dir, "domains/01-main/STATE.md", "ok").unwrap();
        assert!(fb_up > 1.0);

        let _ = db::create_task(&dir, "T-2", "Strict Task", "agno", "01-main", "work").unwrap();
        let missing_ev = db::update_task(
            &dir,
            "T-2",
            1,
            Some("done"),
            None,
            Some(&["domains/01-main/NONEXISTENT.md".into()]),
        );
        assert!(matches!(missing_ev, Err(db::BrainError::NotFound(_))));

        let valid_ev = db::update_task(
            &dir,
            "T-2",
            1,
            Some("done"),
            None,
            Some(&["domains/01-main/STATE.md".into()]),
        );
        assert!(valid_ev.is_ok());

        let fts = db::fts_candidates(&dir, &["rust".into()], 10);
        assert!(!fts.is_empty(), "SQLite FTS5 should return matching candidates");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_scope_filtering_in_compiler() {
        let dir = temp_vault("scope_filter");
        let principles = "---\ntitle: \"Rules\"\nupdated: 2026-12-07\nrole: principles\n---\n\n- [kapsam: 01-main] Keep main rule active.\n- [kapsam: otherproj] Secret otherproj rule xyz987.\n";
        fs::write(dir.join("core/principles.md"), principles).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        let ctx = compiler::compile_context(&snap, Some("01-main"), None, 1400, true, false);
        assert!(ctx.markdown.contains("Keep main rule active."));
        assert!(!ctx.markdown.contains("xyz987"), "other domain scoped rule leaked");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_compact_and_audit() {
        let dir = temp_vault("compact_audit");
        let mut big_log = String::from("# Brain Log\n\n");
        for i in 0..60 {
            big_log.push_str(&format!("- **2026-12-07** · entry {} with enough text to exceed limit\n", i));
        }
        fs::write(dir.join("log.md"), big_log).unwrap();

        let comp = ops::compact_vault(&dir, 900).unwrap();
        assert!(comp.compacted.contains(&"log.md".to_string()));
        assert!(comp.archive_path.is_some());
        let arch_full = dir.join(comp.archive_path.unwrap());
        assert!(arch_full.exists());
        let arch_txt = fs::read_to_string(&arch_full).unwrap();
        assert!(arch_txt.contains("visibility: private"));
        assert!(arch_txt.contains("entry 0"));

        let dup_body = "---\ntitle: \"Alpha Architecture\"\nupdated: 2026-12-07\n---\n\nRust SQLite FTS5 hybrid search with one hop wikilink graph expansion and token budgeted context compiler.\n";
        fs::write(dir.join("domains/01-main/DUP1.md"), dup_body).unwrap();
        fs::write(dir.join("domains/01-main/DUP2.md"), dup_body).unwrap();
        let snap = db::load_snapshot(&dir).unwrap();
        let audit = ops::audit_vault(&snap);
        assert!(!audit.near_duplicates.is_empty(), "audit should detect identical/near-duplicate notes");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_progressive_disclosure_and_dead_end() {
        let dir = temp_vault("progressive_dead_end");
        let dec = "---\ntitle: \"Main Decisions\"\nupdated: 2026-12-08\nrole: decisions\n---\n\n## Architecture\n- [ACTIVE] **Use SQLite FTS5**: Fast local search.\n- [DEAD-END] **ChromaDB sidecar**: Too heavy for single binary.\n";
        fs::write(dir.join("domains/01-main/DECISIONS.md"), dec).unwrap();

        let priv_note = "---\ntitle: \"Secret\"\nupdated: 2026-12-08\nvisibility: private\n---\n\nTop secret content.\n";
        fs::write(dir.join("domains/01-main/SECRET.md"), priv_note).unwrap();

        let snap = db::load_snapshot(&dir).unwrap();
        assert_eq!(snap.decisions.stats.dead_end, 1);

        let idx = compiler::compile_context_index(&snap, Some("01-main"), None, 600, true, false);
        assert!(idx.markdown.contains("Context Index"));
        assert!(idx.markdown.contains("domains/01-main/DECISIONS.md"));
        assert!(!idx.markdown.contains("ChromaDB sidecar"), "index mode should omit full body");
        assert!(!idx.markdown.contains("SECRET.md"), "private note must not appear in index");

        let sec = compiler::read_section(&snap, "domains/01-main/DECISIONS.md", Some("Architecture")).unwrap();
        assert!(sec.contains("ChromaDB sidecar"));

        let denied = compiler::read_section(&snap, "domains/01-main/SECRET.md", None);
        assert!(denied.is_err(), "private note must be denied in read_section");

        let hook_payload = r#"{"session_id":"sess-42","harness":"claude-code","last_assistant_message":"Fixed FTS5 progressive disclosure."}"#;
        assert!(process_stop_hook_json(&dir, hook_payload).unwrap());
        assert!(!process_stop_hook_json(&dir, hook_payload).unwrap(), "duplicate stop hook must be idempotent");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_bitemporal_code_drift_and_dream() {
        let dir = temp_vault("drift_dream");
        // Create a referenced source file and make sure its mtime is > 60s newer than the note
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/engine.rs"), "pub fn run() {}\n").unwrap();

        let state = "---\ntitle: \"State\"\nupdated: 2026-12-01\nrole: state\n---\n\nUses `src/engine.rs` for indexing.\n";
        let dec = "---\ntitle: \"Decisions\"\nupdated: 2026-12-01\nrole: decisions\n---\n\n- [SUPERSEDED] **Old cache**: Replaced without link.\n";
        fs::write(dir.join("domains/01-main/STATE.md"), state).unwrap();
        fs::write(dir.join("domains/01-main/DECISIONS.md"), dec).unwrap();

        // Capture 2 raw notes in same domain to trigger dream cluster
        db::capture_memory(&dir, "SQLite FTS5 tokenizer handles Turkish diacritics.", Some("01-main"), Some("FTS5 Turkish"), &[]).unwrap();
        db::capture_memory(&dir, "SQLite FTS5 ranking boosts fresh decisions.", Some("01-main"), Some("FTS5 Freshness"), &[]).unwrap();

        let mut snap = db::load_snapshot(&dir).unwrap();
        // Force older mtime_ms on STATE node to simulate code_drift deterministically
        if let Some(n) = snap.nodes.iter_mut().find(|n| n.path == "domains/01-main/STATE.md") {
            n.mtime_ms = n.mtime_ms.saturating_sub(120_000);
        }

        let lint = lint::lint_brain(&snap);
        assert!(lint.issues.iter().any(|i| i.kind == "missing_supersedes_link"));
        assert!(lint.issues.iter().any(|i| i.kind == "code_drift"));

        let dream = ops::dream_vault(&dir, &snap, 2, true).unwrap();
        assert_eq!(dream.clusters_found, 1);
        assert_eq!(dream.drafts_written, 1);
        assert!(dream.clusters[0].shared_keywords.contains(&"sqlite".to_string()) || dream.clusters[0].shared_keywords.contains(&"fts5".to_string()));

        let _ = fs::remove_dir_all(dir);
    }
}
