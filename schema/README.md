# Filo schema (MIT)

This directory is the product's interoperability contract. It is **MIT-licensed**
(separately from the AGPL-3.0 tool) so any agent, editor, or tool can implement
it without license friction.

- `filo.schema.json` — JSON Schema (draft 2020-12) for the event envelope,
  every known payload, and the `.filo/filo.json` manifest.
- `examples/events.jsonl` — a valid session log.

## Layout of `.filo/`

```
.filo/
├── filo.json               manifest: schema_version, project, capture/compaction/export config
├── .gitignore              ignores index/ (rebuildable)
├── session/
│   ├── current.jsonl       active session, append-only JSONL events
│   ├── commands.spool      transient shell-wrapper buffer (drained into events)
│   └── archive/            one JSONL per archived session: <UTCstamp>-<commit>.jsonl
└── decisions/
    ├── decisions.jsonl     long-term decision + discarded events, append-only
    └── ledger.md           human-readable compacted ledger, append-only
```

## Rules for implementers

1. Every event carries `v` (schema version). Skip events with `v` greater than
   you support; never crash on them.
2. `kind` is an open string. Preserve unknown kinds; do not reject them.
3. Agents may **append** to `session/current.jsonl`. The decision log
   (`decisions/`) is append-only for everyone: no rewrites, no deletions.
   This prevents hallucination-overwrite of project history.
4. Everything is UTF-8, one JSON object per line, `\n` terminated.
5. Commit `.filo/` to git (except `index/`). The context travels with the code.

See `docs/schema.md` for the full field reference and versioning policy.
