# Competitive analysis — December 2026

Verified against public sources in December 2026. The GitHub community
discussion #208251 cited in the original brief could not be independently
verified; the pain it describes is corroborated by the existence and
positioning of the tools below.

## 1. session-handoff-kit (MIT)

Source: https://github.com/alapha888/session-handoff-kit

A free kit for users of AI coding agents (Claude Code, Codex, Cursor, Gemini
CLI): end every session with a structured handoff so the next session — or the
next agent — starts from facts, not from a degraded, over-full context.

- **Model**: manual. The developer writes a structured handoff at session end.
- **Gaps Filo fills**:
  - No automatic capture: git diffs, terminal output, test results are never
    recorded unless a human writes them down — exactly at the moment (mid-debug)
    when they won't.
  - No compaction, no token budget, no search.
  - No machine-readable versioned schema; no MCP surface.

## 2. meld

Sources: https://meld.mergeinc.workers.dev/ · https://github.com/lemonaide152/meld

Ephemeral context bridge on Cloudflare Workers. One link; each party pours in
context; when the exchange resolves, the link dissolves. Verified properties:
held in memory only while live, closes after 36 h without a reply (24 h after
each reply), no history, no accounts, explicitly "not for secrets".

- **Gaps Filo fills**:
  - Not durable: context dies with the link. Filo's context is a git-versioned
    artifact that lives as long as the repo.
  - Hosted: plaintext leaves the machine. Filo never sends anything anywhere.
  - No capture, no compaction, no search, no schema.

## 3. ContextStream (MIT client, closed hosted backend)

Source: https://github.com/contextstream/mcp-server (49 stars, 12 forks —
verified Dec 2026).

More mature than "early-stage MCP server": semantic code search, dependency
graphs, saved team decisions, Live Capsule share links (7-day default expiry),
and remote builds via MachineStream. Two facts matter for positioning:

1. The open-source repo is the Rust MCP server/client and setup tooling.
   **"The hosted backend is separate and is not included here."**
2. **"Indexing sends eligible source contents to ContextStream for hosted
   search."** An account (or guest trial) and credits are required; transcript
   saving and git metadata capture are on by default.

- **Gaps Filo fills**:
  - Context lives in a vendor cloud, not in your repo; it is not a
    git-versioned artifact traveling with the code.
  - Agent access is MCP-first; the non-MCP path (Live Capsule) is a hosted,
    expiring link — not a local prompt-ready file.
  - Sensitive projects must opt out of capture paths; Filo is local by
    construction, with no account and no telemetry.
- **What they validate**: git capture hooks and decision memory are the right
  primitives — they ship `CONTEXTSTREAM_GIT_CAPTURE` and decision tools too.
  Filo's bet is that the *format*, not the hosted service, should be the product.

## 4. AGENTS.md / AI_CONTEXT / context_architecture_bundle

Conventions and patterns, not tools. A markdown file someone must remember to
update. No capture, no compaction, no budget, no interoperable schema, no
query surface. Filo's export can emit an AGENTS.md-compatible section (roadmap
M5), so the convention becomes a *view* of captured context instead of a
hand-maintained source of truth.

## Capability matrix

| Capability                        | Handoff Kit | meld | ContextStream | AGENTS.md | **Filo** |
|-----------------------------------|:-----------:|:----:|:-------------:|:---------:|:--------:|
| Automatic git capture             | –           | –    | ✓ (editor hooks) | –      | ✓ zero-config hooks |
| Automatic terminal / test capture | –           | –    | partial (remote checks) | – | M1 / M2 |
| Durable, in-repo, git-versioned   | manual file | –    | – (hosted)    | manual file | ✓ |
| Fully local, no account           | ✓           | –    | –             | ✓         | ✓ |
| Works with non-MCP agents         | ✓ (paste)   | ✓ (link) | partial (hosted capsule) | ✓ | ✓ prompt-ready export |
| Token-budgeted handoff            | –           | –    | –             | –         | ✓ `--budget` |
| Commit-triggered compaction       | –           | –    | –             | –         | M3 (local Ollama) |
| Semantic search                   | –           | –    | ✓ (hosted)    | –         | M4 (local sqlite-vec) |
| Append-only decision protection   | –           | –    | –             | –         | ✓ |

## Positioning

No existing tool combines **automatic capture + in-repo durability +
local-only + prompt-ready export for any agent + budget + compaction**.
Filo is that combination. The schema is MIT so the format can win even where
the AGPL tool is not adopted.
