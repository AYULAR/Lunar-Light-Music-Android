import { fmt, fmtSpeed, fmtSemis, setText } from './utils.js';

const SPEEDS = [1, 1.25, 1.5, 2, 0.5, 0.75];

export function createPlayerControls(deps) {
  const {
    els,
    prevBtnEl,
    nextBtnEl,
    openModal,
    closeModal,
    modalStatus,
    fieldRow,
    actionRow,
    modalButton,
    getCurrentSettings,
    mergeSettings,
    getCurrentVideoId,
    getCurrentTitleText,
    getCurrentArtwork,
    getDuration,
    getCurrentTimeSec,
    setCurrentTimeSec,
    setLastStateAt,
    setMiniSeekPct,
    optimisticPlay,
    cycleRepeatOptimistic,
    showToast,
    getPanelType,
    getQueuePanel,
    isPlaying
  } = deps;

  let abLoop = null;
  let seeking = false;
  let seekWasPlaying = false;
  let seekResumeTimer = 0;
  let seekVideoId = '';
  let pitchSemitones = 0;
  let currentPlaybackRate = 1;
  let pendingPlaybackRate = null;
  let speedSeq = 0;
  let speedChain = Promise.resolve();
  let sleepTimerState = null;
  let downloadStatusTimer = null;

  function getCurrentPlaybackRate() {
    return (pendingPlaybackRate && pendingPlaybackRate.value) || currentPlaybackRate || 1;
  }

  function setSpeedBtnText(text) {
    if (!els.speedBtn) return;
    const label = els.speedBtn.querySelector('#speedBtnLabel');
    setText(label || els.speedBtn, text);
  }

  function applySpeedSetting(rate) {
    const r = Number(rate);
    if (!Number.isFinite(r) || r < 0.5 || r > 2.0) return;
    if (pendingPlaybackRate) {
      if (Math.abs(r - pendingPlaybackRate.value) < 0.005) {
        if (!pendingPlaybackRate.inFlight) pendingPlaybackRate = null;
      } else if (pendingPlaybackRate.inFlight || Date.now() - pendingPlaybackRate.at < 5000) {
        return;
      } else {
        pendingPlaybackRate = null;
      }
    }
    currentPlaybackRate = r;
    setSpeedBtnText(fmtSpeed(r));
  }

  function setSpeedOptimistic(rate) {
    const r = Math.min(2.0, Math.max(0.5, Number(rate) || 1));
    const seq = ++speedSeq;
    currentPlaybackRate = r;
    pendingPlaybackRate = { value: r, at: Date.now(), seq, inFlight: true };
    setSpeedBtnText(fmtSpeed(r));
    mergeSettings({ playbackRate: r });
    speedChain = speedChain
      .catch(() => {})
      .then(() => {
        if (seq !== speedSeq) return null;
        return window.lunar.setSpeed(r);
      })
      .then(() => {
        if (pendingPlaybackRate && pendingPlaybackRate.seq === seq) {
          pendingPlaybackRate.inFlight = false;
          pendingPlaybackRate.at = Date.now();
        }
      })
      .catch(() => {
        if (pendingPlaybackRate && pendingPlaybackRate.seq === seq) {
          pendingPlaybackRate = null;
        }
      });
    return speedChain;
  }

  function isSeeking() {
    return seeking;
  }

  function getABLoop() {
    return abLoop;
  }

  let lastSeekFill = '';
  function updateSeekFill(pct) {
    const duration = getDuration();
    let bg;
    if (abLoop && duration > 0) {
      const aPct = Math.min(100, Math.max(0, (abLoop.a / duration) * 100));
      const bPct = abLoop.b != null ? Math.min(100, Math.max(0, (abLoop.b / duration) * 100)) : 100;
      const clampPct = Math.min(100, Math.max(0, pct));
      const segColor = document.body.classList.contains('light') ? 'rgba(var(--accent-rgb),.65)' : 'rgba(var(--accent-rgb),.45)';
      const pts = [...new Set([0, 100, clampPct, aPct, bPct])].sort((x, y) => x - y);
      const stops = [];
      for (let i = 0; i < pts.length - 1; i++) {
        const from = pts[i];
        const to = pts[i + 1];
        const mid = (from + to) / 2;
        const color = mid <= clampPct ? 'var(--accent)'
          : (mid >= aPct && mid <= bPct ? segColor : 'var(--seek-track)');
        stops.push(`${color} ${from}% ${to}%`);
      }
      bg = `linear-gradient(90deg, ${stops.join(', ')})`;
    } else {
      bg = `linear-gradient(90deg, var(--accent) ${pct}%, var(--seek-track) ${pct}%)`;
    }
    if (bg === lastSeekFill) return;
    lastSeekFill = bg;
    els.seek.style.setProperty('--seek-fill', bg);
  }

  function setDownloadStatus(text, { autoClear = false } = {}) {
    const st = els.downloadStatus;
    if (!st) return;
    if (downloadStatusTimer) {
      clearTimeout(downloadStatusTimer);
      downloadStatusTimer = null;
    }
    st.textContent = text;
    if (autoClear && text) {
      downloadStatusTimer = setTimeout(() => {
        downloadStatusTimer = null;
        if (els.downloadStatus) els.downloadStatus.textContent = '';
      }, 5000);
    }
  }

  async function copyTextToClipboard(text) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      try {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.setAttribute('readonly', '');
        ta.style.cssText = 'position:fixed;left:-9999px;top:0;opacity:0;font-size:16px;';
        document.body.appendChild(ta);
        ta.select();
        const ok = document.execCommand('copy');
        ta.remove();
        return ok;
      } catch {
        return false;
      }
    }
  }

  /// Mobile hands the link to the system share sheet (which offers copying too);
  /// desktop, or a failed sheet, copies it.
  async function shareLink({ url, title, artwork, toastFailure = true }) {
    if (document.body.classList.contains('is-mobile')) {
      try {
        await window.lunar.shareLink(url, title);
        return;
      } catch { /* fall through to copying */ }
    }
    const ok = await copyTextToClipboard(url);
    setDownloadStatus(ok ? 'リンクをコピーしました' : 'コピーできませんでした', { autoClear: ok });
    if (!ok && !toastFailure) return;
    showToast({
      title: ok ? 'リンクをコピーしました' : 'コピーできませんでした',
      artist: title || '',
      artwork: artwork || ''
    });
  }

  async function shareCurrentLink() {
    const videoId = getCurrentVideoId();
    if (!videoId) {
      setDownloadStatus('曲を選んでください');
      return;
    }
    await shareLink({
      url: `https://music.youtube.com/watch?v=${videoId}`,
      title: getCurrentTitleText(),
      artwork: getCurrentArtwork(),
      toastFailure: false
    });
  }

  function refreshABBtn() {
    const b = els.abLoopBtn;
    const label = els.abLoopLabel;
    if (!b) return;
    if (!abLoop) {
      if (label) { label.textContent = ''; label.hidden = true; }
      b.classList.remove('on');
      b.title = 'A-Bリピート';
      return;
    }
    b.classList.add('on');
    if (abLoop.b == null) {
      if (label) { label.textContent = `A ${fmt(abLoop.a)}`; label.hidden = false; }
      b.title = `A-Bリピート: A=${fmt(abLoop.a)}（もう一度押してBを設定）`;
    } else {
      if (label) { label.textContent = `${fmt(abLoop.a)}–${fmt(abLoop.b)}`; label.hidden = false; }
      b.title = `A-Bリピート: ${fmt(abLoop.a)}–${fmt(abLoop.b)}（クリックで解除）`;
    }
  }

  function clearABLoop(reason) {
    if (!abLoop) return;
    abLoop = null;
    window.lunar.setABLoop(null).catch(() => {});
    refreshABBtn();
    const duration = getDuration();
    updateSeekFill(duration > 0 ? (getCurrentTimeSec() / duration) * 100 : 0);
    if (reason) setDownloadStatus(reason, { autoClear: true });
  }

  function checkABLoopOnSeek(target) {
    if (abLoop && abLoop.b != null && (target < abLoop.a || target > abLoop.b)) {
      clearABLoop('シークしたためA-Bリピートを解除しました');
    }
  }

  function onABLoopClicked() {
    if (!getCurrentVideoId()) {
      setDownloadStatus('曲を選んでください');
      return;
    }
    const now = getCurrentTimeSec() || 0;
    const duration = getDuration();
    if (!abLoop) {
      abLoop = { a: now, b: null };
      refreshABBtn();
      updateSeekFill(duration > 0 ? (now / duration) * 100 : 0);
      setDownloadStatus(`Aを設定しました: ${fmt(now)}（もう一度押してBを設定）`, { autoClear: true });
      return;
    }
    if (abLoop.b == null) {
      if (now <= abLoop.a + 2) {
        // Pressing again while still at (nearly) the A position cancels
        // the pending A instead of setting a micro-loop B.
        clearABLoop('A-Bリピートを解除しました');
        return;
      }
      abLoop.b = now;
      window.lunar.setABLoop({ a: abLoop.a, b: abLoop.b }).catch(() => {});
      refreshABBtn();
      updateSeekFill(duration > 0 ? (now / duration) * 100 : 0);
      setDownloadStatus(`A-Bリピート: ${fmt(abLoop.a)}–${fmt(abLoop.b)}`, { autoClear: true });
      return;
    }
    clearABLoop('A-Bリピートを解除しました');
  }

  function refreshPitchBtn() {
    const b = els.pitchBtn;
    const label = els.pitchBtnLabel;
    if (!b) return;
    b.classList.toggle('on', pitchSemitones !== 0);
    if (label) {
      label.textContent = pitchSemitones !== 0 ? fmtSemis(pitchSemitones) : '';
      label.hidden = pitchSemitones === 0;
    }
    b.title = pitchSemitones !== 0 ? `音程（キー変更）: ${fmtSemis(pitchSemitones)}半音` : '音程（キー変更）';
  }

  function applyPitchSettings(st) {
    pitchSemitones = st && isFinite(Number(st.pitchSemitones)) ? Math.round(Number(st.pitchSemitones)) : 0;
    refreshPitchBtn();
  }

  function setPitchSemitones(v) {
    const val = Math.max(-12, Math.min(12, Math.round(Number(v) || 0)));
    pitchSemitones = val;
    const currentSettings = getCurrentSettings();
    if (currentSettings) currentSettings.pitchSemitones = val;
    window.lunar.setPitch(val).catch(() => {});
    refreshPitchBtn();
    return val;
  }

  function openPitchModal() {
    openModal('音程（キー変更）');
    const status = modalStatus(els.modalBody, '');
    const readout = document.createElement('div');
    readout.className = 'pitch-readout';
    els.modalBody.appendChild(readout);
    const renderReadout = () => {
      readout.textContent = pitchSemitones === 0 ? '±0（原曲）' : `${fmtSemis(pitchSemitones)}半音`;
    };
    renderReadout();
    const slider = document.createElement('input');
    slider.type = 'range';
    slider.min = '-12';
    slider.max = '12';
    slider.step = '1';
    slider.value = String(pitchSemitones);
    slider.className = 'pitch-slider';
    slider.setAttribute('aria-label', '音程（半音）');
    slider.addEventListener('input', () => {
      const next = Math.round(parseFloat(slider.value));
      if (next !== pitchSemitones) {
        setPitchSemitones(next);
      } else {
        refreshPitchBtn();
      }
      renderReadout();
    });
    slider.addEventListener('change', () => {
      setPitchSemitones(parseFloat(slider.value));
      renderReadout();
      status.textContent = pitchSemitones === 0 ? '原曲に戻しました' : `音程を ${fmtSemis(pitchSemitones)}半音に設定しました`;
    });
    fieldRow(els.modalBody, '音程（半音）', slider);
    const presets = document.createElement('div');
    presets.className = 'pitch-presets';
    for (const v of [-2, -1, 0, 1, 2]) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'chip';
      b.textContent = v === 0 ? '原曲' : fmtSemis(v);
      b.addEventListener('click', () => {
        slider.value = String(v);
        setPitchSemitones(v);
        renderReadout();
        status.textContent = v === 0 ? '原曲に戻しました' : `音程を ${fmtSemis(v)}半音に設定しました`;
      });
      presets.appendChild(b);
    }
    els.modalBody.appendChild(presets);
    const formantRow = document.createElement('label');
    formantRow.style.cssText = 'display:flex;align-items:center;justify-content:center;gap:8px;margin:12px 0 6px;font-size:13px;color:var(--fg);cursor:pointer;';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    const currentSettings = getCurrentSettings();
    cb.checked = Boolean(currentSettings && currentSettings.pitchPreserveFormant);
    cb.style.accentColor = 'var(--accent)';
    const cbLabel = document.createElement('span');
    cbLabel.textContent = '声質を保つ（フォルマント補正）';
    cb.addEventListener('change', () => {
      const enabled = cb.checked;
      mergeSettings({ pitchPreserveFormant: enabled });
      window.lunar.setSettings({ pitchPreserveFormant: enabled }).then((st) => { mergeSettings(st); }).catch(() => {});
      status.textContent = enabled ? 'フォルマント補正を有効にしました' : 'フォルマント補正を無効にしました';
    });
    formantRow.append(cb, cbLabel);
    els.modalBody.appendChild(formantRow);
    const note = document.createElement('p');
    note.className = 'modal-status';
    note.textContent = '音質を保ちながらリアルタイムでキーを変更します。ボーカルの声質変化を抑えたい場合はフォルマント補正をオンにしてください。';
    els.modalBody.appendChild(note);
    const actions = actionRow(els.modalBody);
    modalButton(actions, '閉じる', 'primary', () => closeModal());
  }

  function refreshSleepBtn() {
    const b = els.sleepBtn;
    if (!b) return;
    const label = els.sleepBtnLabel;
    if (!sleepTimerState) {
      if (label) { label.textContent = ''; label.hidden = true; }
      b.classList.remove('on');
      b.title = 'スリープタイマー';
      return;
    }
    b.classList.add('on');
    if (sleepTimerState.mode === 'trackEnd') {
      if (label) { label.textContent = '曲の終わりまで'; label.hidden = false; }
      b.title = 'スリープタイマー（曲の終わりまで）';
    } else {
      const s = Math.max(0, Math.ceil((sleepTimerState.deadline - Date.now()) / 1000));
      const text = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
      if (label) { label.textContent = text; label.hidden = false; }
      b.title = `スリープタイマー（あと ${text}）`;
    }
  }

  function openSleepModal() {
    openModal('スリープタイマー');
    const body = els.modalBody;
    const mkRow = (label, fn) => {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = 'playlist-picker-row';
      const name = document.createElement('span');
      name.textContent = label;
      row.appendChild(name);
      row.addEventListener('click', async () => {
        sleepTimerState = await fn();
        refreshSleepBtn();
        closeModal();
      });
      body.appendChild(row);
    };
    for (const mins of [15, 30, 45, 60, 90]) {
      mkRow(`${mins}分`, () => window.lunar.setSleepTimerMinutes(mins));
    }
    mkRow('この曲の終わりまで', () => window.lunar.setSleepTimerTrackEnd());
    const actions = actionRow(body);
    if (sleepTimerState) {
      modalButton(actions, 'タイマーを解除', 'danger', async () => {
        sleepTimerState = await window.lunar.clearSleepTimer();
        refreshSleepBtn();
        closeModal();
      });
    }
    modalButton(actions, '閉じる', '', () => closeModal());
  }

  async function playNextAction() {
    const r = await window.lunar.next().catch(() => null);
    if (r && r.custom && r.item) {
      optimisticPlay(r.item);
      const qp = getQueuePanel();
      if (qp) {
        qp.requestScrollToCurrent();
        if (getPanelType() === 'queue') qp.renderContent();
      }
    }
  }

  function optimisticToggle() {
    document.body.classList.toggle('playing');
    window.lunar.toggle();
  }

  async function prevAction() {
    const r = await window.lunar.prev().catch(() => null);
    if (r && r.custom && r.item) optimisticPlay(r.item);
  }

  function bindVolumeWheel(el) {
    if (!el) return;
    el.addEventListener('wheel', (e) => {
      e.preventDefault();
      const step = e.deltaY < 0 ? 2 : -2;
      el.value = Math.max(0, Math.min(100, Number(el.value) + step));
      el.dispatchEvent(new Event('input', { bubbles: true }));
    }, { passive: false });
  }

  function togglePlayerMoreMenu(forceOpen) {
    if (!els.playerMoreMenu || !els.playerMoreBtn) return;
    const open = typeof forceOpen === 'boolean' ? forceOpen : els.playerMoreMenu.hidden;
    els.playerMoreMenu.hidden = !open;
    els.playerMoreBtn.setAttribute('aria-expanded', String(open));
  }

  function bindEvents() {
    els.playBtn.addEventListener('click', () => optimisticToggle());
    els.miniPlay.addEventListener('click', (e) => { e.stopPropagation(); optimisticToggle(); });
    els.miniPrev.addEventListener('click', (e) => { e.stopPropagation(); prevAction(); });
    els.miniNext.addEventListener('click', (e) => { e.stopPropagation(); playNextAction(); });
    if (nextBtnEl) nextBtnEl.addEventListener('click', () => playNextAction());
    if (prevBtnEl) prevBtnEl.addEventListener('click', () => prevAction());

    els.likeBtn.addEventListener('click', () => window.lunar.like());
    els.barLike.addEventListener('click', () => window.lunar.like());

    els.shuffleBtn.addEventListener('click', () => window.lunar.shuffle());
    els.barShuffle.addEventListener('click', () => window.lunar.shuffle());
    els.repeatBtn.addEventListener('click', () => cycleRepeatOptimistic());
    els.barRepeat.addEventListener('click', () => cycleRepeatOptimistic());

    els.speedBtn.addEventListener('click', () => {
      const currentSettings = getCurrentSettings();
      const cur = (pendingPlaybackRate && pendingPlaybackRate.value) || currentPlaybackRate || (currentSettings && currentSettings.playbackRate) || 1;
      const curIdx = SPEEDS.findIndex((v) => Math.abs(v - cur) < 0.001);
      const next = SPEEDS[(curIdx + 1) % SPEEDS.length];
      setSpeedOptimistic(next);
    });

    els.abLoopBtn.addEventListener('click', () => onABLoopClicked());
    els.pitchBtn.addEventListener('click', () => { togglePlayerMoreMenu(false); openPitchModal(); });
    els.sleepBtn.addEventListener('click', () => { togglePlayerMoreMenu(false); openSleepModal(); });

    setInterval(() => {
      if (document.hidden) return;
      if (sleepTimerState && sleepTimerState.mode === 'minutes') refreshSleepBtn();
    }, 500);
    window.lunar.onSleepTimer((s) => {
      sleepTimerState = s || null;
      refreshSleepBtn();
    });

    els.barVolume.addEventListener('input', () => {
      els.volume.value = els.barVolume.value;
      window.lunar.volume(els.barVolume.value / 100);
    });
    els.volume.addEventListener('input', () => {
      els.barVolume.value = els.volume.value;
      window.lunar.volume(els.volume.value / 100);
    });
    document.querySelectorAll('.volume svg.icon').forEach((icon) => {
      icon.setAttribute('title', 'ミュート切替');
      icon.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        window.lunar.mute();
      });
    });
    bindVolumeWheel(els.volume);
    bindVolumeWheel(els.barVolume);

    let seekStartVal = null;
    const endSeekDrag = (commit = true) => {
      if (seekResumeTimer) {
        clearTimeout(seekResumeTimer);
        seekResumeTimer = 0;
      }
      const sameTrack = !seekVideoId || seekVideoId === getCurrentVideoId();
      if (commit && seeking && seekWasPlaying && sameTrack) {
        window.lunar.setPaused(false);
      }
      seekWasPlaying = false;
      seekVideoId = '';
      seeking = false;
    };
    els.seek.addEventListener('pointerdown', (e) => {
      if (e.button !== undefined && e.button !== 0) return;
      if (seekResumeTimer) {
        clearTimeout(seekResumeTimer);
        seekResumeTimer = 0;
      }
      seeking = true;
      seekStartVal = els.seek.value;
      seekVideoId = getCurrentVideoId() || '';
      // Scrubbing with audio still running sounds wrong: pause while the
      // drag is in progress and resume on release (only if it was playing).
      seekWasPlaying = typeof isPlaying === 'function'
        ? !!isPlaying()
        : document.body.classList.contains('playing');
      if (seekWasPlaying) window.lunar.setPaused(true);
    });
    els.seek.addEventListener('pointerup', () => {
      if (els.seek.value === seekStartVal) {
        // No value change committed: 'change' will not fire, resume now.
        endSeekDrag(true);
      } else {
        // 'change' (which seeks) fires right after; resume there. Fallback
        // in case it never arrives — endSeekDrag is idempotent.
        if (seekResumeTimer) clearTimeout(seekResumeTimer);
        seekResumeTimer = setTimeout(() => endSeekDrag(true), 200);
      }
    });
    els.seek.addEventListener('pointercancel', () => endSeekDrag(true));
    window.addEventListener('pointerup', (e) => {
      if (e.target === els.seek) return;
      if (seeking) endSeekDrag(true);
    });
    window.addEventListener('pointercancel', (e) => {
      if (e.target === els.seek) return;
      if (seeking) endSeekDrag(true);
    });
    els.seek.addEventListener('input', () => {
      const pct = els.seek.value / 10;
      els.curTime.textContent = fmt((pct / 100) * getDuration());
      updateSeekFill(pct);
    });
    els.seek.addEventListener('change', () => {
      if (seekResumeTimer) {
        clearTimeout(seekResumeTimer);
        seekResumeTimer = 0;
      }
      const target = (els.seek.value / 1000) * getDuration();
      checkABLoopOnSeek(target);
      setCurrentTimeSec(target);
      setLastStateAt(Date.now());
      const shouldResume = seekWasPlaying && (!seekVideoId || seekVideoId === getCurrentVideoId());
      seekWasPlaying = false;
      seekVideoId = '';
      seeking = false;
      Promise.resolve(window.lunar.seek(target))
        .catch(() => {})
        .finally(() => { if (shouldResume) window.lunar.setPaused(false); });
    });

    els.shareBtn.addEventListener('click', () => {
      togglePlayerMoreMenu(false);
      shareCurrentLink();
    });

    els.playerDownloadBtn.addEventListener('click', async () => {
      togglePlayerMoreMenu(false);
      if (!getCurrentVideoId()) {
        setDownloadStatus('曲を選んでください');
        return;
      }
      els.playerDownloadBtn.disabled = true;
      setDownloadStatus('ダウンロードを開始しています…');
      const res = await window.lunar.downloadCurrent().catch((err) => ({ ok: false, error: err.message }));
      els.playerDownloadBtn.disabled = false;
      setDownloadStatus(res.ok
        ? `保存しました: ${res.path || res.dir || ''}`
        : `ダウンロード失敗: ${res.error || '不明なエラー'}`, { autoClear: res.ok });
    });
    window.lunar.onDownloadProgress((p) => {
      if (p < 100) setDownloadStatus(`ダウンロード中… ${Math.round(p)}%`);
    });

    if (els.playerMoreBtn && els.playerMoreMenu) {
      els.playerMoreBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        togglePlayerMoreMenu();
      });
      document.addEventListener('click', (e) => {
        if (!els.playerMoreMenu.hidden && !els.playerMoreMenu.contains(e.target) && !els.playerMoreBtn.contains(e.target)) {
          if (document.body.classList.contains('is-mobile')) {
            e.preventDefault();
            e.stopPropagation();
          }
          togglePlayerMoreMenu(false);
        }
      }, true);
    }
  }

  function resetSeekDrag() {
    if (seekResumeTimer) {
      clearTimeout(seekResumeTimer);
      seekResumeTimer = 0;
    }
    seekWasPlaying = false;
    seekVideoId = '';
    seeking = false;
  }

  return {
    bindEvents,
    isSeeking,
    resetSeekDrag,
    getABLoop,
    updateSeekFill,
    clearABLoop,
    checkABLoopOnSeek,
    onABLoopClicked,
    applyPitchSettings,
    applySpeedSetting,
    getCurrentPlaybackRate,
    setSpeedOptimistic,
    setPitchSemitones,
    openPitchModal,
    setDownloadStatus,
    copyTextToClipboard,
    shareLink,
    shareCurrentLink,
    playNextAction,
    prevAction,
    optimisticToggle,
    togglePlayerMoreMenu
  };
}
