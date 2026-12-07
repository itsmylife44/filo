use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::schema::{kinds, CommitData, Event, SCHEMA_VERSION};
use crate::store::Store;

/// A timestamped text entry (decision, note, todo, blocker) in a handoff.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// When the entry was recorded.
    pub ts: DateTime<Utc>,
    /// Entry text.
    pub text: String,
    /// Rationale, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Entry {
    fn from_event(ev: &Event) -> Self {
        Self {
            ts: ev.ts,
            text: ev.text(),
            reason: ev.reason(),
        }
    }
}

/// A failed command surfaced in the handoff.
#[derive(Debug, Clone, Serialize)]
pub struct CommandEntry {
    /// When it ran.
    pub ts: DateTime<Utc>,
    /// Command line.
    pub command: String,
    /// Exit code.
    pub exit_code: i32,
    /// Last stderr line, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The latest test run for a runner, surfaced in the handoff.
#[derive(Debug, Clone, Serialize)]
pub struct TestRunEntry {
    /// When the report was ingested.
    pub ts: DateTime<Utc>,
    /// Runner name (junit, pytest, playwright).
    pub runner: String,
    /// Total tests.
    pub total: u32,
    /// Passed tests.
    pub passed: u32,
    /// Failed tests.
    pub failed: u32,
    /// Whether flakiness was detected.
    pub flaky: bool,
    /// Names of failed tests.
    pub failure_names: Vec<String>,
}

/// A command that failed repeatedly, linked to its likely fix commit.
#[derive(Debug, Clone, Serialize)]
pub struct RecurringFailure {
    /// Command line.
    pub command: String,
    /// Exit code.
    pub exit_code: i32,
    /// Number of occurrences in the recent window.
    pub count: usize,
    /// First commit after the last failure (heuristic fix link), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_commit: Option<String>,
}

/// The full context package rendered into markdown / JSON / AGENTS.md.
#[derive(Debug, Serialize)]
pub struct Handoff {
    /// Schema version of the export.
    pub schema_version: u32,
    /// When the handoff was generated.
    pub generated_at: DateTime<Utc>,
    /// Project name.
    pub project: String,
    /// Project goal.
    pub goal: String,
    /// Detected stack.
    pub stack: Vec<String>,
    /// Number of archived sessions.
    pub sessions_archived: usize,
    /// Recent commits (newest first).
    pub commits: Vec<CommitData>,
    /// Files touched by recent commits.
    pub files_touched: Vec<String>,
    /// Long-term decisions.
    pub decisions: Vec<Entry>,
    /// Discarded approaches.
    pub discarded: Vec<Entry>,
    /// Open TODO / next actions.
    pub next_actions: Vec<Entry>,
    /// Open blockers.
    pub blockers: Vec<Entry>,
    /// Recent failed commands.
    pub failed_commands: Vec<CommandEntry>,
    /// Latest test run per runner.
    pub test_runs: Vec<TestRunEntry>,
    /// Recurring failures with fix links.
    pub recurring_failures: Vec<RecurringFailure>,
    /// Recent notes.
    pub notes: Vec<Entry>,
}

/// Gather the full handoff context for the repository.
pub fn gather(store: &Store) -> Result<Handoff> {
    gather_scoped(store, None)
}

/// Gather handoff context, optionally scoped to a monorepo subproject path.
pub fn gather_scoped(store: &Store, scope: Option<&str>) -> Result<Handoff> {
    let scope_norm = scope
        .map(|s| s.replace('\\', "/").trim_matches('/').to_string())
        .filter(|s| !s.is_empty());
    let in_scope = |path: &str| -> bool {
        match &scope_norm {
            None => true,
            Some(s) => path == s || path.starts_with(&format!("{s}/")),
        }
    };
    let root_norm = store.repo_root.to_string_lossy().replace('\\', "/");
    let cwd_in_scope = |cwd: Option<&str>| -> bool {
        match (&scope_norm, cwd) {
            (None, _) | (Some(_), None) => true,
            (Some(s), Some(c)) => {
                let c_norm = c.replace('\\', "/");
                let rel = c_norm
                    .strip_prefix(&root_norm)
                    .map(|r| r.trim_start_matches('/'))
                    .unwrap_or(&c_norm);
                rel == s || rel.starts_with(&format!("{s}/"))
            }
        }
    };
    let manifest = store.manifest()?;
    let events = store.recent_events(12)?;
    let ledger = store.decisions()?;

    let mut commits: Vec<CommitData> = events
        .iter()
        .filter(|e| e.kind == kinds::COMMIT)
        .filter_map(|e| serde_json::from_value(e.data.clone()).ok())
        .collect();
    if commits.len() > 10 {
        commits = commits.split_off(commits.len() - 10);
    }
    commits.reverse();
    if scope_norm.is_some() {
        for c in &mut commits {
            c.files.retain(|f| in_scope(&f.path));
            c.insertions = c.files.iter().map(|f| f.insertions).sum();
            c.deletions = c.files.iter().map(|f| f.deletions).sum();
        }
        commits.retain(|c| !c.files.is_empty());
    }

    let mut seen = HashSet::new();
    let mut files_touched = Vec::new();
    for c in &commits {
        for f in &c.files {
            if seen.insert(f.path.clone()) {
                files_touched.push(f.path.clone());
            }
        }
    }

    let collect = |kind: &str, src: &[Event], limit: usize| -> Vec<Entry> {
        let mut v: Vec<Entry> = src
            .iter()
            .filter(|e| e.kind == kind)
            .map(Entry::from_event)
            .collect();
        v.reverse();
        v.truncate(limit);
        v
    };
    let open_todos: Vec<Event> = crate::store::open_todos(&events)
        .into_iter()
        .cloned()
        .collect();
    let dedup = |entries: Vec<Entry>| -> Vec<Entry> {
        let mut seen = HashSet::new();
        entries
            .into_iter()
            .filter(|e| seen.insert(e.text.clone()))
            .collect()
    };

    let mut failed_commands: Vec<CommandEntry> = events
        .iter()
        .filter(|e| e.kind == kinds::COMMAND)
        .filter(|e| e.data.get("noise").and_then(|v| v.as_bool()) != Some(true))
        .filter(|e| {
            e.data
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                != 0
        })
        .filter(|e| cwd_in_scope(e.data.get("cwd").and_then(|v| v.as_str())))
        .map(|e| CommandEntry {
            ts: e.ts,
            command: e
                .data
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            exit_code: e
                .data
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            detail: e
                .data
                .get("stderr")
                .and_then(|v| v.as_str())
                .and_then(|s| s.lines().rev().find(|l| !l.trim().is_empty()))
                .map(|l| l.chars().take(120).collect()),
        })
        .collect();
    failed_commands.reverse();
    let mut seen_cmd = HashSet::new();
    failed_commands.retain(|c| seen_cmd.insert(c.command.clone()));
    failed_commands.truncate(8);

    let mut latest_runs: std::collections::BTreeMap<String, TestRunEntry> =
        std::collections::BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == kinds::TEST_RESULT) {
        let d = &e.data;
        let runner = d
            .get("runner")
            .and_then(|v| v.as_str())
            .unwrap_or("?")
            .to_string();
        let num = |k: &str| d.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        latest_runs.insert(
            runner.clone(),
            TestRunEntry {
                ts: e.ts,
                runner,
                total: num("total"),
                passed: num("passed"),
                failed: num("failed"),
                flaky: d.get("flaky").and_then(|v| v.as_bool()).unwrap_or(false),
                failure_names: d
                    .get("failures")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|f| {
                                f.get("name").and_then(|n| n.as_str()).map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            },
        );
    }
    let test_runs: Vec<TestRunEntry> = latest_runs.into_values().collect();

    let mut fail_stats: std::collections::BTreeMap<String, (i32, usize, DateTime<Utc>)> =
        std::collections::BTreeMap::new();
    let mut commit_timeline: Vec<(DateTime<Utc>, String)> = Vec::new();
    for e in &events {
        if e.kind == kinds::COMMAND
            && e.data.get("noise").and_then(|v| v.as_bool()) != Some(true)
            && e.data
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                != 0
            && cwd_in_scope(e.data.get("cwd").and_then(|v| v.as_str()))
        {
            let cmd = e
                .data
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let exit = e
                .data
                .get("exit_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let entry = fail_stats.entry(cmd).or_insert((exit, 0, e.ts));
            entry.1 += 1;
            entry.2 = e.ts;
        } else if e.kind == kinds::COMMIT {
            if let Some(h) = e.data.get("short_hash").and_then(|v| v.as_str()) {
                commit_timeline.push((e.ts, h.to_string()));
            }
        }
    }
    let recurring_failures: Vec<RecurringFailure> = fail_stats
        .into_iter()
        .filter(|(_, (_, count, _))| *count >= 3)
        .map(|(command, (exit_code, count, last))| RecurringFailure {
            command,
            exit_code,
            count,
            fix_commit: commit_timeline
                .iter()
                .find(|(ts, _)| *ts > last)
                .map(|(_, h)| h.clone()),
        })
        .collect();

    Ok(Handoff {
        schema_version: SCHEMA_VERSION,
        generated_at: Utc::now(),
        project: manifest.project.name,
        goal: manifest.project.goal,
        stack: detect_stack(&store.repo_root),
        sessions_archived: store.archives()?.len(),
        commits,
        files_touched,
        decisions: collect(kinds::DECISION, &ledger, usize::MAX),
        discarded: collect(kinds::DISCARDED, &ledger, usize::MAX),
        next_actions: dedup(collect(kinds::TODO, &open_todos, usize::MAX)),
        blockers: dedup(collect(kinds::BLOCKER, &events, usize::MAX)),
        failed_commands,
        test_runs,
        recurring_failures,
        notes: collect(kinds::NOTE, &events, 5),
    })
}

/// Detect the project stack from marker files at the repo root.
pub fn detect_stack(root: &Path) -> Vec<String> {
    const MARKERS: &[(&str, &str)] = &[
        ("Cargo.toml", "Rust"),
        ("package.json", "Node.js"),
        ("tsconfig.json", "TypeScript"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("go.mod", "Go"),
        ("Gemfile", "Ruby"),
        ("pom.xml", "Java"),
        ("build.gradle", "JVM"),
        ("composer.json", "PHP"),
        ("CMakeLists.txt", "C/C++"),
        ("mix.exs", "Elixir"),
    ];
    let mut out: Vec<String> = Vec::new();
    for (file, lang) in MARKERS {
        if root.join(file).exists() && !out.iter().any(|s| s == lang) {
            out.push(lang.to_string());
        }
    }
    out
}

/// Estimate token count as ceil(chars / 4) (model-agnostic heuristic).
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

struct Section {
    title: &'static str,
    priority: u8,
    min: usize,
    items: Vec<String>,
    dropped: usize,
}

fn entry_line(e: &Entry) -> String {
    match &e.reason {
        Some(r) if !r.is_empty() => format!("{} — {} ({})", e.text, r, e.ts.format("%Y-%m-%d")),
        _ => format!("{} ({})", e.text, e.ts.format("%Y-%m-%d")),
    }
}

fn command_line(c: &CommandEntry) -> String {
    match &c.detail {
        Some(d) => format!(
            "`{}` exit {} — {} ({})",
            c.command,
            c.exit_code,
            d,
            c.ts.format("%Y-%m-%d")
        ),
        None => format!(
            "`{}` exit {} ({})",
            c.command,
            c.exit_code,
            c.ts.format("%Y-%m-%d")
        ),
    }
}

fn test_run_line(r: &TestRunEntry) -> String {
    let mut names = String::new();
    if !r.failure_names.is_empty() {
        let shown: Vec<&str> = r.failure_names.iter().take(3).map(|s| s.as_str()).collect();
        names = format!(" — {}", shown.join(", "));
        if r.failure_names.len() > 3 {
            names.push_str(&format!(" +{} more", r.failure_names.len() - 3));
        }
    }
    format!(
        "{}: {} failed / {} total{}{}",
        r.runner,
        r.failed,
        r.total,
        if r.flaky { " (flaky)" } else { "" },
        names
    )
}

fn commit_line(c: &CommitData) -> String {
    format!(
        "`{}` {} ({} files, +{}/-{})",
        c.short_hash,
        c.message.lines().next().unwrap_or(""),
        c.files.len(),
        c.insertions,
        c.deletions
    )
}

fn recurring_line(r: &RecurringFailure) -> String {
    match &r.fix_commit {
        Some(h) => format!(
            "`{}` exit {} ×{} — fixed by commit `{}`",
            r.command, r.exit_code, r.count, h
        ),
        None => format!(
            "`{}` exit {} ×{} — still failing",
            r.command, r.exit_code, r.count
        ),
    }
}

fn build_sections(h: &Handoff) -> Vec<Section> {
    vec![
        Section {
            title: "Blockers",
            priority: 1,
            min: 1,
            items: h.blockers.iter().map(entry_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Next actions (TODO)",
            priority: 1,
            min: 1,
            items: h
                .next_actions
                .iter()
                .map(|e| format!("[ ] {}", e.text))
                .collect(),
            dropped: 0,
        },
        Section {
            title: "Recurring failures",
            priority: 2,
            min: 1,
            items: h.recurring_failures.iter().map(recurring_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Failed commands",
            priority: 2,
            min: 1,
            items: h.failed_commands.iter().map(command_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Test results",
            priority: 2,
            min: 1,
            items: h.test_runs.iter().map(test_run_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Decisions",
            priority: 3,
            min: 1,
            items: h.decisions.iter().map(entry_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Discarded approaches",
            priority: 4,
            min: 1,
            items: h.discarded.iter().map(entry_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Recent commits",
            priority: 5,
            min: 1,
            items: h.commits.iter().map(commit_line).collect(),
            dropped: 0,
        },
        Section {
            title: "Files touched",
            priority: 6,
            min: 0,
            items: h.files_touched.iter().map(|p| format!("`{}`", p)).collect(),
            dropped: 0,
        },
        Section {
            title: "Notes",
            priority: 7,
            min: 0,
            items: h.notes.iter().map(entry_line).collect(),
            dropped: 0,
        },
    ]
}

fn body_of(sections: &[Section]) -> String {
    let mut s = String::new();
    for sec in sections {
        if sec.items.is_empty() && sec.dropped == 0 {
            continue;
        }
        s.push_str(&format!("\n## {}\n", sec.title));
        for item in &sec.items {
            s.push_str(&format!("- {}\n", item));
        }
        if sec.dropped > 0 {
            s.push_str(&format!(
                "- … +{} more (see `.filo/` archives)\n",
                sec.dropped
            ));
        }
    }
    s
}

fn trim_to_budget(header: &str, sections: &mut [Section], budget: usize) -> String {
    let mut out = format!("{header}{}", body_of(sections));
    while estimate_tokens(&out) > budget {
        let candidate = sections
            .iter_mut()
            .filter(|s| s.items.len() > s.min)
            .max_by_key(|s| s.priority);
        match candidate {
            Some(sec) => {
                sec.items.pop();
                sec.dropped += 1;
            }
            None => break,
        }
        out = format!("{header}{}", body_of(sections));
    }
    out
}

fn hard_cut(out: String, budget: usize) -> String {
    if estimate_tokens(&out) > budget {
        let max_chars = budget.saturating_mul(4).saturating_sub(20);
        let mut cut: String = out.chars().take(max_chars).collect();
        cut.push_str("\n…(budget cut)\n");
        cut
    } else {
        out
    }
}

/// Render a prompt-ready markdown handoff within a token budget.
pub fn render_markdown(h: &Handoff, budget: usize) -> String {
    let mut sections = build_sections(h);
    let header = |tokens: usize| -> String {
        format!(
            "# Filo handoff — {}\n> Generated {} · schema v{} · {} archived session(s) · ~{} tokens\n\n## Goal\n{}\n\n## Stack\n{}\n",
            h.project,
            h.generated_at.format("%Y-%m-%d %H:%M UTC"),
            h.schema_version,
            h.sessions_archived,
            tokens,
            if h.goal.is_empty() {
                "(not set — run `filo goal \"...\"`)"
            } else {
                h.goal.as_str()
            },
            if h.stack.is_empty() {
                "(undetected)".to_string()
            } else {
                h.stack.join(", ")
            }
        )
    };
    let out = trim_to_budget(&header(0), &mut sections, budget);
    let tokens = estimate_tokens(&out);
    let out = format!("{}{}", header(tokens), body_of(&sections));
    hard_cut(out, budget)
}

/// Render an AGENTS.md-compatible view within a token budget.
pub fn render_agents_md(h: &Handoff, budget: usize) -> String {
    let mut sections = build_sections(h);
    let header = format!(
        "# AGENTS.md — {}\n> Generated by Filo {} · schema v{} · regenerate with `filo export --format agents-md`\n\n## Project overview\n{}\n\n## Stack\n{}\n",
        h.project,
        h.generated_at.format("%Y-%m-%d %H:%M UTC"),
        h.schema_version,
        if h.goal.is_empty() {
            "(goal not set — run `filo goal \"...\"`)"
        } else {
            h.goal.as_str()
        },
        if h.stack.is_empty() {
            "(undetected)".to_string()
        } else {
            h.stack.join(", ")
        }
    );
    let out = trim_to_budget(&header, &mut sections, budget);
    hard_cut(out, budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Handoff {
        let ts = Utc::now();
        let entry = |i: usize| Entry {
            ts,
            text: format!("entry number {i} with some descriptive text about the work"),
            reason: Some("a rationale that explains the choice in detail".to_string()),
        };
        Handoff {
            schema_version: 1,
            generated_at: ts,
            project: "demo".to_string(),
            goal: "ship the MVP".to_string(),
            stack: vec!["Rust".to_string()],
            sessions_archived: 3,
            commits: (0..10)
                .map(|i| CommitData {
                    hash: format!("{i:040x}"),
                    short_hash: format!("{i:07x}"),
                    message: format!("commit {i}"),
                    author: "dev".to_string(),
                    branch: "main".to_string(),
                    files: vec![crate::schema::FileChange {
                        path: format!("src/file{i}.rs"),
                        status: "M".to_string(),
                        insertions: 10,
                        deletions: 2,
                    }],
                    insertions: 10,
                    deletions: 2,
                })
                .collect(),
            files_touched: (0..20).map(|i| format!("src/file{i}.rs")).collect(),
            decisions: (0..30).map(entry).collect(),
            discarded: (0..10).map(entry).collect(),
            next_actions: (0..10).map(entry).collect(),
            blockers: (0..3).map(entry).collect(),
            failed_commands: vec![],
            test_runs: vec![],
            recurring_failures: vec![],
            notes: (0..5).map(entry).collect(),
        }
    }

    #[test]
    fn full_render_contains_all_sections() {
        let out = render_markdown(&sample(), 100_000);
        for title in [
            "## Goal",
            "## Stack",
            "## Blockers",
            "## Next actions (TODO)",
            "## Decisions",
            "## Discarded approaches",
            "## Recent commits",
            "## Files touched",
            "## Notes",
        ] {
            assert!(out.contains(title), "missing {title}");
        }
    }

    #[test]
    fn budget_is_respected() {
        let h = sample();
        for budget in [50, 300, 1000, 4000] {
            let out = render_markdown(&h, budget);
            assert!(
                estimate_tokens(&out) <= budget,
                "budget {budget} exceeded: {}",
                estimate_tokens(&out)
            );
            let agents = render_agents_md(&h, budget);
            assert!(estimate_tokens(&agents) <= budget);
        }
    }

    #[test]
    fn low_priority_sections_trimmed_first() {
        let h = sample();
        let full = render_markdown(&h, 100_000);
        let mid = render_markdown(&h, 1200);
        assert!(full.contains("## Notes"));
        assert!(!mid.contains("## Notes") || mid.contains("+"));
        assert!(mid.contains("## Goal"));
        assert!(mid.contains("## Decisions"));
    }

    #[test]
    fn failed_commands_section_rendered() {
        let mut h = sample();
        h.failed_commands = vec![CommandEntry {
            ts: Utc::now(),
            command: "cargo test".to_string(),
            exit_code: 101,
            detail: Some("test result: FAILED".to_string()),
        }];
        let out = render_markdown(&h, 100_000);
        assert!(out.contains("## Failed commands"));
        assert!(out.contains("`cargo test` exit 101"));
        assert!(out.contains("test result: FAILED"));
    }

    #[test]
    fn recurring_failures_rendered_with_fix() {
        let mut h = sample();
        h.recurring_failures = vec![
            RecurringFailure {
                command: "cargo test".to_string(),
                exit_code: 101,
                count: 3,
                fix_commit: Some("abc1234".to_string()),
            },
            RecurringFailure {
                command: "npm build".to_string(),
                exit_code: 1,
                count: 4,
                fix_commit: None,
            },
        ];
        let out = render_markdown(&h, 100_000);
        assert!(out.contains("## Recurring failures"));
        assert!(out.contains("×3 — fixed by commit `abc1234`"));
        assert!(out.contains("×4 — still failing"));
    }

    #[test]
    fn agents_md_view_rendered() {
        let out = render_agents_md(&sample(), 100_000);
        assert!(out.contains("# AGENTS.md — demo"));
        assert!(out.contains("Generated by Filo"));
        assert!(out.contains("## Project overview"));
        assert!(out.contains("## Decisions"));
    }
}
