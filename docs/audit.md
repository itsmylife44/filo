# Full audit — Filo (2026-12-06)

Skills applied: `rust-best-practices` (Apollo), `rust-testing` (ECC), `code-review`
(mattpocock, Standards + Spec axes), `mcp-security-audit` (GitHub, adapted to the
server implementation), `security-audit` (squirrelscan — NOT applicable: it is a
scanner for live websites, not for a CLI; replaced by a manual code review).

Acceptance gate: `cargo clippy --all-targets --all-features --locked -- -D warnings`
clean + `cargo fmt --check` clean + all tests green.

## Security (manual review) — GOOD POSTURE
- No hardcoded secrets; no outbound network (loopback only).
- No shell injection: `spawnSync` (MCP), `ProcessStartInfo.ArgumentList` (PS1),
  `Command::new().args()` (Rust) pass argv, not shell strings.
- UI: all user text is escaped via `esc()` (anti-XSS). SVG coordinates are numeric.
- Parameterized SQL (rusqlite `params!`), no interpolation.
- Static shell hooks, quoted variables, newlines/tabs sanitized in the spool.
- `loopback_only()` rejects non-loopback and https URLs for Ollama.

## HIGH — build-breaking under strict clippy (mechanical fixes, mandatory)
1. **clippy::manual_div_ceil** — `crates/filo-core/src/export.rs:321`
   `estimate_tokens`: `(text.chars().count() + 3) / 4` → `text.chars().count().div_ceil(4)`.
2. **clippy::ptr_arg** — `crates/filo-core/src/export.rs:499`
   `fn trim_to_budget(header: &str, sections: &mut Vec<Section>, budget: usize)`
   → `sections: &mut [Section]`. Callers pass `&mut sections` (coercion OK).

## MEDIUM — idioms/design (rust-best-practices)
3. **anyhow in a library** — `filo-core` uses `anyhow::Result` everywhere.
   The skill: "thiserror for library errors, anyhow only in binaries".
   Migrate `filo-core` to a `thiserror` error type (e.g. `FiloError`), keep
   `anyhow` only in `filo-cli`. Wider refactor: evaluate whether to do it now or
   track it as a post-MVP issue. (Judgment: should-fix.)
4. **unwrap()/expect() in production code** (skill: "never outside tests"):
   - `git.rs` `head_commit`: `cols.last().unwrap()` → safe indexing or `?`.
   - `terminal.rs` `run`: `.expect("piped stdout")` / `.expect("piped stderr")`
     → `ok_or_else(...)?` (guaranteed by Stdio::piped, but they violate the rule).
   - `integrate.rs`: `wrapper.parent().unwrap()`, `settings.parent().unwrap()`
     (and other `.parent().unwrap()`) → `ok_or_else(...)?`.
5. **Missing CI** — no `.github/workflows/`. Add GitHub Actions:
   `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, coverage
   (cargo-llvm-cov, target 80%+). Template in the rust-testing skill. Important
   for a public OSS project.
6. **Missing doc comments on the public API** — `lib.rs` without `#![deny(missing_docs)]`
   and public items without `///`. Add doc comments to filo-core's public API
   (the skill recommends docs for the public API).

## LOW — test quality / robustness
7. **clippy::bool_assert_comparison** — `crates/filo-core/tests/integration.rs`
   lines 233, 237, 270, 271, 340, 357, 359: `assert_eq!(x, true)` → `assert!(x)`
   (7 occurrences). `cargo clippy --fix` applies them automatically.
8. **MCP `search_decisions` limit not validated** — `mcp-server/server.mjs`:
   `args.limit` can be negative/huge/non-number → clamp to 1..=100.
9. **UI HTTP without a bound on request-line/headers** — `ui.rs` `handle_conn`:
   unbounded `read_line` (loopback only, low risk) → add a size cap for
   robustness against malicious local clients.
10. **Missing SAFETY comment** — `search.rs` `register_vec`: the unsafe `transmute`
    for sqlite3_auto_extension has no `// SAFETY:` comment. Add an explanation.

## Spec axis (code-review) — CONFORMANT
The implementation matches `docs/roadmap.md` M0–M6 (all verified).
No scope creep detected; features align with the spec. The MVP from the original
prompt (terminal/test capture + compaction + search) is fully delivered.

## Application order
1. HIGH (1–2) + LOW clippy (7) → clean clippy gate.
2. MEDIUM unwrap/expect (4), SAFETY (10), MCP limit (8), UI bound (9).
3. MEDIUM CI (5) + docs (6).
4. MEDIUM thiserror (3): decide whether to refactor now or as a post-MVP issue.
5. RE-VERIFY: clippy -D warnings clean, fmt clean, tests green, end-to-end demo.
Commit each group separately. Do NOT say "done" without a green gate.

## Resolution (2026-12-06)

Applied and committed per group, green gate (clippy `-D warnings`, fmt, 54/54 tests):

- **Group 1** (`7285be1`): HIGH clippy (1–2) + LOW bool assert (7).
- **Group 2** (`763bb91`): unwrap/expect → `?` (4), SAFETY comment (10),
  MCP limit clamp 1..=100 (8), UI header bound 8KB + 431 (9).
- **Group 3** (`ce27f4f`): CI GitHub Actions fmt+clippy+test+coverage (5),
  doc comments on the whole public API with `#![deny(missing_docs)]` (6).
- **Group 4**: thiserror (3) — **evaluation: post-MVP issue, not refactoring now.**
  Rationale: `anyhow` in a library is an idiomatic should-fix, not a
  correctness/security bug; migrating to `FiloError` (thiserror) touches every
  module, error propagation in the CLI, and the 54 tests, and is a breaking
  change to the public API (`anyhow::Result` → `Result<T, FiloError>`).
  Marginal benefit at this stage; to be done deliberately post-MVP.
  Tracked as an issue: "migrate filo-core from anyhow to thiserror".

Security: posture confirmed good (manual review), no open findings.
