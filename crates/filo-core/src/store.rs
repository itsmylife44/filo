use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::Serialize;
use serde_json::json;

use crate::schema::{kinds, Event, Manifest, SCHEMA_VERSION};

pub struct Store {
    pub repo_root: PathBuf,
}

impl Store {
    pub fn at(repo_root: &Path) -> Self {
        Self {
            repo_root: repo_root.to_path_buf(),
        }
    }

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

    pub fn filo_dir(&self) -> PathBuf {
        self.repo_root.join(".filo")
    }

    pub fn is_initialized(&self) -> bool {
        self.filo_dir().join("filo.json").is_file()
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.filo_dir().join("filo.json")
    }

    pub fn session_path(&self) -> PathBuf {
        self.filo_dir().join("session").join("current.jsonl")
    }

    pub fn archive_dir(&self) -> PathBuf {
        self.filo_dir().join("session").join("archive")
    }

    pub fn decisions_path(&self) -> PathBuf {
        self.filo_dir().join("decisions").join("decisions.jsonl")
    }

    pub fn ledger_path(&self) -> PathBuf {
        self.filo_dir().join("decisions").join("ledger.md")
    }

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

    pub fn manifest(&self) -> Result<Manifest> {
        let raw = fs::read_to_string(self.manifest_path())
            .with_context(|| format!("reading {}", self.manifest_path().display()))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn write_manifest(&self, manifest: &Manifest) -> Result<()> {
        fs::write(
            self.manifest_path(),
            serde_json::to_string_pretty(manifest)? + "\n",
        )?;
        Ok(())
    }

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

    pub fn session_events(&self) -> Result<Vec<Event>> {
        read_jsonl(&self.session_path())
    }

    pub fn decisions(&self) -> Result<Vec<Event>> {
        read_jsonl(&self.decisions_path())
    }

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
        Ok(events)
    }
}

fn append_jsonl<T: Serialize>(path: &Path, item: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    writeln!(f, "{}", serde_json::to_string(item)?)?;
    Ok(())
}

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
