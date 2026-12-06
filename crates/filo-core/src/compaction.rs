use std::fs::OpenOptions;
use std::io::Write;

use anyhow::Result;
use chrono::Utc;
use serde_json::{json, Value};

use crate::schema::{kinds, CompactionConfig, Event};
use crate::store::Store;

/// Maximum bullets kept per session summary.
pub const MAX_BULLETS: usize = 3;
/// Maximum characters per summary bullet.
pub const BULLET_CAP: usize = 120;
/// Number of raw archived sessions retained before pruning.
pub const RETENTION_ARCHIVES: usize = 12;
const PROMPT_CAP: usize = 6000;

/// A compacted session summary and the provider that produced it.
pub struct Summary {
    /// Up to [`MAX_BULLETS`] concise bullet points.
    pub bullets: Vec<String>,
    /// `ollama` or `mechanical` (the deterministic fallback).
    pub provider: String,
}

/// Summarize an archived session into the ledger and prune old archives.
pub fn compact_session(store: &Store, events: &[Event], label: &str) -> Result<Summary> {
    let cfg = store.manifest()?.compaction;
    let summary = summarize(events, &cfg);
    append_ledger_summary(store, label, &summary)?;
    prune_archives(store)?;
    Ok(summary)
}

/// Summarize events via Ollama when reachable, else the mechanical fallback.
pub fn summarize(events: &[Event], cfg: &CompactionConfig) -> Summary {
    if cfg.provider == "ollama" {
        if let Some(bullets) = ollama_bullets(events, cfg) {
            return Summary {
                bullets,
                provider: "ollama".to_string(),
            };
        }
    }
    Summary {
        bullets: mechanical_bullets(events),
        provider: "mechanical".to_string(),
    }
}

fn cap_bullet(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= BULLET_CAP {
        return s.to_string();
    }
    let mut t: String = s.chars().take(BULLET_CAP - 1).collect();
    t.push('…');
    t
}

fn mechanical_bullets(events: &[Event]) -> Vec<String> {
    let mut bullets: Vec<String> = Vec::new();

    if let Some(last) = events.iter().rev().find(|e| e.kind == kinds::COMMIT) {
        let d = &last.data;
        bullets.push(cap_bullet(&format!(
            "commit {} {} ({} files, +{}/-{})",
            d.get("short_hash").and_then(|v| v.as_str()).unwrap_or("?"),
            d.get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or(""),
            d.get("files")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
            d.get("insertions").and_then(|v| v.as_u64()).unwrap_or(0),
            d.get("deletions").and_then(|v| v.as_u64()).unwrap_or(0),
        )));
    }

    let mut fails: Vec<String> = Vec::new();
    for e in events {
        if e.kind == kinds::COMMAND
            && e.data.get("noise").and_then(|v| v.as_bool()) != Some(true)
            && e.data
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                != 0
        {
            fails.push(format!(
                "{} exit {}",
                e.data
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?"),
                e.data
                    .get("exit_code")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
            ));
        } else if e.kind == kinds::TEST_RESULT
            && e.data.get("failed").and_then(|v| v.as_u64()).unwrap_or(0) > 0
        {
            fails.push(format!(
                "{}: {} failed",
                e.data.get("runner").and_then(|v| v.as_str()).unwrap_or("?"),
                e.data.get("failed").and_then(|v| v.as_u64()).unwrap_or(0)
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    fails.retain(|f| seen.insert(f.clone()));
    if !fails.is_empty() {
        bullets.push(cap_bullet(&format!("failures: {}", fails.join("; "))));
    }

    let texts: Vec<String> = events
        .iter()
        .filter(|e| {
            matches!(
                e.kind.as_str(),
                kinds::NOTE | kinds::DECISION | kinds::DISCARDED | kinds::TODO | kinds::BLOCKER
            )
        })
        .map(|e| e.text())
        .filter(|t| !t.is_empty())
        .collect();
    if !texts.is_empty() {
        bullets.push(cap_bullet(&format!("notes: {}", texts.join("; "))));
    }

    if bullets.is_empty() && !events.is_empty() {
        bullets.push(cap_bullet(&format!(
            "session: {} events captured",
            events.len()
        )));
    }
    bullets.truncate(MAX_BULLETS);
    bullets
}

fn loopback_only(url: &str) -> bool {
    let rest = match url.strip_prefix("http://") {
        Some(r) => r,
        None => return false,
    };
    let host = rest.split([':', '/']).next().unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn build_prompt(events: &[Event]) -> String {
    let mut lines = String::new();
    for e in events {
        let line = match e.kind.as_str() {
            kinds::COMMIT => format!(
                "- commit: {} {}",
                e.data
                    .get("short_hash")
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
                e.data
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or("")
            ),
            kinds::COMMAND => format!(
                "- command: {} (exit {})",
                e.data.get("command").and_then(|v| v.as_str()).unwrap_or(""),
                e.data
                    .get("exit_code")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
            ),
            kinds::TEST_RESULT => format!(
                "- tests: {} {} failed / {} total",
                e.data.get("runner").and_then(|v| v.as_str()).unwrap_or(""),
                e.data.get("failed").and_then(|v| v.as_u64()).unwrap_or(0),
                e.data.get("total").and_then(|v| v.as_u64()).unwrap_or(0)
            ),
            kinds::NOTE | kinds::DECISION | kinds::DISCARDED | kinds::TODO | kinds::BLOCKER => {
                format!("- {}: {}", e.kind, e.text())
            }
            _ => continue,
        };
        if lines.len() + line.len() > PROMPT_CAP {
            break;
        }
        lines.push_str(&line);
        lines.push('\n');
    }
    format!(
        "Summarize this engineering session in at most 3 concise bullet points, each under 120 characters. Focus on what was done, what failed, and what remains. Reply with bullet lines only, each starting with \"- \".\nSession events:\n{lines}"
    )
}

fn extract_bullets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let stripped = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("• "))
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| {
                let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() && t[digits.len()..].starts_with(". ") {
                    Some(&t[digits.len() + 2..])
                } else {
                    None
                }
            });
        if let Some(s) = stripped {
            let s = s.trim();
            if !s.is_empty() {
                out.push(cap_bullet(s));
            }
        }
        if out.len() >= MAX_BULLETS {
            break;
        }
    }
    out
}

fn ollama_bullets(events: &[Event], cfg: &CompactionConfig) -> Option<Vec<String>> {
    if !loopback_only(&cfg.url) {
        return None;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_millis(1500))
        .timeout(std::time::Duration::from_millis(5000))
        .build();
    let resp = agent
        .post(&format!("{}/api/generate", cfg.url.trim_end_matches('/')))
        .send_json(json!({
            "model": cfg.model,
            "prompt": build_prompt(events),
            "stream": false,
        }))
        .ok()?;
    let v: Value = resp.into_json().ok()?;
    let text = v.get("response")?.as_str()?;
    let bullets = extract_bullets(text);
    if bullets.is_empty() {
        None
    } else {
        Some(bullets)
    }
}

fn append_ledger_summary(store: &Store, label: &str, summary: &Summary) -> Result<()> {
    let path = store.ledger_path();
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let mut f = OpenOptions::new().append(true).create(true).open(&path)?;
    if !existing.contains("## Session summaries") {
        writeln!(f, "\n## Session summaries\n")?;
    }
    writeln!(f, "### {} {}", Utc::now().format("%Y%m%dT%H%M%S%3f"), label)?;
    for b in &summary.bullets {
        writeln!(f, "- {b}")?;
    }
    Ok(())
}

fn prune_archives(store: &Store) -> Result<()> {
    let archives = store.archives()?;
    if archives.len() > RETENTION_ARCHIVES {
        for path in &archives[..archives.len() - RETENTION_ARCHIVES] {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, data: Value) -> Event {
        Event::new(kind, "test", data)
    }

    fn sample_events() -> Vec<Event> {
        vec![
            ev(
                kinds::COMMIT,
                json!({"short_hash":"abc1234","message":"fix export","files":[{},{}],"insertions":10,"deletions":2}),
            ),
            ev(
                kinds::COMMAND,
                json!({"command":"cargo test","exit_code":101,"noise":false}),
            ),
            ev(kinds::NOTE, json!({"text":"tried approach A"})),
            ev(kinds::TODO, json!({"text":"wire CI"})),
        ]
    }

    fn cfg(provider: &str, url: &str) -> CompactionConfig {
        CompactionConfig {
            provider: provider.to_string(),
            model: "qwen3:0.6b".to_string(),
            url: url.to_string(),
            trigger: "commit".to_string(),
        }
    }

    #[test]
    fn mechanical_summary_deterministic_and_capped() {
        let events = sample_events();
        let c = cfg("none", "");
        let s1 = summarize(&events, &c);
        let s2 = summarize(&events, &c);
        assert_eq!(s1.bullets, s2.bullets);
        assert_eq!(s1.provider, "mechanical");
        assert!(s1.bullets.len() <= MAX_BULLETS);
        assert!(s1.bullets.iter().all(|b| b.chars().count() <= BULLET_CAP));
        assert!(s1.bullets[0].contains("abc1234"));
        assert!(s1.bullets.iter().any(|b| b.contains("cargo test")));
    }

    #[test]
    fn long_content_is_capped() {
        let events = vec![ev(kinds::NOTE, json!({"text": "x".repeat(500)}))];
        let s = summarize(&events, &cfg("none", ""));
        assert!(s.bullets.iter().all(|b| b.chars().count() <= BULLET_CAP));
    }

    #[test]
    fn ollama_unreachable_falls_back() {
        let s = summarize(&sample_events(), &cfg("ollama", "http://127.0.0.1:9"));
        assert_eq!(s.provider, "mechanical");
        assert!(!s.bullets.is_empty());
    }

    #[test]
    fn non_loopback_url_rejected() {
        let s = summarize(&sample_events(), &cfg("ollama", "http://example.com:11434"));
        assert_eq!(s.provider, "mechanical");
        assert!(!loopback_only("https://127.0.0.1:11434"));
        assert!(loopback_only("http://localhost:11434"));
        assert!(loopback_only("http://127.0.0.1:11434"));
    }

    #[test]
    fn bullet_extraction() {
        let text =
            "Here is the summary:\n- first point\n- second point\n- third point\n- fourth point";
        let b = extract_bullets(text);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0], "first point");
        let numbered = extract_bullets("1. one\n2. two");
        assert_eq!(numbered, vec!["one", "two"]);
    }
}
