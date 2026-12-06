use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::schema::{kinds, Event};
use crate::store::Store;

/// Outcome of an import: how many entries were added vs skipped as duplicates.
pub struct ImportReport {
    /// Entries appended to the store.
    pub imported: usize,
    /// Entries skipped because an identical kind+text already existed.
    pub skipped: usize,
}

struct ImportEntry {
    kind: String,
    text: String,
    reason: Option<String>,
}

/// Import a Filo JSON handoff, markdown handoff, or event JSONL file,
/// appending with dedup. Never rewrites existing entries.
pub fn import(store: &Store, path: &Path) -> Result<ImportReport> {
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let trimmed = raw.trim_start();
    let entries = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        parse_json(&raw)?
    } else {
        parse_markdown(&raw)
    };

    let mut seen: HashSet<(String, String)> = store
        .decisions()?
        .iter()
        .map(|e| (e.kind.clone(), e.text()))
        .collect();
    seen.extend(
        store
            .recent_events(12)?
            .iter()
            .map(|e| (e.kind.clone(), e.text())),
    );

    let mut imported = 0;
    let mut skipped = 0;
    for entry in entries {
        if entry.text.is_empty() {
            continue;
        }
        if !seen.insert((entry.kind.clone(), entry.text.clone())) {
            skipped += 1;
            continue;
        }
        let mut data = json!({ "text": entry.text });
        if let Some(r) = entry.reason {
            data["reason"] = json!(r);
        }
        store.append(&Event::new(&entry.kind, "import", data))?;
        imported += 1;
    }
    Ok(ImportReport { imported, skipped })
}

fn importable(kind: &str) -> bool {
    matches!(
        kind,
        kinds::DECISION | kinds::DISCARDED | kinds::TODO | kinds::BLOCKER | kinds::NOTE
    )
}

fn parse_json(raw: &str) -> Result<Vec<ImportEntry>> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if v.get("decisions").is_some() || v.get("blockers").is_some() {
            let mut out = Vec::new();
            for (field, kind) in [
                ("decisions", kinds::DECISION),
                ("discarded", kinds::DISCARDED),
                ("next_actions", kinds::TODO),
                ("blockers", kinds::BLOCKER),
                ("notes", kinds::NOTE),
            ] {
                if let Some(arr) = v.get(field).and_then(|x| x.as_array()) {
                    for e in arr {
                        out.push(ImportEntry {
                            kind: kind.to_string(),
                            text: e
                                .get("text")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string(),
                            reason: e.get("reason").and_then(|r| r.as_str()).map(str::to_string),
                        });
                    }
                }
            }
            return Ok(out);
        }
    }
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_str::<Event>(t) {
            if importable(&ev.kind) {
                out.push(ImportEntry {
                    text: ev.text(),
                    reason: ev.reason(),
                    kind: ev.kind,
                });
            }
        }
    }
    Ok(out)
}

fn strip_trailing_date(s: &str) -> &str {
    if let Some((head, tail)) = s.rsplit_once(" (") {
        if let Some(inner) = tail.strip_suffix(')') {
            if !inner.is_empty()
                && inner
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '-' || c == ':')
            {
                return head;
            }
        }
    }
    s
}

fn parse_markdown(raw: &str) -> Vec<ImportEntry> {
    let mut out = Vec::new();
    let mut kind: Option<&str> = None;
    for line in raw.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("## ") {
            kind = match h.trim() {
                "Decisions" => Some(kinds::DECISION),
                "Discarded approaches" => Some(kinds::DISCARDED),
                "Blockers" => Some(kinds::BLOCKER),
                "Next actions (TODO)" => Some(kinds::TODO),
                "Notes" => Some(kinds::NOTE),
                _ => None,
            };
            continue;
        }
        if t.starts_with("# ") {
            kind = None;
            continue;
        }
        let Some(k) = kind else { continue };
        let Some(item) = t.strip_prefix("- ") else {
            continue;
        };
        if item.starts_with('…') {
            continue;
        }
        let item = item.strip_prefix("[ ] ").unwrap_or(item);
        let item = strip_trailing_date(item);
        let (text, reason) = match item.split_once(" — ") {
            Some((a, b)) => (a.trim(), Some(b.trim().to_string())),
            None => (item.trim(), None),
        };
        if !text.is_empty() {
            out.push(ImportEntry {
                kind: k.to_string(),
                text: text.to_string(),
                reason,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_items_parse_with_reason_and_date() {
        let md = "# handoff\n\n## Decisions\n- use SQLite — local-first (2026-12-06)\n- plain decision (2026-12-06)\n\n## Blockers\n- disk full (2026-12-06)\n\n## Next actions (TODO)\n- [ ] wire CI\n\n## Recent commits\n- `abc` msg (1 files, +1/-0)\n";
        let entries = parse_markdown(md);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].kind, "decision");
        assert_eq!(entries[0].text, "use SQLite");
        assert_eq!(entries[0].reason.as_deref(), Some("local-first"));
        assert_eq!(entries[1].reason, None);
        assert_eq!(entries[2].kind, "blocker");
        assert_eq!(entries[3].kind, "todo");
        assert_eq!(entries[3].text, "wire CI");
    }

    #[test]
    fn date_stripper_only_matches_dates() {
        assert_eq!(strip_trailing_date("text (2026-12-06)"), "text");
        assert_eq!(
            strip_trailing_date("text (not a date)"),
            "text (not a date)"
        );
    }
}
