import { fmt } from './utils.js';

/** A length this close means the times will fit as they are. */
const SAME_LENGTH_SEC = 5;

/**
 * Orders results for the playing song: a fitting length with times first,
 * then the closest length. Equal lyrics are shown once.
 */
export function rankLyrics(items, durationSec) {
  const seen = new Set();
  const scored = [];
  for (const item of items || []) {
    const timed = !!(item.lyrics && item.lyrics.synced && item.lyrics.synced.length);
    const key = `${timed}\n${(item.lyrics && item.lyrics.lines || []).join('\n')}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const diff = durationSec > 0 && item.duration > 0
      ? Math.abs(item.duration - durationSec) : Infinity;
    scored.push({ item, timed, near: diff <= SAME_LENGTH_SEC, diff });
  }
  const group = (s) => (s.near && s.timed ? 0 : 1);
  return scored.sort((a, b) =>
    group(a) - group(b)
    || (a.diff === b.diff ? 0 : a.diff - b.diff)
    || Number(b.timed) - Number(a.timed));
}

/** Search box and results shown in place of the lyrics. */
export function createLyricsSearch({ els, getPlaybackInfo, onPicked, onBack, showToast }) {
  let song = null;
  let seq = 0;

  function close() {
    song = null;
    seq++;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text) node.textContent = text;
    return node;
  }

  function open() {
    song = { ...getPlaybackInfo() };
    if (!song.videoId) { close(); return; }
    els.sidePanelStatus.textContent = '';
    els.sidePanelBody.textContent = '';
    els.sidePanelBody.classList.add('plain-lyrics');
    els.sidePanelBody.scrollTop = 0;

    const form = el('form', 'lyrics-search');
    const back = el('button', 'lyrics-btn', '戻る');
    back.type = 'button';
    back.addEventListener('click', () => { close(); onBack(); });
    const input = el('input');
    input.type = 'search';
    input.enterKeyHint = 'search';
    input.autocomplete = 'off';
    input.placeholder = '曲名、歌手名';
    input.setAttribute('aria-label', '歌詞を検索');
    form.append(back, input);
    const results = el('div');
    els.sidePanelBody.append(form, results);

    form.addEventListener('submit', (e) => {
      e.preventDefault();
      input.blur();
      if (input.value.trim()) run(input, results, input.value.trim());
    });
    run(input, results, '');
  }

  /** With no text, the song's own name is searched for and put in the box. */
  async function run(input, results, text) {
    const mine = ++seq;
    const target = song;
    results.replaceChildren(el('div', 'lyrics-search-note', '検索しています…'));
    const res = await window.lunar.searchLyrics(text, target.title, target.artist)
      .catch((err) => ({ ok: false, error: String((err && err.message) || err) }));
    if (mine !== seq) return;
    if (!text && res.query && !input.value) input.value = res.query;
    const ranked = res.ok ? rankLyrics(res.items, target.durationSec) : [];
    if (!ranked.length) {
      const note = res.ok ? '見つかりませんでした。言葉を変えて試してください' : res.error;
      results.replaceChildren(el('div', 'lyrics-search-note', note));
      return;
    }
    results.replaceChildren(...ranked.map((hit) => row(hit, target)));
  }

  function row({ item, timed, near }, target) {
    const btn = el('button', 'lyrics-hit');
    btn.type = 'button';
    const facts = [
      item.duration > 0 ? fmt(item.duration) : '',
      timed ? '同期歌詞' : 'テキスト歌詞',
      near ? '長さが同じくらい' : ''
    ].filter(Boolean).join(' • ');
    const first = (item.lyrics.lines || []).find((l) => l && l !== '♪') || '';
    btn.append(
      el('b', '', item.title),
      el('span', '', item.artist),
      el('span', near ? 'lyrics-hit-near' : '', facts),
      el('span', '', first)
    );
    btn.addEventListener('click', async () => {
      try {
        await window.lunar.pickLyrics(target.videoId, item.lyrics);
      } catch (err) {
        if (showToast) showToast({ title: '歌詞を保存できませんでした', artist: String((err && err.message) || err) });
        return;
      }
      close();
      onPicked(target.videoId);
    });
    return btn;
  }

  return { open, close, isOpen: () => !!song };
}
