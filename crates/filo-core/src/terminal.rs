use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Result};
use serde_json::json;

use crate::schema::{kinds, Event};
use crate::store::Store;

/// Maximum characters of captured output kept per stream (tail-biased).
pub const OUTPUT_CAP: usize = 2000;
const BUFFER_CAP: usize = 65536;

/// How a captured command is treated by the noise filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandClass {
    /// Routine success: not recorded at all.
    Skip,
    /// Transient failure (typo, Ctrl-C, syntax error): recorded, flagged noise.
    Noise,
    /// Meaningful event (verify success or structural failure): recorded.
    Signal,
}

const VERIFY_MARKERS: &[&str] = &[
    "cargo test",
    "cargo build",
    "cargo check",
    "cargo clippy",
    "cargo run",
    "npm test",
    "npm run",
    "pnpm test",
    "pnpm run",
    "yarn test",
    "pytest",
    "jest",
    "vitest",
    "playwright",
    "go test",
    "go build",
    "go vet",
    "make",
    "cmake",
    "gradle",
    "mvn",
    "dotnet test",
    "dotnet build",
    "tsc",
    "ruff",
    "eslint",
    "mypy",
    "pyright",
    "gcc",
    "g++",
    "clang",
    "rustc",
    "unittest",
];

const TRANSIENT_MARKERS: &[&str] = &[
    "command not found",
    "not recognized as",
    "syntax error",
    "unexpected token",
    "parse error",
];

/// Classify a command as Skip (noise), Noise (transient failure), or Signal.
pub fn classify(command: &str, exit_code: i32, stderr: &str) -> CommandClass {
    let cmd = command.to_lowercase();
    let err = stderr.to_lowercase();
    if exit_code == 0 {
        if VERIFY_MARKERS.iter().any(|m| cmd.contains(m)) {
            CommandClass::Signal
        } else {
            CommandClass::Skip
        }
    } else if exit_code == 127
        || exit_code == 130
        || TRANSIENT_MARKERS.iter().any(|m| err.contains(m))
    {
        CommandClass::Noise
    } else {
        CommandClass::Signal
    }
}

/// Truncate captured output to its tail, marking the cut.
pub fn truncate_output(s: &str) -> String {
    let trimmed = s.trim_end();
    let n = trimmed.chars().count();
    if n <= OUTPUT_CAP {
        return trimmed.to_string();
    }
    let tail: String = trimmed.chars().skip(n - OUTPUT_CAP).collect();
    format!("…(truncated)\n{tail}")
}

/// A terminal command to record.
pub struct CommandRecord {
    /// Command line as executed.
    pub command: String,
    /// Process exit code.
    pub exit_code: i32,
    /// Wall-clock duration, when known.
    pub duration_ms: Option<u64>,
    /// Working directory, when known.
    pub cwd: Option<String>,
    /// Captured stdout (truncated), when available.
    pub stdout: Option<String>,
    /// Captured stderr (truncated), when available.
    pub stderr: Option<String>,
}

/// Record a command event unless it classifies as Skip; returns the event.
pub fn record_command(store: &Store, rec: CommandRecord) -> Result<Option<Event>> {
    let class = classify(
        &rec.command,
        rec.exit_code,
        rec.stderr.as_deref().unwrap_or(""),
    );
    if class == CommandClass::Skip {
        return Ok(None);
    }
    let mut data = json!({
        "command": rec.command,
        "exit_code": rec.exit_code,
        "noise": class == CommandClass::Noise,
    });
    if let Some(d) = rec.duration_ms {
        data["duration_ms"] = json!(d);
    }
    if let Some(c) = rec.cwd {
        data["cwd"] = json!(c);
    }
    if let Some(s) = rec.stdout.filter(|s| !s.is_empty()) {
        data["stdout"] = json!(truncate_output(&s));
    }
    if let Some(s) = rec.stderr.filter(|s| !s.is_empty()) {
        data["stderr"] = json!(truncate_output(&s));
    }
    let ev = Event::new(kinds::COMMAND, "terminal", data);
    store.append(&ev)?;
    Ok(Some(ev))
}

/// Drain the shell spool into command events; returns how many were recorded.
pub fn drain_spool(store: &Store) -> Result<usize> {
    let spool = store.filo_dir().join("session").join("commands.spool");
    if !spool.is_file() {
        return Ok(0);
    }
    let processing = spool.with_extension("processing");
    if std::fs::rename(&spool, &processing).is_err() {
        return Ok(0);
    }
    let content = std::fs::read_to_string(&processing).unwrap_or_default();
    let mut n = 0;
    for line in content.lines() {
        let mut parts = line.splitn(3, '\t');
        let exit_code: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let duration_ms: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let command = parts.next().unwrap_or("").to_string();
        if command.is_empty() {
            continue;
        }
        let rec = CommandRecord {
            command,
            exit_code,
            duration_ms: Some(duration_ms),
            cwd: None,
            stdout: None,
            stderr: None,
        };
        if record_command(store, rec)?.is_some() {
            n += 1;
        }
    }
    let _ = std::fs::remove_file(&processing);
    Ok(n)
}

/// Run a command, stream its output live, capture it, and return its exit code.
pub fn run(store: Option<&Store>, argv: &[String]) -> Result<i32> {
    if argv.is_empty() {
        bail!("usage: filo run -- <command> [args...]");
    }
    let started = Instant::now();
    let mut child = match Command::new(&argv[0])
        .args(&argv[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && cfg!(windows) => Command::new("cmd")
            .arg("/C")
            .args(argv)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
        Err(e) => return Err(e.into()),
    };
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("child stdout was not piped"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("child stderr was not piped"))?;
    let h_out = std::thread::spawn(move || pump(stdout, std::io::stdout()));
    let h_err = std::thread::spawn(move || pump(stderr, std::io::stderr()));
    let status = child.wait()?;
    let out = h_out.join().unwrap_or_default();
    let err = h_err.join().unwrap_or_default();
    let code = status
        .code()
        .unwrap_or(if status.success() { 0 } else { 1 });
    if let Some(store) = store {
        let rec = CommandRecord {
            command: argv.join(" "),
            exit_code: code,
            duration_ms: Some(started.elapsed().as_millis() as u64),
            cwd: std::env::current_dir()
                .ok()
                .map(|p| p.display().to_string()),
            stdout: Some(out),
            stderr: Some(err),
        };
        if let Err(e) = record_command(store, rec) {
            eprintln!("filo: command capture skipped: {e:#}");
        }
    }
    Ok(code)
}

fn pump<R: Read, W: Write>(mut r: R, mut w: W) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match r.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let _ = w.write_all(&chunk[..n]);
                let _ = w.flush();
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > BUFFER_CAP {
                    let excess = buf.len() - BUFFER_CAP;
                    buf.drain(..excess);
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_filter_classification() {
        assert_eq!(classify("ls -la", 0, ""), CommandClass::Skip);
        assert_eq!(classify("git status", 0, ""), CommandClass::Skip);
        assert_eq!(classify("cd src && ls", 0, ""), CommandClass::Skip);
        assert_eq!(classify("cargo test", 0, ""), CommandClass::Signal);
        assert_eq!(
            classify("cargo test", 101, "test result: FAILED"),
            CommandClass::Signal
        );
        assert_eq!(classify("typo-cmd", 127, ""), CommandClass::Noise);
        assert_eq!(
            classify(
                "bash -c 'echo ('",
                2,
                "bash: syntax error near unexpected token"
            ),
            CommandClass::Noise
        );
        assert_eq!(
            classify("cargo build", 1, "error[E0308]: mismatched types"),
            CommandClass::Signal
        );
    }

    #[test]
    fn truncation_keeps_tail() {
        let s = format!("{}TAIL", "x".repeat(5000));
        let t = truncate_output(&s);
        assert!(t.ends_with("TAIL"));
        assert!(t.starts_with("…(truncated)"));
        assert!(t.chars().count() <= OUTPUT_CAP + 20);
        assert_eq!(truncate_output("short"), "short");
    }
}
