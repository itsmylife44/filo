# Filo

> Il filo conduttore tra i tuoi agenti AI.

Git tracks **what** changed in your code. Filo tracks **why**, **how**, what
was tried and discarded, and what's left to do — automatically, locally, in
your repo, portable to any AI agent.

Switch from Claude Code to Codex to Cursor mid-task without explaining the
project from zero. No cloud, no account, no telemetry.

**Status: M0–M5.** Automatic git capture, terminal capture (bash/zsh/fish/
PowerShell wrappers + `filo run`), test-runner ingestion (JUnit XML, pytest
JSON, Playwright JSON with flaky detection), commit-triggered compaction
(Ollama with deterministic fallback), offline semantic search (`filo search`,
sqlite-vec), import + agent integrations (Claude Code, Codex, Cursor, Aider),
recurring-failure detection, explicit decision logging, budgeted prompt-ready
export, and a base MCP server all work today.
See `docs/roadmap.md` for what's next (M6: team sync, monorepo, local UI).

## Quickstart

```sh
cargo install --path crates/filo-cli   # builds the single `filo` binary

cd your-repo
filo init --goal "ship the billing refactor"

# ...work normally. Every commit is captured automatically via git hooks.

filo note "scartato Redis perché memoria insufficiente" --kind discarded --why "RAM < 512MB"
filo note "use SQLite for the index" --kind decision --why "local-first, zero deps"
filo note "wire the export into CI" --kind todo

filo status                # what context is captured right now
filo handoff               # prompt-ready markdown → paste into the next agent
filo export --format json --out context.json
filo export --budget 2000  # tighter token budget
```

## Commands

| Command | What it does |
|---|---|
| `filo init [--goal] [--name]` | Create `.filo/`, install git hooks (idempotent, preserves your existing hooks) |
| `filo note <text> [--kind note\|decision\|discarded\|todo\|blocker] [--why <reason>]` | Register explicit context |
| `filo goal <text>` | Set the project goal used in handoffs |
| `filo status` | Show captured context |
| `filo run -- <cmd> [args...]` | Run a command, stream output live, capture it (exit code + truncated output) |
| `filo handoff [--budget N] [--out FILE]` | Prompt-ready markdown package |
| `filo export --format markdown\|json\|agents-md [--budget N] [--out FILE]` | Handoff, structured JSON, or AGENTS.md-compatible view |
| `filo capture commit` / `branch` / `command` / `drain` | Called by hooks and shell wrappers; safe no-op when uninitialized |
| `filo capture tests <file>` | Ingest a JUnit XML / pytest JSON / Playwright JSON report, with flaky detection |
| `filo search <query> [--limit N] [--format text\|json] [--rebuild]` | Vector search over the decision log, fully offline |
| `filo import <file>` | Absorb a Filo JSON/markdown handoff from another agent (dedup, append-only) |
| `filo integrate <claude-code\|codex\|cursor\|aider> [--write]` | Generate agent integration artifacts (dry-run by default) |
| `filo capture diagnostic --file F --message M [--line N] [--severity S] [--tool T]` | Record an LSP/editor diagnostic |

## Terminal capture

Source the wrapper for your shell from its profile (one line, then forget it):

```sh
# bash / zsh (.bashrc / .zshrc)
. /path/to/filo/hooks/filo.bash.sh
# fish (config.fish)
source /path/to/filo/hooks/filo.fish
# PowerShell ($PROFILE)
. /path/to/filo/hooks/filo.ps1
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
filo search "scelte database"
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
filo integrate codex --write                   # AGENTS.md (Codex reads it natively)
filo integrate claude-code --write             # .claude/settings.json Bash hook
filo integrate cursor --write                  # .cursor/rules/filo-context.mdc
filo integrate aider --write                   # CONVENTIONS.md (aider --read)
```

Import accepts Filo JSON handoffs, markdown handoffs, and event JSONL; it
appends with dedup and never rewrites existing entries. `filo integrate` is a
dry-run by default and refuses to overwrite files it didn't generate (your
hand-written AGENTS.md is safe). LSP/editor bridges can record diagnostics
with `filo capture diagnostic`; a real-time LSP bridge is future work.

## MCP server (optional)

Any MCP-compliant agent can query the context instead of receiving it all
upfront. Zero dependencies — just Node ≥ 18:

```sh
claude mcp add filo -- node /path/to/filo/mcp-server/server.mjs
```

Tools: `get_session`, `search_decisions`, `get_blockers`,
`get_failed_approaches`, `get_next_actions`. See `mcp-server/README.md`.

## What lives in `.filo/`

```
.filo/
├── filo.json            manifest (schema v1, project, config)
├── session/current.jsonl   active session, append-only
├── session/archive/        one file per commit
└── decisions/              decision log + human-readable ledger (append-only)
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
