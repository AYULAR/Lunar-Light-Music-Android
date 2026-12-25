import { VIZ_PRESETS } from './visualizer.js';
import { createGlassSelect, closeActiveGlassSelect } from './custom-select.js';

let activeUpdaterHandlers = null;

/**
 * Updates the updater section inside an already-rendered Settings page in place
 * so scroll position, focused inputs, and open dropdowns are preserved.
 */
export function updateSettingsUpdaterUI(updState) {
  const statusEl = document.getElementById('upd-status-val');
  const verEl = document.getElementById('upd-ver-val');
  const actionsEl = document.getElementById('upd-actions');
  if (!statusEl || !actionsEl) return false;
  const upd = updState || {};
  if (verEl) verEl.textContent = upd.currentVersion ? `v${upd.currentVersion}` : '—';
  if (upd.status === 'checking') statusEl.textContent = '確認中...';
  else if (upd.status === 'available') statusEl.textContent = `v${upd.availableVersion} が利用可能`;
  else if (upd.status === 'downloading') statusEl.textContent = `ダウンロード中 (${upd.progress || 0}%)`;
  else if (upd.status === 'downloaded') statusEl.textContent = `v${upd.availableVersion || ''} 準備完了`;
  else if (upd.status === 'not-available') statusEl.textContent = '最新です';
  else if (upd.status === 'error') statusEl.textContent = `エラー${upd.message ? `: ${upd.message}` : ''}`;
  else statusEl.textContent = '未確認';

  const handlers = activeUpdaterHandlers || {};
  actionsEl.textContent = '';
  const checkBtn = document.createElement('button');
  checkBtn.type = 'button';
  checkBtn.id = 'upd-check-btn';
  checkBtn.className = 'chip';
  checkBtn.textContent = '今すぐ確認';
  checkBtn.disabled = upd.status === 'checking' || upd.status === 'downloading';
  checkBtn.addEventListener('click', () => {
    if (typeof handlers.checkForUpdates === 'function') handlers.checkForUpdates().catch(() => {});
  });
  actionsEl.appendChild(checkBtn);

  if (upd.status === 'available' && upd.canInstall && typeof handlers.downloadUpdate === 'function') {
    const dlUpdBtn = document.createElement('button');
    dlUpdBtn.type = 'button';
    dlUpdBtn.id = 'upd-dl-btn';
    dlUpdBtn.className = 'chip active';
    dlUpdBtn.textContent = '更新をダウンロード';
    dlUpdBtn.addEventListener('click', () => { handlers.downloadUpdate().catch(() => {}); });
    actionsEl.appendChild(dlUpdBtn);
  } else if (upd.status === 'downloaded' && typeof handlers.installUpdate === 'function') {
    const instBtn = document.createElement('button');
    instBtn.type = 'button';
    instBtn.className = 'chip active';
    instBtn.textContent = '再起動してインストール';
    instBtn.addEventListener('click', () => { handlers.installUpdate().catch(() => {}); });
    actionsEl.appendChild(instBtn);
  }

  if ((upd.fallbackToManual || (upd.status === 'available' && !upd.canInstall) || upd.status === 'error')
      && typeof handlers.openReleasePage === 'function') {
    const relBtn = document.createElement('button');
    relBtn.type = 'button';
    relBtn.className = 'chip';
    relBtn.textContent = 'GitHub Releases を開く';
    relBtn.addEventListener('click', () => { handlers.openReleasePage().catch(() => {}); });
    actionsEl.appendChild(relBtn);
  }
  return true;
}

export function renderSettingsPage(deps, preservedOpenGroups = null) {
  const {
    container,
    getCurrentSettings,
    getCurrentArtwork,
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
    resetVizAutosens,
    applyUnofficialNote,
    applyAmbientClock,
    applyMoonPhase,
    applyExpandPlayerActions,
    applyWindowOpacity,
    applyLyricsSize,
    applyManualAccent,
    applyAccentFromArtwork,
    openShortcutsModal,
    setSpeed,
    pickDownloadDir,
    getUpdateState,
    checkForUpdates,
    downloadUpdate,
    installUpdate,
    openReleasePage,
    lastfmStartAuth,
    lastfmCompleteAuth,
    lastfmDisconnect,
    lastfmGetStatus,
    invalidatePageCache
  } = deps;

  const curSettings = getCurrentSettings();
  const st = curSettings || { eqEnabled: false, eqGains: [0, 0, 0, 0, 0], preampDb: 0, limiter: true, fadeInSec: 0 };
  closeActiveGlassSelect();
  container.textContent = '';

  const isMobile = document.body.classList.contains('is-mobile');
  const openGroups = preservedOpenGroups ? new Set(preservedOpenGroups) : new Set();
  const rerender = () => renderSettingsPage(deps, openGroups);

  const group = (title) => {
    const g = document.createElement('div');
    g.className = 'settings-group';
    const h = document.createElement('h3');
    h.className = 'section-title';
    h.textContent = title;
    if (isMobile) {
      const startOpen = openGroups.has(title);
      g.classList.toggle('is-collapsed', !startOpen);
      h.setAttribute('role', 'button');
      h.tabIndex = 0;
      h.setAttribute('aria-expanded', String(startOpen));
      const toggleCollapse = () => {
        const collapsed = g.classList.toggle('is-collapsed');
        if (collapsed) openGroups.delete(title);
        else openGroups.add(title);
        h.setAttribute('aria-expanded', String(!collapsed));
      };
      h.addEventListener('click', toggleCollapse);
      h.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          toggleCollapse();
        }
      });
    }
    g.appendChild(h);
    container.appendChild(g);
    return g;
  };
  const row = (parent, label) => {
    const r = document.createElement('div');
    r.className = 'setting-row';
    const l = document.createElement('span');
    l.className = 's-label';
    l.textContent = label;
    r.appendChild(l);
    parent.appendChild(r);
    return r;
  };
  const toggle = (parent, label, val, onChange) => {
    const r = row(parent, label);
    r.classList.add('setting-row--toggle');
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + (val ? ' active' : '');
    b.textContent = val ? '有効' : '無効';
    b.addEventListener('click', () => {
      const nv = !b.classList.contains('active');
      b.classList.toggle('active', nv);
      b.textContent = nv ? '有効' : '無効';
      onChange(nv);
    });
    r.appendChild(b);
  };
  const slider = (parent, label, min, max, step, val, fmtFn, onInput) => {
    const r = row(parent, label);
    const inp = document.createElement('input');
    inp.type = 'range';
    inp.min = min; inp.max = max; inp.step = step; inp.value = val;
    const v = document.createElement('span');
    v.className = 's-val';
    v.textContent = fmtFn(Number(val));
    inp.addEventListener('input', () => { v.textContent = fmtFn(Number(inp.value)); onInput(Number(inp.value)); });
    r.append(inp, v);
    return { inp, valEl: v, fmtFn };
  };

  const attachInlineFeedback = (rowEl) => {
    const note = document.createElement('span');
    note.className = 's-val s-save-note';
    note.hidden = true;
    rowEl.appendChild(note);
    let timer = null;
    return (text, isError = false) => {
      if (timer) clearTimeout(timer);
      note.textContent = text;
      note.classList.toggle('is-error', isError);
      note.hidden = !text;
      if (text && !isError) {
        timer = setTimeout(() => { note.hidden = true; timer = null; }, 2200);
      }
    };
  };

  const audio = group('オーディオ');
  const eqToggleInp = audio.appendChild(document.createDocumentFragment());
  void eqToggleInp;
  toggle(audio, 'イコライザー', st.eqEnabled, (v) => {
    st.eqEnabled = v;
    saveSettingsPatch({ eqEnabled: v });
    syncEqPresetChips();
  });
  const eqPresetRow = row(audio, 'プリセット');
  const EQ_PRESETS = [['フラット', [0, 0, 0, 0, 0]], ['低音ブースト', [6, 4, 1, -1, -2]], ['ボーカル', [-2, 1, 4, 3, 1]], ['高音ブースト', [-2, -1, 1, 4, 6]]];
  const eqPresetChips = [];
  const eqSliderRefs = [];
  const syncEqPresetChips = () => {
    const gains = Array.isArray(st.eqGains) ? st.eqGains : [0, 0, 0, 0, 0];
    for (const { btn, presetGains } of eqPresetChips) {
      const match = !!st.eqEnabled && presetGains.every((g, i) => Number(gains[i] || 0) === g);
      btn.classList.toggle('active', match);
    }
  };
  for (const [label, gains] of EQ_PRESETS) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip';
    b.textContent = label;
    b.addEventListener('click', () => {
      const tgt = getCurrentSettings() || st;
      tgt.eqGains = [...gains];
      tgt.eqEnabled = true;
      st.eqGains = [...gains];
      st.eqEnabled = true;
      saveSettingsPatch({ eqGains: [...gains], eqEnabled: true });
      eqSliderRefs.forEach((ref, i) => {
        ref.inp.value = String(gains[i]);
        ref.valEl.textContent = ref.fmtFn(gains[i]);
      });
      const eqSwitch = eqPresetRow.previousElementSibling && eqPresetRow.previousElementSibling.querySelector('input[type="checkbox"]');
      if (eqSwitch) eqSwitch.checked = true;
      syncEqPresetChips();
    });
    eqPresetChips.push({ btn: b, presetGains: gains });
    eqPresetRow.appendChild(b);
  }
  ['60 Hz', '230 Hz', '910 Hz', '3.4 kHz', '10 kHz'].forEach((f, i) => {
    const ref = slider(audio, f, -12, 12, 1, st.eqGains[i] || 0, (v) => `${v} dB`, (v) => {
      st.eqGains[i] = v;
      saveSettingsPatch({ eqGains: [...st.eqGains] });
      syncEqPresetChips();
    });
    eqSliderRefs.push(ref);
  });
  syncEqPresetChips();
  slider(audio, 'プリエンプ', -12, 12, 1, st.preampDb || 0, (v) => `${v} dB`, (v) => { st.preampDb = v; saveSettingsPatch({ preampDb: v }); });
  toggle(audio, 'リミッター', st.limiter, (v) => { st.limiter = v; saveSettingsPatch({ limiter: v }); });
  toggle(audio, '音量を均一化（ラウドネス正規化）', !!st.loudnessNormalize, (v) => { st.loudnessNormalize = v; saveSettingsPatch({ loudnessNormalize: v }); });

  const viz = group('ビジュアライザー');
  toggle(viz, 'ビジュアライザー', st.visualizer !== false, (v) => { st.visualizer = v; saveSettingsPatch({ visualizer: v }); applyVisualizer(v); });
  const vizPresetRow = row(viz, 'プリセット');
  const vizPresetBtns = new Map();
  const vizColorBtns = new Map();
  const vizStyleBtns = new Map();
  const vizCountBtns = new Map();
  let vizSliderRefs = {};
  const syncVizControls = () => {
    const presetKey = st.vizPreset || 'standard';
    for (const [k, btn] of vizPresetBtns) btn.classList.toggle('active', k === presetKey);
    const colorMode = st.vizColorMode || 'accent';
    for (const [m, btn] of vizColorBtns) btn.classList.toggle('active', m === colorMode);
    const styleMode = st.vizStyle || 'bars';
    for (const [m, btn] of vizStyleBtns) btn.classList.toggle('active', m === styleMode);
    const bandCount = st.vizBarCount || 64;
    for (const [n, btn] of vizCountBtns) btn.classList.toggle('active', n === bandCount);
    updateRef(vizSliderRefs.barCount, Math.max(8, Math.min(32, Math.round(st.vizBarCount || 32))));
    const updateRef = (ref, v) => {
      if (!ref || v == null) return;
      ref.inp.value = String(v);
      ref.valEl.textContent = ref.fmtFn(Number(v));
    };
    updateRef(vizSliderRefs.intensity, st.vizIntensity != null ? st.vizIntensity : 0.8);
    updateRef(vizSliderRefs.sensitivity, st.vizSensitivity != null ? st.vizSensitivity : 1.15);
    updateRef(vizSliderRefs.response, st.vizResponse != null ? st.vizResponse : 65);
    updateRef(vizSliderRefs.contrast, st.vizContrast != null ? st.vizContrast : 1.15);
    updateRef(vizSliderRefs.ceiling, st.vizCeiling != null ? st.vizCeiling : 1.0);
    updateRef(vizSliderRefs.barHeight, st.vizBarHeight != null ? st.vizBarHeight : 0.26);
    updateRef(vizSliderRefs.barWidth, st.vizBarWidth != null ? st.vizBarWidth : 0.66);
  };
  for (const [key, preset] of Object.entries(VIZ_PRESETS)) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + ((st.vizPreset || 'standard') === key ? ' active' : '');
    b.textContent = preset.label;
    b.addEventListener('click', () => {
      const { label: _l, ...patch } = preset;
      Object.assign(st, patch);
      st.vizPreset = key;
      saveSettingsPatch({ ...patch, vizPreset: key });
      applyVizParams(st);
      resetVizAutosens();
      syncVizControls();
    });
    vizPresetBtns.set(key, b);
    vizPresetRow.appendChild(b);
  }
  const colorRow = row(viz, 'カラー');
  for (const [mode, label] of [['accent', 'アクセント'], ['gaming', 'ゲーミング'], ['custom', 'カスタム']]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.mode = mode;
    b.className = 'chip' + ((st.vizColorMode || 'accent') === mode ? ' active' : '');
    b.textContent = label;
    b.addEventListener('click', () => {
      st.vizColorMode = mode;
      saveSettingsPatch({ vizColorMode: mode });
      applyVizParams(st);
      syncVizControls();
    });
    vizColorBtns.set(mode, b);
    colorRow.appendChild(b);
  }
  const customColorInp = document.createElement('input');
  customColorInp.type = 'color';
  customColorInp.className = 'settings-color';
  customColorInp.value = (typeof st.vizCustomColor === 'string' && /^#[0-9a-f]{6}$/i.test(st.vizCustomColor)) ? st.vizCustomColor : '#c05f8e';
  customColorInp.title = 'カスタムカラー';
  customColorInp.addEventListener('input', () => {
    st.vizColorMode = 'custom';
    st.vizCustomColor = customColorInp.value;
    saveSettingsPatch({ vizColorMode: 'custom', vizCustomColor: customColorInp.value });
    applyVizParams(st);
    colorRow.querySelectorAll('.chip').forEach((c) => c.classList.toggle('active', c.dataset.mode === 'custom'));
  });
  colorRow.appendChild(customColorInp);
  const styleRow = row(viz, '表示方式');
  for (const [mode, label] of [['bars', 'バー'], ['wave', '波']]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + ((st.vizStyle || 'bars') === mode ? ' active' : '');
    b.textContent = label;
    b.addEventListener('click', () => {
      st.vizStyle = mode;
      saveSettingsPatch({ vizStyle: mode });
      applyVizParams(st);
      syncVizControls();
    });
    vizStyleBtns.set(mode, b);
    styleRow.appendChild(b);
  }
  if (isMobile) {
    slider(viz, '描画回数', 10, 30, 5, Math.max(10, Math.min(30, st.vizFps || 20)), (v) => `${v}fps`, (v) => {
      st.vizFps = v;
      saveSettingsPatch({ vizFps: v });
      applyVizParams(st);
    });
  }
  const vizManual = () => {
    st.vizPreset = 'custom';
    vizPresetRow.querySelectorAll('.chip').forEach((c) => c.classList.remove('active'));
  };
  vizSliderRefs.intensity = slider(viz, '強さ', 0.2, 1.4, 0.05, st.vizIntensity != null ? st.vizIntensity : 0.8, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizIntensity = v; vizManual(); saveSettingsPatch({ vizIntensity: v, vizPreset: 'custom' }); applyVizIntensity(v); });
  vizSliderRefs.sensitivity = slider(viz, '感度', 0.5, 2.5, 0.05, st.vizSensitivity != null ? st.vizSensitivity : 1.15, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizSensitivity = v; vizManual(); saveSettingsPatch({ vizSensitivity: v, vizPreset: 'custom' }); applyVizParams(st); });
  vizSliderRefs.response = slider(viz, '応答スピード', 0, 100, 1, st.vizResponse != null ? st.vizResponse : 65, (v) => `${Math.round(v)}%`, (v) => { st.vizResponse = v; vizManual(); saveSettingsPatch({ vizResponse: v, vizPreset: 'custom' }); applyVizParams(st); });
  vizSliderRefs.contrast = slider(viz, 'コントラスト', 0.8, 1.8, 0.05, st.vizContrast != null ? st.vizContrast : 1.15, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizContrast = v; vizManual(); saveSettingsPatch({ vizContrast: v, vizPreset: 'custom' }); applyVizParams(st); });
  vizSliderRefs.ceiling = slider(viz, '上限', 0.5, 3.0, 0.05, st.vizCeiling != null ? st.vizCeiling : 1.0, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizCeiling = v; vizManual(); saveSettingsPatch({ vizCeiling: v, vizPreset: 'custom' }); applyVizParams(st); });
  vizSliderRefs.barHeight = slider(viz, 'バーの高さ', 0.1, 0.45, 0.01, st.vizBarHeight != null ? st.vizBarHeight : 0.26, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizBarHeight = v; vizManual(); saveSettingsPatch({ vizBarHeight: v, vizPreset: 'custom' }); applyVizBars(st.vizBarWidth, v); });
  vizSliderRefs.barWidth = slider(viz, 'バーの太さ', 0.3, 1.0, 0.02, st.vizBarWidth != null ? st.vizBarWidth : 0.66, (v) => `${Math.round(v * 100)}%`, (v) => { st.vizBarWidth = v; vizManual(); saveSettingsPatch({ vizBarWidth: v, vizPreset: 'custom' }); applyVizBars(v, st.vizBarHeight); });
  if (isMobile) {
    const initBarCount = Math.max(8, Math.min(32, Math.round(st.vizBarCount || 32)));
    vizSliderRefs.barCount = slider(viz, 'バンド数', 8, 32, 1, initBarCount, (v) => `${Math.round(v)}本`, (v) => {
      const n = Math.round(v);
      st.vizBarCount = n;
      vizManual();
      saveSettingsPatch({ vizBarCount: n, vizPreset: 'custom' });
      applyVizBars(st.vizBarWidth, st.vizBarHeight, n);
    });
  } else {
    const countRow = row(viz, 'バンド数');
    for (const n of [64, 32, 16]) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'chip' + ((st.vizBarCount || 64) === n ? ' active' : '');
      b.textContent = `${n}本`;
      b.addEventListener('click', () => {
        st.vizBarCount = n;
        vizManual();
        saveSettingsPatch({ vizBarCount: n, vizPreset: 'custom' });
        applyVizBars(st.vizBarWidth, st.vizBarHeight, n);
        syncVizControls();
      });
      vizCountBtns.set(n, b);
      countRow.appendChild(b);
    }
  }
  toggle(audio, '無音をスキップ', !!st.skipSilence, (v) => { st.skipSilence = v; saveSettingsPatch({ skipSilence: v }); });
  slider(audio, 'フェードイン', 0, 3, 0.5, st.fadeInSec || 0, (v) => `${v}秒`, (v) => { st.fadeInSec = v; saveSettingsPatch({ fadeInSec: v }); });
  slider(audio, 'クロスフェード', 0, 12, 1, st.crossfadeSec || 0, (v) => (v ? `${v}秒` : 'オフ'), (v) => { st.crossfadeSec = v; saveSettingsPatch({ crossfadeSec: v }); });

  const general = group('一般');
  toggle(general, '曲切り替え通知', st.toastEnabled !== false, (v) => { st.toastEnabled = v; saveSettingsPatch({ toastEnabled: v }); });
  toggle(general, '次の曲を通知', st.notifyNextUp !== false, (v) => { st.notifyNextUp = v; saveSettingsPatch({ notifyNextUp: v }); });
  const startRow = row(general, '起動時の画面');
  for (const [view, label] of [['home', 'ホーム'], ['player', 'プレイヤー']]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + ((st.startView || 'home') === view ? ' active' : '');
    b.textContent = label;
    b.addEventListener('click', () => {
      st.startView = view;
      saveSettingsPatch({ startView: view });
      startRow.querySelectorAll('.chip').forEach((c) => c.classList.toggle('active', c === b));
    });
    startRow.appendChild(b);
  }
  toggle(general, 'スプラッシュアニメーションを表示', st.showSplash === true, (v) => { st.showSplash = v; try { localStorage.setItem('lunar-splash', v ? '1' : '0'); } catch {} saveSettingsPatch({ showSplash: v }); });
  const themeRow = row(general, 'テーマ');
  for (const [mode, label] of [['dark', 'ダーク'], ['light', 'ライト'], ['system', '自動（OS連動）']]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + (((st.theme || 'dark') === mode) ? ' active' : '');
    b.textContent = label;
    b.addEventListener('click', () => {
      st.theme = mode;
      saveSettingsPatch({ theme: mode });
      applyTheme(mode);
      themeRow.querySelectorAll('.chip').forEach((c) => c.classList.toggle('active', c === b));
    });
    themeRow.appendChild(b);
  }
  const opacityCtrl = slider(general, 'ウィンドウの不透明度（透過）', 25, 100, 5, Math.round((st.windowOpacity ?? 1) * 100), (v) => v >= 100 ? '100%（不透明）' : `${v}%`, (v) => {
    const op = Math.max(0.25, Math.min(1, v / 100));
    st.windowOpacity = op;
    applyWindowOpacity(op);
    saveSettingsPatch({ windowOpacity: op });
  });
  if (opacityCtrl && opacityCtrl.inp && opacityCtrl.inp.parentElement) {
    opacityCtrl.inp.parentElement.classList.add('desktop-only-setting');
  }
  toggle(general, '視差を減らす', st.reduceMotion === true, (v) => { st.reduceMotion = v; try { localStorage.setItem('lunar-reduce-motion', v ? '1' : '0'); } catch {} saveSettingsPatch({ reduceMotion: v }); applyReduceMotion(v); });
  if (isMobile) {
    slider(general, 'ぼかしの強さ', 0, 200, 10, st.blurStrength ?? 100, (v) => v === 0 ? 'なし' : `${v}%`, (v) => {
      st.blurStrength = v;
      saveSettingsPatch({ blurStrength: v });
      applyBlur(v, st.blurOpacity);
    });
    slider(general, 'ぼかしの不透明度', 0, 100, 10, st.blurOpacity ?? 100, (v) => v === 0 ? '透明' : `${v}%`, (v) => {
      st.blurOpacity = v;
      saveSettingsPatch({ blurOpacity: v });
      applyBlur(st.blurStrength, v);
    });
    toggle(general, '高リフレッシュレート', st.highRefreshRate === true, (v) => {
      st.highRefreshRate = v;
      saveSettingsPatch({ highRefreshRate: v });
      applyHighRefreshRate(v);
    });
    const refreshNote = document.createElement('p');
    refreshNote.className = 'modal-status';
    refreshNote.textContent = '画面の書き換えを端末の最大回数にするよう求めます。電池の減りは早くなります。';
    general.appendChild(refreshNote);
  }
  toggle(general, isMobile ? '軽量モード（省電力向け）' : '軽量モード（ゲーム・省電力向け）', st.lowPowerMode === true, (v) => { st.lowPowerMode = v; saveSettingsPatch({ lowPowerMode: v }); applyLowPowerMode(v); });
  const lowPowerNote = document.createElement('p');
  lowPowerNote.className = 'modal-status';
  lowPowerNote.textContent = document.body.classList.contains('is-mobile')
    ? 'ぼかし効果・背景演出・ビジュアライザーをオフにして描画負荷やバッテリー消費を抑えます。'
    : 'ぼかし効果・背景演出・ビジュアライザーをオフにして描画負荷を大幅に下げます。ゲーム中など描画が重いときに有効にしてください。';
  general.appendChild(lowPowerNote);
  const speedRow = row(general, '再生速度（既定）');
  for (const v of [0.5, 0.75, 1, 1.25, 1.5, 2]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip' + (Math.abs((st.playbackRate || 1) - v) < 0.001 ? ' active' : '');
    b.textContent = `${v}x`;
    b.addEventListener('click', () => {
      st.playbackRate = v;
      setSpeed(v);
      speedRow.querySelectorAll('.chip').forEach((c) => c.classList.toggle('active', c === b));
    });
    speedRow.appendChild(b);
  }
  const engineRow = row(general, '再生エンジン');
  engineRow.classList.add('desktop-only-setting');
  const engineBadge = document.createElement('span');
  engineBadge.className = 'chip active';
  engineBadge.textContent = 'Rust Native';
  engineRow.appendChild(engineBadge);

  const codecRow = row(general, '優先コーデック');
  const codecSelect = createGlassSelect({
    options: [
      { value: 'auto', label: '自動（Opus 優先・AAC フォールバック）' },
      { value: 'opus', label: 'Opus 優先' },
      { value: 'aac', label: 'AAC 優先' }
    ],
    value: ['opus', 'aac'].includes(st.preferredCodec) ? st.preferredCodec : 'auto',
    ariaLabel: '優先コーデック',
    onChange: (val) => { st.preferredCodec = val; saveSettingsPatch({ preferredCodec: val }); }
  });
  codecRow.appendChild(codecSelect.el);
  if (isMobile) {
    toggle(general, 'モバイル通信時は音質を下げる', st.mobileDataSaver === true, (v) => { st.mobileDataSaver = v; saveSettingsPatch({ mobileDataSaver: v }); });
    const saverNote = document.createElement('p');
    saverNote.className = 'modal-status';
    saverNote.textContent = 'モバイル通信のあいだに読み込む曲を約60kbpsにして、通信量をおよそ半分に抑えます。保存済みの曲はそのままの音質で再生します。';
    general.appendChild(saverNote);
  }
  toggle(general, '曲切り替え時にOS通知', !!st.notifyOnTrackChange, (v) => { st.notifyOnTrackChange = v; saveSettingsPatch({ notifyOnTrackChange: v }); });
  general.lastElementChild.classList.add('desktop-only-setting');
  toggle(general, 'メディアキー（アプリ外でも有効）', !!st.mediaKeys, (v) => { st.mediaKeys = v; saveSettingsPatch({ mediaKeys: v }); });
  general.lastElementChild.classList.add('desktop-only-setting');
  toggle(general, 'システムトレイにアイコンを表示', st.showTrayIcon !== false, (v) => { st.showTrayIcon = v; saveSettingsPatch({ showTrayIcon: v }); });
  general.lastElementChild.classList.add('desktop-only-setting');
  toggle(general, 'ウィンドウを閉じたときにトレイに格納', !!st.closeToTray, (v) => { st.closeToTray = v; saveSettingsPatch({ closeToTray: v }); });
  general.lastElementChild.classList.add('desktop-only-setting');
  const outDevRow = row(general, '出力デバイス');
  outDevRow.classList.add('desktop-only-setting');
  const outDevWrap = document.createElement('div');
  outDevWrap.style.display = 'flex';
  outDevWrap.style.alignItems = 'center';
  outDevWrap.style.gap = '8px';
  const outDevNote = attachInlineFeedback(outDevRow);
  const buildOutDevSelect = (devices, selected) => {
    const opts = [{ value: '', label: 'システム既定' }];
    for (const d of devices) opts.push({ value: d, label: d });
    if (selected && !devices.includes(selected)) {
      opts.push({ value: selected, label: `${selected}（未接続）` });
    }
    const sel = createGlassSelect({
      options: opts,
      value: selected || '',
      ariaLabel: '出力デバイス',
      onChange: (val) => {
        if (!window.lunar || typeof window.lunar.audioSetDevice !== 'function') return;
        window.lunar.audioSetDevice(val).then((res) => {
          if (res && res.ok) {
            st.audioOutputDevice = val;
            outDevNote('変更しました');
          } else {
            outDevNote((res && res.error) || '切替失敗', true);
          }
        }).catch(() => outDevNote('切替失敗', true));
      }
    });
    return sel.el;
  };
  let outDevSelectEl = buildOutDevSelect([], st.audioOutputDevice || '');
  const outDevRefreshBtn = document.createElement('button');
  outDevRefreshBtn.type = 'button';
  outDevRefreshBtn.className = 'glass-btn';
  outDevRefreshBtn.textContent = '更新';
  const refreshOutputDevices = () => {
    if (!window.lunar || typeof window.lunar.audioListDevices !== 'function') return;
    window.lunar.audioListDevices().then((res) => {
      const devices = (res && Array.isArray(res.devices)) ? res.devices : [];
      const selected = (res && typeof res.selected === 'string') ? res.selected : (st.audioOutputDevice || '');
      const nextEl = buildOutDevSelect(devices, selected);
      outDevWrap.replaceChild(nextEl, outDevSelectEl);
      outDevSelectEl = nextEl;
    }).catch(() => {});
  };
  outDevRefreshBtn.addEventListener('click', refreshOutputDevices);
  outDevWrap.appendChild(outDevSelectEl);
  outDevWrap.appendChild(outDevRefreshBtn);
  outDevRow.appendChild(outDevWrap);
  if (!document.body.classList.contains('is-mobile')) {
    refreshOutputDevices();
  }
  toggle(general, '「Unofficial client」表記', st.showUnofficialNote !== false, (v) => { st.showUnofficialNote = v; saveSettingsPatch({ showUnofficialNote: v }); applyUnofficialNote(v); });
  toggle(general, isMobile ? '時計表示（拡大プレイヤー）' : '時計表示（拡大プレイヤー／シアター）', st.showAmbientClock !== false, (v) => { st.showAmbientClock = v; saveSettingsPatch({ showAmbientClock: v }); applyAmbientClock(v); });
  toggle(general, '拡大プレイヤーの操作を三点メニューに畳まない', st.expandPlayerActions === true, (v) => { st.expandPlayerActions = v; saveSettingsPatch({ expandPlayerActions: v }); applyExpandPlayerActions(v); });
  general.lastElementChild.classList.add('desktop-only-setting');
  toggle(general, '月齢表示（サイドバー）', st.showMoonPhase === true, (v) => { st.showMoonPhase = v; saveSettingsPatch({ showMoonPhase: v }); applyMoonPhase(v); });
  general.lastElementChild.classList.add('desktop-only-setting');
  toggle(general, 'APIサーバー（127.0.0.1 / Pear互換 /api/v1）', !!st.apiEnabled, (v) => { st.apiEnabled = v; saveSettingsPatch({ apiEnabled: v }); });
  general.lastElementChild.classList.add('desktop-only-setting');
  const apiPortRow = row(general, 'APIポート');
  apiPortRow.classList.add('desktop-only-setting');
  const presetPorts = [26538, 26539, 8080, 8765, 9000, 10000];
  const portOptions = presetPorts.map((p) => ({
    value: String(p),
    label: p === 26538 ? '26538（Pear互換・既定）' : String(p)
  }));
  if (st.apiPort && !presetPorts.includes(Number(st.apiPort))) {
    portOptions.push({ value: String(st.apiPort), label: String(st.apiPort) });
  }
  const apiPortSelect = createGlassSelect({
    options: portOptions,
    value: String(st.apiPort || 26538),
    ariaLabel: 'APIポート',
    onChange: (val) => { st.apiPort = Number(val); saveSettingsPatch({ apiPort: st.apiPort }); }
  });
  apiPortRow.appendChild(apiPortSelect.el);
  const apiTokenRow = row(general, 'APIトークン（任意）');
  apiTokenRow.classList.add('desktop-only-setting');
  const apiTokenInp = document.createElement('input');
  apiTokenInp.type = 'password';
  apiTokenInp.className = 'settings-select';
  apiTokenInp.placeholder = '空欄で認証なし（Pear互換）';
  apiTokenInp.value = st.apiToken || '';
  const apiTokenNote = attachInlineFeedback(apiTokenRow);
  apiTokenInp.addEventListener('change', () => {
    st.apiToken = apiTokenInp.value.trim();
    saveSettingsPatch({ apiToken: st.apiToken });
    apiTokenNote('保存しました');
  });
  apiTokenRow.appendChild(apiTokenInp);
  const shortcutsRow = row(general, 'キーボードショートカット');
  shortcutsRow.classList.add('desktop-only-setting');
  const shortcutsBtn = document.createElement('button');
  shortcutsBtn.type = 'button';
  shortcutsBtn.className = 'chip';
  shortcutsBtn.textContent = '一覧を表示';
  shortcutsBtn.addEventListener('click', () => openShortcutsModal());
  shortcutsRow.appendChild(shortcutsBtn);
  toggle(general, '歌詞を自動で追従スクロール', st.lyricsAutoScroll !== false, (v) => { st.lyricsAutoScroll = v; saveSettingsPatch({ lyricsAutoScroll: v }); });
  slider(general, '歌詞のフォントサイズ', 12, 22, 1, st.lyricsFontSize || 15, (v) => `${v}px`, (v) => { st.lyricsFontSize = v; applyLyricsSize(v); saveSettingsPatch({ lyricsFontSize: v }); });
  const accentRow = row(general, 'アクセントカラー（手動）');
  const colorInp = document.createElement('input');
  colorInp.type = 'color';
  colorInp.className = 'settings-color';
  colorInp.value = st.accentColor || '#a78bfa';
  colorInp.addEventListener('input', () => {
    st.accentColor = colorInp.value;
    const cs = getCurrentSettings();
    if (cs) cs.accentColor = colorInp.value;
    applyManualAccent(colorInp.value);
    saveSettingsPatch({ accentColor: colorInp.value });
  });
  const accentReset = document.createElement('button');
  accentReset.type = 'button';
  accentReset.className = 'chip';
  accentReset.textContent = '自動に戻す';
  accentReset.addEventListener('click', () => {
    st.accentColor = '';
    const cs = getCurrentSettings();
    if (cs) cs.accentColor = '';
    saveSettingsPatch({ accentColor: '' });
    const art = getCurrentArtwork();
    if (art) applyAccentFromArtwork(art);
  });
  accentRow.append(colorInp, accentReset);
  const dlRow = row(general, 'ダウンロード先');
  dlRow.classList.add('desktop-only-setting');
  const dlLabel = document.createElement('span');
  dlLabel.className = 's-val dl-path';
  dlLabel.textContent = st.downloadDir || 'ミュージック / LunarMusic（既定）';
  dlLabel.title = st.downloadDir || '';
  const dlBtn = document.createElement('button');
  dlBtn.type = 'button';
  dlBtn.className = 'chip';
  dlBtn.textContent = 'フォルダを選択';
  dlBtn.addEventListener('click', async () => {
    const res = await pickDownloadDir().catch(() => null);
    if (res && res.ok) {
      st.downloadDir = res.dir;
      saveSettingsPatch({ downloadDir: res.dir });
      dlLabel.textContent = res.dir;
      dlLabel.title = res.dir;
    }
  });
  dlRow.append(dlLabel, dlBtn);

  const cacheGroup = group('音声キャッシュ・設定バックアップ');
  const cacheStatsRow = row(cacheGroup, 'キャッシュ使用量');
  const cacheStatsLabel = document.createElement('span');
  cacheStatsLabel.className = 's-block-val';
  cacheStatsLabel.textContent = '確認中…';
  cacheStatsRow.appendChild(cacheStatsLabel);
  const refreshCacheStats = () => {
    if (!window.lunar || typeof window.lunar.cacheGetStats !== 'function') {
      cacheStatsLabel.textContent = '未対応';
      return;
    }
    window.lunar.cacheGetStats().then((res) => {
      if (!res || !res.ok) { cacheStatsLabel.textContent = '取得エラー'; return; }
      const usedMb = (Number(res.totalBytes || 0) / (1024 * 1024)).toFixed(1);
      const maxMb = res.maxMb || st.audioCacheMaxMb || 512;
      const count = res.entries || 0;
      cacheStatsLabel.textContent = `${usedMb} MB / ${maxMb} MB（${count} 曲）`;
    }).catch(() => { cacheStatsLabel.textContent = '取得エラー'; });
  };
  const cacheLimitRow = row(cacheGroup, 'キャッシュ上限');
  const cachePresetMbs = [64, 128, 256, 512, 1024, 2048, 4096];
  const curCacheMb = Number(st.audioCacheMaxMb || 512);
  const cacheOpts = cachePresetMbs.map((mb) => ({
    value: String(mb),
    label: mb >= 1024 ? `${(mb / 1024).toFixed(mb % 1024 === 0 ? 0 : 1)} GB` : `${mb} MB`,
  }));
  if (!cachePresetMbs.includes(curCacheMb)) {
    cacheOpts.push({ value: String(curCacheMb), label: `${curCacheMb} MB` });
  }
  const cacheLimitSelect = createGlassSelect({
    options: cacheOpts,
    value: String(curCacheMb),
    ariaLabel: 'キャッシュ上限',
    onChange: (val) => {
      const mb = Number(val);
      st.audioCacheMaxMb = mb;
      saveSettingsPatch({ audioCacheMaxMb: mb });
      setTimeout(refreshCacheStats, 200);
    },
  });
  cacheLimitRow.appendChild(cacheLimitSelect.el);
  const cacheClearRow = row(cacheGroup, '音声キャッシュ');
  const cacheClearBtn = document.createElement('button');
  cacheClearBtn.type = 'button';
  cacheClearBtn.className = 'glass-btn';
  cacheClearBtn.textContent = 'キャッシュをクリア';
  cacheClearBtn.addEventListener('click', () => {
    if (!window.lunar || typeof window.lunar.cacheClear !== 'function') return;
    window.lunar.cacheClear().then((res) => {
      refreshCacheStats();
      if (showToast) {
        showToast({
          title: res && res.ok ? '音声キャッシュをクリアしました' : 'キャッシュのクリアに失敗しました',
          artist: (res && !res.ok && res.error) || '',
        });
      }
    }).catch(() => {});
  });
  cacheClearRow.appendChild(cacheClearBtn);
  refreshCacheStats();

  const backupRow = row(cacheGroup, '設定のバックアップ（JSON）');
  backupRow.classList.add('desktop-only-setting');
  const backupWrap = document.createElement('div');
  backupWrap.style.display = 'flex';
  backupWrap.style.gap = '8px';
  const exportBtn = document.createElement('button');
  exportBtn.type = 'button';
  exportBtn.className = 'glass-btn';
  exportBtn.textContent = '設定をエクスポート';
  exportBtn.addEventListener('click', () => {
    if (!window.lunar || typeof window.lunar.settingsExport !== 'function') return;
    window.lunar.settingsExport().then((res) => {
      if (!res || res.cancelled) return;
      if (showToast) {
        showToast({
          title: res.ok ? '設定をエクスポートしました' : 'エクスポートに失敗しました',
          artist: res.ok ? (res.path || '') : (res.error || ''),
        });
      }
    }).catch((err) => {
      if (showToast) showToast({ title: 'エクスポートに失敗しました', artist: err?.message || '' });
    });
  });
  const importBtn = document.createElement('button');
  importBtn.type = 'button';
  importBtn.className = 'glass-btn';
  importBtn.textContent = '設定をインポート';
  importBtn.addEventListener('click', () => {
    if (!window.lunar || typeof window.lunar.settingsImport !== 'function') return;
    window.lunar.settingsImport().then((res) => {
      if (!res || res.cancelled) return;
      if (res.ok && res.settings) {
        if (applyAllSettings) applyAllSettings(res.settings);
        rerender();
        if (showToast) showToast({ title: '設定をインポートしました', artist: res.path || '' });
      } else if (showToast) {
        showToast({ title: 'インポートに失敗しました', artist: res.error || '' });
      }
    }).catch((err) => {
      if (showToast) showToast({ title: 'インポートに失敗しました', artist: err?.message || '' });
    });
  });
  backupWrap.appendChild(exportBtn);
  backupWrap.appendChild(importBtn);
  backupRow.appendChild(backupWrap);

  const privacy = group('履歴・プライバシー');
  toggle(privacy, '再生をYouTube Music履歴に記録', st.recordYtmHistory !== false, (v) => { st.recordYtmHistory = v; saveSettingsPatch({ recordYtmHistory: v }); });
  toggle(privacy, '前回の再生状況を復元', st.resumePlayback !== false, (v) => { st.resumePlayback = v; saveSettingsPatch({ resumePlayback: v }); });
  toggle(privacy, 'Discordのステータスに表示', st.discordPresence === true, (v) => {
    st.discordPresence = v;
    saveSettingsPatch({ discordPresence: v });
    setTimeout(refreshDiscordStatus, 650);
  });
  privacy.lastElementChild.classList.add('desktop-only-setting');
  const discordRow = row(privacy, 'Discord Client ID');
  discordRow.classList.add('desktop-only-setting');
  const discordInp = document.createElement('input');
  discordInp.type = 'text';
  discordInp.className = 'settings-select';
  discordInp.placeholder = 'DiscordアプリのClient ID（数字）';
  discordInp.value = st.discordClientId || '';
  const discordNote = attachInlineFeedback(discordRow);
  discordInp.addEventListener('change', () => {
    const val = discordInp.value.trim();
    if (val && !/^\d+$/.test(val)) {
      discordNote('数字のみ入力してください', true);
      return;
    }
    st.discordClientId = val;
    saveSettingsPatch({ discordClientId: st.discordClientId });
    discordNote('保存しました');
    setTimeout(refreshDiscordStatus, 650);
  });
  discordRow.appendChild(discordInp);
  const discordStatusRow = row(privacy, 'Discord 接続状態');
  discordStatusRow.classList.add('setting-row--block', 'desktop-only-setting');
  const discordStatusText = document.createElement('span');
  discordStatusText.className = 's-block-val';
  discordStatusText.textContent = '確認中...';
  discordStatusRow.appendChild(discordStatusText);
  const refreshDiscordStatus = () => {
    if (!window.lunar || typeof window.lunar.discordStatus !== 'function') {
      discordStatusText.textContent = '未対応';
      return;
    }
    window.lunar.discordStatus().then((res) => {
      discordStatusText.textContent = (res && res.status) || '不明';
    }).catch(() => {
      discordStatusText.textContent = '状態取得エラー';
    });
  };
  refreshDiscordStatus();
  const discordPoll = setInterval(() => {
    if (!document.body.contains(discordStatusText)) {
      clearInterval(discordPoll);
      return;
    }
    if (document.hidden) return;
    refreshDiscordStatus();
  }, 5000);
  const discordDispRow = row(privacy, 'Discordの表示テキスト');
  discordDispRow.classList.add('desktop-only-setting');
  const discordDispSelect = createGlassSelect({
    options: [
      { value: 'app', label: 'アプリ名 (Lunar Music)' },
      { value: 'artist', label: 'アーティスト名' },
      { value: 'track', label: '曲名' }
    ],
    value: ['artist', 'track'].includes(st.discordStatusDisplay) ? st.discordStatusDisplay : 'app',
    ariaLabel: 'Discordの表示テキスト',
    onChange: (val) => { st.discordStatusDisplay = val; saveSettingsPatch({ discordStatusDisplay: val }); }
  });
  discordDispRow.appendChild(discordDispSelect.el);
  toggle(privacy, '一時停止中はDiscord表示を隠す', st.discordHideWhenPaused === true, (v) => { st.discordHideWhenPaused = v; saveSettingsPatch({ discordHideWhenPaused: v }); });
  privacy.lastElementChild.classList.add('desktop-only-setting');
  toggle(privacy, 'Discordに「YouTube Musicで聴く」ボタンを表示', st.discordShowButtons !== false, (v) => { st.discordShowButtons = v; saveSettingsPatch({ discordShowButtons: v }); });
  privacy.lastElementChild.classList.add('desktop-only-setting');
  toggle(privacy, '検索履歴を保存', st.recordSearchHistory !== false, (v) => {
    st.recordSearchHistory = v;
    saveSettingsPatch({ recordSearchHistory: v });
    if (!v) { try { localStorage.removeItem('lunar-recent-searches'); } catch { /* ignore */ } }
  });
  toggle(privacy, '検索候補に最近再生した曲を表示', st.showRecentPlays !== false, (v) => { st.showRecentPlays = v; saveSettingsPatch({ showRecentPlays: v }); });

  const integrations = group('外部連携（オプトイン）');
  const integrationsNote = document.createElement('p');
  integrationsNote.className = 's-hint';
  integrationsNote.textContent = '各機能を有効にした場合のみ外部サーバーと通信します（初期値はすべてオフ）。';
  integrations.appendChild(integrationsNote);

  toggle(integrations, 'SponsorBlock（非音楽・スポンサー区間を自動スキップ）', st.sponsorBlockEnabled === true, (v) => {
    st.sponsorBlockEnabled = v;
    saveSettingsPatch({ sponsorBlockEnabled: v });
  });
  const sbCatRow = row(integrations, 'スキップ対象カテゴリ');
  const sbCatsWrap = document.createElement('div');
  sbCatsWrap.className = 'chip-row';
  const sbCategories = [
    ['music_offtopic', '非音楽パート'],
    ['sponsor', 'スポンサー'],
    ['intro', 'イントロ'],
    ['outro', 'アウトロ'],
    ['selfpromo', '自己宣伝'],
    ['interaction', '登録依頼']
  ];
  const activeCats = new Set(Array.isArray(st.sponsorBlockCategories) && st.sponsorBlockCategories.length
    ? st.sponsorBlockCategories
    : ['music_offtopic', 'sponsor', 'intro', 'outro']);
  for (const [catId, catLabel] of sbCategories) {
    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = 'chip' + (activeCats.has(catId) ? ' active' : '');
    chip.dataset.sbCategory = catId;
    chip.textContent = catLabel;
    chip.addEventListener('click', () => {
      if (activeCats.has(catId)) activeCats.delete(catId);
      else activeCats.add(catId);
      chip.classList.toggle('active', activeCats.has(catId));
      const nextCats = sbCategories.map(([id]) => id).filter((id) => activeCats.has(id));
      st.sponsorBlockCategories = nextCats;
      saveSettingsPatch({ sponsorBlockCategories: nextCats });
    });
    sbCatsWrap.appendChild(chip);
  }
  sbCatRow.appendChild(sbCatsWrap);

  toggle(integrations, 'Last.fm Scrobbler（再生履歴をLast.fmへ送信）', st.lastfmEnabled === true, (v) => {
    st.lastfmEnabled = v;
    saveSettingsPatch({ lastfmEnabled: v });
  });

  const lfmKeyRow = row(integrations, 'Last.fm API Key');
  const lfmKeyInp = document.createElement('input');
  lfmKeyInp.type = 'text';
  lfmKeyInp.className = 'settings-select';
  lfmKeyInp.placeholder = 'Last.fm API Key';
  lfmKeyInp.value = st.lastfmApiKey || '';
  const lfmKeyNote = attachInlineFeedback(lfmKeyRow);
  lfmKeyInp.addEventListener('change', () => {
    st.lastfmApiKey = lfmKeyInp.value.trim();
    saveSettingsPatch({ lastfmApiKey: st.lastfmApiKey });
    lfmKeyNote('保存しました');
  });
  lfmKeyRow.appendChild(lfmKeyInp);

  const lfmSecretRow = row(integrations, 'Last.fm Shared Secret');
  const lfmSecretInp = document.createElement('input');
  lfmSecretInp.type = 'password';
  lfmSecretInp.className = 'settings-select';
  lfmSecretInp.placeholder = 'Shared Secret';
  lfmSecretInp.value = st.lastfmApiSecret || '';
  const lfmSecretNote = attachInlineFeedback(lfmSecretRow);
  lfmSecretInp.addEventListener('change', () => {
    st.lastfmApiSecret = lfmSecretInp.value.trim();
    saveSettingsPatch({ lastfmApiSecret: st.lastfmApiSecret });
    lfmSecretNote('保存しました');
  });
  lfmSecretRow.appendChild(lfmSecretInp);

  const lfmAuthRow = row(integrations, 'Last.fm アカウント連携');
  const lfmStatus = document.createElement('span');
  lfmStatus.className = 's-val';
  const lfmStartBtn = document.createElement('button');
  lfmStartBtn.type = 'button';
  lfmStartBtn.className = 'chip';
  lfmStartBtn.textContent = '認証を開始';
  const lfmCompleteBtn = document.createElement('button');
  lfmCompleteBtn.type = 'button';
  lfmCompleteBtn.className = 'chip active';
  lfmCompleteBtn.textContent = '認証を完了';
  const lfmDisconnectBtn = document.createElement('button');
  lfmDisconnectBtn.type = 'button';
  lfmDisconnectBtn.className = 'chip';
  lfmDisconnectBtn.textContent = '切断';

  const applyLfmStatus = (s) => {
    const info = s || {};
    if (info.connected) {
      lfmStatus.textContent = info.username ? `接続済み: ${info.username}` : '接続済み';
      lfmStartBtn.hidden = true;
      lfmCompleteBtn.hidden = true;
      lfmDisconnectBtn.hidden = false;
    } else if (info.pendingAuth) {
      lfmStatus.textContent = 'ブラウザで承認後「認証を完了」を押してください';
      lfmStartBtn.hidden = false;
      lfmCompleteBtn.hidden = false;
      lfmDisconnectBtn.hidden = true;
    } else {
      lfmStatus.textContent = info.lastError ? `エラー: ${info.lastError}` : '未接続';
      lfmStartBtn.hidden = false;
      lfmCompleteBtn.hidden = true;
      lfmDisconnectBtn.hidden = true;
    }
  };
  applyLfmStatus({ connected: Boolean(st.lastfmSessionKey), username: st.lastfmUsername || '' });
  if (typeof lastfmGetStatus === 'function') {
    lastfmGetStatus().then((s) => applyLfmStatus(s)).catch(() => {});
  }

  lfmStartBtn.addEventListener('click', async () => {
    if (typeof lastfmStartAuth !== 'function') return;
    lfmStartBtn.disabled = true;
    const res = await lastfmStartAuth().catch((e) => ({ ok: false, error: e.message }));
    lfmStartBtn.disabled = false;
    if (res && res.ok) {
      applyLfmStatus({ connected: false, pendingAuth: true });
    } else {
      lfmStatus.textContent = `エラー: ${(res && res.error) || '認証を開始できませんでした'}`;
    }
  });
  lfmCompleteBtn.addEventListener('click', async () => {
    if (typeof lastfmCompleteAuth !== 'function') return;
    lfmCompleteBtn.disabled = true;
    const res = await lastfmCompleteAuth().catch((e) => ({ ok: false, error: e.message }));
    lfmCompleteBtn.disabled = false;
    if (res && res.ok) {
      st.lastfmSessionKey = 'connected';
      st.lastfmUsername = res.username || '';
      applyLfmStatus({ connected: true, username: res.username || '' });
    } else {
      lfmStatus.textContent = `エラー: ${(res && res.error) || '認証を完了できませんでした'}`;
    }
  });
  lfmDisconnectBtn.addEventListener('click', async () => {
    if (typeof lastfmDisconnect !== 'function') return;
    await lastfmDisconnect().catch(() => {});
    st.lastfmSessionKey = '';
    st.lastfmUsername = '';
    applyLfmStatus({ connected: false, pendingAuth: false });
  });
  lfmAuthRow.append(lfmStatus, lfmStartBtn, lfmCompleteBtn, lfmDisconnectBtn);

  const updGroup = group('アップデート');
  updGroup.id = 'settings-update-group';
  const upd = (typeof getUpdateState === 'function' ? getUpdateState() : null) || {};
  const verRow = row(updGroup, '現在のバージョン');
  const verVal = document.createElement('span');
  verVal.className = 's-val';
  verVal.id = 'upd-ver-val';
  verVal.textContent = upd.currentVersion ? `v${upd.currentVersion}` : '—';
  verRow.appendChild(verVal);

  toggle(updGroup, '更新を自動確認', st.autoCheckUpdates !== false, (v) => {
    st.autoCheckUpdates = v;
    saveSettingsPatch({ autoCheckUpdates: v });
  });

  const updRow = row(updGroup, 'アップデート確認');
  const updStatus = document.createElement('span');
  updStatus.className = 's-val';
  updStatus.id = 'upd-status-val';
  const updActions = document.createElement('span');
  updActions.id = 'upd-actions';
  updActions.style.display = 'inline-flex';
  updActions.style.gap = '6px';
  updActions.style.flexWrap = 'wrap';
  updRow.append(updStatus, updActions);
  activeUpdaterHandlers = { checkForUpdates, downloadUpdate, installUpdate, openReleasePage };
  updateSettingsUpdaterUI(upd);

  if (window.lunar && typeof window.lunar.authGetStatus === 'function') {
    const authGroup = group(document.body.classList.contains('is-mobile') ? 'YouTube Music 認証' : 'YouTube Music 認証 (3段ハイブリッド)');
    const authStatusRow = row(authGroup, '認証状態');
    authStatusRow.classList.add('setting-row--block');
    const authStatusHead = document.createElement('div');
    authStatusHead.className = 'setting-block-head';
    const authStatusText = document.createElement('span');
    authStatusText.className = 's-block-val';
    authStatusText.style.width = 'auto';
    authStatusText.style.flex = '1 1 220px';
    authStatusText.textContent = '確認中...';
    const logoutBtn = document.createElement('button');
    logoutBtn.type = 'button';
    logoutBtn.className = 'chip';
    logoutBtn.textContent = 'ログアウト';
    logoutBtn.hidden = true;
    authStatusHead.append(authStatusText, logoutBtn);
    authStatusRow.appendChild(authStatusHead);

    const diagRow = row(authGroup, 'Cookie 診断 (値は非表示)');
    diagRow.classList.add('setting-row--block');
    const diagBox = document.createElement('div');
    diagBox.className = 'auth-diag-lines';
    diagBox.textContent = '—';
    diagRow.appendChild(diagBox);

    const renderAuthState = (info) => {
      if (!info || !info.authenticated) {
        authStatusText.textContent = '未ログイン (ゲストモード)';
        logoutBtn.hidden = true;
      } else {
        const acct = info.accountName ? ` (${info.accountName})` : '';
        const backend = info.backend === 'keyring' ? 'OS Keyring' : '0600 File';
        const prov = info.provider || 'cookie';
        authStatusText.textContent = `認証済み${acct} [${prov} / ${backend}]`;
        logoutBtn.hidden = false;
      }
      diagBox.textContent = '';
      if (info && info.diagnostic) {
        const d = info.diagnostic;
        const summaryLine = document.createElement('div');
        summaryLine.className = 'auth-diag-line';
        summaryLine.textContent = `合計: ${d.totalYoutubeCookies || 0} 件 (HttpOnly: ${d.httpOnlyCount || 0} 件)`;
        diagBox.appendChild(summaryLine);

        const presentKeys = Array.isArray(d.presentKeys) ? d.presentKeys : [];
        const presentLine = document.createElement('div');
        presentLine.className = 'auth-diag-chips';
        const presentLabel = document.createElement('span');
        presentLabel.className = 'auth-diag-line';
        presentLabel.textContent = '検出キー:';
        presentLine.appendChild(presentLabel);
        if (presentKeys.length) {
          for (const k of presentKeys) {
            const chip = document.createElement('span');
            chip.className = 'auth-diag-chip';
            chip.textContent = k;
            presentLine.appendChild(chip);
          }
        } else {
          const none = document.createElement('span');
          none.className = 'auth-diag-line';
          none.textContent = 'なし';
          presentLine.appendChild(none);
        }
        diagBox.appendChild(presentLine);

        const missingKeys = Array.isArray(d.missingKeys) ? d.missingKeys : [];
        if (missingKeys.length) {
          const missingLine = document.createElement('div');
          missingLine.className = 'auth-diag-line';
          missingLine.textContent = `不足キー: ${missingKeys.join(', ')}`;
          diagBox.appendChild(missingLine);
        }
      } else {
        const empty = document.createElement('div');
        empty.className = 'auth-diag-line';
        empty.textContent = 'Cookie なし';
        diagBox.appendChild(empty);
      }
    };

    window.lunar.authGetStatus().then(renderAuthState).catch(() => {
      authStatusText.textContent = '状態取得エラー';
    });

    logoutBtn.addEventListener('click', async () => {
      const res = await window.lunar.authLogout().catch(() => null);
      if (typeof invalidatePageCache === 'function') invalidatePageCache();
      renderAuthState(res);
    });

    // Tier 1: Browser 1-click import (desktop only)
    const browserRow = row(authGroup, '1. ブラウザから自動読込');
    browserRow.classList.add('desktop-only-setting');
    const browserSelect = createGlassSelect({
      options: ['firefox', 'chromium', 'chrome', 'brave', 'vivaldi', 'edge'].map((b) => ({ value: b, label: b })),
      value: 'firefox',
      ariaLabel: 'ブラウザ選択',
      className: 'compact'
    });
    const browserBtn = document.createElement('button');
    browserBtn.type = 'button';
    browserBtn.className = 'chip active';
    browserBtn.textContent = '読込';
    browserBtn.addEventListener('click', async () => {
      const selected = browserSelect.getValue();
      browserBtn.disabled = true;
      authStatusText.textContent = `${selected} から取得中...`;
      const res = await window.lunar.authImportBrowser(selected).catch((e) => ({ ok: false, error: String(e) }));
      browserBtn.disabled = false;
      if (res && res.ok) {
        if (typeof invalidatePageCache === 'function') invalidatePageCache();
        renderAuthState(res.status);
      }
      else authStatusText.textContent = `エラー: ${(res && res.error) || '読込失敗'}`;
    });
    browserRow.append(browserSelect.el, browserBtn);

    // Tier 2a: cookies.txt file path (desktop only)
    const fileRow = row(authGroup, '2a. cookies.txt ファイル');
    fileRow.classList.add('desktop-only-setting');
    const fileInput = document.createElement('input');
    fileInput.type = 'text';
    fileInput.className = 'chip';
    fileInput.style.minWidth = '200px';
    fileInput.placeholder = '/path/to/cookies.txt';
    const fileBtn = document.createElement('button');
    fileBtn.type = 'button';
    fileBtn.className = 'chip';
    fileBtn.textContent = '読込';
    fileBtn.addEventListener('click', async () => {
      if (!fileInput.value.trim()) return;
      fileBtn.disabled = true;
      const res = await window.lunar.authImportFile(fileInput.value.trim()).catch((e) => ({ ok: false, error: String(e) }));
      fileBtn.disabled = false;
      if (res && res.ok) {
        if (typeof invalidatePageCache === 'function') invalidatePageCache();
        renderAuthState(res.status);
      }
      else authStatusText.textContent = `エラー: ${(res && res.error) || '読込失敗'}`;
    });
    fileRow.append(fileInput, fileBtn);

    // Tier 2b: Cookie header paste
    const hdrRow = row(authGroup, document.body.classList.contains('is-mobile') ? 'Cookie ヘッダー貼付（手動）' : '2b. Cookie ヘッダー貼付');
    const hdrInput = document.createElement('input');
    hdrInput.type = 'password';
    hdrInput.className = 'chip';
    hdrInput.style.minWidth = '200px';
    hdrInput.placeholder = 'SAPISID=...; __Secure-1PSID=...';
    const hdrBtn = document.createElement('button');
    hdrBtn.type = 'button';
    hdrBtn.className = 'chip';
    hdrBtn.textContent = '適用';
    hdrBtn.addEventListener('click', async () => {
      if (!hdrInput.value.trim()) return;
      hdrBtn.disabled = true;
      const res = await window.lunar.authImportHeader(hdrInput.value).catch((e) => ({ ok: false, error: String(e) }));
      hdrInput.value = '';
      hdrBtn.disabled = false;
      if (res && res.ok) {
        if (typeof invalidatePageCache === 'function') invalidatePageCache();
        renderAuthState(res.status);
      }
      else authStatusText.textContent = `エラー: ${(res && res.error) || '適用失敗'}`;
    });
    hdrRow.append(hdrInput, hdrBtn);

    // Tier 3: In-app WebView login subwindow / Android LoginActivity
    const isMobileAuth = document.body.classList.contains('is-mobile');
    const wvRow = row(authGroup, isMobileAuth ? 'アプリ内ログイン (YouTube Music)' : '3. アプリ内ログイン (WebKitGTK)');
    const openWvBtn = document.createElement('button');
    openWvBtn.type = 'button';
    openWvBtn.className = 'chip active';
    openWvBtn.textContent = 'ログイン画面を開く';
    openWvBtn.addEventListener('click', async () => {
      const res = await window.lunar.authOpenLoginWindow().catch((e) => ({ ok: false, error: String(e) }));
      if (res && res.ok) authStatusText.textContent = 'ログイン完了後に自動で同期されます（手動の「Cookie を同期」も使用可）';
      else authStatusText.textContent = `エラー: ${(res && res.error) || 'ウィンドウを開けません'}`;
    });
    const syncWvBtn = document.createElement('button');
    syncWvBtn.type = 'button';
    syncWvBtn.className = 'chip';
    syncWvBtn.textContent = 'Cookie を同期';
    syncWvBtn.addEventListener('click', async () => {
      syncWvBtn.disabled = true;
      const res = await window.lunar.authSyncLoginWindow().catch((e) => ({ ok: false, error: String(e) }));
      syncWvBtn.disabled = false;
      if (res && res.ok) {
        if (typeof invalidatePageCache === 'function') invalidatePageCache();
        renderAuthState(res.status);
      }
      else authStatusText.textContent = `エラー: ${(res && res.error) || '同期失敗'}`;
    });
    wvRow.append(openWvBtn, syncWvBtn);
  }
}
