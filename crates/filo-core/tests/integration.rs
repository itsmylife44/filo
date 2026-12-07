use std::fs;
use std::path::Path;
use std::process::Command;

use filo_core::schema::{kinds, Event};
use filo_core::{capture, export, init, Store};
use serde_json::json;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn temp_repo() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init"]);
    git(dir.path(), &["config", "user.email", "test@filo.dev"]);
    git(dir.path(), &["config", "user.name", "Filo Test"]);
    fs::write(dir.path().join("hello.txt"), "hello\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-m", "initial commit"]);
    dir
}

#[test]
fn init_creates_layout_and_hooks() {
    let repo = temp_repo();
    let report = init::init(repo.path(), None, Some("test goal")).unwrap();
    assert!(!report.already_initialized);
    let store = Store::at(repo.path());
    assert!(store.manifest_path().is_file());
    assert!(store.session_path().is_file());
    assert!(store.ledger_path().is_file());
    assert!(store.archive_dir().is_dir());
    let manifest = store.manifest().unwrap();
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.project.goal, "test goal");
    let hooks = git_hooks_dir(repo.path());
    assert!(hooks.join("post-commit").is_file());
    assert!(hooks.join("post-checkout").is_file());
    let session = store.session_events().unwrap();
    assert_eq!(session.len(), 1);
    assert_eq!(session[0].kind, kinds::SESSION_START);
}

#[test]
fn init_is_idempotent_and_preserves_existing_hooks() {
    let repo = temp_repo();
    let hooks = git_hooks_dir(repo.path());
    fs::create_dir_all(&hooks).unwrap();
    fs::write(
        hooks.join("post-commit"),
        "#!/bin/sh\necho existing-user-hook\n",
    )
    .unwrap();
    init::init(repo.path(), None, None).unwrap();
    init::init(repo.path(), None, None).unwrap();
    let content = fs::read_to_string(hooks.join("post-commit")).unwrap();
    assert!(content.contains("echo existing-user-hook"));
    assert_eq!(content.matches("# >>> filo >>>").count(), 1);
    assert_eq!(content.matches("# <<< filo <<<").count(), 1);
}

#[test]
fn capture_commit_records_and_archives_session() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    fs::remove_file(git_hooks_dir(repo.path()).join("post-commit")).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::NOTE,
            "user",
            json!({"text": "trying approach A"}),
        ))
        .unwrap();
    fs::write(repo.path().join("hello.txt"), "hello\nworld\n").unwrap();
    git(repo.path(), &["add", "hello.txt"]);
    git(repo.path(), &["commit", "-m", "second commit"]);
    let ev = capture::commit(&store).unwrap();
    assert_eq!(ev.kind, kinds::COMMIT);
    let archives = store.archives().unwrap();
    assert_eq!(archives.len(), 1);
    let archived = filo_core::store::read_jsonl(&archives[0]).unwrap();
    assert!(archived.iter().any(|e| e.kind == kinds::NOTE));
    assert!(archived.iter().any(|e| e.kind == kinds::COMMIT));
    let session = store.session_events().unwrap();
    assert_eq!(session.len(), 1);
    assert_eq!(session[0].kind, kinds::SESSION_START);
    let data = &ev.data;
    assert_eq!(data["message"].as_str().unwrap().trim(), "second commit");
    assert_eq!(data["files"][0]["path"].as_str().unwrap(), "hello.txt");
    assert!(data["insertions"].as_u64().unwrap() >= 1);
}

#[test]
fn open_todos_carry_forward_until_done() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let note = |kind: &str, text: &str| {
        store
            .append(&Event::new(kind, "user", json!({ "text": text })))
            .unwrap();
    };
    note(kinds::TODO, "ship docs");
    note(kinds::TODO, "fix flaky test");
    note(kinds::DONE, "fix flaky test");
    // Far past the 12-archive retention window.
    for i in 0..15 {
        store.archive_session(&format!("c{i}")).unwrap();
    }
    let todos: Vec<String> = store
        .session_events()
        .unwrap()
        .iter()
        .filter(|e| e.kind == kinds::TODO)
        .map(|e| e.text())
        .collect();
    assert_eq!(todos, vec!["ship docs"]);
    let h = export::gather(&store).unwrap();
    let actions: Vec<&str> = h.next_actions.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(actions, vec!["ship docs"]);

    note(kinds::DONE, "ship docs");
    store.archive_session("final").unwrap();
    assert!(export::gather(&store).unwrap().next_actions.is_empty());
    assert!(!store
        .session_events()
        .unwrap()
        .iter()
        .any(|e| e.kind == kinds::TODO));
}

#[test]
fn decisions_are_append_only_and_persist_across_sessions() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use SQLite", "reason": "local-first, zero deps"}),
        ))
        .unwrap();
    store
        .append(&Event::new(
            kinds::DISCARDED,
            "user",
            json!({"text": "Redis", "reason": "insufficient memory"}),
        ))
        .unwrap();
    store.archive_session("test").unwrap();
    let decisions = store.decisions().unwrap();
    assert_eq!(decisions.len(), 2);
    let ledger = fs::read_to_string(store.ledger_path()).unwrap();
    assert!(ledger.contains("use SQLite"));
    assert!(ledger.contains("Redis"));
    store
        .append(&Event::new(
            kinds::NOTE,
            "user",
            json!({"text": "plain note"}),
        ))
        .unwrap();
    assert_eq!(store.decisions().unwrap().len(), 2);
}

#[test]
fn export_markdown_contains_context_and_respects_budget() {
    let repo = temp_repo();
    init::init(repo.path(), None, Some("ship the demo")).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use SQLite", "reason": "local-first"}),
        ))
        .unwrap();
    store
        .append(&Event::new(
            kinds::TODO,
            "user",
            json!({"text": "wire the export"}),
        ))
        .unwrap();
    capture::commit(&store).unwrap();
    let handoff = export::gather(&store).unwrap();
    assert_eq!(handoff.goal, "ship the demo");
    assert_eq!(handoff.commits.len(), 1);
    assert_eq!(handoff.decisions.len(), 1);
    assert_eq!(handoff.next_actions.len(), 1);
    let md = export::render_markdown(&handoff, 4000);
    assert!(md.contains("ship the demo"));
    assert!(md.contains("use SQLite"));
    assert!(md.contains("wire the export"));
    assert!(md.contains("initial commit") || md.contains("hello.txt"));
    assert!(export::estimate_tokens(&md) <= 4000);
    let json = serde_json::to_string(&handoff).unwrap();
    assert!(json.contains("\"schema_version\":1"));
}

#[test]
fn future_schema_events_are_skipped_not_crashed() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let mut line =
        serde_json::to_string(&Event::new(kinds::NOTE, "user", json!({"text": "ok"}))).unwrap();
    line.push('\n');
    line.push_str(
        "{\"v\":99,\"id\":\"x\",\"ts\":\"2026-01-01T00:00:00Z\",\"kind\":\"note\",\"source\":\"future\",\"data\":{\"text\":\"from the future\"}}\n",
    );
    line.push_str("not json at all\n");
    fs::write(store.session_path(), line).unwrap();
    let events = store.session_events().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].text(), "ok");
}

fn git_hooks_dir(repo: &Path) -> std::path::PathBuf {
    filo_core::git::hooks_dir(repo).unwrap()
}

#[test]
fn terminal_capture_filters_noise_and_keeps_failures() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let rec = |command: &str, exit_code: i32, stderr: &str| filo_core::terminal::CommandRecord {
        command: command.to_string(),
        exit_code: Some(exit_code),
        duration_ms: Some(5),
        cwd: None,
        stdout: None,
        stderr: if stderr.is_empty() {
            None
        } else {
            Some(stderr.to_string())
        },
    };
    assert!(
        filo_core::terminal::record_command(&store, rec("ls -la", 0, ""))
            .unwrap()
            .is_none()
    );
    assert!(
        filo_core::terminal::record_command(&store, rec("git status", 0, ""))
            .unwrap()
            .is_none()
    );
    let ev = filo_core::terminal::record_command(
        &store,
        rec("cargo test", 101, "test result: FAILED. 2 failed"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(ev.data["exit_code"].as_i64().unwrap(), 101);
    assert!(!ev.data["noise"].as_bool().unwrap());
    let noise = filo_core::terminal::record_command(&store, rec("cargoo test", 127, ""))
        .unwrap()
        .unwrap();
    assert!(noise.data["noise"].as_bool().unwrap());
    let events = store.session_events().unwrap();
    assert_eq!(
        events.iter().filter(|e| e.kind == kinds::COMMAND).count(),
        2
    );
    let handoff = export::gather(&store).unwrap();
    assert_eq!(handoff.failed_commands.len(), 1);
    assert_eq!(handoff.failed_commands[0].exit_code, 101);
    let md = export::render_markdown(&handoff, 4000);
    assert!(md.contains("## Failed commands"));
    assert!(md.contains("cargo test"));
    assert!(!md.contains("cargoo"));
}

#[test]
fn spool_drain_records_failures_and_skips_noise() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let spool = store.filo_dir().join("session").join("commands.spool");
    fs::write(
        &spool,
        "3\t10\tcargo test\n0\t1\tls -la\n127\t1\ttypo-cmd\n",
    )
    .unwrap();
    let n = filo_core::terminal::drain_spool(&store).unwrap();
    assert_eq!(n, 2);
    assert!(!spool.exists());
    let events = store.session_events().unwrap();
    let commands: Vec<&Event> = events.iter().filter(|e| e.kind == kinds::COMMAND).collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].data["exit_code"].as_i64().unwrap(), 3);
    assert!(!commands[0].data["noise"].as_bool().unwrap());
    assert!(commands[1].data["noise"].as_bool().unwrap());
    assert_eq!(filo_core::terminal::drain_spool(&store).unwrap(), 0);
}

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn junit_fixture_ingests() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let ev = filo_core::test_ingest::ingest(&store, &fixture("junit.xml")).unwrap();
    let d = &ev.data;
    assert_eq!(d["runner"].as_str().unwrap(), "junit");
    assert_eq!(d["total"].as_u64().unwrap(), 5);
    assert_eq!(d["failed"].as_u64().unwrap(), 2);
    assert_eq!(d["skipped"].as_u64().unwrap(), 1);
    assert_eq!(d["passed"].as_u64().unwrap(), 2);
    assert_eq!(d["duration_ms"].as_u64().unwrap(), 500);
    let names: Vec<&str> = d["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"test_b"));
    assert!(names.contains(&"test_d"));
    assert!(d["failures"][0]["message"]
        .as_str()
        .unwrap()
        .contains("assert 1 == 2"));
}

#[test]
fn pytest_fixture_ingests() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let ev = filo_core::test_ingest::ingest(&store, &fixture("pytest.json")).unwrap();
    let d = &ev.data;
    assert_eq!(d["runner"].as_str().unwrap(), "pytest");
    assert_eq!(d["total"].as_u64().unwrap(), 3);
    assert_eq!(d["failed"].as_u64().unwrap(), 1);
    assert_eq!(d["passed"].as_u64().unwrap(), 2);
    assert_eq!(
        d["failures"][0]["name"].as_str().unwrap(),
        "test_math.py::test_div"
    );
    assert!(d["failures"][0]["message"]
        .as_str()
        .unwrap()
        .contains("AssertionError"));
}

#[test]
fn playwright_fixture_ingests() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let ev = filo_core::test_ingest::ingest(&store, &fixture("playwright.json")).unwrap();
    let d = &ev.data;
    assert_eq!(d["runner"].as_str().unwrap(), "playwright");
    assert_eq!(d["total"].as_u64().unwrap(), 3);
    assert_eq!(d["failed"].as_u64().unwrap(), 1);
    assert!(d["flaky"].as_bool().unwrap());
    assert!(d["failures"][0]["name"]
        .as_str()
        .unwrap()
        .contains("submits form"));
    assert!(d["failures"][0]["message"]
        .as_str()
        .unwrap()
        .contains("locator"));
}

#[test]
fn flaky_replay_detected() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let run1 = filo_core::test_ingest::ingest(&store, &fixture("pytest_flaky_run1.json")).unwrap();
    assert!(!run1.data["flaky"].as_bool().unwrap());
    let run2 = filo_core::test_ingest::ingest(&store, &fixture("pytest_flaky_run2.json")).unwrap();
    assert!(run2.data["flaky"].as_bool().unwrap());
    assert_eq!(
        run2.data["flaky_tests"][0].as_str().unwrap(),
        "test_math.py::test_sub"
    );
}

#[test]
fn test_results_appear_in_handoff() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    filo_core::test_ingest::ingest(&store, &fixture("pytest.json")).unwrap();
    let handoff = export::gather(&store).unwrap();
    assert_eq!(handoff.test_runs.len(), 1);
    assert_eq!(handoff.test_runs[0].failed, 1);
    let md = export::render_markdown(&handoff, 4000);
    assert!(md.contains("## Test results"));
    assert!(md.contains("pytest: 1 failed / 3 total"));
    assert!(md.contains("test_math.py::test_div"));
}

#[test]
fn commit_triggers_compaction_with_mechanical_fallback() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    fs::remove_file(git_hooks_dir(repo.path()).join("post-commit")).unwrap();
    let store = Store::at(repo.path());
    let mut m = store.manifest().unwrap();
    m.compaction.provider = "ollama".to_string();
    m.compaction.url = "http://127.0.0.1:9".to_string();
    store.write_manifest(&m).unwrap();
    store
        .append(&Event::new(
            kinds::NOTE,
            "user",
            json!({"text": "tried approach A"}),
        ))
        .unwrap();
    fs::write(repo.path().join("hello.txt"), "hello\ncompaction\n").unwrap();
    git(repo.path(), &["add", "hello.txt"]);
    git(repo.path(), &["commit", "-m", "compaction trigger"]);
    capture::commit(&store).unwrap();
    let ledger = fs::read_to_string(store.ledger_path()).unwrap();
    assert!(ledger.contains("## Session summaries"));
    assert!(ledger.contains("compaction trigger"));
    assert!(ledger.contains("tried approach A"));
}

#[test]
fn hundred_sessions_keep_ledger_under_50kb() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let mut m = store.manifest().unwrap();
    m.compaction.provider = "none".to_string();
    store.write_manifest(&m).unwrap();
    for i in 0..100 {
        store
            .append(&Event::new(
                kinds::NOTE,
                "user",
                json!({"text": format!("session {i} note about the work")}),
            ))
            .unwrap();
        store
            .append(&Event::new(
                kinds::COMMAND,
                "terminal",
                json!({"command": "cargo test", "exit_code": 101, "noise": false}),
            ))
            .unwrap();
        store
            .append(&Event::new(
                kinds::TODO,
                "user",
                json!({"text": format!("todo {i}")}),
            ))
            .unwrap();
        if i % 10 == 0 {
            store
                .append(&Event::new(
                    kinds::DECISION,
                    "user",
                    json!({"text": format!("decision {i}"), "reason": "because"}),
                ))
                .unwrap();
        }
        if i == 99 {
            store
                .append(&Event::new(
                    kinds::BLOCKER,
                    "user",
                    json!({"text": "final blocker"}),
                ))
                .unwrap();
        }
        let label = format!("sim{i:03}");
        let events = store.archive_session(&label).unwrap();
        filo_core::compaction::compact_session(&store, &events, &label).unwrap();
    }
    let ledger_len = fs::metadata(store.ledger_path()).unwrap().len();
    assert!(ledger_len <= 50 * 1024, "ledger {ledger_len} bytes > 50KB");
    assert!(store.archives().unwrap().len() <= filo_core::compaction::RETENTION_ARCHIVES);
    assert_eq!(store.decisions().unwrap().len(), 10);
    let handoff = export::gather(&store).unwrap();
    let md = export::render_markdown(&handoff, 4000);
    assert!(export::estimate_tokens(&md) <= 4000);
    assert!(md.contains("decision 90"));
    assert!(md.contains("final blocker"));
}

#[test]
fn search_recall_at_five() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    fs::copy(fixture("search_decisions.jsonl"), store.decisions_path()).unwrap();
    let conn = filo_core::search::open_index(&store).unwrap();
    let queries: Vec<(&str, Vec<&str>)> = vec![
        ("sqlite vector index", vec!["d01", "d20"]),
        ("redis cache memory", vec!["d03", "d04"]),
        ("append-only decision log agents", vec!["d14", "d06"]),
        ("git hooks install", vec!["d10"]),
        ("flaky test detection", vec!["d13", "d12"]),
        ("handoff markdown export agents", vec!["d08"]),
        ("ollama local model compaction", vec!["d07"]),
        ("shell spool overhead", vec!["d16", "d17"]),
        ("license MIT schema", vec!["d15"]),
        ("offline embedding search", vec!["d19", "d20"]),
    ];
    let mut total = 0.0;
    for (q, relevant) in &queries {
        let hits = filo_core::search::search(&conn, q, 5).unwrap();
        let ids: std::collections::HashSet<&str> = hits.iter().map(|h| h.id.as_str()).collect();
        let found = relevant.iter().filter(|r| ids.contains(**r)).count();
        total += found as f64 / relevant.len() as f64;
    }
    let recall = total / queries.len() as f64;
    assert!(recall >= 0.8, "recall@5 = {recall:.2}");
}

#[test]
fn index_rebuild_1000_entries_under_1s() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let mut lines = String::new();
    for i in 0..1000 {
        let ev = Event::new(
            kinds::DECISION,
            "user",
            json!({"text": format!("decision {i} about topic {} with rationale", i % 20), "reason": format!("reason {i}")}),
        );
        lines.push_str(&serde_json::to_string(&ev).unwrap());
        lines.push('\n');
    }
    fs::write(store.decisions_path(), lines).unwrap();
    let start = std::time::Instant::now();
    let conn = filo_core::search::open_index(&store).unwrap();
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(1),
        "rebuild took {elapsed:?}"
    );
    let hits = filo_core::search::search(&conn, "topic 7", 5).unwrap();
    assert!(!hits.is_empty());
}

#[test]
fn index_auto_rebuilds_when_decisions_change() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use SQLite for the index"}),
        ))
        .unwrap();
    let conn = filo_core::search::open_index(&store).unwrap();
    let hits = filo_core::search::search(&conn, "sqlite index", 5).unwrap();
    assert_eq!(hits.len(), 1);
    drop(conn);
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use Postgres for billing"}),
        ))
        .unwrap();
    let conn2 = filo_core::search::open_index(&store).unwrap();
    let hits2 = filo_core::search::search(&conn2, "postgres billing", 5).unwrap();
    assert_eq!(hits2[0].text, "use Postgres for billing");
}

fn seed_agent_a(repo: &Path) -> Store {
    init::init(repo, None, Some("agent A goal")).unwrap();
    let store = Store::at(repo);
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use SQLite", "reason": "local-first"}),
        ))
        .unwrap();
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "append-only ledger", "reason": "no hallucination overwrite"}),
        ))
        .unwrap();
    store
        .append(&Event::new(
            kinds::BLOCKER,
            "user",
            json!({"text": "disk quota exceeded"}),
        ))
        .unwrap();
    store
        .append(&Event::new(kinds::TODO, "user", json!({"text": "wire CI"})))
        .unwrap();
    store
}

#[test]
fn import_json_roundtrip_preserves_decisions_and_blockers() {
    let a = temp_repo();
    let sa = seed_agent_a(a.path());
    let handoff = export::gather(&sa).unwrap();
    let file = a.path().join("handoff.json");
    fs::write(&file, serde_json::to_string_pretty(&handoff).unwrap()).unwrap();

    let b = temp_repo();
    init::init(b.path(), None, None).unwrap();
    let sb = Store::at(b.path());
    let report = filo_core::import::import(&sb, &file).unwrap();
    assert!(report.imported >= 4);
    let decisions = sb.decisions().unwrap();
    assert_eq!(decisions.len(), 2);
    assert!(decisions
        .iter()
        .any(|e| e.text() == "use SQLite" && e.reason().as_deref() == Some("local-first")));
    let session = sb.session_events().unwrap();
    assert!(session
        .iter()
        .any(|e| e.kind == kinds::BLOCKER && e.text() == "disk quota exceeded"));
    assert!(session
        .iter()
        .any(|e| e.kind == kinds::TODO && e.text() == "wire CI"));
}

#[test]
fn import_markdown_roundtrip_preserves_decisions_and_blockers() {
    let a = temp_repo();
    let sa = seed_agent_a(a.path());
    let handoff = export::gather(&sa).unwrap();
    let file = a.path().join("handoff.md");
    fs::write(&file, export::render_markdown(&handoff, 100_000)).unwrap();

    let b = temp_repo();
    init::init(b.path(), None, None).unwrap();
    let sb = Store::at(b.path());
    filo_core::import::import(&sb, &file).unwrap();
    let decisions = sb.decisions().unwrap();
    assert_eq!(decisions.len(), 2);
    assert!(decisions
        .iter()
        .any(|e| e.text() == "use SQLite" && e.reason().as_deref() == Some("local-first")));
    let session = sb.session_events().unwrap();
    assert!(session
        .iter()
        .any(|e| e.kind == kinds::BLOCKER && e.text() == "disk quota exceeded"));
}

#[test]
fn import_skips_duplicates() {
    let a = temp_repo();
    let sa = seed_agent_a(a.path());
    let handoff = export::gather(&sa).unwrap();
    let file = a.path().join("handoff.json");
    fs::write(&file, serde_json::to_string_pretty(&handoff).unwrap()).unwrap();

    let b = temp_repo();
    init::init(b.path(), None, None).unwrap();
    let sb = Store::at(b.path());
    let first = filo_core::import::import(&sb, &file).unwrap();
    assert!(first.imported >= 4);
    let second = filo_core::import::import(&sb, &file).unwrap();
    assert_eq!(second.imported, 0);
    assert!(second.skipped >= 4);
}

#[test]
fn recurring_failure_linked_to_fix_commit() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let base = chrono::Utc::now();
    for i in 0..3 {
        let mut ev = Event::new(
            kinds::COMMAND,
            "terminal",
            json!({"command": "cargo test", "exit_code": 101, "noise": false}),
        );
        ev.ts = base + chrono::Duration::seconds(i);
        store.append(&ev).unwrap();
    }
    let mut commit = Event::new(
        kinds::COMMIT,
        "git",
        json!({"hash": "fix1234", "short_hash": "fix1234", "message": "fix the test", "author": "dev", "branch": "main", "files": [], "insertions": 1, "deletions": 1}),
    );
    commit.ts = base + chrono::Duration::seconds(10);
    store.append(&commit).unwrap();
    for i in 0..3 {
        let mut ev = Event::new(
            kinds::COMMAND,
            "terminal",
            json!({"command": "npm build", "exit_code": 1, "noise": false}),
        );
        ev.ts = base + chrono::Duration::seconds(20 + i);
        store.append(&ev).unwrap();
    }
    let h = export::gather(&store).unwrap();
    assert_eq!(h.recurring_failures.len(), 2);
    let fixed = h
        .recurring_failures
        .iter()
        .find(|r| r.command == "cargo test")
        .unwrap();
    assert_eq!(fixed.count, 3);
    assert_eq!(fixed.fix_commit.as_deref(), Some("fix1234"));
    let open = h
        .recurring_failures
        .iter()
        .find(|r| r.command == "npm build")
        .unwrap();
    assert_eq!(open.fix_commit, None);
    let md = export::render_markdown(&h, 4000);
    assert!(md.contains("## Recurring failures"));
    assert!(md.contains("fixed by commit `fix1234`"));
    assert!(md.contains("still failing"));
}

#[test]
fn integrate_claude_code_merges_settings_idempotently() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let settings = repo.path().join(".claude").join("settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#).unwrap();
    let store = Store::at(repo.path());
    filo_core::integrate::integrate(&store, "claude-code", true).unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert!(v["permissions"]["allow"].is_array());
    assert!(v["hooks"]["PostToolUse"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .contains("filo capture hook"));
    filo_core::integrate::integrate(&store, "claude-code", true).unwrap();
    let v2: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v2["hooks"]["PostToolUse"].as_array().unwrap().len(), 1);
}

#[test]
fn integrate_codex_guards_foreign_agents_md() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let target = repo.path().join("AGENTS.md");
    fs::write(&target, "# hand written\n").unwrap();
    assert!(filo_core::integrate::integrate(&store, "codex", true).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "# hand written\n");
    fs::remove_file(&target).unwrap();
    filo_core::integrate::integrate(&store, "codex", true).unwrap();
    let content = fs::read_to_string(&target).unwrap();
    assert!(content.contains("Generated by Filo"));
    assert!(content.contains("# AGENTS.md"));
    filo_core::integrate::integrate(&store, "codex", true).unwrap();
}

#[test]
fn integrate_cursor_and_aider_write_views() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    filo_core::integrate::integrate(&store, "cursor", true).unwrap();
    let mdc = fs::read_to_string(
        repo.path()
            .join(".cursor")
            .join("rules")
            .join("filo-context.mdc"),
    )
    .unwrap();
    assert!(mdc.contains("alwaysApply: true"));
    assert!(mdc.contains("Generated by Filo"));
    filo_core::integrate::integrate(&store, "aider", true).unwrap();
    let conv = fs::read_to_string(repo.path().join("CONVENTIONS.md")).unwrap();
    assert!(conv.contains("Generated by Filo"));
}

#[test]
fn integrate_cursor_and_codex_merge_capture_hooks() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let cursor = repo.path().join(".cursor").join("hooks.json");
    fs::create_dir_all(cursor.parent().unwrap()).unwrap();
    fs::write(
        &cursor,
        r#"{"version":1,"hooks":{"postToolUse":[{"command":"./mine.sh"}]}}"#,
    )
    .unwrap();
    for _ in 0..2 {
        filo_core::integrate::integrate(&store, "cursor", true).unwrap();
        filo_core::integrate::integrate(&store, "codex", true).unwrap();
    }
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&cursor).unwrap()).unwrap();
    let post = v["hooks"]["postToolUse"].as_array().unwrap();
    assert_eq!(post.len(), 2, "user hook kept, filo hook not duplicated");
    assert_eq!(post[0]["command"], "./mine.sh");
    assert_eq!(post[1]["command"], "filo capture hook");
    assert_eq!(post[1]["matcher"], "Shell");
    assert_eq!(
        v["hooks"]["postToolUseFailure"].as_array().unwrap().len(),
        1
    );
    let codex: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo.path().join(".codex").join("hooks.json")).unwrap(),
    )
    .unwrap();
    let entries = codex["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["hooks"][0]["command"], "filo capture hook");
}

#[test]
fn agent_hook_command_is_recorded() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let payload = json!({"hook_event_name":"postToolUse","tool_name":"Shell",
        "tool_input":{"command":"cargo build"},"tool_output":"{\"exitCode\":101,\"stdout\":\"error\"}"});
    let rec = filo_core::terminal::agent_hook_record(&payload).unwrap();
    filo_core::terminal::record_command(&store, rec).unwrap();
    let h = export::gather(&store).unwrap();
    assert_eq!(h.failed_commands[0].command, "cargo build");
    assert_eq!(h.failed_commands[0].exit_code, 101);
}

#[test]
fn diagnostic_event_captured() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::DIAGNOSTIC,
            "lsp",
            json!({"file": "src/main.rs", "line": 10, "severity": "error", "message": "mismatched types", "tool": "rust-analyzer"}),
        ))
        .unwrap();
    let events = store.session_events().unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == kinds::DIAGNOSTIC && e.data["file"] == "src/main.rs"));
}

#[test]
fn gitattributes_union_block_idempotent() {
    let repo = temp_repo();
    let attrs = repo.path().join(".gitattributes");
    fs::write(&attrs, "*.rs text eol=lf\n").unwrap();
    init::init(repo.path(), None, None).unwrap();
    init::init(repo.path(), None, None).unwrap();
    let content = fs::read_to_string(&attrs).unwrap();
    assert!(content.contains("*.rs text eol=lf"));
    assert_eq!(content.matches("# >>> filo >>>").count(), 1);
    assert!(content.contains(".filo/decisions/decisions.jsonl merge=union"));
}

#[test]
fn two_clones_merge_decisions_without_conflicts() {
    let a = temp_repo();
    init::init(a.path(), None, None).unwrap();
    git(a.path(), &["add", "-A"]);
    git(a.path(), &["commit", "-m", "filo init"]);
    let b_parent = tempfile::tempdir().unwrap();
    let b = b_parent.path().join("clone");
    let out = Command::new("git")
        .arg("clone")
        .arg(a.path())
        .arg(&b)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "clone failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    git(&b, &["config", "user.email", "b@filo.dev"]);
    git(&b, &["config", "user.name", "B"]);
    let sa = Store::at(a.path());
    let sb = Store::at(&b);
    sa.append(&Event::new(
        kinds::DECISION,
        "user",
        json!({"text": "decision from A", "reason": "ra"}),
    ))
    .unwrap();
    sb.append(&Event::new(
        kinds::DECISION,
        "user",
        json!({"text": "decision from B", "reason": "rb"}),
    ))
    .unwrap();
    git(a.path(), &["add", "-A"]);
    git(a.path(), &["commit", "-m", "A decision"]);
    git(&b, &["add", "-A"]);
    git(&b, &["commit", "-m", "B decision"]);
    git(&b, &["fetch", "origin"]);
    let branch = filo_core::git::git(a.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap();
    let merge = Command::new("git")
        .arg("-C")
        .arg(&b)
        .arg("merge")
        .arg("--no-edit")
        .arg(format!("origin/{branch}"))
        .output()
        .unwrap();
    assert!(
        merge.status.success(),
        "merge conflicted: {}",
        String::from_utf8_lossy(&merge.stderr)
    );
    let decisions = sb.decisions().unwrap();
    assert!(decisions.iter().any(|e| e.text() == "decision from A"));
    assert!(decisions.iter().any(|e| e.text() == "decision from B"));
}

#[test]
fn monorepo_handoff_scoped_to_subproject() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    fs::remove_file(git_hooks_dir(repo.path()).join("post-commit")).unwrap();
    let store = Store::at(repo.path());
    fs::create_dir_all(repo.path().join("packages/api")).unwrap();
    fs::create_dir_all(repo.path().join("packages/web")).unwrap();
    fs::write(repo.path().join("packages/api/lib.rs"), "pub fn a() {}\n").unwrap();
    git(repo.path(), &["add", "packages/api/lib.rs"]);
    git(repo.path(), &["commit", "-m", "api: add lib"]);
    capture::commit(&store).unwrap();
    fs::write(
        repo.path().join("packages/web/app.ts"),
        "export const b = 1;\n",
    )
    .unwrap();
    git(repo.path(), &["add", "packages/web/app.ts"]);
    git(repo.path(), &["commit", "-m", "web: add app"]);
    capture::commit(&store).unwrap();
    let scoped = export::gather_scoped(&store, Some("packages/api")).unwrap();
    assert!(!scoped.files_touched.is_empty());
    assert!(scoped
        .files_touched
        .iter()
        .all(|p| p.starts_with("packages/api/")));
    assert_eq!(scoped.commits.len(), 1);
    assert!(scoped.commits[0].message.contains("api"));
    let full = export::gather(&store).unwrap();
    assert_eq!(full.commits.len(), 2);
    assert!(full.files_touched.len() > scoped.files_touched.len());
}

#[test]
fn read_jsonl_dedups_by_id() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let ev = Event::new(kinds::DECISION, "user", json!({"text": "same decision"}));
    let line = serde_json::to_string(&ev).unwrap();
    fs::write(store.decisions_path(), format!("{line}\n{line}\n")).unwrap();
    assert_eq!(store.decisions().unwrap().len(), 1);
}

#[test]
fn ui_routes_serve_offline_context() {
    let repo = temp_repo();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    store
        .append(&Event::new(
            kinds::DECISION,
            "user",
            json!({"text": "use SQLite for the index", "reason": "local-first"}),
        ))
        .unwrap();
    let root = filo_core::ui::route(&store, "/");
    assert_eq!(root.status, 200);
    assert!(root.body.contains("<html"));
    assert!(!root.body.contains("http://") && !root.body.contains("https://"));
    let ctx = filo_core::ui::route(&store, "/api/context");
    assert_eq!(ctx.status, 200);
    assert!(ctx.body.contains("use SQLite for the index"));
    let hits = filo_core::ui::route(&store, "/api/search?q=sqlite%20index");
    assert_eq!(hits.status, 200);
    assert!(hits.body.contains("use SQLite for the index"));
    let missing = filo_core::ui::route(&store, "/nope");
    assert_eq!(missing.status, 404);
}

#[test]
fn setup_detects_goal_and_writes_mcp_and_wrappers() {
    let repo = temp_repo();
    fs::write(
        repo.path().join("Cargo.toml"),
        "[package]\nname = \"demo\"\ndescription = \"a test project goal\"\n",
    )
    .unwrap();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let report = filo_core::setup::enhance(&store).unwrap();
    assert_eq!(report.goal.as_deref(), Some("a test project goal"));
    assert_eq!(
        store.manifest().unwrap().project.goal,
        "a test project goal"
    );
    assert!(store.filo_dir().join("mcp").join("server.mjs").is_file());
    assert!(store
        .filo_dir()
        .join("shell")
        .join("filo.bash.sh")
        .is_file());
    assert!(store.filo_dir().join("shell").join("filo.ps1").is_file());
}

#[test]
fn setup_configures_detected_claude_agent() {
    let repo = temp_repo();
    fs::create_dir_all(repo.path().join(".claude")).unwrap();
    init::init(repo.path(), None, None).unwrap();
    let store = Store::at(repo.path());
    let report = filo_core::setup::enhance(&store).unwrap();
    assert!(report.agents.iter().any(|a| a.agent == "claude-code"));
    let mcp = fs::read_to_string(repo.path().join(".mcp.json")).unwrap();
    assert!(mcp.contains("filo"));
    assert!(mcp.contains("server.mjs"));
    let settings = fs::read_to_string(repo.path().join(".claude").join("settings.json")).unwrap();
    assert!(settings.contains("filo capture hook"));
}

#[test]
fn doctor_reports_missing_then_configured() {
    let repo = temp_repo();
    let before = filo_core::doctor::diagnose(repo.path());
    let init_check = before.iter().find(|c| c.name == "initialized").unwrap();
    assert!(!init_check.ok);
    assert!(init_check.fix.is_some());

    init::init(repo.path(), None, Some("goal")).unwrap();
    let store = Store::at(repo.path());
    filo_core::setup::enhance(&store).unwrap();
    let after = filo_core::doctor::diagnose(repo.path());
    for name in [
        "initialized",
        "git hooks",
        "union merge",
        "MCP server",
        "project goal",
    ] {
        let c = after.iter().find(|c| c.name == name).unwrap();
        assert!(c.ok, "{name} should be ok");
    }
}
