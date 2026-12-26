import test from 'node:test';
import assert from 'node:assert/strict';
import { PATTERNS } from '../../crates/llm-tauri/frontend/modules/now-bars.js';

test('the bars stay in range and each one really moves', () => {
  for (const p of PATTERNS) {
    assert.ok(p.every((h) => h >= 0.16 && h <= 1));
    assert.ok(Math.max(...p) > 0.85 && Math.min(...p) < 0.45);
    // No jumps, also where the loop closes.
    p.forEach((h, i) => assert.ok(Math.abs(h - p[(i + 1) % p.length]) <= 0.4, `${i}`));
  }
});

test('no two bars move alike', () => {
  const at = (b, i) => PATTERNS[b][i % PATTERNS[b].length];
  for (const [a, b] of [[0, 1], [1, 2], [0, 2]]) {
    let diff = 0;
    for (let i = 0; i < 300; i++) diff += Math.abs(at(a, i) - at(b, i));
    assert.ok(diff / 300 > 0.15, `${a} and ${b}: ${diff / 300}`);
  }
});
