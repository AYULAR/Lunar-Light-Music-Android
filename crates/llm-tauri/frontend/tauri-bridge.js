(function () {
  const tauri = window.__TAURI__;
  const invoke = (cmd, args) => tauri.core.invoke(cmd, args || {});
  const listenEvent = (name, cb) => {
    let unlistenFn = null;
    let cancelled = false;
    tauri.event.listen(name, (ev) => cb(ev.payload)).then((fn) => {
      if (cancelled) fn();
      else unlistenFn = fn;
    });
    return () => {
      cancelled = true;
      if (unlistenFn) unlistenFn();
    };
  };
  const isMobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
  // Enable window dragging on #toolbar background and suppress browser default context menu
  window.addEventListener('DOMContentLoaded', () => {
    const toolbar = document.getElementById('toolbar');
    const isCoarsePointer = !!(window.matchMedia && window.matchMedia('(pointer: coarse)').matches);
    if (toolbar && tauri?.window?.getCurrentWindow && !document.body.classList.contains('is-mobile') && !isCoarsePointer) {
      toolbar.addEventListener('mousedown', (e) => {
        if (e.button !== 0) return;
        if (e.target.closest('button, input, form, a, select, .glass-select, .search-suggest')) return;
        tauri.window.getCurrentWindow().startDragging().catch(() => {});
      });
    }
  });

  document.addEventListener('contextmenu', (e) => {
    if (e.defaultPrevented) return;
    const allow = e.target && e.target.closest
      ? e.target.closest('input:not([type="range"]):not([type="checkbox"]):not([type="radio"]):not([type="color"]), textarea, [contenteditable="true"]')
      : null;
    if (!allow) e.preventDefault();
  });

  window.lunar = {
    isMobile,
    toggle: () => invoke('player_toggle'),
    setPaused: (paused) => invoke('player_set_paused', { paused }),
    next: () => invoke('player_next'),
    prev: () => invoke('player_prev'),
    shuffle: () => invoke('player_shuffle'),
    repeat: () => invoke('player_repeat'),
    setABLoop: (range) => invoke('player_ab_loop', { range }),
    setPitch: (semis) => invoke('player_pitch', { semis }),
    like: () => invoke('player_like'),
    setSpeed: (r) => invoke('player_speed', { rate: r }),
    mute: () => invoke('player_mute'),
    seek: (sec) => invoke('player_seek', { sec }),
    volume: (vol) => invoke('player_volume', { vol }),
    // `index`: the song's place in the queue, for songs that are in it more than once.
    // `shuffle`: turns shuffle on or off before the song starts.
    playVideo: (id, playlistId, meta, { index = null, shuffle = null } = {}) =>
      invoke('player_play_video', { id, playlistId: playlistId || '', meta: meta || null, index, shuffle }),

    searchAllRest: (q, filter) => invoke('search_all_rest', { q, filter }),
    searchAll: (q, filter) => invoke('search_all', { q, filter: filter || 'all' }),
    searchSuggestions: (q) => invoke('search_suggestions', { q }),
    openArtist: (id) => invoke('open_artist', { id }),
    openAlbum: (id) => invoke('open_album', { id }),
    openPlaylist: (id) => invoke('open_playlist', { id }),
    prefetchPage: (kind, id) => invoke('prefetch_page', { kind, id }),
    openPlaylistRest: (id, token, seen, secs, subtitle) => invoke('open_playlist_rest', { id, token, seen, secs, subtitle }),
    getHome: () => invoke('get_home'),
    getHomeCached: () => invoke('get_home_cached'),
    getHomeMore: () => invoke('get_home_more'),
    getQueue: (id) => invoke('get_queue', { id: id || '' }),
    getLyrics: (id, title, artist, duration) =>
      invoke('get_lyrics', { id, title: title || '', artist: artist || '', duration: duration || 0 }),
    searchLyrics: (query, title, artist) =>
      invoke('search_lyrics', { query: query || '', title: title || '', artist: artist || '' }),
    pickLyrics: (id, lyrics) => invoke('pick_lyrics', { id, lyrics }),
    getLibrary: (fresh) => invoke('get_library', { fresh: fresh === true }),
    getHistory: () => invoke('get_history'),
    getStats: (range) => invoke('stats_get', { range: range || '30d' }),
    clearStats: () => invoke('stats_clear'),
    deleteHistoryItem: (id) => invoke('history_delete_item', { id }),
    saveTrack: (id) => invoke('library_save_track', { id }),

    listMyPlaylists: () => invoke('playlists_mine'),
    createPlaylist: (payload) => invoke('playlist_create', { payload }),
    addToPlaylist: (playlistId, videoIds) => invoke('playlist_add_videos', { playlistId, videoIds }),
    removeFromPlaylist: (playlistId, videoIds) => invoke('playlist_remove_videos', { playlistId, videoIds }),
    addPlaylistToLibrary: (playlistId) => invoke('playlist_add_to_library', { playlistId }),
    removePlaylistFromLibrary: (playlistId) => invoke('playlist_remove_from_library', { playlistId }),
    renamePlaylist: (playlistId, name) => invoke('playlist_rename', { playlistId, name }),
    setPlaylistDescription: (playlistId, description) => invoke('playlist_set_description', { playlistId, description }),
    deletePlaylist: (playlistId) => invoke('playlist_delete', { playlistId }),

    pickDownloadDir: () => invoke('pick_download_dir'),
    getSettings: () => invoke('get_settings'),
    setSettings: (patch) => invoke('set_settings', { patch }),
    audioListDevices: () => invoke('audio_list_devices'),
    audioSetDevice: (device) => invoke('audio_set_device', { device }),
    cacheGetStats: () => invoke('cache_get_stats'),
    cacheClear: () => invoke('cache_clear'),
    settingsExport: () => invoke('settings_export'),
    settingsImport: () => invoke('settings_import'),

    downloadCurrent: () => invoke('download_current'),
    downloadTrack: (id) => invoke('download_track', { id }),

    getCustomQueue: () => invoke('queue_get'),
    setCustomQueue: (items) => invoke('queue_set', { items }),
    enqueueQueue: (item) => invoke('queue_enqueue', { item }),
    playNextQueue: (item) => invoke('queue_play_next', { item }),
    removeFromQueue: (videoId, index = null) => invoke('queue_remove_video', { videoId, index }),
    moveQueueFront: (videoId, index = null) => invoke('queue_move_front', { videoId, index }),
    clearCustomQueue: () => invoke('queue_clear'),

    miniMode: () => invoke('window_mini_mode'),
    onMiniMode: (cb) => listenEvent('mini-mode-changed', cb),
    setAlwaysOnTop: (on) => invoke('window_set_always_on_top', { on: !!on }),
    shareLink: (url, title) => invoke('share_link', { url, title: title || '' }),
    setSystemBarTheme: (light, followSystem) =>
      invoke('window_set_system_bar_theme', { light: !!light, followSystem: !!followSystem }),
    setHighRefreshRate: (on) => invoke('window_set_high_refresh_rate', { on: !!on }),
    onMiniAlwaysOnTop: (cb) => listenEvent('mini-always-on-top-changed', cb),
    minimize: () => tauri.window.getCurrentWindow().minimize(),
    toggleMaximize: () => tauri.window.getCurrentWindow().toggleMaximize(),
    close: () => tauri.window.getCurrentWindow().close(),

    onState: (cb) => listenEvent('player-state', cb),
    onVisualizer: (cb) => listenEvent('visualizer-levels', cb),
    setVizActive: (on) => invoke('viz_active', { on: !!on }),
    setUiHidden: (hidden) => invoke('ui_hidden', { hidden: !!hidden }),
    setSleepTimerMinutes: (m) => invoke('sleep_timer_set_minutes', { minutes: m }),
    setSleepTimerTrackEnd: () => invoke('sleep_timer_set_track_end'),
    clearSleepTimer: () => invoke('sleep_timer_clear'),
    onSleepTimer: (cb) => listenEvent('sleep-timer-state', cb),
    onNextUp: (cb) => listenEvent('next-up-show', cb),
    onDownloadProgress: (cb) => listenEvent('download-progress', cb),
    onSponsorBlockSkipped: (cb) => listenEvent('sponsorblock-skipped', cb),

    getUpdateState: () => invoke('updater_get_state'),
    checkForUpdates: () => invoke('updater_check'),
    // Native in-app update via tauri-plugin-updater (download with progress,
    // then app restart to install). openReleasePage stays as fallback.
    downloadUpdate: () => invoke('updater_download_and_install'),
    installUpdate: () => invoke('updater_install'),
    openReleasePage: () => invoke('updater_open_release'),
    onUpdateState: (cb) => listenEvent('updater-state', cb),

    lastfmStartAuth: () => invoke('lastfm_auth_start'),
    lastfmCompleteAuth: () => invoke('lastfm_auth_complete'),
    lastfmDisconnect: () => invoke('lastfm_disconnect'),
    lastfmGetStatus: () => invoke('lastfm_status'),
    discordStatus: () => invoke('discord_status'),
    showWindow: () => invoke('window_show'),
    startupMark: (label) => invoke('startup_mark', { label }),

    // 3-tier Hybrid Auth & Queue sync
    onQueueUpdated: (cb) => listenEvent('queue-updated', cb),
    onAuthReady: (cb) => listenEvent('auth-ready', cb),
    authGetStatus: () => invoke('auth_get_status'),
    authImportBrowser: (browser) => invoke('auth_import_browser', { browser }),
    authImportFile: (path) => invoke('auth_import_file', { path }),
    authImportHeader: (header) => invoke('auth_import_header', { header }),
    authOpenLoginWindow: () => invoke('auth_open_login_window'),
    authSyncLoginWindow: () => invoke('auth_sync_login_window'),
    authLogout: () => invoke('auth_logout')
  };
})();
