import assert from 'node:assert/strict';
import { test } from 'node:test';
import { swipeAction, swipeOffset, swipeThreshold } from '../../crates/llm-tauri/frontend/modules/row-swipe.js';

test('right plays next, left adds to the queue, short moves do nothing', () => {
  const need = swipeThreshold(360);
  assert.equal(swipeAction(need, 360), 'next');
  assert.equal(swipeAction(-need, 360), 'queue');
  assert.equal(swipeAction(need - 1, 360), '');
  assert.equal(swipeAction(-need + 1, 360), '');
});

test('the row follows the finger, then slows past the threshold', () => {
  const need = swipeThreshold(360);
  assert.equal(swipeOffset(30, 360), 30);
  assert.equal(swipeOffset(-30, 360), -30);
  assert.ok(swipeOffset(need + 100, 360) < need + 100);
  assert.ok(swipeOffset(need + 100, 360) > need);
});
