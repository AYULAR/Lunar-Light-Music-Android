/**
 * Smooth discrete mouse-wheel scrolling for WebKitGTK scrollable containers.
 * Preserves native precision trackpad gestures and reduced-motion preferences.
 */
export function installSmoothWheelScroll() {
  if (document.body.classList.contains('is-mobile')) return;
  const SELECTOR = '.page-sections, .search-list, .side-panel-body, .sidebar-playlists';
  const active = new WeakMap();

  function stopAnim(el) {
    const st = active.get(el);
    if (!st) return;
    if (st.rafId) cancelAnimationFrame(st.rafId);
    active.delete(el);
  }

  function findScrollable(target) {
    let cur = target && target.closest ? target.closest(SELECTOR) : null;
    while (cur) {
      if (cur.scrollHeight > cur.clientHeight + 1) return cur;
      cur = cur.parentElement ? cur.parentElement.closest(SELECTOR) : null;
    }
    return null;
  }

  document.addEventListener('pointerdown', (e) => {
    const el = findScrollable(e.target);
    if (el) stopAnim(el);
  }, { passive: true });

  document.addEventListener('wheel', (e) => {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (document.body.classList.contains('reduced-motion')) return;
    if (e.target && e.target.closest && e.target.closest('.modal-box, .glass-select-menu, .search-suggest')) return;
    // Intercept discrete mouse wheel ticks only; leave high-precision touchpads native
    const isDiscrete = e.deltaMode === 1 || (e.deltaX === 0 && Math.abs(e.deltaY) >= 40);
    if (!isDiscrete || e.deltaY === 0) return;

    const el = findScrollable(e.target);
    if (!el) return;
    const maxScroll = el.scrollHeight - el.clientHeight;
    if (maxScroll <= 0) return;

    let dy = e.deltaY;
    if (e.deltaMode === 1) dy *= 36;
    else if (e.deltaMode === 2) dy *= el.clientHeight * 0.85;
    dy = Math.max(-360, Math.min(360, dy));

    const prev = active.get(el);
    const curTop = el.scrollTop;
    const baseTarget = prev ? prev.target : curTop;
    const nextTarget = Math.max(0, Math.min(maxScroll, baseTarget + dy));
    if (Math.abs(nextTarget - curTop) < 0.5 && !prev) return;

    e.preventDefault();

    if (prev) {
      prev.target = nextTarget;
      return;
    }

    const st = {
      target: nextTarget,
      lastTs: performance.now(),
      rafId: 0
    };
    active.set(el, st);

    function tick(now) {
      const s = active.get(el);
      if (!s) return;
      const dt = Math.min(0.05, Math.max(0.001, (now - s.lastTs) / 1000));
      s.lastTs = now;
      const maxNow = el.scrollHeight - el.clientHeight;
      if (maxNow <= 0) {
        stopAnim(el);
        return;
      }
      s.target = Math.max(0, Math.min(maxNow, s.target));
      const cur = el.scrollTop;
      const diff = s.target - cur;
      if (Math.abs(diff) < 0.5) {
        el.scrollTop = s.target;
        stopAnim(el);
        return;
      }
      const alpha = 1 - Math.exp(-16 * dt);
      el.scrollTop = cur + diff * alpha;
      s.rafId = requestAnimationFrame(tick);
    }

    st.rafId = requestAnimationFrame(tick);
  }, { passive: false });
}
