/**
 * Pull down at the top of a page to load it again (mobile).
 *
 * The indicator is a moon: it waxes with the finger, is full when letting go will
 * refresh, and runs through its phases while loading. While the list is at its top the
 * CSS leaves only downward scrolling to the browser (`at-top`), so every listener
 * here can be passive and scrolling is never held up.
 */

export const PULL_TRIGGER = 64;
const PULL_MAX = 104;
const HOLD_AT = 56;
const SETTLE_MS = 280;

/** How far the page follows a finger that moved `dy`: less and less. */
export function pullOffset(dy) {
  if (dy <= 0) return 0;
  return PULL_MAX * (1 - Math.exp((-dy * 0.62) / PULL_MAX));
}

/** 0 for a new moon, 1 for a full one. */
export function moonPhase(offset) {
  return Math.max(0, Math.min(1, offset / PULL_TRIGGER));
}

export function installPullRefresh({ container, canPull, refresh }) {
  const moon = document.createElement('div');
  moon.id = 'pullMoon';
  moon.setAttribute('aria-hidden', 'true');
  const shade = document.createElement('i');
  moon.appendChild(shade);
  moon.hidden = true;
  container.before(moon);

  let startX = 0;
  let startY = 0;
  let offset = 0;
  let mode = 'idle'; // idle | watch | pull | busy
  let frame = 0;
  let settleTimer = 0;

  const markTop = () => container.classList.toggle('at-top', mode !== 'busy' && container.scrollTop <= 0 && canPull());
  container.addEventListener('scroll', markTop, { passive: true });

  const draw = () => {
    frame = 0;
    const phase = moonPhase(offset);
    container.style.transform = offset ? `translate3d(0, ${offset}px, 0)` : '';
    moon.style.transform = `translate3d(-50%, ${offset / 2 - 15}px, 0) scale(${0.7 + phase * 0.3})`;
    moon.style.opacity = String(Math.min(1, phase * 1.6));
    shade.style.transform = `translate3d(${phase * 104}%, 0, 0)`;
    moon.classList.toggle('full', phase >= 1);
  };

  const settle = (to) => {
    cancelAnimationFrame(frame);
    clearTimeout(settleTimer);
    container.classList.add('pull-settle');
    moon.classList.add('pull-settle');
    offset = to;
    draw();
    settleTimer = setTimeout(() => {
      container.classList.remove('pull-settle');
      moon.classList.remove('pull-settle');
      if (!offset) moon.hidden = true;
    }, SETTLE_MS);
  };

  container.addEventListener('touchstart', (e) => {
    if (mode === 'busy') return;
    markTop();
    mode = e.touches.length === 1 && container.classList.contains('at-top') ? 'watch' : 'idle';
    startX = e.touches[0].clientX;
    startY = e.touches[0].clientY;
  }, { passive: true });

  container.addEventListener('touchmove', (e) => {
    if (mode !== 'watch' && mode !== 'pull') return;
    const dx = e.touches[0].clientX - startX;
    const dy = e.touches[0].clientY - startY;
    if (mode === 'watch') {
      if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return;
      if (dy <= Math.abs(dx) * 1.2 || container.scrollTop > 0) { mode = 'idle'; return; }
      mode = 'pull';
      startY += 8;
      clearTimeout(settleTimer);
      container.classList.remove('pull-settle');
      moon.classList.remove('pull-settle');
      moon.style.top = `${container.offsetTop}px`;
      moon.hidden = false;
    }
    offset = pullOffset(e.touches[0].clientY - startY);
    if (!frame) frame = requestAnimationFrame(draw);
  }, { passive: true });

  const release = async (cancelled) => {
    if (mode !== 'pull') { mode = mode === 'busy' ? 'busy' : 'idle'; return; }
    if (cancelled || offset < PULL_TRIGGER) {
      mode = 'idle';
      settle(0);
      return;
    }
    mode = 'busy';
    settle(HOLD_AT);
    shade.style.transform = '';
    moon.classList.add('loading');
    try {
      await refresh();
    } finally {
      moon.classList.remove('loading');
      mode = 'idle';
      settle(0);
      markTop();
    }
  };
  container.addEventListener('touchend', () => { release(false); }, { passive: true });
  container.addEventListener('touchcancel', () => { release(true); }, { passive: true });
}
