# Post-MVP backlog

Roadmap M0–M6 and the security/quality audit are complete (see `roadmap.md`,
`audit.md`). These items are deliberately deferred — tracked, not forgotten.

## 1. Migrate `filo-core` from `anyhow` to `thiserror`
- **Why deferred**: idiomatic should-fix, not a correctness/security bug.
  A typed `FiloError` is a breaking change to the public API
  (`anyhow::Result` → `Result<T, FiloError>`) touching every module, the CLI's
  error propagation, and the test suite. Marginal benefit at this stage.
- **Scope**: define `FiloError` variants (io, git, parse, schema, search,
  http), keep `anyhow` only in `filo-cli`, update callers and tests.
- **Source**: audit finding 3 (`docs/audit.md`).

## 2. Real-time LSP / diagnostic bridge
- **Today**: single-diagnostic capture via `filo capture diagnostic` (editors
  or bridges can call it).
- **Next**: a resident bridge that subscribes to LSP `textDocument/publishDiagnostics`
  and streams `diagnostic` events live; dedup and severity filtering.
- **Source**: roadmap M5 (deferred scope).

## 3. Batch diagnostic ingestion
- **Next**: `filo capture diagnostics <file>` parsing compiler/linter output
  in bulk — `cargo check --message-format=json`, `tsc --pretty false`,
  eslint/pyright JSON — into `diagnostic` events.
- **Source**: roadmap M5 (deferred scope).

## 4. Neural embeddings for semantic search
- **Today**: deterministic local feature hashing (words + char 3-grams),
  fully offline; recall@5 ≥ 0.8 on the fixture set.
- **Next**: optional Ollama embeddings (e.g. `nomic-embed-text`) cached in the
  index for true semantic recall, with the local hashing path as offline
  fallback. Index must record its embedding provider/model and rebuild on change.
- **Source**: roadmap M4 (future upgrade).

## 5. Raise CLI dispatch coverage
- **Today**: coverage gate is ≥ 80% lines on `filo-core`, excluding
  `crates/filo-cli/src/main.rs` (thin dispatch, exercised end-to-end).
- **Next**: add CLI integration tests (`env!("CARGO_BIN_EXE_filo")`) so total
  workspace coverage reaches ≥ 80% without exclusions.

## 6. Atuin history import
- **Next**: optional import of terminal history from Atuin into `command`
  events for retroactive context.
- **Source**: roadmap M1 (optional, deferred).

## 7. Real Ollama summarization validation
- **Today**: compaction tries Ollama (loopback, 5 s timeout) with a tested
  deterministic fallback; the neural path could not be exercised on the dev
  machine (no Ollama installed).
- **Next**: validate summary quality and latency against a live `qwen3:0.6b`
  and tune the prompt; add an integration test gated on Ollama availability.
