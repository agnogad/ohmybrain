use crate::compiler::{compile_context, compile_context_index, read_section};
use crate::db::{
    build_peer_representation, capture_memory_smart, create_task, list_recap, load_snapshot,
    note_edit, record_feedback, submit_receipt, update_task, upsert_conclusion,
};
use crate::lint::lint_brain;
use crate::miner::mine_sessions;
use crate::model::SearchOptions;
use crate::ops::{audit_vault, compact_vault, dream_vault, handoff_vault, reflect_vault};
use crate::search::hybrid_search_with_opts;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

fn fire_synapse(port: u16, payload: Value) {
    let body = payload.to_string();
    std::thread::spawn(move || {
        if let Ok(addr) = format!("127.0.0.1:{}", port).parse::<std::net::SocketAddr>() {
            if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(160)) {
                if stream.set_write_timeout(Some(Duration::from_millis(160))).is_ok() {
                    let req = format!(
                        "POST /api/synapse HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        port,
                        body.len(),
                        body
                    );
                    if let Err(e) = stream.write_all(req.as_bytes()) {
                        drop(e);
                    }
                }
            }
        }
    });
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "brain_search",
            "description": "Multi-signal hybrid local search (BM25 + char-trigram fuzzy + 2-hop entity/wikilink graph + RRF + temporal & memory-type filtering). Excludes private/untrusted/rejected notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query (Turkish & English supported, incl. temporal hints like 'last 7 days' or 'bugun')." },
                    "domain": { "type": "string", "description": "Optional domain slug filter or 'all'." },
                    "limit": { "type": "number", "description": "Max hits (default 8, max 20)." },
                    "since": { "type": "string", "description": "Optional start date YYYY-MM-DD." },
                    "until": { "type": "string", "description": "Optional end date YYYY-MM-DD." },
                    "memoryType": { "type": "string", "enum": ["world", "experience", "observation", "belief", "all"], "description": "Optional Hindsight memory type filter." },
                    "peer": { "type": "string", "description": "Optional peer filter (e.g. 'user', 'agent:claude')." },
                    "sort": { "type": "string", "enum": ["relevance", "recent", "oldest"], "description": "Sort order: 'relevance' (default, also returns sinceTop), 'recent', or 'oldest' (chronological)." }
                },
                "required": ["query"]
            }
        },
        {
            "name": "brain_context",
            "description": "Compile a strictly token-budgeted, source-cited context brief (or compact progressive-disclosure 'index') for a domain and/or query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "domain": { "type": "string", "description": "Target domain slug or short name." },
                    "query": { "type": "string", "description": "Optional task focus." },
                    "maxTokens": { "type": "number", "description": "Hard token budget (250-8000, default 1400)." },
                    "includeCore": { "type": "boolean", "description": "Include core principles/handoff (default true)." },
                    "includeRaw": { "type": "boolean", "description": "Include raw captures (default false)." },
                    "mode": { "type": "string", "enum": ["brief", "index"], "description": "'brief' (default full excerpts) or 'index' (compact progressive-disclosure table)." }
                }
            }
        },
        {
            "name": "brain_section",
            "description": "Fetch full markdown for a specific note or heading section (use after brain_context mode='index'). Enforces private/untrusted isolation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative note path (e.g. domains/01-main/DECISIONS.md)." },
                    "heading": { "type": "string", "description": "Optional section heading to fetch; omit for full note." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "brain_capture",
            "description": "Smart capture into raw/captures/ with Mem0-style deduplication/merge (auto|update|force), Hindsight memory_type, and automatic entity extraction.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Markdown body to capture." },
                    "domain": { "type": "string", "description": "Optional domain slug." },
                    "title": { "type": "string", "description": "Optional title." },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "memoryType": { "type": "string", "enum": ["world", "experience", "observation", "belief"], "description": "Optional memory type (auto-inferred if omitted)." },
                    "peer": { "type": "string", "description": "Optional peer identifier (e.g. 'user')." },
                    "dedupe": { "type": "string", "enum": ["auto", "update", "force"], "description": "Deduplication mode: 'auto' (noop/merge/add, default), 'update' (merge if >=0.60), 'force' (always new file)." }
                },
                "required": ["text"]
            }
        },
        {
            "name": "brain_lint",
            "description": "Run anti-rot diagnostics (0-100 health score, broken wikilinks, stale states, orphaned captures, contradictions).",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "brain_edit",
            "description": "Safely edit an existing note with SHA-256 optimistic concurrency check and unique target replacement.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path to markdown file." },
                    "expectedSha256": { "type": "string", "description": "Optional SHA-256 hash for conflict detection." },
                    "old": { "type": "string", "description": "Exact unique text to replace." },
                    "new": { "type": "string", "description": "Replacement text." }
                },
                "required": ["path", "old", "new"]
            }
        },
        {
            "name": "brain_task",
            "description": "Create or update a revision-tracked task (action: 'create' | 'update').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "update"] },
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "owner": { "type": "string" },
                    "domain": { "type": "string" },
                    "body": { "type": "string" },
                    "expectedRevision": { "type": "number" },
                    "status": { "type": "string" },
                    "evidenceRefs": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["action", "id"]
            }
        },
        {
            "name": "brain_receipt",
            "description": "Submit an idempotent source-linked session receipt with referenced vault files.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "eventId": { "type": "string" },
                    "harness": { "type": "string" },
                    "session": { "type": "string" },
                    "summary": { "type": "string" },
                    "refs": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["eventId", "summary"]
            }
        },
        {
            "name": "brain_recap",
            "description": "List source-linked session receipts from the last N days.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "number", "description": "Lookback days (default 7)." }
                }
            }
        },
        {
            "name": "brain_feedback",
            "description": "Record retrieval feedback (ok | wrong | stale) for a note to tune future search ranking.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "rating": { "type": "string", "enum": ["ok", "wrong", "stale"] }
                },
                "required": ["path", "rating"]
            }
        },
        {
            "name": "brain_audit",
            "description": "Audit the vault for near-duplicate notes, staleness, rejected entries, and broken links.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "brain_compact",
            "description": "Archive older handoff/log entries verbatim into private monthly archive files without data loss.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "maxChars": { "type": "number", "description": "Character threshold (default 4000)." }
                }
            }
        },
        {
            "name": "brain_dream",
            "description": "Deterministic offline consolidation: cluster raw captures by domain and optionally write [HYPOTHESIS] synthesis drafts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "minCluster": { "type": "number", "description": "Minimum captures per domain to form a cluster (default 2)." },
                    "apply": { "type": "boolean", "description": "Write synthesis draft files (default false)." }
                }
            }
        },
        {
            "name": "brain_peer",
            "description": "Honcho-style peer representation: get evolving conclusions, preferences, and experiences for a peer ('user', 'agent:...'), or record a new conclusion.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "peer": { "type": "string", "description": "Peer ID (default 'user')." },
                    "addConclusion": { "type": "string", "description": "Optional new conclusion statement to record for this peer." },
                    "category": { "type": "string", "enum": ["preference", "style", "goal", "constraint", "expertise", "belief"], "description": "Conclusion category (default 'preference')." },
                    "confidence": { "type": "number", "description": "Confidence 0.05-1.0 (default 0.85)." },
                    "evidenceRefs": { "type": "array", "items": { "type": "string" }, "description": "Supporting vault paths." }
                }
            }
        },
        {
            "name": "brain_reflect",
            "description": "Hindsight + Honcho reflection: cluster captures by shared entities, detect potential contradictions, and synthesize peer conclusions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "domain": { "type": "string", "description": "Optional domain filter." },
                    "peer": { "type": "string", "description": "Target peer for conclusion synthesis (default 'user')." },
                    "apply": { "type": "boolean", "description": "Persist synthesized conclusions and observation drafts (default false)." }
                }
            }
        },
        {
            "name": "brain_mine",
            "description": "Incrementally mine local AI coding sessions (Claude Code, Codex, Gemini CLI) for recurring user habits, corrections, and preferences (redacting secrets; separating habits from one-off chores).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "minSessions": { "type": "number", "description": "Distinct sessions required to promote a habit (default 2)." },
                    "full": { "type": "boolean", "description": "Ignore incremental state and rescan all session files (default false)." },
                    "apply": { "type": "boolean", "description": "Persist discovered habits as peer='user' conclusions (default false)." }
                }
            }
        },
        {
            "name": "brain_handoff",
            "description": "Compile a crisp cross-agent session handoff packet (domain state, open tasks, recent receipts, user preferences, and optional notes) for switching agents (e.g. Claude Code -> Codex).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "targetAgent": { "type": "string", "description": "Target agent name (e.g. 'codex', 'claude', 'antigravity')." },
                    "domain": { "type": "string", "description": "Optional domain slug." },
                    "notes": { "type": "string", "description": "Optional handoff notes or next steps." },
                    "maxTokens": { "type": "number", "description": "Token budget (400-4000, default 1400)." },
                    "save": { "type": "boolean", "description": "Persist to core/handoff.md and log a receipt (default false)." }
                }
            }
        }
    ])
}

fn handle_tool_call(root: &Path, viewer_port: u16, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "brain_search" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let domain = args.get("domain").and_then(|v| v.as_str());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(8).min(20) as usize;
            let since = args.get("since").and_then(|v| v.as_str());
            let until = args.get("until").and_then(|v| v.as_str());
            let memory_type = args.get("memoryType").and_then(|v| v.as_str());
            let peer = args.get("peer").and_then(|v| v.as_str());
            let sort = args.get("sort").and_then(|v| v.as_str());
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let opts = SearchOptions {
                domain,
                limit,
                since,
                until,
                memory_type,
                peer,
                sort,
            };
            let res = hybrid_search_with_opts(&snap, query, &opts);
            let node_ids: Vec<String> = res.hits.iter().take(6).map(|h| h.id.clone()).collect();
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "search",
                    "query": query,
                    "domain": domain.unwrap_or("all"),
                    "nodeIds": node_ids,
                    "summary": format!("MCP search '{}' → {} hits ({}ms)", query, res.hits.len(), res.elapsed_ms)
                }),
            );
            Ok(serde_json::to_string_pretty(&res).unwrap_or_default())
        }
        "brain_context" => {
            let domain = args.get("domain").and_then(|v| v.as_str());
            let query = args.get("query").and_then(|v| v.as_str());
            let max_tokens = args.get("maxTokens").and_then(|v| v.as_u64()).unwrap_or(1400) as usize;
            let include_core = args.get("includeCore").and_then(|v| v.as_bool()).unwrap_or(true);
            let include_raw = args.get("includeRaw").and_then(|v| v.as_bool()).unwrap_or(false);
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("brief");
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let compiled = if mode == "index" {
                compile_context_index(&snap, domain, query, max_tokens, include_core, include_raw)
            } else {
                compile_context(&snap, domain, query, max_tokens, include_core, include_raw)
            };
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "context",
                    "domain": compiled.domain,
                    "query": compiled.query,
                    "tokens": compiled.used_tokens,
                    "nodeIds": compiled.included_nodes.iter().take(8).cloned().collect::<Vec<_>>(),
                    "summary": format!("MCP context ({}) [{}] · {}/{} tok", mode, compiled.domain, compiled.used_tokens, compiled.max_tokens)
                }),
            );
            Ok(compiled.markdown)
        }
        "brain_section" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let heading = args.get("heading").and_then(|v| v.as_str());
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let content = read_section(&snap, path, heading)?;
            let node_id = path.trim().trim_end_matches(".md").to_string();
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "section",
                    "nodeIds": [node_id],
                    "summary": format!("MCP section → {}", path)
                }),
            );
            Ok(content)
        }
        "brain_capture" => {
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let domain = args.get("domain").and_then(|v| v.as_str());
            let title = args.get("title").and_then(|v| v.as_str());
            let memory_type = args.get("memoryType").and_then(|v| v.as_str());
            let peer = args.get("peer").and_then(|v| v.as_str());
            let dedupe = args.get("dedupe").and_then(|v| v.as_str());
            let tags: Vec<String> = args
                .get("tags")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let outcome = capture_memory_smart(root, text, domain, title, &tags, memory_type, peer, dedupe)
                .map_err(|e| e.to_string())?;
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "capture",
                    "domain": outcome.domain,
                    "nodeIds": [outcome.id],
                    "summary": format!("MCP capture ({}) → {}", outcome.action, outcome.title)
                }),
            );
            Ok(serde_json::to_string_pretty(&outcome).unwrap_or_default())
        }
        "brain_lint" => {
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let report = lint_brain(&snap);
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "lint",
                    "summary": format!("MCP lint → {}/100 ({})", report.score, report.grade)
                }),
            );
            Ok(serde_json::to_string_pretty(&report).unwrap_or_default())
        }
        "brain_edit" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let expected = args.get("expectedSha256").and_then(|v| v.as_str());
            let old = args.get("old").and_then(|v| v.as_str()).unwrap_or("");
            let new = args.get("new").and_then(|v| v.as_str()).unwrap_or("");
            let (rel, new_sha) = note_edit(root, path, expected, old, new).map_err(|e| e.to_string())?;
            let id = rel.trim_end_matches(".md").to_string();
            fire_synapse(
                viewer_port,
                json!({
                    "source": "mcp",
                    "action": "save",
                    "nodeIds": [id],
                    "summary": format!("MCP edit → {}", rel)
                }),
            );
            Ok(json!({ "ok": true, "path": rel, "sha256": new_sha }).to_string())
        }
        "brain_task" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "create" => {
                    let title = args.get("title").and_then(|v| v.as_str()).unwrap_or(id);
                    let owner = args.get("owner").and_then(|v| v.as_str()).unwrap_or("user");
                    let domain = args.get("domain").and_then(|v| v.as_str()).unwrap_or("global");
                    let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
                    let item = create_task(root, id, title, owner, domain, body)
                        .map_err(|e| e.to_string())?;
                    Ok(serde_json::to_string_pretty(&item).unwrap_or_default())
                }
                "update" => {
                    let rev = args.get("expectedRevision").and_then(|v| v.as_i64()).unwrap_or(1);
                    let status = args.get("status").and_then(|v| v.as_str());
                    let owner = args.get("owner").and_then(|v| v.as_str());
                    let ev_refs: Option<Vec<String>> = args
                        .get("evidenceRefs")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                    let item = update_task(root, id, rev, status, owner, ev_refs.as_deref())
                        .map_err(|e| e.to_string())?;
                    Ok(serde_json::to_string_pretty(&item).unwrap_or_default())
                }
                _ => Err("Unknown task action; expected 'create' or 'update'".into()),
            }
        }
        "brain_receipt" => {
            let event_id = args.get("eventId").and_then(|v| v.as_str()).unwrap_or("");
            let harness = args.get("harness").and_then(|v| v.as_str()).unwrap_or("mcp");
            let session = args.get("session").and_then(|v| v.as_str()).unwrap_or("default");
            let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("");
            let refs: Vec<String> = args
                .get("refs")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let (item, created) = submit_receipt(root, event_id, harness, session, summary, &refs)
                .map_err(|e| e.to_string())?;
            fire_synapse(
                viewer_port,
                json!({
                    "source": harness,
                    "action": "receipt",
                    "nodeIds": refs.iter().map(|r| r.trim_end_matches(".md").to_string()).collect::<Vec<_>>(),
                    "summary": format!("MCP receipt → {}", summary.chars().take(48).collect::<String>())
                }),
            );
            Ok(json!({ "ok": true, "created": created, "receipt": item }).to_string())
        }
        "brain_recap" => {
            let days = args.get("days").and_then(|v| v.as_i64()).unwrap_or(7);
            let items = list_recap(root, days).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&items).unwrap_or_default())
        }
        "brain_feedback" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let rating = args.get("rating").and_then(|v| v.as_str()).unwrap_or("ok");
            let score = record_feedback(root, path, rating).map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "path": path, "rating": rating, "feedbackScore": score }).to_string())
        }
        "brain_audit" => {
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let rep = audit_vault(&snap);
            Ok(serde_json::to_string_pretty(&rep).unwrap_or_default())
        }
        "brain_compact" => {
            let max_chars = args.get("maxChars").and_then(|v| v.as_u64()).unwrap_or(4000) as usize;
            let res = compact_vault(root, max_chars).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&res).unwrap_or_default())
        }
        "brain_dream" => {
            let min_cluster = args.get("minCluster").and_then(|v| v.as_u64()).unwrap_or(2) as usize;
            let apply = args.get("apply").and_then(|v| v.as_bool()).unwrap_or(false);
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let res = dream_vault(root, &snap, min_cluster, apply).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&res).unwrap_or_default())
        }
        "brain_peer" => {
            let peer = args.get("peer").and_then(|v| v.as_str()).unwrap_or("user");
            if let Some(stmt) = args.get("addConclusion").and_then(|v| v.as_str()) {
                let cat = args.get("category").and_then(|v| v.as_str()).unwrap_or("preference");
                let conf = args.get("confidence").and_then(|v| v.as_f64()).unwrap_or(0.85);
                let refs: Vec<String> = args
                    .get("evidenceRefs")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let item = upsert_conclusion(root, peer, stmt, cat, conf, &refs)
                    .map_err(|e| e.to_string())?;
                return Ok(serde_json::to_string_pretty(&item).unwrap_or_default());
            }
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let rep = build_peer_representation(root, &snap, peer).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&rep).unwrap_or_default())
        }
        "brain_reflect" => {
            let domain = args.get("domain").and_then(|v| v.as_str());
            let peer = args.get("peer").and_then(|v| v.as_str());
            let apply = args.get("apply").and_then(|v| v.as_bool()).unwrap_or(false);
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let rep = reflect_vault(root, &snap, domain, peer, apply).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&rep).unwrap_or_default())
        }
        "brain_mine" => {
            let min_sessions = args.get("minSessions").and_then(|v| v.as_u64()).unwrap_or(2) as usize;
            let full = args.get("full").and_then(|v| v.as_bool()).unwrap_or(false);
            let apply = args.get("apply").and_then(|v| v.as_bool()).unwrap_or(false);
            let rep = mine_sessions(root, &[], min_sessions, full, apply).map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&rep).unwrap_or_default())
        }
        "brain_handoff" => {
            let target_agent = args.get("targetAgent").and_then(|v| v.as_str());
            let domain = args.get("domain").and_then(|v| v.as_str());
            let notes = args.get("notes").and_then(|v| v.as_str());
            let max_tokens = args.get("maxTokens").and_then(|v| v.as_u64()).unwrap_or(1400) as usize;
            let save = args.get("save").and_then(|v| v.as_bool()).unwrap_or(false);
            let snap = load_snapshot(root).map_err(|e| e.to_string())?;
            let pkt = handoff_vault(root, &snap, target_agent, domain, notes, max_tokens, save)
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_string_pretty(&pkt).unwrap_or_default())
        }
        _ => Err(format!("Unknown tool: {}", name)),
    }
}

pub fn run_mcp_stdio(root: &Path, viewer_port: u16) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");

        let Some(id_val) = id else {
            // Notification (e.g. notifications/initialized)
            continue;
        };

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "ohmybrain-mcp", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": { "tools": tool_definitions() }
            }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match handle_tool_call(root, viewer_port, name, &args) {
                    Ok(text) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": {
                            "content": [{ "type": "text", "text": text }]
                        }
                    }),
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": {
                            "isError": true,
                            "content": [{ "type": "text", "text": err }]
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": { "code": -32601, "message": format!("Method not found: {}", method) }
            }),
        };

        writeln!(stdout, "{}", response)?;
        stdout.flush()?;
    }
    Ok(())
}
