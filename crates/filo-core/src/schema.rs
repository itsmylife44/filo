use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA_VERSION: u32 = 1;

pub mod kinds {
    pub const SESSION_START: &str = "session_start";
    pub const COMMIT: &str = "commit";
    pub const BRANCH: &str = "branch";
    pub const NOTE: &str = "note";
    pub const DECISION: &str = "decision";
    pub const DISCARDED: &str = "discarded";
    pub const TODO: &str = "todo";
    pub const BLOCKER: &str = "blocker";
    pub const COMMAND: &str = "command";
    pub const TEST_RESULT: &str = "test_result";
    pub const DIAGNOSTIC: &str = "diagnostic";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub v: u32,
    pub id: String,
    pub ts: DateTime<Utc>,
    pub kind: String,
    pub source: String,
    pub data: Value,
}

impl Event {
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

    pub fn text(&self) -> String {
        self.data
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn reason(&self) -> Option<String> {
        self.data
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: String,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitData {
    pub hash: String,
    pub short_hash: String,
    pub message: String,
    pub author: String,
    pub branch: String,
    pub files: Vec<FileChange>,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub filo_version: String,
    pub created_at: DateTime<Utc>,
    pub project: Project,
    pub capture: CaptureConfig,
    pub compaction: CompactionConfig,
    pub export: ExportConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub goal: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureConfig {
    pub git: bool,
    pub terminal: bool,
    pub tests: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionConfig {
    pub provider: String,
    pub model: String,
    pub url: String,
    pub trigger: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportConfig {
    pub default_budget_tokens: u32,
}

impl Manifest {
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
