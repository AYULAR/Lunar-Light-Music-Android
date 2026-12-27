import { barePlId, hiResThumb, greeting } from './utils.js';

const KIND_LABELS = {
  song: '曲',
  video: 'ビデオ',
  artist: 'アーティスト',
  album: 'アルバム',
  playlist: 'プレイリスト'
};

const PAGE_CACHE_TTL_MS = {
  home: 60_000,
  library: 300_000,
  history: 60_000,
  stats: 15_000,
  playlist: 600_000,
  album: 600_000,
  artist: 600_000
};
const MOBILE_PAGE_CACHE_TTL_MS = {
  home: 180_000,
  library: 600_000,
  history: 180_000,
  stats: 60_000,
  playlist: 600_000,
  album: 600_000,
  artist: 600_000
};
// On mobile the cover and the title of these scroll away with their list.
const INLINE_HERO_KINDS = new Set(['playlist', 'artist', 'album']);
const PAGE_CACHE_MAX_AGE_MS = 30 * 60_000;
// Mobile shows an old one of these at once and replaces it when the fresh one arrives.
const MOBILE_STALE_MAX_AGE_MS = 7 * 24 * 60 * 60_000;
const PAGE_CACHE_LS_PREFIX = 'llm_page_cache_v1:';
const PAGE_CACHE_LS_MAX_BYTES = 1_500_000;
const MOBILE_STALE_KINDS = new Set(['home', 'playlist', 'album', 'artist']);
// localStorage is small and shared with the other pages, so only the recent ones of these stay in it.
const RECENT_PAGE_KINDS = new Set(['playlist', 'album', 'artist']);
const RECENT_PAGE_MAX_CHARS = 500_000;
const RECENT_PAGES_KEEP = 40;
const RECENT_PAGES_MAX_CHARS = 2_500_000;
const RECENT_PAGES_KEY = 'llm_page_cache_playlists';
// Pages loaded before they are tapped: a playlist's first page only, and only in memory.
const PREFETCH_DWELL_MS = 500;
const PREFETCH_PARALLEL = 2;
const PREFETCH_KEEP = 30;
const PERSIST_CACHE_KINDS = new Set(['home', 'library']);
const MOBILE_PERSIST_CACHE_KINDS = new Set(['home', 'library', 'history', 'stats', 'playlist', 'album', 'artist']);

function isMobileViewport() {
  return document.body && document.body.classList.contains('is-mobile');
}

function shouldPersistCacheKind(kind) {
  return isMobileViewport()
    ? MOBILE_PERSIST_CACHE_KINDS.has(kind)
    : PERSIST_CACHE_KINDS.has(kind);
}

function cacheMaxAge(kind) {
  return MOBILE_STALE_KINDS.has(kind) && isMobileViewport() ? MOBILE_STALE_MAX_AGE_MS : PAGE_CACHE_MAX_AGE_MS;
}

function pageFingerprint(page) {
  if (!page) return '';
  const secs = page.sections || [];
  let sig = `${page.kind || ''}|${page.title || ''}|${page.subtitle || ''}|${secs.length}`;
  for (let i = 0; i < secs.length; i++) {
    const items = secs[i].items || [];
    const first = items[0] ? items[0].id || items[0].title || '' : '';
    const last = items.length ? (items[items.length - 1].id || items[items.length - 1].title || '') : '';
    sig += `;${items.length}:${first}:${last}`;
  }
  return sig;
}

export function createLibraryViews(deps) {
  const {
    els,
    searchFormEl,
    openItem,
    makeMenuButton,
    openContextMenu,
    optimisticPlay,
    serializeQueueItem,
    sampleArtworkRgb,
    setNav,
    setView,
    pushCurrentNav,
    restorePageScroll,
    syncCurrentHighlight,
    hasSavedPageScroll,
    updateManageBtn,
    refreshMyPlaylists,
    renderSettingsPage,
    renderStatsPage,
    showToast,
    getCurrentSettings,
    nextNavSeq,
    getNavSeq,
    getCurrentNav,
    setCurrentNav,
    getCurrentView,
    setCurrentPageDescription,
    setCurrentPageOwned,
    getLibraryItems,
    setLibraryItems,
    getLocalPlaylists,
    getLastQuery,
    setLastQuery,
    getCurrentFilter,
    setCurrentFilter,
    getSavedSearchQuery,
    getSavedSearchScroll,
    openSettingsPage,
    waitForSplash
  } = deps;

  let chunkObservers = [];
  // Mobile keeps the last few pages as they were drawn, so going back shows them at
  // once and at the same place. Keyed by the page data they were drawn from.
  const KEPT_PAGES = 4;
  const KEPT_PAGE_KINDS = new Set(['home', 'library', 'history', 'playlist', 'album', 'artist']);
  const keptPages = new Map();
  let drawnPage = null;
  let homeDrawn = false;
  let homeMoreObserver = null;
  let homeMoreLoading = false;
  let homeMoreAppended = false;
  const pageCache = new Map();
  let homeRenderToken = 0;
  let pageTouched = false;
  if (els.pageSections && els.pageSections.addEventListener) {
    const onTouch = (e) => { pageTouched = e.touches.length > 0; };
    for (const type of ['touchstart', 'touchend', 'touchcancel']) {
      els.pageSections.addEventListener(type, onTouch, { passive: true });
    }
  }

  function loadPersistedCache(kind, key) {
    try {
      const raw = localStorage.getItem(PAGE_CACHE_LS_PREFIX + key);
      if (!raw) return null;
      const parsed = JSON.parse(raw);
      if (!parsed || !parsed.res || !parsed.res.ok || !Number.isFinite(parsed.at)) return null;
      if (Date.now() - parsed.at > cacheMaxAge(kind)) {
        localStorage.removeItem(PAGE_CACHE_LS_PREFIX + key);
        return null;
      }
      return { at: parsed.at, res: parsed.res, promise: null };
    } catch {
      return null;
    }
  }

  function persistCacheEntry(kind, key, entry) {
    if (!shouldPersistCacheKind(kind)) return;
    try {
      const raw = JSON.stringify({ at: entry.at, res: entry.res });
      if (raw.length > PAGE_CACHE_LS_MAX_BYTES) return;
      const recent = RECENT_PAGE_KINDS.has(kind);
      if (recent) {
        if (raw.length > RECENT_PAGE_MAX_CHARS) {
          localStorage.removeItem(PAGE_CACHE_LS_PREFIX + key);
          return;
        }
        keepRecentPages(key, raw.length, RECENT_PAGES_MAX_CHARS);
      }
      try {
        localStorage.setItem(PAGE_CACHE_LS_PREFIX + key, raw);
      } catch {
        // Full: give up the older pages rather than this one.
        keepRecentPages(recent ? key : '', raw.length, 0);
        localStorage.setItem(PAGE_CACHE_LS_PREFIX + key, raw);
      }
    } catch {
      // ignore quota/serialization errors
    }
  }

  // Moves `key` to the front of the stored pages and drops the oldest beyond `maxChars`.
  function keepRecentPages(key, chars, maxChars) {
    let order = [];
    try { order = JSON.parse(localStorage.getItem(RECENT_PAGES_KEY)) || []; } catch { /* start over */ }
    const kept = key ? [[key, chars]] : [];
    let total = key ? chars : 0;
    for (const entry of order) {
      // v0.2.7 stored the keys alone.
      const [k, size] = Array.isArray(entry)
        ? entry
        : [entry, (localStorage.getItem(PAGE_CACHE_LS_PREFIX + entry) || '').length];
      if (k === key) continue;
      total += size;
      if (total > maxChars || kept.length >= RECENT_PAGES_KEEP) localStorage.removeItem(PAGE_CACHE_LS_PREFIX + k);
      else kept.push([k, size]);
    }
    localStorage.setItem(RECENT_PAGES_KEY, JSON.stringify(kept));
  }

  const prefetched = new Map();
  const prefetchQueue = [];
  let prefetchRunning = 0;

  function runPrefetchQueue() {
    while (prefetchRunning < PREFETCH_PARALLEL && prefetchQueue.length) {
      const { kind, id, card } = prefetchQueue.shift();
      const key = `${kind}:${id}`;
      if (!card.isConnected || prefetched.has(key) || pageCache.has(key)) continue;
      if (localStorage.getItem(PAGE_CACHE_LS_PREFIX + key) !== null) continue;
      prefetchRunning++;
      const entry = { at: Date.now(), promise: null };
      entry.promise = window.lunar.prefetchPage(kind, id).catch(() => null).then((res) => {
        prefetchRunning--;
        const ok = !!(res && res.ok && res.page);
        if (!ok && prefetched.get(key) === entry) prefetched.delete(key);
        runPrefetchQueue();
        return ok ? res : null;
      });
      prefetched.set(key, entry);
      if (prefetched.size > PREFETCH_KEEP) prefetched.delete(prefetched.keys().next().value);
    }
  }

  // Each prefetched page is handed out once: opening it fills in the rest and caches it.
  function takePrefetched(key) {
    const entry = prefetched.get(key);
    prefetched.delete(key);
    return entry && Date.now() - entry.at < MOBILE_PAGE_CACHE_TTL_MS[key.split(':')[0]] ? entry.promise : null;
  }

  const prefetchTimers = new WeakMap();
  const prefetchObserver = typeof IntersectionObserver === 'function'
    ? new IntersectionObserver((entries) => {
        for (const { target, isIntersecting } of entries) {
          clearTimeout(prefetchTimers.get(target));
          if (!isIntersecting) continue;
          prefetchTimers.set(target, setTimeout(() => {
            prefetchObserver.unobserve(target);
            prefetchQueue.push({ kind: target.dataset.prefetch, id: target.dataset.vid, card: target });
            runPrefetchQueue();
          }, PREFETCH_DWELL_MS));
        }
      }, { threshold: 0.5 })
    : null;

  function prefetchWhenSeen(el, item) {
    if (!prefetchObserver || !item.id || !RECENT_PAGE_KINDS.has(item.kind) || !isMobileViewport()) return;
    el.dataset.prefetch = item.kind;
    prefetchObserver.observe(el);
  }

  let cacheEpoch = 0;

  function invalidatePageCache(prefix) {
    cacheEpoch++;
    for (const page of [...keptPages.keys()]) {
      if (!prefix || prefix.startsWith(`${page.kind}:`)) dropKeptPage(page);
    }
    if (!prefix) {
      pageCache.clear();
      prefetched.clear();
      try {
        const toRemove = [];
        for (let i = 0; i < localStorage.length; i++) {
          const k = localStorage.key(i);
          if (k && k.startsWith(PAGE_CACHE_LS_PREFIX)) toRemove.push(k);
        }
        toRemove.forEach((k) => localStorage.removeItem(k));
      } catch {
        // ignore
      }
      return;
    }
    for (const cache of [pageCache, prefetched]) {
      for (const k of [...cache.keys()]) {
        if (k.startsWith(prefix)) cache.delete(k);
      }
    }
    try {
      const toRemove = [];
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (k && k.startsWith(PAGE_CACHE_LS_PREFIX + prefix)) toRemove.push(k);
      }
      toRemove.forEach((k) => localStorage.removeItem(k));
    } catch {
      // ignore
    }
  }

  function isOverlayOpen() {
    const modal = document.getElementById('modalOverlay');
    if (modal && !modal.hidden && modal.style.display !== 'none') return true;
    const ctx = els.contextMenu;
    if (ctx && !ctx.hidden) return true;
    return false;
  }
  let homeHasMore = false;
  let homeSeenSectionKeys = new Set();
  let suggestSeq = 0;
  let suggestTimer = null;
  let suggestBlurTimer = null;
  let activeSuggestIdx = -1;
  function syncSearchClearBtn() {
    if (els.searchClearBtn) els.searchClearBtn.hidden = !els.searchInput.value;
  }
  function setActiveSuggest(nextIdx) {
    const rows = els.searchSuggest ? els.searchSuggest.querySelectorAll('.suggest-row') : [];
    if (!rows.length) {
      activeSuggestIdx = -1;
      return;
    }
    const clamped = nextIdx < -1 ? rows.length - 1 : (nextIdx >= rows.length ? -1 : nextIdx);
    activeSuggestIdx = clamped;
    rows.forEach((r, i) => r.classList.toggle('active', i === clamped));
    if (clamped >= 0 && typeof rows[clamped].scrollIntoView === 'function') {
      rows[clamped].scrollIntoView({ block: 'nearest' });
    }
  }

  function fillSubtitleSegments(el, item, includeDuration = true) {
    const segments = (item.subtitle || '').split(' • ').map((s) => s.trim()).filter(Boolean);
    if (includeDuration && item.duration && !segments.includes(item.duration)) segments.push(item.duration);
    if (!segments.length) {
      el.textContent = item.kind || '';
      return;
    }
    const disableRowLinks = document.body.classList.contains('is-mobile') && (item.kind === 'song' || item.kind === 'video');
    segments.forEach((text, idx) => {
      let target = null;
      if (!disableRowLinks) {
        if (item.artistId && item.artistName && text === item.artistName) {
          target = { kind: 'artist', id: item.artistId };
        } else if (item.albumId && item.albumName && text === item.albumName) {
          target = { kind: 'album', id: item.albumId };
        }
      }
      if (target) {
        const link = document.createElement('span');
        link.className = 'sub-link';
        link.textContent = text;
        link.addEventListener('click', (e) => { e.stopPropagation(); openItem(target); });
        el.appendChild(link);
      } else {
        el.appendChild(document.createTextNode(text));
      }
      if (idx < segments.length - 1) el.appendChild(document.createTextNode(' • '));
    });
  }

  const rowItems = new WeakMap();
  function makeRow(item, index, opts = {}) {
    const btn = document.createElement('div');
    rowItems.set(btn, item);
    btn.className = 'search-row';
    btn.setAttribute('role', 'button');
    btn.tabIndex = 0;
    if (item.id) btn.dataset.vid = item.id;
    if (typeof index === 'number') btn.style.animationDelay = `${Math.min(index * 35, 400)}ms`;
    if (item.thumbnail) {
      const wrap = document.createElement('span');
      wrap.className = 'thumb-wrap' + (item.kind === 'artist' ? ' circle' : '') + (item.kind === 'video' ? ' video' : '');
      const img = document.createElement('img');
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';
      if (item.kind === 'artist') img.className = 'circle';
      img.src = item.thumbnail;
      const play = document.createElement('span');
      play.className = 'thumb-play';
      if (!isMobileViewport()) {
        play.innerHTML = '<svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>';
        wrap.append(img, play);
      } else {
        wrap.append(img);
      }
      btn.appendChild(wrap);
    } else {
      const idx = document.createElement('span');
      idx.className = 'r-index';
      idx.textContent = typeof index === 'number' ? String(index + 1) : '♪';
      btn.appendChild(idx);
    }
    const meta = document.createElement('span');
    meta.className = 'r-meta';
    const title = document.createElement('span');
    title.className = 'r-title';
    title.textContent = item.title;
    const sub = document.createElement('span');
    sub.className = 'r-sub';
    fillSubtitleSegments(sub, item, false);
    meta.append(title, sub);
    btn.appendChild(meta);
    if (item.kind !== 'song' && item.kind !== 'video') {
      const badge = document.createElement('span');
      badge.className = 'kind-badge';
      badge.textContent = KIND_LABELS[item.kind] || item.kind;
      btn.appendChild(badge);
      prefetchWhenSeen(btn, item);
    } else if (item.duration) {
      const dur = document.createElement('span');
      dur.className = 'r-duration';
      dur.textContent = item.duration;
      btn.appendChild(dur);
    }
    const eq = document.createElement('span');
    eq.className = 'eq';
    eq.innerHTML = '<i></i><i></i><i></i>';
    btn.appendChild(eq);
    if (opts.onDeleteItem && !isMobileViewport()) {
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'row-delete';
      del.textContent = '×';
      del.title = '履歴から削除';
      del.setAttribute('aria-label', '履歴から削除');
      del.addEventListener('click', (e) => {
        e.stopPropagation();
        opts.onDeleteItem(item, btn);
      });
      btn.appendChild(del);
    }
    const menuExtra = opts && opts.onDeleteItem ? { onDeleteItem: opts.onDeleteItem, rowEl: btn } : null;
    btn.appendChild(makeMenuButton(item, menuExtra));
    btn.addEventListener('click', () => openItem(item));
    btn.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      openContextMenu(item, btn, { x: e.clientX, y: e.clientY }, menuExtra);
    });
    btn.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); openItem(item); }
    });
    return btn;
  }

  function makeCard(item, index, opts = {}) {
    const btn = document.createElement('div');
    btn.className = 'card-item';
    btn.setAttribute('role', 'button');
    btn.tabIndex = 0;
    if (item.id) btn.dataset.vid = item.id;
    if (typeof index === 'number') btn.style.animationDelay = `${Math.min(index * 40, 480)}ms`;
    if (item.thumbnail) {
      const img = document.createElement('img');
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';
      if (item.kind === 'artist') img.className = 'circle';
      img.src = item.thumbnail;
      btn.appendChild(img);
    } else {
      const ph = document.createElement('div');
      ph.className = 'card-ph';
      ph.textContent = (item.title || '♪').charAt(0);
      btn.appendChild(ph);
    }
    const title = document.createElement('span');
    title.className = 'card-title';
    title.textContent = item.title;
    const sub = document.createElement('span');
    sub.className = 'card-sub';
    sub.textContent = item.subtitle || item.kind || '';
    btn.append(title, sub);
    const menuExtra = opts && opts.onDeleteItem ? { onDeleteItem: opts.onDeleteItem, rowEl: btn } : null;
    btn.appendChild(makeMenuButton(item, menuExtra));
    btn.addEventListener('click', () => openItem(item));
    btn.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      openContextMenu(item, btn, { x: e.clientX, y: e.clientY }, menuExtra);
    });
    btn.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); openItem(item); }
    });
    prefetchWhenSeen(btn, item);
    return btn;
  }

  function renderSkeletons(container, count = 6) {
    container.textContent = '';
    const widths = [88, 62, 74, 50, 81, 66, 58, 77];
    for (let i = 0; i < count; i++) {
      const row = document.createElement('div');
      row.className = 'skeleton-row';
      const thumb = document.createElement('div');
      thumb.className = 'sk-thumb';
      const lines = document.createElement('div');
      lines.className = 'sk-lines';
      const l1 = document.createElement('div');
      l1.className = 'sk-line';
      l1.style.width = `${widths[i % widths.length]}%`;
      const l2 = document.createElement('div');
      l2.className = 'sk-line short';
      l2.style.width = `${Math.max(34, widths[(i + 3) % widths.length] - 18)}%`;
      lines.append(l1, l2);
      row.append(thumb, lines);
      container.appendChild(row);
    }
  }

  function makeCarousel(items) {
    const car = document.createElement('div');
    car.className = 'card-carousel';
    items.forEach((item, i) => car.appendChild(makeCard(item, i)));
    return car;
  }

  function sectionHead(title, scroller) {
    const head = document.createElement('div');
    head.className = 'section-head';
    const h = document.createElement('h3');
    h.className = 'section-title';
    h.textContent = title;
    head.appendChild(h);
    if (scroller) {
      const nav = document.createElement('div');
      nav.className = 'carousel-nav';
      for (const dir of [-1, 1]) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'glass-btn';
        b.textContent = dir < 0 ? '‹' : '›';
        b.title = dir < 0 ? '前へ' : '次へ';
        b.addEventListener('click', () => scroller.scrollBy({ left: dir * 560, behavior: 'smooth' }));
        nav.appendChild(b);
      }
      head.appendChild(nav);
    }
    return head;
  }

  function dropKeptPage(page) {
    const kept = keptPages.get(page);
    if (!kept) return;
    kept.observers.forEach((obs) => obs.disconnect());
    keptPages.delete(page);
  }

  function keepDrawnPage() {
    const page = drawnPage;
    drawnPage = null;
    if (!page || !isMobileViewport() || !KEPT_PAGE_KINDS.has(page.kind)) return;
    if (page.kind === 'home' && !homeDrawn) return;
    if (page.kind === 'library' && !els.libraryChips.querySelector('.chip.active[data-kind="all"]')) return;
    dropKeptPage(page);
    const nodes = document.createDocumentFragment();
    for (const el of [...els.pageSections.children]) {
      if (el === els.pageHero || el === els.homeExtras || el.classList.contains('home-more-sentinel')) continue;
      el.classList.add('kept');
      nodes.appendChild(el);
    }
    keptPages.set(page, {
      nodes,
      observers: chunkObservers,
      growRows,
      more: { seen: homeSeenSectionKeys, hasMore: homeHasMore, appended: homeMoreAppended }
    });
    chunkObservers = [];
    if (keptPages.size > KEPT_PAGES) dropKeptPage(keptPages.keys().next().value);
  }

  // Puts a kept page back. False when there is none.
  function showKeptPage(page) {
    const kept = keptPages.get(page);
    if (!kept) return false;
    keptPages.delete(page);
    clearChunkObservers();
    chunkObservers = kept.observers;
    growRows = kept.growRows;
    els.pageSections.textContent = '';
    els.pageSections.appendChild(kept.nodes);
    // Tracks that arrived while the page was away.
    if (page.kind === 'playlist' && growRows) growRows();
    syncCurrentHighlight();
    return kept;
  }

  function clearChunkObservers() {
    for (const obs of chunkObservers) obs.disconnect();
    chunkObservers = [];
  }

  // Renders what was added to the last song list after it was drawn.
  let growRows = null;
  function renderChunked(parent, items, makeEl, initialCount, chunkSize) {
    const mobile = isMobileViewport();
    const initN = initialCount ?? (mobile ? 16 : 36);
    const stepN = chunkSize ?? (mobile ? 24 : 40);
    if (!items || !items.length) return;
    const firstEnd = Math.min(items.length, initN);
    const frag = document.createDocumentFragment();
    for (let i = 0; i < firstEnd; i++) {
      frag.appendChild(makeEl(items[i], i));
    }
    parent.appendChild(frag);

    let offset = firstEnd;
    let waiting = false;
    const watch = () => {
      if (waiting || offset >= items.length) return;
      waiting = true;
      const sentinel = document.createElement('div');
      sentinel.className = 'chunk-sentinel';
      sentinel.style.height = '1px';
      // Scroll anchoring to the sentinel would keep it in view, and the list stuck.
      if (mobile) sentinel.style.overflowAnchor = 'none';
      parent.appendChild(sentinel);

      const obs = new IntersectionObserver((entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        if (!parent.isConnected) {
          obs.disconnect();
          return;
        }
        const nextEnd = Math.min(items.length, offset + stepN);
        const batch = document.createDocumentFragment();
        for (let i = offset; i < nextEnd; i++) {
          batch.appendChild(makeEl(items[i], i));
        }
        offset = nextEnd;
        parent.insertBefore(batch, sentinel);
        if (offset >= items.length) {
          sentinel.remove();
          obs.disconnect();
          waiting = false;
        } else if (mobile) {
          // Only a change is reported, so ask again in case it is still in view.
          obs.unobserve(sentinel);
          obs.observe(sentinel);
        }
      }, { root: els.pageSections, rootMargin: '600px' });
      obs.observe(sentinel);
      chunkObservers.push(obs);
    };
    watch();
    // Call again after adding to `items` to have the new ones rendered too.
    return watch;
  }
  function renderSections(container, sections, opts = {}) {
    const numbered = !!opts.numbered;
    const cards = !!opts.cards;
    if (!opts.append) {
      clearChunkObservers();
      container.textContent = '';
    }
    for (const sec of sections || []) {
      if (!sec.items || !sec.items.length) continue;
      const block = document.createElement('div');
      block.className = 'section-block';
      const songItems = sec.items.filter((i) => i.kind === 'song' || i.kind === 'video');
      const cardItems = sec.items.filter((i) => i.kind !== 'song' && i.kind !== 'video');
      if (cards && cardItems.length && opts.grid) {
        if (sec.title) {
          const h = document.createElement('h3');
          h.className = 'section-title';
          h.textContent = sec.title;
          block.appendChild(h);
        }
        const grid = document.createElement('div');
        grid.className = 'card-grid';
        renderChunked(grid, cardItems, (item, i) => makeCard(item, i));
        block.appendChild(grid);
      } else if (cards && cardItems.length) {
        const car = makeCarousel(cardItems);
        block.appendChild(sectionHead(sec.title || '', car));
        block.appendChild(car);
      } else if (sec.title) {
        const h = document.createElement('h3');
        h.className = 'section-title';
        h.textContent = sec.title;
        block.appendChild(h);
      }
      if (songItems.length || !cards) {
        const list = document.createElement('div');
        list.className = 'section-items' + (opts.twoCol ? ' two-col' : '');
        const rows = cards ? songItems : sec.items;
        growRows = renderChunked(list, rows, (item, i) => makeRow(item, numbered ? i : undefined, opts)) || null;
        block.appendChild(list);
      }
      container.appendChild(block);
    }
  }

  // Mobile home: draws what fills the screen now, and each further section in its
  // own task after the paint, so switching to Home does not wait for all of them.
  function renderHomeSections(sections, onDone) {
    const token = ++homeRenderToken;
    const opts = { cards: true, twoCol: true, grid: true };
    let count = sections.length;
    if (isMobileViewport() && !hasSavedPageScroll()) {
      const FIRST_SCREEN_ITEMS = 12;
      let items = 0;
      count = 0;
      while (count < sections.length && items < FIRST_SCREEN_ITEMS) {
        items += (sections[count++].items || []).length;
      }
    }
    renderSections(els.pageSections, sections.slice(0, count), opts);
    if (count >= sections.length) {
      onDone();
      return;
    }
    const next = () => {
      if (token !== homeRenderToken) return;
      renderSections(els.pageSections, [sections[count++]], { ...opts, append: true });
      if (count < sections.length) setTimeout(next, 0);
      else onDone();
    };
    requestAnimationFrame(() => setTimeout(next, 0));
  }

  function homeSecKey(sec) {
    const items = sec.items || [];
    const first = items[0];
    return `${sec.title || ''}|${first ? first.id : ''}|${items.length}`;
  }

  function stopHomeMore() {
    if (homeMoreObserver) { homeMoreObserver.disconnect(); homeMoreObserver = null; }
    homeMoreLoading = false;
    homeMoreAppended = false;
    homeHasMore = false;
  }

  function setupHomeMore(page, more = null) {
    stopHomeMore();
    homeDrawn = true;
    const setupNavSeq = getNavSeq();
    homeSeenSectionKeys = more ? more.seen : new Set((page.sections || []).map(homeSecKey));
    homeHasMore = more ? more.hasMore : !!page.hasMore;
    homeMoreAppended = !!(more && more.appended);
    if (!homeHasMore) return;
    const sentinel = document.createElement('div');
    sentinel.className = 'home-more-sentinel';
    els.pageSections.appendChild(sentinel);
    homeMoreObserver = new IntersectionObserver(async (entries) => {
      if (!entries.some((e) => e.isIntersecting) || homeMoreLoading || !homeHasMore) return;
      homeMoreLoading = true;
      let failed = false;
      try {
        const res = await window.lunar.getHomeMore();
        if (setupNavSeq !== getNavSeq()) return;
        if (res && res.ok) {
          const fresh = (res.sections || []).filter((s) => {
            const k = homeSecKey(s);
            if (homeSeenSectionKeys.has(k)) return false;
            homeSeenSectionKeys.add(k);
            return true;
          });
          if (fresh.length) {
            homeMoreAppended = true;
            renderSections(els.pageSections, fresh, { cards: true, twoCol: true, grid: true, append: true });
          }
          homeHasMore = !!res.hasMore;
        } else {
          failed = true;
        }
      } catch {
        if (setupNavSeq !== getNavSeq()) return;
        failed = true;
      } finally {
        if (setupNavSeq === getNavSeq()) homeMoreLoading = false;
      }
      if (setupNavSeq !== getNavSeq()) return;
      if (failed) {
        // Asked for again after a while if the end is still in sight, or when it comes back.
        homeMoreObserver.unobserve(sentinel);
        const observer = homeMoreObserver;
        setTimeout(() => {
          if (observer === homeMoreObserver && sentinel.isConnected) observer.observe(sentinel);
        }, 5000);
      } else if (homeHasMore) {
        els.pageSections.appendChild(sentinel);
        // Ask again even if the new shelves were too short to push it out of range.
        homeMoreObserver.unobserve(sentinel);
        homeMoreObserver.observe(sentinel);
      } else sentinel.remove();
    }, { root: els.pageSections, rootMargin: '800px' });
    homeMoreObserver.observe(sentinel);
  }

  function renderEmptyCard(container, title, subtitle, actions = []) {
    container.textContent = '';
    const card = document.createElement('div');
    card.className = 'page-empty-card';
    const h = document.createElement('h3');
    h.textContent = title;
    const p = document.createElement('p');
    p.textContent = subtitle;
    card.append(h, p);
    if (actions.length) {
      const row = document.createElement('div');
      row.className = 'page-empty-actions';
      for (const a of actions) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'chip' + (a.primary ? ' active' : '');
        b.textContent = a.label;
        b.addEventListener('click', a.onClick);
        row.appendChild(b);
      }
      card.appendChild(row);
    }
    container.appendChild(card);
  }

  function renderLibraryFilter(kind, restore) {
    const items = getLibraryItems().filter((i) => kind === 'all' || i.kind === kind);
    if (!items.length) {
      renderEmptyCard(
        els.pageSections,
        'アイテムがありません',
        'このカテゴリにはまだ項目がありません。検索やホームから追加できます。'
      );
    } else {
      renderSections(els.pageSections, [{ title: '', items }], { cards: true, grid: true });
    }
    if (restore) restorePageScroll();
  }

  function placeInlineHero(kind) {
    if (!isMobileViewport() || !INLINE_HERO_KINDS.has(kind)) return;
    els.pageSections.prepend(els.pageHero);
    els.pageView.classList.add('hero-inline');
  }

  // Shows what the tapped item already told us while the page is loading.
  function showPreview(kind, item) {
    if (!isMobileViewport() || !INLINE_HERO_KINDS.has(kind) || !item || !item.title) return;
    els.pageTitle.textContent = item.title;
    els.pageHero.classList.toggle('artist-hero', kind === 'artist');
    if (!item.thumbnail) return;
    els.pageThumb.src = item.thumbnail;
    els.pageThumb.style.display = '';
    els.pageThumb.style.borderRadius = kind === 'artist' ? '' : '16px';
    previewThumb = item.thumbnail;
  }

  // Replaces the preview's picture only once the page's own one can be drawn.
  let previewThumb = '';
  function setPageThumb(url) {
    const replacing = previewThumb && els.pageThumb.getAttribute('src') === previewThumb;
    previewThumb = '';
    if (!replacing) {
      els.pageThumb.src = url;
      return;
    }
    const seq = getNavSeq();
    const next = new Image();
    next.src = url;
    next.decode().catch(() => {}).then(() => {
      if (seq === getNavSeq()) els.pageThumb.src = url;
    });
  }

  function renderPage(page) {
    if (drawnPage !== page) drawnPage = null;
    homeDrawn = false;
    const kept = showKeptPage(page);
    renderPageContent(page, kept);
    drawnPage = page;
  }

  let quickPicksPage = null;
  function renderPageContent(page, kept) {
    if (els.pageView) els.pageView.dataset.kind = page.kind || '';
    setNav(page.kind === 'home' ? 'home' : page.kind === 'library' ? 'library' : page.kind === 'history' ? 'history' : page.kind === 'stats' ? 'stats' : page.kind === 'settings' ? 'settings' : '');
    els.pageHero.classList.toggle('artist-hero', page.kind === 'artist');
    els.pageHero.classList.toggle('root-hero', ['home', 'library', 'history', 'stats', 'settings'].includes(page.kind));
    els.pageTitle.textContent = page.kind === 'home' ? greeting() : (page.title || '');
    els.pageSubtitle.textContent = page.kind === 'home' ? 'あなたへのおすすめ' : (page.subtitle || '');
    const desc = page.description || '';
    setCurrentPageDescription(desc);
    els.pageDescription.textContent = desc;
    els.pageDescription.hidden = !desc;
    if (page.thumbnail) {
      setPageThumb(hiResThumb(page.thumbnail, isMobileViewport() ? 480 : 1600));
      els.pageThumb.style.display = '';
      els.pageThumb.style.borderRadius = page.kind === 'artist' ? '' : '16px';
    } else {
      els.pageThumb.removeAttribute('src');
      els.pageThumb.style.display = 'none';
    }
    if (page.playAll && page.playAll.id) {
      els.pagePlayAll.hidden = false;
      els.pagePlayAll.onclick = () => {
        optimisticPlay(page.playAll);
        window.lunar.playVideo(page.playAll.id, page.playAll.playlistId || '', page.playAll);
      };
      els.pageShuffle.hidden = false;
      els.pageShuffle.onclick = () => {
        const songs = page.kind === 'album' || page.kind === 'playlist'
          ? (page.sections || []).flatMap((s) => s.items || []).filter((i) => i.id && (i.kind === 'song' || i.kind === 'video'))
          : [];
        const first = songs[Math.floor(Math.random() * songs.length)] || page.playAll;
        optimisticPlay(first);
        window.lunar.playVideo(first.id, page.playAll.playlistId || '', first, { shuffle: true });
      };
    } else {
      els.pagePlayAll.hidden = true;
      els.pagePlayAll.onclick = null;
      els.pageShuffle.hidden = true;
      els.pageShuffle.onclick = null;
    }
    setCurrentPageOwned(page.kind === 'playlist' && 'owned' in page ? page.owned : null);
    els.libraryChips.hidden = page.kind !== 'library';
    updateManageBtn();
    if (page.kind === 'playlist') refreshMyPlaylists();
    if (page.kind === 'settings') {
      renderSettingsPage();
      return;
    }
    if (page.kind === 'stats') {
      renderStatsPage(page.stats);
      return;
    }
    els.homeExtras.hidden = page.kind !== 'home';
    if (page.kind === 'home') {
      const picks = page.quickPicks && page.quickPicks.length
        ? page.quickPicks
        : (page.sections || []).flatMap((s) => s.items || []).filter((i) => i.kind === 'song' || i.kind === 'video').slice(0, 6);
      const samePicks = kept && quickPicksPage === page;
      quickPicksPage = page;
      els.homeExtras.classList.toggle('kept', !!samePicks);
      if (!samePicks) els.quickPicks.textContent = '';
      const isMobile = document.body.classList.contains('is-mobile');
      if (!samePicks) picks.forEach((item, i) => {
        const tile = document.createElement(isMobile ? 'div' : 'button');
        if (isMobile) {
          tile.setAttribute('role', 'button');
          tile.tabIndex = 0;
        } else {
          tile.type = 'button';
        }
        tile.className = 'quick-tile';
        rowItems.set(tile, item);
        tile.dataset.vid = item.id || '';
        tile.style.animationDelay = `${Math.min(i * 45, 400)}ms`;
        if (item.thumbnail) {
          const img = document.createElement('img');
          img.alt = '';
          img.loading = 'lazy';
          img.decoding = 'async';
          img.src = item.thumbnail;
          tile.appendChild(img);
        }
        const meta = document.createElement('span');
        meta.className = 'r-meta';
        const t = document.createElement('span');
        t.className = 'r-title';
        t.textContent = item.title;
        const sub = document.createElement('span');
        sub.className = 'r-sub';
        sub.textContent = item.subtitle || '';
        meta.append(t, sub);
        tile.appendChild(meta);
        if (isMobile) {
          tile.appendChild(makeMenuButton(item));
          tile.addEventListener('click', (e) => {
            if (e.target.closest && e.target.closest('.row-menu-btn')) return;
            openItem(item);
          });
          tile.addEventListener('contextmenu', (e) => {
            e.preventDefault();
            openContextMenu(item, tile, { x: e.clientX, y: e.clientY });
          });
          tile.addEventListener('keydown', (e) => {
            if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); openItem(item); }
          });
        } else {
          tile.addEventListener('click', () => openItem(item));
        }
        els.quickPicks.appendChild(tile);
      });
      const sections = [...(page.sections || [])];
      if (!picks.length && !sections.length) {
        els.homeExtras.hidden = true;
        renderEmptyCard(
          els.pageSections,
          'ホームを読み込めませんでした',
          'ネットワーク接続を確認して再試行してください。',
          [{ label: '再試行', primary: true, onClick: () => openPage(greeting(), () => window.lunar.getHome(), { kind: 'home', push: false }) }]
        );
        return;
      }
      // Drop the feed's own quick-picks shelf only when the tiles above
      // already cover most of it (history-based picks leave it intact).
      const pickIds = new Set(picks.map((i) => i.id));
      const firstSongsIdx = sections.findIndex((s) => (s.items || []).some((i) => i.kind === 'song' || i.kind === 'video'));
      if (firstSongsIdx >= 0) {
        const secItems = sections[firstSongsIdx].items || [];
        const overlap = secItems.filter((i) => pickIds.has(i.id)).length;
        if (secItems.length && overlap >= Math.max(3, secItems.length / 2)) sections.splice(firstSongsIdx, 1);
      }
      stopHomeMore();
      if (kept) setupHomeMore(page, kept.more);
      else renderHomeSections(sections, () => setupHomeMore(page));
      els.pageSections.prepend(els.homeExtras);
      // On mobile the greeting scrolls away with the feed.
      if (isMobileViewport()) {
        els.pageSections.prepend(els.pageHero);
        els.pageView.classList.add('hero-scrolls');
      }
      restorePageScroll();
      return;
    }
    if (page.kind === 'library') {
      const items = (page.sections || []).flatMap((s) => s.items || []);
      const libSeen = new Set(items.map((i) => barePlId(i.id)));
      for (const lp of getLocalPlaylists()) {
        if (!libSeen.has(barePlId(lp.id))) {
          items.push({ kind: 'playlist', id: lp.id, title: lp.title, thumbnail: lp.thumbnail || '', subtitle: 'プレイリスト' });
        }
      }
      setLibraryItems(items);
      els.libraryChips.querySelectorAll('.chip[data-kind]').forEach((c) => {
        c.classList.toggle('active', c.dataset.kind === 'all');
      });
      if (kept) restorePageScroll();
      else renderLibraryFilter('all', true);
      return;
    }
    if (page.kind === 'history') {
      if (!kept) renderSections(els.pageSections, page.sections, {
        onDeleteItem: async (item, rowEl) => {
          rowEl.remove();
          const res = await window.lunar.deleteHistoryItem(item.id).catch((err) => ({ ok: false, error: err.message }));
          invalidatePageCache('history:');
          if (!res || !res.ok) {
            showToast({
              title: '履歴から削除できませんでした',
              artist: (res && res.error) || item.title
            });
            openPage('履歴', () => window.lunar.getHistory(), { kind: 'history', push: false, force: true });
          }
        }
      });
      restorePageScroll();
      return;
    }
    const numbered = page.kind === 'album' || page.kind === 'playlist';
    if (!kept) renderSections(els.pageSections, page.sections, { numbered, cards: page.kind === 'home' || page.kind === 'artist' });
    placeInlineHero(page.kind);
    restorePageScroll();
  }

  // Adds the tracks after the first page to `res` itself, so the list on screen grows.
  async function loadPlaylistRest(id, res) {
    const { page } = res;
    const { token, secs, subtitle } = page.more;
    const { items } = page.sections[0];
    delete page.more;
    const rest = await window.lunar
      .openPlaylistRest(id, token, items.map((i) => i.id), secs, subtitle)
      .catch(() => null);
    if (rest && rest.ok) {
      items.push(...rest.items);
      page.subtitle = rest.subtitle;
    }
    // Keep what there is on screen, but don't save half a playlist.
    if (!rest || !rest.ok || !rest.complete) res.incomplete = true;
    return res;
  }

  async function openPage(title, factory, opts = {}) {
    const seq = nextNavSeq();
    if (opts.push !== false) pushCurrentNav();
    const kind = opts.kind || '';
    const cacheable = Object.prototype.hasOwnProperty.call(PAGE_CACHE_TTL_MS, kind);
    const cacheKey = cacheable ? (opts.cacheKey || `${kind}:${opts.id || ''}`) : '';
    const ttlMap = isMobileViewport() ? MOBILE_PAGE_CACHE_TTL_MS : PAGE_CACHE_TTL_MS;
    const ttlMs = cacheable ? ttlMap[kind] : 0;

    setCurrentNav({ type: 'page', kind, id: opts.id || '', title });
    setView('page');
    els.pageTitle.textContent = title;
    els.pageSubtitle.textContent = '';
    els.pageDescription.hidden = true;
    els.pageDescription.textContent = '';
    els.pageThumb.style.display = 'none';
    els.pagePlayAll.hidden = true;
    els.pageShuffle.hidden = true;
    els.pageManageBtn.hidden = true;
    els.pageSaveBtn.hidden = true;
    els.libraryChips.hidden = true;
    els.homeExtras.hidden = true;
    if (els.pageHero.parentElement !== els.pageView) els.libraryChips.before(els.pageHero);
    els.pageView.classList.remove('hero-scrolls', 'hero-inline');
    previewThumb = '';
    keepDrawnPage();
    stopHomeMore();
    homeRenderToken++;
    clearChunkObservers();
    els.pageSections.textContent = '';
    // A page drawn at once would otherwise keep how far the last one was scrolled.
    els.pageSections.scrollTop = 0;
    els.pageStatus.textContent = '';
    els.pageHero.classList.remove('artist-hero');
    els.pageHero.classList.toggle('root-hero', ['home', 'library', 'history', 'stats', 'settings'].includes(kind));

    let entry = null;
    if (cacheable && !opts.force) {
      entry = pageCache.get(cacheKey) || null;
      if (!entry && shouldPersistCacheKind(kind)) {
        entry = loadPersistedCache(kind, cacheKey);
        if (entry) pageCache.set(cacheKey, entry);
      }
      if (!entry && kind === 'home' && typeof window.lunar.getHomeCached === 'function') {
        const diskRes = await window.lunar.getHomeCached().catch(() => null);
        if (seq !== getNavSeq()) return;
        if (diskRes && diskRes.ok && diskRes.page) {
          entry = { at: Number(diskRes.savedAt) || 0, res: diskRes, promise: null };
          pageCache.set(cacheKey, entry);
          persistCacheEntry(kind, cacheKey, entry);
        }
      }
      if (entry && entry.res && Date.now() - entry.at > cacheMaxAge(kind)) {
        pageCache.delete(cacheKey);
        entry = null;
      }
    }

    // `onFirst` gets a playlist's first page while the rest is still loading.
    const startFetch = (onFirst) => {
      const existing = cacheable ? pageCache.get(cacheKey) : null;
      if (existing && existing.promise && !opts.force) {
        const { first } = existing.promise;
        if (onFirst && first) {
          if (first.res) onFirst(first.res);
          else first.waiting.push(onFirst);
        }
        return existing.promise;
      }
      const first = { res: null, waiting: onFirst ? [onFirst] : [] };
      const startEpoch = cacheEpoch;
      const early = RECENT_PAGE_KINDS.has(kind) && !opts.force ? takePrefetched(cacheKey) : null;
      const promise = (early ? early.then((res) => res || factory()) : factory())
        .catch((err) => ({ ok: false, error: (err && err.message) || '不明なエラー' }))
        .then((res) => {
          if (!res || !res.ok || !res.page || !res.page.more) return res;
          first.res = res;
          first.waiting.forEach((fn) => fn(res));
          return loadPlaylistRest(opts.id || '', res);
        })
        .then((res) => {
          if (cacheable && res && res.ok && !res.incomplete && cacheEpoch === startEpoch) {
            const nextEntry = { at: Date.now(), res, promise: null };
            pageCache.set(cacheKey, nextEntry);
            persistCacheEntry(kind, cacheKey, nextEntry);
          } else if (cacheable) {
            const cur = pageCache.get(cacheKey);
            if (cur && cur.promise === promise) cur.promise = null;
          }
          return res;
        });
      promise.first = first;
      if (cacheable) {
        if (existing) existing.promise = promise;
        else pageCache.set(cacheKey, { at: 0, res: null, promise });
      }
      return promise;
    };

    const showError = (res) => {
      els.pageSections.textContent = '';
      if (res && res.needsLogin) {
        els.pageStatus.textContent = 'ログインが必要です。設定画面の「YouTube Music 認証」からログインしてください。';
        renderEmptyCard(
          els.pageSections,
          'YouTube Music にログインしていません',
          'ライブラリや個人用プレイリストを表示するには、設定画面から Cookie 認証またはアプリ内ログインを行ってください。',
          typeof openSettingsPage === 'function'
            ? [{ label: '設定でログイン', primary: true, onClick: () => openSettingsPage() }]
            : []
        );
      } else {
        const errText = (res && res.error) || '不明なエラー';
        els.pageStatus.textContent = `読み込みに失敗しました: ${errText}`;
        renderEmptyCard(
          els.pageSections,
          '読み込みに失敗しました',
          errText,
          [{ label: '再試行', primary: true, onClick: () => openPage(title, factory, { ...opts, push: false, force: true }) }]
        );
      }
      placeInlineHero(kind);
    };

    if (entry && entry.res && entry.res.ok) {
      const mobileDiff = isMobileViewport();
      const renderedSig = mobileDiff
        ? pageFingerprint(entry.res.page)
        : (() => {
            try { return JSON.stringify(entry.res.page); } catch { return ''; }
          })();
      if (opts.afterSplash && typeof waitForSplash === 'function') {
        renderSkeletons(els.pageSections, 6);
        await waitForSplash();
        await new Promise((r) => requestAnimationFrame(r));
        if (seq !== getNavSeq()) return;
      }
      els.pageSections.textContent = '';
      els.pageStatus.textContent = '';
      renderPage(entry.res.page);

      if (Date.now() - entry.at >= ttlMs) {
        startFetch().then(async (res) => {
          if (!res || !res.ok || res.incomplete) return;
          if (seq !== getNavSeq()) return;
          if (mobileDiff && MOBILE_STALE_KINDS.has(kind)) {
            // Never swap the feed under a finger or away from where the user has
            // scrolled to: the fresh one is cached and shown on the next visit.
            while (pageTouched) await new Promise((r) => setTimeout(r, 150));
            if (seq !== getNavSeq() || els.pageSections.scrollTop > 8) return;
          }
          if (isOverlayOpen()) return;
          if (kind === 'home' && homeMoreAppended) return;
          const freshSig = mobileDiff
            ? pageFingerprint(res.page)
            : (() => {
                try { return JSON.stringify(res.page); } catch { return ''; }
              })();
          if (freshSig && freshSig === renderedSig) return;
          const prevScroll = els.pageSections.scrollTop;
          renderPage(res.page);
          els.pageSections.scrollTop = prevScroll;
        });
      }
      return;
    }

    renderSkeletons(els.pageSections, 6);
    showPreview(kind, opts.preview);
    placeInlineHero(kind);
    let shown = null;
    const res = await startFetch((firstPage) => {
      if (shown || seq !== getNavSeq()) return;
      shown = firstPage;
      renderPage(firstPage.page);
    });
    if (opts.afterSplash && typeof waitForSplash === 'function') {
      await waitForSplash();
      await new Promise((r) => requestAnimationFrame(r));
    }
    if (seq !== getNavSeq()) return;
    if (!res || !res.ok) {
      showError(res);
      return;
    }
    els.pageStatus.textContent = '';
    if (shown === res) {
      // Already on screen: only the later tracks and the totals are new.
      els.pageSubtitle.textContent = res.page.subtitle || '';
      if (growRows) growRows();
      return;
    }
    renderPage(res.page);
  }

  // Loads the page on screen again and redraws it in place when it has changed.
  async function refreshPage(kind, factory) {
    const seq = getNavSeq();
    const epoch = cacheEpoch;
    const key = `${kind}:`;
    const res = await factory().catch((err) => ({ ok: false, error: (err && err.message) || '不明なエラー' }));
    if (!res || !res.ok) return res;
    if (cacheEpoch === epoch) {
      const entry = { at: Date.now(), res, promise: null };
      pageCache.set(key, entry);
      persistCacheEntry(kind, key, entry);
    }
    if (seq !== getNavSeq()) return res;
    if (drawnPage && pageFingerprint(drawnPage) === pageFingerprint(res.page)) return res;
    const chip = els.libraryChips.querySelector('.chip.active');
    renderPage(res.page);
    if (kind === 'library' && chip && chip.dataset.kind !== 'all') chip.click();
    return res;
  }

  const SEARCH_GROUPS = [
    ['songs', '曲'], ['videos', 'ビデオ'], ['albums', 'アルバム'],
    ['artists', 'アーティスト'], ['playlists', 'プレイリスト']
  ];
  // The list that shows each group, and how many of the group's items are in it.
  const searchGroupEls = new Map();

  function renderSearchAll(data) {
    els.searchList.textContent = '';
    searchGroupEls.clear();
    let total = 0;
    for (const [key, label] of SEARCH_GROUPS) {
      const items = (data.groups && data.groups[key]) || [];
      total += items.length;
      if (!items.length) continue;
      const block = document.createElement('div');
      block.className = 'section-block';
      if (key === 'albums' || key === 'playlists') {
        const car = makeCarousel(items);
        block.append(sectionHead(label, car), car);
        searchGroupEls.set(key, { el: car, count: items.length });
      } else {
        const h = document.createElement('h3');
        h.className = 'section-title';
        h.textContent = label;
        const list = document.createElement('div');
        list.className = 'section-items';
        items.forEach((item) => list.appendChild(makeRow(item)));
        block.append(h, list);
        searchGroupEls.set(key, { el: list, count: items.length });
      }
      els.searchList.appendChild(block);
    }
    return total;
  }

  // Adds what the full result has beyond the first pages, one group per frame.
  async function growSearch(data, isCurrent) {
    let total = 0;
    for (const [key] of SEARCH_GROUPS) {
      const items = (data.groups && data.groups[key]) || [];
      total += items.length;
      const shown = searchGroupEls.get(key);
      if (!shown || items.length <= shown.count) continue;
      const frag = document.createDocumentFragment();
      for (const item of items.slice(shown.count)) {
        frag.appendChild(shown.el.classList.contains('card-carousel') ? makeCard(item) : makeRow(item));
      }
      shown.count = items.length;
      shown.el.appendChild(frag);
      await new Promise((r) => requestAnimationFrame(r));
      if (!isCurrent()) return;
    }
    els.searchStatus.textContent = `${total}件`;
  }

  let shownSearch = '';

  async function doSearch(q, filter, opts = {}) {
    const seq = nextNavSeq();
    const searchKey = `${filter}:${q}`;
    if (opts.back && isMobileViewport() && shownSearch === searchKey) {
      // Still in the page from before.
      setLastQuery(q);
      setCurrentFilter(filter);
      els.searchList.scrollTop = getSavedSearchScroll();
      return;
    }
    shownSearch = '';
    setLastQuery(q);
    setCurrentFilter(filter);
    const currentNav = getCurrentNav();
    if (currentNav && currentNav.type === 'search') setCurrentNav({ ...currentNav, query: q, filter });
    els.filterChips.querySelectorAll('.chip').forEach((c) => {
      c.classList.toggle('active', c.dataset.filter === filter);
    });
    els.searchStatus.textContent = '';
    renderSkeletons(els.searchList, 8);
    const res = await window.lunar.searchAll(q, filter).catch((err) => ({ ok: false, error: (err && err.message) || '不明なエラー' }));
    if (seq !== getNavSeq()) return;
    if (!res || !res.ok) {
      els.searchList.textContent = '';
      els.searchStatus.textContent = '';
      renderEmptyCard(
        els.searchList,
        '検索に失敗しました',
        (res && res.error) || '不明なエラー',
        [{ label: '再試行', primary: true, onClick: () => doSearch(q, filter) }]
      );
      return;
    }
    const total = renderSearchAll(res.data);
    els.searchStatus.textContent = total ? `${total}件` : '結果が見つかりませんでした';
    if (q === getSavedSearchQuery() && getSavedSearchScroll()) els.searchList.scrollTop = getSavedSearchScroll();
    if (!isMobileViewport()) return;
    shownSearch = searchKey;
    if (!res.more) return;
    const full = await window.lunar.searchAllRest(q, filter).catch(() => null);
    // Also when another page is open by now: this one is kept for the way back.
    const isCurrent = () => shownSearch === searchKey;
    if (full && full.ok && isCurrent()) await growSearch(full.data, isCurrent);
  }

  function hideSuggestions() {
    suggestSeq++;
    activeSuggestIdx = -1;
    clearTimeout(suggestTimer);
    suggestTimer = null;
    clearTimeout(suggestBlurTimer);
    suggestBlurTimer = null;
    els.searchSuggest.hidden = true;
  }

  function recentSearches() {
    try {
      const a = JSON.parse(localStorage.getItem('lunar-recent-searches') || '[]');
      return Array.isArray(a) ? a : [];
    } catch {
      return [];
    }
  }

  function pushRecentSearch(q) {
    const currentSettings = getCurrentSettings();
    if (currentSettings && currentSettings.recordSearchHistory === false) return;
    try {
      const next = [q, ...recentSearches().filter((x) => x !== q)].slice(0, 8);
      localStorage.setItem('lunar-recent-searches', JSON.stringify(next));
    } catch { /* storage unavailable */ }
  }

  function startSearch(q) {
    if (!q) return;
    pushRecentSearch(q);
    hideSuggestions();
    if (getCurrentView() !== 'search') pushCurrentNav();
    setCurrentNav({ type: 'search', query: q, filter: 'all' });
    setView('search');
    els.searchTitle.textContent = `「${q}」の検索結果`;
    doSearch(q, 'all');
  }

  function suggestLabel(text) {
    const d = document.createElement('div');
    d.className = 'suggest-label';
    d.textContent = text;
    return d;
  }

  function suggestRow(label, sub, thumb, onClick, opts = {}) {
    const b = document.createElement('div');
    b.setAttribute('role', 'button');
    b.tabIndex = 0;
    b.className = 'suggest-row';
    b.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        onClick();
      }
    });
    if (opts.icon) {
      const ic = document.createElement('span');
      ic.className = 'suggest-icon';
      ic.textContent = opts.icon;
      b.appendChild(ic);
    }
    if (thumb) {
      const img = document.createElement('img');
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';
      img.src = thumb;
      b.appendChild(img);
    }
    const meta = document.createElement('span');
    meta.className = 'r-meta';
    const t = document.createElement('span');
    t.className = 'r-title';
    t.textContent = label;
    meta.appendChild(t);
    if (sub) {
      const s = document.createElement('span');
      s.className = 'r-sub';
      s.textContent = sub;
      meta.appendChild(s);
    }
    b.appendChild(meta);
    if (opts.onDelete) {
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'suggest-delete';
      del.textContent = '×';
      del.title = '履歴から削除';
      del.setAttribute('aria-label', '履歴から削除');
      del.addEventListener('mousedown', (e) => e.preventDefault());
      del.addEventListener('click', (e) => {
        e.stopPropagation();
        opts.onDelete();
      });
      b.appendChild(del);
    }
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', onClick);
    return b;
  }

  function deleteRecentSearch(term) {
    try {
      const next = recentSearches().filter((x) => x !== term);
      localStorage.setItem('lunar-recent-searches', JSON.stringify(next));
    } catch { /* storage unavailable */ }
    showSuggestions();
  }

  function clearRecentSearches() {
    try { localStorage.removeItem('lunar-recent-searches'); } catch { /* ignore */ }
    showSuggestions();
  }

  /** The history page as stored while it is fresh, otherwise fetched and stored. */
  async function recentHistory() {
    const key = 'history:';
    const cached = pageCache.get(key) || loadPersistedCache('history', key);
    if (cached && cached.res && cached.res.ok
      && Date.now() - cached.at < MOBILE_PAGE_CACHE_TTL_MS.history) return cached.res;
    if (cached && cached.promise) return cached.promise;
    const startEpoch = cacheEpoch;
    const res = await window.lunar.getHistory();
    if (res && res.ok && cacheEpoch === startEpoch) {
      const entry = { at: Date.now(), res, promise: null };
      pageCache.set(key, entry);
      persistCacheEntry('history', key, entry);
    }
    return res;
  }

  async function showSuggestions() {
    if (document.activeElement !== els.searchInput) {
      els.searchSuggest.hidden = true;
      return;
    }
    const seq = ++suggestSeq;
    activeSuggestIdx = -1;
    const q = els.searchInput.value.trim();
    const panel = els.searchSuggest;
    const currentSettings = getCurrentSettings();
    panel.textContent = '';
    if (!q) {
      const recents = currentSettings && currentSettings.recordSearchHistory === false ? [] : recentSearches();
      if (recents.length) {
        const head = document.createElement('div');
        head.className = 'suggest-label suggest-label-row';
        const lab = document.createElement('span');
        lab.textContent = '検索履歴';
        const clear = document.createElement('button');
        clear.type = 'button';
        clear.className = 'suggest-clear';
        clear.textContent = 'すべて削除';
        clear.addEventListener('mousedown', (e) => e.preventDefault());
        clear.addEventListener('click', clearRecentSearches);
        head.append(lab, clear);
        panel.appendChild(head);
        recents.forEach((term) => panel.appendChild(suggestRow(term, '', null, () => startSearch(term), {
          icon: '◷',
          onDelete: () => deleteRecentSearch(term)
        })));
        panel.hidden = false;
      } else {
        panel.hidden = true;
      }
      try {
        if (!(currentSettings && currentSettings.showRecentPlays === false)) {
          const h = isMobileViewport() ? await recentHistory() : await window.lunar.getHistory();
          if (seq !== suggestSeq || document.activeElement !== els.searchInput) return;
          const items = ((h.page && h.page.sections && h.page.sections[0] && h.page.sections[0].items) || []).slice(0, 5);
          if (items.length) {
            panel.appendChild(suggestLabel('最近再生した曲'));
            items.forEach((it) => panel.appendChild(suggestRow(it.title, it.subtitle || '', it.thumbnail, () => {
              hideSuggestions();
              openItem({ ...it, kind: it.kind || 'song' });
            })));
          }
        }
      } catch { /* history unavailable */ }
      if (seq !== suggestSeq || document.activeElement !== els.searchInput) return;
      panel.hidden = !panel.children.length;
      return;
    }
    const res = await window.lunar.searchSuggestions(q).catch(() => ({ suggestions: [], rich: [] }));
    if (seq !== suggestSeq || document.activeElement !== els.searchInput) return;
    const list = res.suggestions || [];
    const rich = res.rich || [];
    if (!list.length && !rich.length) { panel.hidden = true; return; }
    list.forEach((term) => panel.appendChild(suggestRow(term, '', null, () => startSearch(term), { icon: '⌕' })));
    rich.forEach((item) => panel.appendChild(suggestRow(item.title, item.subtitle || '', item.thumbnail, () => {
      hideSuggestions();
      openItem(item);
    })));
    panel.hidden = false;
  }

  function bindEvents() {
    if (searchFormEl) {
      searchFormEl.addEventListener('submit', (e) => {
        e.preventDefault();
        if (activeSuggestIdx >= 0 && !els.searchSuggest.hidden) {
          const rows = els.searchSuggest.querySelectorAll('.suggest-row');
          if (rows[activeSuggestIdx]) {
            rows[activeSuggestIdx].click();
            return;
          }
        }
        startSearch(els.searchInput.value.trim());
      });
    }
    if (els.searchClearBtn) {
      els.searchClearBtn.addEventListener('mousedown', (e) => e.preventDefault());
      els.searchClearBtn.addEventListener('click', () => {
        els.searchInput.value = '';
        syncSearchClearBtn();
        if (document.body.classList.contains('is-mobile')) {
          hideSuggestions();
          els.searchInput.blur();
          return;
        }
        els.searchInput.focus();
        showSuggestions();
      });
    }
    els.searchInput.addEventListener('keydown', (e) => {
      if (els.searchSuggest.hidden) return;
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveSuggest(activeSuggestIdx + 1);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveSuggest(activeSuggestIdx - 1);
      }
    });
    els.searchInput.addEventListener('focus', () => {
      clearTimeout(suggestBlurTimer);
      suggestBlurTimer = null;
      syncSearchClearBtn();
      showSuggestions();
    });
    els.searchInput.addEventListener('input', () => {
      syncSearchClearBtn();
      clearTimeout(suggestTimer);
      suggestTimer = setTimeout(showSuggestions, 250);
    });
    els.searchInput.addEventListener('blur', (e) => {
      if (e.relatedTarget && els.searchSuggest.contains(e.relatedTarget)) return;
      clearTimeout(suggestBlurTimer);
      suggestBlurTimer = setTimeout(hideSuggestions, 180);
    });
    syncSearchClearBtn();
    els.filterChips.addEventListener('click', (e) => {
      const chip = e.target.closest('.chip');
      const lastQuery = getLastQuery();
      if (!chip || !lastQuery) return;
      doSearch(lastQuery, chip.dataset.filter);
    });
    els.libraryChips.addEventListener('click', (e) => {
      const chip = e.target.closest('.chip');
      if (!chip || !chip.dataset.kind) return;
      els.libraryChips.querySelectorAll('.chip[data-kind]').forEach((c) => c.classList.toggle('active', c === chip));
      renderLibraryFilter(chip.dataset.kind);
    });
  }

  return {
    bindEvents,
    makeRow,
    getRowItem: (row) => rowItems.get(row),
    makeCard,
    fillSubtitleSegments,
    renderSkeletons,
    renderSections,
    stopHomeMore,
    renderLibraryFilter,
    renderPage,
    openPage,
    refreshPage,
    invalidatePageCache,
    doSearch,
    startSearch,
    hideSuggestions
  };
}
