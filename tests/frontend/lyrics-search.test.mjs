import assert from 'node:assert/strict';
import { test } from 'node:test';
import { rankLyrics } from '../../crates/llm-tauri/frontend/modules/lyrics-search.js';

const hit = (title, duration, timed, text = title) => ({
  title, duration, lyrics: { lines: [text], synced: timed ? [{ t: 1, text }] : undefined },
});

test('lyrics that fit the playing song come first, and equal ones once', () => {
  const ranked = rankLyrics([
    hit('far', 277, true),
    hit('near words', 180, false),
    hit('near timed', 176, true),
    hit('again', 178, true, 'near timed'),
    hit('unknown', 0, true),
  ], 180);
  assert.deepEqual(ranked.map((r) => r.item.title), ['near timed', 'near words', 'far', 'unknown']);
  assert.deepEqual(ranked.map((r) => r.near), [true, true, false, false]);
  assert.deepEqual(rankLyrics(undefined, 180), []);
});
