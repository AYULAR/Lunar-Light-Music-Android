/**
 * The three small bars beside the playing song in lists, on phones. They look like an
 * equalizer but do not listen to the music: each bar plays its own fixed pattern of
 * hits. A phone redraws the whole screen for every change, so they take ten steps a
 * second instead of animating at the screen's rate, and only while they can be seen.
 */
export const STEP_MS = 100;
const FLOOR = 0.16;

/** A loop of bar heights: up at once on each hit ([step, height]), then falling. */
function pattern(length, hits, fall) {
  const at = new Map(hits);
  const out = [];
  let h = 0;
  // Twice around, so that the loop closes on what was still falling at its end.
  for (let i = 0; i < length * 2; i++) {
    h = Math.max(at.get(i % length) || 0, h * fall);
    out[i % length] = Math.round((FLOOR + (1 - FLOOR) * h) * 100) / 100;
  }
  return out;
}

// Like bass, voice and cymbals: one steady, one off the beat, one short and busy. All
// share a beat of five steps, and their loops differ in length so they rarely line up.
export const PATTERNS = [
  pattern(40, [[0, 1], [5, 0.62], [10, 0.9], [15, 0.55], [18, 0.7], [20, 1], [25, 0.6], [30, 0.86], [35, 0.72], [38, 0.5]], 0.7),
  pattern(35, [[2, 0.6], [5, 0.95], [9, 0.45], [13, 0.75], [15, 1], [21, 0.55], [25, 0.88], [28, 0.66], [32, 0.4]], 0.78),
  pattern(45, [[0, 0.5], [3, 0.8], [5, 0.42], [8, 0.68], [12, 0.92], [15, 0.4], [18, 0.74], [22, 0.5], [25, 0.85], [28, 0.45], [33, 0.96], [36, 0.55], [40, 0.7], [43, 0.4]], 0.56)
];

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
      PATTERNS.forEach((p, i) => { if (el.children[i]) el.children[i].style.transform = `scaleY(${p[step % p.length]})`; });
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
