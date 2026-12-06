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

## M1 — Terminal capture ✓ (done 2026-12-06)

Scope: shell wrappers (bash/zsh `preexec`/`precmd` + DEBUG trap, fish
`fish_preexec`/`fish_postexec`, PowerShell prompt override), `filo capture
command` with exit code + truncated output, `filo run -- <cmd>` for live
output capture, heuristic noise filter (transient syntax errors vs structural
blockers), spool + rate-limited flush + drain-on-read for low overhead.
Atuin history import: deferred (optional).

**Verify (executed):**
- Failing command captured with exit code: `cargo test` exit 101 via bash
  wrapper → spool → drain → handoff; `filo run -- powershell ... exit 3`
  captured exit 3 with truncated stderr. ✓
- `ls`-class noise filtered: `ls -la` / `git status` / `echo` produce no
  events (integration test + live demo). ✓
- Overhead < 5 ms per command: bash wrapper 0.49 ms avg (100 iterations,
  Git-bash/MSYS), PowerShell launch 2.1 ms avg. ✓
- No output leaves the machine (all paths local). ✓

## M2 — Test runner ingestion ✓ (done 2026-12-06)

Scope: `filo capture tests <file>` for JUnit XML, pytest JSON
(pytest-json-report), Playwright JSON; flaky detection (same test fail→pass
within a session, i.e. no intervening commit; Playwright `stats.flaky`
honored); latest run per runner in the handoff's Test results section.

**Verify (executed):**
- Fixtures for all three formats parse into `test_result` events with correct
  counts, failure names, and messages (integration tests + live CLI demo). ✓
- Replayed flaky sequence sets `flaky: true` and lists `flaky_tests`. ✓
- Failures appear in the handoff under a dedicated **Test results**
  section. ✓

## M3 — Commit-triggered compaction ✓ (done 2026-12-06)

Scope: Ollama summarizer (default `qwen3:0.6b`, CPU-first, loopback-only,
5 s timeout) compresses the archived session into ≤3 bullets (≤120 chars)
appended to the ledger's Session summaries; raw archives pruned beyond the
12-session retention window; deterministic mechanical fallback when Ollama
is absent or unreachable.

**Verify (executed):**
- 100 simulated sessions → ledger ≤ 50 KB, archives ≤ 12, all 10 decisions
  persist (integration test). ✓
- Handoff ≤ 4000 tokens with newest decision and blocker present after the
  100-session simulation. ✓
- With Ollama stopped: capture and export work, mechanical fallback used
  (unit + integration tests with unreachable server, plus live commit demo
  on a machine without Ollama). ✓
- Note: real Ollama summarization could not be exercised on this machine
  (no Ollama installed); the loopback guard, timeout, and fallback paths are
  tested. Non-loopback URLs are rejected by construction.

## M4 — Local semantic search ✓ (done 2026-12-06)

Scope: sqlite-vec index in `.filo/index/` (gitignored, rebuildable),
`filo search "<query>"` (text/JSON output, `--rebuild`), MCP
`search_decisions` upgraded to vector recall with keyword fallback.
Embeddings: deterministic local feature hashing (words + char 3-grams,
256 dims, L2-normalized) — fully offline, no model server; neural
embeddings remain a future upgrade.

**Verify (executed):**
- recall@5 ≥ 0.8 on a 20-decision fixture set with 10 queries
  (integration test). ✓
- Index rebuild < 1 s for 1000 entries (integration test). ✓
- Works offline: no network in the search path; live CLI demo (English and
  Italian queries) and MCP `mode: "vector"` verified. ✓
- Index auto-rebuilds when the decision log changes (integration test). ✓

## M5 — Import + agent integrations + failure patterns ✓ (done 2026-12-06)

Scope: `filo import` (Filo JSON handoff, markdown handoff, event JSONL; dedup,
append-only), agent adapters via `filo integrate <claude-code|codex|cursor|
aider> [--write]` (dry-run default; generated artifacts; never overwrites
foreign files), AGENTS.md-compatible export (`--format agents-md`),
recurring-failure detection (≥3 occurrences → linked to the first commit
after the last failure), single-diagnostic capture (`filo capture diagnostic`)
for LSP/editor bridges. Real-time LSP bridge and batch diagnostic ingestion:
deferred.

**Verify (executed):**
- export→import round-trip loses zero decisions/blockers, JSON and markdown
  (integration tests + live two-repo demo: 2 entries imported, re-import
  0 new / 2 duplicates skipped). ✓
- Repeated error linked to its fix commit: ×3 failures → "fixed by commit
  `5649dda`" in the live handoff after a real commit; "still failing" when no
  fix exists (integration test). ✓
- Adapters: Claude settings merge is idempotent and preserves foreign keys;
  Codex guard refuses non-Filo AGENTS.md; Cursor/Aider views generated
  (tests + live). ✓

## M6 — Team sync, monorepo, local UI ✓ (done 2026-12-06)

Scope: decision-log sharing via git's built-in `union` merge driver
(marked `.gitattributes` block installed by `filo init`, idempotent,
preserves foreign attributes; readers dedup events by id), monorepo
scoping (`filo handoff/export --scope <dir>` filters commits/files/command
failures; nearest `.filo/` wins for nested contexts), local offline UI
(`filo ui`: zero-dependency HTTP server on 127.0.0.1, embedded SPA with
timeline, decision graph, vector search).

**Verify (executed):**
- Two clones appending decisions merge without conflicts: integration test
  (clone → parallel appends → fetch → merge) + live demo via a bare team
  remote (push/fetch/merge): "Auto-merging .filo/decisions/decisions.jsonl",
  both decisions present, zero conflict markers. ✓
- Monorepo handoff scopable to a subproject: integration test + live demo
  (`--scope packages/api` shows only api commits/files). ✓
- UI fully offline: route tests assert no external URLs; live server on
  127.0.0.1:7799 served HTML, /api/context (decisions), /api/search (vector
  hits with distances); loopback-only bind. ✓

## Success metrics → milestones

| Metric                                                        | Checked at |
|---------------------------------------------------------------|------------|
| Agent switch < 30 s without context loss                      | M0 demo, M5 round-trip |
| Handoff < 4000 tokens without losing critical info            | M0 budget test, M3 |
| Zero manual config for base capture (`init` and go)           | M0 |
| Decision log ≤ 50 KB after 100 sessions                       | M3 |
