//! Versioned `.filo/` event schema and manifest types (schema v1).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The current `.filo/` schema version. Readers skip events with a higher `v`.
pub const SCHEMA_VERSION: u32 = 1;

/// Known event `kind` strings. `kind` is an open string: unknown kinds are
/// preserved, never rejected.
pub mod kinds {
    /// Marks the beginning of a session (init or post-commit).
    pub const SESSION_START: &str = "session_start";
    /// A git commit captured by the post-commit hook.
    pub const COMMIT: &str = "commit";
    /// A branch checkout captured by the post-checkout hook.
    pub const BRANCH: &str = "branch";
    /// A free-form note registered by the developer.
    pub const NOTE: &str = "note";
    /// An architectural decision (long-term, append-only).
    pub const DECISION: &str = "decision";
    /// An approach that was tried and discarded, with its reason.
    pub const DISCARDED: &str = "discarded";
    /// A TODO / next action.
    pub const TODO: &str = "todo";
    /// Closes every earlier TODO with the same text.
    pub const DONE: &str = "done";
    /// An open blocker.
    pub const BLOCKER: &str = "blocker";
    /// A terminal command with its exit code and (optionally) output.
    pub const COMMAND: &str = "command";
    /// An ingested test-runner report.
    pub const TEST_RESULT: &str = "test_result";
    /// An LSP / editor diagnostic.
    pub const DIAGNOSTIC: &str = "diagnostic";
}

/// A single append-only event in the `.filo/` logs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    /// Schema version of this event.
    pub v: u32,
    /// Unique event id (UUID v4); used to dedup after union merges.
    pub id: String,
    /// UTC timestamp (RFC 3339).
    pub ts: DateTime<Utc>,
    /// Event kind (see [`kinds`]); an open string.
    pub kind: String,
    /// Who captured it: `git`, `terminal`, `tests`, `lsp`, `user`, `filo`, `import`.
    pub source: String,
    /// Kind-specific payload.
    pub data: Value,
}

impl Event {
    /// Create a new event at the current schema version with a fresh id and timestamp.
    pub fn new(kind: &str, source: &str, data: Value) -> Self {
        Self {
            v: SCHEMA_VERSION,
            id: uuid::Uuid::new_v4().to_string(),
            ts: Utc::now(),
            kind: kind.to_string(),
            source: source.to_string(),
            data,
        }
    }

    /// The `data.text` field, or an empty string when absent.
    pub fn text(&self) -> String {
        self.data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    /// The `data.reason` field, when present.
    pub fn reason(&self) -> Option<String> {
        self.data
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// One changed file within a commit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChange {
    /// Repo-relative path (forward slashes).
    pub path: String,
    /// Git status letter: A, M, D, R, C, T, U.
    pub status: String,
    /// Lines added.
    pub insertions: u32,
    /// Lines removed.
    pub deletions: u32,
}

/// Payload of a [`kinds::COMMIT`] event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitData {
    /// Full commit hash.
    pub hash: String,
    /// Abbreviated commit hash.
    pub short_hash: String,
    /// Full commit message.
    pub message: String,
    /// Commit author name.
    pub author: String,
    /// Branch the commit was made on.
    pub branch: String,
    /// Files changed by the commit.
    pub files: Vec<FileChange>,
    /// Total lines added.
    pub insertions: u32,
    /// Total lines removed.
    pub deletions: u32,
}

/// The `.filo/filo.json` manifest: project metadata and configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Schema version of the manifest.
    pub schema_version: u32,
    /// Filo version that created the manifest.
    pub filo_version: String,
    /// When the manifest was created.
    pub created_at: DateTime<Utc>,
    /// Project name and goal.
    pub project: Project,
    /// Which capture sources are enabled.
    pub capture: CaptureConfig,
    /// Compaction provider/model/url/trigger.
    pub compaction: CompactionConfig,
    /// Export defaults.
    pub export: ExportConfig,
}

/// Project identity used in handoffs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    /// Project name (defaults to the repo directory name).
    pub name: String,
    /// One-line project goal shown at the top of every handoff.
    pub goal: String,
}

/// Toggles for the capture sources.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureConfig {
    /// Capture git commits and branch checkouts via hooks.
    pub git: bool,
    /// Capture terminal commands via the shell wrappers.
    pub terminal: bool,
    /// Capture test-runner reports.
    pub tests: bool,
}

/// Configuration of the commit-triggered summarizer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionConfig {
    /// `ollama` for a local model, or `none` for the mechanical fallback only.
    pub provider: String,
    /// Ollama model name (default `qwen3:0.6b`).
    pub model: String,
    /// Ollama base URL; must be loopback.
    pub url: String,
    /// When to compact (currently `commit`).
    pub trigger: String,
}

/// Export defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportConfig {
    /// Default token budget for markdown handoffs.
    pub default_budget_tokens: u32,
}

impl Manifest {
    /// Build a manifest with sensible defaults for a new project.
    pub fn new(name: &str, goal: &str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            filo_version: env!("CARGO_PKG_VERSION").to_string(),
            created_at: Utc::now(),
            project: Project {
                name: name.to_string(),
                goal: goal.to_string(),
            },
            capture: CaptureConfig {
                git: true,
                terminal: false,
                tests: false,
            },
            compaction: CompactionConfig {
                provider: "ollama".to_string(),
                model: "qwen3:0.6b".to_string(),
                url: "http://127.0.0.1:11434".to_string(),
                trigger: "commit".to_string(),
            },
            export: ExportConfig {
                default_budget_tokens: 4000,
            },
        }
    }
}
