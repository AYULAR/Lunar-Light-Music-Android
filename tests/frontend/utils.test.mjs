import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  barePlId,
  blurArtUrl,
  computeLyricsActiveIndex,
  fmt,
  fmtOffsetSec,
  fmtSemis,
  fmtSpeed,
  greeting,
  hiResThumb,
  pageScrollKey,
  parseHexRgb,
  rgbToHsl,
  hslToRgb,
  ytimgDowngrade,
} from '../../crates/llm-tauri/frontend/modules/utils.js';

test('fmt formats mm:ss and clamps invalid input', () => {
  assert.equal(fmt(0), '0:00');
  assert.equal(fmt(65), '1:05');
  assert.equal(fmt(600), '10:00');
  assert.equal(fmt(-5), '0:00');
  assert.equal(fmt(NaN), '0:00');
});

test('fmtSpeed and fmtSemis', () => {
  assert.equal(fmtSpeed(1), '1.0x');
  assert.equal(fmtSpeed(1.25), '1.25x');
  assert.equal(fmtSpeed('2'), '2x');
  assert.equal(fmtSemis(2), '+2');
  assert.equal(fmtSemis(-3), '-3');
  assert.equal(fmtSemis(0), '0');
});

test('barePlId strips the VL prefix from VLPL ids', () => {
  assert.equal(barePlId('VLPL123abc'), 'PL123abc');
  assert.equal(barePlId('PL123abc'), 'PL123abc');
  assert.equal(barePlId(''), '');
  assert.equal(barePlId(null), '');
});

test('hiResThumb upgrades ytimg thumbnails to sddefault', () => {
  assert.equal(
    hiResThumb('https://i.ytimg.com/vi/abc123/hqdefault.jpg'),
    'https://i.ytimg.com/vi/abc123/sddefault.jpg',
  );
  assert.equal(
    hiResThumb('https://i.ytimg.com/vi/abc123/maxresdefault.jpg'),
    // maxresdefault is intentionally not rewritten here (may 404);
    // ytimgDowngrade handles it.
    'https://i.ytimg.com/vi/abc123/maxresdefault.jpg',
  );
  assert.equal(hiResThumb('https://example.com/a.jpg'), 'https://example.com/a.jpg');
  assert.equal(hiResThumb(''), '');
  assert.equal(
    hiResThumb('https://lh3.googleusercontent.com/a/abc=w48-h48'),
    'https://lh3.googleusercontent.com/a/abc=w1200-h1200',
  );
});

test('ytimgDowngrade walks the thumbnail quality ladder', () => {
  assert.equal(
    ytimgDowngrade('https://i.ytimg.com/vi/x/maxresdefault.jpg'),
    'https://i.ytimg.com/vi/x/sddefault.jpg',
  );
  assert.equal(
    ytimgDowngrade('https://i.ytimg.com/vi/x/sddefault.jpg'),
    'https://i.ytimg.com/vi/x/hqdefault.jpg',
  );
  assert.equal(
    ytimgDowngrade('https://i.ytimg.com/vi/x/hq720.jpg'),
    'https://i.ytimg.com/vi/x/mqdefault.jpg',
  );
  assert.equal(
    ytimgDowngrade('https://i.ytimg.com/vi/x/mqdefault.jpg'),
    'https://i.ytimg.com/vi/x/hqdefault.jpg',
  );
  assert.equal(ytimgDowngrade('https://i.ytimg.com/vi/x/hqdefault.jpg'), '');
});

test('blurArtUrl rewrites plain 4:3 ytimg thumbnails to mqdefault', () => {
  assert.equal(
    blurArtUrl('https://i.ytimg.com/vi/abc123/sddefault.jpg'),
    'https://i.ytimg.com/vi/abc123/mqdefault.jpg',
  );
  assert.equal(
    blurArtUrl('https://i.ytimg.com/vi/abc123/hqdefault.jpg'),
    'https://i.ytimg.com/vi/abc123/mqdefault.jpg',
  );
  assert.equal(
    blurArtUrl('https://i.ytimg.com/vi/abc123/default.jpg'),
    'https://i.ytimg.com/vi/abc123/mqdefault.jpg',
  );
  assert.equal(
    blurArtUrl('https://i.ytimg.com/vi/abc123/hq720.jpg?sqp=-oaymwEK&rs=xyz'),
    'https://i.ytimg.com/vi/abc123/hq720.jpg?sqp=-oaymwEK&rs=xyz',
  );
  assert.equal(
    blurArtUrl('https://lh3.googleusercontent.com/a/abc=w1200-h1200'),
    'https://lh3.googleusercontent.com/a/abc=w1200-h1200',
  );
  assert.equal(blurArtUrl(''), '');
  assert.equal(blurArtUrl(null), '');
});

test('parseHexRgb', () => {
  assert.deepEqual(parseHexRgb('#c05f8e'), [192, 95, 142]);
  assert.deepEqual(parseHexRgb('#C05F8E'), [192, 95, 142]);
  assert.equal(parseHexRgb('c05f8e'), null);
  assert.equal(parseHexRgb('#xyz'), null);
  assert.equal(parseHexRgb(''), null);
});

test('rgbToHsl/hslToRgb round-trip', () => {
  for (const rgb of [[255, 0, 0], [0, 128, 64], [12, 34, 56], [0, 0, 0], [255, 255, 255]]) {
    const [h, s, l] = rgbToHsl(rgb);
    assert.deepEqual(hslToRgb(h, s, l), rgb, `round-trip ${rgb}`);
  }
});

test('greeting by hour', () => {
  assert.equal(greeting(5), 'おはようございます');
  assert.equal(greeting(10), 'おはようございます');
  assert.equal(greeting(11), 'こんにちは');
  assert.equal(greeting(16), 'こんにちは');
  assert.equal(greeting(23), 'こんばんは');
  assert.equal(greeting(2), 'こんばんは');
});

test('pageScrollKey', () => {
  assert.equal(pageScrollKey(null), '');
  assert.equal(pageScrollKey({ type: 'search', kind: 'x' }), '');
  assert.equal(pageScrollKey({ type: 'page', kind: 'artist', id: 'UC1' }), 'artist:UC1');
  assert.equal(pageScrollKey({ type: 'page' }), ':');
});

test('fmtOffsetSec', () => {
  assert.equal(fmtOffsetSec(0), '±0.00s');
  assert.equal(fmtOffsetSec(1.5), '+1.50s');
  assert.equal(fmtOffsetSec(-0.25), '-0.25s');
});

test('computeLyricsActiveIndex', () => {
  const synced = [
    { t: 10, text: 'a' },
    { t: 20, text: 'b' },
  ];
  assert.equal(computeLyricsActiveIndex(synced, 5), 0); // clamped to first line
  assert.equal(computeLyricsActiveIndex(synced, 10), 0);
  assert.equal(computeLyricsActiveIndex(synced, 25), 1);
  assert.equal(computeLyricsActiveIndex(synced, 25, 10), 0); // +10s offset delays lyrics
  assert.equal(computeLyricsActiveIndex([], 25), -1);
  assert.equal(computeLyricsActiveIndex(null, 25), -1);
});

test('findBlackBars cuts exact matching bars and leaves dark covers whole', async () => {
  const { findBlackBars } = await import('../../crates/llm-tauri/frontend/modules/utils.js');
  const bars = (before, after, inside = 0.9) => (i) => (i < before || i >= 480 - after ? 0 : inside);
  assert.deepEqual(findBlackBars(480, bars(60, 60)), [60, 60]);
  assert.deepEqual(findBlackBars(480, bars(0, 0)), [0, 0]);
  assert.deepEqual(findBlackBars(480, bars(100, 20)), [0, 0]); // lopsided: part of the picture
  assert.deepEqual(findBlackBars(480, bars(60, 60, 0.1)), [0, 0]); // small logo on black
  assert.deepEqual(findBlackBars(480, () => 0), [0, 0]);
});
