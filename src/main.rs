mod compiler;
mod db;
mod init;
mod lint;
mod mcp;
mod model;
mod parser;
mod search;
mod server;
mod updater;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(name = "ohmybrain", version, about = "Rust-powered Local-First Cognitive OS, MCP Server & 3D Cortex")]
struct Cli {
    #[arg(long, env = "BRAIN_ROOT", default_value = ".")]
    root: PathBuf,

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
    },
    List,
}

fn resolve_web_dir(explicit: Option<PathBuf>, root: &PathBuf) -> PathBuf {
    if let Some(p) = explicit {
        return p;
    }
    let root_web = root.join("web");
    if root_web.exists() {
        return root_web;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("web");
            if candidate.exists() {
                return candidate;
            }
            if let Some(gp) = parent.parent().and_then(|p| p.parent()) {
                let candidate2 = gp.join("web");
                if candidate2.exists() {
                    return candidate2;
                }
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web")
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let root = cli.root.canonicalize().unwrap_or_else(|_| cli.root.clone());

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
            json,
        } => match db::load_snapshot(&root) {
            Ok(snap) => {
                let compiled = compiler::compile_context(
                    &snap,
                    domain.as_deref(),
                    query.as_deref(),
                    max_tokens,
                    true,
                    include_raw,
                );
                if json {
                    println!("{}", serde_json::to_string_pretty(&compiled).unwrap());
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
            } => match db::update_task(&root, &id, expected_revision, status.as_deref(), owner.as_deref()) {
                Ok(t) => println!("{}", serde_json::to_string_pretty(&t).unwrap()),
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            },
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
            let wd = resolve_web_dir(web_dir, &root);
            if let Err(e) = server::serve(root, wd, port).await {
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
    }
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

        let bad = db::update_task(&dir, "T-1", 99, Some("done"), None);
        assert!(matches!(bad, Err(db::BrainError::Conflict(_))));

        let good = db::update_task(&dir, "T-1", 1, Some("done"), None).unwrap();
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
}
