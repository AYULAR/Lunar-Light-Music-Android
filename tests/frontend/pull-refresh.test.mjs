import assert from 'node:assert/strict';
import test from 'node:test';
import { PULL_TRIGGER, pullProgress, pullOffset } from '../../crates/llm-tauri/frontend/modules/pull-refresh.js';

test('the page follows the finger ever less and never runs away', () => {
  assert.equal(pullOffset(-20), 0);
  assert.ok(pullOffset(40) > 15 && pullOffset(40) < 40);
  assert.ok(pullOffset(80) - pullOffset(40) < pullOffset(40));
  assert.ok(pullOffset(2000) <= 104);
});

test('progress is complete exactly where letting go refreshes', () => {
  assert.equal(pullProgress(0), 0);
  assert.ok(pullProgress(PULL_TRIGGER - 1) < 1);
  assert.equal(pullProgress(PULL_TRIGGER), 1);
  assert.equal(pullProgress(100), 1);
});
