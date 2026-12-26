/**
 * Pull down at the top of a page to load it again (mobile).
 *
 * The whole page follows the finger, header included, and uncovers an equalizer: dots
 * spread from the middle and rise into bars, which play while the page is loading.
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

const BARS = [0.5, 0.82, 1, 0.7, 0.44];
const BAR_GAP = 8;
const BAR_FLAT = 0.15;

/** Where bar `i` stands and how tall it is (0-1) at `progress`: the middle ones lead. */
export function barPose(i, progress) {
  const side = i - (BARS.length - 1) / 2;
  const spread = 1 - (1 - Math.min(1, progress / 0.55)) ** 3;
  const from = 0.3 + Math.abs(side) * 0.12;
  const t = Math.max(0, Math.min(1, (progress - from) / (1 - from)));
  // Overshoots a little before it settles.
  const rise = t ? 1 + 2.4 * (t - 1) ** 3 + 1.4 * (t - 1) ** 2 : 0;
  return { x: side * BAR_GAP * spread, height: BAR_FLAT + (BARS[i] - BAR_FLAT) * rise };
}

export function installPullRefresh({ page, container, canPull, refresh }) {
  const meter = document.createElement('div');
  meter.id = 'pullMeter';
  meter.setAttribute('aria-hidden', 'true');
  const bars = BARS.map(() => meter.appendChild(document.createElement('i')));
  bars.forEach((bar, i) => bar.style.setProperty('--x', `${barPose(i, 1).x}px`));
  meter.hidden = true;
  page.before(meter);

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
    // Not `transform`: the page's entry animation keeps holding that one.
    page.style.translate = offset ? `0 ${offset}px` : '';
    meter.style.transform = `translate3d(-50%, ${offset / 2 - 12}px, 0)`;
    meter.style.opacity = String(Math.min(1, progress * 2.5));
    meter.classList.toggle('ready', progress >= 1 || mode === 'busy');
    bars.forEach((bar, k) => {
      const { x, height } = barPose(k, mode === 'busy' ? 1 : progress);
      bar.style.transform = `translate3d(${x}px, 0, 0) scaleY(${height})`;
    });
  };

  const settle = (to) => {
    cancelAnimationFrame(frame);
    clearTimeout(settleTimer);
    page.classList.add('pull-settle');
    meter.classList.add('pull-settle');
    offset = to;
    draw();
    settleTimer = setTimeout(() => {
      page.classList.remove('pull-settle');
      meter.classList.remove('pull-settle');
      if (!offset) meter.hidden = true;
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
      meter.classList.remove('pull-settle');
      meter.style.top = `${page.offsetTop}px`;
      meter.hidden = false;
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
    meter.classList.add('loading');
    try {
      await refresh();
    } finally {
      meter.classList.remove('loading');
      mode = 'idle';
      settle(0);
      markTop();
    }
  };
  container.addEventListener('touchend', () => { release(false); }, { passive: true });
  container.addEventListener('touchcancel', () => { release(true); }, { passive: true });
}
