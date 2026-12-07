#!/usr/bin/env node
import { createInterface } from 'node:readline';
import { readFileSync, existsSync, readdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';

const SCHEMA_VERSION = 1;
const SUPPORTED_PROTOCOLS = ['2025-06-18', '2025-03-26', '2024-11-05'];

function findFiloDir(start) {
  let dir = path.resolve(start);
  while (true) {
    const candidate = path.join(dir, '.filo');
    if (existsSync(path.join(candidate, 'filo.json'))) return candidate;
    const parent = path.dirname(dir);
    if (parent === dir) return null;
    dir = parent;
  }
}

const FILO_DIR = process.env.FILO_DIR
  ? path.resolve(process.env.FILO_DIR)
  : findFiloDir(process.cwd());

function readJsonl(file) {
  if (!existsSync(file)) return [];
  const out = [];
  for (const line of readFileSync(file, 'utf8').split('\n')) {
    const t = line.trim();
    if (!t) continue;
    try {
      const ev = JSON.parse(t);
      if (typeof ev.v === 'number' && ev.v <= SCHEMA_VERSION) out.push(ev);
    } catch {}
  }
  return out;
}

function sessionEvents() {
  return FILO_DIR ? readJsonl(path.join(FILO_DIR, 'session', 'current.jsonl')) : [];
}

function decisionEvents() {
  return FILO_DIR ? readJsonl(path.join(FILO_DIR, 'decisions', 'decisions.jsonl')) : [];
}

function archivedSessions(limit = 12) {
  if (!FILO_DIR) return [];
  const dir = path.join(FILO_DIR, 'session', 'archive');
  if (!existsSync(dir)) return [];
  const files = readdirSync(dir).filter((f) => f.endsWith('.jsonl')).sort();
  return files.slice(-limit).map((f) => ({
    file: f,
    events: readJsonl(path.join(dir, f)),
  }));
}

function text(ev) {
  return (ev.data && ev.data.text) || '';
}

function reason(ev) {
  return (ev.data && ev.data.reason) || null;
}

function entry(ev) {
  return { ts: ev.ts, kind: ev.kind, text: text(ev), reason: reason(ev) };
}

function searchDecisions(query, limit = 10) {
  const terms = String(query || '').toLowerCase().split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];
  const scored = decisionEvents()
    .map((ev) => {
      const haystack = `${text(ev)} ${reason(ev) || ''}`.toLowerCase();
      const score = terms.reduce((n, t) => n + (haystack.includes(t) ? 1 : 0), 0);
      return { ev, score };
    })
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || (a.ev.ts < b.ev.ts ? 1 : -1));
  return scored.slice(0, limit).map((x) => ({ ...entry(x.ev), score: x.score }));
}

function vectorSearch(query, limit) {
  const bin = process.env.FILO_BIN || 'filo';
  const cwd = FILO_DIR ? path.dirname(FILO_DIR) : process.cwd();
  try {
    const r = spawnSync(bin, ['search', query, '--format', 'json', '--limit', String(limit)], {
      cwd,
      encoding: 'utf8',
      timeout: 15000,
      windowsHide: true,
    });
    if (r.status === 0 && r.stdout) {
      const parsed = JSON.parse(r.stdout);
      return (parsed.results || []).map((h) => ({
        ts: h.ts,
        kind: h.kind,
        text: h.text,
        reason: h.reason ?? null,
        distance: h.distance,
      }));
    }
  } catch {}
  return null;
}

const TOOLS = [
  {
    name: 'get_session',
    description:
      'Get the active Filo session: recent notes, commits, todos, blockers captured since the last commit. Includes the last archived sessions for continuity.',
    inputSchema: {
      type: 'object',
      properties: {
        include_archives: { type: 'boolean', description: 'Include recent archived sessions (default false)' },
      },
    },
  },
  {
    name: 'search_decisions',
    description:
      'Search the long-term decision log (architectural decisions and discarded approaches with reasons). Vector recall via the local sqlite-vec index when the filo binary is available; keyword fallback otherwise.',
    inputSchema: {
      type: 'object',
      properties: {
        query: { type: 'string', description: 'What to look for, e.g. "database choice"' },
        limit: { type: 'number', description: 'Max results (default 10)' },
      },
      required: ['query'],
    },
  },
  {
    name: 'get_blockers',
    description: 'Get open blockers recorded in the recent sessions.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'get_failed_approaches',
    description: 'Get approaches that were tried and discarded, with the reason they were discarded. Do not retry these without new evidence.',
    inputSchema: { type: 'object', properties: {} },
  },
  {
    name: 'get_next_actions',
    description: 'Get the TODO / next actions recorded in the recent sessions.',
    inputSchema: { type: 'object', properties: {} },
  },
];

function recentEvents() {
  const archives = archivedSessions(12);
  return [...archives.flatMap((a) => a.events), ...sessionEvents()];
}

function callTool(name, args) {
  if (!FILO_DIR) {
    return { error: 'No .filo/ directory found. Run `filo init` in the repository first.' };
  }
  switch (name) {
    case 'get_session': {
      const result = {
        filo_dir: FILO_DIR,
        active_session: sessionEvents().map((ev) => ({ ts: ev.ts, kind: ev.kind, source: ev.source, data: ev.data })),
      };
      if (args && args.include_archives) result.archived_sessions = archivedSessions(5);
      return result;
    }
    case 'search_decisions': {
      const rawLimit = Number(args.limit);
      const limit = Number.isFinite(rawLimit)
        ? Math.min(100, Math.max(1, Math.trunc(rawLimit)))
        : 10;
      const vector = vectorSearch(args.query, limit);
      if (vector) return { query: args.query, mode: 'vector', results: vector };
      return { query: args.query, mode: 'keyword', results: searchDecisions(args.query, limit) };
    }
    case 'get_blockers':
      return { blockers: recentEvents().filter((ev) => ev.kind === 'blocker').map(entry) };
    case 'get_failed_approaches':
      return { discarded: decisionEvents().filter((ev) => ev.kind === 'discarded').map(entry) };
    case 'get_next_actions': {
      // Open TODOs only (no later `done` with the same text), deduped by text:
      // open TODOs are carried into every new session, so they repeat across archives.
      const events = recentEvents();
      const closed = (t) => events.some((d) => d.kind === 'done'
        && Date.parse(d.ts) >= Date.parse(t.ts) && text(d).trim() === text(t).trim());
      const seen = new Set();
      const open = [];
      for (const ev of events) {
        if (ev.kind !== 'todo' || closed(ev) || seen.has(text(ev))) continue;
        seen.add(text(ev));
        open.push(entry(ev));
      }
      return { next_actions: open };
    }
    default:
      throw Object.assign(new Error(`Unknown tool: ${name}`), { code: -32602 });
  }
}

function send(msg) {
  process.stdout.write(JSON.stringify(msg) + '\n');
}

function reply(id, result) {
  send({ jsonrpc: '2.0', id, result });
}

function replyError(id, code, message) {
  send({ jsonrpc: '2.0', id, error: { code, message } });
}

function handle(msg) {
  if (msg.id === undefined || msg.id === null) return;
  const { id, method, params } = msg;
  switch (method) {
    case 'initialize': {
      const requested = params && params.protocolVersion;
      const protocolVersion = SUPPORTED_PROTOCOLS.includes(requested) ? requested : SUPPORTED_PROTOCOLS[0];
      reply(id, {
        protocolVersion,
        capabilities: { tools: {} },
        serverInfo: { name: 'filo-mcp', version: '0.1.0' },
      });
      break;
    }
    case 'ping':
      reply(id, {});
      break;
    case 'tools/list':
      reply(id, { tools: TOOLS });
      break;
    case 'tools/call': {
      try {
        const result = callTool(params.name, params.arguments || {});
        reply(id, { content: [{ type: 'text', text: JSON.stringify(result, null, 2) }] });
      } catch (e) {
        if (e.code === -32602) replyError(id, e.code, e.message);
        else reply(id, { content: [{ type: 'text', text: String(e.message || e) }], isError: true });
      }
      break;
    }
    default:
      replyError(id, -32601, `Method not found: ${method}`);
  }
}

const rl = createInterface({ input: process.stdin, terminal: false });
rl.on('line', (line) => {
  const t = line.trim();
  if (!t) return;
  let msg;
  try {
    msg = JSON.parse(t);
  } catch {
    replyError(null, -32700, 'Parse error');
    return;
  }
  handle(msg);
});

process.stderr.write(
  `filo-mcp: ${FILO_DIR ? `serving ${FILO_DIR}` : 'no .filo/ found (set FILO_DIR or run inside an initialized repo)'}\n`
);
