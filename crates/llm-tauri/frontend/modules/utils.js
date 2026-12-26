export function pageScrollKey(nav) {
  if (!nav || nav.type !== 'page') return '';
  return `${nav.kind || ''}:${nav.id || ''}`;
}

export function fmt(sec) {
  if (!isFinite(sec) || sec < 0) sec = 0;
  return `${Math.floor(sec / 60)}:${String(Math.floor(sec % 60)).padStart(2, '0')}`;
}

export function fmtSpeed(r) {
  const v = Math.round((Number(r) || 1) * 100) / 100;
  return v === 1 ? '1.0x' : `${v}x`;
}

export function fmtSemis(v) {
  const x = Math.round(Number(v) || 0);
  return `${x > 0 ? '+' : ''}${x}`;
}

export function barePlId(id) {
  const s = String(id || '');
  return s.startsWith('VLPL') ? s.slice(2) : s;
}

export function hiResThumb(url, size = 1200) {
  if (!url) return url;
  if (/i\.ytimg\.com\//.test(url)) {
    // sddefault is the safe ceiling: maxresdefault is missing for many
    // videos and YouTube answers with a 120x90 placeholder image.
    return url.replace(/\/(mqdefault|hqdefault|sddefault|default)\.jpg/, '/sddefault.jpg');
  }
  return url.replace(/=([sw])\d+(?:-h\d+)?/, (_m, kind) => (kind === 's' ? `=s${size}` : `=w${size}-h${size}`));
}

export function ytimgDowngrade(url) {
  if (/\/maxresdefault\.jpg/.test(url)) return url.replace('/maxresdefault.jpg', '/sddefault.jpg');
  if (/\/hq720\.jpg/.test(url)) return url.replace('/hq720.jpg', '/mqdefault.jpg');
  if (/\/sddefault\.jpg/.test(url)) return url.replace('/sddefault.jpg', '/hqdefault.jpg');
  if (/\/mqdefault\.jpg/.test(url)) return url.replace('/mqdefault.jpg', '/hqdefault.jpg');
  return '';
}

/** Rewriting the same text still lays it out and paints it again. */
export function setText(el, text) {
  if (el.textContent !== text) el.textContent = text;
}

export function blurArtUrl(url) {
  if (!url) return '';
  if (/^https?:\/\/i\.ytimg\.com\/vi\/[^/]+\/(sddefault|hqdefault|default)\.jpg$/.test(url)) {
    return url.replace(/\/(sddefault|hqdefault|default)\.jpg$/, '/mqdefault.jpg');
  }
  return url;
}

/// Black bars baked into a picture along one axis. `lit(line)` gives the share
/// (0-1) of clearly non-black pixels in a line. Returns [before, after] in lines,
/// or [0, 0] unless there are matching bars with a picture edge between them, so
/// that covers which are simply dark stay whole.
export function findBlackBars(lines, lit) {
  const isBlack = (i) => lit(i) <= 0.02;
  let start = 0;
  while (start < lines && isBlack(start)) start++;
  let end = lines - 1;
  while (end > start && isBlack(end)) end--;
  const before = start, after = lines - 1 - end;
  const picture = lines - before - after;
  if (Math.min(before, after) < lines * 0.02 || picture < lines * 0.4) return [0, 0];
  if (Math.abs(before - after) > Math.max(2, lines * 0.02)) return [0, 0];
  const edge = Math.max(2, Math.round(lines * 0.01));
  const sharp = (from, dir) => {
    for (let i = 0; i <= edge; i++) if (lit(from + i * dir) >= 0.3) return true;
    return false;
  };
  if (!sharp(start, 1) && !sharp(end, -1)) return [0, 0];
  return [before, after];
}

export function parseHexRgb(hex) {
  if (!hex || !/^#[0-9a-f]{6}$/i.test(hex)) return null;
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
}

export function rgbToHsl([r, g, b]) {
  r /= 255; g /= 255; b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  const l = (max + min) / 2;
  const s = d === 0 ? 0 : (l > 0.5 ? d / (2 - max - min) : d / (max + min));
  let h = 0;
  if (d !== 0) {
    if (max === r) h = ((g - b) / d + (g < b ? 6 : 0));
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
  }
  return [h, s, l];
}

export function hslToRgb(h, s, l) {
  h = (((h % 360) + 360) % 360) / 360;
  if (s === 0) { const v = Math.round(l * 255); return [v, v, v]; }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const f = (t) => {
    let tt = t;
    if (tt < 0) tt += 1;
    if (tt > 1) tt -= 1;
    if (tt < 1 / 6) return p + (q - p) * 6 * tt;
    if (tt < 1 / 2) return q;
    if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
    return p;
  };
  return [Math.round(f(h + 1 / 3) * 255), Math.round(f(h) * 255), Math.round(f(h - 1 / 3) * 255)];
}

export function greeting(hour = new Date().getHours()) {
  if (hour >= 4 && hour < 11) return 'おはようございます';
  if (hour >= 11 && hour < 17) return 'こんにちは';
  return 'こんばんは';
}

export function fmtOffsetSec(sec) {
  const rounded = Math.round((Number(sec) || 0) * 100) / 100;
  if (Math.abs(rounded) < 1e-4) return '±0.00s';
  return `${rounded > 0 ? '+' : ''}${rounded.toFixed(2)}s`;
}

export function computeLyricsActiveIndex(synced, posSec, offsetSec = 0) {
  if (!Array.isArray(synced) || !synced.length) return -1;
  const effectivePos = (Number(posSec) || 0) - (Number(offsetSec) || 0);
  let idx = -1;
  for (let i = 0; i < synced.length; i++) {
    if (synced[i].t <= effectivePos) idx = i;
    else break;
  }
  return idx < 0 ? 0 : idx;
}
