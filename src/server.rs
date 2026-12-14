use crate::compiler::{compile_context, compile_context_index, read_section};
use crate::db::{
    build_peer_representation, capture_memory, create_domain, list_recap, list_tasks,
    load_snapshot, record_feedback, safe_resolve_path, submit_receipt, sync_vault, BrainError,
};
use crate::lint::lint_brain;
use crate::model::{Node, SearchOptions, SynapseEvent};
use crate::ops::reflect_vault;
use crate::parser::{parse_frontmatter, sha256_hex};
use crate::search::hybrid_search_with_opts;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use futures::stream::Stream;
use notify::{EventKind, RecursiveMode, Watcher};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct AppState {
    root: PathBuf,
    tx: broadcast::Sender<(String, String)>,
    recent_synapses: Arc<Mutex<VecDeque<SynapseEvent>>>,
}

impl AppState {
    fn record_and_broadcast(&self, mut ev: SynapseEvent) -> SynapseEvent {
        if ev.id.is_empty() {
            ev.id = format!("{}", Utc::now().timestamp_millis());
        }
        if ev.timestamp.is_empty() {
            ev.timestamp = Utc::now().to_rfc3339();
        }
        if let Ok(mut q) = self.recent_synapses.lock() {
            q.push_front(ev.clone());
            while q.len() > 24 {
                q.pop_back();
            }
        }
        let payload = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
        drop(self.tx.send(("synapse-fire".into(), payload)));
        ev
    }

    fn broadcast_raw(&self, event_name: &str, data: Value) {
        drop(self.tx.send((event_name.to_string(), data.to_string())));
    }
}

fn err_resp(e: BrainError) -> (StatusCode, Json<Value>) {
    let code = match e {
        BrainError::InvalidPath(_) | BrainError::BadInput(_) => StatusCode::BAD_REQUEST,
        BrainError::NotFound(_) => StatusCode::NOT_FOUND,
        BrainError::Conflict(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (code, Json(json!({ "error": e.to_string() })))
}

async fn api_events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.tx.subscribe();
    let initial = futures::stream::once(async {
        Ok(Event::default()
            .event("connected")
            .data(r#"{"ok":true,"version":"0.1.0","engine":"ohmybrain-rust"}"#))
    });
    let live = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok((ev_name, data)) => Some(Ok(Event::default().event(ev_name).data(data))),
        Err(_) => None,
    });
    Sse::new(initial.chain(live)).keep_alive(KeepAlive::default())
}

async fn api_graph(State(state): State<AppState>) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => {
            let health = lint_brain(&snap);
            let enriched_nodes: Vec<Node> = snap
                .nodes
                .into_iter()
                .map(|mut n| {
                    let issues = health.node_issue_map.get(&n.id);
                    let count = issues.map(|v| v.len()).unwrap_or(0);
                    let sev = issues.and_then(|v| {
                        if v.iter().any(|i| i.severity == "error") {
                            Some("error".to_string())
                        } else if v.iter().any(|i| i.severity == "warn") {
                            Some("warn".to_string())
                        } else if !v.is_empty() {
                            Some("info".to_string())
                        } else {
                            None
                        }
                    });
                    n.issue_count = Some(count);
                    n.issue_severity = sev;
                    n
                })
                .collect();

            let recent: Vec<SynapseEvent> = state
                .recent_synapses
                .lock()
                .map(|q| q.iter().take(6).cloned().collect())
                .unwrap_or_default();

            (
                StatusCode::OK,
                Json(json!({
                    "config": {
                        "name": snap.config.name,
                        "lang": snap.config.lang,
                        "staleDays": snap.config.stale_days
                    },
                    "nodes": enriched_nodes,
                    "edges": snap.edges,
                    "domains": snap.domains,
                    "decisions": snap.decisions,
                    "health": {
                        "score": health.score,
                        "grade": health.grade,
                        "freshnessAvg": health.freshness_avg,
                        "summary": health.summary
                    },
                    "recentSynapses": recent,
                    "stats": snap.stats
                })),
            )
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchParams {
    q: Option<String>,
    domain: Option<String>,
    limit: Option<usize>,
    since: Option<String>,
    until: Option<String>,
    memory_type: Option<String>,
    peer: Option<String>,
    sort: Option<String>,
}

async fn api_search(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => {
            let q = params.q.unwrap_or_default();
            let opts = SearchOptions {
                domain: params.domain.as_deref(),
                limit: params.limit.unwrap_or(12),
                since: params.since.as_deref(),
                until: params.until.as_deref(),
                memory_type: params.memory_type.as_deref(),
                peer: params.peer.as_deref(),
                sort: params.sort.as_deref(),
            };
            let res = hybrid_search_with_opts(&snap, &q, &opts);
            (StatusCode::OK, Json(json!(res)))
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct PeerParams {
    peer: Option<String>,
}

async fn api_peer(
    State(state): State<AppState>,
    Query(params): Query<PeerParams>,
) -> impl IntoResponse {
    let peer = params.peer.unwrap_or_else(|| "user".to_string());
    match load_snapshot(&state.root) {
        Ok(snap) => match build_peer_representation(&state.root, &snap, &peer) {
            Ok(rep) => (StatusCode::OK, Json(json!(rep))),
            Err(e) => err_resp(e),
        },
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct ReflectParams {
    domain: Option<String>,
    peer: Option<String>,
    apply: Option<bool>,
}

async fn api_reflect(
    State(state): State<AppState>,
    Query(params): Query<ReflectParams>,
) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => match reflect_vault(
            &state.root,
            &snap,
            params.domain.as_deref(),
            params.peer.as_deref(),
            params.apply.unwrap_or(false),
        ) {
            Ok(rep) => (StatusCode::OK, Json(json!(rep))),
            Err(e) => err_resp(e),
        },
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextParams {
    domain: Option<String>,
    q: Option<String>,
    max_tokens: Option<usize>,
    include_raw: Option<String>,
    mode: Option<String>,
    fire: Option<String>,
}

async fn api_context(
    State(state): State<AppState>,
    Query(params): Query<ContextParams>,
) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => {
            let include_raw = params.include_raw.as_deref() == Some("1");
            let max_tokens = params.max_tokens.unwrap_or(1400);
            let mode = params.mode.as_deref().unwrap_or("brief");
            let compiled = if mode == "index" {
                compile_context_index(
                    &snap,
                    params.domain.as_deref(),
                    params.q.as_deref(),
                    max_tokens,
                    true,
                    include_raw,
                )
            } else {
                compile_context(
                    &snap,
                    params.domain.as_deref(),
                    params.q.as_deref(),
                    max_tokens,
                    true,
                    include_raw,
                )
            };
            if params.fire.as_deref() != Some("0") && !compiled.included_nodes.is_empty() {
                state.record_and_broadcast(SynapseEvent {
                    id: String::new(),
                    timestamp: String::new(),
                    source: "compiler".into(),
                    action: "context".into(),
                    query: compiled.query.clone(),
                    domain: compiled.domain.clone(),
                    tokens: Some(compiled.used_tokens),
                    node_ids: compiled.included_nodes.iter().take(8).cloned().collect(),
                    summary: format!(
                        "compile ({}) [{}] · {}/{} tok · {} nodes",
                        mode,
                        compiled.domain,
                        compiled.used_tokens,
                        compiled.max_tokens,
                        compiled.included_nodes.len()
                    ),
                });
            }
            (StatusCode::OK, Json(json!(compiled)))
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct SectionParams {
    path: String,
    heading: Option<String>,
}

async fn api_section(
    State(state): State<AppState>,
    Query(params): Query<SectionParams>,
) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => match read_section(&snap, &params.path, params.heading.as_deref()) {
            Ok(markdown) => (
                StatusCode::OK,
                Json(json!({ "ok": true, "path": params.path, "markdown": markdown })),
            ),
            Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
        },
        Err(e) => err_resp(e),
    }
}

async fn api_lint(State(state): State<AppState>) -> impl IntoResponse {
    match load_snapshot(&state.root) {
        Ok(snap) => {
            let report = lint_brain(&snap);
            (StatusCode::OK, Json(json!(report)))
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SynapsePayload {
    source: Option<String>,
    action: Option<String>,
    query: Option<String>,
    domain: Option<String>,
    tokens: Option<usize>,
    node_ids: Option<Vec<String>>,
    summary: Option<String>,
}

async fn api_synapse(
    State(state): State<AppState>,
    Json(payload): Json<SynapsePayload>,
) -> impl IntoResponse {
    let ev = state.record_and_broadcast(SynapseEvent {
        id: String::new(),
        timestamp: String::new(),
        source: payload.source.unwrap_or_else(|| "ui".into()),
        action: payload.action.unwrap_or_else(|| "pulse".into()),
        query: payload.query.unwrap_or_default(),
        domain: payload.domain.unwrap_or_else(|| "all".into()),
        tokens: payload.tokens,
        node_ids: payload
            .node_ids
            .unwrap_or_default()
            .into_iter()
            .take(10)
            .collect(),
        summary: payload.summary.unwrap_or_else(|| "Synaptic wave".into()),
    });
    (StatusCode::OK, Json(json!({ "ok": true, "event": ev })))
}

#[derive(Deserialize)]
struct FileGetParams {
    path: Option<String>,
}

async fn api_file_get(
    State(state): State<AppState>,
    Query(params): Query<FileGetParams>,
) -> impl IntoResponse {
    let rel = params.path.unwrap_or_default();
    let Ok((full, clean_rel)) = safe_resolve_path(&state.root, &rel) else {
        return err_resp(BrainError::InvalidPath(rel));
    };
    let Ok(content) = fs::read_to_string(&full) else {
        return err_resp(BrainError::NotFound(clean_rel));
    };
    let sha = sha256_hex(&content);
    let (fm, body) = parse_frontmatter(&content);
    let updated = fm
        .get_str("updated")
        .or_else(|| fm.get_str("date"))
        .map(|s| s.to_string())
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());
    let id = clean_rel.trim_end_matches(".md").to_string();

    (
        StatusCode::OK,
        Json(json!({
            "path": clean_rel,
            "id": id,
            "meta": fm.scalars,
            "body": body,
            "raw": content,
            "sha256": sha,
            "updated": updated
        })),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilePutPayload {
    path: String,
    raw: String,
    expected_sha256: Option<String>,
}

async fn api_file_put(
    State(state): State<AppState>,
    Json(payload): Json<FilePutPayload>,
) -> impl IntoResponse {
    let Ok((full, clean_rel)) = safe_resolve_path(&state.root, &payload.path) else {
        return err_resp(BrainError::InvalidPath(payload.path));
    };
    if !clean_rel.ends_with(".md") {
        return err_resp(BrainError::BadInput("only .md files allowed".into()));
    }
    if let Some(exp) = payload.expected_sha256 {
        if let Ok(cur) = fs::read_to_string(&full) {
            let cur_sha = sha256_hex(&cur);
            if cur_sha != exp {
                return err_resp(BrainError::Conflict(format!(
                    "SHA-256 mismatch: expected {}, actual {}",
                    exp, cur_sha
                )));
            }
        }
    }
    if let Err(e) = fs::write(&full, &payload.raw) {
        return err_resp(BrainError::Io(e.to_string()));
    }
    let _ = sync_vault(&state.root);
    let changed_id = clean_rel.trim_end_matches(".md").to_string();
    state.broadcast_raw("brain-updated", json!({ "changedId": changed_id }));
    state.record_and_broadcast(SynapseEvent {
        id: String::new(),
        timestamp: String::new(),
        source: "editor".into(),
        action: "save".into(),
        query: String::new(),
        domain: "all".into(),
        tokens: None,
        node_ids: vec![changed_id],
        summary: format!("updated {}", clean_rel),
    });
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "path": clean_rel, "sha256": sha256_hex(&payload.raw) })),
    )
}

#[derive(Deserialize)]
struct CapturePayload {
    text: String,
    domain: Option<String>,
    title: Option<String>,
    tags: Option<Vec<String>>,
    source: Option<String>,
}

async fn api_capture(
    State(state): State<AppState>,
    Json(payload): Json<CapturePayload>,
) -> impl IntoResponse {
    let tags = payload.tags.unwrap_or_default();
    match capture_memory(
        &state.root,
        &payload.text,
        payload.domain.as_deref(),
        payload.title.as_deref(),
        &tags,
    ) {
        Ok((id, path, domain, title)) => {
            state.broadcast_raw("brain-updated", json!({ "changedId": id }));
            let state_node = format!("domains/{}/STATE", domain);
            state.record_and_broadcast(SynapseEvent {
                id: String::new(),
                timestamp: String::new(),
                source: payload.source.unwrap_or_else(|| "ui".into()),
                action: "capture".into(),
                query: String::new(),
                domain: domain.clone(),
                tokens: None,
                node_ids: vec![id.clone(), state_node],
                summary: format!("capture → {}", title.chars().take(42).collect::<String>()),
            });
            (
                StatusCode::CREATED,
                Json(json!({ "ok": true, "id": id, "path": path, "domain": domain, "title": title })),
            )
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct DomainPayload {
    name: String,
    short: Option<String>,
    summary: Option<String>,
}

async fn api_domain(
    State(state): State<AppState>,
    Json(payload): Json<DomainPayload>,
) -> impl IntoResponse {
    match create_domain(
        &state.root,
        &payload.name,
        payload.short.as_deref(),
        payload.summary.as_deref(),
    ) {
        Ok(dom) => {
            state.broadcast_raw("brain-updated", json!({ "changedId": dom.state_id }));
            state.record_and_broadcast(SynapseEvent {
                id: String::new(),
                timestamp: String::new(),
                source: "ui".into(),
                action: "domain".into(),
                query: String::new(),
                domain: dom.id.clone(),
                tokens: None,
                node_ids: vec![
                    dom.state_id.clone(),
                    dom.playbook_id.clone(),
                    dom.decisions_id.clone(),
                ],
                summary: format!("new domain → {}", dom.label),
            });
            (StatusCode::CREATED, Json(json!({ "ok": true, "domain": dom })))
        }
        Err(e) => err_resp(e),
    }
}

async fn api_tasks(State(state): State<AppState>) -> impl IntoResponse {
    match list_tasks(&state.root) {
        Ok(tasks) => (StatusCode::OK, Json(json!({ "tasks": tasks }))),
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct RecapParams {
    days: Option<i64>,
}

async fn api_recap(
    State(state): State<AppState>,
    Query(params): Query<RecapParams>,
) -> impl IntoResponse {
    match list_recap(&state.root, params.days.unwrap_or(7)) {
        Ok(receipts) => (StatusCode::OK, Json(json!({ "receipts": receipts }))),
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptPayload {
    event_id: String,
    harness: Option<String>,
    session: Option<String>,
    summary: String,
    refs: Option<Vec<String>>,
}

async fn api_receipt_post(
    State(state): State<AppState>,
    Json(payload): Json<ReceiptPayload>,
) -> impl IntoResponse {
    let refs = payload.refs.unwrap_or_default();
    let harness = payload.harness.unwrap_or_else(|| "api".into());
    let session = payload.session.unwrap_or_else(|| "default".into());
    match submit_receipt(
        &state.root,
        &payload.event_id,
        &harness,
        &session,
        &payload.summary,
        &refs,
    ) {
        Ok((item, created)) => {
            state.record_and_broadcast(SynapseEvent {
                id: String::new(),
                timestamp: String::new(),
                source: harness,
                action: "receipt".into(),
                query: String::new(),
                domain: "all".into(),
                tokens: None,
                node_ids: refs
                    .iter()
                    .map(|r| r.trim_end_matches(".md").to_string())
                    .collect(),
                summary: format!(
                    "receipt → {}",
                    payload.summary.chars().take(42).collect::<String>()
                ),
            });
            (
                if created {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                },
                Json(json!({ "ok": true, "created": created, "receipt": item })),
            )
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct FeedbackPayload {
    path: String,
    rating: String,
}

async fn api_feedback(
    State(state): State<AppState>,
    Json(payload): Json<FeedbackPayload>,
) -> impl IntoResponse {
    match record_feedback(&state.root, &payload.path, &payload.rating) {
        Ok(score) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "path": payload.path, "feedbackScore": score })),
        ),
        Err(e) => err_resp(e),
    }
}

#[derive(RustEmbed)]
#[folder = "web/"]
struct WebAssets;

async fn serve_embedded(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() { "index.html" } else { raw_path };
    match WebAssets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref().to_string())],
                content.data.into_owned(),
            )
                .into_response()
        }
        None => match WebAssets::get("index.html") {
            Some(idx) => (
                [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
                idx.data.into_owned(),
            )
                .into_response(),
            None => (StatusCode::NOT_FOUND, "Not found").into_response(),
        },
    }
}

pub async fn serve(root: PathBuf, web_dir: Option<PathBuf>, port: u16) -> Result<(), String> {
    let _ = sync_vault(&root);
    let (tx, _) = broadcast::channel(64);
    let state = AppState {
        root: root.clone(),
        tx: tx.clone(),
        recent_synapses: Arc::new(Mutex::new(VecDeque::new())),
    };

    // OS-native filesystem watcher (inotify / FSEvents / ReadDirectoryChangesW) with 150ms debounce
    let watch_root = root.clone();
    let watch_tx = tx.clone();
    let (fs_tx, mut fs_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    let mut watcher_guard = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            let dominated_by_noise = ev.paths.iter().all(|p| {
                let s = p.to_string_lossy();
                s.contains("/.ohmybrain")
                    || s.contains("\\.ohmybrain")
                    || s.contains("/.git")
                    || s.contains("\\.git")
                    || s.contains("/target")
            });
            if dominated_by_noise {
                return;
            }
            let relevant_ext = ev.paths.iter().any(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("md")
                    || p.file_name().and_then(|n| n.to_str()) == Some("brain.config.json")
            });
            let relevant_kind = !matches!(ev.kind, EventKind::Access(_));
            if relevant_ext && relevant_kind {
                drop(fs_tx.send(()));
            }
        }
    })
    .ok();

    if let Some(ref mut w) = watcher_guard {
        let _ = w.watch(&watch_root, RecursiveMode::Recursive);
    }

    tokio::spawn(async move {
        let _keep_watcher = watcher_guard;
        while fs_rx.recv().await.is_some() {
            // Debounce rapid bursts (e.g. editor temp write + rename)
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            while fs_rx.try_recv().is_ok() {}
            let r = watch_root.clone();
            if let Ok(Ok((upd, _, rem))) = tokio::task::spawn_blocking(move || sync_vault(&r)).await {
                if upd > 0 || rem > 0 {
                    drop(watch_tx.send((
                        "brain-updated".to_string(),
                        json!({ "updated": upd, "removed": rem }).to_string(),
                    )));
                }
            }
        }
    });

    let api_router = Router::new()
        .route("/api/events", get(api_events))
        .route("/api/graph", get(api_graph))
        .route("/api/search", get(api_search))
        .route("/api/context", get(api_context))
        .route("/api/section", get(api_section))
        .route("/api/lint", get(api_lint))
        .route("/api/synapse", post(api_synapse))
        .route("/api/file", get(api_file_get).put(api_file_put))
        .route("/api/capture", post(api_capture))
        .route("/api/domain", post(api_domain))
        .route("/api/tasks", get(api_tasks))
        .route("/api/recap", get(api_recap))
        .route("/api/receipts", post(api_receipt_post))
        .route("/api/feedback", post(api_feedback))
        .route("/api/peer", get(api_peer))
        .route("/api/reflect", get(api_reflect).post(api_reflect));

    let app = if let Some(dir) = web_dir.filter(|d| d.exists()) {
        api_router.fallback_service(ServeDir::new(dir).append_index_html_on_directories(true))
    } else {
        api_router.fallback(serve_embedded)
    }
    .layer(CorsLayer::permissive())
    .with_state(state);

    let addr = format!("127.0.0.1:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Failed to bind {}: {}", addr, e))?;
    println!("ohmybrain 3D Cortex & API listening on http://{}", addr);
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("Server error: {}", e))
}
