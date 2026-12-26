import assert from 'node:assert/strict';
import test from 'node:test';
import { PULL_TRIGGER, moonPhase, pullOffset } from '../../crates/llm-tauri/frontend/modules/pull-refresh.js';

test('the page follows the finger ever less and never runs away', () => {
  assert.equal(pullOffset(-20), 0);
  assert.ok(pullOffset(40) > 15 && pullOffset(40) < 40);
  assert.ok(pullOffset(80) - pullOffset(40) < pullOffset(40));
  assert.ok(pullOffset(2000) <= 104);
});

test('the moon is full exactly where letting go refreshes', () => {
  assert.equal(moonPhase(0), 0);
  assert.ok(moonPhase(PULL_TRIGGER - 1) < 1);
  assert.equal(moonPhase(PULL_TRIGGER), 1);
  assert.equal(moonPhase(100), 1);
});
