use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use serde_json::json;

use filo_core::schema::{kinds, Event};
use filo_core::{
    capture, doctor, export, import, init, integrate, search, setup, terminal, test_ingest, ui,
    Store,
};

#[derive(Parser)]
#[command(
    name = "filo",
    version,
    about = "The thread between your AI agents - local, automatic engineering context"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Initialize .filo/ and install Git capture hooks in the current repo
    Init {
        #[arg(long)]
        goal: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Register a note, decision, discarded approach, todo or blocker (`--kind done` closes a todo with the same text)
    Note {
        text: String,
        #[arg(long, default_value = "note", value_parser = ["note", "decision", "discarded", "todo", "done", "blocker"])]
        kind: String,
        #[arg(long)]
        why: Option<String>,
    },
    /// Set the project goal used in handoff exports
    Goal { text: String },
    /// Show the current captured context
    Status,
    /// Capture events (called by Git hooks; safe no-op when not initialized)
    Capture {
        #[command(subcommand)]
        what: CaptureCmd,
    },
    /// Generate a prompt-ready context package
    Export {
        #[arg(long, default_value = "markdown", value_parser = ["markdown", "json", "agents-md"])]
        format: String,
        #[arg(long)]
        budget: Option<usize>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        scope: Option<String>,
    },
    /// Alias for `export --format markdown`
    Handoff {
        #[arg(long)]
        budget: Option<usize>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        scope: Option<String>,
    },
    /// Run a command, stream its output live, and capture it as context
    Run {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        argv: Vec<String>,
    },
    /// Search the decision log with the local vector index (offline)
    Search {
        query: String,
        #[arg(long, default_value = "5")]
        limit: usize,
        #[arg(long, default_value = "text", value_parser = ["text", "json"])]
        format: String,
        #[arg(long)]
        rebuild: bool,
    },
    /// Import context from another agent/session (Filo JSON or markdown handoff)
    Import { file: PathBuf },
    /// Generate agent integration artifacts (dry-run by default; --write to apply)
    Integrate {
        #[arg(value_parser = ["claude-code", "codex", "cursor", "aider"])]
        agent: String,
        #[arg(long)]
        write: bool,
    },
    /// Serve the local offline UI (timeline, decision graph, search) on 127.0.0.1
    Ui {
        #[arg(long, default_value = "7777")]
        port: u16,
    },
    /// Diagnose what is configured (hooks, capture, MCP, agents) and what is missing
    Doctor,
}

#[derive(Subcommand)]
enum CaptureCmd {
    Commit,
    Branch {
        prev: String,
        new: String,
        flag: String,
    },
    Command {
        #[arg(long)]
        command: String,
        #[arg(long)]
        exit_code: i32,
        #[arg(long)]
        duration_ms: Option<u64>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        stdout: Option<String>,
        #[arg(long)]
        stderr: Option<String>,
    },
    Drain,
    /// Read an agent post-tool hook payload (Claude Code, Codex, Cursor) from stdin
    Hook,
    Tests {
        file: PathBuf,
    },
    Diagnostic {
        #[arg(long)]
        file: String,
        #[arg(long)]
        line: Option<u32>,
        #[arg(long, default_value = "error", value_parser = ["error", "warning", "info", "hint"])]
        severity: String,
        #[arg(long)]
        message: String,
        #[arg(long)]
        tool: Option<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("filo: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let Some(cmd) = cli.cmd else {
        print_overview(&cwd);
        return Ok(());
    };
    match cmd {
        Cmd::Init { goal, name } => {
            let report = init::init(&cwd, name.as_deref(), goal.as_deref())?;
            if report.already_initialized {
                println!("filo: already initialized — hooks refreshed");
            } else {
                println!("filo: initialized {}", report.filo_dir.display());
            }
            for hook in &report.hooks {
                println!("filo: hook installed {}", hook.display());
            }
            println!(
                "filo: union merge configured {}",
                report.gitattributes.display()
            );
            let resolved = init::resolve_filo_binary(
                std::env::var("FILO_BIN").ok().as_deref(),
                std::env::var_os("PATH").as_deref(),
            );
            if resolved.is_none() {
                eprintln!("filo: WARNING — `filo` is not resolvable from PATH, so the git hooks will silently no-op and automatic capture will NOT work.");
                eprintln!("filo: fix: install with `cargo install --path crates/filo-cli`, or set FILO_BIN to the binary path.");
                if let Ok(exe) = std::env::current_exe() {
                    eprintln!("filo: e.g. FILO_BIN={}", exe.display());
                }
            }
            println!("filo: every commit is now captured automatically.");
            let store = Store::find(&cwd)?;
            match setup::enhance(&store) {
                Ok(s) => {
                    println!();
                    println!("Automatic now:");
                    println!("  - git commits captured on every commit (hooks)");
                    println!("  - union merge for the decision log (team-safe)");
                    if !s.stack.is_empty() {
                        println!("  - stack detected: {}", s.stack.join(", "));
                    }
                    for a in &s.automatic {
                        println!("  - {a}");
                    }
                    if !s.agents.is_empty() {
                        let names: Vec<&str> = s.agents.iter().map(|a| a.agent).collect();
                        println!("  - agents detected: {}", names.join(", "));
                    }
                    if !s.manual.is_empty() {
                        println!();
                        println!("Manual step(s) left:");
                        for m in &s.manual {
                            println!("  - {m}");
                        }
                    }
                    println!();
                    println!("Run `filo doctor` to verify, `filo handoff` to switch agents.");
                }
                Err(e) => eprintln!("filo: auto-setup partial: {e:#}"),
            }
        }
        Cmd::Capture {
            what: CaptureCmd::Hook,
        } => {
            // Never fail or print noise: agents treat hook errors as tool errors.
            // `{}` is a valid no-op response for every agent's hook protocol.
            let mut input = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
            let parsed = serde_json::from_str(&input)
                .ok()
                .and_then(|v| terminal::agent_hook_record(&v));
            if let Some(rec) = parsed {
                let dir = rec
                    .cwd
                    .clone()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| cwd.clone());
                if let Ok(store) = Store::find(&dir) {
                    let _ = terminal::record_command(&store, rec);
                }
            }
            println!("{{}}");
        }
        Cmd::Capture { what } => {
            let store = match Store::find(&cwd) {
                Ok(s) => s,
                Err(_) => return Ok(()),
            };
            let result = match what {
                CaptureCmd::Commit => {
                    let _ = terminal::drain_spool(&store);
                    capture::commit(&store).map(|ev| {
                        println!(
                            "filo: commit captured {}",
                            ev.data
                                .get("short_hash")
                                .and_then(|v| v.as_str())
                                .unwrap_or("?")
                        );
                    })
                }
                CaptureCmd::Branch { prev, new, flag } => {
                    capture::branch(&store, &prev, &new, &flag).map(|_| ())
                }
                CaptureCmd::Command {
                    command,
                    exit_code,
                    duration_ms,
                    cwd,
                    stdout,
                    stderr,
                } => terminal::record_command(
                    &store,
                    terminal::CommandRecord {
                        command,
                        exit_code: Some(exit_code),
                        duration_ms,
                        cwd,
                        stdout,
                        stderr,
                    },
                )
                .map(|_| ()),
                CaptureCmd::Drain => terminal::drain_spool(&store).map(|_| ()),
                CaptureCmd::Hook => Ok(()), // handled above
                CaptureCmd::Diagnostic {
                    file,
                    line,
                    severity,
                    message,
                    tool,
                } => {
                    let mut data = json!({"file": file, "severity": severity, "message": message});
                    if let Some(l) = line {
                        data["line"] = json!(l);
                    }
                    if let Some(t) = tool {
                        data["tool"] = json!(t);
                    }
                    store
                        .append(&Event::new(kinds::DIAGNOSTIC, "lsp", data))
                        .map(|_| ())
                }
                CaptureCmd::Tests { file } => test_ingest::ingest(&store, &file).map(|ev| {
                    let d = &ev.data;
                    println!(
                        "filo: tests captured — {}: {} failed / {} total{}",
                        d.get("runner").and_then(|v| v.as_str()).unwrap_or("?"),
                        d.get("failed").and_then(|v| v.as_u64()).unwrap_or(0),
                        d.get("total").and_then(|v| v.as_u64()).unwrap_or(0),
                        if d.get("flaky").and_then(|v| v.as_bool()) == Some(true) {
                            " (flaky)"
                        } else {
                            ""
                        }
                    );
                }),
            };
            if let Err(e) = result {
                eprintln!("filo: capture skipped: {e:#}");
            }
        }
        Cmd::Note { text, kind, why } => {
            let store = Store::find(&cwd)?;
            let mut data = json!({ "text": text });
            if let Some(why) = why {
                data["reason"] = json!(why);
            }
            store.append(&Event::new(&kind, "user", data))?;
            println!("filo: {kind} recorded");
        }
        Cmd::Goal { text } => {
            let store = Store::find(&cwd)?;
            let mut manifest = store.manifest()?;
            manifest.project.goal = text;
            store.write_manifest(&manifest)?;
            println!("filo: goal updated");
        }
        Cmd::Status => {
            let store = Store::find(&cwd)?;
            let _ = terminal::drain_spool(&store);
            let manifest = store.manifest()?;
            let session = store.session_events()?;
            let decisions = store.decisions()?;
            let archives = store.archives()?;
            let recent = store.recent_events(12)?;
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for ev in &session {
                *counts.entry(ev.kind.clone()).or_default() += 1;
            }
            let last_commit = recent.iter().rev().find(|e| e.kind == kinds::COMMIT);
            let n_decisions = decisions
                .iter()
                .filter(|e| e.kind == kinds::DECISION)
                .count();
            let n_discarded = decisions
                .iter()
                .filter(|e| e.kind == kinds::DISCARDED)
                .count();
            println!("filo — {}", manifest.project.name);
            println!(
                "goal: {}",
                if manifest.project.goal.is_empty() {
                    "(not set)"
                } else {
                    &manifest.project.goal
                }
            );
            println!("active session: {} event(s)", session.len());
            for (kind, n) in &counts {
                println!("  {kind}: {n}");
            }
            match last_commit {
                Some(ev) => println!(
                    "last commit: {} {}",
                    ev.data
                        .get("short_hash")
                        .and_then(|v| v.as_str())
                        .unwrap_or("?"),
                    ev.data
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .lines()
                        .next()
                        .unwrap_or("")
                ),
                None => println!("last commit: (none captured yet)"),
            }
            println!("decision log: {n_decisions} decision(s), {n_discarded} discarded");
            println!("archived sessions: {}", archives.len());
        }
        Cmd::Export {
            format,
            budget,
            out,
            scope,
        } => {
            emit_handoff(&cwd, &format, budget, out, scope.as_deref())?;
        }
        Cmd::Handoff { budget, out, scope } => {
            emit_handoff(&cwd, "markdown", budget, out, scope.as_deref())?;
        }
        Cmd::Run { argv } => {
            let store = Store::find(&cwd).ok();
            let code = terminal::run(store.as_ref(), &argv)?;
            std::process::exit(code);
        }
        Cmd::Search {
            query,
            limit,
            format,
            rebuild,
        } => {
            let store = Store::find(&cwd)?;
            if rebuild {
                let path = search::index_path(&store);
                if path.exists() {
                    std::fs::remove_file(&path)?;
                }
            }
            let conn = search::open_index(&store)?;
            let hits = search::search(&conn, &query, limit)?;
            if format == "json" {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"query": query, "results": hits}))?
                );
            } else if hits.is_empty() {
                println!("filo: no matching decisions");
            } else {
                for (i, h) in hits.iter().enumerate() {
                    println!(
                        "{}. [{}] {}{} (dist {:.3})",
                        i + 1,
                        h.kind,
                        h.text,
                        h.reason
                            .as_deref()
                            .map(|r| format!(" — {r}"))
                            .unwrap_or_default(),
                        h.distance
                    );
                }
            }
        }
        Cmd::Import { file } => {
            let store = Store::find(&cwd)?;
            let report = import::import(&store, &file)?;
            println!(
                "filo: imported {} entries ({} duplicates skipped)",
                report.imported, report.skipped
            );
        }
        Cmd::Integrate { agent, write } => {
            let store = Store::find(&cwd)?;
            let report = integrate::integrate(&store, &agent, write)?;
            for path in &report.written {
                println!("filo: wrote {}", path.display());
            }
            for note in &report.notes {
                println!("filo: {note}");
            }
        }
        Cmd::Ui { port } => {
            let store = Store::find(&cwd)?;
            ui::serve(&store, port)?;
        }
        Cmd::Doctor => {
            let checks = doctor::diagnose(&cwd);
            println!("filo doctor");
            for c in &checks {
                println!(
                    "  [{}] {} — {}",
                    if c.ok { "ok" } else { "--" },
                    c.name,
                    c.detail
                );
                if !c.ok {
                    if let Some(fix) = &c.fix {
                        println!("       fix: {fix}");
                    }
                }
            }
            let missing = checks.iter().filter(|c| !c.ok).count();
            println!();
            if missing == 0 {
                println!("All set.");
            } else {
                println!("{missing} item(s) to review (see fix commands above).");
            }
        }
    }
    Ok(())
}

fn print_overview(cwd: &std::path::Path) {
    println!("Filo — the thread between your AI agents.");
    println!("It captures the why/how behind your code (decisions, failures, tests,");
    println!("TODOs) and hands it to any AI agent. Local, automatic, in your repo.");
    println!();
    if Store::find(cwd).is_ok() {
        println!("This repo is initialized. Next:");
        println!("  filo status     see the captured context");
        println!("  filo handoff    generate a package for your next agent");
        println!("  filo doctor     check what is configured");
    } else {
        println!("Next step: run `filo init` in your repo to set up automatic capture.");
        println!("Then `filo doctor` to verify and `filo handoff` to switch agents.");
    }
}

fn emit_handoff(
    cwd: &std::path::Path,
    format: &str,
    budget: Option<usize>,
    out: Option<PathBuf>,
    scope: Option<&str>,
) -> Result<()> {
    let store = Store::find(cwd)?;
    let _ = terminal::drain_spool(&store);
    let manifest = store.manifest()?;
    let budget = budget.unwrap_or(manifest.export.default_budget_tokens as usize);
    let handoff = export::gather_scoped(&store, scope)?;
    let content = match format {
        "markdown" => export::render_markdown(&handoff, budget),
        "json" => serde_json::to_string_pretty(&handoff)?,
        "agents-md" => export::render_agents_md(&handoff, budget),
        other => bail!("unknown format: {other}"),
    };
    match out {
        Some(path) => {
            std::fs::write(&path, &content)?;
            println!("filo: handoff written to {}", path.display());
        }
        None => println!("{content}"),
    }
    Ok(())
}
