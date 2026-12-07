# Filo

> The thread between your AI agents.

[![CI](https://github.com/itsmylife44/filo/actions/workflows/ci.yml/badge.svg)](https://github.com/itsmylife44/filo/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/itsmylife44/filo)](https://github.com/itsmylife44/filo/releases/latest)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

![filo demo: init, capture decisions and a failing test, then hand off to the next agent](demo/filo.gif)

**Stop re-explaining your repo to every AI agent.** Filo automatically records
the *why* behind your code (decisions, abandoned approaches, failing commands,
flaky tests, open TODOs) and hands it to whichever agent you use next: Claude
Code, Codex, Cursor, Copilot, Aider or a local model.

Everything runs locally in a single binary and is stored in `.filo/` inside your
repo. No cloud, no account, no telemetry.

```sh
brew install itsmylife44/filo/filo
cd your-repo && filo init      # one-time, auto-detects your agents
# ...work normally; commits, commands and test runs are captured...
filo handoff                   # paste into the next agent: it already knows
```

## Why?

Git tracks **what** changed. It does not track **why** you chose SQLite over
Redis, which approach you already tried and abandoned, which test is flaky, or
what is left to do. So when you switch AI agents mid-task, or come back after
a week, the new agent starts from zero and you explain the project again.

**Without Filo**, every time you switch agents:

> "We're refactoring billing. We tried Redis but dropped it (memory). We're
> using SQLite. The export test is flaky. Don't touch the auth module..."

**With Filo**, run `filo handoff` and paste the package into the new agent. It
already knows the goal, the decisions, the discarded approaches, the failures
and the next steps, so you continue where you left off.

## Why not the agent's built-in memory?

Claude Code, Codex and Cursor each keep their own memory or rules files. Filo
complements them:

| | Built-in agent memory | Filo |
|---|---|---|
| Works across agents | One agent each | Any agent (MCP, AGENTS.md, markdown, JSON) |
| How context is captured | You or the agent write it down | Captured automatically from git hooks, the terminal and test reports |
| Failed commands and flaky tests | Not tracked | Recorded, with recurring-failure detection |
| Discarded approaches | Only if someone writes them down | First-class `discarded` entries the agent won't blindly retry |
| Where it lives | Agent-specific files or cloud | `.filo/` in your repo, versioned and shared with the team |
| Format | Proprietary | Open JSON schema (MIT) |

## Features

- Automatic capture of commits, branches, terminal commands and test runs
  (JUnit XML, pytest, Playwright), with flaky-test detection.
- Commit-triggered compaction into a human-readable decision ledger.
- Offline semantic search over decisions, with no model server needed.
- One-command setup for Claude Code, Codex, Cursor and Aider, plus an MCP server.
- Team sync with no merge conflicts, scoped handoffs for monorepos, and a
  local offline web UI.

## Install

| Platform | Command |
|---|---|
| macOS (Apple Silicon / Intel), Linux x86_64 | `brew install itsmylife44/filo/filo` |
| Windows x86_64 | Download `filo-windows-x86_64.zip` from the [latest release](https://github.com/itsmylife44/filo/releases/latest) and put `filo.exe` on your `PATH` |
| From source (Rust stable) | `cargo install --path crates/filo-cli` from a checkout |

Optional:

- **Node ≥ 18** to run the MCP server (zero npm dependencies).
- **Ollama** for neural session summaries. A deterministic fallback works without it.

## Quickstart

```sh
cd your-repo
filo init        # auto-setup: detects stack/goal/agents, installs hooks + MCP
filo doctor      # verify what is configured (and what is missing)

# ...work normally. Every commit is captured automatically via git hooks.

filo note "use SQLite for the index" --kind decision --why "local-first, zero deps"
filo status                # what context is captured right now
filo handoff               # prompt-ready markdown → paste into the next agent
filo export --format json --out context.json
```

`filo init` detects your stack and goal, installs git hooks, finds the AI
agents you use and configures them (MCP + context artifacts), and prints the
one manual step left (enable terminal capture in your shell). Run `filo` with
no arguments for a friendly overview, or `filo doctor` anytime to check setup.

## Commands

| Command | What it does |
|---|---|
| `filo init [--goal] [--name]` | Auto-setup: create `.filo/`, install hooks, detect goal/stack/agents, configure MCP (idempotent) |
| `filo doctor` | Diagnose what is configured (hooks, capture, MCP, agents) and what is missing, with fix commands |
| `filo note <text> [--kind note\|decision\|discarded\|todo\|done\|blocker] [--why <reason>]` | Register explicit context |
| `filo goal <text>` | Set the project goal used in handoffs |
| `filo status` | Show captured context |
| `filo run -- <cmd> [args...]` | Run a command, stream output live, capture it (exit code + truncated output) |
| `filo handoff [--budget N] [--out FILE] [--scope DIR]` | Prompt-ready markdown package (optionally scoped to a monorepo subproject) |
| `filo export --format markdown\|json\|agents-md [--budget N] [--out FILE] [--scope DIR]` | Handoff, structured JSON, or AGENTS.md-compatible view |
| `filo capture commit` / `branch` / `command` / `drain` | Called by hooks and shell wrappers; safe no-op when uninitialized |
| `filo capture tests <file>` | Ingest a JUnit XML / pytest JSON / Playwright JSON report, with flaky detection |
| `filo search <query> [--limit N] [--format text\|json] [--rebuild]` | Vector search over the decision log, fully offline |
| `filo import <file>` | Absorb a Filo JSON/markdown handoff from another agent (dedup, append-only) |
| `filo integrate <claude-code\|codex\|cursor\|aider> [--write]` | Generate agent integration artifacts (dry-run by default) |
| `filo capture diagnostic --file F --message M [--line N] [--severity S] [--tool T]` | Record an LSP/editor diagnostic |
| `filo ui [--port N]` | Local offline UI: timeline, decision graph, vector search (127.0.0.1 only) |

## Terminal capture

`filo init` writes the shell wrappers to `.filo/shell/` and prints the exact
line for your shell. Add that line to your shell profile once:

```sh
# bash / zsh (.bashrc / .zshrc)
. /path/to/your-repo/.filo/shell/filo.bash.sh
# fish (config.fish)
source /path/to/your-repo/.filo/shell/filo.fish
# PowerShell ($PROFILE)
. C:\path\to\your-repo\.filo\shell\filo.ps1
```

The bash/zsh wrapper appends to a local spool (shell builtin, ~0.5 ms overhead)
and a rate-limited background flusher materializes events; `filo status`,
`filo handoff`, and every commit drain the spool first, so nothing is lost.
PowerShell and fish launch the capture directly in the background.

Noise filter: successful navigation/inspection commands (`ls`, `cd`,
`git status`, ...) are not recorded; successful build/test commands are;
failures are recorded with exit code, except transient ones (command-not-found,
Ctrl-C, syntax errors) which are flagged `noise: true` and kept out of the
handoff. For output capture, run the command through `filo run -- <cmd>`.

Failures that recur ≥3 times surface in the handoff under **Recurring
failures**, linked to the first commit after the last occurrence (heuristic
fix link) — or marked "still failing" when no fix commit exists yet.

## Test runner capture

Point `filo capture tests` at a report file after a test run:

```sh
pytest --json-report --json-report-file=report.json && filo capture tests report.json
npx playwright test --reporter=json > pw.json; filo capture tests pw.json
filo capture tests target/junit.xml        # JUnit XML (cargo nextest, Maven, ...)
```

Flaky detection: a test that failed in a previous run of the same session
(no intervening commit) and passes now is flagged `flaky: true` with the test
names in `flaky_tests`; Playwright's own `stats.flaky` is honored too. The
handoff shows the latest run per runner under **Test results**.

## Compaction

Every commit compresses the archived session into ≤3 bullets appended to
`.filo/decisions/ledger.md` (Session summaries). The summarizer tries a local
Ollama model (default `qwen3:0.6b`, loopback-only, 5 s timeout) and falls back
to a deterministic mechanical summary when Ollama is absent — capture never
depends on a model. Raw archives are pruned beyond the last 12 sessions;
decisions persist forever. Configure in `.filo/filo.json` under `compaction`
(`provider`: `ollama` or `none`, `model`, `url`).

## Semantic search

```sh
filo search "database choice"
filo search "cache memory" --limit 3 --format json
```

Queries a local sqlite-vec index over the decision log — fully offline, no
model server, no network. Embeddings are deterministic feature hashing
(words + character 3-grams, 256 dims, L2-normalized): lexical + fuzzy vector
recall that works on any machine with zero setup. The index lives in
`.filo/index/` (gitignored) and rebuilds automatically when decisions change.
Neural embeddings (e.g. via Ollama) are a possible future upgrade; the local
path never needs them. The MCP `search_decisions` tool uses the same vector
recall, with keyword fallback when the `filo` binary is unavailable.

## Import & agent integrations

```sh
filo export --format json --out handoff.json   # agent A
filo import handoff.json                       # agent B: decisions, blockers, todos
filo integrate codex --write                   # AGENTS.md + .codex/hooks.json
filo integrate claude-code --write             # .claude/settings.json Bash hook
filo integrate cursor --write                  # .cursor/rules/filo-context.mdc + .cursor/hooks.json
filo integrate aider --write                   # CONVENTIONS.md (aider --read)
```

The hooks record the shell commands the agent runs in its own tool calls,
not only what goes through your terminal. Each one calls
`filo capture hook`, which reads the agent's hook payload from stdin, so
nothing besides `filo` on your `PATH` is needed. Claude Code and Cursor
report exit codes, so failed builds land in the handoff's failed commands.
Codex doesn't pass the exit code to hooks: its build and test commands are
recorded with their output but no exit code. Approve the new hook once with
`/hooks` in Codex. Aider has no hook system yet.

Import accepts Filo JSON handoffs, markdown handoffs, and event JSONL; it
appends with dedup and never rewrites existing entries. `filo integrate` is a
dry-run by default and refuses to overwrite files it didn't generate (your
hand-written AGENTS.md is safe). LSP/editor bridges can record diagnostics
with `filo capture diagnostic`; a real-time LSP bridge is future work.

## Team sync & monorepo

`filo init` writes a marked `.gitattributes` block that sets git's built-in
`union` merge driver on the append-only files (decision log, ledger, session
logs). Two clones can append decisions in parallel and merge without
conflicts — no custom merge driver config, no cloud; the attributes travel
with the repo. Readers dedup events by id, so union duplicates are harmless.

In a monorepo, scope the handoff to a subproject:

```sh
filo handoff --scope packages/api
```

Commits, files, and command failures are filtered to that path; decisions
stay project-wide. A subdirectory can also have its own `.filo/` (run
`filo init` inside it) — commands resolve the nearest one.

## Local UI

```sh
filo ui --port 7777    # http://127.0.0.1:7777
```

A single-binary, zero-dependency web UI served on loopback only: event
timeline, decision graph (decisions vs discarded, edges = shared vocabulary),
and vector search backed by the same offline sqlite-vec index. No external
resources, no network beyond localhost — fully offline.

## MCP server (optional)

Any MCP-compliant agent can query the context instead of receiving it all
upfront. Zero dependencies, just Node ≥ 18. `filo init` writes the server to
`.filo/mcp/server.mjs` and registers it automatically for Claude Code
(`.mcp.json`) and Cursor (`.cursor/mcp.json`); for Codex it prints the
`~/.codex/config.toml` snippet. To register it by hand:

```sh
claude mcp add filo -- node /path/to/your-repo/.filo/mcp/server.mjs
```

Tools: `get_session`, `search_decisions`, `get_blockers`,
`get_failed_approaches`, `get_next_actions`. See `mcp-server/README.md`.

## What lives in `.filo/`

```
.filo/
├── filo.json            manifest (schema v1, project, config)
├── session/current.jsonl   active session, append-only
├── session/archive/        one file per commit
├── decisions/              decision log + human-readable ledger (append-only)
├── mcp/server.mjs          MCP server written by `filo init`
└── shell/                  terminal-capture wrappers (bash/zsh, fish, PowerShell)
```

Commit it. The context travels with the code — that's the point.
The format is specified in `schema/` (MIT) so any tool can implement it.

## Principles

- **Automatic, not manual** — capture happens in background hooks.
- **Local, not cloud** — nothing leaves your machine.
- **Tool-agnostic** — plain markdown/JSON export works with agents that have
  no MCP at all.
- **Compact, not noisy** — token-budgeted export, on-demand search.
- **Append-only** — agents can add to history, never rewrite it.

## Docs

- `docs/competitive-analysis.md` — why existing tools don't solve this
- `docs/architecture.md` — layers, data flow, invariants, stack rationale
- `docs/schema.md` — full schema reference
- `docs/roadmap.md` — milestones with verification criteria

## License

Tool: **AGPL-3.0** (`LICENSE`). Schema/format: **MIT** (`schema/LICENSE`) —
the format is the product; adopt it anywhere.
