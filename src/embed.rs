use crate::db::{load_snapshot, open_db, BrainError};
use crate::parser::sha256_hex;
use rusqlite::params;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbedReport {
    pub model: String,
    pub url: String,
    pub embedded: usize,
    pub skipped: usize,
    pub failed: usize,
}

pub fn configured_embed_model() -> Option<String> {
    std::env::var("OHMYBRAIN_EMBED_MODEL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn configured_embed_url() -> String {
    std::env::var("OHMYBRAIN_EMBED_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:11434".to_string())
}

fn parse_host_port(url: &str) -> Option<(String, u16, String)> {
    let trimmed = url.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .unwrap_or(trimmed);
    let (host_port, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()?),
        None => (host_port.to_string(), 11434),
    };
    Some((host, port, base_path.to_string()))
}

/// Optional zero-dependency HTTP client for local Ollama `/api/embeddings`.
/// Returns `None` immediately if Ollama is unreachable or times out.
pub fn fetch_embedding(base_url: &str, model: &str, text: &str) -> Option<Vec<f32>> {
    let (host, port, base_path) = parse_host_port(base_url)?;
    let addr: SocketAddr = format!("{}:{}", host, port).parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(180)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(2500))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(500))).ok()?;

    let clipped: String = text.chars().take(4000).collect();
    let payload = json!({
        "model": model,
        "prompt": clipped
    })
    .to_string();

    let req = format!(
        "POST {}/api/embeddings HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        base_path,
        host,
        port,
        payload.len(),
        payload
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    let (_, body) = resp.split_once("\r\n\r\n")?;
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    let arr = val.get("embedding")?.as_array()?;
    let vec: Vec<f32> = arr
        .iter()
        .filter_map(|v| v.as_f64().map(|x| x as f32))
        .collect();
    if vec.is_empty() { None } else { Some(vec) }
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        let xf = *x as f64;
        let yf = *y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-12 { 0.0 } else { (dot / denom).clamp(-1.0, 1.0) }
}

pub fn load_cached_embeddings(root: &Path, model: &str) -> HashMap<String, Vec<f32>> {
    let mut map = HashMap::new();
    let Ok(conn) = open_db(root) else {
        return map;
    };
    let Ok(mut stmt) = conn.prepare("SELECT node_id, vec_json FROM embeddings WHERE model = ?1") else {
        return map;
    };
    if let Ok(rows) = stmt.query_map(params![model], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) {
        for r in rows.flatten() {
            if let Ok(vec) = serde_json::from_str::<Vec<f32>>(&r.1) {
                map.insert(r.0, vec);
            }
        }
    }
    map
}

pub fn embed_vault(root: &Path, model: &str, url: &str) -> Result<EmbedReport, BrainError> {
    let snap = load_snapshot(root)?;
    let conn = open_db(root)?;

    let mut existing: HashMap<String, String> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT node_id, sha256 FROM embeddings WHERE model = ?1") {
        if let Ok(rows) = stmt.query_map(params![model], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) {
            for r in rows.flatten() {
                existing.insert(r.0, r.1);
            }
        }
    }

    let mut embedded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;

    for node in &snap.nodes {
        if node.visibility == "private" || node.visibility == "untrusted" || node.validity == "rejected" {
            continue;
        }
        let body = snap
            .docs
            .get(&node.id)
            .map(|d| d.body.as_str())
            .unwrap_or(&node.excerpt);
        let text = format!("{}\n{}", node.title, body);
        let hash = sha256_hex(&format!("{}::{}", model, text));
        if existing.get(&node.id).map(|h| h == &hash).unwrap_or(false) {
            skipped += 1;
            continue;
        }
        match fetch_embedding(url, model, &text) {
            Some(vec) => {
                let vec_json = serde_json::to_string(&vec).unwrap_or_default();
                conn.execute(
                    "INSERT INTO embeddings (node_id, model, sha256, vec_json)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(node_id) DO UPDATE SET
                        model=excluded.model, sha256=excluded.sha256, vec_json=excluded.vec_json",
                    params![node.id, model, hash, vec_json],
                )?;
                embedded += 1;
            }
            None => {
                failed += 1;
                if embedded == 0 && failed >= 2 {
                    break;
                }
            }
        }
    }

    Ok(EmbedReport {
        model: model.to_string(),
        url: url.to_string(),
        embedded,
        skipped,
        failed,
    })
}
