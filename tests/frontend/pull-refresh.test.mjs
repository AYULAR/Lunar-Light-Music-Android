import assert from 'node:assert/strict';
import test from 'node:test';
import { PULL_TRIGGER, barPose, pullProgress, pullOffset } from '../../crates/llm-tauri/frontend/modules/pull-refresh.js';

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

test('the bars start together as dots and end apart at their own heights', () => {
  for (let i = 0; i < 5; i++) assert.ok(Math.abs(barPose(i, 0).x) < 1e-9 && barPose(i, 0).height === 0.15);
  assert.deepEqual([0, 1, 2, 3, 4].map((i) => barPose(i, 1).x), [-16, -8, 0, 8, 16]);
  assert.equal(barPose(2, 1).height, 1);
  assert.ok(barPose(2, 0.5).height > barPose(0, 0.5).height);
});
