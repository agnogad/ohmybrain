<p align="center">
  <img src="docs/logo.svg" alt="OhMyBrain Logo" width="520" />
</p>

> **A Rust-powered, local-first Cognitive Operating System, SQLite FTS5 + Graph Engine, MCP Server & 3D Anatomical Cortex for AI coding agents.**  
> Zero cloud. Zero API keys. Zero Python or Node.js runtime required. Single standalone Rust binary (`rust-embed` + bundled SQLite) for **Windows, macOS, and Linux**.

<p align="center">
  <img src="docs/cortex.png" alt="OhMyBrain — 3D Anatomical Cortex" width="100%" />
</p>

[![License: MIT](https://img.shields.io/badge/License-MIT-d2c1a3.svg)](./LICENSE)
[![Rust: 2021](https://img.shields.io/badge/Rust-2021%20Edition-orange.svg)](https://www.rust-lang.org/)
[![MCP: Stdio JSON-RPC 2.0](https://img.shields.io/badge/MCP-Stdio%20JSON--RPC%202.0-blue.svg)](#mcp-server-ohmybrain-mcp)
[![3D Cortex: Three.js WebGL](https://img.shields.io/badge/3D%20Cortex-Axum%20%2B%20SSE-lightgrey.svg)](#3d-cortex-web-viewer)

---

## Why OhMyBrain

**OhMyBrain** combines the data-safety and durability of multi-agent memory systems with sub-millisecond hybrid retrieval, strict token-budgeted context compilation, and a live 3D WebGL cortex:

| Capability | Passive `.md` Vault | **OhMyBrain (Rust)** |
| :--- | :--- | :--- |
| **Storage & Indexing** | Full-folder re-reads on every query | **Incremental SQLite + FTS5** (`SHA-256` change tracking) |
| **Retrieval** | Naive substring grep | **Hybrid Okapi BM25 + 1-Hop `[[wikilink]]` Graph Expansion + Biological Freshness** |
| **Context Protection** | Prompt bloat & cross-project bleed | **Token-Budgeted Context Compiler** (`maxTokens` cap + `[source: path#section, updated]` citations) |
| **Privacy & Rejection Isolation** | All files exposed equally | **`visibility: private` / `untrusted` & `validity: rejected` exclusion** from FTS5, search & context |
| **Concurrency Safety** | Silent overwrites | **SHA-256 optimistic locking** (`edit` & Web UI) + **revision-tracked tasks** (`--evidence-ref`) |
| **Session Continuity** | Unverified chat summaries | **Idempotent `receipt` & `recap`** + **`feedback`** retrieval tuning (`ok`/`wrong`/`stale`) |
| **Live Sync** | Manual restart/refresh | **OS-native `notify` watcher** (inotify/FSEvents/Win32, 0 polling) -> SSE `brain-updated` |
| **Decision Lifecycle** | Stale rules linger unnoticed | **`[ACTIVE]` / `[HYPOTHESIS]` / `[SUPERSEDED]` / `[REJECTED]`** tracking + **0–100 Anti-Rot `lint`** |
| **Agent Integration** | Manual copy-paste | **Built-in Stdio MCP Server** (6 tools) with **Live SSE Synapse** pulses |
| **Self-Updating** | Manual git pull | **`ohmybrain update`** (GitHub Releases + SHA-256 verification) |

---

## 60-Second Quickstart

### Build from Source (Rust 1.75+)

```bash
git clone https://github.com/agnogad/ohmybrain.git
cd ohmybrain
cargo build --release
```

The single binary is at `target/release/ohmybrain` (with bundled SQLite + static `web/` assets).

### One-Command Setup (Windows / macOS / Linux)

```bash
# Auto-creates ~/ohmybrain-vault (if missing), installs SKILL.md,
# and registers MCP in Claude Code, Gemini/Antigravity, Codex, Cursor & Windsurf
./target/release/ohmybrain setup --lang en

# Start the 3D Cortex viewer (http://127.0.0.1:4173 — assets are embedded in the binary)
./target/release/ohmybrain --root ~/ohmybrain-vault serve --port 4173
```

---

## Visual Architecture

### Architectural Memory Strata (`M` key)
<p align="center">
  <img src="docs/strata.png" alt="OhMyBrain — 3D Architectural Memory Strata" width="100%" />
</p>

### Live Token-Budgeted Context Compiler & Health Radar (`H` key)
<p align="center">
  <img src="docs/compiler.png" alt="OhMyBrain — Live Context Compiler and Health Radar" width="100%" />
</p>

---

## CLI Reference

```bash
ohmybrain --root <VAULT_PATH> <COMMAND>
```

| Command | Description |
| :--- | :--- |
| `init [--lang tr\|en]` | Initialize `core/`, `domains/`, `raw/captures/`, `tasks/`, and `brain.config.json` |
| `sync` | Incrementally sync Markdown files into `.ohmybrain/index.db` (SQLite FTS5) |
| `search <query> [--domain <slug>] [--limit N] [--json]` | Hybrid BM25 + 1-hop graph search |
| `context [--domain <slug>] [--query <q>] [--max-tokens 1400] [--include-raw] [--json]` | Compile token-budgeted, source-cited context brief |
| `lint [--json]` | Anti-rot diagnostics (`0–100` score, broken links, stale states, orphans, contradictions) |
| `capture <text> [--domain <slug>] [--title <t>]` | Write an immutable note to `raw/captures/` and append to `log.md` |
| `edit <path> --old <str> --new <str> [--expected-sha256 <hash>]` | Unique-target edit with optional SHA-256 conflict detection |
| `task create\|update\|list` | Create or update revision-tracked tasks (`--expected-revision`, `--evidence-ref`) |
| `receipt --event-id <id> --summary <s>` | Submit an idempotent source-linked session receipt |
| `recap [--days 7] [--json]` | Show source-linked session receipts |
| `feedback <path> <ok\|wrong\|stale>` | Tune future search ranking for a note |
| `setup [--lang en\|tr]` | Auto-create vault if missing, install [`SKILL.md`](./skills/ohmybrain/SKILL.md) & register MCP across clients |
| `compact [--max-chars 4000]` | Archive older `handoff.md` / `log.md` entries verbatim into `archive/YYYY-MM.md` (`visibility: private`) |
| `audit [--json]` | Detect near-duplicate notes, staleness, rejected entries & broken links |
| `doctor [--json]` | Check SQLite/FTS5 index, installed skills, MCP clients & 7d receipts |
| `mcp [--viewer-port 4173]` | Run stdio JSON-RPC 2.0 MCP server (9 tools) |
| `serve [--port 4173] [--web-dir <path>]` | Start HTTP + SSE 3D Cortex server |
| `update [--check]` | Check for or install the latest GitHub Release with SHA-256 verification |

---

## MCP Server (`ohmybrain mcp`)

Works with Antigravity, Claude Code, Cursor, Windsurf, Codex, and any stdio MCP client:

```json
{
  "mcpServers": {
    "ohmybrain": {
      "command": "/path/to/ohmybrain",
      "args": ["--root", "/path/to/your-vault", "mcp"]
    }
  }
}
```

### Exposed Tools (15)
1. **`brain_search`** — Multi-signal hybrid search: BM25 + char-trigram fuzzy + 2-hop entity/wikilink graph + RRF + temporal (`since`/`until`), `memoryType`, and `peer` filtering (`aliases` & `feedback` tuned; excludes `private`/`untrusted`/`rejected`)
2. **`brain_context`** — Token-budgeted (`250–8000` tokens), domain-isolated, source-cited markdown brief (`[kapsam:]` / `[scope:]` filtered + active peer conclusions)
3. **`brain_section`** — Fetch full markdown for a note or heading section (progressive disclosure)
4. **`brain_capture`** — Smart capture into `raw/captures/` with deduplication/merge (`auto` | `update` | `force`), `memoryType` inference, and entity extraction
5. **`brain_lint`** — 0–100 health score & anti-rot diagnostics (ignores code-block syntax examples)
6. **`brain_edit`** — SHA-256 optimistic-lock note editing
7. **`brain_task`** — Revision-tracked task creation & status updates with `evidenceRefs` verification
8. **`brain_receipt`** — Idempotent source-linked session receipt
9. **`brain_recap`** — List source-linked session receipts over the last N days
10. **`brain_feedback`** — Record retrieval feedback (`ok` | `wrong` | `stale`)
11. **`brain_audit`** — Detect near-duplicate notes, staleness, rejected entries & broken links
12. **`brain_compact`** — Archive older `handoff.md` / `log.md` entries verbatim into private monthly archives
13. **`brain_dream`** — Deterministic offline consolidation of raw captures by domain
14. **`brain_peer`** — Honcho-style peer representation & dialectic conclusions (`user`, `agent:...`)
15. **`brain_reflect`** — Hindsight + Honcho reflection: entity clustering, contradiction detection & peer conclusion synthesis

Every MCP tool call fires a non-blocking `POST /api/synapse` pulse to the local 3D Cortex viewer (`127.0.0.1:4173`), lighting up the exact nodes accessed by the agent in real time.

---

## 3D Cortex Web Viewer

Powered by Rust `axum` + SSE (`/api/events`) and Three.js (`web/`):
- `GET /api/graph` — Full node/edge graph, domain metadata, decision stats, health score
- `GET /api/search` — Hybrid BM25 + 1-hop graph search
- `GET /api/context` — Live token-budgeted context compilation
- `GET /api/lint` — Detailed anti-rot diagnostics
- `GET / PUT /api/file` — Read and save Markdown notes (with optional `expectedSha256`)
- `POST /api/capture` — Quick capture into `raw/captures/`
- `POST /api/domain` — Scaffold a new domain (`STATE.md`, `PLAYBOOK.md`, `DECISIONS.md`)
- `GET /api/tasks` — List revision-tracked tasks
- `GET /api/peer` — Peer representation & dialectic conclusions
- `GET / POST /api/reflect` — Entity clustering, contradiction detection & conclusion synthesis
- `POST /api/synapse` — Trigger live 3D cortical wave over SSE

---

## Auto-Update

Check or install updates from GitHub Releases:

```bash
ohmybrain update --check   # Check if a newer release is available
ohmybrain update           # Download platform binary, verify SHA-256, and replace in-place
```

`ohmybrain serve` also checks for updates at most once every 24 hours (cached in `.ohmybrain/update-check.json`) and prints a single-line notice if a newer release exists.

---

## Acknowledgments

- Visual 3D Cortex frontend & Memory Strata / Context Compiler concepts inspired by [brain-os](https://github.com/onuracar-dev/brain-os).
- Privacy isolation, SHA-256 optimistic locking, and revision-tracked task semantics inspired by `beyin` v3.

## License

[MIT](./LICENSE)
