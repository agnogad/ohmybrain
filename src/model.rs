use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BrainConfig {
    pub name: String,
    pub lang: String,
    pub stale_days: u64,
    #[serde(default)]
    pub domain_meta: HashMap<String, DomainMetaConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DomainMetaConfig {
    pub short: Option<String>,
    pub label: Option<String>,
    pub region: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NodeDecisions {
    pub active: usize,
    pub superseded: usize,
    pub rejected: usize,
    pub hypothesis: usize,
    #[serde(default)]
    pub dead_end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedLink {
    pub target: String,
    pub relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    pub path: String,
    pub title: String,
    pub cluster: String,
    pub layer: String,
    pub role: String,
    pub priority: Option<String>,
    pub visibility: String,
    pub validity: String,
    pub memory_type: String,
    pub confidence: f64,
    pub entities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
    pub aliases: Vec<String>,
    pub feedback_score: f64,
    pub updated: String,
    pub mtime_ms: u64,
    pub sha256: String,
    pub words: usize,
    pub excerpt: String,
    pub domains: Vec<String>,
    pub tags: Vec<String>,
    pub freshness: f64,
    pub freshness_pct: u64,
    pub age_days: f64,
    pub is_stale: bool,
    pub decisions: NodeDecisions,
    pub links: Vec<String>,
    pub typed_links: Vec<TypedLink>,
    pub in_degree: usize,
    pub out_degree: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_severity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub source: String,
    pub target: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainInfo {
    pub id: String,
    pub short: String,
    pub label: String,
    pub region: String,
    pub node_count: usize,
    pub freshness_avg: u64,
    pub state_id: String,
    pub playbook_id: String,
    pub decisions_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DecisionStats {
    pub total: usize,
    pub active: usize,
    pub hypothesis: usize,
    pub superseded: usize,
    pub rejected: usize,
    #[serde(default)]
    pub dead_end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionItem {
    pub status: String,
    pub title: String,
    pub date: String,
    pub node_id: String,
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DecisionSummary {
    pub stats: DecisionStats,
    pub items: Vec<DecisionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokenLink {
    pub source: String,
    pub target: String,
    pub relation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub heading: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocContent {
    pub id: String,
    pub path: String,
    pub title: String,
    pub visibility: String,
    pub sha256: String,
    pub updated: String,
    pub body: String,
    pub raw: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BrainStats {
    pub total_nodes: usize,
    pub total_edges: usize,
    pub domains: usize,
    pub raw_count: usize,
    pub private_nodes: usize,
    pub tasks: usize,
}

#[derive(Debug, Clone)]
pub struct BrainSnapshot {
    pub root: std::path::PathBuf,
    pub config: BrainConfig,
    pub nodes: Vec<Node>,
    pub docs: HashMap<String, DocContent>,
    pub edges: Vec<Edge>,
    pub domains: Vec<DomainInfo>,
    pub decisions: DecisionSummary,
    pub broken_links: Vec<BrokenLink>,
    pub stats: BrainStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub path: String,
    pub title: String,
    pub cluster: String,
    pub layer: String,
    pub role: String,
    pub updated: String,
    pub freshness_pct: u64,
    pub memory_type: String,
    pub confidence: f64,
    pub entities: Vec<String>,
    pub score: f64,
    pub bm25: f64,
    pub graph_boost: f64,
    pub matched_terms: Vec<String>,
    pub via_graph: bool,
    pub best_section: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SinceTopItem {
    pub id: String,
    pub path: String,
    pub title: String,
    pub updated: String,
    pub cluster: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub query: String,
    pub terms: Vec<String>,
    pub elapsed_ms: f64,
    pub total_candidates: usize,
    pub omitted_count: usize,
    pub sort: String,
    pub hits: Vec<SearchHit>,
    pub since_top: Vec<SinceTopItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledSection {
    pub node_id: String,
    pub path: String,
    pub heading: String,
    pub role: String,
    pub tokens: usize,
    pub freshness_pct: u64,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledContext {
    pub markdown: String,
    pub used_tokens: usize,
    pub max_tokens: usize,
    pub domain: String,
    pub query: String,
    pub included_nodes: Vec<String>,
    pub included_sections: Vec<CompiledSection>,
    pub omitted_count: usize,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LintIssue {
    pub id: String,
    pub severity: String,
    pub kind: String,
    pub node_id: String,
    pub path: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LintSummary {
    pub total: usize,
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LintReport {
    pub score: u64,
    pub grade: String,
    pub freshness_avg: u64,
    pub summary: LintSummary,
    pub decisions: DecisionSummary,
    pub issues: Vec<LintIssue>,
    pub node_issue_map: HashMap<String, Vec<LintIssue>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub owner: String,
    pub domain: String,
    pub revision: i64,
    pub path: String,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SynapseEvent {
    pub id: String,
    pub timestamp: String,
    pub source: String,
    pub action: String,
    pub query: String,
    pub domain: String,
    pub tokens: Option<usize>,
    pub node_ids: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptItem {
    pub event_id: String,
    pub harness: String,
    pub session: String,
    pub summary: String,
    pub refs: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct SearchOptions<'a> {
    pub domain: Option<&'a str>,
    pub limit: usize,
    pub since: Option<&'a str>,
    pub until: Option<&'a str>,
    pub memory_type: Option<&'a str>,
    pub peer: Option<&'a str>,
    pub sort: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureOutcome {
    pub ok: bool,
    pub action: String,
    pub id: String,
    pub path: String,
    pub domain: String,
    pub title: String,
    pub memory_type: String,
    pub entities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_into: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConclusionItem {
    pub id: String,
    pub peer_id: String,
    pub statement: String,
    pub category: String,
    pub confidence: f64,
    pub evidence_refs: Vec<String>,
    pub status: String,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContradictionAlert {
    pub domain: String,
    pub node_a: String,
    pub node_b: String,
    pub shared_entities: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRepresentation {
    pub peer_id: String,
    pub summary: String,
    pub conclusions: Vec<ConclusionItem>,
    pub recent_experiences: Vec<String>,
    pub domains: Vec<String>,
    pub contradiction_alerts: Vec<ContradictionAlert>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReflectCluster {
    pub domain: String,
    pub anchor_entity: String,
    pub node_paths: Vec<String>,
    pub node_titles: Vec<String>,
    pub shared_entities: Vec<String>,
    pub draft_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReflectReport {
    pub clusters_found: usize,
    pub drafts_written: usize,
    pub conclusions_synthesized: usize,
    pub contradictions: Vec<ContradictionAlert>,
    pub clusters: Vec<ReflectCluster>,
}
