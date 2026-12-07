use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::Serialize;
use serde_json::json;

use crate::schema::{kinds, Event, Manifest, SCHEMA_VERSION};

/// Handle to a repository's `.filo/` context directory.
pub struct Store {
    /// Repository root that contains `.filo/`.
    pub repo_root: PathBuf,
}

impl Store {
    /// Open a store rooted at an explicit repository root.
    pub fn at(repo_root: &Path) -> Self {
        Self {
            repo_root: repo_root.to_path_buf(),
        }
    }

    /// Find the nearest `.filo/` by walking up from `start`; error if none.
    pub fn find(start: &Path) -> Result<Self> {
        let mut cur = Some(start);
        while let Some(dir) = cur {
            if dir.join(".filo").join("filo.json").is_file() {
                return Ok(Self::at(dir));
            }
            cur = dir.parent();
        }
        bail!(
            "no .filo/ directory found in {} or any parent — run `filo init` first",
            start.display()
        )
    }

    /// Path to the `.filo/` directory.
    pub fn filo_dir(&self) -> PathBuf {
        self.repo_root.join(".filo")
    }

    /// Whether `.filo/filo.json` exists.
    pub fn is_initialized(&self) -> bool {
        self.filo_dir().join("filo.json").is_file()
    }

    /// Path to the manifest (`filo.json`).
    pub fn manifest_path(&self) -> PathBuf {
        self.filo_dir().join("filo.json")
    }

    /// Path to the active session log.
    pub fn session_path(&self) -> PathBuf {
        self.filo_dir().join("session").join("current.jsonl")
    }

    /// Path to the archived-session directory.
    pub fn archive_dir(&self) -> PathBuf {
        self.filo_dir().join("session").join("archive")
    }

    /// Path to the long-term decision log.
    pub fn decisions_path(&self) -> PathBuf {
        self.filo_dir().join("decisions").join("decisions.jsonl")
    }

    /// Path to the human-readable decision ledger.
    pub fn ledger_path(&self) -> PathBuf {
        self.filo_dir().join("decisions").join("ledger.md")
    }

    /// Create the `.filo/` layout and seed files if absent (idempotent).
    pub fn create_layout(&self, manifest: &Manifest) -> Result<()> {
        fs::create_dir_all(self.archive_dir())?;
        fs::create_dir_all(self.filo_dir().join("decisions"))?;
        if !self.manifest_path().exists() {
            fs::write(
                self.manifest_path(),
                serde_json::to_string_pretty(manifest)? + "\n",
            )?;
        }
        let ignore = self.filo_dir().join(".gitignore");
        if !ignore.exists() {
            fs::write(ignore, "index/\n")?;
        }
        if !self.ledger_path().exists() {
            fs::write(
                self.ledger_path(),
                "# Filo decision ledger\n\n> Append-only. Agents may add entries, never rewrite history.\n\n",
            )?;
        }
        if !self.decisions_path().exists() {
            fs::write(self.decisions_path(), "")?;
        }
        Ok(())
    }

    /// Read and parse the manifest.
    pub fn manifest(&self) -> Result<Manifest> {
        let raw = fs::read_to_string(self.manifest_path())
            .with_context(|| format!("reading {}", self.manifest_path().display()))?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Overwrite the manifest (config only; never the decision log).
    pub fn write_manifest(&self, manifest: &Manifest) -> Result<()> {
        fs::write(
            self.manifest_path(),
            serde_json::to_string_pretty(manifest)? + "\n",
        )?;
        Ok(())
    }

    /// Append an event to the session log; mirror decisions/discarded to the
    /// append-only decision log and ledger. The only write path for events.
    pub fn append(&self, ev: &Event) -> Result<()> {
        append_jsonl(&self.session_path(), ev)?;
        if ev.kind == kinds::DECISION || ev.kind == kinds::DISCARDED {
            append_jsonl(&self.decisions_path(), ev)?;
            let date = ev.ts.format("%Y-%m-%d");
            let line = match ev.reason() {
                Some(r) if !r.is_empty() => {
                    format!("- [{}] {} — {} ({})\n", ev.kind, ev.text(), r, date)
                }
                _ => format!("- [{}] {} ({})\n", ev.kind, ev.text(), date),
            };
            let mut f = OpenOptions::new()
                .append(true)
                .create(true)
                .open(self.ledger_path())?;
            f.write_all(line.as_bytes())?;
        }
        Ok(())
    }

    /// Events in the active session.
    pub fn session_events(&self) -> Result<Vec<Event>> {
        read_jsonl(&self.session_path())
    }

    /// All long-term decision and discarded events.
    pub fn decisions(&self) -> Result<Vec<Event>> {
        read_jsonl(&self.decisions_path())
    }

    /// Archived session files, sorted oldest-first by name.
    pub fn archives(&self) -> Result<Vec<PathBuf>> {
        let dir = self.archive_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut files: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "jsonl").unwrap_or(false))
            .collect();
        files.sort();
        Ok(files)
    }

    /// Events from the last `max_archives` archives plus the active session,
    /// in chronological order.
    pub fn recent_events(&self, max_archives: usize) -> Result<Vec<Event>> {
        let archives = self.archives()?;
        let skip = archives.len().saturating_sub(max_archives);
        let mut out = Vec::new();
        for path in archives.iter().skip(skip) {
            out.extend(read_jsonl(path)?);
        }
        out.extend(self.session_events()?);
        Ok(out)
    }

    /// Archive the active session under `<stamp>-<label>.jsonl`, start a fresh
    /// session, and return the archived events.
    pub fn archive_session(&self, label: &str) -> Result<Vec<Event>> {
        let cur = self.session_path();
        if !cur.is_file() {
            return Ok(Vec::new());
        }
        let events = read_jsonl(&cur)?;
        let stamp = Utc::now().format("%Y%m%dT%H%M%S%3f");
        let dest = self.archive_dir().join(format!("{stamp}-{label}.jsonl"));
        fs::rename(&cur, dest)?;
        self.append(&Event::new(
            kinds::SESSION_START,
            "filo",
            json!({"reason": "post-commit", "after": label}),
        ))?;
        // Carry open TODOs forward verbatim (same id/ts) so they never depend
        // on the lossy session summary or the archive retention window.
        for todo in open_todos(&events) {
            self.append(todo)?;
        }
        Ok(events)
    }
}

/// TODOs not closed by a `done` event with the same text recorded at or after them.
pub fn open_todos(events: &[Event]) -> Vec<&Event> {
    // ponytail: todos × events scan; fine for session-sized windows.
    events
        .iter()
        .filter(|t| t.kind == kinds::TODO)
        .filter(|t| {
            !events.iter().any(|d| {
                d.kind == kinds::DONE && d.ts >= t.ts && d.text().trim() == t.text().trim()
            })
        })
        .collect()
}

fn append_jsonl<T: Serialize>(path: &Path, item: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    writeln!(f, "{}", serde_json::to_string(item)?)?;
    Ok(())
}

/// Read a JSONL event log leniently: skip blank/malformed lines and events
/// with a schema version newer than supported, and dedup by event id.
pub fn read_jsonl(path: &Path) -> Result<Vec<Event>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let f = fs::File::open(path)?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in BufReader::new(f).lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_str::<Event>(trimmed) {
            if ev.v <= SCHEMA_VERSION && seen.insert(ev.id.clone()) {
                out.push(ev);
            }
        }
    }
    Ok(out)
}
