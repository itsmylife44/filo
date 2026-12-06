//! Diagnostics: report what is configured and what is missing, with fix commands.

use std::path::Path;

use crate::store::Store;
use crate::{git, init, setup};

/// A single diagnostic check.
pub struct Check {
    /// Short check name.
    pub name: &'static str,
    /// Whether the check passes.
    pub ok: bool,
    /// Human-readable detail.
    pub detail: String,
    /// Command to fix it, when not ok.
    pub fix: Option<String>,
}

fn contains(path: &Path, needle: &str) -> bool {
    std::fs::read_to_string(path)
        .map(|s| s.contains(needle))
        .unwrap_or(false)
}

/// Diagnose the setup state of the repository at `cwd`.
pub fn diagnose(cwd: &Path) -> Vec<Check> {
    let mut checks = Vec::new();
    let store = Store::find(cwd).ok();

    checks.push(match &store {
        Some(s) => Check {
            name: "initialized",
            ok: true,
            detail: format!(".filo/ at {}", s.filo_dir().display()),
            fix: None,
        },
        None => Check {
            name: "initialized",
            ok: false,
            detail: "no .filo/ directory found".to_string(),
            fix: Some("filo init".to_string()),
        },
    });

    let resolved = init::resolve_filo_binary(
        std::env::var("FILO_BIN").ok().as_deref(),
        std::env::var_os("PATH").as_deref(),
    );
    let resolved_ok = resolved.is_some();
    checks.push(Check {
        name: "binary on PATH",
        ok: resolved_ok,
        detail: resolved
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "filo not resolvable (hooks will no-op)".to_string()),
        fix: if resolved_ok {
            None
        } else {
            Some("cargo install --path crates/filo-cli  (or set FILO_BIN)".to_string())
        },
    });

    if let Some(s) = &store {
        let root = &s.repo_root;
        let hooks_ok = git::hooks_dir(root)
            .map(|d| contains(&d.join("post-commit"), "# >>> filo >>>"))
            .unwrap_or(false);
        checks.push(Check {
            name: "git hooks",
            ok: hooks_ok,
            detail: if hooks_ok {
                "post-commit capture installed".to_string()
            } else {
                "post-commit hook missing".to_string()
            },
            fix: if hooks_ok {
                None
            } else {
                Some("filo init".to_string())
            },
        });

        let union_ok = contains(
            &root.join(".gitattributes"),
            ".filo/decisions/decisions.jsonl merge=union",
        );
        checks.push(Check {
            name: "union merge",
            ok: union_ok,
            detail: if union_ok {
                "append-only files merge without conflicts".to_string()
            } else {
                ".gitattributes union block missing".to_string()
            },
            fix: if union_ok {
                None
            } else {
                Some("filo init".to_string())
            },
        });

        let mcp_ok = s.filo_dir().join("mcp").join("server.mjs").is_file();
        checks.push(Check {
            name: "MCP server",
            ok: mcp_ok,
            detail: if mcp_ok {
                ".filo/mcp/server.mjs present".to_string()
            } else {
                "MCP server not written".to_string()
            },
            fix: if mcp_ok {
                None
            } else {
                Some("filo init".to_string())
            },
        });

        let goal = s.manifest().map(|m| m.project.goal).unwrap_or_default();
        let goal_ok = !goal.is_empty();
        checks.push(Check {
            name: "project goal",
            ok: goal_ok,
            detail: if goal_ok {
                goal
            } else {
                "no goal set (handoffs lack context)".to_string()
            },
            fix: if goal_ok {
                None
            } else {
                Some("filo goal \"what you are building\"".to_string())
            },
        });

        let agents = setup::detect_agents(root);
        if agents.is_empty() {
            checks.push(Check {
                name: "AI agents",
                ok: true,
                detail: "none detected (filo still captures git/terminal/tests)".to_string(),
                fix: None,
            });
        } else {
            let names: Vec<&str> = agents.iter().map(|a| a.agent).collect();
            checks.push(Check {
                name: "AI agents",
                ok: true,
                detail: format!("detected: {}", names.join(", ")),
                fix: None,
            });
        }

        if let Some(line) = setup::shell_one_liner(s) {
            checks.push(Check {
                name: "terminal capture",
                ok: false,
                detail: "enable in your shell profile (cannot verify automatically)".to_string(),
                fix: Some(line),
            });
        }
    }

    checks
}
