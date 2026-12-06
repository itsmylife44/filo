//! Filo core: the versioned `.filo/` schema, an append-only store, automatic
//! capture (git, terminal, tests, diagnostics), commit-triggered compaction,
//! offline vector search, prompt-ready export, and agent integrations.
//!
//! Everything is local and append-only: agents may add to history but the
//! decision log is never rewritten.

#![deny(missing_docs)]

/// Git capture: commit and branch events recorded by the installed hooks.
pub mod capture;
/// Commit-triggered session compaction (Ollama with a mechanical fallback).
pub mod compaction;
/// Diagnostics: what is configured, what is missing, and how to fix it.
pub mod doctor;
/// Handoff gathering and budgeted markdown / AGENTS.md rendering.
pub mod export;
/// Thin wrappers over git plumbing commands.
pub mod git;
/// Import context from another agent's handoff (JSON, markdown, or JSONL).
pub mod import;
/// Repository initialization: layout, hooks, and union-merge attributes.
pub mod init;
/// Agent integration artifacts (Claude Code, Codex, Cursor, Aider).
pub mod integrate;
/// Versioned `.filo/` event schema and manifest types.
pub mod schema;
/// Offline vector search over the decision log (sqlite-vec).
pub mod search;
/// Guided auto-setup: detect goal/stack/agents and configure integrations.
pub mod setup;
/// The append-only `.filo/` store.
pub mod store;
/// Terminal command capture, noise filtering, and `filo run`.
pub mod terminal;
/// Test-runner report ingestion (JUnit, pytest, Playwright) and flaky detection.
pub mod test_ingest;
/// The local offline web UI server.
pub mod ui;

pub use schema::{Event, Manifest, SCHEMA_VERSION};
pub use store::Store;
