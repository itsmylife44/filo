# `.filo/` schema reference (v1)

Machine-readable contract: `schema/filo.schema.json` (MIT).

## Versioning policy

- Every event carries `"v": 1`. The manifest carries `"schema_version": 1`.
- **Readers**: skip events with `v` greater than supported; never crash.
  Unknown `kind` strings are preserved, not rejected (forward compatibility).
- **Writers**: only emit the version they implement.
- A breaking change bumps `v` and ships a `filo migrate` step; additive fields
  within a payload do not bump the version (readers ignore unknown fields).

## Event envelope

```json
{"v":1,"id":"<uuid>","ts":"2026-12-06T10:00:00Z","kind":"decision","source":"user","data":{...}}
```

| Field    | Type   | Required | Notes |
|----------|--------|----------|-------|
| `v`      | int    | ✓        | schema version, currently 1 |
| `id`     | string | ✓        | UUID v4 |
| `ts`     | string | ✓        | RFC 3339 UTC |
| `kind`   | string | ✓        | open string, see below |
| `source` | string | ✓        | `git`, `terminal`, `tests`, `lsp`, `user`, `filo`, `import`, or an agent name |
| `data`   | object | ✓        | kind-specific payload |

## Kinds and payloads

| Kind            | Payload (required fields)                                    | Source    | Status |
|-----------------|--------------------------------------------------------------|-----------|--------|
| `session_start` | `reason`, `after?`                                           | filo      | M0 ✓   |
| `commit`        | `hash`, `short_hash`, `message`, `author`, `branch`, `files[]`, `insertions`, `deletions` | git | M0 ✓ |
| `branch`        | `from` (prev HEAD), `to` (branch), `head` (new HEAD)         | git       | M0 ✓   |
| `note`          | `text`                                                       | user      | M0 ✓   |
| `decision`      | `text` (title), `reason?` (rationale)                        | user      | M0 ✓   |
| `discarded`     | `text` (approach), `reason?` (why discarded)                 | user      | M0 ✓   |
| `todo`          | `text`                                                       | user      | M0 ✓   |
| `done`          | `text` (same text as the TODO it closes)                     | user      | ✓      |
| `blocker`       | `text`                                                       | user      | M0 ✓   |
| `command`       | `command`, `exit_code?` (absent when the agent does not report it, e.g. Codex hooks), `cwd?`, `duration_ms?`, `stdout?`, `stderr?`, `noise?` | terminal (also agent hooks) | M1 ✓ |
| `test_result`   | `runner`, `total`, `passed`, `failed`, `skipped?`, `duration_ms?`, `flaky?`, `flaky_tests?[]`, `failures[]?` | tests | M2 ✓ |
| `diagnostic`    | `file`, `severity`, `message`, `line?`, `tool?`              | lsp       | M5 ✓ (single-event capture; real-time bridge deferred) |

`files[]` entries: `{path, status (A/M/D/R/...), insertions, deletions}`.

## Storage rules

- `session/current.jsonl` — active session. **Append-only for agents.**
- `session/commands.spool` — transient TSV buffer written by shell wrappers
  (`exit_code \t duration_ms \t command`), drained into events by
  `filo capture drain` (rate-limited background flush, and before
  commit/status/export). Not part of the durable record; safe to delete.
- `session/archive/<UTCstamp>-<shorthash>.jsonl` — one file per commit.
  Immutable once written; pruned beyond the last 12 (retention) once their
  summary is in the ledger.
- `decisions/decisions.jsonl` — every `decision` and `discarded` event,
  mirrored at append time. **Append-only for everyone.**
- `decisions/ledger.md` — human-readable mirror, one line per entry:
  `- [decision] <text> — <reason> (<date>)`. Also carries a
  `## Session summaries` section: per-commit blocks `### <stamp> <commit>`
  with ≤3 bullets (≤120 chars each). Append-only.
- `filo.json` — manifest (project name/goal, capture flags, compaction
  provider/model/url/trigger, export default budget). Editable by the user
  (`filo goal`, hand edits); not part of the append-only guarantee.
- `index/decisions.sqlite` — rebuildable sqlite-vec vector index over the
  decision log (auto-rebuilt when decisions change), gitignored.
- `.gitattributes` (repo root) — `filo init` installs a marked block setting
  `merge=union` (git built-in driver) on the append-only files so parallel
  clones merge without conflicts. Readers dedup events by `id`.

## Export formats

- `filo export --format markdown --budget 4000` — prompt-ready handoff.
  Token estimate: `ceil(chars / 4)` (documented heuristic, model-agnostic).
  Trim order (lowest priority first): notes → files → commits → discarded →
  decisions → todos/blockers. Goal and stack are never trimmed; a hard cut is
  the last resort and is marked `…(budget cut)`.
- `filo export --format json` — the full structured `Handoff` object for
  programmatic import (budget does not apply; importers decide their own
  windowing).
