# Filo architecture

## Monorepo layout

```
filo/
├── Cargo.toml              Rust workspace (release: lto, strip, 1 codegen unit)
├── crates/
│   ├── filo-core/          library: schema, store, git capture, export
│   │   ├── src/
│   │   │   ├── schema.rs   versioned event envelope + manifest types
│   │   │   ├── store.rs    .filo/ layout, append-only JSONL, session archive
│   │   │   ├── git.rs      git plumbing wrappers (log, diff-tree, hooks path)
│   │   │   ├── init.rs     idempotent init + hook installation (marked blocks)
│   │   │   ├── capture.rs  commit / branch capture
│   │   │   └── export.rs   handoff gathering + budgeted markdown renderer
│   │   └── tests/          integration tests on real temp git repos
│   └── filo-cli/           the `filo` binary (clap)
├── hooks/                  sh hook templates, embedded via include_str!
├── ui/                     offline SPA (index.html), embedded in the binary
├── mcp-server/             zero-dependency Node MCP stdio server (server.mjs)
├── schema/                 MIT-licensed JSON Schema + examples (the product)
└── docs/                   analysis, schema reference, roadmap
```

## Three layers, one data flow

```
 git commit ──► post-commit hook ──► filo capture commit ─┐
 git checkout ► post-checkout hook ► filo capture branch ─┤
 developer ───► filo note / --kind decision|todo|blocker ─┤
 shell wrapper ► commands.spool ► filo capture drain ─────┤
 filo run ────► command event (live output, truncated) ───┤
 test runner ─► filo capture tests (junit/pytest/playwright) ┤
                                                          ▼
                              .filo/session/current.jsonl  (append-only)
                                                          │
                          commit triggers archive_session │
                                                          ▼
                              .filo/session/archive/*.jsonl
                              (Ollama summarizes → ≤3 bullets → ledger,
                               raw archives pruned; deterministic fallback)
                                                          │
 explicit decisions / discarded approaches ───────────────┤
                                                          ▼
                              .filo/decisions/decisions.jsonl + ledger.md
                              (append-only forever; sqlite-vec index in index/)
                                                          │
                    ┌─────────────────────────────────────┤
                    ▼                                     ▼
        filo export / handoff / agents-md        MCP server (stdio)
        markdown (token budget) / JSON           get_session, search_decisions,
        → paste into ANY agent                   get_blockers, get_failed_approaches,
        filo import ◄─ handoffs from agents      get_next_actions
        filo integrate → agent artifacts
        (AGENTS.md, .claude, .cursor, CONVENTIONS.md)
```

## Invariants (non-negotiable principles, enforced in code)

1. **Automatic, not manual** — hooks are installed by `filo init`; capture is a
   no-op-safe background call (`|| :` in hooks, silent exit when uninitialized).
   A hook can never block or fail a git operation.
2. **Local, not cloud** — no network calls in the capture/storage/export path.
   The only future network call is to a *localhost* Ollama (M3), and it has a
   deterministic local fallback.
3. **Tool-agnostic** — the export is plain markdown/JSON; the MCP server is a
   bonus, not a requirement. The MIT schema is the contract.
4. **Compact, not noisy** — export enforces a token budget by trimming
   lowest-priority sections first (notes → files → commits → discarded →
   decisions → todos/blockers); goal and stack are never trimmed.
5. **Append-only** — `Store::append` is the only write path for events.
   Decision events are mirrored to `decisions/decisions.jsonl` and
   `ledger.md`, both opened append-only. No API rewrites or deletes them.
   Import appends with dedup; it never rewrites existing entries.
   This prevents hallucination-overwrite: an agent can add history, never
   rewrite it.

## Stack choices and why

- **Rust CLI** (over Go): single static binary, no runtime, fast cold start
  (hooks run on every commit — startup latency is a feature), strong serde
  story for the versioned schema. Workspace split keeps `filo-core` reusable
  by future adapters (LSP bridge, editor plugins).
- **JSONL in `.filo/`** (over a database for primary storage): append-only
  writes are crash-safe (a torn last line is skipped by the lenient reader),
  human-readable, diffable, and git-mergeable. SQLite enters only for the
  rebuildable vector index (gitignored).
- **sh hooks** (over a daemon): zero-config, cross-platform (Git for Windows
  ships sh), no resident process. Hooks call the binary; `FILO_BIN` overrides
  the path for development. Existing user hooks are preserved: Filo installs a
  marked block (`# >>> filo >>>`) and replaces only that block on re-init.
- **Zero-dependency Node MCP server**: MCP stdio is newline-delimited JSON-RPC;
  implementing `initialize`, `tools/list`, `tools/call` directly avoids a
  dependency tree and matches the single-binary ethos. Node ≥ 18 is the only
  requirement, and non-MCP agents don't need it at all.
- **Ollama + small model for compaction** (M3): CPU-first, local, optional.
  When absent, a deterministic mechanical summary (commit subject + stats +
  explicit notes) keeps the pipeline working. Compaction quality degrades
  gracefully; capture never depends on a model.

## Session lifecycle

- `filo init` → `session_start` event.
- Events accumulate in `session/current.jsonl`.
- On commit: the commit event is appended, then the whole session is renamed
  to `session/archive/<UTCstamp>-<shorthash>.jsonl` and a fresh `session_start`
  begins. Export reads the current session plus the last 12 archives.
  Open TODOs (no later `done` event with the same text) are re-appended
  verbatim to the new session, so they survive pruning and summarization.
- On commit the archived session is summarized (Ollama if reachable on
  loopback, deterministic mechanical fallback otherwise) into ≤3 bullets
  appended to the ledger's Session summaries section; raw archives are pruned
  beyond the 12-session retention window. The ledger stays ≤ 50 KB after 100
  sessions (verified by simulation).

## Team sync, monorepo, UI

- **Team sync**: `filo init` installs a marked `.gitattributes` block using
  git's built-in `union` merge driver on append-only files. Parallel appends
  in two clones merge without conflicts; `read_jsonl` dedups by event id.
  No cloud, no custom driver config — the attributes travel with the repo.
- **Monorepo**: `--scope <dir>` on export/handoff filters commits, files, and
  command failures (by cwd) to a subproject; decisions stay project-wide.
  `Store::find` resolves the nearest `.filo/`, so nested contexts work.
- **UI**: `filo ui` serves an embedded SPA from a zero-dependency HTTP server
  bound to 127.0.0.1 only. Routes: `/` (HTML), `/api/context` (handoff +
  events), `/api/search` (sqlite-vec KNN). Read-only; no external resources.
