import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';

const ROOT = new URL('../../', import.meta.url);
const read = (rel) => readFileSync(new URL(rel, ROOT), 'utf8');

function bridgeInvokes() {
  const src = read('crates/llm-tauri/frontend/tauri-bridge.js');
  return [...src.matchAll(/invoke\('([a-z_]+)'/g)].map((m) => m[1]).sort();
}

function rustHandlers() {
  const src = read('crates/llm-tauri/src/lib.rs');
  const block = src.match(/generate_handler!\[([\s\S]*?)\]\)/);
  assert.ok(block, 'generate_handler! block not found in lib.rs');
  return [...block[1].matchAll(/commands::([a-z_]+)/g)].map((m) => m[1]).sort();
}

function bridgeListens() {
  const src = read('crates/llm-tauri/frontend/tauri-bridge.js');
  return [...src.matchAll(/listenEvent\('([a-z-]+)'/g)].map((m) => m[1]).sort();
}

function rustEmits() {
  const names = new Set();
  const rootDir = new URL('crates/llm-tauri/src/', ROOT);
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const next = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
      if (entry.isDirectory()) {
        walk(next);
      } else if (entry.name.endsWith('.rs')) {
        const src = readFileSync(next, 'utf8');
        for (const m of src.matchAll(/emit_to\(\s*"main"\s*,\s*"([a-z-]+)"/g)) names.add(m[1]);
        for (const m of src.matchAll(/\.emit\(\s*"([a-z-]+)"/g)) names.add(m[1]);
        for (const m of src.matchAll(/emit_to\(\s*"([a-z-]+)"/g)) {
          if (m[1] !== 'main') names.add(m[1]);
        }
      }
    }
  };
  walk(rootDir);
  return [...names].sort();
}

test('every command invoked from the bridge exists in the Rust handler list', () => {
  const handlers = new Set(rustHandlers());
  const missing = bridgeInvokes().filter((name) => !handlers.has(name));
  assert.deepEqual(missing, [], `bridge invokes unknown commands: ${missing.join(', ')}`);
});

test('every emitted event has a bridge listener (and vice versa, minus known gaps)', () => {
  // Known gaps: listened to in the frontend but never emitted by Rust yet.
  // Remove an entry here when the emitter is wired up (or the listener removed).
  const listenedButNeverEmitted = new Set([]);
  const listens = bridgeListens();
  const emits = rustEmits();

  const unlistened = emits.filter((name) => !listens.includes(name));
  assert.deepEqual(unlistened, [], `Rust emits events nobody listens to: ${unlistened.join(', ')}`);

  const neverEmitted = listens.filter(
    (name) => !emits.includes(name) && !listenedButNeverEmitted.has(name),
  );
  assert.deepEqual(neverEmitted, [], `bridge listens to events Rust never emits: ${neverEmitted.join(', ')}`);
});

test('Tauri CSP stays restrictive', () => {
  const conf = JSON.parse(read('crates/llm-tauri/tauri.conf.json'));
  const csp = conf.app.security.csp;
  const directives = Object.fromEntries(
    csp.split(';').map((part) => {
      const [name, ...rest] = part.trim().split(/\s+/);
      return [name, rest];
    }),
  );
  assert.ok(directives['default-src'].includes("'self'"));
  assert.ok(!directives['script-src'].includes("'unsafe-eval'"), 'script-src must not allow unsafe-eval');
  for (const name of ['default-src', 'script-src']) {
    assert.ok(!directives[name].includes('*'), `${name} must not contain a wildcard`);
  }
});

test('Tauri capability grants stay scoped to the main window', () => {
  const cap = JSON.parse(read('crates/llm-tauri/capabilities/default.json'));
  assert.deepEqual(cap.windows, ['main']);
  for (const perm of cap.permissions) {
    assert.ok(!perm.startsWith('fs:'), `unexpected fs permission: ${perm}`);
    assert.ok(!perm.includes('shell'), `unexpected shell permission: ${perm}`);
    assert.ok(
      !perm.startsWith('dialog:') || perm === 'dialog:allow-open',
      `unexpected dialog permission: ${perm}`,
    );
  }
});
