use crate::init::init_vault;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn default_vault_path(explicit_root: &Path, root_was_default: bool) -> PathBuf {
    if !root_was_default {
        return explicit_root.canonicalize().unwrap_or_else(|_| explicit_root.to_path_buf());
    }
    if explicit_root.join("brain.config.json").exists() {
        return explicit_root.canonicalize().unwrap_or_else(|_| explicit_root.to_path_buf());
    }
    if let Some(home) = home_dir() {
        return home.join("ohmybrain-vault");
    }
    explicit_root.to_path_buf()
}

fn merge_json_mcp(cfg_path: &Path, exe: &str, vault_str: &str) -> Result<bool, String> {
    let mut root_val: Value = if cfg_path.exists() {
        let raw = fs::read_to_string(cfg_path).map_err(|e| e.to_string())?;
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw).map_err(|e| format!("JSON parse error in {}: {}", cfg_path.display(), e))?
        }
    } else {
        json!({})
    };

    let Some(obj) = root_val.as_object_mut() else {
        return Err(format!("{} is not a JSON object", cfg_path.display()));
    };
    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers_obj) = servers.as_object_mut() else {
        return Err(format!("mcpServers in {} is not an object", cfg_path.display()));
    };

    servers_obj.insert(
        "ohmybrain".to_string(),
        json!({
            "command": exe,
            "args": ["--root", vault_str, "mcp"]
        }),
    );

    let pretty = serde_json::to_string_pretty(&root_val).map_err(|e| e.to_string())?;
    fs::write(cfg_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    Ok(true)
}

fn merge_opencode_mcp(cfg_path: &Path, exe: &str, vault_str: &str) -> Result<bool, String> {
    let mut root_val: Value = if cfg_path.exists() {
        let raw = fs::read_to_string(cfg_path).map_err(|e| e.to_string())?;
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw).map_err(|e| format!("JSON parse error in {}: {}", cfg_path.display(), e))?
        }
    } else {
        json!({})
    };

    let Some(obj) = root_val.as_object_mut() else {
        return Err(format!("{} is not a JSON object", cfg_path.display()));
    };
    let mcp = obj.entry("mcp").or_insert_with(|| json!({}));
    let Some(mcp_obj) = mcp.as_object_mut() else {
        return Err(format!("mcp in {} is not an object", cfg_path.display()));
    };
    let servers = mcp_obj.entry("servers").or_insert_with(|| json!({}));
    let Some(servers_obj) = servers.as_object_mut() else {
        return Err(format!("mcp.servers in {} is not an object", cfg_path.display()));
    };

    servers_obj.insert(
        "ohmybrain".to_string(),
        json!({
            "type": "local",
            "command": [exe, "--root", vault_str, "mcp"]
        }),
    );

    let pretty = serde_json::to_string_pretty(&root_val).map_err(|e| e.to_string())?;
    fs::write(cfg_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    Ok(true)
}

fn write_opencode_plugin(plugin_path: &Path, exe: &str, vault_str: &str) -> Result<(), String> {
    let exe_js = serde_json::to_string(exe).unwrap_or_else(|_| "\"ohmybrain\"".into());
    let vault_js = serde_json::to_string(vault_str).unwrap_or_else(|_| "\".\"".into());
    let js = format!(
        r#"// ohmybrain: OpenCode 1.x & 2.x proactive context hook plugin
import {{ execFile }} from "node:child_process";

const EXE = {exe_js};
const VAULT = {vault_js};
const TIMEOUT = process.platform === "win32" ? 15000 : 5000;

function fetchContext() {{
  return new Promise((resolve) => {{
    try {{
      execFile(
        EXE,
        ["--root", VAULT, "hook", "session-start"],
        {{ timeout: TIMEOUT, maxBuffer: 2 * 1024 * 1024, windowsHide: true }},
        (err, stdout) => {{
          resolve(err ? "" : String(stdout || "").trim());
        }}
      );
    }} catch {{
      resolve("");
    }}
  }});
}}

async function OhMyBrain1x() {{
  let cached = null;
  return {{
    "experimental.chat.system.transform": async (_input, output) => {{
      if (cached === null) cached = await fetchContext();
      if (cached && Array.isArray(output?.system)) output.system.push(cached);
    }},
  }};
}}

async function setup(ctx) {{
  const cache = new Map();
  const ensure = async (id) => {{
    if (!id || cache.has(id)) return;
    cache.set(id, await fetchContext());
  }};
  try {{
    await ctx.session.hook("prompt", async (ev) => {{
      await ensure(ev?.sessionID);
    }});
  }} catch {{}}
  try {{
    await ctx.session.hook("context", async (ev) => {{
      const txt = cache.get(ev?.sessionID);
      if (txt && Array.isArray(ev?.system)) {{
        ev.system.push({{ type: "text", text: txt }});
      }}
    }});
  }} catch {{}}
  return async () => {{ cache.clear(); }};
}}

export default {{ id: "ohmybrain", server: OhMyBrain1x, setup }};
"#
    );
    if let Some(p) = plugin_path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(plugin_path, js).map_err(|e| e.to_string())
}

fn merge_codex_toml(cfg_path: &Path, exe: &str, vault_str: &str) -> Result<bool, String> {
    if !cfg_path.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(cfg_path).map_err(|e| e.to_string())?;
    if raw.contains("[mcp_servers.ohmybrain]") {
        return Ok(false);
    }
    let exe_esc = exe.replace('\\', "\\\\");
    let vault_esc = vault_str.replace('\\', "\\\\");
    let block = format!(
        "\n[mcp_servers.ohmybrain]\ncommand = \"{}\"\nargs = [\"--root\", \"{}\", \"mcp\"]\n",
        exe_esc, vault_esc
    );
    let mut updated = raw;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&block);
    fs::write(cfg_path, updated).map_err(|e| e.to_string())?;
    Ok(true)
}

fn upsert_global_rule(path: &Path, vault_str: &str) -> Result<bool, String> {
    let start_mark = "<!-- ohmybrain:start -->";
    let end_mark = "<!-- ohmybrain:end -->";
    let block = format!(
        "{}\n## OhMyBrain (Proactive Memory)\nAlways use `ohmybrain` MCP (`brain_context`, `brain_search`, `brain_capture`, `brain_edit`, `brain_receipt`) proactively without waiting to be asked (vault: `{}`).\n- On session start or any personal/project question (e.g. user's name, preferences, active projects), call `brain_context` or `brain_search` BEFORE answering.\n- Whenever the user states a name, favorite language, or permanent preference, immediately update `core/profile.md` with `brain_edit`; for general facts/decisions use `brain_capture` or `brain_edit` without asking.\n- Never re-propose `[REJECTED]` decisions or expose `visibility: private` notes.\n{}\n",
        start_mark, vault_str, end_mark
    );

    let existing = if path.exists() {
        fs::read_to_string(path).map_err(|e| e.to_string())?
    } else {
        String::new()
    };

    let updated = if let (Some(s), Some(e)) = (existing.find(start_mark), existing.find(end_mark)) {
        let mut out = String::new();
        out.push_str(&existing[..s]);
        out.push_str(&block);
        let after = &existing[e + end_mark.len()..];
        out.push_str(after.trim_start_matches('\n'));
        out
    } else if existing.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{}", existing.trim_end(), block)
    };

    fs::write(path, updated).map_err(|e| e.to_string())?;
    Ok(true)
}

fn merge_session_start_hook(cfg_path: &Path, exe: &str, vault_str: &str) -> Result<bool, String> {
    if !cfg_path.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(cfg_path).map_err(|e| e.to_string())?;
    if raw.contains("hook session-start") {
        return Ok(false);
    }
    let mut root_val: Value = if raw.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&raw).map_err(|e| e.to_string())?
    };
    let Some(obj) = root_val.as_object_mut() else {
        return Ok(false);
    };
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks_obj) = hooks.as_object_mut() else {
        return Ok(false);
    };
    let ss = hooks_obj.entry("SessionStart").or_insert_with(|| json!([]));
    let Some(ss_arr) = ss.as_array_mut() else {
        return Ok(false);
    };
    let cmd = format!("\"{}\" --root \"{}\" hook session-start", exe, vault_str);
    ss_arr.push(json!({
        "hooks": [{
            "name": "ohmybrain-session-start",
            "type": "command",
            "command": cmd,
            "timeout": 5000
        }]
    }));
    let pretty = serde_json::to_string_pretty(&root_val).map_err(|e| e.to_string())?;
    fs::write(cfg_path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn run_setup(vault_root: &Path, lang: &str) -> Result<(), String> {
    if !vault_root.exists() {
        fs::create_dir_all(vault_root).map_err(|e| e.to_string())?;
        println!("Created vault directory -> {}", vault_root.display());
    }
    if !vault_root.join("brain.config.json").exists() {
        init_vault(vault_root, lang)?;
        println!("Initialized vault -> {}", vault_root.display());
    }

    let skill_md = include_str!("../skills/ohmybrain/SKILL.md");
    let vault_skill = vault_root.join(".agents/skills/ohmybrain/SKILL.md");
    if let Some(p) = vault_skill.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&vault_skill, skill_md).map_err(|e| e.to_string())?;
    println!("[OK] Vault skill -> {}", vault_skill.display());

    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "ohmybrain".into());
    let vault_str = vault_root
        .canonicalize()
        .unwrap_or_else(|_| vault_root.to_path_buf())
        .display()
        .to_string();

    if let Some(home) = home_dir() {
        // 1. Install SKILL.md to detected agent skill roots
        let skill_roots = [
            home.join(".agents/skills"),
            home.join(".gemini/skills"),
            home.join(".gemini/antigravity/skills"),
            home.join(".claude/skills"),
            home.join(".codex/skills"),
            home.join(".kiro/skills"),
        ];
        for root_dir in skill_roots {
            if root_dir.parent().map(|p| p.exists()).unwrap_or(false) || root_dir.exists() {
                let target_dir = root_dir.join("ohmybrain");
                if fs::create_dir_all(&target_dir).is_ok() {
                    let dest = target_dir.join("SKILL.md");
                    if fs::write(&dest, skill_md).is_ok() {
                        println!("[OK] Global skill -> {}", dest.display());
                    }
                }
            }
        }

        // 2. Register MCP server in detected JSON configs
        let mut json_targets = vec![
            home.join(".claude.json"),
            home.join(".gemini/settings.json"),
            home.join(".gemini/antigravity/mcp_config.json"),
            home.join(".cursor/mcp.json"),
            home.join(".codeium/windsurf/mcp_config.json"),
        ];
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            json_targets.push(appdata.join("Claude/claude_desktop_config.json"));
        }

        for cfg in json_targets {
            let should_write = cfg.exists() || cfg.parent().map(|p| p.exists()).unwrap_or(false);
            if should_write {
                match merge_json_mcp(&cfg, &exe, &vault_str) {
                    Ok(true) => println!("[OK] MCP registered -> {}", cfg.display()),
                    Ok(false) => {}
                    Err(e) => eprintln!("[WARN] Skipped {}: {}", cfg.display(), e),
                }
            }
        }

        // 3. Register MCP server in Codex TOML if present
        let codex_toml = home.join(".codex/config.toml");
        if codex_toml.exists() {
            match merge_codex_toml(&codex_toml, &exe, &vault_str) {
                Ok(true) => println!("[OK] MCP registered -> {}", codex_toml.display()),
                Ok(false) => println!("[OK] Codex MCP already present -> {}", codex_toml.display()),
                Err(e) => eprintln!("[WARN] Skipped {}: {}", codex_toml.display(), e),
            }
        }

        // 4. Register MCP server in Antigravity CLI (`agy mcp add`) if `agy` is available
        if let Ok(out) = std::process::Command::new("agy")
            .args(["mcp", "add", "ohmybrain", "--", &exe, "--root", &vault_str, "mcp"])
            .output()
        {
            if out.status.success() {
                println!("[OK] MCP registered -> Antigravity CLI (agy mcp)");
            }
        }

        // 5. Install proactive global rules (GEMINI.md, CLAUDE.md, CODEX AGENTS.md)
        for rule_rel in [".gemini/GEMINI.md", ".claude/CLAUDE.md", ".codex/AGENTS.md"] {
            let rp = home.join(rule_rel);
            if rp.parent().map(|p| p.exists()).unwrap_or(false) {
                match upsert_global_rule(&rp, &vault_str) {
                    Ok(true) => println!("[OK] Proactive rule -> {}", rp.display()),
                    Ok(false) => {}
                    Err(e) => eprintln!("[WARN] Rule {}: {}", rp.display(), e),
                }
            }
        }

        // 6. Register SessionStart hook in Gemini / Claude settings if present
        for hook_rel in [".gemini/settings.json", ".claude/settings.json"] {
            let hp = home.join(hook_rel);
            if let Ok(true) = merge_session_start_hook(&hp, &exe, &vault_str) {
                println!("[OK] SessionStart hook -> {}", hp.display());
            }
        }

        // 7. Full OpenCode integration (skill, MCP, AGENTS.md rule, plugin hook)
        let oc_dir = home.join(".config/opencode");
        if oc_dir.exists() {
            let oc_skill_dir = oc_dir.join("skills/ohmybrain");
            if fs::create_dir_all(&oc_skill_dir).is_ok() {
                let dest = oc_skill_dir.join("SKILL.md");
                if fs::write(&dest, skill_md).is_ok() {
                    println!("[OK] OpenCode skill -> {}", dest.display());
                }
            }
            let oc_json = oc_dir.join("opencode.json");
            match merge_opencode_mcp(&oc_json, &exe, &vault_str) {
                Ok(true) => println!("[OK] OpenCode MCP -> {}", oc_json.display()),
                Ok(false) => {}
                Err(e) => eprintln!("[WARN] OpenCode MCP: {}", e),
            }
            let oc_agents = oc_dir.join("AGENTS.md");
            if let Ok(true) = upsert_global_rule(&oc_agents, &vault_str) {
                println!("[OK] OpenCode rule -> {}", oc_agents.display());
            }
            let oc_plugin = oc_dir.join("plugins/ohmybrain.js");
            match write_opencode_plugin(&oc_plugin, &exe, &vault_str) {
                Ok(()) => println!("[OK] OpenCode plugin hook -> {}", oc_plugin.display()),
                Err(e) => eprintln!("[WARN] OpenCode plugin: {}", e),
            }
        }
    }

    println!("\nSetup complete! Start 3D Cortex with:\n  \"{}\" --root \"{}\" serve", exe, vault_str);
    Ok(())
}
