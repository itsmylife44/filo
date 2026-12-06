use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

use crate::git;
use crate::schema::{kinds, Event, Manifest};
use crate::store::Store;

const POST_COMMIT: &str = include_str!("../../../hooks/post-commit");
const POST_CHECKOUT: &str = include_str!("../../../hooks/post-checkout");
const BEGIN: &str = "# >>> filo >>>";
const END: &str = "# <<< filo <<<";
const ATTRIBUTES_BLOCK: &str = "# >>> filo >>>\n.filo/decisions/decisions.jsonl merge=union\n.filo/decisions/ledger.md merge=union\n.filo/session/current.jsonl merge=union\n.filo/session/archive/*.jsonl merge=union\n# <<< filo <<<";

/// Outcome of `filo init`: what was created or refreshed.
pub struct InitReport {
    /// Whether `.filo/` already existed (hooks/attributes still refreshed).
    pub already_initialized: bool,
    /// Path to the `.filo/` directory.
    pub filo_dir: PathBuf,
    /// Installed git hook paths.
    pub hooks: Vec<PathBuf>,
    /// Path to the `.gitattributes` carrying the union-merge block.
    pub gitattributes: PathBuf,
}

/// Initialize `.filo/`, install git hooks, and configure union merge.
/// Idempotent: preserves existing hooks and foreign gitattributes.
pub fn init(start: &Path, name: Option<&str>, goal: Option<&str>) -> Result<InitReport> {
    let root = git::repo_root(start).context("`filo init` must run inside a git repository")?;
    let store = Store::at(&root);
    let already_initialized = store.is_initialized();
    if !already_initialized {
        let default_name = root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".to_string());
        let manifest = Manifest::new(name.unwrap_or(&default_name), goal.unwrap_or(""));
        store.create_layout(&manifest)?;
        store.append(&Event::new(
            kinds::SESSION_START,
            "filo",
            json!({"reason": "init"}),
        ))?;
    }
    let hooks_dir = git::hooks_dir(&root)?;
    fs::create_dir_all(&hooks_dir)?;
    let mut hooks = Vec::new();
    for (hook_name, template) in [
        ("post-commit", POST_COMMIT),
        ("post-checkout", POST_CHECKOUT),
    ] {
        let path = hooks_dir.join(hook_name);
        install_hook(&path, template)?;
        hooks.push(path);
    }
    let gitattributes = root.join(".gitattributes");
    install_gitattributes(&gitattributes)?;
    Ok(InitReport {
        already_initialized,
        filo_dir: store.filo_dir(),
        hooks,
        gitattributes,
    })
}

fn install_gitattributes(path: &Path) -> Result<()> {
    let content = if !path.exists() {
        format!("{ATTRIBUTES_BLOCK}\n")
    } else {
        let existing = fs::read_to_string(path)?;
        match (existing.find(BEGIN), existing.find(END)) {
            (Some(b), Some(e)) if e >= b => {
                let end = e + END.len();
                format!("{}{}{}", &existing[..b], ATTRIBUTES_BLOCK, &existing[end..])
            }
            _ => format!("{}\n{}\n", existing.trim_end(), ATTRIBUTES_BLOCK),
        }
    };
    fs::write(path, content)?;
    Ok(())
}

fn install_hook(path: &Path, template: &str) -> Result<()> {
    let block = template
        .split_once('\n')
        .map(|(_, rest)| rest)
        .unwrap_or(template);
    let content = if !path.exists() {
        template.to_string()
    } else {
        let existing = fs::read_to_string(path)?;
        match (existing.find(BEGIN), existing.find(END)) {
            (Some(b), Some(e)) if e >= b => {
                let end = e + END.len();
                format!("{}{}{}", &existing[..b], block.trim_end(), &existing[end..])
            }
            _ => format!("{}\n{}\n", existing.trim_end(), block.trim_end()),
        }
    };
    fs::write(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Resolve the filo binary the way the hooks do: `FILO_BIN` (path or name),
/// else `filo` on `PATH`. Returns `None` when unresolvable.
pub fn resolve_filo_binary(
    filo_bin_env: Option<&str>,
    path_env: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    let name = filo_bin_env.filter(|s| !s.is_empty()).unwrap_or("filo");
    if name.contains('/') || name.contains('\\') {
        let p = PathBuf::from(name);
        return if p.is_file() { Some(p) } else { None };
    }
    let path_env = path_env?;
    for dir in std::env::split_paths(path_env) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_bin(dir: &Path) -> PathBuf {
        let name = if cfg!(windows) { "filo.exe" } else { "filo" };
        let p = dir.join(name);
        fs::write(&p, "fake").unwrap();
        p
    }

    #[test]
    fn resolver_finds_binary_on_path() {
        let dir = tempfile::tempdir().unwrap();
        fake_bin(dir.path());
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert!(resolve_filo_binary(None, Some(&path)).is_some());
    }

    #[test]
    fn resolver_honors_filo_bin_absolute_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_bin(dir.path());
        assert!(resolve_filo_binary(Some(bin.to_str().unwrap()), None).is_some());
        assert!(resolve_filo_binary(
            Some(&bin.to_str().unwrap().replace("filo", "missing")),
            None
        )
        .is_none());
    }

    #[test]
    fn resolver_empty_env_falls_back_to_path() {
        let dir = tempfile::tempdir().unwrap();
        fake_bin(dir.path());
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert!(resolve_filo_binary(Some(""), Some(&path)).is_some());
    }

    #[test]
    fn resolver_none_when_unresolvable() {
        assert!(resolve_filo_binary(None, Some(std::ffi::OsStr::new(""))).is_none());
        assert!(resolve_filo_binary(None, None).is_none());
    }
}
