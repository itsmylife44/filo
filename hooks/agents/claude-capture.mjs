#!/usr/bin/env node
import { spawnSync } from 'node:child_process';

let input = '';
process.stdin.on('data', (c) => (input += c));
process.stdin.on('end', () => {
  try {
    const hook = JSON.parse(input);
    const command = hook?.tool_input?.command;
    if (!command) return;
    const exit = hook?.tool_response?.exitCode ?? hook?.tool_response?.exit_code ?? 0;
    const bin = process.env.FILO_BIN || 'filo';
    spawnSync(bin, ['capture', 'command', '--command', command, '--exit-code', String(exit)], {
      stdio: 'ignore',
      windowsHide: true,
    });
  } catch {}
});
