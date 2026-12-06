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
