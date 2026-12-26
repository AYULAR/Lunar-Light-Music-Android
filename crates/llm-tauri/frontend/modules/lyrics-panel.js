import { createLyricsSearch } from './lyrics-search.js';
import { fmt, computeLyricsActiveIndex, fmtOffsetSec } from './utils.js';

/**
 * Create the synced/plain lyrics side-panel controller.
 * Manages lyrics caching per track, timing offset adjustments, auto-scroll, and click-to-seek.
 */
export function createLyricsPanel(deps) {
  const {
    els,
    getPanelType,
    nextPanelSeq,
    getPanelSeq,
    openSidePanelShell,
    closeSidePanel,
    getCurrentSettings,
    mergeSettings,
    saveSettingsPatch,
    getPlaybackInfo,
    onSeekFromLyrics,
    copyTextToClipboard,
    showToast
  } = deps;

  let panelLyricsLines = [];
  let panelLyricsSynced = null;
  let lastLyricsId = '';
  let lastActiveLineIdx = -1;
  let lyricsManualAt = 0;

  function renderSkeleton() {
    els.sidePanelBody.textContent = '';
    const widths = [82, 64, 75, 48, 70, 58, 85, 52, 68, 44, 76, 60];
    for (const w of widths) {
      const line = document.createElement('div');
      line.className = 'sk-line lyrics-sk';
      line.style.width = `${w}%`;
      els.sidePanelBody.appendChild(line);
    }
  }

  function getOffset(videoId) {
    const currentSettings = getCurrentSettings();
    if (!videoId || !currentSettings || !currentSettings.lyricsOffsets) return 0;
    const n = Number(currentSettings.lyricsOffsets[videoId]);
    return Number.isFinite(n) ? n : 0;
  }

  function setOffset(videoId, nextSec) {
    if (!videoId) return 0;
    const currentSettings = getCurrentSettings();
    const clamped = Math.max(-5, Math.min(5, Math.round((Number(nextSec) || 0) * 20) / 20));
    const curMap = (currentSettings && currentSettings.lyricsOffsets && typeof currentSettings.lyricsOffsets === 'object')
      ? { ...currentSettings.lyricsOffsets }
      : {};
    delete curMap[videoId];
    if (Math.abs(clamped) >= 1e-4) {
      curMap[videoId] = clamped;
      const keys = Object.keys(curMap);
      if (keys.length > 100) {
        for (const k of keys.slice(0, keys.length - 100)) delete curMap[k];
      }
    }
    mergeSettings({ lyricsOffsets: curMap });
    saveSettingsPatch({ lyricsOffsets: curMap });
    const readout = els.sidePanelBody.querySelector('.lyrics-offset-val');
    if (readout) readout.textContent = fmtOffsetSec(clamped);
    updateActive(true);
    return clamped;
  }

  function updateActive(force, posSec) {
    if (getPanelType() !== 'lyrics' || !panelLyricsSynced || !panelLyricsSynced.length) return;
    const info = getPlaybackInfo();
    const currentSettings = getCurrentSettings();
    const cur = posSec != null ? posSec : info.currentTimeSec;
    const idx = computeLyricsActiveIndex(panelLyricsSynced, cur, getOffset(info.videoId));
    if (idx < 0) return;
    if (idx === lastActiveLineIdx && !force) return;
    lastActiveLineIdx = idx;
    const lines = els.sidePanelBody.querySelectorAll('.lyric-line');
    lines.forEach((el, i) => el.classList.toggle('active', i === idx));
    if (force || (currentSettings && currentSettings.lyricsAutoScroll === false)) {
      // manual setting off: only position once when the panel opens (force)
      if (!force) return;
    }
    if (force || Date.now() - lyricsManualAt > 4000) {
      const el = lines[idx];
      if (el) {
        const targetTop = Math.max(0, el.offsetTop - els.sidePanelBody.clientHeight / 2);
        if (typeof els.sidePanelBody.scrollTo === 'function') {
          els.sidePanelBody.scrollTo({
            top: targetTop,
            behavior: (force || info.reduceMotion) ? 'auto' : 'smooth'
          });
        } else {
          els.sidePanelBody.scrollTop = targetTop;
        }
      }
    }
  }

  // Choosing lyrics by hand is for phones; the desktop panel stays as it was.
  const search = createLyricsSearch({
    els,
    getPlaybackInfo,
    onPicked: (id) => {
      if (id === getPlaybackInfo().videoId) resetTrack();
      open(true);
    },
    onBack: () => open(true),
    showToast
  });

  function makeSearchBtn() {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'lyrics-btn';
    btn.textContent = '歌詞を検索';
    btn.addEventListener('click', () => {
      nextPanelSeq();
      search.open();
    });
    return btn;
  }
  const isMobile = () => document.body.classList.contains('is-mobile');

  function renderLines(lines, syncedEntries = null) {
    const info = getPlaybackInfo();
    els.sidePanelBody.textContent = '';
    const isSynced = !!(syncedEntries && syncedEntries.length);
    els.sidePanelBody.classList.toggle('plain-lyrics', !isSynced);
    const hasAny = isSynced || lines.length;
    if (!hasAny) {
      els.sidePanelStatus.textContent = '歌詞が見つかりませんでした';
      return;
    }
    const bar = document.createElement('div');
    bar.className = 'lyrics-toolbar';
    const badge = document.createElement('span');
    badge.className = 'lyrics-badge';
    const makeCopyBtn = () => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'lyrics-btn';
      btn.textContent = 'コピー';
      btn.title = '歌詞をクリップボードにコピー';
      btn.addEventListener('click', async () => {
        const text = isSynced
          ? syncedEntries.map((e) => e.text).join('\n')
          : lines.join('\n');
        const ok = copyTextToClipboard ? await copyTextToClipboard(text) : false;
        if (showToast) {
          showToast({
            title: ok ? '歌詞をコピーしました' : 'コピーできませんでした',
            artist: getPlaybackInfo().title || ''
          });
        }
      });
      return btn;
    };
    if (isSynced) {
      badge.textContent = '同期歌詞';
      const offsetControls = document.createElement('div');
      offsetControls.className = 'lyrics-offset-controls';
      const minusBtn = document.createElement('button');
      minusBtn.type = 'button';
      minusBtn.className = 'lyrics-btn';
      minusBtn.textContent = '−0.25s';
      minusBtn.title = '歌詞を0.25秒早く表示';
      minusBtn.addEventListener('click', () => {
        const vid = getPlaybackInfo().videoId;
        setOffset(vid, getOffset(vid) - 0.25);
      });
      const offsetReadout = document.createElement('button');
      offsetReadout.type = 'button';
      offsetReadout.className = 'lyrics-btn lyrics-offset-val';
      offsetReadout.textContent = fmtOffsetSec(getOffset(info.videoId));
      offsetReadout.title = 'クリックでタイミング調整をリセット';
      offsetReadout.addEventListener('click', () => setOffset(getPlaybackInfo().videoId, 0));
      const plusBtn = document.createElement('button');
      plusBtn.type = 'button';
      plusBtn.className = 'lyrics-btn';
      plusBtn.textContent = '+0.25s';
      plusBtn.title = '歌詞を0.25秒遅く表示';
      plusBtn.addEventListener('click', () => {
        const vid = getPlaybackInfo().videoId;
        setOffset(vid, getOffset(vid) + 0.25);
      });
      offsetControls.append(minusBtn, offsetReadout, plusBtn);

      const syncBtn = document.createElement('button');
      syncBtn.type = 'button';
      syncBtn.className = 'lyrics-btn lyrics-sync-btn';
      syncBtn.textContent = '現在位置へ';
      syncBtn.title = '再生中の歌詞へスクロール';
      syncBtn.addEventListener('click', () => {
        lyricsManualAt = 0;
        const el = els.sidePanelBody.querySelector('.lyric-line.active');
        if (el && typeof els.sidePanelBody.scrollTo === 'function') {
          const targetTop = Math.max(0, el.offsetTop - els.sidePanelBody.clientHeight / 2);
          els.sidePanelBody.scrollTo({ top: targetTop, behavior: getPlaybackInfo().reduceMotion ? 'auto' : 'smooth' });
        } else {
          updateActive(true);
        }
      });
      bar.append(badge, offsetControls, syncBtn, makeCopyBtn());
      if (isMobile()) bar.append(makeSearchBtn());
      els.sidePanelBody.appendChild(bar);

      for (const entry of syncedEntries) {
        const p = document.createElement('div');
        p.className = 'lyric-line seekable';
        p.textContent = entry.text;
        p.title = `${fmt(entry.t)} から再生`;
        p.addEventListener('click', () => {
          const curInfo = getPlaybackInfo();
          const rawTarget = entry.t + getOffset(curInfo.videoId);
          const target = Math.max(0, curInfo.duration ? Math.min(curInfo.duration, rawTarget) : rawTarget);
          lyricsManualAt = 0;
          onSeekFromLyrics(target);
          updateActive(true, target);
        });
        els.sidePanelBody.appendChild(p);
      }
    } else {
      badge.textContent = 'テキスト歌詞';
      bar.append(badge, makeCopyBtn());
      if (isMobile()) bar.append(makeSearchBtn());
      els.sidePanelBody.appendChild(bar);
      for (const line of lines) {
        const p = document.createElement('div');
        p.className = 'lyric-line';
        p.textContent = line;
        els.sidePanelBody.appendChild(p);
      }
    }
  }

  async function open(forceOpen) {
    if (!forceOpen && getPanelType() === 'lyrics') { closeSidePanel(); return; }
    // The next song started while the user is still looking for this one's lyrics.
    if (getPanelType() === 'lyrics' && search.isOpen()) return;
    search.close();
    const seq = nextPanelSeq();
    openSidePanelShell('lyrics', 'Lyrics');
    const info = getPlaybackInfo();
    if (!info.videoId) {
      els.sidePanelStatus.textContent = '曲を再生してください';
      els.sidePanelBody.classList.remove('plain-lyrics');
      els.sidePanelBody.textContent = '';
      panelLyricsLines = [];
      panelLyricsSynced = null;
      return;
    }
    if (lastLyricsId === info.videoId && (panelLyricsLines.length || (panelLyricsSynced && panelLyricsSynced.length))) {
      renderLines(panelLyricsLines, panelLyricsSynced);
      updateActive(true);
      return;
    }
    // Mobile usually has them stored already: then nothing else is shown first.
    let skeletonTimer = 0;
    if (document.body.classList.contains('is-mobile')) {
      els.sidePanelBody.textContent = '';
      skeletonTimer = setTimeout(() => {
        if (seq === getPanelSeq() && getPanelType() === 'lyrics') renderSkeleton();
      }, 120);
    } else {
      renderSkeleton();
    }
    const res = await window.lunar.getLyrics(info.videoId, info.title, info.artist, info.durationSec)
      .catch((err) => ({ ok: false, error: (err && err.message) || '不明なエラー' }));
    clearTimeout(skeletonTimer);
    if (seq !== getPanelSeq() || getPanelType() !== 'lyrics') return;
    if (!res || !res.ok) {
      els.sidePanelStatus.textContent = `歌詞の取得に失敗しました: ${(res && res.error) || '不明なエラー'}`;
      els.sidePanelBody.classList.remove('plain-lyrics');
      els.sidePanelBody.textContent = '';
      const retryWrap = document.createElement('div');
      retryWrap.className = 'lyrics-retry-wrap';
      const retryBtn = document.createElement('button');
      retryBtn.type = 'button';
      retryBtn.className = 'lyrics-btn';
      retryBtn.textContent = '再試行';
      retryBtn.addEventListener('click', () => open(true));
      retryWrap.appendChild(retryBtn);
      if (isMobile()) retryWrap.appendChild(makeSearchBtn());
      els.sidePanelBody.appendChild(retryWrap);
      return;
    }
    panelLyricsLines = res.lines || [];
    panelLyricsSynced = res.synced && res.synced.length ? res.synced : null;
    lastLyricsId = info.videoId;
    lastActiveLineIdx = -1;
    renderLines(panelLyricsLines, panelLyricsSynced);
    lyricsManualAt = 0;
    updateActive(true);
  }

  function resetTrack() {
    lastLyricsId = '';
    panelLyricsSynced = null;
    panelLyricsLines = [];
    lastActiveLineIdx = -1;
  }

  function markManualScroll() {
    lyricsManualAt = Date.now();
  }

  return {
    getOffset,
    setOffset,
    renderSkeleton,
    renderLines,
    updateActive,
    open,
    resetTrack,
    markManualScroll
  };
}
