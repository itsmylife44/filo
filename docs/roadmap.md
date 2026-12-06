# MVP roadmap — verifiable milestones

Each milestone ships with an executable verification criterion. No milestone
is "done" until its check passes in CI.

## M0 — Foundation (this delivery)

Scope: Cargo workspace, schema v1 (JSON Schema + Rust types), `filo init`
(idempotent, preserves existing hooks), git capture (commit + branch),
explicit registration (`filo note --kind ...`, `filo goal`), `filo status`,
`filo export` markdown/JSON with token budget, `filo handoff`, zero-dependency
MCP stdio server (5 tools), docs.

**Verify:**
- `cargo test --workspace` green (unit + integration on real temp git repos).
- Demo: `filo init` → `filo note --kind decision` → `git commit` → hook
  captures the commit and archives the session → `filo handoff` contains the
  decision and the commit, ≤ 4000 estimated tokens.
- MCP: `initialize` + `tools/list` over stdio returns the 5 tools;
  `tools/call get_session` returns the active session.

## M1 — Terminal capture

Scope: shell wrappers (bash/zsh `preexec`/`precmd`, fish, PowerShell
PSReadLine), `filo capture command` with exit code + truncated output,
heuristic noise filter (transient syntax errors vs structural blockers),
optional Atuin history import.

**Verify:** a failing command is captured with its exit code; `ls`-class noise
is filtered; wrapper overhead < 5 ms per command; no output leaves the machine.

## M2 — Test runner ingestion

Scope: `filo capture tests <file>` for JUnit XML, pytest JSON, Playwright
JSON; flaky detection (same test fail→pass without intervening code change).

**Verify:** fixture files for all three formats parse into `test_result`
events; a replayed flaky sequence sets `flaky: true`; failures appear in the
handoff under a dedicated section.

## M3 — Commit-triggered compaction

Scope: Ollama summarizer (default `qwen3:0.6b`, CPU-first) compresses the
archived session into 3 bullets appended to the ledger; raw output pruned per
retention policy; deterministic mechanical fallback when Ollama is absent.

**Verify:** 100 simulated sessions → decision log ≤ 50 KB; handoff stays
≤ 4000 tokens without losing decisions/blockers; with Ollama stopped, capture
and export still work (fallback path tested).

## M4 — Local semantic search

Scope: sqlite-vec index in `.filo/index/` (gitignored, rebuildable),
`filo search "<query>"`, MCP `search_decisions` upgraded from keyword to
vector recall.

**Verify:** recall@5 ≥ 0.8 on a fixture decision set; index rebuild < 1 s for
1000 entries; `filo search` works offline with no model server (embeddings
cached locally).

## M5 — Import + agent integrations + failure patterns

Scope: `filo import <file>` (markdown/JSON handoff from another agent),
Claude Code hooks / Codex / Cursor / Aider adapters, AGENTS.md-compatible
export view, recurring-failure detection ("this error occurred 3 times; last
fixed by commit abc123"), LSP/diagnostic capture.

**Verify:** a handoff exported from agent A and imported into agent B loses
zero decisions/blockers (round-trip test); a repeated error is linked to its
fix commit.

## M6 — Team sync, monorepo, local UI

Scope: decision-log sharing via git (append-only union merge driver),
per-subproject context in monorepos, local web UI (timeline, decision graph,
search).

**Verify:** two clones appending decisions merge without conflicts; monorepo
handoff can be scoped to a subproject; UI runs fully offline.

## Success metrics → milestones

| Metric                                                        | Checked at |
|---------------------------------------------------------------|------------|
| Agent switch < 30 s without context loss                      | M0 demo, M5 round-trip |
| Handoff < 4000 tokens without losing critical info            | M0 budget test, M3 |
| Zero manual config for base capture (`init` and go)           | M0 |
| Decision log ≤ 50 KB after 100 sessions                       | M3 |
