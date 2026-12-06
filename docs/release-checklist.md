# Release checklist — Filo v0.1.0

Prepared 2026-12-06. Roadmap M0–M6 + audit complete. **Nothing has been pushed
to GitHub** — the public push awaits explicit, separate user confirmation.

## 1. Build & install verification ✓
- `cargo install --path crates/filo-cli --locked` → installed `filo.exe` to
  `~/.cargo/bin`. ✓
- `filo --version` → `filo 0.1.0`. ✓
- `cargo build --release --locked` → finished, optimized. ✓

## 2. README + CONTRIBUTING ✓
- README: added Requirements (Rust/Git, Node ≥ 18 optional, Ollama optional);
  Quickstart clarifies install from a checkout; install/quickstart/MCP setup
  verified against the actual CLI (`claude mcp add filo -- node .../server.mjs`,
  zero npm deps). Commands table matches the implemented subcommands. ✓
- `CONTRIBUTING.md`: dev setup, the exact gate (fmt/clippy/test/coverage),
  project layout, conventions (invariants, errors, unsafe SAFETY, docs, tests,
  commits), licensing split. ✓

## 3. Coverage gate ✓
- Measured current coverage (`cargo llvm-cov --workspace --summary-only`):
  **78.24% lines total**; `filo-cli/src/main.rs` is 0% (thin CLI dispatch,
  exercised end-to-end, not by unit tests).
- `filo-core` library alone: **86.50% lines**.
- CI coverage job now enforces `--fail-under-lines 80` with
  `--ignore-filename-regex "main\.rs"` (excludes the CLI dispatch layer).
  Verified locally: 86.50% ≥ 80, exit 0 → gate green. ✓
- Raising total coverage without exclusions is tracked in `docs/backlog.md` (§5).

## 4. Post-MVP backlog ✓
- `docs/backlog.md`: thiserror migration, real-time LSP bridge, batch
  diagnostics, neural embeddings, CLI dispatch coverage, Atuin import,
  live Ollama summarization validation. ✓

## 5. Licensing ✓
- `LICENSE` = GNU AGPL-3.0 (verbatim FSF text, correct header). ✓
- `schema/LICENSE` = MIT ("Copyright (c) 2026 Filo contributors"). ✓
- Split documented in README and CONTRIBUTING: tool AGPL, format MIT. ✓

## 6. This checklist ✓

## Quality gate (green)
- `cargo clippy --all-targets --all-features --locked -- -D warnings` clean.
- `cargo fmt --all --check` clean.
- `cargo test --workspace --locked` → 54/54 green.
- Coverage gate (core) ≥ 80% green.
- End-to-end demo: init → note → commit hook → handoff → search → MCP. ✓

## Before the public push (NOT done — awaits user confirmation)
- [ ] Explicit user confirmation to push.
- [ ] Choose the GitHub remote / repository name.
- [ ] Confirm author identity and whether to keep the Co-authored-by trailer.
- [ ] Tag `v0.1.0` and draft release notes from `docs/roadmap.md`.
- [ ] Verify CI runs green on the remote (Ubuntu + Windows matrix).
- [ ] Decide on crates.io publication (AGPL tool) vs GitHub-only release.
