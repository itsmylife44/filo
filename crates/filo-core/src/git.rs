use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::schema::{CommitData, FileChange};

/// Run a git command in `dir`, returning trimmed stdout; error on failure.
pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .context("failed to run git — is it installed?")?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// Resolve the repository root containing `start`.
pub fn repo_root(start: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(git(
        start,
        &["rev-parse", "--show-toplevel"],
    )?))
}

/// Name of the currently checked-out branch.
pub fn current_branch(root: &Path) -> Result<String> {
    git(root, &["rev-parse", "--abbrev-ref", "HEAD"])
}

/// Absolute path to the repository's hooks directory (worktree-aware).
pub fn hooks_dir(root: &Path) -> Result<PathBuf> {
    let p = git(root, &["rev-parse", "--git-path", "hooks"])?;
    let path = PathBuf::from(&p);
    Ok(if path.is_absolute() {
        path
    } else {
        root.join(path)
    })
}

/// Collect HEAD commit metadata and per-file diff stats.
pub fn head_commit(root: &Path) -> Result<CommitData> {
    let meta = git(root, &["log", "-1", "--format=%H%x1f%h%x1f%an%x1f%B"])?;
    let mut parts = meta.splitn(4, '\u{1f}');
    let hash = parts.next().unwrap_or("").to_string();
    let short_hash = parts.next().unwrap_or("").to_string();
    let author = parts.next().unwrap_or("").to_string();
    let message = parts.next().unwrap_or("").trim_end().to_string();
    let branch = current_branch(root).unwrap_or_else(|_| "HEAD".to_string());

    let name_status = git(
        root,
        &[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--name-status",
            "-r",
            "HEAD",
        ],
    )?;
    let numstat = git(
        root,
        &[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--numstat",
            "-r",
            "HEAD",
        ],
    )?;

    let mut statuses: HashMap<String, String> = HashMap::new();
    for line in name_status.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 2 {
            let path = cols[cols.len() - 1].to_string();
            statuses.insert(path, cols[0].chars().take(1).collect());
        }
    }

    let mut files = Vec::new();
    let mut insertions = 0u32;
    let mut deletions = 0u32;
    for line in numstat.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 3 {
            let ins = cols[0].parse::<u32>().unwrap_or(0);
            let del = cols[1].parse::<u32>().unwrap_or(0);
            let path = cols[2..].join("\t");
            insertions += ins;
            deletions += del;
            files.push(FileChange {
                status: statuses
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| "M".to_string()),
                path,
                insertions: ins,
                deletions: del,
            });
        }
    }

    Ok(CommitData {
        hash,
        short_hash,
        message,
        author,
        branch,
        files,
        insertions,
        deletions,
    })
}
