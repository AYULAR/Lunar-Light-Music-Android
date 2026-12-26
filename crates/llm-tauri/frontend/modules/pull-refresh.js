/**
 * Pull down at the top of a page to load it again (mobile).
 *
 * The whole page follows the finger, header included, and uncovers a small spinner.
 * While the list is at its top the CSS leaves only downward scrolling to the browser
 * (`at-top`), so every listener here can be passive and scrolling is never held up.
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

/** 1 once letting go refreshes. */
export function pullProgress(offset) {
  return Math.max(0, Math.min(1, offset / PULL_TRIGGER));
}

export function installPullRefresh({ page, container, canPull, refresh }) {
  const spinner = document.createElement('div');
  spinner.id = 'pullSpinner';
  spinner.setAttribute('aria-hidden', 'true');
  spinner.hidden = true;
  page.before(spinner);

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
    const progress = pullProgress(offset);
    page.style.transform = offset ? `translate3d(0, ${offset}px, 0)` : '';
    spinner.style.transform = `translate3d(-50%, ${offset / 2 - 11}px, 0) rotate(${progress * 270}deg)`;
    spinner.style.opacity = String(progress);
  };

  const settle = (to) => {
    cancelAnimationFrame(frame);
    clearTimeout(settleTimer);
    page.classList.add('pull-settle');
    spinner.classList.add('pull-settle');
    offset = to;
    draw();
    settleTimer = setTimeout(() => {
      page.classList.remove('pull-settle');
      spinner.classList.remove('pull-settle');
      if (!offset) spinner.hidden = true;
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
      page.classList.remove('pull-settle');
      spinner.classList.remove('pull-settle');
      spinner.style.top = `${page.offsetTop}px`;
      spinner.hidden = false;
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
    spinner.classList.add('loading');
    try {
      await refresh();
    } finally {
      spinner.classList.remove('loading');
      mode = 'idle';
      settle(0);
      markTop();
    }
  };
  container.addEventListener('touchend', () => { release(false); }, { passive: true });
  container.addEventListener('touchcancel', () => { release(true); }, { passive: true });
}
