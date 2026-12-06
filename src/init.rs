use crate::db::sync_vault;
use chrono::Utc;
use std::fs;
use std::path::Path;

pub fn init_vault(root: &Path, lang: &str) -> Result<(), String> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    for dir in [
        "core",
        "domains/01-main",
        "raw/captures",
        "tasks",
        ".ohmybrain",
        ".agents/skills/ohmybrain",
    ] {
        fs::create_dir_all(root.join(dir)).map_err(|e| e.to_string())?;
    }

    let skill_md = include_str!("../skills/ohmybrain/SKILL.md");
    write_if_missing(&root.join(".agents/skills/ohmybrain/SKILL.md"), skill_md)?;

    let agents_md = "# OhMyBrain Vault\n\nUse the `ohmybrain` skill (`.agents/skills/ohmybrain/SKILL.md`) and MCP tools (`brain_context`, `brain_search`, `brain_edit`, `brain_capture`, `brain_task`, `brain_receipt`).\n";
    write_if_missing(&root.join("AGENTS.md"), agents_md)?;

    let cfg = format!(
        r#"{{
  "name": "ohmybrain",
  "lang": "{}",
  "staleDays": 14,
  "domainMeta": {{
    "01-main": {{ "short": "Main", "label": "01 · Main Workspace", "region": "Prefrontal" }}
  }}
}}
"#,
        lang
    );
    write_if_missing(&root.join("brain.config.json"), &cfg)?;

    let handoff = format!(
        r#"---
title: "Session Handoff"
updated: {}
role: handoff
---

# Latest Session Handoff

> Read this first when resuming across days or switching AI clients.

## Next Actions

1. Review [[domains/01-main/STATE]] and [[domains/01-main/DECISIONS]].
"#,
        today
    );
    write_if_missing(&root.join("core/handoff.md"), &handoff)?;

    let principles = format!(
        r#"---
title: "Core Principles"
updated: {}
role: principles
---

# Core Principles

- **Local-First & Fast:** SQLite FTS5 + 1-hop graph expansion, zero cloud dependency.
- **Token-Budgeted Context:** Compile isolated briefs with `maxTokens` and mandatory citations.
- **Safe Concurrency:** Use SHA-256 optimistic locking for edits and revisions for tasks.
- **Privacy First:** `visibility: private` notes never enter agent search or compiled context.
"#,
        today
    );
    write_if_missing(&root.join("core/principles.md"), &principles)?;

    let profile = format!(
        r#"---
title: "Profile & Preferences"
updated: {}
role: profile
---

# Profile

- Language: `{}`
- Style: Direct, concise, technical.
"#,
        today, lang
    );
    write_if_missing(&root.join("core/profile.md"), &profile)?;

    let state = format!(
        r#"---
title: "01 · Main — State"
updated: {}
role: state
---

# 01 · Main — Current State

Initialized `ohmybrain` vault. See [[domains/01-main/PLAYBOOK]] and [[domains/01-main/DECISIONS]].
"#,
        today
    );
    write_if_missing(&root.join("domains/01-main/STATE.md"), &state)?;

    let playbook = format!(
        r#"---
title: "01 · Main — Playbook"
updated: {}
role: playbook
---

# 01 · Main — Playbook

- Use `brain_context` before starting work on a domain.
- Record rejected approaches in [[domains/01-main/DECISIONS]] with `[REJECTED]`.
"#,
        today
    );
    write_if_missing(&root.join("domains/01-main/PLAYBOOK.md"), &playbook)?;

    let decisions = format!(
        r#"---
title: "01 · Main — Decisions"
updated: {}
role: decisions
---

# 01 · Main — Decision Log

## Active Decisions

- [ACTIVE] **{} · Rust Cognitive Core:** Powered by `ohmybrain` (SQLite FTS5 + 1-hop graph + 3D Cortex).
"#,
        today, today
    );
    write_if_missing(&root.join("domains/01-main/DECISIONS.md"), &decisions)?;

    let index = format!(
        "---\ntitle: \"Brain Index\"\nupdated: {}\n---\n\n# Brain Index\n\n- [[core/handoff]]\n- [[core/principles]]\n- [[domains/01-main/STATE]]\n",
        today
    );
    write_if_missing(&root.join("index.md"), &index)?;

    let log = format!("# Brain Log\n\n- **{}** · Initialized `ohmybrain` vault.\n", today);
    write_if_missing(&root.join("log.md"), &log)?;

    sync_vault(root).map_err(|e| e.to_string())?;
    Ok(())
}

fn write_if_missing(path: &Path, content: &str) -> Result<(), String> {
    if !path.exists() {
        fs::write(path, content).map_err(|e| e.to_string())?;
    }
    Ok(())
}
