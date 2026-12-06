# Audit completo — Filo (2026-12-06)

Skill applicate: `rust-best-practices` (Apollo), `rust-testing` (ECC), `code-review`
(mattpocock, asse Standards + Spec), `mcp-security-audit` (GitHub, adattato
all'implementazione server), `security-audit` (squirrelscan — NON applicabile:
è uno scanner per siti web live, non per CLI; sostituito da review manuale del codice).

Gate di accettazione: `cargo clippy --all-targets --all-features --locked -- -D warnings`
pulito + `cargo fmt --check` pulito + tutti i test verdi.

## Sicurezza (review manuale) — POSTURA BUONA
- Nessun segreto hardcoded; nessuna rete in uscita (solo loopback).
- Niente shell injection: `spawnSync` (MCP), `ProcessStartInfo.ArgumentList` (PS1),
  `Command::new().args()` (Rust) passano argv, non stringhe shell.
- UI: tutto il testo utente è escapato via `esc()` (anti-XSS). Coordinate SVG numeriche.
- SQL parametrizzato (rusqlite `params!`), nessuna interpolazione.
- Hook shell statici, variabili quotate, newline/tab sanitizzati nello spool.
- `loopback_only()` rifiuta URL non-loopback e https per Ollama.

## HIGH — build-breaking sotto clippy strict (fix meccanici, obbligatori)
1. **clippy::manual_div_ceil** — `crates/filo-core/src/export.rs:321`
   `estimate_tokens`: `(text.chars().count() + 3) / 4` → `text.chars().count().div_ceil(4)`.
2. **clippy::ptr_arg** — `crates/filo-core/src/export.rs:499`
   `fn trim_to_budget(header: &str, sections: &mut Vec<Section>, budget: usize)`
   → `sections: &mut [Section]`. I caller passano `&mut sections` (coercion OK).

## MEDIUM — idiomi/design (rust-best-practices)
3. **anyhow in una libreria** — `filo-core` usa `anyhow::Result` ovunque.
   La skill: "thiserror per errori di libreria, anyhow solo nei binari".
   Migrare `filo-core` a un tipo errore `thiserror` (es. `FiloError`), tenere
   `anyhow` solo in `filo-cli`. Refactor più ampio: valutare se farlo ora o
   tracciarlo come issue post-MVP. (Giudizio: should-fix.)
4. **unwrap()/expect() in codice di produzione** (skill: "mai fuori dai test"):
   - `git.rs` `head_commit`: `cols.last().unwrap()` → indicizzazione sicura o `?`.
   - `terminal.rs` `run`: `.expect("piped stdout")` / `.expect("piped stderr")`
     → `ok_or_else(...)?` (sono garantiti da Stdio::piped, ma violano la regola).
   - `integrate.rs`: `wrapper.parent().unwrap()`, `settings.parent().unwrap()`
     (e altri `.parent().unwrap()`) → `ok_or_else(...)?`.
5. **CI mancante** — nessun `.github/workflows/`. Aggiungere GitHub Actions:
   `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, coverage
   (cargo-llvm-cov, target 80%+). Template nella skill rust-testing. Importante
   per un progetto OSS pubblico.
6. **Doc comment mancanti sull'API pubblica** — `lib.rs` senza `#![deny(missing_docs)]`
   e item pubblici senza `///`. Aggiungere doc comment alle API pubbliche di
   filo-core (la skill raccomanda doc per l'API pubblica).

## LOW — qualità test / robustezza
7. **clippy::bool_assert_comparison** — `crates/filo-core/tests/integration.rs`
   righe 233, 237, 270, 271, 340, 357, 359: `assert_eq!(x, true)` → `assert!(x)`
   (7 occorrenze). `cargo clippy --fix` le applica automaticamente.
8. **MCP `search_decisions` limit non validato** — `mcp-server/server.mjs`:
   `args.limit` può essere negativo/enorme/non-numero → clamp a 1..=100.
9. **UI HTTP senza bound su request-line/header** — `ui.rs` `handle_conn`:
   `read_line` illimitato (solo loopback, rischio basso) → aggiungere cap dimensione
   per robustezza contro client malevoli locali.
10. **SAFETY comment mancante** — `search.rs` `register_vec`: il `transmute` unsafe
    per sqlite3_auto_extension non ha commento `// SAFETY:`. Aggiungere spiegazione.

## Asse Spec (code-review) — CONFORME
L'implementazione corrisponde a `docs/roadmap.md` M0–M6 (tutti verificati).
Nessuno scope creep rilevato; le feature alignano con la spec. Il MVP del prompt
originale (cattura terminale/test + compattazione + ricerca) è tutto consegnato.

## Ordine di applicazione
1. HIGH (1–2) + LOW clippy (7) → gate clippy pulito.
2. MEDIUM unwrap/expect (4), SAFETY (10), MCP limit (8), UI bound (9).
3. MEDIUM CI (5) + doc (6).
4. MEDIUM thiserror (3): decidere se refactor ora o issue post-MVP.
5. RIVERIFICARE: clippy -D warnings pulito, fmt pulito, test verdi, demo end-to-end.
Committare ogni gruppo separatamente. NON dire "fatto" senza gate verde.

## Resolution (2026-12-06)

Applicati e committati per gruppo, gate verde (clippy `-D warnings`, fmt, 54/54 test):

- **Gruppo 1** (`7285be1`): HIGH clippy (1–2) + LOW bool assert (7).
- **Gruppo 2** (`763bb91`): unwrap/expect → `?` (4), SAFETY comment (10),
  MCP limit clamp 1..=100 (8), UI header bound 8KB + 431 (9).
- **Gruppo 3** (`ce27f4f`): CI GitHub Actions fmt+clippy+test+coverage (5),
  doc comment su tutta l'API pubblica con `#![deny(missing_docs)]` (6).
- **Gruppo 4**: thiserror (3) — **valutazione: issue post-MVP, non refactor ora.**
  Motivazione: `anyhow` in libreria è un should-fix idiomatico, non un bug di
  correttezza/sicurezza; la migrazione a `FiloError` (thiserror) tocca ogni
  modulo, la propagazione errori nella CLI e i 54 test, ed è un cambiamento
  breaking dell'API pubblica (`anyhow::Result` → `Result<T, FiloError>`).
  Beneficio marginale a questo stadio; da fare deliberatamente post-MVP.
  Tracciato come issue: "migrare filo-core da anyhow a thiserror".

Sicurezza: postura confermata buona (review manuale), nessun finding aperto.
