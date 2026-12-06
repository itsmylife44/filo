# Contributing to Filo

Thanks for helping build the thread between AI agents. Filo is local-first,
append-only, and tool-agnostic — contributions should preserve those invariants.

## Dev setup

```sh
git clone <your-fork-or-checkout> filo && cd filo
rustup component add rustfmt clippy llvm-tools-preview
cargo install cargo-llvm-cov --locked   # for coverage
cargo build --workspace
cargo test --workspace
```

Requirements: Rust (stable), Git. Node ≥ 18 only for the MCP server.

## The gate (must be green before a PR)

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo llvm-cov --workspace --locked --ignore-filename-regex "main\.rs" --fail-under-lines 80 --summary-only
```

CI (`.github/workflows/ci.yml`) runs exactly these on Ubuntu + Windows. The
coverage gate excludes `crates/filo-cli/src/main.rs` (thin CLI dispatch,
exercised end-to-end rather than by unit tests); the `filo-core` library is
gated at ≥ 80% line coverage.

## Project layout

- `crates/filo-core` — library: schema, store, capture, compaction, search,
  export, import, integrations, UI. Public API is documented (`#![deny(missing_docs)]`).
- `crates/filo-cli` — the `filo` binary (clap dispatch).
- `hooks/` — git hooks and shell wrappers (embedded via `include_str!`).
- `ui/` — the offline SPA (embedded in the binary).
- `mcp-server/` — zero-dependency Node MCP stdio server.
- `schema/` — the MIT-licensed format contract (JSON Schema + examples).
- `docs/` — analysis, architecture, schema reference, roadmap, audit, backlog.

## Conventions

- **Invariants first**: automatic capture, local-only (loopback at most),
  tool-agnostic export, token-budgeted output, append-only decision log.
  Never add a code path that rewrites the decision log or sends context off-machine.
- **Errors**: `anyhow::Result` in the library today; a `thiserror` migration is
  tracked in `docs/backlog.md`. No `unwrap()`/`expect()` in production code
  (tests excepted); use `?` with context.
- **Unsafe**: every `unsafe` block needs a `// SAFETY:` comment.
- **Docs**: public items need `///` docs; keep `docs/schema.md` and the JSON
  Schema in sync with any schema change (additive changes don't bump `v`).
- **Tests**: add a test for every behavior change; integration tests run on
  real temp git repos. Fixtures live in `crates/filo-core/tests/fixtures/`.
- **Commits**: one logical change per commit, imperative subject, a body
  explaining what and why. Milestone work is committed per milestone.

## Licensing

The tool is AGPL-3.0 (`LICENSE`); the schema/format is MIT (`schema/LICENSE`).
Keep new format code under `schema/` MIT; tool code stays AGPL.
