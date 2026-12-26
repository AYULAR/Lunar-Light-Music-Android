/**
 * The three small bars beside the playing song in lists, on phones. They look like an
 * equalizer but do not listen to the music: each bar glides through its own fixed loop
 * of heights. A phone redraws the whole screen for every change, so they take fifteen
 * steps a second (every fourth frame) instead of animating at the screen's rate, and
 * only while they can be seen.
 */
export const STEP_MS = 1000 / 15;

/** A loop of heights through `[steps, height]` moves, each one easing in and out. */
function glide(moves) {
  const out = [];
  let from = moves[moves.length - 1][1];
  for (const [steps, to] of moves) {
    for (let i = 1; i <= steps; i++) {
      const eased = (1 - Math.cos((Math.PI * i) / steps)) / 2;
      out.push(Math.round((from + (to - from) * eased) * 100) / 100);
    }
    from = to;
  }
  return out;
}

// Quicker up than down, never twice the same height in a row. The loops differ in
// length (5 to 6 seconds), so together they take minutes to repeat.
export const PATTERNS = [
  glide([[3, 0.82], [5, 0.34], [4, 0.6], [5, 0.26], [3, 0.94], [6, 0.42], [3, 0.7], [5, 0.3], [4, 0.86], [4, 0.5], [3, 0.66], [6, 0.22], [4, 0.76], [6, 0.38], [3, 0.58], [5, 0.28]]),
  glide([[4, 0.7], [4, 0.46], [3, 1], [6, 0.36], [4, 0.78], [5, 0.52], [3, 0.88], [7, 0.3], [4, 0.64], [4, 0.44], [4, 0.96], [6, 0.4], [3, 0.72], [5, 0.24], [4, 0.84], [5, 0.48]]),
  glide([[3, 0.56], [4, 0.24], [3, 0.74], [5, 0.4], [3, 0.62], [4, 0.2], [4, 0.88], [5, 0.32], [3, 0.5], [4, 0.28], [3, 0.8], [6, 0.18], [3, 0.6], [4, 0.36], [4, 0.7], [5, 0.26], [3, 0.46], [4, 0.22], [4, 0.66], [5, 0.3]])
];

/** Moved down behind the edge rather than squeezed, so that the round top keeps its shape. */
const lowered = (height) => `translateY(${Math.round((1 - height) * 100)}%)`;

export function createNowBars({ root }) {
  const seen = new Map(); // bars element -> on screen
  let timer = 0;
  let step = 0;

  const observer = new IntersectionObserver((entries) => {
    for (const e of entries) if (seen.has(e.target)) seen.set(e.target, e.isIntersecting);
    settle();
  });

  /** A sheet covers the page and the player; the player covers the page. */
  const uncovered = (el) => {
    const c = root.classList;
    return c.contains('panel-open') ? !!el.closest('#sidePanel') : !c.contains('expanded');
  };
  const visible = () => [...seen].filter(([el, on]) => on && uncovered(el)).map(([el]) => el);
  const lie = (el) => { for (const bar of el.children) bar.style.transform = ''; };

  function draw() {
    const els = visible();
    if (!els.length) { settle(); return; }
    step++;
    for (const el of els) {
      PATTERNS.forEach((p, i) => { if (el.children[i]) el.children[i].style.transform = lowered(p[step % p.length]); });
    }
  }

  function settle() {
    const c = root.classList;
    const playing = c.contains('playing') && !c.contains('low-power') && !c.contains('reduced-motion');
    const run = playing && !document.hidden && visible().length > 0;
    if (run && !timer) timer = setInterval(draw, STEP_MS);
    if (!run && timer) { clearInterval(timer); timer = 0; }
    if (!playing) for (const el of seen.keys()) lie(el);
  }

  return {
    /** Finds the bars in use now. Cheap enough to call with every state update. */
    refresh() {
      const now = new Set(root.querySelectorAll('.search-row.current .eq, .q-eq'));
      for (const el of seen.keys()) {
        if (now.has(el)) continue;
        observer.unobserve(el);
        seen.delete(el);
      }
      for (const el of now) {
        if (seen.has(el)) continue;
        seen.set(el, false);
        observer.observe(el);
      }
      settle();
    }
  };
}
