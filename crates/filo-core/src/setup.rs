//! Guided auto-setup: detect the project goal/stack and the AI agents present,
//! configure integrations and MCP, and report what is automatic now versus the
//! one manual step left. Everything written is project-local and reversible.

use std::path::Path;

use anyhow::Result;
use serde_json::{json, Value};

use crate::store::Store;
use crate::{export, integrate};

const MCP_SERVER: &str = include_str!("../../../mcp-server/server.mjs");
const WRAPPER_BASH: &str = include_str!("../../../hooks/filo.bash.sh");
const WRAPPER_FISH: &str = include_str!("../../../hooks/filo.fish");
const WRAPPER_PS1: &str = include_str!("../../../hooks/filo.ps1");

/// An AI agent detected in the repo or on PATH.
pub struct DetectedAgent {
    /// Integration key passed to [`crate::integrate`].
    pub agent: &'static str,
    /// Why it was detected (directory, file, or CLI on PATH).
    pub evidence: String,
}

/// Outcome of guided auto-setup.
pub struct SetupReport {
    /// Goal detected from the repo and applied (if the manifest had none).
    pub goal: Option<String>,
    /// Detected project stack.
    pub stack: Vec<String>,
    /// Agents detected and configured.
    pub agents: Vec<DetectedAgent>,
    /// What is now automatic.
    pub automatic: Vec<String>,
    /// The manual actions still left (with exact commands).
    pub manual: Vec<String>,
}

fn on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path) {
        if dir.join(name).is_file() {
            return true;
        }
        #[cfg(windows)]
        if dir.join(format!("{name}.exe")).is_file() {
            return true;
        }
    }
    false
}

/// Detect a one-line project goal from Cargo.toml, package.json, or README.
pub fn detect_goal(root: &Path) -> Option<String> {
    if let Ok(cargo) = std::fs::read_to_string(root.join("Cargo.toml")) {
        for line in cargo.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("description") {
                if let Some(v) = rest.split_once('=').map(|(_, v)| v.trim()) {
                    let v = v.trim_matches('"').trim();
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    if let Ok(pkg) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&pkg) {
            if let Some(d) = v.get("description").and_then(|d| d.as_str()) {
                if !d.trim().is_empty() {
                    return Some(d.trim().to_string());
                }
            }
        }
    }
    if let Ok(readme) = std::fs::read_to_string(root.join("README.md")) {
        for line in readme.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with('>') || t.starts_with("![") {
                continue;
            }
            return Some(t.chars().take(160).collect());
        }
    }
    None
}

/// Detect AI agents from project directories/files and CLIs on PATH.
pub fn detect_agents(root: &Path) -> Vec<DetectedAgent> {
    let mut out = Vec::new();
    let mut push = |agent: &'static str, evidence: String| {
        out.push(DetectedAgent { agent, evidence });
    };
    if root.join(".claude").is_dir() {
        push("claude-code", ".claude/ directory".to_string());
    } else if on_path("claude") {
        push("claude-code", "claude CLI on PATH".to_string());
    }
    if root.join(".codex").is_dir() || root.join("AGENTS.md").is_file() {
        push("codex", ".codex/ or AGENTS.md".to_string());
    } else if on_path("codex") {
        push("codex", "codex CLI on PATH".to_string());
    }
    if root.join(".cursor").is_dir() {
        push("cursor", ".cursor/ directory".to_string());
    } else if on_path("cursor") {
        push("cursor", "cursor CLI on PATH".to_string());
    }
    if root.join(".aider.conf.yml").is_file() || root.join("CONVENTIONS.md").is_file() {
        push("aider", ".aider.conf.yml or CONVENTIONS.md".to_string());
    } else if on_path("aider") {
        push("aider", "aider CLI on PATH".to_string());
    }
    out
}

/// Detect the user's shell and return the exact one-liner to enable capture.
pub fn shell_one_liner(store: &Store) -> Option<String> {
    let shell_dir = store.filo_dir().join("shell");
    let shell = std::env::var("SHELL").ok();
    let name = shell
        .as_deref()
        .and_then(|s| Path::new(s).file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let (file, prefix) = match name.as_str() {
        "bash" | "zsh" => ("filo.bash.sh", ". "),
        "fish" => ("filo.fish", "source "),
        _ => {
            if cfg!(windows) || std::env::var_os("PSModulePath").is_some() {
                ("filo.ps1", ". ")
            } else {
                ("filo.bash.sh", ". ")
            }
        }
    };
    let path = shell_dir.join(file);
    Some(format!("{prefix}{}", path.display()))
}

fn write_mcp_config(path: &Path, server: &Path) -> Result<()> {
    let mut v: Value = if path.is_file() {
        serde_json::from_str(&std::fs::read_to_string(path)?)?
    } else {
        json!({})
    };
    let obj = v
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("{} is not a JSON object", path.display()))?;
    let servers = obj.entry("mcpServers").or_insert(json!({}));
    if let Some(map) = servers.as_object_mut() {
        map.insert(
            "filo".to_string(),
            json!({ "command": "node", "args": [server.display().to_string()] }),
        );
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&v)? + "\n")?;
    Ok(())
}

/// Run guided auto-setup on an initialized store. Idempotent and project-local.
pub fn enhance(store: &Store) -> Result<SetupReport> {
    let root = &store.repo_root;
    let mut automatic = Vec::new();
    let mut manual = Vec::new();

    let mut manifest = store.manifest()?;
    let mut goal = None;
    if manifest.project.goal.is_empty() {
        if let Some(g) = detect_goal(root) {
            manifest.project.goal = g.clone();
            store.write_manifest(&manifest)?;
            goal = Some(g.clone());
            automatic.push(format!("goal detected from repo: \"{g}\""));
        } else {
            manual.push("set a goal: filo goal \"what you are building\"".to_string());
        }
    }
    let stack = export::detect_stack(root);

    let mcp_dir = store.filo_dir().join("mcp");
    std::fs::create_dir_all(&mcp_dir)?;
    let server = mcp_dir.join("server.mjs");
    std::fs::write(&server, MCP_SERVER)?;
    automatic.push("MCP server written to .filo/mcp/server.mjs".to_string());

    let shell_dir = store.filo_dir().join("shell");
    std::fs::create_dir_all(&shell_dir)?;
    std::fs::write(shell_dir.join("filo.bash.sh"), WRAPPER_BASH)?;
    std::fs::write(shell_dir.join("filo.fish"), WRAPPER_FISH)?;
    std::fs::write(shell_dir.join("filo.ps1"), WRAPPER_PS1)?;

    let agents = detect_agents(root);
    for a in &agents {
        match integrate::integrate(store, a.agent, true) {
            Ok(rep) => {
                for p in &rep.written {
                    automatic.push(format!("{}: wrote {}", a.agent, p.display()));
                }
            }
            Err(e) => {
                manual.push(format!(
                    "{}: integration skipped ({e}); configure manually",
                    a.agent
                ));
            }
        }
        match a.agent {
            "claude-code" => {
                write_mcp_config(&root.join(".mcp.json"), &server)?;
                automatic.push("claude-code: MCP registered in .mcp.json".to_string());
            }
            "cursor" => {
                write_mcp_config(&root.join(".cursor").join("mcp.json"), &server)?;
                automatic.push("cursor: MCP registered in .cursor/mcp.json".to_string());
            }
            "codex" => {
                manual.push(format!(
                    "codex: add MCP to ~/.codex/config.toml: [mcp_servers.filo] command=\"node\" args=[\"{}\"]",
                    server.display()
                ));
            }
            _ => {}
        }
    }

    if let Some(line) = shell_one_liner(store) {
        manual.push(format!(
            "enable terminal capture (one line in your shell profile): {line}"
        ));
    }

    Ok(SetupReport {
        goal,
        stack,
        agents,
        automatic,
        manual,
    })
}
