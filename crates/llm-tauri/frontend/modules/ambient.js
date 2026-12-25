export function makeStars(starsEl, count = 56) {
  if (!starsEl) return;
  let seed = 42;
  const rand = () => { seed = (seed * 1664525 + 1013904223) % 4294967296; return seed / 4294967296; };
  const frag = document.createDocumentFragment();
  for (let i = 0; i < count; i++) {
    const s = document.createElement('i');
    s.className = 'star';
    const size = rand() < 0.85 ? 1.5 : 2.6;
    s.style.width = `${size}px`;
    s.style.height = `${size}px`;
    s.style.left = `${rand() * 100}%`;
    s.style.top = `${rand() * 100}%`;
    s.style.opacity = String(0.12 + rand() * 0.45);
    frag.appendChild(s);
  }
  starsEl.appendChild(frag);
}

export function startAmbientClock(ambientTimeEl, ambientDateEl, shouldUpdate = () => true) {
  function update() {
    if (!ambientTimeEl) return;
    if (typeof document !== 'undefined' && document.hidden) return;
    if (typeof shouldUpdate === 'function' && !shouldUpdate()) return;
    const d = new Date();
    ambientTimeEl.textContent = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
    if (ambientDateEl) {
      ambientDateEl.textContent = d.toLocaleDateString('ja-JP', { month: 'long', day: 'numeric', weekday: 'short' });
    }
  }
  update();
  setInterval(update, 15000);
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden) update();
    });
  }
  // Returned so callers can refresh immediately (e.g. when the expanded
  // player opens); the initial update is gated by shouldUpdate, so a clock
  // started while collapsed would otherwise stay blank until the next tick.
  return update;
}

/* Tonight's moon phase (astronomical approximation). */
export function computeLunarPhase(nowMs = Date.now()) {
  const synodic = 29.530588853;
  const knownNewMoon = Date.UTC(2000, 0, 6, 18, 14);
  const age = (((nowMs - knownNewMoon) / 86400000) % synodic + synodic) % synodic;
  const frac = age / synodic;
  const illum = (1 - Math.cos(2 * Math.PI * frac)) / 2;
  let name;
  if (frac < 0.03 || frac > 0.97) name = '新月';
  else if (frac < 0.22) name = '三日月';
  else if (frac < 0.28) name = '上弦の月';
  else if (frac < 0.47) name = '満ちゆく月';
  else if (frac < 0.53) name = '満月';
  else if (frac < 0.72) name = '欠けゆく月';
  else if (frac < 0.78) name = '下弦の月';
  else name = '細い月';
  return { name, frac, illum };
}

export function updateLunarPhase({ labelEl, stopA, stopB }, nowMs = Date.now()) {
  const { name, frac, illum } = computeLunarPhase(nowMs);
  if (stopA && stopB) {
    if (frac < 0.5) {
      stopA.setAttribute('offset', `${Math.round((1 - illum) * 100)}%`);
      stopA.setAttribute('stop-color', 'rgba(255,255,255,.14)');
      stopB.setAttribute('offset', '100%');
      stopB.setAttribute('stop-color', '#f2e3bb');
    } else {
      stopA.setAttribute('offset', '0%');
      stopA.setAttribute('stop-color', '#f2e3bb');
      stopB.setAttribute('offset', `${Math.round(illum * 100)}%`);
      stopB.setAttribute('stop-color', 'rgba(255,255,255,.14)');
    }
  }
  if (labelEl) labelEl.textContent = `${name} — 照明 ${Math.round(illum * 100)}%`;
}
