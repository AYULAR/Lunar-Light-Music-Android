import {
  pageScrollKey, fmt, fmtSpeed, barePlId,
  hiResThumb, ytimgDowngrade, setText, blurArtUrl, findBlackBars, parseHexRgb, greeting
} from './modules/utils.js';
import {
  KEY_ACTIONS, bindingFor as bindingForMap, displayKey, keyDescriptor, isTextEntryTarget
} from './modules/keybindings.js';
import {
  makeStars, startAmbientClock, updateLunarPhase
} from './modules/ambient.js';
import { createModalController } from './modules/modal.js';
import { createNowBars } from './modules/now-bars.js';
import { createVisualizer } from './modules/visualizer.js';
import { renderSettingsPage as renderSettingsPageView, updateSettingsUpdaterUI } from './modules/settings-page.js';
import { renderStatsPage as renderStatsPageView } from './modules/stats-page.js';
import { createLyricsPanel } from './modules/lyrics-panel.js';
import { createQueuePanel } from './modules/queue-panel.js';
import { createPlayerControls } from './modules/player-controls.js';
import { createLibraryViews } from './modules/library-views.js';
import { createGlassSelect } from './modules/custom-select.js';
import { installSmoothWheelScroll } from './modules/smooth-scroll.js';
import { createContextMenuController } from './modules/context-menu.js';
import { createWindowChromeController } from './modules/window-chrome.js';
import { installMobileGestures } from './modules/mobile-gestures.js';
import { installRowSwipe } from './modules/row-swipe.js';
import { installPullRefresh } from './modules/pull-refresh.js';

installSmoothWheelScroll();
/* Startup diagnostics: forwards perf marks to the Rust startup trace
   (visible with LLM_STARTUP_TRACE=1). Fire-and-forget, near-zero cost. */
function traceMark(label) {
  try {
    if (document.body && document.body.classList.contains('is-mobile')
      && localStorage.getItem('lunar-startup-trace') !== '1') {
      return;
    }
    const api = window.lunar && typeof window.lunar.startupMark === 'function'
      ? window.lunar.startupMark(label)
      : null;
    if (api && typeof api.then === 'function') api.catch(() => {});
  } catch {
    /* diagnostics are best-effort */
  }
}
const bootMs = () => Math.round(performance.now() - (window.__BOOT_T0 || 0));
traceMark('modules evaluated +' + bootMs() + 'ms');

const $ = (id) => document.getElementById(id);
const els = {
  title: $('trackTitle'), titleInner: $('trackTitleInner'), artist: $('trackArtist'), album: $('trackAlbum'),
  art: $('art'), artFrame: $('artFrame'), artStage: $('artStage'),
  playBtn: $('playBtn'), prevBtn: $('prevBtn'), nextBtn: $('nextBtn'),
  seek: $('seek'), curTime: $('curTime'), durTime: $('durTime'),
  volume: $('volume'), status: $('statusText'),
  shuffleBtn: $('shuffleBtn'), repeatBtn: $('repeatBtn'),
  homeBtn: $('homeBtn'), libraryBtn: $('libraryBtn'), historyBtn: $('historyBtn'), statsBtn: $('statsBtn'), settingsBtn: $('settingsBtn'),
  playerDownloadBtn: $('playerDownloadBtn'), downloadStatus: $('downloadStatus'), playerAddBtn: $('playerAddBtn'), sleepBtn: $('sleepBtn'), sleepBtnLabel: $('sleepBtnLabel'),
  nextUp: $('nextUp'), nextUpThumb: $('nextUpThumb'), nextUpTitle: $('nextUpTitle'), nextUpArtist: $('nextUpArtist'),
  queueBtn: $('queueBtn'), lyricsBtn: $('lyricsBtn'), theaterBtn: $('theaterBtn'), speedBtn: $('speedBtn'),
  shareBtn: $('shareBtn'), abLoopBtn: $('abLoopBtn'), abLoopLabel: $('abLoopLabel'), pitchBtn: $('pitchBtn'), pitchBtnLabel: $('pitchBtnLabel'),
  playerMoreBtn: $('playerMoreBtn'), playerMoreMenu: $('playerMoreMenu'),
  trackToast: $('trackToast'), toastArt: $('toastArt'), toastTitle: $('toastTitle'), toastArtist: $('toastArtist'),
  winMin: $('winMin'), winMax: $('winMax'), winClose: $('winClose'),
  playerView: $('playerView'), playerDetails: $('playerDetails'),
  searchView: $('searchView'), searchList: $('searchList'),
  searchStatus: $('searchStatus'), searchTitle: $('searchTitle'),
  filterChips: $('filterChips'),
  pageView: $('pageView'), pageStatus: $('pageStatus'),
  pageThumb: $('pageThumb'), pageTitle: $('pageTitle'), pageSubtitle: $('pageSubtitle'), pageDescription: $('pageDescription'),
  pagePlayAll: $('pagePlayAll'), pageShuffle: $('pageShuffle'), pageSections: $('pageSections'),
  pageHero: $('pageHero'), libraryChips: $('libraryChips'),
  homeExtras: $('homeExtras'), quickPicks: $('quickPicks'),
  sidePanel: $('sidePanel'), sidePanelTitle: $('sidePanelTitle'), sidePanelClose: $('sidePanelClose'),
  sidePanelPin: $('sidePanelPin'), sidePanelTabQueue: $('sidePanelTabQueue'), sidePanelTabLyrics: $('sidePanelTabLyrics'),
  sidePanelStatus: $('sidePanelStatus'), sidePanelBody: $('sidePanelBody'),
  contextMenu: $('contextMenu'), searchSuggest: $('searchSuggest'), searchInput: $('searchInput'), searchClearBtn: $('searchClearBtn'),
  playerClose: $('playerClose'), likeBtn: $('likeBtn'), barLike: $('barLike'), miniPlayer: $('miniPlayer'),
  blurA: $('blurArtA'), blurB: $('blurArtB'),
  miniArt: $('miniArt'), miniTitle: $('miniTitle'), miniArtist: $('miniArtist'),
  miniSeekFill: $('miniSeekFill'), miniMain: $('miniMain'),
  miniPlay: $('miniPlay'), miniPrev: $('miniPrev'), miniNext: $('miniNext'),
  barShuffle: $('barShuffle'), barRepeat: $('barRepeat'), barVolume: $('barVolume'),
  barQueue: $('barQueue'), barLyrics: $('barLyrics'), barSeek: $('barSeek'), barSeekTip: $('barSeekTip'), miniModeBtn: $('miniModeBtn'), miniPinBtn: $('miniPinBtn'),
  navBack: $('navBack'), navForward: $('navForward'),
  sidebarPlaylists: $('sidebarPlaylists'), sidebarPlaylistItems: $('sidebarPlaylistItems'),
  modalOverlay: $('modalOverlay'), modalTitle: $('modalTitle'), modalBody: $('modalBody'), modalClose: $('modalClose'),
  pageManageBtn: $('pageManageBtn'), pageSaveBtn: $('pageSaveBtn'), newPlaylistBtn: $('newPlaylistBtn'), sidebarNewPlaylistBtn: $('sidebarNewPlaylistBtn'),
  searchNavBtn: $('searchNavBtn'),
  stars: $('stars')
};

let duration = 0;
let miniSeeking = false; // bottom-bar seek drag in progress
let miniSeekWasPlaying = false;
let miniSeekVideoId = '';
let currentArtwork = '';
let currentVideoId = '';
let currentPlaybackHasError = false;
let currentArtistId = '';
let currentAlbumId = '';
let currentTitleText = '';
// What the player last reported, for noticing that the title changed.
let stateTitleText = '';
let currentArtistText = '';
let currentDurationSec = 0;
let currentTimeSec = 0;
let lastStateAt = 0;
let currentRate = 1;
let isPlayingState = false;
let currentView = 'player';
let viewStack = [];
let lastQuery = '';
let currentFilter = 'all';
let currentSettings = null;
let libraryItems = [];
const savedPageScrolls = new Map();
let shownPageKey = '';
let savedSearchScroll = 0;
let savedSearchQuery = '';
let navSeq = 0;
let panelSeq = 0;
let pendingOptimisticId = '';
let pendingOptimisticAt = 0;
let settingsSaveTimer = null;
let pendingSettingsPatch = {};
function mergeSettings(next) {
  if (!next || typeof next !== 'object') return currentSettings;
  if (currentSettings && typeof currentSettings === 'object') Object.assign(currentSettings, next);
  else currentSettings = { ...next };
  return currentSettings;
}
function saveSettingsPatch(patch) {
  Object.assign(pendingSettingsPatch, patch || {});
  if (patch && patch.theme) applyTheme(patch.theme);
  clearTimeout(settingsSaveTimer);
  settingsSaveTimer = setTimeout(async () => {
    const mergedPatch = pendingSettingsPatch;
    pendingSettingsPatch = {};
    settingsSaveTimer = null;
    const next = await window.lunar.setSettings(mergedPatch).catch(() => null);
    mergeSettings(next);
  }, 50);
}
function flushPendingSettings() {
  if (!settingsSaveTimer && !Object.keys(pendingSettingsPatch).length) return;
  clearTimeout(settingsSaveTimer);
  settingsSaveTimer = null;
  const mergedPatch = pendingSettingsPatch;
  pendingSettingsPatch = {};
  if (Object.keys(mergedPatch).length) {
    window.lunar.setSettings(mergedPatch).catch(() => {});
  }
}
window.addEventListener('beforeunload', flushPendingSettings);
window.addEventListener('pagehide', flushPendingSettings);

/* Decorative starfield (deterministic-ish, generated once). */
if (document.body.classList.contains('is-mobile')) {
  setTimeout(() => makeStars(els.stars, 20), 400);
} else {
  makeStars(els.stars);
}

function sampleArtworkRgb(url, onRgb, onFail) {
  if (!url) { if (onFail) onFail(); return; }
  let sampleUrl = url;
  if (document.body && document.body.classList.contains('is-mobile')) {
    if (/googleusercontent\.com\//.test(sampleUrl) && /=w\d+-h\d+/.test(sampleUrl)) {
      sampleUrl = sampleUrl.replace(/=w\d+-h\d+/, '=w120-h120');
    } else if (/i\.ytimg\.com\/vi\/[^/]+\/(?:maxresdefault|sddefault|hqdefault)\.jpg/.test(sampleUrl)) {
      sampleUrl = sampleUrl.replace(/\/(?:maxresdefault|sddefault|hqdefault)\.jpg/, '/mqdefault.jpg');
    }
  }
  const img = new Image();
  img.crossOrigin = 'anonymous';
  img.onload = () => {
    try {
      const c = document.createElement('canvas');
      c.width = 24; c.height = 24;
      const ctx = c.getContext('2d');
      // 4:3 ytimg variants letterbox 16:9 content with black bars; crop
      // them before sampling or the accent turns dull/darker the moment
      // the higher-res variant replaces the preview ~1 s into a track.
      const iw = img.naturalWidth, ih = img.naturalHeight;
      if (iw === 120 && ih === 90) { if (onFail) onFail(); return; }
      let sx = 0, sy = 0, sw = iw, sh = ih;
      if (/i\.ytimg\.com\//.test(sampleUrl) && iw > 0 && ih > 0 && Math.abs(iw / ih - 4 / 3) < 0.05) {
        const contentH = iw * 9 / 16;
        sy = (ih - contentH) / 2;
        sh = contentH;
      }
      ctx.drawImage(img, sx, sy, sw, sh, 0, 0, 24, 24);
      const d = ctx.getImageData(0, 0, 24, 24).data;
      let r = 0, g = 0, b = 0, n = 0;
      for (let i = 0; i < d.length; i += 16) {
        const lum = (d[i] + d[i + 1] + d[i + 2]) / 3;
        if (lum > 26 && lum < 228) { r += d[i]; g += d[i + 1]; b += d[i + 2]; n++; }
      }
      if (!n) { if (onFail) onFail(); return; }
      onRgb(`${Math.round(r / n)}, ${Math.round(g / n)}, ${Math.round(b / n)}`);
    } catch { /* cross-origin sample failed; keep previous accent */ if (onFail) onFail(); }
  };
  img.onerror = () => { if (onFail) onFail(); };
  img.src = sampleUrl;
}

let accentAnimRaf = 0;
/// Tweens --accent-rgb/--accent to the target color. CSS transitions on
/// custom properties proved unreliable in WebKitGTK, so the fade is driven
/// here; retargeting mid-flight starts from the current animated value.
function animateAccentTo(rgbStr) {
  const root = document.documentElement.style;
  const parse = (s) => {
    const m = /(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/.exec(s || '');
    return m ? [+m[1], +m[2], +m[3]] : null;
  };
  const to = parse(rgbStr);
  if (!to) return;
  const from = parse(
    root.getPropertyValue('--accent-rgb')
    || getComputedStyle(document.documentElement).getPropertyValue('--accent-rgb')
  ) || to;
  cancelAnimationFrame(accentAnimRaf);
  const isMobileAnim = document.body && document.body.classList.contains('is-mobile');
  if (isMobileAnim || reduceMotionSetting || lowPowerSetting || (from[0] === to[0] && from[1] === to[1] && from[2] === to[2])) {
    root.setProperty('--accent-rgb', rgbStr);
    root.setProperty('--accent', `rgb(${rgbStr})`);
    return;
  }
  const t0 = performance.now();
  const DUR = 1400;
  const step = (now) => {
    const t = Math.min(1, (now - t0) / DUR);
    const e = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
    const s = from.map((v, i) => Math.round(v + (to[i] - v) * e)).join(', ');
    root.setProperty('--accent-rgb', s);
    root.setProperty('--accent', `rgb(${s})`);
    if (t < 1) accentAnimRaf = requestAnimationFrame(step);
  };
  accentAnimRaf = requestAnimationFrame(step);
}

let accentSeq = 0;
function applyAccentFromArtwork(url, expectedVideoId, onFail) {
  if (currentSettings && currentSettings.accentColor) return; // manual override wins
  const seq = ++accentSeq;
  const targetId = expectedVideoId || currentArtVideoId || '';
  sampleArtworkRgb(url, (rgb) => {
    if (seq !== accentSeq) return;
    if (targetId && currentArtVideoId && targetId !== currentArtVideoId) return;
    if (currentSettings && currentSettings.accentColor) return;
    animateAccentTo(rgb);
  }, () => {
    if (seq !== accentSeq) return;
    if (onFail) onFail();
  });
}
const themeMedia = window.matchMedia('(prefers-color-scheme: light)');
let themeMode = 'dark';
function syncRootBackground() {
  if (document.body.classList.contains('win-transparent')) {
    document.documentElement.style.backgroundColor = 'transparent';
  } else {
    const isLight = document.body.classList.contains('light');
    document.documentElement.style.backgroundColor = isLight ? '#efedf6' : '#0d0c13';
  }
}
function applyTheme(mode) {
  themeMode = mode || 'dark';
  const effective = themeMode === 'light' || (themeMode === 'system' && themeMedia.matches) ? 'light' : 'dark';
  document.body.classList.toggle('light', effective === 'light');
  syncRootBackground();
  if (document.body.classList.contains('is-mobile') && window.lunar && typeof window.lunar.setSystemBarTheme === 'function') {
    window.lunar.setSystemBarTheme(effective === 'light', themeMode === 'system').catch(() => {});
  }
  try { localStorage.setItem('lunar-theme', effective); } catch {}
}
window.applyTheme = applyTheme;
themeMedia.addEventListener('change', () => {
  if (themeMode === 'system') applyTheme('system');
});

const isMobileUi = () => document.body.classList.contains('is-mobile');
const PROGRESS_EVERY_MS = 250;
let lastProgressAt = 0;
const viz = createVisualizer({
  canvas: document.getElementById('vizCanvas'),
  getExpanded: () => document.body.classList.contains('expanded'),
  getAccentRgb: () => document.documentElement.style.getPropertyValue('--accent-rgb') || '167, 139, 250',
  getSidebarEl: () => document.getElementById('sidebar'),
  getToolbarEl: () => document.getElementById('toolbar'),
  artGlowEl: document.querySelector('.art-glow'),
  onFrame: (now) => { if (isMobileUi() && now - lastProgressAt >= PROGRESS_EVERY_MS - 10) showProgress(now); }
});
const { syncVizState, applyVisualizer: rawApplyVisualizer, applyVizIntensity, applyVizBars, applyVizParams } = viz;
window.lunar.onVisualizer((lv) => viz.setLevels(lv));
// Null on desktop, whose lists keep their CSS animation.
const nowBars = isMobileUi() ? createNowBars({ root: document.body }) : null;

const syncBackendVizActive = () => {
  const want = document.body.classList.contains('viz-on')
    && document.body.classList.contains('expanded')
    && !document.hidden
    && !lowPowerSetting
    && !reduceMotionSetting
    && !document.body.classList.contains('panel-open');
  window.lunar.setVizActive(want).catch(() => {});
};
const applyVisualizer = (on) => {
  rawApplyVisualizer(on);
  syncBackendVizActive();
};
const syncBackendUiState = () => {
  if (typeof window.lunar.setUiHidden === 'function') {
    window.lunar.setUiHidden(!!document.hidden).catch(() => {});
  }
  if (nowBars) nowBars.refresh();
  syncBackendVizActive();
};
document.addEventListener('visibilitychange', syncBackendUiState);
// On mobile the backend can outlive the page (playback service running, screen
// recreated) and still hold the old page's "hidden", so always report the state.
if (document.hidden || document.body.classList.contains('is-mobile')) syncBackendUiState();

let updateState = null;
const isMobileDevice = () =>
  document.body.classList.contains('is-mobile') || !!(window.lunar && window.lunar.isMobile);
setTimeout(() => {
  window.lunar.getUpdateState().then((s) => {
    if (!s) return;
    updateState = s;
    if (currentView === 'page' && currentNav && currentNav.kind === 'settings') {
      if (!updateSettingsUpdaterUI(s)) renderSettingsPage();
    }
  }).catch(() => {});
}, 150);
window.lunar.onUpdateState((s) => {
  if (!s) return;
  const prevStatus = updateState && updateState.status;
  updateState = s;
  if (currentView === 'page' && currentNav && currentNav.kind === 'settings') {
    if (!updateSettingsUpdaterUI(s) && prevStatus !== s.status) {
      renderSettingsPage();
    }
  }
  if (s.status === 'available' && s.availableVersion && prevStatus !== 'available') {
    showToast({
      title: `新しいバージョン v${s.availableVersion} が利用可能です`,
      artist: 'クリックで設定 → アップデートを開きます',
      artwork: '',
      important: true,
      onClick: () => {
        els.settingsBtn.click();
        setTimeout(() => {
          document.getElementById('settings-update-group')?.scrollIntoView({ behavior: 'smooth', block: 'center' });
        }, 80);
      }
    });
  } else if (s.status === 'downloaded' && s.availableVersion && prevStatus !== 'downloaded') {
    showToast({
      title: `v${s.availableVersion} のダウンロードが完了しました`,
      artist: 'クリックで再起動してインストールします',
      artwork: '',
      important: true,
      onClick: () => window.lunar.installUpdate().catch(() => {})
    });
  }
});

// Reduced motion / low-power mode are app settings (default off).
let reduceMotionSetting = false;
function applyReduceMotion(on) {
  reduceMotionSetting = !!on;
  document.body.classList.toggle('reduced-motion', reduceMotionSetting);
  viz.setReduceMotion(reduceMotionSetting);
  syncBackendVizActive();
  if (reduceMotionSetting && typeof hideSplash === 'function') hideSplash();
}
// Mobile only: desktop never sets these variables, so its blurs stay as written.
function applyBlur(strengthPercent, opacityPercent) {
  if (!isMobileDevice()) return;
  const pct = (v, max) => {
    const num = Number(v ?? 100);
    return Number.isFinite(num) ? Math.max(0, Math.min(max, num)) / 100 : 1;
  };
  const scale = pct(strengthPercent, 200);
  const opacity = pct(opacityPercent, 100);
  const root = document.documentElement.style;
  root.setProperty('--blur-scale', String(scale));
  root.setProperty('--blur-opacity', String(opacity));
  // Mixes each glass surface's blurred backdrop with the plain one; left out at 100%.
  if (opacity < 1) root.setProperty('--blur-fade', `opacity(${opacity})`);
  else root.removeProperty('--blur-fade');
  document.body.classList.toggle('blur-off', scale === 0 || opacity === 0);
  document.body.classList.toggle('blur-clear', opacity === 0);
}
let highRefreshRateSetting = false;
function applyHighRefreshRate(on) {
  if (!isMobileDevice() || highRefreshRateSetting === !!on) return;
  highRefreshRateSetting = !!on;
  window.lunar.setHighRefreshRate(highRefreshRateSetting).catch(() => {});
}
let lowPowerSetting = false;
function applyLowPowerMode(on) {
  lowPowerSetting = !!on;
  document.body.classList.toggle('low-power', lowPowerSetting);
  try { localStorage.setItem('lunar-low-power', lowPowerSetting ? '1' : '0'); } catch {}
  viz.setLowPower(lowPowerSetting);
  syncBackendVizActive();
  if (lowPowerSetting && typeof hideSplash === 'function') hideSplash();
}
function applyUnofficialNote(on) {
  document.body.classList.toggle('hide-unofficial', !on);
}
function applyAmbientClock(on) {
  document.body.classList.toggle('hide-clock', !on);
}
function applyMoonPhase(on) {
  document.body.classList.toggle('hide-moon', !on);
}
function applyExpandPlayerActions(on) {
  // The mobile player has its own fixed arrangement.
  if (document.body.classList.contains('is-mobile')) on = false;
  document.body.classList.toggle('expand-player-actions', !!on);
  if (on && typeof playerControls !== 'undefined' && playerControls) {
    playerControls.togglePlayerMoreMenu(false);
  }
}
function applyWindowOpacity(val) {
  if (isMobileDevice()) return;
  const num = Number(val);
  const clamped = Number.isFinite(num) ? Math.max(0.25, Math.min(1, num)) : 1;
  document.documentElement.style.setProperty('--win-opacity', String(clamped));
  document.body.classList.toggle('win-transparent', clamped < 0.995);
  syncRootBackground();
  try { localStorage.setItem('lunar-win-opacity', String(clamped)); } catch {}
}
const refreshAmbientClock = startAmbientClock(
  document.getElementById('ambientTime'),
  document.getElementById('ambientDate'),
  () => document.body.classList.contains('expanded') && !lowPowerSetting && !document.hidden
);
function setRepeatMode(btn, label) {
  if (!btn) return;
  const text = label || '';
  const mode = /one|1\s*曲|この曲/i.test(text) ? 'one' : (/all|すべて|全曲/i.test(text) ? 'all' : 'off');
  btn.classList.toggle('active', mode !== 'off');
  btn.classList.toggle('rep-one', mode === 'one');
  btn.classList.toggle('rep-all', mode === 'all');
  const title = mode === 'one' ? '1曲リピート' : mode === 'all' ? 'すべてリピート' : 'リピート';
  if (btn.title !== title) btn.title = title;
}
function repeatModeOf(btn) {
  if (!btn) return 'off';
  if (btn.classList.contains('rep-one')) return 'one';
  if (btn.classList.contains('rep-all')) return 'all';
  return 'off';
}
// Optimistic repeat: advance the UI immediately, then let the next
// real state packet confirm (or correct) it.
function cycleRepeatOptimistic() {
  const cur = repeatModeOf(els.repeatBtn);
  const next = cur === 'off' ? 'all' : cur === 'all' ? 'one' : 'off';
  const label = next === 'one' ? 'Repeat one' : next === 'all' ? 'Repeat all' : 'Repeat off';
  setRepeatMode(els.repeatBtn, label);
  setRepeatMode(els.barRepeat, label);
  window.lunar.repeat();
}
function applyLyricsSize(px) {
  const v = Math.max(12, Math.min(22, Number(px) || 15));
  document.documentElement.style.setProperty('--lyrics-size', `${v}px`);
}
function applyManualAccent(hex) {
  const rgb = parseHexRgb(hex);
  if (!rgb) return;
  cancelAnimationFrame(accentAnimRaf);
  const [r, g, b] = rgb;
  const root = document.documentElement.style;
  root.setProperty('--accent-rgb', `${r}, ${g}, ${b}`);
  root.setProperty('--accent', `rgb(${r}, ${g}, ${b})`);
}

let activeBlur = els.blurA;
const rejectedArtUrls = new Set();
let currentArtVideoId = '';
let toneAppliedVideoId = '';
function showArtworkUrl(url, videoId) {
  currentArtwork = url;
  if (videoId) currentArtVideoId = videoId;
  if (currentArtVideoId) toneAppliedVideoId = currentArtVideoId;
  document.body.classList.add('has-art');
  els.art.src = url;
  applyAccentFromArtwork(url, currentArtVideoId);
  setBlurArtwork(url);
}
function rejectArtwork(bad) {
  if (bad) rejectedArtUrls.add(bad);
  if (bad && els.art.src && els.art.src !== bad) return;
  const down = bad ? ytimgDowngrade(bad) : '';
  if (down && !rejectedArtUrls.has(down)) { showArtworkUrl(down, currentArtVideoId); return; }
  if (optimisticThumbUrl && optimisticThumbForId && optimisticThumbForId === currentArtVideoId && !rejectedArtUrls.has(optimisticThumbUrl)) { showArtworkUrl(optimisticThumbUrl, currentArtVideoId); return; }
  currentArtwork = '';
  els.art.removeAttribute('src');
  document.body.classList.remove('has-art');
}
// Mobile trims the black bars YouTube bakes into thumbnails. Each picture is
// measured once: exact bars are cut, anything without bars stays whole.
const artTrims = new Map(); // url -> inset fractions, or null when there are no bars
function measureArtTrim(url) {
  if (artTrims.has(url)) return Promise.resolve(artTrims.get(url));
  if (!/^https?:\/\/i\.ytimg\.com\//.test(url)) return Promise.resolve(null);
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onerror = () => resolve(null);
    img.onload = () => {
      let trim = null;
      try {
        const w = img.naturalWidth, h = img.naturalHeight, N = 96;
        const canvas = document.createElement('canvas');
        const scan = (cw, ch, sy, sh) => {
          canvas.width = cw; canvas.height = ch;
          const ctx = canvas.getContext('2d', { willReadFrequently: true });
          ctx.drawImage(img, 0, sy, w, sh, 0, 0, cw, ch);
          const d = ctx.getImageData(0, 0, cw, ch).data;
          return (x, y) => { const i = (y * cw + x) * 4; return d[i] + d[i + 1] + d[i + 2] > 84; };
        };
        const share = (test) => { let n = 0; for (let i = 0; i < N; i++) if (test(i)) n++; return n / N; };
        const rows = scan(N, h, 0, h);
        const rowLit = (y) => share((x) => rows(x, y));
        let [top, bottom] = findBlackBars(h, rowLit);
        // YouTube pads 16:9 pictures to 4:3 with bars of exactly 1/8. Cut those even when
        // the picture itself has dark edges (a logo in its own bar, a black cover).
        const pad = Math.round(h / 8);
        if (!top && Math.abs(w / h - 4 / 3) < 0.02) {
          let padded = true;
          for (let y = 0; y < pad - 2 && padded; y++) padded = rowLit(y) <= 0.02 && rowLit(h - 1 - y) <= 0.02;
          if (padded) top = bottom = pad;
        }
        const cols = scan(w, N, top, h - top - bottom);
        const [left, right] = findBlackBars(w, (x) => share((y) => cols(x, y)));
        if (top || left) trim = { top: top / h, right: right / w, bottom: bottom / h, left: left / w };
      } catch { /* unreadable image: show it whole */ }
      if (artTrims.size > 200) artTrims.clear();
      artTrims.set(url, trim);
      resolve(trim);
    };
    img.src = url;
  });
}
function applyArtTrim(img, trim) {
  const pct = (v) => `${(v * 100).toFixed(3)}%`;
  img.style.objectViewBox = trim ? `inset(${pct(trim.top)} ${pct(trim.right)} ${pct(trim.bottom)} ${pct(trim.left)})` : '';
}
function applyArtShape(width, height, trim) {
  const w = width * (trim ? 1 - trim.left - trim.right : 1);
  const h = height * (trim ? 1 - trim.top - trim.bottom : 1);
  els.artStage.style.setProperty('--art-aspect', `${+w.toFixed(2)} / ${+h.toFixed(2)}`);
  document.body.classList.toggle('video-track', w / h > 1.2);
}
if (document.body.classList.contains('is-mobile')) {
  els.miniArt.addEventListener('load', () => {
    const url = els.miniArt.src;
    measureArtTrim(url).then((trim) => { if (els.miniArt.src === url) applyArtTrim(els.miniArt, trim); });
  });
}
els.art.addEventListener('load', () => {
  // i.ytimg.com serves a 120x90 "three dots" placeholder for missing
  // thumbnail sizes; never let it stand in for real artwork.
  const img = els.art;
  if (img.naturalWidth === 120 && img.naturalHeight === 90) {
    rejectArtwork(img.src);
    return;
  }
  if (document.body.classList.contains('is-mobile')) {
    const url = img.src;
    measureArtTrim(url).then((trim) => {
      if (img.src !== url || !img.naturalWidth) return;
      applyArtTrim(img, trim);
      applyArtShape(img.naturalWidth, img.naturalHeight, trim);
    });
    return;
  }
  if (img.naturalWidth > 0 && img.naturalHeight > 0) {
    // Frame follows the actual image aspect so object-fit: cover
    // never crops the thumbnail (4:3 thumbs included).
    els.artStage.style.setProperty('--art-aspect', `${img.naturalWidth} / ${img.naturalHeight}`);
    document.body.classList.toggle('video-track', img.naturalWidth / img.naturalHeight > 1.2);
  }
});
els.art.addEventListener('error', () => {
  if (els.art.src) rejectArtwork(els.art.src);
});
let currentBlurUrl = '';
let blurToken = 0;
let blurFadeRaf = 0;
let blurHasActiveImage = false;
/// JS-driven crossfade: keep the previous layer opaque underneath and fade
/// only the newly decoded top layer from 0 -> 1 so total image alpha stays
/// 1.0 throughout (no mid-fade thinning/dimming in WebKitGTK).
function crossfadeBlur(next, prev, prevVisible) {
  cancelAnimationFrame(blurFadeRaf);
  blurFadeRaf = 0;
  prev.style.zIndex = '1';
  prev.style.opacity = prevVisible ? '1' : '0';
  next.style.zIndex = '2';
  next.style.opacity = '0';
  const isMobileBlur = document.body && document.body.classList.contains('is-mobile');
  const unseen = document.body.classList.contains('blur-clear');
  const DUR = (reduceMotionSetting || lowPowerSetting || unseen) ? 0 : (isMobileBlur ? 650 : 1100);
  if (DUR === 0) {
    next.style.opacity = '1';
    next.style.zIndex = '1';
    prev.style.opacity = '0';
    prev.style.zIndex = '0';
    return;
  }
  const t0 = performance.now();
  const step = (now) => {
    const t = Math.min(1, (now - t0) / DUR);
    const e = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
    next.style.opacity = e.toFixed(3);
    if (t < 1) {
      blurFadeRaf = requestAnimationFrame(step);
    } else {
      blurFadeRaf = 0;
      next.style.opacity = '1';
      next.style.zIndex = '1';
      prev.style.opacity = '0';
      prev.style.zIndex = '0';
    }
  };
  blurFadeRaf = requestAnimationFrame(step);
}
function clearBlurArtwork() {
  blurToken++;
  cancelAnimationFrame(blurFadeRaf);
  blurFadeRaf = 0;
  blurHasActiveImage = false;
  currentBlurUrl = '';
  document.body.classList.remove('has-art');
  els.blurA.style.opacity = '0';
  els.blurA.style.zIndex = '0';
  els.blurA.removeAttribute('src');
  els.blurB.style.opacity = '0';
  els.blurB.style.zIndex = '0';
  els.blurB.removeAttribute('src');
}
function setBlurArtwork(url) {
  const rawUrl = String(url || '');
  const target = blurArtUrl(rawUrl);
  if (!target || target === currentBlurUrl) return;
  currentBlurUrl = target;
  const token = ++blurToken;
  const tried = new Set();
  const nextCandidate = (candidateUrl) => {
    const down = ytimgDowngrade(candidateUrl);
    if (down && !tried.has(down)) return down;
    if (rawUrl && !tried.has(rawUrl)) return rawUrl;
    return '';
  };
  const loadAndApply = (candidateUrl) => {
    tried.add(candidateUrl);
    const loader = new Image();
    const handleReady = () => {
      if (token !== blurToken) return;
      if (loader.naturalWidth === 0 || (loader.naturalWidth === 120 && loader.naturalHeight === 90)) {
        const fallback = nextCandidate(candidateUrl);
        if (fallback) { loadAndApply(fallback); return; }
        return;
      }
      const other = activeBlur === els.blurA ? els.blurB : els.blurA;
      let base = activeBlur;
      if (blurFadeRaf) {
        cancelAnimationFrame(blurFadeRaf);
        blurFadeRaf = 0;
        const activeOp = parseFloat(activeBlur.style.opacity) || 0;
        const otherOp = parseFloat(other.style.opacity) || 0;
        if (activeOp < 0.5 && otherOp >= 0.5 && other.getAttribute('src')) {
          activeBlur.style.opacity = '0';
          activeBlur.style.zIndex = '0';
          base = other;
        } else {
          activeBlur.style.opacity = '1';
          activeBlur.style.zIndex = '1';
          other.style.opacity = '0';
          other.style.zIndex = '0';
          base = activeBlur;
        }
      }
      const prev = base;
      const next = base === els.blurA ? els.blurB : els.blurA;
      const prevVisible = blurHasActiveImage && !!prev.getAttribute('src');
      next.style.opacity = '0';
      next.style.zIndex = '2';
      next.src = candidateUrl;
      const startSwap = () => {
        if (token !== blurToken) return;
        activeBlur = next;
        blurHasActiveImage = true;
        crossfadeBlur(next, prev, prevVisible);
      };
      if (typeof next.decode === 'function') {
        next.decode().then(startSwap).catch(startSwap);
      } else {
        startSwap();
      }
    };
    const handleError = () => {
      if (token !== blurToken) return;
      const fallback = nextCandidate(candidateUrl);
      if (fallback) { loadAndApply(fallback); return; }
    };
    loader.onload = () => {
      if (typeof loader.decode === 'function') {
        loader.decode().then(handleReady).catch(handleReady);
      } else {
        handleReady();
      }
    };
    loader.onerror = handleError;
    loader.src = candidateUrl;
  };
  loadAndApply(target);
}

/* ---------------- view navigation ---------------- */
const VIEWS = { search: els.searchView, page: els.pageView };
let currentNav = { type: 'player' };
let panelType = '';
let forwardStack = [];
let currentTrackKind = 'song';
let optimisticThumbUrl = '';
let optimisticThumbForId = '';
let lastStateArtwork = '';
let pendingOptimisticKind = '';
function setNav(name) {
  document.querySelectorAll('.nav-item').forEach((b) => {
    b.classList.toggle('active', b.dataset.nav === name);
  });
}
let expandedCloseTimer = null;
let expandedOpenAnimTimer = null;
function syncTheaterBtn() {
  const on = document.body.classList.contains('theater');
  if (els.theaterBtn) {
    els.theaterBtn.classList.toggle('active', on);
    els.theaterBtn.title = on ? 'シアターモードを終了 (T)' : 'シアターモード (T)';
  }
}
let theaterCameFromExpanded = true;
function toggleTheater(force) {
  const wasOn = document.body.classList.contains('theater');
  const on = force !== undefined ? force : !wasOn;
  if (on) {
    // Remember where theater was entered from: exiting returns there
    // (expanded player, or the browse/search view underneath it).
    theaterCameFromExpanded = document.body.classList.contains('expanded');
    if (!theaterCameFromExpanded) openExpanded();
    document.body.classList.toggle('theater', true);
    viz.updateLayout();
    syncTheaterBtn();
    requestAnimationFrame(updateTheaterTitleScroll);
    return;
  }
  if (wasOn && !theaterCameFromExpanded) {
    // Keep the theater layout during the close fade so the expanded
    // layout never flashes; closeExpanded removes both classes after.
    closeExpanded();
    setTimeout(updateTheaterTitleScroll, 260);
    return;
  }
  document.body.classList.toggle('theater', false);
  viz.updateLayout();
  syncTheaterBtn();
  requestAnimationFrame(updateTheaterTitleScroll);
}
function openExpanded({ dragging = false } = {}) {
  if (expandedCloseTimer) { clearTimeout(expandedCloseTimer); expandedCloseTimer = null; }
  const wasExpanded = document.body.classList.contains('expanded');
  document.body.classList.remove('closing');
  document.body.classList.add('expanded');
  if (document.body.classList.contains('is-mobile') && !reduceMotionSetting && !wasExpanded && !dragging) {
    if (expandedOpenAnimTimer) { clearTimeout(expandedOpenAnimTimer); expandedOpenAnimTimer = null; }
    document.body.classList.add('opening-player');
    const sheet = document.getElementById('mobilePlayerSheet');
    const clearOpening = () => {
      if (expandedOpenAnimTimer) { clearTimeout(expandedOpenAnimTimer); expandedOpenAnimTimer = null; }
      if (sheet) sheet.removeEventListener('animationend', onAnimEnd);
      document.body.classList.remove('opening-player');
    };
    const onAnimEnd = (ev) => {
      if (ev.target === sheet && ev.animationName === 'mobilePlayerIn') clearOpening();
    };
    if (sheet) sheet.addEventListener('animationend', onAnimEnd);
    expandedOpenAnimTimer = setTimeout(clearOpening, 320);
  }
  refreshAmbientClock();
  if (duration > 0) {
    const est = estimatedPositionSec();
    const pct = (est / duration) * 100;
    const t = fmt(est);
    if (t !== lastCurTimeText) {
      lastCurTimeText = t;
      els.curTime.textContent = t;
    }
    if (!playerControls.isSeeking()) {
      els.seek.value = String(Math.round(pct * 10));
      playerControls.updateSeekFill(pct);
    }
  }
  // While the finger is still dragging the player open, leave the frames to the drag.
  if (dragging) return;
  syncVizState();
  syncBackendVizActive();
}
function closeExpanded(opts = {}) {
  if (!document.body.classList.contains('expanded') || (!opts.instant && document.body.classList.contains('closing'))) return;
  if (expandedCloseTimer) { clearTimeout(expandedCloseTimer); expandedCloseTimer = null; }
  if (expandedOpenAnimTimer) { clearTimeout(expandedOpenAnimTimer); expandedOpenAnimTimer = null; }
  window.lunar.setVizActive(false).catch(() => {});
  const finish = () => {
    expandedCloseTimer = null;
    document.body.classList.remove('expanded', 'closing', 'theater', 'dragging-player', 'opening-player');
    if (duration > 0) {
      setMiniSeekPct((estimatedPositionSec() / duration) * 100);
    }
    syncTheaterBtn();
    syncVizState();
  };
  if (opts.instant || reduceMotionSetting) {
    finish();
    return;
  }
  document.body.classList.add('closing');
  expandedCloseTimer = setTimeout(finish, 190);
}
function toggleExpanded() {
  // In theater mode `f` switches straight to the regular expanded player
  // (theater off, still expanded) instead of closing everything.
  if (document.body.classList.contains('theater')) {
    theaterCameFromExpanded = true;
    toggleTheater(false);
    return;
  }
  if (document.body.classList.contains('expanded')) closeExpanded();
  else openExpanded();
}
function setTrackTitle(text) {
  if (isMobileUi() && els.titleInner.dataset.text === text && els.titleInner.textContent === text) return;
  els.titleInner.textContent = text;
  els.titleInner.dataset.text = text;
  requestAnimationFrame(updateTheaterTitleScroll);
}
// Theater title is a single fixed-height line; titles wider than
// the box marquee horizontally instead of changing layout.
function updateTheaterTitleScroll() {
  const inner = els.titleInner;
  if (!inner || !els.title) return;
  const clear = () => {
    inner.classList.remove('title-scroll');
    inner.style.removeProperty('--title-scroll-dist');
    inner.style.animationDuration = '';
    inner.removeAttribute('aria-hidden');
    els.title.removeAttribute('aria-label');
    delete inner.dataset.titleScrollDist;
    delete inner.dataset.titleScrollText;
  };
  const text = inner.dataset.text || inner.textContent;
  inner.dataset.text = text;
  if (!document.body.classList.contains('theater') || reduceMotionSetting) { clear(); return; }
  const boxW = els.title.clientWidth;
  // The scrolling copy is duplicated via ::after (data-text), so the
  // loop distance is one copy plus the gap between copies: at the loop
  // point the second copy sits exactly where the first started.
  const gapPx = (parseFloat(getComputedStyle(inner).fontSize) || 16) * 2.5;
  const copyW = inner.classList.contains('title-scroll')
    ? (inner.scrollWidth - gapPx) / 2
    : inner.scrollWidth;
  if (!boxW || copyW - boxW - 2 <= 4) { clear(); return; }
  const loopDist = copyW + gapPx;
  // State packets repeat the same title frequently; don't restart
  // the marquee for an unchanged title/box combination.
  const distKey = String(Math.round(loopDist));
  if (inner.classList.contains('title-scroll')
      && inner.dataset.titleScrollDist === distKey
      && inner.dataset.titleScrollText === text) return;
  inner.classList.remove('title-scroll');
  void inner.offsetWidth;
  inner.style.setProperty('--title-scroll-dist', loopDist + 'px');
  inner.style.animationDuration = Math.max(7, loopDist / 42) + 's';
  inner.dataset.titleScrollDist = distKey;
  inner.dataset.titleScrollText = text;
  inner.setAttribute('aria-hidden', 'true');
  els.title.setAttribute('aria-label', text);
  inner.classList.add('title-scroll');
}
window.addEventListener('resize', () => requestAnimationFrame(updateTheaterTitleScroll));
function setView(name) {
  if (name === 'player') { openExpanded(); return; }
  closeExpanded();
  if (currentView === 'page') {
    // Callers set currentNav before this, so it already names the next page. Mobile
    // files the scroll position under the page being left; desktop is unchanged.
    const key = document.body.classList.contains('is-mobile') ? shownPageKey : pageScrollKey(currentNav);
    if (key) savedPageScrolls.set(key, els.pageSections.scrollTop);
  }
  if (currentView === 'search') {
    savedSearchScroll = els.searchList.scrollTop;
    savedSearchQuery = lastQuery;
  }
  currentView = name;
  shownPageKey = name === 'page' ? pageScrollKey(currentNav) : '';
  document.body.classList.toggle('browsing', true);
  if (name === 'search') setNav('search');
  for (const [key, el] of Object.entries(VIEWS)) el.hidden = key !== name;
  updateNavButtons();
}
function pushCurrentNav() {
  viewStack.push({ ...currentNav });
  forwardStack = [];
  updateNavButtons();
}
function updateNavButtons() {
  els.navBack.disabled = !viewStack.length;
  els.navForward.disabled = !forwardStack.length;
}
function forwardView() {
  const nxt = forwardStack.pop();
  if (!nxt) return;
  viewStack.push({ ...currentNav });
  restoreNav(nxt);
  updateNavButtons();
}
async function restoreNav(entry) {
  if (!entry || entry.type === 'player') {
    currentNav = { type: 'player' };
    setView('player');
    return;
  }
  if (entry.type === 'search') {
    currentNav = { ...entry };
    setView('search');
    if (els.searchInput) els.searchInput.value = entry.query || '';
    if (els.searchClearBtn) els.searchClearBtn.hidden = !(entry.query || '');
    if (entry.query) {
      els.searchTitle.textContent = `「${entry.query}」の検索結果`;
      doSearch(entry.query, entry.filter || 'all', { back: true });
    }
    return;
  }
  if (entry.type === 'page') {
    const factories = {
      home: () => window.lunar.getHome(),
      library: () => window.lunar.getLibrary(),
      history: () => window.lunar.getHistory(),
      stats: () => fetchStatsPage(currentStatsRange),
      artist: () => window.lunar.openArtist(entry.id),
      album: () => window.lunar.openAlbum(entry.id),
      playlist: () => window.lunar.openPlaylist(entry.id),
      queue: () => window.lunar.getQueue(entry.id),
      settings: async () => {
        const st = await window.lunar.getSettings().catch(() => null);
        mergeSettings(st);
        return { ok: true, page: { title: '設定', subtitle: '', thumbnail: '', kind: 'settings', sections: [] } };
      }
    };
    const titles = {
      home: greeting(), library: 'ライブラリ', history: '履歴', stats: '統計', settings: '設定',
      artist: 'アーティスト', album: 'アルバム', playlist: 'プレイリスト', queue: 'Up next'
    };
    await openPage(titles[entry.kind] || entry.title || '', factories[entry.kind] || factories.home, {
      kind: entry.kind,
      id: entry.id,
      cacheKey: entry.kind === 'stats' ? `stats:${currentStatsRange}` : undefined,
      push: false
    });
  }
}
function backView() {
  if (document.body.classList.contains('expanded')) { closeExpanded(); return; }
  const prev = viewStack.pop();
  if (prev) {
    forwardStack.push({ ...currentNav });
    restoreNav(prev);
    updateNavButtons();
  } else openPage(greeting(), () => window.lunar.getHome(), { kind: 'home', push: false });
}
function goPlayer() {
  if (document.body.classList.contains('closing')) openExpanded();
  else if (document.body.classList.contains('expanded')) closeExpanded();
  else openExpanded();
}

/* ---------------- rows & pages ---------------- */
let lastMiniSeekPct = -1;
let lastCurTimeText = '';
let lastHighlightedVid = '';
function setMiniSeekPct(pct) {
  if (miniSeeking) return; // user is dragging the bar; don't fight the preview
  const clamped = Math.max(0, Math.min(100, Number(pct) || 0));
  const rounded = Math.round(clamped * 10) / 10;
  if (rounded === lastMiniSeekPct) return;
  lastMiniSeekPct = rounded;
  els.miniSeekFill.style.transform = `translateX(${(rounded - 100).toFixed(1)}%)`;
}
function syncCurrentHighlight(vid) {
  const id = vid || '';
  lastHighlightedVid = id;
  document.querySelectorAll('.search-row.current, .card-item.current').forEach((el) => {
    if (el.dataset.vid !== id) el.classList.remove('current');
  });
  if (id) {
    document.querySelectorAll(`[data-vid="${CSS.escape(id)}"]`).forEach((el) => {
      if (!el.classList.contains('current')) el.classList.add('current');
    });
  }
}
function optimisticPlay(item) {
  if (!item || !item.id) return;
  playerControls.clearABLoop();
  currentPlaybackHasError = false;
  currentVideoId = item.id;
  pendingOptimisticId = item.id;
  pendingOptimisticAt = Date.now();
  pendingOptimisticKind = item.kind || 'song';
  currentTrackKind = pendingOptimisticKind;
  document.body.classList.toggle('video-track', pendingOptimisticKind === 'video');
  const artistText = (item.subtitle || '').split(' • ')[0] || item.artist || '';
  currentTitleText = item.title || '';
  currentArtistText = artistText;
  if (item.title) { els.miniTitle.textContent = item.title; setTrackTitle(item.title); }
  if (artistText) { els.miniArtist.textContent = artistText; els.artist.textContent = artistText; }
  els.album.textContent = item.album || '';
  els.seek.value = 0;
  playerControls.updateSeekFill(0);
  els.curTime.textContent = '0:00';
  lastCurTimeText = '0:00';
  setMiniSeekPct(0);
  // Stop the progress interpolation from advancing along the OLD track
  // while the new one loads: reset the timebase until fresh state arrives.
  const durParts = String(item.duration || '').split(':').map(Number);
  const itemDur = durParts.length && durParts.every((n) => isFinite(n)) ? durParts.reduce((a, b) => a * 60 + b, 0) : 0;
  currentTimeSec = 0;
  currentDurationSec = itemDur;
  duration = itemDur;
  lastStateAt = Date.now();
  isPlayingState = false;
  miniSeekWasPlaying = false;
  miniSeekVideoId = '';
  playerControls.resetSeekDrag();
  els.durTime.textContent = fmt(itemDur);
  optimisticThumbForId = item.id;
  els.artStage.style.removeProperty('--art-aspect');
  currentArtVideoId = item.id;
  optimisticThumbUrl = item.thumbnail ? hiResThumb(item.thumbnail) : '';
  if (item.thumbnail) {
    lastStateArtwork = item.thumbnail;
    els.miniArt.src = item.thumbnail;
    // Provisional artwork shows instantly in the expanded frame. For
    // video tracks the same full-frame image is kept after loading, so
    // nothing changes size or crop when the real artwork arrives.
    // Also start the blurred backdrop and accent tween immediately using
    // the 16:9 blurArtUrl variant so the transition begins on click; if
    // sampling fails (e.g. 120x90 placeholder), clear toneAppliedVideoId
    // so the next onState retries with the real artwork.
    currentArtwork = optimisticThumbUrl;
    els.art.src = optimisticThumbUrl;
    document.body.classList.add('has-art');
    const optId = item.id;
    toneAppliedVideoId = optId;
    applyAccentFromArtwork(optimisticThumbUrl, optId, () => {
      if (toneAppliedVideoId === optId) toneAppliedVideoId = '';
    });
    setBlurArtwork(optimisticThumbUrl);
  } else {
    lastStateArtwork = '';
    currentArtwork = '';
    toneAppliedVideoId = '';
    els.miniArt.removeAttribute('src');
    els.art.removeAttribute('src');
    clearBlurArtwork();
  }
  document.body.classList.add('playing');
  els.status.textContent = '読み込み中';
  syncCurrentHighlight(item.id);
}

function openItem(item) {
  if (!item) return;
  if (item.kind === 'song' || item.kind === 'video') {
    // The same song elsewhere in the queue is started there.
    if (item.id && item.id === currentVideoId && !currentPlaybackHasError && item.queueIndex == null) {
      playerControls.optimisticToggle();
      return;
    }
    // Stay on the current view; only the bottom player bar updates.
    // The expanded player opens only when the bar/artwork is clicked.
    optimisticPlay(item);
    window.lunar.playVideo(item.id, item.playlistId || '', serializeQueueItem(item), { index: item.queueIndex });
  } else if (item.kind === 'artist') {
    openPage('アーティスト', () => window.lunar.openArtist(item.id), { kind: 'artist', id: item.id, preview: item });
  } else if (item.kind === 'album') {
    openPage('アルバム', () => window.lunar.openAlbum(item.id), { kind: 'album', id: item.id, preview: item });
  } else if (item.kind === 'playlist') {
    openPage('プレイリスト', () => window.lunar.openPlaylist(item.id), { kind: 'playlist', id: item.id, preview: item });
  }
}

function makeMenuButton(item, extraOpts = null) {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'row-menu-btn';
  b.title = 'メニュー';
  b.setAttribute('aria-label', 'メニュー');
  b.innerHTML = '<svg viewBox="0 0 24 24"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></svg>';
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    openContextMenu(item, b, null, extraOpts);
  });
  return b;
}

function serializeQueueItem(item) {
  return {
    kind: item.kind || 'song', id: item.id, title: item.title || '',
    subtitle: item.subtitle || '', duration: item.duration || '',
    durationSecs: item.durationSecs ?? null,
    thumbnail: item.thumbnail || '', playlistId: item.playlistId || '',
    artistId: item.artistId || '', albumId: item.albumId || ''
  };
}

const contextMenu = createContextMenuController({
  menuEl: els.contextMenu,
  optimisticPlay,
  serializeQueueItem,
  getQueuePanel: () => queuePanel,
  showToast,
  getPanelType: () => panelType,
  openPlaylistPicker,
  currentPlaylistOwned,
  getCurrentNav: () => currentNav,
  invalidatePageCache: (...args) => invalidatePageCache(...args),
  barePlId,
  refreshCurrentPlaylistPage,
  getPlayerControls: () => playerControls,
  openItem,
  getMyPlaylistIds: () => myPlaylistIds,
  togglePlaylistLibrary,
});
function hideContextMenu() { contextMenu.hide(); }
function openContextMenu(item, anchor, pos, extraOpts = null) { contextMenu.open(item, anchor, pos, extraOpts); }
contextMenu.bindGlobalClose();
const sheetBackdropEl = $('sheetBackdrop');
if (sheetBackdropEl) {
  const dismissSheetFromBackdrop = (e) => {
    if (!panelType || sidePanelPinned) return;
    e.preventDefault();
    e.stopPropagation();
    closeSidePanel();
  };
  sheetBackdropEl.addEventListener('click', dismissSheetFromBackdrop, true);
  sheetBackdropEl.addEventListener('touchend', dismissSheetFromBackdrop, { passive: false });
}
document.addEventListener('click', (e) => {
  if (panelType && !sidePanelPinned && !e.target.closest('#sidePanel') && !e.target.closest('#contextMenu') && !e.target.closest('#modalOverlay') && !e.target.closest('#queueBtn, #barQueue, #lyricsBtn, #barLyrics') && !e.target.closest('#miniPlayer') && !e.target.closest('#playerDetails .controls, #playerDetails .seek-row, #playerDetails .view-actions')) {
    if (document.body.classList.contains('is-mobile')) {
      e.preventDefault();
      e.stopPropagation();
    }
    closeSidePanel();
  }
}, true);

/* ---------------- modal ---------------- */
const modal = createModalController({
  overlay: els.modalOverlay,
  titleEl: els.modalTitle,
  bodyEl: els.modalBody,
  closeBtn: els.modalClose,
  onAfterClose: () => {
    capturingKeyAction = null;
    keySettingsStatusEl = null;
    keySettingsRenderRows = null;
    shortcutsModalOpen = false;
  }
});
const { openModal, closeModal, modalStatus, fieldRow, actionRow, modalButton } = modal;

/* ---------------- own playlists ---------------- */
let myPlaylists = [];
let myPlaylistIds = new Set();
// Mobile remembers them, so a playlist's header says at once whether it is in the library.
const MY_PLAYLIST_IDS_KEY = 'lunar-my-playlist-ids';
function storeMyPlaylistIds() {
  if (!document.body.classList.contains('is-mobile')) return;
  try { localStorage.setItem(MY_PLAYLIST_IDS_KEY, JSON.stringify([...myPlaylistIds])); } catch { /* only a hint */ }
}
if (document.body.classList.contains('is-mobile')) {
  try { myPlaylistIds = new Set(JSON.parse(localStorage.getItem(MY_PLAYLIST_IDS_KEY)) || []); } catch { /* start empty */ }
}
// Playlists created this session may take a while to show up in the server
// library listing; keep them locally so they appear in the UI immediately.
let localPlaylists = [];
// Last save/remove intent per playlist, kept on top of the server listing
// while it lags behind a just-performed toggle.
const libraryToggleOverrides = new Map();
let currentPageDescription = '';
let myPlaylistsError = '';
let myPlaylistsAt = 0;
// For a page that only needs to know whether its playlist is in the library.
async function refreshMyPlaylistsForPage() {
  if (document.body.classList.contains('is-mobile') && Date.now() - myPlaylistsAt < 180_000) return;
  await refreshMyPlaylists();
}
async function refreshMyPlaylists() {
  const res = await window.lunar.listMyPlaylists().catch((err) => ({ ok: false, error: (err && err.message) || '読み込み失敗', items: [] }));
  if (res && res.ok && Array.isArray(res.items)) {
    myPlaylistsError = '';
    myPlaylistsAt = Date.now();
    const serverIds = new Set(res.items.map((i) => barePlId(i.id)));
    localPlaylists = localPlaylists.filter((lp) => !serverIds.has(barePlId(lp.id)));
    myPlaylists = [...res.items, ...localPlaylists];
    myPlaylistIds = new Set(myPlaylists.map((i) => barePlId(i.id)));
    for (const [pid, entry] of libraryToggleOverrides) {
      if (!entry || Date.now() - entry.at > 60000) { libraryToggleOverrides.delete(pid); continue; }
      if (entry.saved === myPlaylistIds.has(pid)) libraryToggleOverrides.delete(pid);
      else if (entry.saved) myPlaylistIds.add(pid);
      else myPlaylistIds.delete(pid);
    }
    storeMyPlaylistIds();
  } else {
    myPlaylistsError = (res && res.error) || '';
  }
  updateManageBtn();
  return myPlaylists;
}
function currentPlaylistId() {
  return currentNav && currentNav.type === 'page' && currentNav.kind === 'playlist' ? barePlId(currentNav.id) : '';
}
let currentPageOwned = null;
function currentPlaylistOwned() {
  const id = currentPlaylistId();
  if (!id) return false;
  if (currentPageOwned === true) return true;
  if (currentPageOwned === false) return false;
  return myPlaylistIds.has(id);
}
function updateManageBtn() {
  const isPl = !!(currentNav && currentNav.type === 'page' && currentNav.kind === 'playlist');
  if (els.pageManageBtn) els.pageManageBtn.hidden = !currentPlaylistOwned();
  if (els.pageSaveBtn) {
    const saved = isPl && myPlaylistIds.has(currentPlaylistId());
    els.pageSaveBtn.hidden = !(isPl && currentPageOwned !== true);
    els.pageSaveBtn.textContent = saved ? '✓ ライブラリに追加済み' : '＋ ライブラリに追加';
    els.pageSaveBtn.classList.toggle('active', saved);
  }
}
async function togglePlaylistLibrary(playlistId, title, artwork) {
  const saved = myPlaylistIds.has(barePlId(playlistId));
  const res = await (saved
    ? window.lunar.removePlaylistFromLibrary(playlistId)
    : window.lunar.addPlaylistToLibrary(playlistId)).catch((err) => ({ ok: false, error: err.message }));
  if (res && res.ok) {
    // Reflect immediately; the server library listing can lag a few
    // seconds behind the toggle.
    libraryToggleOverrides.set(barePlId(playlistId), { saved: !saved, at: Date.now() });
    if (saved) myPlaylistIds.delete(barePlId(playlistId));
    else myPlaylistIds.add(barePlId(playlistId));
    storeMyPlaylistIds();
    updateManageBtn();
    showToast({ title: saved ? 'ライブラリから削除しました' : 'ライブラリに追加しました', artist: title || '', artwork: artwork || '' });
    refreshPlaylistsUI();
    invalidatePageCache('library:');
    return true;
  }
  showToast({ title: saved ? '削除できませんでした' : '追加できませんでした', artist: (res && res.error) || '', artwork: artwork || '' });
  return false;
}
async function refreshPlaylistsUI() {
  invalidatePageCache('library:');
  await refreshMyPlaylists();
  loadSidebarPlaylists();
  if (currentView === 'page' && currentNav && currentNav.kind === 'library') {
    openPage('ライブラリ', () => window.lunar.getLibrary(), { kind: 'library', push: false, force: true });
  }
}
function refreshCurrentPlaylistPage() {
  if (currentView === 'page' && currentNav && currentNav.kind === 'playlist') {
    invalidatePageCache(`playlist:${currentNav.id}`);
    invalidatePageCache(`playlist:${barePlId(currentNav.id)}`);
    openPage('プレイリスト', () => window.lunar.openPlaylist(currentNav.id), { kind: 'playlist', id: currentNav.id, push: false, force: true });
  }
}
function openPlaylistCreateModal(prefillVideoId, prefillMeta) {
  openModal('新しいプレイリスト');
  const body = els.modalBody;
  const titleInp = document.createElement('input');
  titleInp.type = 'text';
  titleInp.placeholder = 'プレイリスト名';
  fieldRow(body, '名前', titleInp);
  const descInp = document.createElement('textarea');
  descInp.placeholder = '説明（任意・プレイリストページに表示されます）';
  fieldRow(body, '説明', descInp);
  const privSelect = createGlassSelect({
    options: [
      { value: 'PRIVATE', label: '非公開' },
      { value: 'UNLISTED', label: '限定公開' },
      { value: 'PUBLIC', label: '公開' }
    ],
    value: 'PRIVATE',
    ariaLabel: '公開設定'
  });
  fieldRow(body, '公開設定', privSelect.el);
  const status = modalStatus(body, '');
  const actions = actionRow(body);
  modalButton(actions, 'キャンセル', '', () => closeModal());
  const createBtn = modalButton(actions, '作成', 'primary', async () => {
    const title = titleInp.value.trim();
    if (!title) { status.textContent = '名前を入力してください'; status.className = 'modal-status error'; return; }
    createBtn.disabled = true;
    status.textContent = '作成中…';
    status.className = 'modal-status';
    const res = await window.lunar.createPlaylist({ title, description: descInp.value.trim(), privacy: privSelect.getValue(), videoIds: prefillVideoId ? [prefillVideoId] : [] }).catch((err) => ({ ok: false, error: err.message }));
    if (!res || !res.ok) {
      createBtn.disabled = false;
      status.textContent = `作成できませんでした: ${(res && res.error) || ''}`;
      status.className = 'modal-status error';
      return;
    }
    if (res.id && !localPlaylists.some((lp) => barePlId(lp.id) === barePlId(res.id))) {
      localPlaylists.push({ id: res.id, title, thumbnail: '' });
    }
    closeModal();
    showToast({ title: 'プレイリストを作成しました', artist: title, artwork: (prefillMeta && prefillMeta.thumbnail) || '' });
    refreshPlaylistsUI();
  });
  titleInp.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      if (!createBtn.disabled) createBtn.click();
    }
  });
  setTimeout(() => titleInp.focus(), 30);
}
async function openPlaylistPicker(item) {
  openModal('プレイリストに追加');
  const seq = modal.getSeq();
  const body = els.modalBody;
  const status = modalStatus(body, '読み込み中…');
  const list = document.createElement('div');
  body.appendChild(list);
  const playlists = await refreshMyPlaylists();
  if (seq !== modal.getSeq() || !modal.isOpen()) return;
  status.remove();
  if (!playlists.length) {
    const p = document.createElement('p');
    p.className = myPlaylistsError ? 'modal-status error' : 'modal-status';
    p.textContent = myPlaylistsError ? `読み込みに失敗しました: ${myPlaylistsError}` : 'プレイリストがありません';
    list.appendChild(p);
  }
  for (const pl of playlists) {
    const row = document.createElement('button');
    row.type = 'button';
    row.className = 'playlist-picker-row';
    if (pl.thumbnail) {
      const img = document.createElement('img');
      img.alt = '';
      img.loading = 'lazy';
      img.src = pl.thumbnail;
      row.appendChild(img);
    }
    const name = document.createElement('span');
    name.textContent = pl.title;
    row.appendChild(name);
    row.addEventListener('click', async () => {
      row.disabled = true;
      const res = await window.lunar.addToPlaylist(pl.id, [item.id]).catch((err) => ({ ok: false, error: err.message }));
      if (res && res.ok) {
        closeModal();
        showToast({ title: 'プレイリストに追加しました', artist: `${item.title} → ${pl.title}`, artwork: item.thumbnail || '' });
        if (currentPlaylistId() === barePlId(pl.id)) refreshCurrentPlaylistPage();
        else {
          invalidatePageCache(`playlist:${pl.id}`);
          invalidatePageCache(`playlist:${barePlId(pl.id)}`);
        }
      } else {
        row.disabled = false;
        showToast({ title: '追加できませんでした', artist: (res && res.error) || '', artwork: item.thumbnail || '' });
      }
    });
    list.appendChild(row);
  }
  const actions = actionRow(body);
  modalButton(actions, '新しいプレイリストを作成', '', () => openPlaylistCreateModal(item.id, item));
  modalButton(actions, 'キャンセル', '', () => closeModal());
}
function openPlaylistManageModal() {
  if (!currentPlaylistOwned()) return;
  openModal('プレイリストを管理');
  const body = els.modalBody;
  const nameInp = document.createElement('input');
  nameInp.type = 'text';
  nameInp.value = els.pageTitle.textContent || '';
  fieldRow(body, '名前', nameInp);
  const descInp = document.createElement('textarea');
  descInp.placeholder = '説明（任意・プレイリストページに表示されます）';
  descInp.value = currentPageDescription || '';
  fieldRow(body, '説明', descInp);
  const status = modalStatus(body, '');
  const actions = actionRow(body);
  modalButton(actions, '閉じる', '', () => closeModal());
  const saveBtn = modalButton(actions, '保存', 'primary', async () => {
    const name = nameInp.value.trim();
    const desc = descInp.value.trim();
    const nameChanged = !!name && name !== els.pageTitle.textContent;
    const descChanged = desc !== (currentPageDescription || '');
    if (!nameChanged && !descChanged) { closeModal(); return; }
    saveBtn.disabled = true;
    let res = { ok: true };
    if (nameChanged) {
      res = await window.lunar.renamePlaylist(currentNav.id, name).catch((err) => ({ ok: false, error: err.message }));
    }
    if (res && res.ok && descChanged) {
      res = await window.lunar.setPlaylistDescription(currentNav.id, desc).catch((err) => ({ ok: false, error: err.message }));
    }
    saveBtn.disabled = false;
    if (res && res.ok) {
      if (nameChanged) {
        els.pageTitle.textContent = name;
        currentNav = { ...currentNav, title: name };
        for (const lp of localPlaylists) {
          if (barePlId(lp.id) === barePlId(currentNav.id)) lp.title = name;
        }
      }
      if (descChanged) {
        currentPageDescription = desc;
        els.pageDescription.textContent = desc;
        els.pageDescription.hidden = !desc;
      }
      closeModal();
      showToast({ title: '保存しました', artist: name || els.pageTitle.textContent, artwork: '' });
      invalidatePageCache(`playlist:${currentNav.id}`);
      invalidatePageCache(`playlist:${barePlId(currentNav.id)}`);
      refreshPlaylistsUI();
    } else {
      status.textContent = `保存できませんでした: ${(res && res.error) || ''}`;
      status.className = 'modal-status error';
    }
  });
  nameInp.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      if (!saveBtn.disabled) saveBtn.click();
    }
  });
  const delRow = actionRow(body);
  let armed = false;
  const delBtn = modalButton(delRow, 'このプレイリストを削除', 'danger', async () => {
    if (!armed) {
      armed = true;
      delBtn.textContent = '本当に削除しますか？（もう一度クリック）';
      return;
    }
    delBtn.disabled = true;
    const res = await window.lunar.deletePlaylist(currentNav.id).catch((err) => ({ ok: false, error: err.message }));
    if (res && res.ok) {
      localPlaylists = localPlaylists.filter((lp) => barePlId(lp.id) !== barePlId(currentNav.id));
      closeModal();
      showToast({ title: 'プレイリストを削除しました', artist: nameInp.value, artwork: '' });
      invalidatePageCache(`playlist:${currentNav.id}`);
      invalidatePageCache(`playlist:${barePlId(currentNav.id)}`);
      backView();
      refreshPlaylistsUI();
    } else {
      delBtn.disabled = false;
      armed = false;
      delBtn.textContent = 'このプレイリストを削除';
      status.textContent = `削除できませんでした: ${(res && res.error) || ''}`;
      status.className = 'modal-status error';
    }
  });
}
let keyBindings = {};
function bindingFor(id) { return bindingForMap(keyBindings, id); }
function applyKeyBindings(bindings) {
  keyBindings = (bindings && typeof bindings === 'object') ? bindings : {};
  refreshShortcutTooltips();
}
function openShortcutsModal() {
  openModal('キーボードショートカット');
  shortcutsModalOpen = true;
  const appendKbdList = (td, tokens, fallbackText) => {
    if (!tokens || !tokens.length) { td.textContent = fallbackText || '—（未設定）'; return; }
    for (const tok of tokens) {
      const k = document.createElement('kbd');
      k.textContent = tok;
      td.appendChild(k);
    }
  };
  const rows = KEY_ACTIONS.map((a) => ({
    label: a.label,
    tokens: bindingFor(a.id).map((d) => displayKey(d))
  }));
  rows.push({ label: '検索にフォーカス（固定）', tokens: ['Ctrl/⌘ K'] });
  rows.push({ label: '戻る／進む', tokens: ['Alt ←', 'Alt →'] });
  rows.push({ label: 'マウスサイドボタン', tokens: null, fallback: '戻る／進む' });
  rows.push({ label: '閉じる', tokens: ['Esc'] });
  const table = document.createElement('table');
  table.className = 'shortcut-table';
  for (const r of rows) {
    const tr = document.createElement('tr');
    const td1 = document.createElement('td');
    td1.textContent = r.label;
    const td2 = document.createElement('td');
    appendKbdList(td2, r.tokens, r.fallback);
    tr.append(td1, td2);
    table.appendChild(tr);
  }
  els.modalBody.appendChild(table);
  const actions = actionRow(els.modalBody);
  modalButton(actions, 'キーを変更する', '', () => openKeySettingsModal());
  modalButton(actions, '閉じる', 'primary', () => closeModal());
}
let capturingKeyAction = null;
let keySettingsStatusEl = null;
let shortcutsModalOpen = false;
let keySettingsRenderRows = null;
function setKeySettingsStatus(text, isError) {
  if (!keySettingsStatusEl) return;
  keySettingsStatusEl.textContent = text || '';
  keySettingsStatusEl.classList.toggle('error', !!isError);
}
function openKeySettingsModal() {
  shortcutsModalOpen = false;
  openModal('キー設定');
  const status = modalStatus(els.modalBody, '「変更」を押してキーを押すと、そのキーに割り当てます。');
  keySettingsStatusEl = status;
  const note = document.createElement('p');
  note.className = 'modal-status';
  note.textContent = 'Esc（閉じる）・Alt+←→（戻る／進む）・Ctrl/⌘+K（検索）は固定です。';
  els.modalBody.appendChild(note);
  const list = document.createElement('div');
  els.modalBody.appendChild(list);
  const renderRows = () => {
    list.textContent = '';
    for (const action of KEY_ACTIONS) {
      const row = document.createElement('div');
      row.className = 'keybind-row' + (capturingKeyAction === action.id ? ' capturing' : '');
      const lab = document.createElement('span');
      lab.className = 'kb-label';
      lab.textContent = action.label;
      const keys = document.createElement('span');
      keys.className = 'kb-keys';
      const binds = bindingFor(action.id);
      if (binds.length) {
        for (const d of binds) {
          const k = document.createElement('kbd');
          k.textContent = displayKey(d);
          keys.appendChild(k);
        }
      } else {
        const s = document.createElement('span');
        s.className = 'modal-status';
        s.textContent = '未設定';
        keys.appendChild(s);
      }
      const changeBtn = document.createElement('button');
      changeBtn.type = 'button';
      changeBtn.className = 'chip' + (capturingKeyAction === action.id ? ' active' : '');
      changeBtn.textContent = capturingKeyAction === action.id ? 'キー入力待ち…' : '変更';
      changeBtn.addEventListener('click', () => {
        capturingKeyAction = capturingKeyAction === action.id ? null : action.id;
        setKeySettingsStatus(capturingKeyAction ? `${action.label}: キーを押してください（Escでキャンセル）` : '');
        renderRows();
      });
      const clearBtn = document.createElement('button');
      clearBtn.type = 'button';
      clearBtn.className = 'chip';
      clearBtn.textContent = '解除';
      clearBtn.title = 'キー割り当てを解除';
      clearBtn.addEventListener('click', () => {
        if (capturingKeyAction === action.id) capturingKeyAction = null;
        keyBindings[action.id] = [];
        window.lunar.setSettings({ keyBindings: { ...keyBindings } }).catch(() => {});
        setKeySettingsStatus(`${action.label} の割り当てを解除しました`);
        refreshShortcutTooltips();
        renderRows();
      });
      const resetBtn = document.createElement('button');
      resetBtn.type = 'button';
      resetBtn.className = 'chip';
      resetBtn.textContent = '初期';
      resetBtn.title = 'デフォルトに戻す';
      resetBtn.addEventListener('click', () => {
        if (capturingKeyAction === action.id) capturingKeyAction = null;
        keyBindings[action.id] = action.defaults.slice();
        window.lunar.setSettings({ keyBindings: { ...keyBindings } }).catch(() => {});
        setKeySettingsStatus(`${action.label} をデフォルトに戻しました`);
        refreshShortcutTooltips();
        renderRows();
      });
      row.append(lab, keys, changeBtn, clearBtn, resetBtn);
      list.appendChild(row);
    }
  };
  keySettingsRenderRows = renderRows;
  renderRows();
  const actions = actionRow(els.modalBody);
  modalButton(actions, 'すべてデフォルトに戻す', '', () => {
    capturingKeyAction = null;
    keyBindings = {};
    window.lunar.setSettings({ keyBindings: {} }).catch(() => {});
    setKeySettingsStatus('すべてのキーをデフォルトに戻しました');
    refreshShortcutTooltips();
    renderRows();
  });
  modalButton(actions, '閉じる', 'primary', () => closeModal());
}
function refreshShortcutTooltips() {
  const hint = (id) => {
    const b = bindingFor(id);
    return b && b.length ? ` (${displayKey(b[0])})` : '';
  };
  const setTip = (el, base, id) => {
    if (el) el.title = base + hint(id);
  };
  setTip(els.playBtn, '再生 / 一時停止', 'toggle');
  setTip(els.miniPlay, '再生 / 一時停止', 'toggle');
  setTip(els.prevBtn, '前へ', 'prev');
  setTip(els.miniPrev, '前へ', 'prev');
  setTip(els.nextBtn, '次へ', 'next');
  setTip(els.miniNext, '次へ', 'next');
  setTip(els.queueBtn, 'キュー', 'queue');
  setTip(els.barQueue, 'キュー', 'queue');
  setTip(els.lyricsBtn, '歌詞', 'lyrics');
  setTip(els.barLyrics, '歌詞', 'lyrics');
  setTip(els.theaterBtn, 'シアターモード', 'theater');
  setTip(els.shareBtn, isMobileDevice() ? '共有' : 'リンクをコピー', 'share');
}
window.addEventListener('keydown', (e) => {
  if (!capturingKeyAction) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === 'Escape') {
    capturingKeyAction = null;
    setKeySettingsStatus('キャンセルしました');
    if (keySettingsRenderRows) keySettingsRenderRows();
    return;
  }
  if (e.ctrlKey || e.metaKey || e.altKey || /^F\d+$/.test(e.key)) {
    setKeySettingsStatus('修飾キーとFキーは割り当てられません', true);
    return;
  }
  const desc = keyDescriptor(e);
  if (!desc || desc === 'Escape') return;
  const actionId = capturingKeyAction;
  const conflict = KEY_ACTIONS.find((a) => a.id !== actionId && bindingFor(a.id).includes(desc));
  capturingKeyAction = null;
  if (conflict) {
    setKeySettingsStatus(`「${displayKey(desc)}」は「${conflict.label}」で使われています`, true);
  } else {
    keyBindings[actionId] = [desc];
    window.lunar.setSettings({ keyBindings: { ...keyBindings } }).catch(() => {});
    refreshShortcutTooltips();
    const action = KEY_ACTIONS.find((a) => a.id === actionId);
    setKeySettingsStatus(`${action.label} に ${displayKey(desc)} を割り当てました`);
  }
  if (keySettingsRenderRows) keySettingsRenderRows();
}, true);
els.pageManageBtn.addEventListener('click', () => openPlaylistManageModal());
els.pageSaveBtn.addEventListener('click', () => {
  if (currentNav && currentNav.kind === 'playlist') {
    togglePlaylistLibrary(currentNav.id, els.pageTitle.textContent, pageThumbSrcForSave());
  }
});
function pageThumbSrcForSave() {
  const img = els.pageThumb;
  return img && img.style.display !== 'none' ? (img.getAttribute('src') || '') : '';
}
els.newPlaylistBtn.addEventListener('click', () => openPlaylistCreateModal());
els.sidebarNewPlaylistBtn.addEventListener('click', () => openPlaylistCreateModal());
function restorePageScroll() {
  const saved = savedPageScrolls.get(pageScrollKey(currentNav));
  if (!saved) return;
  els.pageSections.scrollTop = saved;
  if (document.body.classList.contains('is-mobile')) continueScrollRestore(saved);
}
// Mobile lists grow as they are scrolled, so the saved position may not exist yet:
// keep moving to the end until enough has been added, the list stops growing, or
// the user touches it.
function continueScrollRestore(target) {
  const el = els.pageSections;
  const seq = navSeq;
  const MAX_IDLE_FRAMES = 12;
  let idleFrames = 0;
  let lastHeight = el.scrollHeight;
  let touched = false;
  const onTouch = () => { touched = true; };
  el.addEventListener('touchstart', onTouch, { passive: true, once: true });
  const step = () => {
    const reached = Math.abs(el.scrollTop - target) <= 2;
    idleFrames = el.scrollHeight > lastHeight ? 0 : idleFrames + 1;
    if (touched || seq !== navSeq || reached || idleFrames > MAX_IDLE_FRAMES) {
      el.removeEventListener('touchstart', onTouch);
      return;
    }
    lastHeight = el.scrollHeight;
    el.scrollTop = target;
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}
const hasSavedPageScroll = () => !!savedPageScrolls.get(pageScrollKey(currentNav));
let currentStatsRange = '30d';
async function fetchStatsPage(range) {
  const res = await window.lunar.getStats(range || currentStatsRange);
  return {
    ok: true,
    page: {
      title: '統計',
      subtitle: '端末内のみで記録されるリスニング統計',
      thumbnail: '',
      kind: 'stats',
      stats: res && res.stats,
      sections: []
    }
  };
}
function renderStatsPage(stats) {
  renderStatsPageView({
    container: els.pageSections,
    stats,
    hiResThumb,
    onRangeChange: async (range) => {
      currentStatsRange = range;
      await openPage('統計', () => fetchStatsPage(range), {
        kind: 'stats',
        cacheKey: `stats:${range}`,
        push: false
      });
    },
    onClearStats: () => {
      openModal('統計をリセット');
      const seq = modal.getSeq();
      modalStatus(els.modalBody, '端末内に保存されている再生統計をすべて削除しますか？');
      const actions = actionRow(els.modalBody);
      modalButton(actions, 'キャンセル', '', () => closeModal());
      modalButton(actions, '削除する', 'danger', () => {
        if (seq !== modal.getSeq()) return;
        els.modalBody.textContent = '';
        const warn = modalStatus(els.modalBody, '本当に削除しますか？この操作は取り消せません。');
        warn.className = 'modal-status error';
        const actions2 = actionRow(els.modalBody);
        modalButton(actions2, 'キャンセル', '', () => closeModal());
        const confirmBtn = modalButton(actions2, '完全に削除する', 'danger', async () => {
          if (seq !== modal.getSeq()) return;
          confirmBtn.disabled = true;
          await window.lunar.clearStats().catch(() => null);
          invalidatePageCache('stats:');
          if (seq !== modal.getSeq()) return;
          closeModal();
          showToast({ title: '再生統計をリセットしました', artist: '新しい再生から再び記録されます', artwork: '' });
          const res = await window.lunar.getStats(currentStatsRange).catch(() => null);
          if (currentView === 'page' && currentNav && currentNav.kind === 'stats') {
            renderStatsPage(res && res.stats);
          }
        });
      });
    },
    onPlayTrack: (track) => {
      if (!track || !track.id) return;
      optimisticPlay(track);
      window.lunar.playVideo(track.id, '', track);
    },
    onSearchArtist: (name) => {
      if (!name) return;
      els.searchInput.value = name;
      pushCurrentNav();
      currentNav = { type: 'search', query: name, filter: 'artist' };
      setView('search');
      els.searchTitle.textContent = `「${name}」の検索結果`;
      doSearch(name, 'artist');
    }
  });
}
function renderSettingsPage() {
  renderSettingsPageView({
    container: els.pageSections,
    getCurrentSettings: () => currentSettings,
    getCurrentArtwork: () => currentArtwork,
    saveSettingsPatch,
    applyAllSettings,
    showToast,
    applyTheme,
    applyReduceMotion,
    applyBlur,
    applyHighRefreshRate,
    applyLowPowerMode,
    applyVisualizer,
    applyVizIntensity,
    applyVizBars,
    applyVizParams,
    resetVizAutosens: () => viz.resetAutosens(),
    applyUnofficialNote,
    applyAmbientClock,
    applyMoonPhase,
    applyExpandPlayerActions,
    applyWindowOpacity,
    applyLyricsSize,
    applyManualAccent,
    applyAccentFromArtwork,
    openShortcutsModal,
    setSpeed: (v) => playerControls.setSpeedOptimistic(v),
    pickDownloadDir: () => window.lunar.pickDownloadDir(),
    getUpdateState: () => updateState,
    checkForUpdates: () => window.lunar.checkForUpdates(),
    downloadUpdate: () => window.lunar.downloadUpdate(),
    installUpdate: () => window.lunar.installUpdate(),
    openReleasePage: () => window.lunar.openReleasePage(),
    lastfmStartAuth: () => window.lunar.lastfmStartAuth(),
    lastfmCompleteAuth: () => window.lunar.lastfmCompleteAuth(),
    lastfmDisconnect: () => window.lunar.lastfmDisconnect(),
    lastfmGetStatus: () => window.lunar.lastfmGetStatus(),
    invalidatePageCache
  });
}

els.navBack.addEventListener('click', backView);
els.navForward.addEventListener('click', forwardView);
/* ---------------- playback state ---------------- */
function syncPanelBtnStates() {
  els.queueBtn.classList.toggle('active', panelType === 'queue');
  els.barQueue.classList.toggle('active', panelType === 'queue');
  els.lyricsBtn.classList.toggle('active', panelType === 'lyrics');
  els.barLyrics.classList.toggle('active', panelType === 'lyrics');
}
let sidePanelPinned = false;
function setSidePanelPinned(pinned) {
  sidePanelPinned = !!pinned;
  els.sidePanel.classList.toggle('pinned', sidePanelPinned);
  if (els.sidePanelPin) {
    els.sidePanelPin.classList.toggle('active', sidePanelPinned);
    els.sidePanelPin.setAttribute('aria-pressed', String(sidePanelPinned));
    const label = sidePanelPinned ? '固定を解除' : '前面に固定';
    els.sidePanelPin.title = label;
    els.sidePanelPin.setAttribute('aria-label', label);
  }
}
let sidePanelCloseTimer = null;
function closeSidePanel(opts = {}) {
  panelType = '';
  setSidePanelPinned(false);
  els.sidePanel.classList.remove('lyrics-mode');
  els.sidePanelBody.classList.remove('plain-lyrics');
  if (els.sidePanelTabQueue) {
    els.sidePanelTabQueue.classList.remove('active');
    els.sidePanelTabQueue.setAttribute('aria-selected', 'false');
  }
  if (els.sidePanelTabLyrics) {
    els.sidePanelTabLyrics.classList.remove('active');
    els.sidePanelTabLyrics.setAttribute('aria-selected', 'false');
  }
  syncPanelBtnStates();
  clearTimeout(sidePanelCloseTimer);
  sidePanelCloseTimer = null;
  if (els.sidePanel.hidden) {
    document.body.classList.remove('panel-open');
    resumeViz();
    if (sheetBackdropEl) {
      sheetBackdropEl.hidden = true;
      sheetBackdropEl.classList.remove('closing');
    }
    return;
  }
  if (opts.instant || reduceMotionSetting || lowPowerSetting) {
    document.body.classList.remove('panel-open');
    resumeViz();
    els.sidePanel.hidden = true;
    els.sidePanel.classList.remove('closing');
    if (sheetBackdropEl) {
      sheetBackdropEl.hidden = true;
      sheetBackdropEl.classList.remove('closing');
    }
    return;
  }
  const isMobileSheet = document.body.classList.contains('is-mobile');
  if (isMobileSheet && sheetBackdropEl && !sheetBackdropEl.hidden) {
    sheetBackdropEl.classList.add('closing');
  } else if (sheetBackdropEl) {
    sheetBackdropEl.hidden = true;
    sheetBackdropEl.classList.remove('closing');
  }
  els.sidePanel.classList.add('closing');
  sidePanelCloseTimer = setTimeout(() => {
    sidePanelCloseTimer = null;
    document.body.classList.remove('panel-open');
    resumeViz();
    els.sidePanel.hidden = true;
    els.sidePanel.classList.remove('closing');
    if (sheetBackdropEl) {
      sheetBackdropEl.hidden = true;
      sheetBackdropEl.classList.remove('closing');
    }
  }, isMobileSheet ? 200 : 140);
}
/** The visualizer stands still under an open sheet. */
function resumeViz() {
  if (!isMobileUi()) return;
  syncVizState();
  syncBackendVizActive();
}
function openSidePanelShell(type, title) {
  const prevType = panelType;
  panelType = type;
  if (sidePanelCloseTimer) { clearTimeout(sidePanelCloseTimer); sidePanelCloseTimer = null; }
  if (prevType && prevType !== type) {
    els.sidePanelBody.textContent = '';
    els.sidePanelBody.classList.remove('plain-lyrics');
  }
  els.sidePanel.classList.remove('closing');
  els.sidePanel.hidden = false;
  if (document.body.classList.contains('is-mobile')) {
    document.body.classList.add('panel-open');
    syncBackendVizActive();
    if (sheetBackdropEl) {
      sheetBackdropEl.classList.remove('closing');
      sheetBackdropEl.hidden = false;
    }
  }
  els.sidePanel.classList.toggle('lyrics-mode', type === 'lyrics');
  if (els.sidePanelTabQueue) {
    els.sidePanelTabQueue.classList.toggle('active', type === 'queue');
    els.sidePanelTabQueue.setAttribute('aria-selected', String(type === 'queue'));
  }
  if (els.sidePanelTabLyrics) {
    els.sidePanelTabLyrics.classList.toggle('active', type === 'lyrics');
    els.sidePanelTabLyrics.setAttribute('aria-selected', String(type === 'lyrics'));
  }
  els.sidePanelTitle.textContent = title;
  els.sidePanelStatus.textContent = '';
  syncPanelBtnStates();
}
const lyricsPanel = createLyricsPanel({
  els,
  getPanelType: () => panelType,
  nextPanelSeq: () => ++panelSeq,
  getPanelSeq: () => panelSeq,
  openSidePanelShell,
  closeSidePanel,
  getCurrentSettings: () => currentSettings,
  mergeSettings,
  saveSettingsPatch,
  getPlaybackInfo: () => ({
    videoId: currentVideoId,
    title: currentTitleText,
    artist: currentArtistText,
    durationSec: currentDurationSec,
    currentTimeSec,
    duration,
    abLoop: playerControls.getABLoop(),
    reduceMotion: reduceMotionSetting
  }),
  onSeekFromLyrics: (target) => {
    currentTimeSec = target;
    lastStateAt = Date.now();
    els.curTime.textContent = fmt(target);
    if (duration > 0) {
      const pct = Math.min(100, Math.max(0, (target / duration) * 100));
      els.seek.value = String(Math.round(pct * 10));
      playerControls.updateSeekFill(pct);
      setMiniSeekPct(pct);
    }
    playerControls.checkABLoopOnSeek(target);
    window.lunar.seek(target);
  },
  copyTextToClipboard: (text) => playerControls.copyTextToClipboard(text),
  showToast
});
let sidebarPlaylistsCollapsed = false;
function applySidebarCollapse() {
  if (els.sidebarPlaylists) els.sidebarPlaylists.classList.toggle('collapsed', sidebarPlaylistsCollapsed);
}
const libraryViews = createLibraryViews({
  els,
  searchFormEl: $('searchForm'),
  openItem,
  makeMenuButton,
  openContextMenu,
  optimisticPlay,
  serializeQueueItem,
  sampleArtworkRgb,
  setNav,
  setView,
  pushCurrentNav,
  restorePageScroll,
  hasSavedPageScroll,
  syncCurrentHighlight: () => syncCurrentHighlight(currentVideoId),
  updateManageBtn,
  refreshMyPlaylists: refreshMyPlaylistsForPage,
  renderSettingsPage,
  renderStatsPage,
  showToast,
  getCurrentSettings: () => currentSettings,
  nextNavSeq: () => ++navSeq,
  getNavSeq: () => navSeq,
  getCurrentNav: () => currentNav,
  setCurrentNav: (v) => { currentNav = v; },
  getCurrentView: () => currentView,
  getCurrentVideoId: () => currentVideoId,
  setCurrentPageDescription: (v) => { currentPageDescription = v; },
  setCurrentPageOwned: (v) => { currentPageOwned = v; },
  getLibraryItems: () => libraryItems,
  setLibraryItems: (v) => { libraryItems = v; },
  getLocalPlaylists: () => localPlaylists,
  getLastQuery: () => lastQuery,
  setLastQuery: (v) => { lastQuery = v; },
  getCurrentFilter: () => currentFilter,
  setCurrentFilter: (v) => { currentFilter = v; },
  getSavedSearchQuery: () => savedSearchQuery,
  getSavedSearchScroll: () => savedSearchScroll,
  openSettingsPage: () => els.settingsBtn.click(),
  waitForSplash: () => splashDone
});
libraryViews.bindEvents();
const openPage = (...args) => libraryViews.openPage(...args);
const invalidatePageCache = (...args) => {
  // Everything at once means another account.
  if (!args[0]) {
    myPlaylistsAt = 0;
    try { localStorage.removeItem(MY_PLAYLIST_IDS_KEY); } catch { /* only a hint */ }
  }
  return libraryViews.invalidatePageCache(...args);
};
const doSearch = (...args) => libraryViews.doSearch(...args);
const hideSuggestions = () => libraryViews.hideSuggestions();

const queuePanel = createQueuePanel({
  els,
  getPanelType: () => panelType,
  nextPanelSeq: () => ++panelSeq,
  getPanelSeq: () => panelSeq,
  openSidePanelShell,
  closeSidePanel,
  getCurrentVideoId: () => currentVideoId,
  makeRow: libraryViews.makeRow,
  fillSubtitleSegments: libraryViews.fillSubtitleSegments,
  renderSkeletons: libraryViews.renderSkeletons,
  onToggleCurrent: () => playerControls.optimisticToggle()
});
queuePanel.bindEvents();

const playerControls = createPlayerControls({
  els,
  prevBtnEl: els.prevBtn,
  nextBtnEl: els.nextBtn,
  openModal,
  closeModal,
  modalStatus,
  fieldRow,
  actionRow,
  modalButton,
  getCurrentSettings: () => currentSettings,
  mergeSettings,
  getCurrentVideoId: () => currentVideoId,
  getCurrentTitleText: () => currentTitleText,
  getCurrentArtwork: () => currentArtwork,
  getDuration: () => duration,
  getCurrentTimeSec: () => currentTimeSec,
  setCurrentTimeSec: (v) => { currentTimeSec = v; },
  setLastStateAt: (v) => { lastStateAt = v; },
  setMiniSeekPct,
  optimisticPlay,
  cycleRepeatOptimistic,
  showToast,
  getPanelType: () => panelType,
  getQueuePanel: () => queuePanel,
  isPlaying: () => isPlayingState
});
playerControls.bindEvents();

let lastToastId = '';
let pendingToast = null;
let toastTimer = null;
let toastClickAction = null;
let toastIsTrackChange = false;
function showToast(s) {
  if (s.isTrackChange && currentSettings && currentSettings.toastEnabled === false) return;
  els.toastTitle.textContent = s.title || '';
  els.toastArtist.textContent = s.artist || '';
  if (s.artwork) {
    els.toastArt.src = s.artwork;
    els.toastArt.hidden = false;
  } else {
    els.toastArt.removeAttribute('src');
    els.toastArt.hidden = true;
  }
  toastClickAction = typeof s.onClick === 'function' ? s.onClick : null;
  toastIsTrackChange = !!s.isTrackChange;
  els.trackToast.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    els.trackToast.hidden = true;
    toastClickAction = null;
    toastIsTrackChange = false;
  }, s.important ? 10000 : 4500);
}

window.lunar.onState((s) => {
  if (!s) return;
  if (
    pendingOptimisticId &&
    !(s.videoId === pendingOptimisticId && s.loading) &&
    Date.now() - pendingOptimisticAt > 8000
  ) {
    pendingOptimisticId = '';
  }
  const prevVideoIdForState = currentVideoId;
  const staleForPending = !!pendingOptimisticId && s.videoId !== pendingOptimisticId;
  if (s.videoId && !staleForPending) {
    currentVideoId = s.videoId;
    if (s.videoId !== prevVideoIdForState) {
      miniSeekWasPlaying = false;
      miniSeekVideoId = '';
      playerControls.resetSeekDrag();
    }
  }
  if (s.videoId && !staleForPending && s.videoId !== lastToastId) {
    const firstToast = !lastToastId;
    lastToastId = s.videoId;
    // The panels opened below read these: with the last song's name they would
    // look up its lyrics.
    const shownTitle = stateTitleText;
    stateTitleText = currentTitleText = s.title || '';
    currentArtistText = s.artist || '';
    currentDurationSec = s.duration || 0;
    currentTimeSec = s.currentTime || 0;
    lyricsPanel.resetTrack();
    if (playerControls.getABLoop()) playerControls.clearABLoop();
    if (panelType === 'queue') {
      queuePanel.requestScrollToCurrent();
      queuePanel.renderContent();
    } else if (panelType === 'lyrics') {
      lyricsPanel.open(true);
    }
    // On auto-advance the first packet for the new track can still carry
    // the previous track's MediaSession title; toasting that shows the
    // wrong song for 4.5s. Defer until the title actually changes.
    if (!firstToast && s.title && s.title !== shownTitle) showToast({ ...s, isTrackChange: true });
    else if (!firstToast) pendingToast = { id: s.videoId, title: s.title || '', at: Date.now() };
    const wantRate = currentSettings && currentSettings.playbackRate;
    if (wantRate && Math.abs((s.playbackRate || 1) - wantRate) > 0.01 && !s.isAd) {
      playerControls.setSpeedOptimistic(wantRate);
    }
  } else if (pendingToast && s.videoId === pendingToast.id) {
    if (s.title && s.title !== pendingToast.title) {
      pendingToast = null;
      showToast({ ...s, isTrackChange: true });
    } else if (Date.now() - pendingToast.at > 3000) {
      pendingToast = null;
      if (s.title) showToast({ ...s, isTrackChange: true });
    }
  }
  // While the guest is away from the watch page (e.g. library-save
  // toggle), its state packets carry no videoId; ignoring them keeps
  // the player's title/artwork/play state frozen instead of blanking.
  if (!s.videoId && prevVideoIdForState) return;
  playerControls.applySpeedSetting(s.playbackRate);
  if (!staleForPending) {
    currentArtistId = s.artistId || '';
    currentAlbumId = s.albumId || '';
    els.artist.classList.toggle('clickable', !!currentArtistId);
    els.album.classList.toggle('clickable', !!currentAlbumId);
  }
  // While a clicked track is still loading, guest state may briefly keep
  // reporting the previous track; don't let it overwrite the optimistic
  // title/artwork/progress that were shown instantly on click.
  if (!els.nextUp.hidden && nextUpFromId && s.videoId && s.videoId !== nextUpFromId) hideNextUp();
  else if (!els.nextUp.hidden && s.duration && s.currentTime < s.duration - 5) hideNextUp();
  if (s.title && !staleForPending) { setTrackTitle(s.title); setText(els.miniTitle, s.title); stateTitleText = currentTitleText = s.title; }
  if (s.artist && !staleForPending) { setText(els.artist, s.artist); setText(els.miniArtist, s.artist); currentArtistText = s.artist; }
  if (!staleForPending) {
    currentTimeSec = s.currentTime || 0;
    currentDurationSec = s.duration || 0;
    lastStateAt = Date.now();
    currentRate = playerControls.getCurrentPlaybackRate();
    isPlayingState = !s.paused && !s.isAd;
    setText(els.album, s.album || '');
  }

  if (!staleForPending) {
    const art = s.artwork || '';
    const videoChanged = !!(s.videoId && s.videoId !== currentArtVideoId);
    const needsTone = !!(s.videoId && toneAppliedVideoId !== s.videoId);
    if (art && (art !== lastStateArtwork || videoChanged || needsTone)) {
      lastStateArtwork = art;
      currentArtVideoId = s.videoId || '';
      if (!rejectedArtUrls.has(art)) els.miniArt.src = art;
      // Keep the item's own full-frame thumbnail when we have one for
      // this track: the MediaSession artwork is a cropped variant, which
      // made the picture appear cropped when it replaced the preview at
      // playback start (landscape thumbnails on song-kind items too).
      // Without an optimistic thumbnail (auto-advance, restore, API),
      // derive the plain full-frame sddefault for ytimg artwork instead
      // of the cropped signed MediaSession variant.
      const displayArt = (optimisticThumbUrl && optimisticThumbForId === s.videoId)
        ? optimisticThumbUrl
        : (/i\.ytimg\.com\/vi\//.test(art) && s.videoId)
          ? `https://i.ytimg.com/vi/${s.videoId}/sddefault.jpg`
          : hiResThumb(art);
      const artRejected = rejectedArtUrls.has(displayArt);
      if (artRejected) {
        if (videoChanged) toneAppliedVideoId = '';
      } else {
        const alreadyShowing = els.art.src === displayArt;
        currentArtwork = displayArt;
        document.body.classList.add('has-art');
        if (!alreadyShowing) {
          if (document.body.classList.contains('is-mobile')) {
            // Preload & decode offscreen before swapping so mobile expanded player never flashes black.
            const seq = (window.__mobileArtSwapSeq = (window.__mobileArtSwapSeq || 0) + 1);
            const pre = new Image();
            let applied = false;
            const commit = () => {
              if (applied || seq !== window.__mobileArtSwapSeq) return;
              applied = true;
              if (pre.naturalWidth === 120 && pre.naturalHeight === 90) {
                rejectArtwork(displayArt);
                return;
              }
              if (pre.naturalWidth > 0 && pre.naturalHeight > 0) {
                const trim = artTrims.get(displayArt) || null;
                applyArtTrim(els.art, trim);
                applyArtShape(pre.naturalWidth, pre.naturalHeight, trim);
              }
              els.art.src = displayArt;
              if (!reduceMotionSetting && !lowPowerSetting) {
                els.artFrame.classList.remove('mobile-swap');
                void els.artFrame.offsetWidth;
                els.artFrame.classList.add('mobile-swap');
              }
            };
            pre.onload = () => {
              Promise.allSettled([pre.decode(), measureArtTrim(displayArt)]).then(commit);
            };
            pre.onerror = () => {
              if (applied || seq !== window.__mobileArtSwapSeq) return;
              applied = true;
              rejectArtwork(displayArt);
            };
            pre.src = displayArt;
            if (pre.complete && pre.naturalWidth > 0) pre.onload();
          } else {
            els.art.src = displayArt;
            els.artFrame.classList.remove('swap');
            void els.artFrame.offsetWidth; // restart the entrance animation
            els.artFrame.classList.add('swap');
          }
        }
        // The blurred backdrop and accent tint follow the STABLE signed
        // artwork exactly once per track. displayArt can swap variants
        // (optimistic preview -> sddefault) within the same track, and
        // re-tinting from each variant is what made the backdrop shift
        // tone ~1 s into every track.
        if (videoChanged) toneAppliedVideoId = '';
        const toneArt = (/i\.ytimg\.com\/vi\//.test(art) && s.videoId) ? art : displayArt;
        if (s.videoId && toneAppliedVideoId !== s.videoId) {
          toneAppliedVideoId = s.videoId;
          applyAccentFromArtwork(toneArt, s.videoId || currentArtVideoId);
          setBlurArtwork(toneArt);
        }
      }
    } else if (!art && s.videoId && s.videoId !== prevVideoIdForState && optimisticThumbForId !== s.videoId) {
      // Keep the previous artwork during transient empty-art packets for
      // the same track (e.g. while the guest reloads); only clear it
      // when the track actually changed without artwork.
      currentArtVideoId = s.videoId;
      lastStateArtwork = '';
      currentArtwork = '';
      toneAppliedVideoId = '';
      els.miniArt.removeAttribute('src');
      els.art.removeAttribute('src');
      clearBlurArtwork();
    }
  }

  const playing = !s.paused && !s.isAd;
  const backendLoading = !!s.loading && !s.error;
  if (pendingOptimisticId && s.videoId === pendingOptimisticId && !backendLoading) {
    if (!s.error) currentTrackKind = pendingOptimisticKind || currentTrackKind;
    pendingOptimisticId = '';
  }
  const isLoading = !playing && !s.error && (backendLoading || staleForPending);
  const playingForUi = playing || isLoading;
  document.body.classList.toggle('playing', playingForUi);
  viz.setPlaying(isPlayingState);
  if (nowBars) nowBars.refresh();
  currentPlaybackHasError = !!s.error;
  setText(els.status, s.error
    ? `エラー: ${s.error}`
    : (s.isAd ? '広告を再生中' : (playing ? '再生中' : (s.waitingForNetwork ? '電波を待っています' : isLoading ? '読み込み中' : '一時停止中'))));
  els.shuffleBtn.classList.toggle('active', !!s.shuffleActive);
  setRepeatMode(els.repeatBtn, s.repeatLabel);
  els.barShuffle.classList.toggle('active', !!s.shuffleActive);
  setRepeatMode(els.barRepeat, s.repeatLabel);
  els.likeBtn.classList.toggle('active', !!s.liked);
  els.barLike.classList.toggle('active', !!s.liked);

  if (!staleForPending) {
    duration = s.duration || 0;
    const durText = fmt(duration);
    if (els.durTime.textContent !== durText) els.durTime.textContent = durText;
    const pct = duration > 0 ? (s.currentTime / duration) * 100 : 0;
    const expanded = document.body.classList.contains('expanded');
    if (expanded && isMobileUi() && isPlayingState && viz.isRunning()) {
      lastProgressAt = 0; // The next visualizer frame shows it.
    } else if (expanded) {
      const t = fmt(s.currentTime);
      if (t !== lastCurTimeText) {
        lastCurTimeText = t;
        els.curTime.textContent = t;
      }
      if (!playerControls.isSeeking()) {
        els.seek.value = String(Math.round(pct * 10));
        playerControls.updateSeekFill(pct);
      }
    } else {
      setMiniSeekPct(pct);
    }
    const vid = s.videoId || '';
    if (vid !== lastHighlightedVid) syncCurrentHighlight(vid);
  }
  if (panelType === 'lyrics') lyricsPanel.updateActive(false);
  const volStr = String(Math.round((s.volume ?? 0.8) * 100));
  if (document.activeElement !== els.volume && els.volume.value !== volStr) els.volume.value = volStr;
  if (document.activeElement !== els.barVolume && els.barVolume.value !== volStr) els.barVolume.value = volStr;
  document.querySelectorAll('.volume').forEach((el) => el.classList.toggle('muted', !!s.muted));
});
// Smooth progress between state polls (main polls every 500ms while playing):
// interpolate from the last received position instead of stepping.
function estimatedPositionSec() {
  if (!isPlayingState) return currentTimeSec || 0;
  const est = currentTimeSec + ((Date.now() - lastStateAt) / 1000) * currentRate;
  return duration ? Math.min(duration, est) : est;
}
function seekBy(deltaSec) {
  const rawNext = estimatedPositionSec() + deltaSec;
  const nextPos = Math.max(0, duration ? Math.min(duration, rawNext) : rawNext);
  currentTimeSec = nextPos;
  lastStateAt = Date.now();
  const t = fmt(nextPos);
  if (t !== lastCurTimeText) {
    lastCurTimeText = t;
    els.curTime.textContent = t;
  }
  if (duration > 0) {
    const pct = (nextPos / duration) * 100;
    els.seek.value = String(Math.round(pct * 10));
    playerControls.updateSeekFill(pct);
    setMiniSeekPct(pct);
  }
  playerControls.checkABLoopOnSeek(nextPos);
  window.lunar.seek(nextPos);
}
let progressTickCount = 0;
function showProgress(now = performance.now()) {
  if (document.hidden || !isPlayingState || !duration || playerControls.isSeeking()) return;
  lastProgressAt = now;
  progressTickCount = (progressTickCount + 1) & 3;
  if (lowPowerSetting && progressTickCount !== 0) return;
  const est = estimatedPositionSec();
  let pct = (est / duration) * 100;
  // The fill moves with the thumb, which has 1000 steps, and is left alone in between.
  if (isMobileUi() && document.body.classList.contains('expanded')) pct = Math.round(pct * 10) / 10;
  if (document.body.classList.contains('expanded')) {
    const t = fmt(est);
    if (t !== lastCurTimeText) {
      lastCurTimeText = t;
      els.curTime.textContent = t;
    }
    const step = String(Math.round(pct * 10));
    if (els.seek.value !== step) els.seek.value = step;
    playerControls.updateSeekFill(pct);
  } else {
    setMiniSeekPct(pct);
  }
  if (panelType === 'lyrics') lyricsPanel.updateActive(false, est);
}
setInterval(() => {
  // A phone redraws the whole screen for every frame, so while the visualizer runs
  // its frames carry the progress along instead of the two taking turns.
  if (isMobileUi() && viz.isRunning() && performance.now() - lastProgressAt < PROGRESS_EVERY_MS * 2) return;
  showProgress();
}, PROGRESS_EVERY_MS);
function applyAllSettings(st) {
  if (!st) return;
  mergeSettings(st);
  // Mirrors for pre-JS startup decisions (splash reveal + reduce-motion
  // guard in the index.html inline script).
  try { localStorage.setItem('lunar-splash', st.showSplash === true ? '1' : '0'); } catch {}
  try { localStorage.setItem('lunar-reduce-motion', st.reduceMotion === true ? '1' : '0'); } catch {}
  if (st.accentColor) applyManualAccent(st.accentColor);
  if (st.lyricsFontSize) applyLyricsSize(st.lyricsFontSize);
  applyTheme(st.theme);
  applyReduceMotion(st.reduceMotion === true);
  applyBlur(st.blurStrength, st.blurOpacity);
  applyHighRefreshRate(st.highRefreshRate === true);
  applyLowPowerMode(st.lowPowerMode === true);
  applyVisualizer(st.visualizer !== false);
  applyVizIntensity(st.vizIntensity);
  applyVizBars(st.vizBarWidth, st.vizBarHeight, st.vizBarCount);
  applyVizParams(st);
  applyUnofficialNote(st.showUnofficialNote !== false);
  applyAmbientClock(st.showAmbientClock !== false);
  applyKeyBindings(st.keyBindings);
  playerControls.applyPitchSettings(st);
  playerControls.applySpeedSetting(st.playbackRate);
  applyMoonPhase(st.showMoonPhase === true);
  applyExpandPlayerActions(st.expandPlayerActions === true);
  applyWindowOpacity(st.windowOpacity ?? 1);
  sidebarPlaylistsCollapsed = st.sidebarPlaylistsCollapsed === true;
  applySidebarCollapse();
}
window.lunar.onSponsorBlockSkipped((info) => {
  if (!info || !info.category) return;
  const labels = {
    music_offtopic: '非音楽パート',
    sponsor: 'スポンサー区間',
    intro: 'イントロ',
    outro: 'アウトロ',
    selfpromo: '自己宣伝',
    interaction: '登録・高評価の依頼'
  };
  playerControls.setDownloadStatus(`${labels[info.category] || info.category}をスキップしました`, { autoClear: true });
});

function loadSidebarPlaylists() {
  window.lunar.getLibrary().then((res) => {
    if (!res || !res.ok || !res.page) return;
    const items = (res.page.sections || []).flatMap((s) => s.items || [])
      .filter((i) => i.kind === 'playlist');
    const seenIds = new Set(items.map((i) => barePlId(i.id)));
    for (const lp of localPlaylists) {
      if (!seenIds.has(barePlId(lp.id))) items.push({ kind: 'playlist', id: lp.id, title: lp.title, thumbnail: lp.thumbnail || '' });
    }
    if (!items.length) {
      els.sidebarPlaylistItems.textContent = '';
      els.sidebarPlaylists.hidden = true;
      return;
    }
    els.sidebarPlaylistItems.textContent = '';
    items.slice(0, 16).forEach((item) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'sidebar-playlist-item';
      if (item.thumbnail) {
        const img = document.createElement('img');
        img.alt = '';
        img.src = item.thumbnail;
        b.appendChild(img);
      } else {
        const ph = document.createElement('span');
        ph.className = 'pl-ph';
        ph.textContent = '♪';
        b.appendChild(ph);
      }
      const name = document.createElement('span');
      name.className = 'pl-name';
      name.textContent = item.title;
      b.appendChild(name);
      b.title = item.title;
      b.addEventListener('click', () => openItem(item));
      els.sidebarPlaylistItems.appendChild(b);
    });
    els.sidebarPlaylists.hidden = false;
  }).catch(() => {});
}
/* Startup splash: opt-in via Settings → 一般 →「スプラッシュアニメーションを表示」
   (default off). The inline script reveals the element from the very first
   paint using a localStorage mirror of the setting, so (when enabled) it
   plays over the window as soon as it appears. Once real settings arrive,
   decideSplash() enforces them: keeps a revealed splash running for the
   remainder of its duration, reveals it if the mirror missed, or removes a
   stale one. When skipped, splashDone resolves immediately so startup data
   loading is not delayed. */
const SPLASH_DURATION_MS = 1550;
const splashEl = document.getElementById('splash');
let splashHidden = false;
let splashDecided = false;
let resolveSplashDone = () => {};
const splashDone = new Promise((resolve) => { resolveSplashDone = resolve; });
function hideSplash() {
  if (splashHidden || !splashEl) {
    document.body.classList.remove('splash-active');
    resolveSplashDone();
    return;
  }
  splashHidden = true;
  document.body.classList.remove('splash-active');
  if (splashEl.hidden || reduceMotionSetting || lowPowerSetting) {
    // Never shown or motion disabled: no need to wait for a fade.
    splashEl.remove();
    resolveSplashDone();
    return;
  }
  splashEl.classList.add('done');
  setTimeout(() => {
    splashEl.remove();
    resolveSplashDone();
  }, 750);
}
function decideSplash(st) {
  if (splashDecided) return;
  splashDecided = true;
  if (!splashEl || splashHidden) {
    resolveSplashDone();
    return;
  }
  const revealed = !splashEl.hidden;
  // Settings are authoritative once loaded; the localStorage mirror only
  // decides whether the splash is up from the very first paint.
  if (!st || st.showSplash !== true) {
    document.body.classList.remove('splash-active');
    if (revealed) {
      splashHidden = true;
      splashEl.classList.add('done');
      setTimeout(() => splashEl.remove(), 250);
    }
    resolveSplashDone();
    return;
  }
  if (!revealed) {
    splashEl.hidden = false;
    document.body.classList.add('splash-active');
    window.__SPLASH_AT = performance.now();
  }
  const elapsed = performance.now() - (window.__SPLASH_AT || performance.now());
  // Full choreography lands at ~1.5s; click or any key skips.
  setTimeout(hideSplash, Math.max(400, SPLASH_DURATION_MS - elapsed));
  splashEl.addEventListener('click', hideSplash);
  window.addEventListener('keydown', hideSplash, { once: true });
}
/* Safety net: never let a stuck settings call hold startup data back. */
setTimeout(() => decideSplash(null), 3000);

splashDone.then(() => {
  if (document.body.classList.contains('is-mobile')) {
    return;
  }
  setTimeout(() => {
    loadSidebarPlaylists();
    refreshMyPlaylists();
    updateLunarPhase({
      labelEl: document.getElementById('lunarPhaseLabel'),
      stopA: document.getElementById('phaseStopA'),
      stopB: document.getElementById('phaseStopB')
    });
  }, 0);
});
if (typeof window.lunar.onAuthReady === 'function') {
  window.lunar.onAuthReady(() => {
    splashDone.then(() => {
      if (document.body.classList.contains('is-mobile')) {
        if (currentView === 'page' && currentNav && currentNav.kind === 'settings') {
          setTimeout(() => {
            if (currentView === 'page' && currentNav && currentNav.kind === 'settings') {
              renderSettingsPage();
            }
          }, 0);
        }
        return;
      }
      setTimeout(() => {
        loadSidebarPlaylists();
        refreshMyPlaylists();
        // The auto-sync watcher applies login cookies while the settings
        // page may be open; refresh it so the auth section updates.
        if (currentView === 'page' && currentNav && currentNav.kind === 'settings') {
          renderSettingsPage();
        }
      }, 0);
    });
  });
}
document.getElementById('sidebarPlaylistsToggle')?.addEventListener('click', (e) => {
  if (e.target.closest('#sidebarNewPlaylistBtn')) return;
  sidebarPlaylistsCollapsed = !sidebarPlaylistsCollapsed;
  applySidebarCollapse();
  window.lunar.setSettings({ sidebarPlaylistsCollapsed }).then((st) => {
    mergeSettings(st);
  }).catch(() => {});
});

/* ---------------- controls ---------------- */
const windowChrome = createWindowChromeController({
  miniModeBtn: els.miniModeBtn,
  miniPinBtn: els.miniPinBtn,
  miniMain: els.miniMain,
  miniPlayer: els.miniPlayer,
  goPlayer,
  onSettingsMerged: (patch) => mergeSettings(patch),
});
windowChrome.bind();

/* Bottom-bar seek: click or drag on the thin progress bar seeks the track
   in place. Events are stopped so the bar never triggers the bar's
   open-expanded-player click, which is what previously happened (the bar
   was display-only and clicks bubbled to the mini player). */
function miniSeekPctFromEvent(e) {
  const rect = els.barSeek.getBoundingClientRect();
  if (rect.width <= 0) return 0;
  return Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
}
if (els.barSeek) {
  els.barSeek.addEventListener('pointerdown', (e) => {
    e.stopPropagation();
    if (e.button !== undefined && e.button !== 0) return;
    if (!(duration > 0)) return;
    miniSeeking = true;
    miniSeekVideoId = currentVideoId || '';
    // Pause while scrubbing; resume on release if it was playing.
    miniSeekWasPlaying = isPlayingState;
    if (miniSeekWasPlaying) window.lunar.setPaused(true);
    try { els.barSeek.setPointerCapture(e.pointerId); } catch { /* not critical */ }
    const pct = miniSeekPctFromEvent(e);
    lastMiniSeekPct = Math.round(pct * 1000) / 10;
    els.miniSeekFill.style.transform = `translateX(${(lastMiniSeekPct - 100).toFixed(1)}%)`;
  });
  const updateBarSeekTip = (e) => {
    if (isMobileDevice() || !els.barSeekTip || !(duration > 0)) {
      if (els.barSeekTip) els.barSeekTip.hidden = true;
      return;
    }
    const frac = miniSeekPctFromEvent(e);
    els.barSeekTip.textContent = fmt(frac * duration);
    const pct = Math.min(97, Math.max(3, frac * 100));
    els.barSeekTip.style.left = `${pct.toFixed(1)}%`;
    els.barSeekTip.hidden = false;
  };
  els.barSeek.addEventListener('pointermove', (e) => {
    updateBarSeekTip(e);
    if (!miniSeeking) return;
    e.stopPropagation();
    const pct = miniSeekPctFromEvent(e);
    lastMiniSeekPct = Math.round(pct * 1000) / 10;
    els.miniSeekFill.style.transform = `translateX(${(lastMiniSeekPct - 100).toFixed(1)}%)`;
  });
  els.barSeek.addEventListener('pointerleave', () => {
    if (!miniSeeking && els.barSeekTip) els.barSeekTip.hidden = true;
  });
  const endMiniSeek = (e) => {
    if (!miniSeeking) return;
    e.stopPropagation();
    if (els.barSeekTip) els.barSeekTip.hidden = true;
    const shouldResume = miniSeekWasPlaying && (!miniSeekVideoId || miniSeekVideoId === currentVideoId);
    miniSeeking = false;
    miniSeekWasPlaying = false;
    miniSeekVideoId = '';
    if (!(duration > 0)) {
      if (shouldResume) window.lunar.setPaused(false);
      return;
    }
    const frac = miniSeekPctFromEvent(e);
    const pct = Math.round(frac * 1000) / 10;
    const target = frac * duration;
    lastMiniSeekPct = pct;
    els.miniSeekFill.style.transform = `translateX(${(pct - 100).toFixed(1)}%)`;
    playerControls.checkABLoopOnSeek(target);
    currentTimeSec = target;
    lastStateAt = Date.now();
    Promise.resolve(window.lunar.seek(target))
      .catch(() => {})
      .finally(() => { if (shouldResume) window.lunar.setPaused(false); });
  };
  const abortMiniSeek = (e) => {
    if (!miniSeeking) return;
    if (els.barSeekTip) els.barSeekTip.hidden = true;
    if (e && e.stopPropagation) e.stopPropagation();
    const shouldResume = miniSeekWasPlaying && (!miniSeekVideoId || miniSeekVideoId === currentVideoId);
    miniSeeking = false;
    miniSeekWasPlaying = false;
    miniSeekVideoId = '';
    const pct = duration > 0 ? Math.min(100, (currentTimeSec / duration) * 100) : 0;
    setMiniSeekPct(pct);
    if (shouldResume) window.lunar.setPaused(false);
  };
  els.barSeek.addEventListener('pointerup', endMiniSeek);
  els.barSeek.addEventListener('pointercancel', abortMiniSeek);
  els.barSeek.addEventListener('lostpointercapture', abortMiniSeek);
  els.barSeek.addEventListener('click', (e) => e.stopPropagation());
}
els.playerClose.addEventListener('click', () => closeExpanded());
els.trackToast.addEventListener('click', () => {
  if (toastTimer) {
    clearTimeout(toastTimer);
    toastTimer = 0;
  }
  els.trackToast.hidden = true;
  const openTrack = toastIsTrackChange;
  toastIsTrackChange = false;
  if (toastClickAction) {
    const action = toastClickAction;
    toastClickAction = null;
    action();
    return;
  }
  if (openTrack && !document.body.classList.contains('expanded')) openExpanded();
});
els.winMin.addEventListener('click', () => window.lunar.minimize());
els.winMax.addEventListener('click', () => window.lunar.toggleMaximize());
els.winClose.addEventListener('click', () => window.lunar.close());
document.getElementById('toolbar').addEventListener('dblclick', (e) => {
  if (isMobileDevice()) return;
  if (e.target.closest('button, input, .search-suggest')) return;
  window.lunar.toggleMaximize();
});
window.addEventListener('mousedown', (e) => {
  if (e.button === 3) { e.preventDefault(); backView(); }
  else if (e.button === 4) { e.preventDefault(); forwardView(); }
}, true);
window.addEventListener('pointerup', (e) => {
  const el = e.target && e.target.closest ? e.target.closest('button, [role="button"], input[type="range"]') : null;
  if (el && typeof el.blur === 'function') {
    setTimeout(() => { if (document.activeElement === el) el.blur(); }, 0);
  }
}, true);
window.addEventListener('keydown', (e) => {
  if (capturingKeyAction) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    els.searchInput.focus();
    els.searchInput.select();
    return;
  }
  if (e.key === 'Escape') {
    if (els.modalOverlay && !els.modalOverlay.hidden) { closeModal(); return; }
    if (els.contextMenu && !els.contextMenu.hidden) { hideContextMenu(); return; }
    if (els.playerMoreMenu && !els.playerMoreMenu.hidden) { playerControls.togglePlayerMoreMenu(false); return; }
    if (!els.searchSuggest.hidden) { hideSuggestions(); return; }
    if (document.activeElement === els.searchInput) { els.searchInput.blur(); return; }
    if (panelType && !sidePanelPinned) { closeSidePanel(); return; }
    if (document.body.classList.contains('theater')) { toggleTheater(false); return; }
    if (document.body.classList.contains('expanded')) closeExpanded();
    return;
  }
  if (els.modalOverlay && !els.modalOverlay.hidden) {
    // The shortcuts list key toggles the shortcuts modal; every other key
    // keeps being ignored while a modal is open.
    const openDesc = keyDescriptor(e);
    if (!e.repeat && shortcutsModalOpen && openDesc && bindingFor('shortcuts').includes(openDesc)) {
      e.preventDefault();
      closeModal();
    }
    return;
  }
  const t = e.target;
  if (isTextEntryTarget(t)) return;
  if (t && (t.tagName || '').toLowerCase() === 'input' && (t.type || '').toLowerCase() === 'range'
      && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    return;
  }
  if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); backView(); return; }
  if (e.altKey && e.key === 'ArrowRight') { e.preventDefault(); forwardView(); return; }
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const desc = keyDescriptor(e);
  if (!desc) return;
  const action = KEY_ACTIONS.find((a) => bindingFor(a.id).includes(desc));
  if (!action) return;
  // Ignore auto-repeat while a key is held down, except for the seek keys
  // where holding is a deliberate scrub gesture.
  if (e.repeat && action.id !== 'seekBack' && action.id !== 'seekForward' && action.id !== 'volumeUp' && action.id !== 'volumeDown') return;
  e.preventDefault();
  e.stopPropagation();
  switch (action.id) {
    case 'toggle':
      playerControls.optimisticToggle();
      break;
    case 'seekBack': {
      const nextPos = Math.max(0, estimatedPositionSec() - 5);
      currentTimeSec = nextPos;
      lastStateAt = Date.now();
      window.lunar.seek(nextPos);
      break;
    }
    case 'seekForward': {
      const rawNext = estimatedPositionSec() + 5;
      const nextPos = duration ? Math.min(duration, rawNext) : rawNext;
      currentTimeSec = nextPos;
      lastStateAt = Date.now();
      playerControls.checkABLoopOnSeek(nextPos);
      window.lunar.seek(nextPos);
      break;
    }
    case 'volumeUp': {
      const nextVol = Math.min(100, Number(els.volume.value || 0) + 5);
      els.volume.value = String(nextVol);
      els.barVolume.value = String(nextVol);
      window.lunar.volume(nextVol / 100);
      break;
    }
    case 'volumeDown': {
      const nextVol = Math.max(0, Number(els.volume.value || 0) - 5);
      els.volume.value = String(nextVol);
      els.barVolume.value = String(nextVol);
      window.lunar.volume(nextVol / 100);
      break;
    }
    case 'mute': window.lunar.mute(); break;
    case 'next': playerControls.playNextAction(); break;
    case 'prev': playerControls.prevAction(); break;
    case 'queue': queuePanel.open(); break;
    case 'lyrics': lyricsPanel.open(); break;
    case 'expanded': toggleExpanded(); break;
    case 'theater': toggleTheater(); break;
    case 'abLoop': playerControls.onABLoopClicked(); break;
    case 'share': playerControls.shareCurrentLink(); break;
    case 'search': els.searchInput.focus(); els.searchInput.select(); break;
    case 'shortcuts': openShortcutsModal(); break;
  }
}, true);
els.artist.addEventListener('click', async () => {
  if (currentArtistId) {
    openItem({ kind: 'artist', id: currentArtistId });
    return;
  }
  const name = els.artist.textContent.trim();
  if (!name) return;
  const seq = navSeq;
  const res = await window.lunar.searchAll(name, 'artist').catch(() => null);
  if (seq !== navSeq) return;
  const found = res?.data?.groups?.artists?.[0];
  if (found) openItem(found);
});
els.album.addEventListener('click', () => {
  if (currentAlbumId) openItem({ kind: 'album', id: currentAlbumId });
});
els.playerAddBtn.addEventListener('click', () => {
  if (!currentVideoId) return;
  openPlaylistPicker({
    kind: currentTrackKind || 'song',
    id: currentVideoId,
    title: currentTitleText,
    subtitle: currentArtistText,
    thumbnail: els.art && els.art.src ? els.art.src : ''
  });
});
let nextUpFromId = '';
let nextUpHideTimer = null;
function hideNextUp() {
  if (!els.nextUp || els.nextUp.hidden) return;
  els.nextUp.classList.remove('show');
  if (nextUpHideTimer) clearTimeout(nextUpHideTimer);
  nextUpHideTimer = setTimeout(() => { nextUpHideTimer = null; els.nextUp.hidden = true; }, 520);
}
window.lunar.onNextUp((info) => {
  if (!info || !els.nextUp) return;
  if (currentSettings && currentSettings.notifyNextUp === false) return;
  if (nextUpHideTimer) { clearTimeout(nextUpHideTimer); nextUpHideTimer = null; }
  nextUpFromId = currentVideoId || '';
  els.nextUpThumb.src = info.artwork || '';
  els.nextUpTitle.textContent = info.title || '';
  els.nextUpArtist.textContent = info.artist || '';
  els.nextUp.hidden = false;
  requestAnimationFrame(() => els.nextUp.classList.add('show'));
});
if (window.lunar.onQueueUpdated) {
  window.lunar.onQueueUpdated(() => {
    if (panelType === 'queue') queuePanel.renderContent();
  });
}
els.barQueue.addEventListener('click', () => els.queueBtn.click());
els.barLyrics.addEventListener('click', () => els.lyricsBtn.click());
els.searchNavBtn.addEventListener('click', () => {
  const isMobile = document.body.classList.contains('is-mobile');
  if (isMobile) {
    if (currentView !== 'search') {
      pushCurrentNav();
      currentNav = { type: 'search', query: lastQuery || '', filter: currentFilter };
      setView('search');
      if (lastQuery) {
        doSearch(lastQuery, currentFilter);
      } else {
        if (els.searchTitle) els.searchTitle.textContent = '検索';
        if (els.searchStatus && !els.searchList.children.length) {
          els.searchStatus.textContent = '曲名・アーティスト・アルバムを検索できます';
        }
      }
    }
    els.searchInput.focus();
    return;
  }
  if (lastQuery && currentView !== 'search') {
    pushCurrentNav();
    currentNav = { type: 'search', query: lastQuery, filter: currentFilter };
    setView('search');
    doSearch(lastQuery, currentFilter);
  }
  els.searchInput.focus();
});
els.homeBtn.addEventListener('click', () => openPage(greeting(), () => window.lunar.getHome(), { kind: 'home' }));
els.libraryBtn.addEventListener('click', () => openPage('ライブラリ', () => window.lunar.getLibrary(), { kind: 'library' }));
els.historyBtn.addEventListener('click', () => openPage('履歴', () => window.lunar.getHistory(), { kind: 'history' }));
els.statsBtn.addEventListener('click', () => openPage('統計', () => fetchStatsPage(currentStatsRange), { kind: 'stats', cacheKey: `stats:${currentStatsRange}` }));
const fetchSettingsPage = async () => {
  const st = await window.lunar.getSettings().catch(() => null);
  mergeSettings(st);
  return { ok: true, page: { title: '設定', subtitle: '', thumbnail: '', kind: 'settings', sections: [] } };
};
els.settingsBtn.addEventListener('click', () => openPage('設定', fetchSettingsPage, { kind: 'settings' }));
els.queueBtn.addEventListener('click', () => queuePanel.open());
els.theaterBtn.addEventListener('click', () => toggleTheater());
els.lyricsBtn.addEventListener('click', () => lyricsPanel.open());
els.sidePanelClose.addEventListener('click', closeSidePanel);
if (els.sidePanelPin) {
  els.sidePanelPin.addEventListener('click', () => setSidePanelPinned(!sidePanelPinned));
}
if (els.sidePanelTabQueue) {
  els.sidePanelTabQueue.addEventListener('click', () => { if (panelType !== 'queue') queuePanel.open(); });
}
if (els.sidePanelTabLyrics) {
  els.sidePanelTabLyrics.addEventListener('click', () => { if (panelType !== 'lyrics') lyricsPanel.open(true); });
}
els.sidePanelBody.addEventListener('wheel', () => lyricsPanel.markManualScroll(), { passive: true });
els.sidePanelBody.addEventListener('touchmove', () => lyricsPanel.markManualScroll(), { passive: true });
installMobileGestures({
  openExpanded,
  closeExpanded,
  closeSidePanel,
  nextTrack: () => { if (els.nextBtn) els.nextBtn.click(); },
  prevTrack: () => { if (els.prevBtn) els.prevBtn.click(); },
  seekBy,
});
installRowSwipe({
  containers: [els.pageSections, els.searchList],
  getItem: libraryViews.getRowItem,
  playNext: (item) => contextMenu.playNext(item).catch(() => {}),
  enqueue: (item) => contextMenu.enqueue(item).catch(() => {}),
});
if (document.body.classList.contains('is-mobile')) {
  const pullable = {
    home: () => window.lunar.getHome(),
    library: () => window.lunar.getLibrary(true)
  };
  installPullRefresh({
    page: els.pageView,
    container: els.pageSections,
    canPull: () => currentView === 'page' && !!currentNav && currentNav.kind in pullable,
    refresh: async () => {
      const res = await libraryViews.refreshPage(currentNav.kind, pullable[currentNav.kind]);
      if (res && !res.ok) showToast({ title: '更新できませんでした', artist: res.error || '' });
    }
  });
}
window.__llmAndroidBack = () => {
  if (els.modalOverlay && !els.modalOverlay.hidden) { closeModal(); return true; }
  if (els.contextMenu && !els.contextMenu.hidden) { hideContextMenu(); return true; }
  if (els.playerMoreMenu && !els.playerMoreMenu.hidden) { playerControls.togglePlayerMoreMenu(false); return true; }
  if (els.searchSuggest && !els.searchSuggest.hidden) { hideSuggestions(); return true; }
  if (document.activeElement === els.searchInput) { els.searchInput.blur(); return true; }
  if (panelType && !sidePanelPinned) { closeSidePanel(); return true; }
  if (document.body.classList.contains('expanded')) { closeExpanded(); return true; }
  if (els.navBack && !els.navBack.disabled) { backView(); return true; }
  return false;
};
refreshShortcutTooltips();

/* Optional deep link for testing: ?view=home|library. Default: home. */
const startView = new URLSearchParams(location.search).get('view');
if (startView === 'library') {
  openPage('ライブラリ', () => window.lunar.getLibrary(), { kind: 'library', push: false });
} else if (startView === 'stats') {
  openPage('統計', () => fetchStatsPage(currentStatsRange), { kind: 'stats', cacheKey: `stats:${currentStatsRange}`, push: false });
} else if (startView === 'settings') {
  openPage('設定', fetchSettingsPage, { kind: 'settings', push: false });
} else if (startView === 'queue') {
  openPage(greeting(), () => window.lunar.getHome(), { kind: 'home', push: false });
  setTimeout(() => els.barQueue.click(), 1200);
} else if (startView === 'player') {
  openExpanded();
} else {
  openPage(greeting(), () => window.lunar.getHome(), { kind: 'home', push: false });
}

let __windowShownOnce = false;
let __settingsReady = false;
let __loadReady = document.readyState === 'complete';
function tryRevealWindow() {
  if (__windowShownOnce || !__settingsReady || !__loadReady) return;
  __windowShownOnce = true;
  requestAnimationFrame(() => {
    traceMark('first paint gate +' + bootMs() + 'ms');
    if (window.lunar && typeof window.lunar.showWindow === 'function') {
      window.lunar.showWindow().catch(() => {});
    }
  });
}
if (!__loadReady) {
  window.addEventListener('load', () => {
    __loadReady = true;
    tryRevealWindow();
  }, { once: true });
  setTimeout(() => {
    __loadReady = true;
    tryRevealWindow();
  }, 300);
}

window.lunar.getSettings().then((st) => {
  applyAllSettings(st);
  decideSplash(st);
  traceMark('settings applied +' + bootMs() + 'ms');
  if (!startView && st && st.startView === 'player' && currentView === 'page' && currentNav && currentNav.kind === 'home') {
    openExpanded();
  }
  if (st && typeof st.miniAlwaysOnTop === 'boolean') {
    windowChrome.applyPinUi(st.miniAlwaysOnTop);
  }
}).catch(() => { decideSplash(null); }).finally(() => {
  __settingsReady = true;
  tryRevealWindow();
});

/* Small handle for automated UI simulation/verification. */
window.lunarDebug = {
  getView: () => currentView,
  getNav: () => ({ ...currentNav }),
  getStack: () => viewStack.map((e) => `${e.type}:${e.kind || e.query || ''}`),
  getPanel: () => panelType,
  getSuggestHidden: () => els.searchSuggest.hidden
};
