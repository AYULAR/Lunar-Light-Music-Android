export function fmtListeningDuration(sec) {
  const s = Math.max(0, Math.round(Number(sec) || 0));
  if (s < 60) return `${s}秒`;
  const totalMin = Math.floor(s / 60);
  const h = Math.floor(totalMin / 60);
  const m = totalMin % 60;
  if (h === 0) return `${m}分`;
  return m > 0 ? `${h}時間 ${m}分` : `${h}時間`;
}

const RANGE_OPTIONS = [
  ['7d', '今週'],
  ['30d', '今月'],
  ['365d', '今年'],
  ['all', '全期間']
];

const WEEKDAY_ORDER = [
  [1, '月'],
  [2, '火'],
  [3, '水'],
  [4, '木'],
  [5, '金'],
  [6, '土'],
  [0, '日']
];

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

export function renderStatsPage(deps) {
  const {
    container,
    stats,
    onRangeChange,
    onClearStats,
    onPlayTrack,
    onSearchArtist,
    hiResThumb
  } = deps;

  if (!container) return;
  container.textContent = '';

  const root = el('div', 'stats-root');
  container.appendChild(root);

  const toolbar = el('div', 'stats-toolbar');
  const rangeGroup = el('div', 'stats-ranges');
  const curRange = (stats && stats.range) || '30d';
  for (const [key, label] of RANGE_OPTIONS) {
    const b = el('button', 'chip' + (curRange === key ? ' active' : ''), label);
    b.type = 'button';
    b.dataset.range = key;
    b.addEventListener('click', () => {
      if (onRangeChange && key !== curRange) onRangeChange(key);
    });
    rangeGroup.appendChild(b);
  }
  const isMobile = document.body.classList.contains('is-mobile');
  const clearBtn = el('button', 'glass-btn stats-clear-btn', '統計をリセット');
  clearBtn.type = 'button';
  if (!stats || !stats.totalPlays) clearBtn.disabled = true;
  clearBtn.addEventListener('click', () => { if (onClearStats) onClearStats(); });
  if (isMobile) {
    toolbar.append(rangeGroup);
  } else {
    toolbar.append(rangeGroup, clearBtn);
  }
  root.appendChild(toolbar);

  const appendMobileClearFooter = () => {
    if (!isMobile) return;
    const footer = el('div', 'stats-footer');
    footer.appendChild(clearBtn);
    root.appendChild(footer);
  };

  if (!stats || stats.totalPlays === 0) {
    const empty = el('div', 'stats-empty');
    empty.append(
      el('div', 'stats-empty-title', 'まだリスニングデータがありません'),
      el('p', 'stats-empty-sub', '10秒以上再生した曲はこの端末内だけに自動記録され、外部には送信されません。')
    );
    root.appendChild(empty);
    appendMobileClearFooter();
    return;
  }

  // 1. KPI Grid
  const kpiGrid = el('div', 'stats-kpi-grid');
  const kpis = [
    ['合計再生時間', fmtListeningDuration(stats.totalSec), stats.peakHour != null ? `ピーク時間帯 ${stats.peakHour}時台` : 'ローカル計測'],
    ['再生回数', `${stats.totalPlays} 回`, `${stats.uniqueTracks} 曲を再生`],
    ['聴いたアーティスト', `${stats.uniqueArtists} 組`, stats.topArtists && stats.topArtists[0] ? `1位: ${stats.topArtists[0].name}` : '集計中'],
    ['連続再生日数', `${stats.streakDays} 日`, stats.streakDays > 0 ? '毎日リスニング継続中' : '今日からスタート']
  ];
  for (const [label, value, sub] of kpis) {
    const card = el('div', 'stats-card stats-kpi');
    card.append(
      el('div', 'stats-kpi-label', label),
      el('div', 'stats-kpi-val', value),
      el('div', 'stats-kpi-sub', sub)
    );
    kpiGrid.appendChild(card);
  }
  root.appendChild(kpiGrid);

  // 2. Charts Grid (Hourly & Weekday)
  const chartsGrid = el('div', 'stats-charts-grid');

  const hourlyCard = el('section', 'stats-card');
  const hourlyHead = el('div', 'stats-card-head');
  hourlyHead.append(
    el('h3', 'section-title', '時間帯リズム'),
    el('span', 'stats-card-meta', stats.peakHour != null ? `よく聴く時間: ${stats.peakHour}時台` : '')
  );
  const hourlyBars = el('div', 'stats-bars stats-bars--hourly');
  const hourlyArr = Array.isArray(stats.hourly) ? stats.hourly : new Array(24).fill(0);
  const maxHourly = Math.max(1, ...hourlyArr);
  for (let h = 0; h < 24; h++) {
    const sec = hourlyArr[h] || 0;
    const col = el('div', 'stats-bar-col' + (stats.peakHour === h ? ' peak' : ''));
    col.title = `${h}時台: ${fmtListeningDuration(sec)}`;
    const track = el('div', 'stats-bar-track');
    const fill = el('div', 'stats-bar-fill');
    fill.style.height = sec > 0 ? `${Math.max(6, Math.round((sec / maxHourly) * 100))}%` : '2px';
    if (sec === 0) fill.classList.add('zero');
    track.appendChild(fill);
    const tick = el('span', 'stats-bar-tick', (h === 0 || h === 6 || h === 12 || h === 18 || h === 23) ? String(h) : '');
    col.append(track, tick);
    hourlyBars.appendChild(col);
  }
  hourlyCard.append(hourlyHead, hourlyBars);

  const weekdayCard = el('section', 'stats-card');
  const weekdayHead = el('div', 'stats-card-head');
  const weekdaysArr = Array.isArray(stats.weekdays) ? stats.weekdays : new Array(7).fill(0);
  let bestDayLabel = '';
  let bestDaySec = 0;
  for (const [dayIdx, dayLabel] of WEEKDAY_ORDER) {
    if ((weekdaysArr[dayIdx] || 0) > bestDaySec) {
      bestDaySec = weekdaysArr[dayIdx];
      bestDayLabel = `${dayLabel}曜日`;
    }
  }
  weekdayHead.append(
    el('h3', 'section-title', '曜日バランス'),
    el('span', 'stats-card-meta', bestDayLabel ? `よく聴く曜日: ${bestDayLabel}` : '')
  );
  const weekdayBars = el('div', 'stats-bars stats-bars--weekday');
  const maxWeekday = Math.max(1, ...weekdaysArr);
  for (const [dayIdx, dayLabel] of WEEKDAY_ORDER) {
    const sec = weekdaysArr[dayIdx] || 0;
    const isPeak = bestDaySec > 0 && sec === bestDaySec;
    const col = el('div', 'stats-bar-col' + (isPeak ? ' peak' : ''));
    col.title = `${dayLabel}曜日: ${fmtListeningDuration(sec)}`;
    const track = el('div', 'stats-bar-track');
    const fill = el('div', 'stats-bar-fill');
    fill.style.height = sec > 0 ? `${Math.max(6, Math.round((sec / maxWeekday) * 100))}%` : '2px';
    if (sec === 0) fill.classList.add('zero');
    track.appendChild(fill);
    col.append(track, el('span', 'stats-bar-tick', dayLabel));
    weekdayBars.appendChild(col);
  }
  weekdayCard.append(weekdayHead, weekdayBars);

  chartsGrid.append(hourlyCard, weekdayCard);
  root.appendChild(chartsGrid);

  // 3. Rankings Grid (Top Tracks & Top Artists)
  const rankGrid = el('div', 'stats-ranks-grid');

  const tracksCard = el('section', 'stats-card');
  const tracksHead = el('div', 'stats-card-head');
  tracksHead.append(
    el('h3', 'section-title', 'よく聴いた曲 TOP 10'),
    el('span', 'stats-card-meta', 'クリックで再生')
  );
  tracksCard.appendChild(tracksHead);
  const trackList = el('div', 'stats-rank-list');
  const topTracks = Array.isArray(stats.topTracks) ? stats.topTracks : [];
  const maxTrackPlays = Math.max(1, ...topTracks.map((t) => t.plays || 0));
  topTracks.forEach((tr, idx) => {
    const row = el('button', 'stats-rank-row');
    row.type = 'button';
    const num = el('span', 'stats-rank-num' + (idx < 3 ? ' top' : ''), String(idx + 1));
    let thumb;
    if (tr.thumbnail) {
      thumb = document.createElement('img');
      thumb.className = 'stats-rank-art';
      thumb.alt = '';
      thumb.loading = 'lazy';
      thumb.decoding = 'async';
      thumb.width = 42;
      thumb.height = 42;
      thumb.src = isMobile ? tr.thumbnail : (hiResThumb ? hiResThumb(tr.thumbnail, 160) : tr.thumbnail);
    } else {
      thumb = el('div', 'stats-rank-art stats-rank-fallback', '♪');
    }
    const info = el('div', 'stats-rank-info');
    info.append(
      el('div', 'stats-rank-title', tr.title || tr.id),
      el('div', 'stats-rank-sub', tr.artist || '不明なアーティスト')
    );
    const meterWrap = el('div', 'stats-rank-meter');
    const meterFill = el('div', 'stats-rank-meter-fill');
    meterFill.style.width = `${Math.max(8, Math.round(((tr.plays || 0) / maxTrackPlays) * 100))}%`;
    meterWrap.appendChild(meterFill);
    info.appendChild(meterWrap);

    const metric = el('div', 'stats-rank-metric');
    metric.append(
      el('span', 'stats-rank-plays', `${tr.plays}回`),
      el('span', 'stats-rank-dur', fmtListeningDuration(tr.sec))
    );
    row.append(num, thumb, info, metric);
    row.addEventListener('click', () => {
      if (onPlayTrack) {
        onPlayTrack({
          id: tr.id,
          title: tr.title,
          subtitle: tr.artist,
          thumbnail: tr.thumbnail,
          kind: 'song'
        });
      }
    });
    trackList.appendChild(row);
  });
  tracksCard.appendChild(trackList);

  const artistsCard = el('section', 'stats-card');
  const artistsHead = el('div', 'stats-card-head');
  artistsHead.append(
    el('h3', 'section-title', 'よく聴いたアーティスト TOP 8'),
    el('span', 'stats-card-meta', 'クリックで検索')
  );
  artistsCard.appendChild(artistsHead);
  const artistList = el('div', 'stats-rank-list');
  const topArtists = Array.isArray(stats.topArtists) ? stats.topArtists : [];
  const maxArtistPlays = Math.max(1, ...topArtists.map((a) => a.plays || 0));
  topArtists.forEach((ar, idx) => {
    const row = el('button', 'stats-rank-row');
    row.type = 'button';
    const num = el('span', 'stats-rank-num' + (idx < 3 ? ' top' : ''), String(idx + 1));
    const makeFallback = () => el('div', 'stats-rank-art round stats-rank-fallback', (ar.name || '?').slice(0, 1).toUpperCase());
    let thumb;
    if (ar.thumbnail) {
      thumb = document.createElement('img');
      thumb.className = 'stats-rank-art round';
      thumb.alt = '';
      thumb.loading = 'lazy';
      thumb.decoding = 'async';
      thumb.width = 42;
      thumb.height = 42;
      thumb.src = isMobile ? ar.thumbnail : (hiResThumb ? hiResThumb(ar.thumbnail, 160) : ar.thumbnail);
      thumb.addEventListener('error', () => {
        if (thumb.parentNode) thumb.replaceWith(makeFallback());
      }, { once: true });
    } else {
      thumb = makeFallback();
    }
    const info = el('div', 'stats-rank-info');
    info.append(
      el('div', 'stats-rank-title', ar.name),
      el('div', 'stats-rank-sub', `${ar.trackCount}曲 · ${fmtListeningDuration(ar.sec)}`)
    );
    const meterWrap = el('div', 'stats-rank-meter');
    const meterFill = el('div', 'stats-rank-meter-fill');
    meterFill.style.width = `${Math.max(8, Math.round(((ar.plays || 0) / maxArtistPlays) * 100))}%`;
    meterWrap.appendChild(meterFill);
    info.appendChild(meterWrap);

    const metric = el('div', 'stats-rank-metric');
    metric.append(el('span', 'stats-rank-plays', `${ar.plays}回`));
    row.append(num, thumb, info, metric);
    row.addEventListener('click', () => {
      if (onSearchArtist) onSearchArtist(ar.name);
    });
    artistList.appendChild(row);
  });
  artistsCard.appendChild(artistList);

  rankGrid.append(tracksCard, artistsCard);
  root.appendChild(rankGrid);
  appendMobileClearFooter();
}
