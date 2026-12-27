/**
 * Create the Up Next / Queue side-panel controller with drag-to-reorder support.
 */
export function createQueuePanel(deps) {
  const {
    els,
    getPanelType,
    nextPanelSeq,
    getPanelSeq,
    openSidePanelShell,
    closeSidePanel,
    getCurrentVideoId,
    makeRow,
    fillSubtitleSegments,
    renderSkeletons,
    onToggleCurrent
  } = deps;

  let panelQueue = { items: [], index: -1 };
  let panelOfficialItems = [];
  let panelCurrentIndex = -1;

  // One unified queue list showing the full sequence (already-played prefix,
  // current track in place, then upcoming tracks) and scrolling the current
  // track into view. Every row except the current one can be drag-reordered
  // in the seeded queue; in guest mode the list is display-only.
  let queueFlashId = '';
  let queueScrollToCurrentPending = false;
  let lastQueueSig = '';
  let lastQueueItemsSig = '';
  let queueDragActive = false;
  let queueRerenderPending = false;
  let lastQueueRows = [];
  let lastQueueCustomActive = false;
  let queueDragState = null;
  let autoScrollRaf = 0;
  let lastPointerY = 0;
  let queueChunkObserver = null;
  let flushQueueUpTo = null;
  const isMobile = () => document.body && document.body.classList.contains('is-mobile');

  function stopAutoScroll() {
    if (autoScrollRaf) {
      cancelAnimationFrame(autoScrollRaf);
      autoScrollRaf = 0;
    }
  }

  // Keep the placeholder ahead of the chunk sentinel: later rows are inserted before it.
  function placeAtEnd(st) {
    st.wrap.insertBefore(st.placeholder, st.wrap.querySelector('.chunk-sentinel'));
  }

  function stepAutoScroll() {
    const st = queueDragState;
    if (!st || !st.dragging) { autoScrollRaf = 0; return; }
    const body = els.sidePanelBody;
    const rect = body.getBoundingClientRect();
    const edge = 48;
    let delta = 0;
    if (lastPointerY < rect.top + edge) {
      delta = -Math.max(4, Math.round((rect.top + edge - lastPointerY) * 0.35));
    } else if (lastPointerY > rect.bottom - edge) {
      delta = Math.max(4, Math.round((lastPointerY - (rect.bottom - edge)) * 0.35));
    }
    if (delta !== 0) {
      body.scrollTop += delta;
      if (st.row) {
        const y = lastPointerY + (body.scrollTop - (st.startScrollTop || 0));
        const upward = lastPointerY - st.startY < 0;
        let inserted = false;
        for (const m of st.mids || []) {
          if (upward ? y <= m.mid : y < m.mid) {
            st.wrap.insertBefore(st.placeholder, m.el);
            inserted = true;
            break;
          }
        }
        if (!inserted) placeAtEnd(st);
      }
      autoScrollRaf = requestAnimationFrame(stepAutoScroll);
    } else {
      autoScrollRaf = 0;
    }
  }

  function makeCurrentQueueRow(item) {
    const row = document.createElement('div');
    row.className = 'search-row current';
    row.title = '再生 / 一時停止';
    row.style.cursor = 'pointer';
    if (item.id) row.dataset.vid = item.id;
    row.addEventListener('click', (e) => {
      if (e.target.closest && e.target.closest('button, .sub-link')) return;
      if (typeof onToggleCurrent === 'function') onToggleCurrent();
    });
    const wrap = document.createElement('span');
    wrap.className = 'thumb-wrap' + (item.kind === 'video' ? ' video' : '');
    if (item.thumbnail) {
      const img = document.createElement('img');
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';
      img.src = item.thumbnail;
      wrap.appendChild(img);
    }
    const meta = document.createElement('span');
    meta.className = 'r-meta';
    const t = document.createElement('span');
    t.className = 'r-title';
    t.textContent = item.title || '';
    const s = document.createElement('span');
    s.className = 'r-sub';
    if (typeof fillSubtitleSegments === 'function') {
      // Renders the artist/album as clickable sub-links like every other
      // row; clicking them navigates instead of restarting the track.
      fillSubtitleSegments(s, item, false);
    } else {
      s.textContent = item.subtitle || '';
    }
    meta.append(t, s);
    row.append(wrap, meta);
    return row;
  }

  function queueDragResetVisual(st) {
    if (st.placeholder) st.placeholder.remove();
    if (st.row) {
      st.row.classList.remove('queue-row-dragging');
      st.row.style.cssText = '';
    }
  }

  function queueDragFinish(commit) {
    stopAutoScroll();
    const st = queueDragState;
    queueDragState = null;
    queueDragActive = false;
    if (!st) return;
    if (st.longPressTimer) { clearTimeout(st.longPressTimer); st.longPressTimer = null; }
    document.removeEventListener('click', st.suppressClick, true);
    if (!commit) {
      queueDragResetVisual(st);
      if (queueRerenderPending) {
        queueRerenderPending = false;
        renderContent();
      }
    }
  }

  async function queueDragPointerDown(e) {
    if (e.button !== undefined && e.button !== 0) return;
    const row = e.target.closest ? e.target.closest('.search-row') : null;
    if (!row || !els.sidePanelBody.contains(row)) return;
    const fromHandle = !!(e.target.closest && e.target.closest('.q-drag-handle'));
    if (!fromHandle && e.target.closest && e.target.closest('button, .sub-link')) return;
    const cidx = Number(row.dataset.cidx);
    if (Number.isNaN(cidx)) return;
    // Recover from any stale drag state (lost pointerup, etc.).
    if (queueDragState) queueDragFinish(false);
    const isTouch = e.pointerType === 'touch';
    lastPointerY = e.clientY;
    const st = {
      row,
      wrap: row.parentElement,
      fromIndex: cidx,
      currentId: panelQueue.items[panelQueue.index] && panelQueue.items[panelQueue.index].id,
      startX: e.clientX,
      startY: e.clientY,
      pointerId: e.pointerId,
      isTouch,
      fromHandle,
      touchArmed: !isTouch || fromHandle,
      longPressTimer: null,
      rect0: row.getBoundingClientRect(),
      dragging: false,
      placeholder: null,
      suppressClick: (ev) => { ev.preventDefault(); ev.stopPropagation(); }
    };
    if (isTouch && fromHandle) {
      queueDragActive = true;
      if (navigator.vibrate) try { navigator.vibrate(12); } catch {}
      startQueueDrag(st, st.pointerId);
    } else if (isTouch) {
      st.longPressTimer = setTimeout(() => {
        if (queueDragState !== st) return;
        st.longPressTimer = null;
        st.touchArmed = true;
        queueDragActive = true;
        st.rect0 = row.getBoundingClientRect();
        st.startY = lastPointerY;
        if (navigator.vibrate) try { navigator.vibrate(15); } catch {}
        startQueueDrag(st, st.pointerId);
      }, 320);
    } else {
      queueDragActive = true;
    }
    queueDragState = st;
    // NOTE: no setPointerCapture or setCustomQueue here. Capturing on
    // pointerdown retargets clicks on artist/album sub-links to the row,
    // and seeding a custom queue before a drag starts mutates official
    // queue mode on ordinary clicks. Both happen once movement >= 6px
    // (or immediately when dragging via the mobile handle).
  }

  function startQueueDrag(st, pointerId) {
    if (st.dragging) return;
    const body = els.sidePanelBody;
    st.dragging = true;
    try { st.row.setPointerCapture(pointerId); } catch { /* not critical */ }
    if (!lastQueueCustomActive && lastQueueRows.length && !st.seedPromise) {
      st.seedPromise = (async () => {
        try {
          panelQueue = await window.lunar.setCustomQueue({ items: lastQueueRows.slice(), index: panelCurrentIndex });
          lastQueueCustomActive = true;
        } catch { /* keep dragging against panelQueue as-is */ }
        st.currentId = panelQueue.items[panelQueue.index] && panelQueue.items[panelQueue.index].id;
        st.fromIndex = Number(st.row.dataset.cidx);
      })();
    }
    st.rect0 = st.row.getBoundingClientRect();
    st.bodyRect = body.getBoundingClientRect();
    st.lastBeforeEl = undefined;
    st.dragRaf = 0;
    st.pendingClientY = st.startY;
    st.mids = Array.from(st.wrap.children)
      .filter((el) => el.classList && el.classList.contains('search-row') && el !== st.row)
      .map((el) => { const r = el.getBoundingClientRect(); return { el, mid: r.top + r.height / 2 }; });
    st.startScrollTop = body.scrollTop;
    const placeholder = document.createElement('div');
    placeholder.className = 'queue-drop-placeholder';
    placeholder.style.height = `${st.rect0.height}px`;
    placeholder.style.pointerEvents = 'none';
    st.row.after(placeholder);
    st.placeholder = placeholder;
    st.row.classList.add('queue-row-dragging');
    st.row.style.width = `${st.rect0.width}px`;
    st.row.style.position = 'fixed';
    st.row.style.left = `${st.rect0.left}px`;
    st.row.style.top = `${st.rect0.top}px`;
    st.row.style.margin = '0';
    st.row.style.transform = 'none';
    st.row.style.pointerEvents = 'none';
    // Compensate for any containing block created by backdrop-filter/transform ancestors.
    const actual = st.row.getBoundingClientRect();
    const dxCb = actual.left - st.rect0.left;
    const dyCb = actual.top - st.rect0.top;
    if (Math.abs(dxCb) > 0.5 || Math.abs(dyCb) > 0.5) {
      st.row.style.left = `${st.rect0.left - dxCb}px`;
      st.row.style.top = `${st.rect0.top - dyCb}px`;
    }
    st.row.style.transform = 'translate3d(0, 0, 0) scale(1.01)';
    document.addEventListener('click', st.suppressClick, true);
  }

  function applyQueueDragFrame(st) {
    st.dragRaf = 0;
    if (!st.dragging || !queueDragState || queueDragState !== st) return;
    if (!document.contains(st.row)) { queueDragFinish(false); return; }
    const body = els.sidePanelBody;
    const clientY = st.pendingClientY;
    const bodyRect = st.bodyRect || body.getBoundingClientRect();
    lastPointerY = clientY;
    if (clientY < bodyRect.top + 48 || clientY > bodyRect.bottom - 48) {
      if (!autoScrollRaf) autoScrollRaf = requestAnimationFrame(stepAutoScroll);
    } else {
      stopAutoScroll();
    }
    st.row.style.transform = `translate3d(0, ${clientY - st.startY}px, 0) scale(1.01)`;
    const y = clientY + (body.scrollTop - (st.startScrollTop || 0));
    const upward = clientY - st.startY < 0;
    let beforeEl = null;
    for (const m of st.mids || []) {
      if (upward ? y <= m.mid : y < m.mid) { beforeEl = m.el; break; }
    }
    if (beforeEl !== st.lastBeforeEl) {
      st.lastBeforeEl = beforeEl;
      if (beforeEl) st.wrap.insertBefore(st.placeholder, beforeEl);
      else placeAtEnd(st);
    }
  }

  function queueDragMove(e) {
    const st = queueDragState;
    if (!st || !st.row) return;
    if (!document.contains(st.row)) { queueDragFinish(false); return; }
    const dx = e.clientX - (st.startX ?? e.clientX);
    const dy = e.clientY - st.startY;
    if (st.isTouch && !st.touchArmed) {
      if (Math.hypot(dx, dy) > 8) queueDragFinish(false);
      return;
    }
    if (!st.dragging && Math.abs(dy) < 6) return;
    if (!st.dragging) startQueueDrag(st, e.pointerId);
    st.pendingClientY = e.clientY;
    if (isMobile()) {
      if (!st.dragRaf) st.dragRaf = requestAnimationFrame(() => applyQueueDragFrame(st));
    } else {
      applyQueueDragFrame(st);
    }
  }

  async function queueDragUp() {
    stopAutoScroll();
    const st = queueDragState;
    if (!st) return;
    if (st.dragRaf) { cancelAnimationFrame(st.dragRaf); st.dragRaf = 0; }
    if (st.longPressTimer) { clearTimeout(st.longPressTimer); st.longPressTimer = null; }
    const wasDragging = st.dragging;
    const placeholder = st.placeholder;
    const row = st.row;
    const wrap = st.wrap;
    queueDragState = null;
    queueDragActive = false;
    setTimeout(() => document.removeEventListener('click', st.suppressClick, true), 80);
    if (st.seedPromise) await st.seedPromise;
    const fromIndex = st.fromIndex;
    if (!wasDragging) {
      if (queueRerenderPending) { queueRerenderPending = false; renderContent(); }
      return;
    }
    let insertIdx = 0;
    for (const el of wrap.children) {
      if (el === placeholder) break;
      if (el !== row && el.classList && el.classList.contains('search-row')) insertIdx++;
    }
    const items = panelQueue.items.slice();
    const moved = items.splice(fromIndex, 1)[0];
    if (!moved) {
      queueDragResetVisual(st);
      if (queueRerenderPending) { queueRerenderPending = false; renderContent(); }
      return;
    }
    const finalIdx = Math.min(insertIdx, items.length);
    if (finalIdx === fromIndex) {
      queueDragResetVisual(st);
      if (queueRerenderPending) { queueRerenderPending = false; renderContent(); }
      return;
    }
    items.splice(finalIdx, 0, moved);
    const oldIndex = panelQueue.index;
    let newIndex = oldIndex;
    if (oldIndex >= 0) {
      if (oldIndex === fromIndex) newIndex = finalIdx;
      else if (fromIndex < oldIndex && finalIdx >= oldIndex) newIndex = oldIndex - 1;
      else if (fromIndex > oldIndex && finalIdx <= oldIndex) newIndex = oldIndex + 1;
    }
    // Commit in place: drop the dragged row where the placeholder is
    // instead of re-rendering the whole list (no refresh/flicker).
    if (placeholder && placeholder.parentNode === wrap) placeholder.replaceWith(row);
    else wrap.appendChild(row);
    row.classList.remove('queue-row-dragging');
    row.classList.add('queue-row-settled');
    row.style.cssText = '';
    // Rows are not rebuilt here, so the state later partial updates read must follow the move.
    lastQueueRows = items;
    panelCurrentIndex = newIndex;
    let pos = 0;
    for (const el of wrap.querySelectorAll('.search-row')) {
      el.dataset.cidx = String(pos);
      el.classList.toggle('q-played', newIndex >= 0 && pos < newIndex);
      const idxEl = el.querySelector('.q-index');
      if (idxEl) idxEl.textContent = String(pos + 1).padStart(2, '0');
      pos++;
    }
    try {
      panelQueue = await window.lunar.setCustomQueue({ items, index: newIndex >= 0 ? newIndex : panelQueue.index });
      row.classList.add('queue-flash');
      setTimeout(() => row.classList.remove('queue-flash'), 3200);
    } catch {
      lastQueueSig = '';
      queueRerenderPending = true;
    }
    if (queueRerenderPending) {
      queueRerenderPending = false;
      renderContent();
    }
  }

  function queueDragCancel() {
    queueDragFinish(false);
  }

  function bindEvents() {
    els.sidePanelBody.addEventListener('pointerdown', queueDragPointerDown);
    els.sidePanelBody.addEventListener('touchmove', (e) => {
      if (queueDragState && (queueDragState.dragging || (queueDragState.isTouch && queueDragState.touchArmed))) {
        e.preventDefault();
      }
    }, { passive: false });
    els.sidePanelBody.addEventListener('contextmenu', (e) => {
      if ((queueDragState && queueDragState.dragging) || (e.target.closest && e.target.closest('.q-drag-handle'))) {
        e.preventDefault();
        e.stopPropagation();
      }
    }, true);
    window.addEventListener('pointermove', queueDragMove);
    window.addEventListener('pointerup', queueDragUp);
    window.addEventListener('pointercancel', queueDragCancel);
    window.addEventListener('blur', queueDragCancel);
  }

  function clearQueueChunkObserver() {
    if (queueChunkObserver) {
      queueChunkObserver.disconnect();
      queueChunkObserver = null;
    }
    flushQueueUpTo = null;
  }

  function makeDragHandle() {
    const handle = document.createElement('span');
    handle.className = 'q-drag-handle';
    handle.setAttribute('role', 'button');
    handle.setAttribute('aria-label', 'ドラッグで並べ替え');
    handle.title = 'ドラッグで並べ替え';
    handle.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16v2H4V7Zm0 4h16v2H4v-2Zm0 4h16v2H4v-2Z"/></svg>';
    handle.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); });
    return handle;
  }

  function buildQueueRow(item, i, currentIndex, customActive) {
    const mobile = isMobile();
    let row = null;
    // Read from the row, which moves without being rebuilt when it is dragged.
    const placed = { ...item, get queueIndex() { return Number(row.dataset.cidx); } };
    row = i === currentIndex ? makeCurrentQueueRow(item) : makeRow(placed, i);
    const isFlash = !!(queueFlashId && item.id === queueFlashId);
    if (isFlash) row.classList.add('queue-flash');
    const lead = document.createElement('span');
    if (i === currentIndex) {
      lead.className = 'q-eq';
      lead.innerHTML = '<i></i><i></i><i></i>';
    } else {
      lead.className = 'q-index';
      lead.textContent = String(i + 1).padStart(2, '0');
      if (i < currentIndex) row.classList.add('q-played');
    }
    row.prepend(lead);
    row.dataset.cidx = String(i);
    if (i !== currentIndex) {
      row.classList.add('queue-draggable');
      if (customActive) row.title = 'ドラッグで並べ替え';
      row.appendChild(makeDragHandle());
      if (!mobile) {
        const rmBtn = document.createElement('button');
        rmBtn.type = 'button';
        rmBtn.className = 'q-remove-btn';
        rmBtn.textContent = '×';
        rmBtn.title = 'キューから削除';
        rmBtn.setAttribute('aria-label', 'キューから削除');
        rmBtn.addEventListener('pointerdown', (e) => e.stopPropagation());
        rmBtn.addEventListener('click', async (e) => {
          e.stopPropagation();
          let baseItems = lastQueueCustomActive ? panelQueue.items.slice() : lastQueueRows.slice();
          let baseIdx = lastQueueCustomActive ? panelQueue.index : currentIndex;
          if (!lastQueueCustomActive) {
            try {
              const seeded = await window.lunar.setCustomQueue({ items: baseItems, index: baseIdx });
              if (seeded && Array.isArray(seeded.items)) {
                panelQueue = seeded;
                baseItems = seeded.items.slice();
                baseIdx = seeded.index;
              }
            } catch { /* fallback to local baseItems */ }
          }
          if (i < 0 || i >= baseItems.length) return;
          baseItems.splice(i, 1);
          const nextIdx = i < baseIdx ? baseIdx - 1 : baseIdx;
          try {
            panelQueue = await window.lunar.setCustomQueue({ items: baseItems, index: nextIdx });
          } catch { /* keep state */ }
          lastQueueSig = '';
          lastQueueItemsSig = '';
          renderContent();
        });
        row.appendChild(rmBtn);
      }
    }
    return { row, isFlash };
  }

  function renderUnifiedQueue(container, rows, currentIndex, customActive) {
    clearQueueChunkObserver();
    panelCurrentIndex = currentIndex;
    lastQueueRows = rows;
    lastQueueCustomActive = customActive;
    const prevScroll = els.sidePanelBody.scrollTop;
    container.textContent = '';
    const head = document.createElement('div');
    head.className = 'section-head';
    const h = document.createElement('h3');
    h.className = 'section-title';
    h.textContent = rows.length ? `キュー (${rows.length}曲)` : 'キュー';
    head.appendChild(h);
    const headActions = document.createElement('div');
    headActions.className = 'queue-head-actions';
    if (currentIndex >= 0) {
      const jumpBtn = document.createElement('button');
      jumpBtn.type = 'button';
      jumpBtn.className = 'suggest-clear';
      jumpBtn.textContent = '現在位置へ';
      jumpBtn.addEventListener('click', () => {
        if (typeof flushQueueUpTo === 'function') flushQueueUpTo(panelCurrentIndex);
        const curRow = wrap.querySelector(`.search-row[data-cidx="${panelCurrentIndex}"]`);
        if (!curRow) return;
        const body = els.sidePanelBody;
        const target = body.scrollTop + curRow.getBoundingClientRect().top - body.getBoundingClientRect().top - 90;
        if (typeof body.scrollTo === 'function') body.scrollTo({ top: Math.max(0, target), behavior: 'smooth' });
        else body.scrollTop = Math.max(0, target);
      });
      headActions.appendChild(jumpBtn);
    }
    if (customActive) {
      const clearBtn = document.createElement('button');
      clearBtn.type = 'button';
      clearBtn.className = 'suggest-clear';
      clearBtn.textContent = 'すべて削除';
      clearBtn.addEventListener('click', async () => {
        panelQueue = await window.lunar.clearCustomQueue();
        lastQueueSig = '';
        lastQueueItemsSig = '';
        renderContent();
      });
      headActions.appendChild(clearBtn);
    }
    if (headActions.children.length) head.appendChild(headActions);
    container.appendChild(head);
    const wrap = document.createElement('div');
    wrap.className = 'section-items';
    let flashRow = null;
    const mobile = isMobile();
    const shouldChunk = mobile && rows.length > 40;
    const initialEnd = shouldChunk
      ? Math.min(rows.length, Math.max(32, currentIndex >= 0 ? currentIndex + 12 : 32))
      : rows.length;
    const frag = document.createDocumentFragment();
    for (let i = 0; i < initialEnd; i++) {
      const { row, isFlash } = buildQueueRow(rows[i], i, currentIndex, customActive);
      if (isFlash) flashRow = row;
      frag.appendChild(row);
    }
    wrap.appendChild(frag);
    if (shouldChunk && initialEnd < rows.length) {
      let offset = initialEnd;
      const sentinel = document.createElement('div');
      sentinel.className = 'chunk-sentinel';
      sentinel.style.height = '1px';
      wrap.appendChild(sentinel);
      const appendUpTo = (targetEnd) => {
        const nextEnd = Math.min(rows.length, targetEnd);
        if (nextEnd <= offset) return;
        const batch = document.createDocumentFragment();
        for (let i = offset; i < nextEnd; i++) {
          const { row } = buildQueueRow(lastQueueRows[i], i, panelCurrentIndex, lastQueueCustomActive);
          batch.appendChild(row);
        }
        offset = nextEnd;
        wrap.insertBefore(batch, sentinel);
        if (offset >= rows.length) {
          sentinel.remove();
          clearQueueChunkObserver();
        }
      };
      flushQueueUpTo = (idx) => appendUpTo(Math.max(offset, idx + 8));
      queueChunkObserver = new IntersectionObserver((entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        if (!wrap.isConnected) { clearQueueChunkObserver(); return; }
        appendUpTo(offset + 30);
      }, { root: els.sidePanelBody, rootMargin: '500px' });
      queueChunkObserver.observe(sentinel);
    }
    if (queueFlashId) queueFlashId = '';
    container.appendChild(wrap);
    const currentRow = currentIndex >= 0 ? wrap.querySelector(`.search-row[data-cidx="${currentIndex}"]`) : null;
    return { prevScroll, flashRow, currentRow };
  }

  function patchQueueCurrentInPlace(oldIdx, newIdx, customActive) {
    const wrap = els.sidePanelBody.querySelector('.section-items');
    if (!wrap) return false;
    if (typeof flushQueueUpTo === 'function' && newIdx >= 0) flushQueueUpTo(newIdx);
    const rows = wrap.querySelectorAll('.search-row');
    const maxIdx = Math.max(oldIdx, newIdx);
    if (!rows.length || (maxIdx >= 0 && rows.length < maxIdx + 1)) return false;
    if (oldIdx !== newIdx) {
      if (oldIdx >= 0 && oldIdx < rows.length && lastQueueRows[oldIdx]) {
        const { row: nextOld } = buildQueueRow(lastQueueRows[oldIdx], oldIdx, newIdx, customActive);
        rows[oldIdx].replaceWith(nextOld);
      }
      if (newIdx >= 0 && newIdx < rows.length && lastQueueRows[newIdx]) {
        const { row: nextNew } = buildQueueRow(lastQueueRows[newIdx], newIdx, newIdx, customActive);
        rows[newIdx].replaceWith(nextNew);
      }
    }
    const updatedRows = wrap.querySelectorAll('.search-row');
    for (let i = 0; i < updatedRows.length; i++) {
      updatedRows[i].classList.toggle('q-played', newIdx >= 0 && i < newIdx);
    }
    panelCurrentIndex = newIdx;
    return true;
  }

  async function renderContent() {
    // A drag in progress owns the DOM; defer re-renders until it ends
    // (replacing rows mid-drag is what made drags intermittently die).
    if (queueDragActive) { queueRerenderPending = true; return; }
    const seq = nextPanelSeq();
    const qs = await window.lunar.getCustomQueue().catch(() => null);
    if (qs && Array.isArray(qs.items)) panelQueue = qs;
    if (seq !== getPanelSeq() || getPanelType() !== 'queue') return;
    const currentVideoId = getCurrentVideoId();
    const scrollToCurrent = queueScrollToCurrentPending;
    queueScrollToCurrentPending = false;
    const applyScroll = (info) => {
      requestAnimationFrame(() => {
        const body = els.sidePanelBody;
        const centerRow = (rowEl) => {
          if (!rowEl) return;
          const bodyRect = body.getBoundingClientRect();
          const rowRect = rowEl.getBoundingClientRect();
          body.scrollTop += rowRect.top - bodyRect.top - 90;
        };
        if (info && info.flashRow) centerRow(info.flashRow);
        else if (scrollToCurrent && info && info.currentRow) centerRow(info.currentRow);
        else if (info) body.scrollTop = info.prevScroll;
      });
    };
    const swapIn = (rows, currentIndex, customActive) => {
      const mobile = isMobile();
      const itemsSig = `${customActive}|${rows.map((i) => i.id).join(',')}`;
      const sig = `${currentIndex}|${itemsSig}`;
      const hasContent = !!els.sidePanelBody.querySelector('.section-block');
      if (mobile && hasContent && !queueFlashId && itemsSig === lastQueueItemsSig) {
        lastQueueSig = sig;
        if (currentIndex !== panelCurrentIndex) {
          patchQueueCurrentInPlace(panelCurrentIndex, currentIndex, customActive);
        }
        if (scrollToCurrent) {
          const curRow = currentIndex >= 0
            ? els.sidePanelBody.querySelector(`.search-row[data-cidx="${currentIndex}"]`)
            : null;
          applyScroll({ currentRow: curRow, prevScroll: els.sidePanelBody.scrollTop });
        }
        return;
      }
      if (sig === lastQueueSig && hasContent && !queueFlashId && !scrollToCurrent) return;
      lastQueueSig = sig;
      lastQueueItemsSig = itemsSig;
      const box = document.createElement('div');
      box.className = 'section-block';
      const info = renderUnifiedQueue(box, rows, currentIndex, customActive);
      els.sidePanelBody.textContent = '';
      els.sidePanelBody.appendChild(box);
      applyScroll(info);
    };
    if (!currentVideoId) {
      if (panelQueue.items.length) swapIn(panelQueue.items, panelQueue.index, panelQueue.index >= 0);
      return;
    }
    const seededEarly = panelQueue.index >= 0 && panelQueue.items.length > 0
      && panelQueue.items[panelQueue.index] && panelQueue.items[panelQueue.index].id === currentVideoId;
    if (isMobile() && seededEarly) {
      swapIn(panelQueue.items, panelQueue.index, true);
      return;
    }
    if (!els.sidePanelBody.querySelector('.section-block')) {
      const skel = document.createElement('div');
      els.sidePanelBody.textContent = '';
      els.sidePanelBody.appendChild(skel);
      renderSkeletons(skel, 6);
    }
    const res = await window.lunar.getQueue(currentVideoId).catch((err) => ({ ok: false, error: (err && err.message) || '不明なエラー' }));
    if (seq !== getPanelSeq() || getPanelType() !== 'queue') return;
    if (!res || !res.ok) {
      if (!els.sidePanelBody.querySelector('.section-block')) {
        els.sidePanelBody.textContent = '';
      }
      els.sidePanelStatus.textContent = `読み込みに失敗しました: ${(res && res.error) || '不明なエラー'}`;
      return;
    }
    const official = (res.page.sections || []).flatMap((s) => s.items || []);
    panelOfficialItems = official;
    const seeded = panelQueue.index >= 0 && panelQueue.items.length > 0
      && panelQueue.items[panelQueue.index] && panelQueue.items[panelQueue.index].id === currentVideoId;
    if (seeded) {
      swapIn(panelQueue.items, panelQueue.index, true);
    } else {
      swapIn(official, official.findIndex((i) => i.id === currentVideoId), false);
    }
  }

  async function open() {
    if (getPanelType() === 'queue') { closeSidePanel(); return; }
    openSidePanelShell('queue', 'Up next');
    const currentVideoId = getCurrentVideoId();
    if (!currentVideoId) {
      els.sidePanelBody.textContent = '';
      els.sidePanelStatus.textContent = '曲を再生してください';
      const qs = await window.lunar.getCustomQueue().catch(() => null);
      if (qs && Array.isArray(qs.items)) panelQueue = qs;
      if (panelQueue.items.length) {
        const box = document.createElement('div');
        box.className = 'section-block';
        els.sidePanelBody.appendChild(box);
        const info = renderUnifiedQueue(box, panelQueue.items, panelQueue.index, panelQueue.index >= 0);
        if (info && info.currentRow) {
          requestAnimationFrame(() => {
            const body = els.sidePanelBody;
            body.scrollTop += info.currentRow.getBoundingClientRect().top - body.getBoundingClientRect().top - 90;
          });
        }
      }
      return;
    }
    queueScrollToCurrentPending = true;
    renderContent();
  }

  function setPanelQueue(q) {
    if (q) panelQueue = q;
  }

  function getPanelQueue() {
    return panelQueue;
  }

  function setFlashId(id) {
    queueFlashId = id || '';
  }

  function requestScrollToCurrent() {
    queueScrollToCurrentPending = true;
  }

  function getDisplayIndex(videoId) {
    const currentVideoId = getCurrentVideoId();
    if (panelQueue.index >= 0 && panelQueue.items[panelQueue.index] && panelQueue.items[panelQueue.index].id === currentVideoId) {
      return panelQueue.items.findIndex((i) => i.id === videoId);
    }
    return panelOfficialItems.findIndex((i) => i.id === videoId);
  }

  function getCurrentIndex() {
    return panelCurrentIndex;
  }

  return {
    bindEvents,
    open,
    renderContent,
    setPanelQueue,
    getPanelQueue,
    setFlashId,
    requestScrollToCurrent,
    getDisplayIndex,
    getCurrentIndex
  };
}
