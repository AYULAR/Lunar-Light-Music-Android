/**
 * Mobile: swipe a song row right to play it next, left to add it to the queue.
 * The rows use `touch-action: pan-y`, so the browser keeps vertical scrolling to
 * itself and only sideways moves reach this code; nothing here can hold up a scroll.
 */
const LOCK_PX = 10;
const HINT_TEXT = { next: '次に再生', queue: 'キューへ' };
const HINT_ICON = {
  next: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6l9 6-9 6V6Zm11 0h3v12h-3V6Z"/></svg>',
  queue: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h12v2H4V6Zm0 5h12v2H4v-2Zm0 5h8v2H4v-2Zm13-1v-3h2v3h3v2h-3v3h-2v-3h-3v-2h3Z"/></svg>',
};

/** The action a sideways move of `dx` px triggers on release, or '' if too short. */
export function swipeAction(dx, rowWidth) {
  const need = swipeThreshold(rowWidth);
  if (dx >= need) return 'next';
  if (dx <= -need) return 'queue';
  return '';
}

export function swipeThreshold(rowWidth) {
  return Math.max(56, Math.min(96, rowWidth * 0.24));
}

/** Follows the finger up to the threshold, then gives way more slowly. */
export function swipeOffset(dx, rowWidth) {
  const need = swipeThreshold(rowWidth);
  const over = Math.abs(dx) - need;
  if (over <= 0) return dx;
  return Math.sign(dx) * (need + over * 0.35);
}

export function installRowSwipe({ containers, getItem, playNext, enqueue }) {
  let active = null;

  const showHint = (s) => {
    const box = s.container.getBoundingClientRect();
    const hint = document.createElement('div');
    hint.className = 'row-swipe-hint';
    hint.setAttribute('aria-hidden', 'true');
    // The lists have layout containment, so they are what this is positioned against.
    hint.style.top = `${s.rect.top - box.top + s.container.scrollTop}px`;
    hint.style.left = `${s.rect.left - box.left}px`;
    hint.style.width = `${s.rect.width}px`;
    hint.style.height = `${s.rect.height}px`;
    s.container.appendChild(hint);
    s.hint = hint;
  };

  const draw = (s) => {
    const x = swipeOffset(s.dx, s.rect.width);
    const side = s.dx >= 0 ? 'next' : 'queue';
    if (side !== s.side) {
      s.side = side;
      s.hint.dataset.side = side;
      s.hint.innerHTML = `${HINT_ICON[side]}<span>${HINT_TEXT[side]}</span>`;
    }
    s.hint.classList.toggle('ready', !!swipeAction(s.dx, s.rect.width));
    const hidden = Math.max(0, s.rect.width - Math.abs(x));
    s.hint.style.clipPath = side === 'next' ? `inset(0 ${hidden}px 0 0)` : `inset(0 0 0 ${hidden}px)`;
    s.row.style.transform = `translate3d(${x}px, 0, 0)`;
  };

  const settle = (s) => {
    const { row, hint } = s;
    if (!hint) return;
    row.style.transition = 'transform .22s cubic-bezier(.22, 1, .36, 1)';
    row.style.transform = 'translate3d(0, 0, 0)';
    hint.classList.add('leaving');
    setTimeout(() => {
      hint.remove();
      if (active && active.row === row) return;
      row.style.transition = '';
      row.style.transform = '';
      row.style.willChange = '';
    }, 240);
  };

  const finish = (e, cancelled) => {
    const s = active;
    if (!s || e.pointerId !== s.id) return;
    active = null;
    if (!s.locked) return;
    const action = cancelled ? '' : swipeAction(s.dx, s.rect.width);
    settle(s);
    // Letting go over the row must not also count as a tap that plays it.
    const swallow = (ev) => { ev.preventDefault(); ev.stopPropagation(); };
    document.addEventListener('click', swallow, true);
    setTimeout(() => document.removeEventListener('click', swallow, true), 90);
    if (action === 'next') playNext(s.item);
    else if (action === 'queue') enqueue(s.item);
  };

  for (const container of containers) {
    if (!container) continue;
    container.addEventListener('pointerdown', (e) => {
      if (active) {
        // A second finger ends the swipe without doing anything.
        finish({ pointerId: active.id }, true);
        return;
      }
      if (e.pointerType !== 'touch' || !e.isPrimary || !document.body.classList.contains('is-mobile')) return;
      const row = e.target.closest('.search-row, .quick-tile');
      const item = row && getItem(row);
      if (!item || !item.id || (item.kind !== 'song' && item.kind !== 'video')) return;
      active = { id: e.pointerId, container, row, item, startX: e.clientX, startY: e.clientY, dx: 0, locked: false };
    });
    container.addEventListener('pointermove', (e) => {
      const s = active;
      if (!s || e.pointerId !== s.id) return;
      const dx = e.clientX - s.startX;
      const dy = e.clientY - s.startY;
      if (!s.locked) {
        if (Math.abs(dx) < LOCK_PX && Math.abs(dy) < LOCK_PX) return;
        if (Math.abs(dx) < Math.abs(dy) * 1.5) { active = null; return; }
        s.locked = true;
        s.startX = e.clientX;
        s.rect = s.row.getBoundingClientRect();
        // The entrance animation holds its last frame, which would win over the transform.
        s.row.style.animation = 'none';
        s.row.style.transition = 'none';
        s.row.style.willChange = 'transform';
        showHint(s);
        s.dx = 0;
      } else {
        s.dx = dx;
      }
      draw(s);
    });
    container.addEventListener('pointerup', (e) => finish(e, false));
    container.addEventListener('pointercancel', (e) => finish(e, true));
  }
}
