/**
 * Lightweight touch gesture controller for mobile viewports.
 * All listeners are strictly passive or narrowly scoped and only activate
 * when `body.is-mobile` is present or the viewport is <= 640px.
 */
export function installMobileGestures({
  openExpanded,
  closeExpanded,
  closeSidePanel,
  nextTrack,
  prevTrack,
  seekBy,
} = {}) {
  const isMobileLike = () =>
    document.body.classList.contains('is-mobile') || window.innerWidth <= 640;

  // On mobile, hoist artwork + player details into a dedicated fixed overlay sheet
  // so opening/dragging the expanded player never hides or shifts the browsing view behind it.
  let mobilePlayerSheet = document.getElementById('mobilePlayerSheet');
  if (document.body.classList.contains('is-mobile') && !mobilePlayerSheet) {
    const artStageEl = document.getElementById('artStage');
    const playerDetailsEl = document.getElementById('playerDetails');
    const vizCanvasEl = document.getElementById('vizCanvas');
    if (artStageEl && playerDetailsEl) {
      mobilePlayerSheet = document.createElement('div');
      mobilePlayerSheet.id = 'mobilePlayerSheet';
      mobilePlayerSheet.className = 'mobile-player-sheet';
      mobilePlayerSheet.setAttribute('aria-label', '再生中の曲');
      if (vizCanvasEl) mobilePlayerSheet.appendChild(vizCanvasEl);
      mobilePlayerSheet.append(artStageEl, playerDetailsEl);
      const sheetBackdrop = document.getElementById('sheetBackdrop');
      const host = (sheetBackdrop && sheetBackdrop.parentElement) || document.getElementById('mainCol') || document.getElementById('appShell') || document.body;
      if (sheetBackdrop && sheetBackdrop.parentElement === host) {
        host.insertBefore(mobilePlayerSheet, sheetBackdrop);
      } else {
        host.appendChild(mobilePlayerSheet);
      }
    }
  }

  const suppressNextClick = (ms = 90) => {
    const handler = (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
    };
    document.addEventListener('click', handler, true);
    setTimeout(() => document.removeEventListener('click', handler, true), ms);
  };

  // 1. Mini-player swipe up -> open expanded Now Playing, swipe left/right -> next / prev
  const miniPlayer = document.getElementById('miniPlayer');
  if (miniPlayer && (typeof openExpanded === 'function' || typeof nextTrack === 'function' || typeof prevTrack === 'function')) {
    let startX = 0;
    let startY = 0;
    let curDx = 0;
    let curDy = 0;
    let prevDy = 0;
    let prevAt = 0;
    let velocityY = 0;
    let mode = null; // null | 'open' | 'skip' | 'ignore'
    let resetTimer = null;

    const resetMini = (animate) => {
      if (resetTimer) { clearTimeout(resetTimer); resetTimer = null; }
      miniPlayer.style.transition = animate ? 'transform .22s cubic-bezier(.22, 1, .36, 1)' : '';
      miniPlayer.style.transform = '';
      if (animate) {
        resetTimer = setTimeout(() => {
          resetTimer = null;
          miniPlayer.style.transition = '';
        }, 235);
      }
    };

    // Swiping up drags the player sheet itself. The sheet starts at the mini player and
    // stays under the finger; the mini player rides along on its top edge and fades into it,
    // the tab bar slides away below, and the page is cut off where the sheet covers it.
    const sheet = document.getElementById('mobilePlayerSheet');
    const tabBar = document.getElementById('sidebar');
    const pageEls = ['toolbar', 'playerView'].map((id) => document.getElementById(id)).filter(Boolean);
    const dragEls = [sheet, miniPlayer, tabBar, ...pageEls].filter(Boolean);
    const clamp01 = (v) => Math.min(1, Math.max(0, v));
    let openRaf = 0;
    let settleTimer = null;
    let miniTop = 0;
    let pageBoxes = [];
    const openProgress = () => clamp01(-curDy / Math.max(1, miniTop));
    const drawOpen = (p) => {
      const vh = window.innerHeight;
      const top = miniTop * (1 - p);
      sheet.style.transform = `translate3d(0, ${top}px, 0)`;
      sheet.style.opacity = String(clamp01((p - 0.04) / 0.26));
      miniPlayer.style.transform = `translate3d(0, ${top - miniTop}px, 0)`;
      miniPlayer.style.opacity = String(1 - clamp01((p - 0.04) / 0.2));
      if (tabBar) {
        tabBar.style.transform = `translate3d(0, ${clamp01(p / 0.3) * 100}%, 0)`;
        tabBar.style.opacity = String(1 - clamp01(p / 0.3));
      }
      // The cut starts at the bottom of the screen and catches up with the sheet, so
      // nothing around the mini player blinks out on the first pixels.
      const cut = top + (vh - miniTop) * (1 - clamp01(p / 0.15));
      pageEls.forEach((el, i) => {
        el.style.clipPath = `inset(0 0 ${Math.max(0, pageBoxes[i].bottom - cut)}px 0)`;
        el.style.opacity = String(1 - 0.6 * p);
      });
    };
    const applyOpenFrame = () => {
      openRaf = 0;
      if (mode === 'open' && sheet) drawOpen(openProgress());
    };
    const finishSettle = () => {
      if (!settleTimer) return;
      clearTimeout(settleTimer.id);
      const { opened } = settleTimer;
      settleTimer = null;
      for (const el of dragEls) {
        el.style.transition = '';
        el.style.transform = '';
        el.style.opacity = '';
        el.style.clipPath = '';
      }
      document.body.classList.remove('dragging-player', 'drag-opening');
      if (opened) openExpanded();
      else closeExpanded({ instant: true });
    };
    const beginOpenDrag = () => {
      if (!sheet) return;
      miniTop = miniPlayer.getBoundingClientRect().top;
      pageBoxes = pageEls.map((el) => el.getBoundingClientRect());
      for (const el of dragEls) el.style.transition = 'none';
      document.body.classList.add('dragging-player', 'drag-opening');
      openExpanded({ dragging: true });
      drawOpen(0);
    };
    const settleOpenDrag = (opened) => {
      if (openRaf) { cancelAnimationFrame(openRaf); openRaf = 0; }
      if (!sheet) { if (opened) openExpanded(); return; }
      const ease = '.3s cubic-bezier(.22, 1, .36, 1)';
      for (const el of dragEls) el.style.transition = `transform ${ease}, opacity ${ease}, clip-path ${ease}`;
      drawOpen(opened ? 1 : 0);
      settleTimer = { opened, id: setTimeout(finishSettle, 310) };
    };
    // A new touch during the settle lands on the finished state.
    document.addEventListener('touchstart', finishSettle, { passive: true, capture: true });

    miniPlayer.addEventListener('touchstart', (e) => {
      if (!isMobileLike() || !document.body.classList.contains('browsing')) return;
      if (e.touches.length !== 1) return;
      if (e.target.closest('#barSeek, button.play-btn, #miniPrev, #miniNext')) {
        mode = 'ignore';
        return;
      }
      if (resetTimer) { clearTimeout(resetTimer); resetTimer = null; }
      startX = e.touches[0].clientX;
      startY = e.touches[0].clientY;
      curDx = 0;
      curDy = 0;
      prevDy = 0;
      prevAt = performance.now();
      velocityY = 0;
      mode = null;
      miniPlayer.style.transition = '';
    }, { passive: true });

    miniPlayer.addEventListener('touchmove', (e) => {
      if (mode === 'ignore' || !isMobileLike() || !document.body.classList.contains('browsing')) return;
      if (e.touches.length !== 1) return;
      const dx = e.touches[0].clientX - startX;
      const dy = e.touches[0].clientY - startY;
      if (mode === null) {
        if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return;
        if (dy < -8 && Math.abs(dy) > Math.abs(dx) * 1.15 && typeof openExpanded === 'function') {
          mode = 'open';
          beginOpenDrag();
          // Count from here, or the sheet would jump by the distance it took to tell a swipe.
          startY = e.touches[0].clientY;
          prevAt = performance.now();
          return;
        } else if (Math.abs(dx) > 12 && Math.abs(dx) > Math.abs(dy) * 1.3 && (typeof nextTrack === 'function' || typeof prevTrack === 'function')) {
          mode = 'skip';
        } else {
          mode = 'ignore';
          return;
        }
      }
      if (mode === 'open') {
        e.preventDefault();
        const now = performance.now();
        const dt = Math.max(1, now - prevAt);
        // Positive when moving upward; averaged so one uneven touch event can't decide the release.
        velocityY = velocityY * 0.4 + ((prevDy - dy) / dt) * 0.6;
        prevDy = dy;
        prevAt = now;
        curDy = dy;
        if (!openRaf) openRaf = requestAnimationFrame(applyOpenFrame);
      } else if (mode === 'skip') {
        e.preventDefault();
        curDx = dx;
        const slide = Math.max(-72, Math.min(72, dx * 0.45));
        miniPlayer.style.transform = `translate3d(${slide}px, 0, 0)`;
      }
    }, { passive: false });

    const finishMini = () => {
      const m = mode;
      const dx = curDx;
      const dy = curDy;
      const vy = velocityY;
      mode = null;
      curDx = 0;
      curDy = 0;
      velocityY = 0;
      if (m === 'open') {
        // A flick decides by direction; a slow release goes to the nearer side.
        const speed = performance.now() - prevAt > 80 ? 0 : vy;
        const opened = Math.abs(speed) > 0.3 ? speed > 0 : -dy > miniTop * 0.35;
        suppressNextClick();
        settleOpenDrag(opened);
      } else if (m === 'skip') {
        resetMini(true);
        if (dx <= -48 && typeof nextTrack === 'function') {
          suppressNextClick();
          nextTrack();
        } else if (dx >= 48 && typeof prevTrack === 'function') {
          suppressNextClick();
          prevTrack();
        }
      }
    };

    miniPlayer.addEventListener('touchend', finishMini, { passive: true });
    miniPlayer.addEventListener('touchcancel', () => {
      if (mode === 'open') settleOpenDrag(false);
      else if (mode === 'skip') resetMini(true);
      mode = null;
      curDx = 0;
      curDy = 0;
      velocityY = 0;
    }, { passive: true });
  }

  // 2. Expanded Now Playing swipe down -> close (overlay reveals page underneath via transparency)
  const playerView = document.getElementById('mobilePlayerSheet') || document.getElementById('playerView');
  if (playerView && typeof closeExpanded === 'function') {
    let startX = 0;
    let startY = 0;
    let prevDy = 0;
    let prevAt = 0;
    let curDy = 0;
    let velocity = 0;
    let mode = null; // null | 'dismiss' | 'ignore'
    let animTimer = null;
    let dragRaf = 0;

    const getBrowseEls = () =>
      ['sidebar', 'toolbar', 'playerView', 'miniPlayer']
        .map((id) => document.getElementById(id))
        .filter(Boolean);

    const cancelDragRaf = () => {
      if (dragRaf) {
        cancelAnimationFrame(dragRaf);
        dragRaf = 0;
      }
    };

    const clearPlayerStyles = () => {
      cancelDragRaf();
      if (animTimer) { clearTimeout(animTimer); animTimer = null; }
      playerView.style.transition = '';
      playerView.style.transform = '';
      playerView.style.opacity = '';
      for (const el of getBrowseEls()) {
        el.style.transition = '';
        el.style.opacity = '';
      }
      document.body.classList.remove('dragging-player');
    };

    const resetTransform = (animate) => {
      cancelDragRaf();
      if (animTimer) { clearTimeout(animTimer); animTimer = null; }
      if (animate) {
        playerView.style.transition = 'transform .24s cubic-bezier(.22, 1, .36, 1), opacity .24s cubic-bezier(.22, 1, .36, 1)';
        playerView.style.transform = 'translate3d(0, 0, 0)';
        playerView.style.opacity = '1';
        for (const el of getBrowseEls()) {
          el.style.transition = 'opacity .24s ease';
          el.style.opacity = '0';
        }
        animTimer = setTimeout(clearPlayerStyles, 250);
      } else {
        clearPlayerStyles();
      }
    };

    playerView.addEventListener('touchstart', (e) => {
      if (!isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (e.touches.length !== 1) return;
      if (e.target.closest('#seek, input, button, .player-more-menu')) {
        mode = 'ignore';
        return;
      }
      if (playerView.scrollTop > 4) {
        mode = 'ignore';
        return;
      }
      cancelDragRaf();
      if (animTimer) { clearTimeout(animTimer); animTimer = null; }
      startX = e.touches[0].clientX;
      startY = e.touches[0].clientY;
      prevDy = 0;
      prevAt = performance.now();
      curDy = 0;
      velocity = 0;
      mode = null;
      playerView.style.transition = '';
    }, { passive: true });

    const applyDragFrame = () => {
      dragRaf = 0;
      if (mode !== 'dismiss') return;
      const vh = Math.max(1, window.innerHeight);
      const progress = Math.min(1, curDy / (vh * 0.72));
      const sheetOpacity = Math.max(0.05, 1 - progress * 0.95);
      const browseOpacity = Math.min(1, progress * 1.15);
      playerView.style.transform = `translate3d(0, ${curDy}px, 0)`;
      playerView.style.opacity = String(sheetOpacity);
      for (const el of getBrowseEls()) {
        el.style.opacity = String(browseOpacity);
      }
    };

    playerView.addEventListener('touchmove', (e) => {
      if (mode === 'ignore' || !isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (e.touches.length !== 1) return;
      const dx = e.touches[0].clientX - startX;
      const dy = e.touches[0].clientY - startY;
      if (mode === null) {
        if (Math.abs(dy) < 8 && Math.abs(dx) < 8) return;
        if (dy > 0 && dy > Math.abs(dx) * 1.2 && playerView.scrollTop <= 0) {
          mode = 'dismiss';
          for (const el of getBrowseEls()) {
            el.style.transition = '';
            el.style.opacity = '0';
          }
          document.body.classList.add('dragging-player');
        } else {
          mode = 'ignore';
          return;
        }
      }
      e.preventDefault();
      const nextDy = Math.max(0, dy);
      const now = performance.now();
      const dt = Math.max(1, now - prevAt);
      velocity = (nextDy - prevDy) / dt;
      prevDy = nextDy;
      prevAt = now;
      curDy = nextDy;
      if (!dragRaf) {
        dragRaf = requestAnimationFrame(applyDragFrame);
      }
    }, { passive: false });

    const finishDismiss = () => {
      cancelDragRaf();
      if (mode !== 'dismiss') {
        mode = null;
        return;
      }
      const threshold = Math.max(88, window.innerHeight * 0.22);
      const shouldClose = curDy > threshold || (curDy > 36 && velocity > 0.42);
      mode = null;
      curDy = 0;
      velocity = 0;
      if (shouldClose) {
        suppressNextClick();
        if (animTimer) { clearTimeout(animTimer); animTimer = null; }
        playerView.style.transition = 'transform .22s cubic-bezier(.22, 1, .36, 1), opacity .22s cubic-bezier(.22, 1, .36, 1)';
        playerView.style.transform = 'translate3d(0, 100%, 0)';
        playerView.style.opacity = '0';
        for (const el of getBrowseEls()) {
          el.style.transition = 'opacity .22s ease';
          el.style.opacity = '1';
        }
        const done = () => {
          playerView.removeEventListener('transitionend', onEnd);
          clearPlayerStyles();
          closeExpanded({ instant: true });
        };
        const onEnd = (ev) => {
          if (ev.target === playerView && ev.propertyName === 'transform') done();
        };
        playerView.addEventListener('transitionend', onEnd);
        animTimer = setTimeout(done, 240);
      } else {
        resetTransform(true);
      }
    };
    playerView.addEventListener('touchend', finishDismiss, { passive: true });
    playerView.addEventListener('touchcancel', () => {
      cancelDragRaf();
      if (mode === 'dismiss') resetTransform(true);
      mode = null;
      curDy = 0;
      velocity = 0;
    }, { passive: true });
  }

  // 3. Artwork swipe left/right -> next / previous track
  const artStage = document.getElementById('artStage');
  if (artStage && (typeof nextTrack === 'function' || typeof prevTrack === 'function')) {
    let startX = 0;
    let startY = 0;
    let curDx = 0;
    let mode = null; // null | 'swipe' | 'ignore'

    const resetArt = (animate) => {
      artStage.style.transition = animate ? 'transform .2s cubic-bezier(.22, 1, .36, 1)' : '';
      artStage.style.transform = '';
      if (animate) {
        setTimeout(() => {
          if (artStage.style.transition) artStage.style.transition = '';
        }, 220);
      }
    };

    artStage.addEventListener('touchstart', (e) => {
      if (!isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (e.touches.length !== 1) return;
      startX = e.touches[0].clientX;
      startY = e.touches[0].clientY;
      curDx = 0;
      mode = null;
      artStage.style.transition = '';
    }, { passive: true });

    artStage.addEventListener('touchmove', (e) => {
      if (mode === 'ignore' || !isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (e.touches.length !== 1) return;
      const dx = e.touches[0].clientX - startX;
      const dy = e.touches[0].clientY - startY;
      if (mode === null) {
        if (Math.abs(dx) < 10 && Math.abs(dy) < 10) return;
        if (Math.abs(dx) > Math.abs(dy) * 1.3) {
          mode = 'swipe';
        } else {
          mode = 'ignore';
          return;
        }
      }
      curDx = dx;
      const clamped = Math.max(-96, Math.min(96, dx * 0.55));
      artStage.style.transform = `translate3d(${clamped}px, 0, 0)`;
    }, { passive: true });

    const finishArt = () => {
      if (mode !== 'swipe') {
        mode = null;
        return;
      }
      const dx = curDx;
      mode = null;
      curDx = 0;
      resetArt(true);
      if (dx <= -56 && typeof nextTrack === 'function') nextTrack();
      else if (dx >= 56 && typeof prevTrack === 'function') prevTrack();
    };
    artStage.addEventListener('touchend', finishArt, { passive: true });
    artStage.addEventListener('touchcancel', () => {
      if (mode === 'swipe') resetArt(true);
      mode = null;
      curDx = 0;
    }, { passive: true });
  }

  // 3b. Artwork left/right double-tap & consecutive-tap seek (-5s / +5s)
  const artFrame = document.getElementById('artFrame');
  if (artFrame && typeof seekBy === 'function') {
    const createSeekOverlay = (side) => {
      const el = document.createElement('div');
      el.className = `art-seek-overlay ${side}`;
      el.setAttribute('aria-hidden', 'true');
      el.innerHTML = side === 'left'
        ? '<svg viewBox="0 0 24 24"><path d="M11 18V6l-8.5 6 8.5 6Zm.5-6 8.5 6V6l-8.5 6Z"/></svg><span class="art-seek-label">-5秒</span>'
        : '<svg viewBox="0 0 24 24"><path d="M4 18l8.5-6L4 6v12Zm9-12v12l8.5-6L13 6Z"/></svg><span class="art-seek-label">+5秒</span>';
      artFrame.appendChild(el);
      return el;
    };
    const leftOv = createSeekOverlay('left');
    const rightOv = createSeekOverlay('right');

    let tapStartX = 0;
    let tapStartY = 0;
    let tapStartAt = 0;
    let tapMoved = false;
    let lastTapSide = 0; // -1 | 0 | 1
    let lastTapAt = 0;
    let activeSide = 0;
    let activeDelta = 0;
    let hideTimer = null;

    const triggerOverlay = (side, totalSec) => {
      const ov = side < 0 ? leftOv : rightOv;
      const other = side < 0 ? rightOv : leftOv;
      other.classList.remove('active');
      const label = ov.querySelector('.art-seek-label');
      if (label) label.textContent = `${totalSec > 0 ? '+' : ''}${totalSec}秒`;
      ov.classList.remove('active');
      void ov.offsetWidth;
      ov.classList.add('active');
      if (hideTimer) clearTimeout(hideTimer);
      hideTimer = setTimeout(() => {
        ov.classList.remove('active');
        activeSide = 0;
        activeDelta = 0;
        hideTimer = null;
      }, 650);
    };

    artFrame.addEventListener('touchstart', (e) => {
      if (!isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (e.touches.length !== 1) return;
      tapStartX = e.touches[0].clientX;
      tapStartY = e.touches[0].clientY;
      tapStartAt = performance.now();
      tapMoved = false;
    }, { passive: true });

    artFrame.addEventListener('touchmove', (e) => {
      if (tapMoved || e.touches.length !== 1) return;
      const dx = Math.abs(e.touches[0].clientX - tapStartX);
      const dy = Math.abs(e.touches[0].clientY - tapStartY);
      if (dx > 12 || dy > 12) tapMoved = true;
    }, { passive: true });

    artFrame.addEventListener('touchend', (e) => {
      if (!isMobileLike() || !document.body.classList.contains('expanded')) return;
      if (tapMoved || !e.changedTouches || !e.changedTouches.length) return;
      const now = performance.now();
      if (now - tapStartAt > 280) return;
      const rect = artFrame.getBoundingClientRect();
      if (rect.width <= 0) return;
      const relX = (e.changedTouches[0].clientX - rect.left) / rect.width;
      const side = relX < 0.42 ? -1 : relX > 0.58 ? 1 : 0;
      if (side === 0) {
        lastTapSide = 0;
        return;
      }

      const isChain = activeSide === side && activeDelta !== 0;
      const isDouble = lastTapSide === side && (now - lastTapAt) <= 320;
      if (isChain || isDouble) {
        const delta = side * 5;
        activeSide = side;
        activeDelta = isChain ? activeDelta + delta : delta;
        lastTapSide = side;
        lastTapAt = now;
        seekBy(delta);
        if (navigator.vibrate) {
          try { navigator.vibrate(10); } catch {}
        }
        triggerOverlay(side, activeDelta);
      } else {
        lastTapSide = side;
        lastTapAt = now;
      }
    }, { passive: true });
  }

  // 4. Side panel (Queue / Lyrics bottom sheet) header swipe down -> close smoothly
  const sidePanel = document.getElementById('sidePanel');
  const sidePanelHead = sidePanel ? sidePanel.querySelector('.side-panel-head') : null;
  if (sidePanel && sidePanelHead && typeof closeSidePanel === 'function') {
    let startY = 0;
    let prevDy = 0;
    let prevAt = 0;
    let curDy = 0;
    let velocity = 0;
    let dragging = false;
    let sheetTimer = null;

    const clearSheetStyles = () => {
      if (sheetTimer) { clearTimeout(sheetTimer); sheetTimer = null; }
      sidePanel.style.transition = '';
      sidePanel.style.transform = '';
    };

    const resetSheet = (animate) => {
      if (sheetTimer) { clearTimeout(sheetTimer); sheetTimer = null; }
      if (animate) {
        sidePanel.style.transition = 'transform .22s cubic-bezier(.22, 1, .36, 1)';
        sidePanel.style.transform = 'translate3d(0, 0, 0)';
        sheetTimer = setTimeout(clearSheetStyles, 235);
      } else {
        clearSheetStyles();
      }
    };

    sidePanelHead.addEventListener('touchstart', (e) => {
      if (!isMobileLike() || sidePanel.hidden) return;
      if (e.touches.length !== 1) return;
      if (e.target.closest('button')) return;
      if (sheetTimer) { clearTimeout(sheetTimer); sheetTimer = null; }
      startY = e.touches[0].clientY;
      prevDy = 0;
      prevAt = performance.now();
      curDy = 0;
      velocity = 0;
      dragging = true;
      sidePanel.style.transition = '';
    }, { passive: true });

    sidePanelHead.addEventListener('touchmove', (e) => {
      if (!dragging || e.touches.length !== 1) return;
      const dy = Math.max(0, e.touches[0].clientY - startY);
      e.preventDefault();
      const now = performance.now();
      const dt = Math.max(1, now - prevAt);
      velocity = (dy - prevDy) / dt;
      prevDy = dy;
      prevAt = now;
      curDy = dy;
      sidePanel.style.transform = `translate3d(0, ${dy}px, 0)`;
    }, { passive: false });

    const finishSheet = () => {
      if (!dragging) return;
      dragging = false;
      const shouldClose = curDy > 72 || (curDy > 30 && velocity > 0.42);
      curDy = 0;
      velocity = 0;
      if (shouldClose) {
        if (sheetTimer) { clearTimeout(sheetTimer); sheetTimer = null; }
        sidePanel.style.transition = 'transform .20s cubic-bezier(.22, 1, .36, 1)';
        sidePanel.style.transform = 'translate3d(0, 100%, 0)';
        const done = () => {
          sidePanel.removeEventListener('transitionend', onEnd);
          clearSheetStyles();
          closeSidePanel({ instant: true });
        };
        const onEnd = (ev) => {
          if (ev.target === sidePanel && ev.propertyName === 'transform') done();
        };
        sidePanel.addEventListener('transitionend', onEnd);
        sheetTimer = setTimeout(done, 220);
      } else {
        resetSheet(true);
      }
    };
    sidePanelHead.addEventListener('touchend', finishSheet, { passive: true });
    sidePanelHead.addEventListener('touchcancel', () => {
      if (dragging) resetSheet(true);
      dragging = false;
      curDy = 0;
      velocity = 0;
    }, { passive: true });
  }
}
