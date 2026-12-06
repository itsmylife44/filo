# filo-mcp

Zero-dependency MCP stdio server (Node ≥ 18, no `npm install` needed).
Exposes the `.filo/` context of the current repository to any MCP-compliant
agent: Claude Code, Codex, Cursor, Copilot, Gemini CLI, local agents.

## Run

```sh
node server.mjs            # finds .filo/ by walking up from cwd
FILO_DIR=/path/repo/.filo node server.mjs
```

You normally don't run this file from here: `filo init` embeds it, writes it to
`.filo/mcp/server.mjs` in your repository, and registers it for Claude Code
(`.mcp.json`) and Cursor (`.cursor/mcp.json`). To register it by hand in
Claude Code:

```sh
claude mcp add filo -- node /path/to/your-repo/.filo/mcp/server.mjs
```

Generic MCP client config:

```json
{ "mcpServers": { "filo": { "command": "node", "args": ["/path/to/your-repo/.filo/mcp/server.mjs"] } } }
```

## Tools

| Tool | Returns |
|---|---|
| `get_session` | Active session events; `include_archives: true` adds recent archived sessions |
| `search_decisions` | Vector recall over the decision log via the local sqlite-vec index (calls `filo search`); keyword fallback when the binary is unavailable |
| `get_blockers` | Open blockers from recent sessions |
| `get_failed_approaches` | Discarded approaches with reasons — agents should not retry these blindly |
| `get_next_actions` | TODO / next actions |

The server is **read-only**: it never writes to `.filo/`. Agents append via
the `filo` CLI, which enforces the append-only invariant on the decision log.

Protocol: MCP stdio (newline-delimited JSON-RPC 2.0), negotiates
`2025-06-18` / `2025-03-26` / `2024-11-05`.
