use crate::model::*;
use crate::parser::*;
use chrono::Utc;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

pub const IGNORE_DIRS: &[&str] = &[
    ".git",
    ".ohmybrain",
    ".obsidian",
    ".trash",
    "node_modules",
    "target",
    "dist",
    "build",
    "__pycache__",
    "venv",
    ".venv",
    ".claude",
    ".gemini",
];

#[derive(Debug)]
pub enum BrainError {
    InvalidPath(String),
    NotFound(String),
    Conflict(String),
    BadInput(String),
    Io(String),
    Db(String),
}

impl std::fmt::Display for BrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrainError::InvalidPath(s) => write!(f, "Invalid path: {}", s),
            BrainError::NotFound(s) => write!(f, "Not found: {}", s),
            BrainError::Conflict(s) => write!(f, "Conflict: {}", s),
            BrainError::BadInput(s) => write!(f, "Bad input: {}", s),
            BrainError::Io(s) => write!(f, "IO error: {}", s),
            BrainError::Db(s) => write!(f, "DB error: {}", s),
        }
    }
}

impl From<std::io::Error> for BrainError {
    fn from(e: std::io::Error) -> Self {
        BrainError::Io(e.to_string())
    }
}

impl From<rusqlite::Error> for BrainError {
    fn from(e: rusqlite::Error) -> Self {
        BrainError::Db(e.to_string())
    }
}

pub fn safe_resolve_path(root: &Path, rel: &str) -> Result<(PathBuf, String), BrainError> {
    let clean = rel.trim().trim_start_matches('/').replace('\\', "/");
    if clean.is_empty() {
        return Err(BrainError::InvalidPath("empty path".into()));
    }
    let rel_path = Path::new(&clean);
    for comp in rel_path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(BrainError::InvalidPath("path traversal forbidden".into()));
            }
            _ => {}
        }
    }
    let full = root.join(rel_path);
    Ok((full, clean))
}

pub fn open_db(root: &Path) -> Result<Connection, BrainError> {
    let state_dir = root.join(".ohmybrain");
    fs::create_dir_all(&state_dir)?;
    let db_path = state_dir.join("index.db");
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;

        CREATE TABLE IF NOT EXISTS files (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            sha256 TEXT NOT NULL,
            title TEXT NOT NULL,
            cluster TEXT NOT NULL,
            layer TEXT NOT NULL,
            role TEXT NOT NULL,
            visibility TEXT NOT NULL,
            validity TEXT NOT NULL DEFAULT 'valid',
            memory_type TEXT NOT NULL DEFAULT 'world',
            confidence REAL NOT NULL DEFAULT 0.85,
            entities TEXT NOT NULL DEFAULT '',
            peer TEXT NOT NULL DEFAULT '',
            aliases TEXT NOT NULL DEFAULT '',
            updated TEXT NOT NULL,
            mtime_ms INTEGER NOT NULL,
            words INTEGER NOT NULL,
            tags TEXT NOT NULL,
            body TEXT NOT NULL
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
            id UNINDEXED,
            title,
            path,
            tags,
            body,
            tokenize='unicode61 remove_diacritics 2'
        );

        CREATE TABLE IF NOT EXISTS tasks (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            status TEXT NOT NULL,
            owner TEXT NOT NULL,
            domain TEXT NOT NULL,
            revision INTEGER NOT NULL DEFAULT 1,
            path TEXT NOT NULL,
            updated TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS receipts (
            event_id TEXT PRIMARY KEY,
            harness TEXT NOT NULL,
            session TEXT NOT NULL,
            summary TEXT NOT NULL,
            refs TEXT NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS feedback (
            node_id TEXT PRIMARY KEY,
            ok_count INTEGER NOT NULL DEFAULT 0,
            wrong_count INTEGER NOT NULL DEFAULT 0,
            stale_count INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS entities (
            entity TEXT NOT NULL,
            node_id TEXT NOT NULL,
            weight REAL NOT NULL DEFAULT 1.0,
            PRIMARY KEY (entity, node_id)
        );
        CREATE INDEX IF NOT EXISTS idx_entities_entity ON entities(entity);

        CREATE TABLE IF NOT EXISTS conclusions (
            id TEXT PRIMARY KEY,
            peer_id TEXT NOT NULL,
            statement TEXT NOT NULL,
            category TEXT NOT NULL DEFAULT 'preference',
            confidence REAL NOT NULL DEFAULT 0.8,
            evidence_refs TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'active',
            updated TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_conclusions_peer ON conclusions(peer_id);

        CREATE TABLE IF NOT EXISTS embeddings (
            node_id TEXT PRIMARY KEY,
            model TEXT NOT NULL,
            sha256 TEXT NOT NULL,
            vec_json TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS miner_state (
            path TEXT PRIMARY KEY,
            mtime_ms INTEGER NOT NULL,
            size INTEGER NOT NULL
        );
        ",
    )?;
    let _ = conn.execute("ALTER TABLE files ADD COLUMN validity TEXT NOT NULL DEFAULT 'valid'", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN aliases TEXT NOT NULL DEFAULT ''", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN memory_type TEXT NOT NULL DEFAULT 'world'", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN confidence REAL NOT NULL DEFAULT 0.85", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN entities TEXT NOT NULL DEFAULT ''", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN peer TEXT NOT NULL DEFAULT ''", []);
    Ok(conn)
}

pub fn load_config(root: &Path) -> BrainConfig {
    let cfg_path = root.join("brain.config.json");
    if let Ok(raw) = fs::read_to_string(cfg_path) {
        if let Ok(mut cfg) = serde_json::from_str::<BrainConfig>(&raw) {
            if cfg.stale_days == 0 {
                cfg.stale_days = 14;
            }
            if cfg.lang.is_empty() {
                cfg.lang = "en".into();
            }
            return cfg;
        }
    }
    BrainConfig {
        name: "ohmybrain".into(),
        lang: "tr".into(),
        stale_days: 14,
        domain_meta: HashMap::new(),
    }
}

pub fn sync_vault(root: &Path) -> Result<(usize, usize, usize), BrainError> {
    let mut conn = open_db(root)?;
    let mut existing: HashMap<String, String> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT path, sha256 FROM files")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (p, h) = row?;
            existing.insert(p, h);
        }
    }

    let mut seen = HashSet::new();
    let mut added_or_updated = 0usize;
    let mut unchanged = 0usize;

    let tx = conn.transaction()?;

    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !IGNORE_DIRS.iter().any(|d| *d == name)
        })
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if rel.is_empty() {
            continue;
        }
        seen.insert(rel.clone());

        let raw = fs::read_to_string(path)?;
        let sha = sha256_hex(&raw);

        if existing.get(&rel).map(|s| s == &sha).unwrap_or(false) {
            unchanged += 1;
            continue;
        }

        let meta_fs = fs::metadata(path)?;
        let mtime_ms = meta_fs
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        let (fm, body) = parse_frontmatter(&raw);
        let id = rel.trim_end_matches(".md").to_string();
        let cls = classify_node(&rel, &fm);
        let title = extract_title(&rel, &fm, &body);
        let visibility = fm
            .get_str("visibility")
            .unwrap_or("internal")
            .to_lowercase();
        let validity = fm
            .get_str("validity")
            .unwrap_or("valid")
            .to_lowercase();
        let aliases_list = fm.get_list("aliases");
        let aliases_joined = aliases_list.join(" | ");
        let updated = fm
            .get_str("updated")
            .or_else(|| fm.get_str("date"))
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                chrono::DateTime::<Utc>::from_timestamp_millis(mtime_ms as i64)
                    .map(|d| d.format("%Y-%m-%d").to_string())
                    .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string())
            });
        let words = body.split_whitespace().count();
        let tags_list = fm.get_list("tags");
        let tags = tags_list.join(" ");
        let fts_tags = if aliases_list.is_empty() {
            tags.clone()
        } else {
            format!("{} {}", tags, aliases_list.join(" "))
        };
        let memory_type = infer_memory_type(&cls.role, &tags_list, &fm, &body);
        let confidence = fm
            .get_str("confidence")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|c| c.clamp(0.05, 1.0))
            .unwrap_or(if cls.role == "decisions" || cls.role == "principles" { 0.9 } else { 0.85 });
        let peer = fm.get_str("peer").unwrap_or("").trim().to_lowercase();
        let (_, plain_links) = extract_links(&raw);
        let entities_list = extract_entities(&title, &body, &fm, &plain_links);
        let entities_joined = entities_list.join(" | ");

        tx.execute(
            "INSERT INTO files (id, path, sha256, title, cluster, layer, role, visibility, validity, memory_type, confidence, entities, peer, aliases, updated, mtime_ms, words, tags, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
             ON CONFLICT(id) DO UPDATE SET
                path=excluded.path, sha256=excluded.sha256, title=excluded.title,
                cluster=excluded.cluster, layer=excluded.layer, role=excluded.role,
                visibility=excluded.visibility, validity=excluded.validity,
                memory_type=excluded.memory_type, confidence=excluded.confidence,
                entities=excluded.entities, peer=excluded.peer, aliases=excluded.aliases,
                updated=excluded.updated, mtime_ms=excluded.mtime_ms,
                words=excluded.words, tags=excluded.tags, body=excluded.body",
            params![
                id,
                rel,
                sha,
                title,
                cls.cluster,
                cls.layer,
                cls.role,
                visibility,
                validity,
                memory_type,
                confidence,
                entities_joined,
                peer,
                aliases_joined,
                updated,
                mtime_ms as i64,
                words as i64,
                tags,
                body
            ],
        )?;

        tx.execute("DELETE FROM entities WHERE node_id = ?1", params![id])?;
        if visibility != "private" && visibility != "untrusted" && validity != "rejected" {
            for ent in &entities_list {
                tx.execute(
                    "INSERT OR REPLACE INTO entities (entity, node_id, weight) VALUES (?1, ?2, 1.0)",
                    params![ent, id],
                )?;
            }
        }

        tx.execute("DELETE FROM files_fts WHERE id = ?1", params![id])?;
        if visibility != "private" && visibility != "untrusted" && validity != "rejected" {
            tx.execute(
                "INSERT INTO files_fts (id, title, path, tags, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, title, rel, fts_tags, body],
            )?;
        }

        if cls.role == "task" || rel.starts_with("tasks/") {
            let task_id = fm
                .get_str("id")
                .map(|s| s.to_string())
                .unwrap_or_else(|| id.clone());
            let status = fm.get_str("status").unwrap_or("active").to_string();
            let owner = fm.get_str("owner").unwrap_or("user").to_string();
            let domain = fm
                .get_str("project")
                .or_else(|| fm.get_str("domain"))
                .unwrap_or("global")
                .to_string();
            let rev = fm
                .get_str("revision")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(1);
            tx.execute(
                "INSERT INTO tasks (id, title, status, owner, domain, revision, path, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    title=excluded.title, status=excluded.status, owner=excluded.owner,
                    domain=excluded.domain, revision=excluded.revision, path=excluded.path, updated=excluded.updated",
                params![task_id, title, status, owner, domain, rev, rel, updated],
            )?;
        }

        added_or_updated += 1;
    }

    let mut removed = 0usize;
    for old_path in existing.keys() {
        if !seen.contains(old_path) {
            let old_id = old_path.trim_end_matches(".md");
            tx.execute("DELETE FROM files WHERE path = ?1", params![old_path])?;
            tx.execute("DELETE FROM files_fts WHERE id = ?1", params![old_id])?;
            tx.execute("DELETE FROM entities WHERE node_id = ?1", params![old_id])?;
            tx.execute("DELETE FROM tasks WHERE path = ?1", params![old_path])?;
            removed += 1;
        }
    }

    tx.commit()?;
    Ok((added_or_updated, unchanged, removed))
}

fn prettify_domain_name(domain_id: &str) -> String {
    let cleaned = match regex::Regex::new(r"^\d+-") {
        Ok(re) => re.replace(domain_id, "").replace('-', " "),
        Err(_) => domain_id.replace('-', " "),
    };
    let mut words = Vec::new();
    for w in cleaned.split_whitespace() {
        let mut chars = w.chars();
        if let Some(first) = chars.next() {
            words.push(format!(
                "{}{}",
                first.to_uppercase(),
                chars.as_str()
            ));
        }
    }
    if words.is_empty() {
        domain_id.to_string()
    } else {
        words.join(" ")
    }
}

pub fn load_snapshot(root: &Path) -> Result<BrainSnapshot, BrainError> {
    let _ = sync_vault(root)?;
    let config = load_config(root);
    let conn = open_db(root)?;

    let mut nodes: Vec<Node> = Vec::new();
    let mut docs: HashMap<String, DocContent> = HashMap::new();
    let mut lookup: HashMap<String, String> = HashMap::new();
    let mut raw_links: Vec<(String, Vec<TypedLink>, Vec<String>)> = Vec::new();
    let mut all_decisions: Vec<DecisionItem> = Vec::new();
    let mut decision_stats = DecisionStats::default();
    let mut private_nodes = 0usize;

    let mut fb_map: HashMap<String, f64> = HashMap::new();
    if let Ok(mut fb_stmt) = conn.prepare("SELECT node_id, ok_count, wrong_count, stale_count FROM feedback") {
        if let Ok(fb_rows) = fb_stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for r in fb_rows.flatten() {
                let score = (1.0 + 0.15 * r.1 as f64 - 0.35 * r.2 as f64 - 0.20 * r.3 as f64).clamp(0.35, 1.5);
                fb_map.insert(r.0, score);
            }
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, path, sha256, title, cluster, layer, role, visibility, validity, memory_type, confidence, entities, peer, aliases, updated, mtime_ms, words, tags, body FROM files",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, String>(9)?,
            r.get::<_, f64>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, String>(12)?,
            r.get::<_, String>(13)?,
            r.get::<_, String>(14)?,
            r.get::<_, i64>(15)? as u64,
            r.get::<_, i64>(16)? as usize,
            r.get::<_, String>(17)?,
            r.get::<_, String>(18)?,
        ))
    })?;

    for row in rows {
        let (
            id,
            path,
            sha256,
            title,
            cluster,
            layer,
            role,
            visibility,
            validity,
            memory_type,
            base_confidence,
            entities_str,
            peer_str,
            aliases_str,
            updated,
            mtime_ms,
            words,
            tags_str,
            body,
        ) = row?;
        let full = root.join(&path);
        let raw = fs::read_to_string(&full).unwrap_or_else(|_| body.clone());
        let (fm, _) = parse_frontmatter(&raw);

        if visibility == "private" {
            private_nodes += 1;
        }

        let excerpt = extract_excerpt(&body, 180);
        let (dec_counts, dec_items) = parse_decisions(&id, &path, &body, &role);
        decision_stats.active += dec_counts.active;
        decision_stats.hypothesis += dec_counts.hypothesis;
        decision_stats.superseded += dec_counts.superseded;
        decision_stats.rejected += dec_counts.rejected;
        decision_stats.dead_end += dec_counts.dead_end;
        decision_stats.total += dec_counts.active
            + dec_counts.hypothesis
            + dec_counts.superseded
            + dec_counts.rejected
            + dec_counts.dead_end;
        all_decisions.extend(dec_items);

        let sections = extract_sections(&body, &title);
        let (typed, plain) = extract_links(&raw);
        let (freshness, freshness_pct, age_days, is_stale) =
            compute_freshness(&updated, mtime_ms, &role, &layer, config.stale_days);

        let domains = fm.get_list("domains");
        let tags: Vec<String> = if !tags_str.is_empty() {
            tags_str.split_whitespace().map(|s| s.to_string()).collect()
        } else {
            fm.get_list("tags")
        };
        let aliases: Vec<String> = aliases_str
            .split('|')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let entities: Vec<String> = entities_str
            .split('|')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let peer = if peer_str.trim().is_empty() {
            None
        } else {
            Some(peer_str.trim().to_string())
        };
        let feedback_score = fb_map.get(&id).copied().unwrap_or(1.0);
        let mut confidence = base_confidence;
        if dec_counts.hypothesis > 0 && dec_counts.active == 0 {
            confidence = (confidence * 0.8).clamp(0.1, 1.0);
        }
        if validity == "rejected" || dec_counts.superseded > dec_counts.active {
            confidence = (confidence * 0.5).clamp(0.05, 1.0);
        }
        confidence = (confidence * (0.85 + 0.15 * feedback_score.min(1.3))).clamp(0.05, 1.0);

        let node = Node {
            id: id.clone(),
            path: path.clone(),
            title: title.clone(),
            cluster,
            layer,
            role,
            priority: fm.get_str("priority").map(|s| s.to_string()),
            visibility: visibility.clone(),
            validity,
            memory_type,
            confidence,
            entities,
            peer,
            aliases,
            feedback_score,
            updated: updated.clone(),
            mtime_ms,
            sha256: sha256.clone(),
            words,
            excerpt,
            domains,
            tags,
            freshness,
            freshness_pct,
            age_days,
            is_stale,
            decisions: dec_counts,
            links: Vec::new(),
            typed_links: Vec::new(),
            in_degree: 0,
            out_degree: 0,
            issue_count: None,
            issue_severity: None,
        };

        docs.insert(
            id.clone(),
            DocContent {
                id: id.clone(),
                path: path.clone(),
                title,
                visibility,
                sha256,
                updated,
                body,
                raw,
                sections,
            },
        );

        lookup.insert(id.to_lowercase(), id.clone());
        let base = id.rsplit('/').next().unwrap_or(&id).to_lowercase();
        lookup.entry(base).or_insert_with(|| id.clone());

        raw_links.push((id, typed, plain));
        nodes.push(node);
    }

    let mut node_idx: HashMap<String, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        node_idx.insert(n.id.clone(), i);
    }

    let mut edge_map: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<Edge> = Vec::new();
    let mut broken_links: Vec<BrokenLink> = Vec::new();

    fn edge_rank(kind: &str) -> u8 {
        match kind {
            "structure" => 1,
            "entity" => 2,
            "synergy" => 3,
            "provenance" => 4,
            "wikilink" => 5,
            "typed" => 6,
            _ => 0,
        }
    }

    let mut add_edge = |source: &str, target: &str, kind: &str, relation: Option<String>| {
        if source.is_empty() || target.is_empty() || source == target {
            return;
        }
        let key = if source < target {
            format!("{}::{}", source, target)
        } else {
            format!("{}::{}", target, source)
        };
        if let Some(&idx) = edge_map.get(&key) {
            if edge_rank(kind) > edge_rank(&edges[idx].kind) {
                edges[idx].kind = kind.to_string();
                if relation.is_some() {
                    edges[idx].relation = relation;
                }
            }
            return;
        }
        edge_map.insert(key, edges.len());
        edges.push(Edge {
            source: source.to_string(),
            target: target.to_string(),
            kind: kind.to_string(),
            relation,
        });
    };

    for (src_id, typed, plain) in raw_links {
        for t in typed {
            if let Some(resolved) = lookup.get(&t.target.to_lowercase()).cloned() {
                add_edge(&src_id, &resolved, "typed", Some(t.relation.clone()));
                if let Some(&idx) = node_idx.get(&src_id) {
                    if !nodes[idx].links.contains(&resolved) {
                        nodes[idx].links.push(resolved.clone());
                    }
                    nodes[idx].typed_links.push(TypedLink {
                        target: resolved,
                        relation: t.relation,
                    });
                }
            } else {
                broken_links.push(BrokenLink {
                    source: src_id.clone(),
                    target: t.target,
                    relation: Some(t.relation),
                });
            }
        }
        for p in plain {
            if let Some(resolved) = lookup.get(&p.to_lowercase()).cloned() {
                add_edge(&src_id, &resolved, "wikilink", None);
                if let Some(&idx) = node_idx.get(&src_id) {
                    if !nodes[idx].links.contains(&resolved) {
                        nodes[idx].links.push(resolved);
                    }
                }
            } else if !p.contains('<') && !p.contains('>') && p.len() > 1 {
                broken_links.push(BrokenLink {
                    source: src_id.clone(),
                    target: p,
                    relation: None,
                });
            }
        }
    }

    // Structural & provenance edges
    let snapshot_clusters: Vec<(String, String, String, Vec<String>)> = nodes
        .iter()
        .map(|n| (n.id.clone(), n.layer.clone(), n.cluster.clone(), n.domains.clone()))
        .collect();

    for (id, layer, cluster, domains) in snapshot_clusters {
        if layer == "compiled" {
            let state_id = format!("domains/{}/STATE", cluster);
            if id != state_id {
                if let Some(resolved) = lookup.get(&state_id.to_lowercase()) {
                    add_edge(&id, resolved, "structure", None);
                }
            }
        } else if cluster == "raw" {
            for dom in domains {
                let dom_state = format!("domains/{}/STATE", dom);
                if let Some(resolved) = lookup.get(&dom_state.to_lowercase()) {
                    add_edge(&id, resolved, "provenance", None);
                }
            }
        }
    }

    // Entity-bridged graph edges (Mem0-style schema-less entity graph)
    let mut entity_nodes: HashMap<String, Vec<String>> = HashMap::new();
    for n in &nodes {
        if n.visibility == "private" || n.visibility == "untrusted" || n.validity == "rejected" {
            continue;
        }
        for ent in &n.entities {
            entity_nodes.entry(ent.clone()).or_default().push(n.id.clone());
        }
    }
    for (ent, nids) in entity_nodes {
        if nids.len() < 2 || nids.len() > 8 {
            continue;
        }
        let mut added_for_ent = 0usize;
        for i in 0..nids.len() {
            for j in (i + 1)..nids.len() {
                if added_for_ent >= 12 {
                    break;
                }
                add_edge(&nids[i], &nids[j], "entity", Some(ent.clone()));
                added_for_ent += 1;
            }
        }
    }

    for e in &edges {
        if let Some(&si) = node_idx.get(&e.source) {
            nodes[si].out_degree += 1;
        }
        if let Some(&ti) = node_idx.get(&e.target) {
            nodes[ti].in_degree += 1;
        }
    }

    // Build domains
    let mut domain_clusters: HashSet<String> = HashSet::new();
    for n in &nodes {
        if n.layer == "compiled" && n.cluster != "tasks" {
            domain_clusters.insert(n.cluster.clone());
        }
    }
    let mut sorted_domains: Vec<String> = domain_clusters.into_iter().collect();
    sorted_domains.sort();

    let regions = ["Prefrontal", "Temporal", "Parietal", "Occipital", "Limbic"];
    let mut domains: Vec<DomainInfo> = Vec::new();
    for (idx, dom_id) in sorted_domains.iter().enumerate() {
        let dom_nodes: Vec<&Node> = nodes
            .iter()
            .filter(|n| n.layer == "compiled" && n.cluster == *dom_id)
            .collect();
        let avg_fresh = if dom_nodes.is_empty() {
            100
        } else {
            (dom_nodes.iter().map(|n| n.freshness).sum::<f64>() / dom_nodes.len() as f64 * 100.0)
                .round() as u64
        };
        let meta = config.domain_meta.get(dom_id);
        let label = meta
            .and_then(|m| m.label.clone())
            .unwrap_or_else(|| prettify_domain_name(dom_id));
        let short = meta
            .and_then(|m| m.short.clone())
            .unwrap_or_else(|| label.chars().take(12).collect());
        let region = meta
            .and_then(|m| m.region.clone())
            .unwrap_or_else(|| regions[idx % regions.len()].to_string());

        domains.push(DomainInfo {
            id: dom_id.clone(),
            short,
            label,
            region,
            node_count: dom_nodes.len(),
            freshness_avg: avg_fresh,
            state_id: format!("domains/{}/STATE", dom_id),
            playbook_id: format!("domains/{}/PLAYBOOK", dom_id),
            decisions_id: format!("domains/{}/DECISIONS", dom_id),
        });
    }

    let task_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
        .unwrap_or(0);

    let raw_count = nodes.iter().filter(|n| n.layer == "raw").count();
    let stats = BrainStats {
        total_nodes: nodes.len(),
        total_edges: edges.len(),
        domains: domains.len(),
        raw_count,
        private_nodes,
        tasks: task_count as usize,
    };

    Ok(BrainSnapshot {
        root: root.to_path_buf(),
        config,
        nodes,
        docs,
        edges,
        domains,
        decisions: DecisionSummary {
            stats: decision_stats,
            items: all_decisions,
        },
        broken_links,
        stats,
    })
}

pub fn note_edit(
    root: &Path,
    rel_path: &str,
    expected_sha256: Option<&str>,
    old_text: &str,
    new_text: &str,
) -> Result<(String, String), BrainError> {
    let (full, clean_rel) = safe_resolve_path(root, rel_path)?;
    if !full.exists() {
        return Err(BrainError::NotFound(clean_rel));
    }
    let content = fs::read_to_string(&full)?;
    let current_sha = sha256_hex(&content);
    if let Some(exp) = expected_sha256 {
        if exp != current_sha {
            return Err(BrainError::Conflict(format!(
                "SHA-256 mismatch for {}: expected {}, actual {}",
                clean_rel, exp, current_sha
            )));
        }
    }
    let matches = content.matches(old_text).count();
    if matches == 0 {
        return Err(BrainError::BadInput(
            "target `old` text not found in file".into(),
        ));
    }
    if matches > 1 {
        return Err(BrainError::BadInput(format!(
            "target `old` text matched {} times; must be unique",
            matches
        )));
    }
    let updated = content.replacen(old_text, new_text, 1);
    let new_sha = sha256_hex(&updated);
    fs::write(&full, updated)?;
    let _ = sync_vault(root)?;
    Ok((clean_rel, new_sha))
}

pub fn capture_memory(
    root: &Path,
    text: &str,
    domain: Option<&str>,
    title: Option<&str>,
    tags: &[String],
) -> Result<(String, String, String, String), BrainError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(BrainError::BadInput("capture text cannot be empty".into()));
    }
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let title_str = title
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            trimmed
                .lines()
                .next()
                .unwrap_or("Capture")
                .trim_start_matches('#')
                .trim()
                .chars()
                .take(60)
                .collect()
        });

    let slug: String = normalize_text(&title_str)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        format!("capture-{}", Utc::now().timestamp())
    } else {
        slug.chars().take(48).collect()
    };

    let rel = format!("raw/captures/{}-{}.md", today, slug);
    let (full, clean_rel) = safe_resolve_path(root, &rel)?;
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }

    let dom = domain.unwrap_or("core").trim();
    let mut domains_yaml = String::new();
    if !dom.is_empty() && dom != "core" && dom != "all" {
        domains_yaml = format!("domains: [{}]\n", dom);
    }
    let tags_yaml = if tags.is_empty() {
        String::new()
    } else {
        format!("tags: [{}]\n", tags.join(", "))
    };

    let md = format!(
        "---\ntitle: \"{}\"\nupdated: {}\nrole: raw-capture\n{}{}\n---\n\n# {}\n\n{}\n",
        title_str.replace('"', "'"),
        today,
        domains_yaml,
        tags_yaml,
        title_str,
        trimmed
    );
    fs::write(&full, md)?;

    // Append to log.md
    let log_path = root.join("log.md");
    let log_line = format!("- **{}** · `{}` · {}\n", today, clean_rel, title_str);
    if log_path.exists() {
        let mut prev = fs::read_to_string(&log_path)?;
        if !prev.ends_with('\n') {
            prev.push('\n');
        }
        prev.push_str(&log_line);
        fs::write(&log_path, prev)?;
    } else {
        fs::write(&log_path, format!("# Brain Log\n\n{}", log_line))?;
    }

    let _ = sync_vault(root)?;
    let id = clean_rel.trim_end_matches(".md").to_string();
    Ok((id, clean_rel, dom.to_string(), title_str))
}

pub fn create_domain(
    root: &Path,
    name: &str,
    short: Option<&str>,
    summary: Option<&str>,
) -> Result<DomainInfo, BrainError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(BrainError::BadInput("domain name cannot be empty".into()));
    }
    let slug: String = normalize_text(trimmed)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");

    let dom_dir = root.join("domains").join(&slug);
    fs::create_dir_all(&dom_dir)?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let desc = summary.unwrap_or("Active project domain.").trim();

    let state = format!(
        "---\ntitle: \"{} — State\"\nupdated: {}\nrole: state\n---\n\n# {} — Current State\n\n{}\n\n## Next Actions\n\n- Define initial milestones in [[domains/{}/PLAYBOOK]].\n",
        trimmed, today, trimmed, desc, slug
    );
    let playbook = format!(
        "---\ntitle: \"{} — Playbook\"\nupdated: {}\nrole: playbook\n---\n\n# {} — Playbook\n\n- Keep rules concise and linked to [[domains/{}/DECISIONS]].\n",
        trimmed, today, trimmed, slug
    );
    let decisions = format!(
        "---\ntitle: \"{} — Decisions\"\nupdated: {}\nrole: decisions\n---\n\n# {} — Decision Log\n\n## Active Decisions\n\n- [ACTIVE] **{} · Domain Created:** Initialized `{}`.\n",
        trimmed, today, trimmed, today, slug
    );

    fs::write(dom_dir.join("STATE.md"), state)?;
    fs::write(dom_dir.join("PLAYBOOK.md"), playbook)?;
    fs::write(dom_dir.join("DECISIONS.md"), decisions)?;

    let short_str = short
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.chars().take(12).collect());

    let mut cfg = load_config(root);
    cfg.domain_meta.insert(
        slug.clone(),
        DomainMetaConfig {
            short: Some(short_str.clone()),
            label: Some(trimmed.to_string()),
            region: Some("Prefrontal".to_string()),
        },
    );
    let cfg_path = root.join("brain.config.json");
    fs::write(cfg_path, serde_json::to_string_pretty(&cfg).unwrap_or_default())?;

    let _ = sync_vault(root)?;
    Ok(DomainInfo {
        id: slug.clone(),
        short: short_str,
        label: trimmed.to_string(),
        region: "Prefrontal".to_string(),
        node_count: 3,
        freshness_avg: 100,
        state_id: format!("domains/{}/STATE", slug),
        playbook_id: format!("domains/{}/PLAYBOOK", slug),
        decisions_id: format!("domains/{}/DECISIONS", slug),
    })
}

pub fn create_task(
    root: &Path,
    id: &str,
    title: &str,
    owner: &str,
    domain: &str,
    body: &str,
) -> Result<TaskItem, BrainError> {
    let clean_id: String = id
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if clean_id.is_empty() {
        return Err(BrainError::BadInput("invalid task id".into()));
    }
    let rel = format!("tasks/{}.md", clean_id);
    let (full, clean_rel) = safe_resolve_path(root, &rel)?;
    if full.exists() {
        return Err(BrainError::Conflict(format!("task already exists: {}", clean_rel)));
    }
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let md = format!(
        "---\nid: {}\ntitle: \"{}\"\nkind: task\nrole: task\nstatus: active\nowner: {}\ndomain: {}\nrevision: 1\nupdated: {}\nvisibility: internal\n---\n\n# {}\n\n{}\n",
        clean_id,
        title.replace('"', "'"),
        owner,
        domain,
        today,
        title,
        body.trim()
    );
    fs::write(&full, md)?;
    let _ = sync_vault(root)?;
    Ok(TaskItem {
        id: clean_id,
        title: title.to_string(),
        status: "active".into(),
        owner: owner.into(),
        domain: domain.into(),
        revision: 1,
        path: clean_rel,
        updated: today,
    })
}

pub fn update_task(
    root: &Path,
    id: &str,
    expected_revision: i64,
    new_status: Option<&str>,
    new_owner: Option<&str>,
    evidence_refs: Option<&[String]>,
) -> Result<TaskItem, BrainError> {
    let conn = open_db(root)?;
    let row: Result<(String, String, String, String, i64, String), rusqlite::Error> = conn.query_row(
        "SELECT title, status, owner, domain, revision, path FROM tasks WHERE id = ?1",
        params![id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        },
    );
    let (title, cur_status, cur_owner, domain, cur_rev, path) =
        row.map_err(|_| BrainError::NotFound(format!("task {}", id)))?;

    if cur_rev != expected_revision {
        return Err(BrainError::Conflict(format!(
            "task {} revision mismatch: expected {}, actual {}",
            id, expected_revision, cur_rev
        )));
    }

    let next_status = new_status.unwrap_or(&cur_status).to_string();
    if let Some(refs) = evidence_refs {
        if next_status == "done" {
            if refs.is_empty() {
                return Err(BrainError::BadInput(
                    "evidence_refs cannot be empty when strict verification is requested".into(),
                ));
            }
            for r in refs {
                let (ev_full, ev_clean) = safe_resolve_path(root, r)?;
                if !ev_full.exists() {
                    return Err(BrainError::NotFound(format!("evidence ref not found: {}", ev_clean)));
                }
                if ev_clean == path {
                    return Err(BrainError::BadInput(
                        "task file itself cannot serve as evidence ref".into(),
                    ));
                }
            }
        }
    }

    let next_owner = new_owner.unwrap_or(&cur_owner).to_string();
    let next_rev = cur_rev + 1;
    let today = Utc::now().format("%Y-%m-%d").to_string();

    let (full, _) = safe_resolve_path(root, &path)?;
    let raw = fs::read_to_string(&full)?;
    let updated_raw = replace_frontmatter_field(&raw, "status", &next_status);
    let updated_raw = replace_frontmatter_field(&updated_raw, "owner", &next_owner);
    let updated_raw = replace_frontmatter_field(&updated_raw, "revision", &next_rev.to_string());
    let updated_raw = replace_frontmatter_field(&updated_raw, "updated", &today);
    fs::write(&full, updated_raw)?;

    let _ = sync_vault(root)?;
    Ok(TaskItem {
        id: id.to_string(),
        title,
        status: next_status,
        owner: next_owner,
        domain,
        revision: next_rev,
        path,
        updated: today,
    })
}

pub fn submit_receipt(
    root: &Path,
    event_id: &str,
    harness: &str,
    session: &str,
    summary: &str,
    refs: &[String],
) -> Result<(ReceiptItem, bool), BrainError> {
    let eid = event_id.trim();
    if eid.is_empty() {
        return Err(BrainError::BadInput("event_id cannot be empty".into()));
    }
    let conn = open_db(root)?;
    if let Ok(existing) = conn.query_row(
        "SELECT event_id, harness, session, summary, refs, created_at FROM receipts WHERE event_id = ?1",
        params![eid],
        |r| {
            let refs_json: String = r.get(4)?;
            let parsed_refs: Vec<String> = serde_json::from_str(&refs_json).unwrap_or_default();
            Ok(ReceiptItem {
                event_id: r.get(0)?,
                harness: r.get(1)?,
                session: r.get(2)?,
                summary: r.get(3)?,
                refs: parsed_refs,
                created_at: r.get(5)?,
            })
        },
    ) {
        return Ok((existing, false));
    }

    for r in refs {
        let (full, clean) = safe_resolve_path(root, r)?;
        if !full.exists() {
            return Err(BrainError::NotFound(format!("receipt ref not found: {}", clean)));
        }
    }

    let created_at = Utc::now().to_rfc3339();
    let refs_json = serde_json::to_string(refs).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO receipts (event_id, harness, session, summary, refs, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![eid, harness, session, summary, refs_json, created_at],
    )?;

    Ok((
        ReceiptItem {
            event_id: eid.to_string(),
            harness: harness.to_string(),
            session: session.to_string(),
            summary: summary.to_string(),
            refs: refs.to_vec(),
            created_at,
        },
        true,
    ))
}

pub fn list_recap(root: &Path, days: i64) -> Result<Vec<ReceiptItem>, BrainError> {
    let conn = open_db(root)?;
    let cutoff = (Utc::now() - chrono::Duration::days(days.max(1))).to_rfc3339();
    let mut stmt = conn.prepare(
        "SELECT event_id, harness, session, summary, refs, created_at FROM receipts WHERE created_at >= ?1 ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map(params![cutoff], |r| {
        let refs_json: String = r.get(4)?;
        let parsed_refs: Vec<String> = serde_json::from_str(&refs_json).unwrap_or_default();
        Ok(ReceiptItem {
            event_id: r.get(0)?,
            harness: r.get(1)?,
            session: r.get(2)?,
            summary: r.get(3)?,
            refs: parsed_refs,
            created_at: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn record_feedback(root: &Path, path_or_id: &str, rating: &str) -> Result<f64, BrainError> {
    let norm = rating.trim().to_lowercase();
    if !matches!(norm.as_str(), "ok" | "wrong" | "stale") {
        return Err(BrainError::BadInput("rating must be 'ok', 'wrong', or 'stale'".into()));
    }
    let node_id = path_or_id.trim().trim_end_matches(".md").to_string();
    let conn = open_db(root)?;
    let now = Utc::now().to_rfc3339();
    let (ok_inc, wrong_inc, stale_inc) = match norm.as_str() {
        "ok" => (1, 0, 0),
        "wrong" => (0, 1, 0),
        _ => (0, 0, 1),
    };
    conn.execute(
        "INSERT INTO feedback (node_id, ok_count, wrong_count, stale_count, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(node_id) DO UPDATE SET
            ok_count = ok_count + excluded.ok_count,
            wrong_count = wrong_count + excluded.wrong_count,
            stale_count = stale_count + excluded.stale_count,
            updated_at = excluded.updated_at",
        params![node_id, ok_inc, wrong_inc, stale_inc, now],
    )?;
    let (ok_c, wr_c, st_c): (i64, i64, i64) = conn.query_row(
        "SELECT ok_count, wrong_count, stale_count FROM feedback WHERE node_id = ?1",
        params![node_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let score = (1.0 + 0.15 * ok_c as f64 - 0.35 * wr_c as f64 - 0.20 * st_c as f64).clamp(0.35, 1.5);
    Ok((score * 100.0).round() / 100.0)
}

pub fn fts_candidates(root: &Path, terms: &[String], limit: usize) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    if terms.is_empty() {
        return out;
    }
    let Ok(conn) = open_db(root) else {
        return out;
    };
    let fts_query = terms
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ");
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, -bm25(files_fts, 3.0, 2.0, 2.5, 1.0) AS score
         FROM files_fts
         WHERE files_fts MATCH ?1
         ORDER BY score DESC
         LIMIT ?2",
    ) else {
        return out;
    };
    if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
    }) {
        for r in rows.flatten() {
            out.insert(r.0, r.1.max(0.01));
        }
    }
    out
}

pub fn list_tasks(root: &Path) -> Result<Vec<TaskItem>, BrainError> {
    let conn = open_db(root)?;
    let mut stmt = conn.prepare(
        "SELECT id, title, status, owner, domain, revision, path, updated FROM tasks ORDER BY updated DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TaskItem {
            id: r.get(0)?,
            title: r.get(1)?,
            status: r.get(2)?,
            owner: r.get(3)?,
            domain: r.get(4)?,
            revision: r.get(5)?,
            path: r.get(6)?,
            updated: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn replace_frontmatter_field(raw: &str, key: &str, val: &str) -> String {
    let mut out = Vec::new();
    let mut in_fm = false;
    let mut replaced = false;
    for (idx, line) in raw.lines().enumerate() {
        if idx == 0 && line.trim() == "---" {
            in_fm = true;
            out.push(line.to_string());
            continue;
        }
        if in_fm && line.trim() == "---" {
            if !replaced {
                out.push(format!("{}: {}", key, val));
            }
            in_fm = false;
            out.push(line.to_string());
            continue;
        }
        if in_fm && line.trim_start().starts_with(&format!("{}:", key)) {
            out.push(format!("{}: {}", key, val));
            replaced = true;
            continue;
        }
        out.push(line.to_string());
    }
    let mut res = out.join("\n");
    if raw.ends_with('\n') {
        res.push('\n');
    }
    res
}

/// Mem0-style smart capture with deduplication & incremental merge (`auto` | `update` | `force`).
pub fn capture_memory_smart(
    root: &Path,
    text: &str,
    domain: Option<&str>,
    title: Option<&str>,
    tags: &[String],
    memory_type: Option<&str>,
    peer: Option<&str>,
    dedupe_mode: Option<&str>,
) -> Result<CaptureOutcome, BrainError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(BrainError::BadInput("capture text cannot be empty".into()));
    }
    let mode = dedupe_mode.unwrap_or("auto").trim().to_lowercase();
    let dom = domain.unwrap_or("core").trim();
    let today = Utc::now().format("%Y-%m-%d").to_string();

    let title_str = title
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            trimmed
                .lines()
                .next()
                .unwrap_or("Capture")
                .trim_start_matches('#')
                .trim()
                .chars()
                .take(60)
                .collect()
        });

    let fm_empty = Frontmatter::default();
    let inferred_type = memory_type
        .map(|s| s.trim().to_lowercase())
        .filter(|s| matches!(s.as_str(), "world" | "experience" | "observation" | "belief"))
        .unwrap_or_else(|| infer_memory_type("raw-capture", tags, &fm_empty, trimmed));
    let (_, plain_links) = extract_links(trimmed);
    let entities = extract_entities(&title_str, trimmed, &fm_empty, &plain_links);

    if mode != "force" {
        if let Ok(snap) = load_snapshot(root) {
            let incoming_cmp = format!("{} {}", title_str, trimmed);
            let mut best_match: Option<(&Node, f64)> = None;
            for node in &snap.nodes {
                if node.layer != "raw"
                    || node.visibility == "private"
                    || node.visibility == "untrusted"
                    || node.validity == "rejected"
                {
                    continue;
                }
                let same_dom = dom.is_empty()
                    || dom == "core"
                    || dom == "all"
                    || node.cluster == dom
                    || node.domains.iter().any(|d| d == dom);
                if !same_dom {
                    continue;
                }
                let existing_body = snap
                    .docs
                    .get(&node.id)
                    .map(|d| d.body.as_str())
                    .unwrap_or(&node.excerpt);
                let existing_cmp = format!("{} {}", node.title, existing_body);
                let mut sim = 0.55 * jaccard_tokens(&incoming_cmp, &existing_cmp)
                    + 0.45 * trigram_similarity(&incoming_cmp, &existing_cmp);
                if normalize_text(&node.title) == normalize_text(&title_str) {
                    sim = (sim + 0.20).min(1.0);
                }
                if sim >= 0.50 && best_match.map(|(_, s)| sim > s).unwrap_or(true) {
                    best_match = Some((node, sim));
                }
            }

            if let Some((matched, sim)) = best_match {
                if sim >= 0.85 && mode != "update" {
                    return Ok(CaptureOutcome {
                        ok: true,
                        action: "noop".to_string(),
                        id: matched.id.clone(),
                        path: matched.path.clone(),
                        domain: dom.to_string(),
                        title: matched.title.clone(),
                        memory_type: matched.memory_type.clone(),
                        entities: matched.entities.clone(),
                        merged_into: Some(matched.path.clone()),
                    });
                }
                // Merge as an update section into the existing note
                let (full_existing, clean_rel) = safe_resolve_path(root, &matched.path)?;
                let mut prev = fs::read_to_string(&full_existing)?;
                if !prev.ends_with('\n') {
                    prev.push('\n');
                }
                prev.push_str(&format!("\n## Update ({})\n\n{}\n", today, trimmed));
                prev = replace_frontmatter_field(&prev, "updated", &today);
                fs::write(&full_existing, prev)?;
                let _ = sync_vault(root)?;
                return Ok(CaptureOutcome {
                    ok: true,
                    action: "updated".to_string(),
                    id: matched.id.clone(),
                    path: clean_rel.clone(),
                    domain: dom.to_string(),
                    title: matched.title.clone(),
                    memory_type: inferred_type,
                    entities,
                    merged_into: Some(clean_rel),
                });
            }
        }
    }

    let slug: String = normalize_text(&title_str)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        format!("capture-{}", Utc::now().timestamp())
    } else {
        slug.chars().take(48).collect()
    };

    let rel = format!("raw/captures/{}-{}.md", today, slug);
    let (full, clean_rel) = safe_resolve_path(root, &rel)?;
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut domains_yaml = String::new();
    if !dom.is_empty() && dom != "core" && dom != "all" {
        domains_yaml = format!("domains: [{}]\n", dom);
    }
    let tags_yaml = if tags.is_empty() {
        String::new()
    } else {
        format!("tags: [{}]\n", tags.join(", "))
    };
    let peer_yaml = peer
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(|p| format!("peer: {}\n", p))
        .unwrap_or_default();
    let entities_yaml = if entities.is_empty() {
        String::new()
    } else {
        format!("entities: [{}]\n", entities.iter().take(12).cloned().collect::<Vec<_>>().join(", "))
    };

    let md = format!(
        "---\ntitle: \"{}\"\nupdated: {}\nrole: raw-capture\nmemory_type: {}\nconfidence: 0.85\n{}{}{}{}\n---\n\n# {}\n\n{}\n",
        title_str.replace('"', "'"),
        today,
        inferred_type,
        domains_yaml,
        tags_yaml,
        peer_yaml,
        entities_yaml,
        title_str,
        trimmed
    );
    fs::write(&full, md)?;

    // Append to log.md
    let log_path = root.join("log.md");
    let log_line = format!("- **{}** · `{}` · {}\n", today, clean_rel, title_str);
    if log_path.exists() {
        let mut prev = fs::read_to_string(&log_path)?;
        if !prev.ends_with('\n') {
            prev.push('\n');
        }
        prev.push_str(&log_line);
        fs::write(&log_path, prev)?;
    } else {
        fs::write(&log_path, format!("# Brain Log\n\n{}", log_line))?;
    }

    let _ = sync_vault(root)?;
    let id = clean_rel.trim_end_matches(".md").to_string();
    Ok(CaptureOutcome {
        ok: true,
        action: "added".to_string(),
        id,
        path: clean_rel,
        domain: dom.to_string(),
        title: title_str,
        memory_type: inferred_type,
        entities,
        merged_into: None,
    })
}

pub fn upsert_conclusion(
    root: &Path,
    peer_id: &str,
    statement: &str,
    category: &str,
    confidence: f64,
    evidence_refs: &[String],
) -> Result<ConclusionItem, BrainError> {
    let conn = open_db(root)?;
    let peer = if peer_id.trim().is_empty() { "user" } else { peer_id.trim() }.to_lowercase();
    let stmt_clean = statement.trim();
    if stmt_clean.is_empty() {
        return Err(BrainError::BadInput("conclusion statement cannot be empty".into()));
    }
    let id_input = format!("{}::{}", peer, normalize_text(stmt_clean));
    let id = sha256_hex(&id_input).chars().take(16).collect::<String>();
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let refs_json = serde_json::to_string(evidence_refs).unwrap_or_else(|_| "[]".to_string());
    let conf = confidence.clamp(0.05, 1.0);

    conn.execute(
        "INSERT INTO conclusions (id, peer_id, statement, category, confidence, evidence_refs, status, updated)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7)
         ON CONFLICT(id) DO UPDATE SET
            statement=excluded.statement,
            category=excluded.category,
            confidence=MAX(conclusions.confidence, excluded.confidence),
            evidence_refs=excluded.evidence_refs,
            updated=excluded.updated",
        params![id, peer, stmt_clean, category, conf, refs_json, today],
    )?;

    Ok(ConclusionItem {
        id,
        peer_id: peer,
        statement: stmt_clean.to_string(),
        category: category.to_string(),
        confidence: conf,
        evidence_refs: evidence_refs.to_vec(),
        status: "active".to_string(),
        updated: today,
    })
}

pub fn list_conclusions(root: &Path, peer_id: Option<&str>) -> Result<Vec<ConclusionItem>, BrainError> {
    let conn = open_db(root)?;
    let mut out = Vec::new();
    let sql = if peer_id.is_some() {
        "SELECT id, peer_id, statement, category, confidence, evidence_refs, status, updated
         FROM conclusions WHERE peer_id = ?1 AND status = 'active'
         ORDER BY confidence DESC, updated DESC"
    } else {
        "SELECT id, peer_id, statement, category, confidence, evidence_refs, status, updated
         FROM conclusions WHERE status = 'active'
         ORDER BY confidence DESC, updated DESC"
    };
    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<ConclusionItem> {
        let refs_str: String = r.get(5)?;
        let refs: Vec<String> = serde_json::from_str(&refs_str).unwrap_or_default();
        Ok(ConclusionItem {
            id: r.get(0)?,
            peer_id: r.get(1)?,
            statement: r.get(2)?,
            category: r.get(3)?,
            confidence: r.get(4)?,
            evidence_refs: refs,
            status: r.get(6)?,
            updated: r.get(7)?,
        })
    };

    if let Some(p) = peer_id {
        let rows = stmt.query_map(params![p.trim().to_lowercase()], map_row)?;
        for r in rows {
            out.push(r?);
        }
    } else {
        let rows = stmt.query_map([], map_row)?;
        for r in rows {
            out.push(r?);
        }
    }
    Ok(out)
}

pub fn build_peer_representation(
    root: &Path,
    snapshot: &BrainSnapshot,
    peer_id: &str,
) -> Result<PeerRepresentation, BrainError> {
    let peer_norm = if peer_id.trim().is_empty() { "user" } else { peer_id.trim() }.to_lowercase();
    let mut conclusions = list_conclusions(root, Some(&peer_norm))?;

    // Also derive live conclusions from core/profile.md and core/principles.md if peer is "user"
    if peer_norm == "user" {
        for node in &snapshot.nodes {
            if node.visibility == "private" || node.visibility == "untrusted" {
                continue;
            }
            if node.role == "profile" || node.role == "principles" {
                if let Some(doc) = snapshot.docs.get(&node.id) {
                    for line in doc.body.lines() {
                        let t = line.trim();
                        if t.starts_with("- ") && t.len() > 8 && t.len() < 220 {
                            let clean = t.trim_start_matches("- ").trim();
                            if !clean.starts_with('[') || clean.starts_with("[ACTIVE]") {
                                let cat = if node.role == "profile" { "preference" } else { "constraint" };
                                if !conclusions.iter().any(|c| c.statement == clean) {
                                    conclusions.push(ConclusionItem {
                                        id: sha256_hex(clean).chars().take(12).collect(),
                                        peer_id: peer_norm.clone(),
                                        statement: clean.to_string(),
                                        category: cat.to_string(),
                                        confidence: 0.92,
                                        evidence_refs: vec![node.path.clone()],
                                        status: "active".to_string(),
                                        updated: node.updated.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut recent_experiences = Vec::new();
    let mut domain_set = HashSet::new();
    for node in &snapshot.nodes {
        if node.visibility == "private" || node.visibility == "untrusted" || node.validity == "rejected" {
            continue;
        }
        let matches_peer = node.peer.as_deref() == Some(peer_norm.as_str())
            || node.entities.iter().any(|e| e == &peer_norm)
            || (peer_norm == "user" && node.memory_type == "experience");
        if matches_peer {
            if node.memory_type == "experience" && recent_experiences.len() < 10 {
                recent_experiences.push(format!("{} ({})", node.path, node.updated));
            }
            if !node.cluster.is_empty() && node.cluster != "raw" && node.cluster != "core" {
                domain_set.insert(node.cluster.clone());
            }
        }
    }
    let mut domains: Vec<String> = domain_set.into_iter().collect();
    domains.sort();
    conclusions.truncate(20);

    let summary = format!(
        "Peer '{}' · {} active conclusions · {} recent experiences · {} domains",
        peer_norm,
        conclusions.len(),
        recent_experiences.len(),
        domains.len()
    );

    Ok(PeerRepresentation {
        peer_id: peer_norm,
        summary,
        conclusions,
        recent_experiences,
        domains,
        contradiction_alerts: Vec::new(),
    })
}
