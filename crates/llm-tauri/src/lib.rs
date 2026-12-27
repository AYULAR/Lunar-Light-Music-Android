#[cfg(target_os = "android")]
mod android_media;
mod commands;
#[cfg_attr(not(mobile), allow(dead_code))]
mod home_feed;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod lyrics_cache;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(target_os = "windows")]
mod smtc;
mod state;
mod stats_session;
#[cfg(desktop)]
mod tray;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use llm_api::{
    ApiCommand, ApiSearchFn, ApiServerController, ApiSnapshot, DiscordRpcClient, LastfmController,
    UpdateController,
};
use llm_audio::AudioEngine;
use llm_core::{AudioSourceResolver, PlaybackStatus, QueueState};
use llm_storage::{
    AuthStore, DiskLruCache, HomeCacheStore, PlaybackStateStore, SettingsStore, SqliteStore,
};
use llm_ytm::cookies::{AuthenticatedYtmClient, CookieJar};
use llm_ytm::download::DownloadManager;
use llm_ytm::sponsorblock::SponsorBlockClient;
#[cfg(mobile)]
use llm_ytm::RustyPipeResolver;
#[cfg(desktop)]
use llm_ytm::YtDlpResolver;
use llm_ytm::YtmClient;
use state::{InnerState, TauriAppState};
use tauri::{Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::mpsc;

/// Signature of the last emitted player-state, used to suppress redundant emits.
type PlayerStateSig = (
    Option<String>,
    u8,
    bool,
    bool,
    llm_core::RepeatMode,
    usize,
    Option<usize>,
    u32,
    u32,
    i32,
    bool,
);

/// Process start instant for opt-in startup tracing (`LLM_STARTUP_TRACE=1`).
pub(crate) static APP_START: OnceLock<Instant> = OnceLock::new();

/// Prints milliseconds since process start when `LLM_STARTUP_TRACE=1` is set.
pub(crate) fn startup_trace(msg: &str) {
    if std::env::var_os("LLM_STARTUP_TRACE").is_some() {
        let ms = APP_START.get_or_init(Instant::now).elapsed().as_millis();
        eprintln!("[startup] {ms:>5}ms  {msg}");
    }
}

/// Platform-specific persistent storage directories.
/// Desktop uses `dirs::config_dir()` / `dirs::cache_dir()` to keep existing data intact.
/// Mobile injects Tauri's `app_config_dir()` / `app_cache_dir()`.
#[derive(Debug, Clone)]
pub(crate) struct AppPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppPaths {
    pub(crate) fn resolve(app: &tauri::App) -> Self {
        #[cfg(desktop)]
        {
            let _ = app;
            Self {
                config_dir: dirs::config_dir()
                    .unwrap_or_else(std::env::temp_dir)
                    .join("lunar-light-music"),
                cache_dir: dirs::cache_dir()
                    .unwrap_or_else(std::env::temp_dir)
                    .join("lunar-light-music"),
            }
        }
        #[cfg(not(desktop))]
        {
            Self {
                config_dir: app
                    .path()
                    .app_config_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("lunar-light-music")),
                cache_dir: app
                    .path()
                    .app_cache_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("lunar-light-music-cache")),
            }
        }
    }
}

fn env_path_override(var: &str) -> Option<PathBuf> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Initializes persistent stores under `paths` (honoring existing `LLM_*_PATH` overrides).
pub(crate) fn init_stores(
    paths: &AppPaths,
) -> (
    AuthStore,
    Option<SettingsStore>,
    Option<PlaybackStateStore>,
    Option<HomeCacheStore>,
    Option<Arc<SqliteStore>>,
) {
    let _ = std::fs::create_dir_all(&paths.config_dir);
    let _ = std::fs::create_dir_all(&paths.cache_dir);

    let auth_store = AuthStore::with_dir(paths.config_dir.clone());
    let settings_store = Some(SettingsStore::with_path(
        paths.config_dir.join("settings.json"),
    ));
    let playback_state_store = Some(PlaybackStateStore::with_path(
        env_path_override("LLM_PLAYBACK_STATE_PATH")
            .unwrap_or_else(|| paths.config_dir.join("playback-state.json")),
    ));
    let home_cache_store = Some(HomeCacheStore::with_path(
        env_path_override("LLM_HOME_CACHE_PATH")
            .unwrap_or_else(|| paths.cache_dir.join("home-cache.json")),
    ));
    let sqlite_path =
        env_path_override("LLM_DB_PATH").unwrap_or_else(|| paths.config_dir.join("lunar.db"));
    let sqlite_store = SqliteStore::with_path(sqlite_path).ok().map(Arc::new);
    (
        auth_store,
        settings_store,
        playback_state_store,
        home_cache_store,
        sqlite_store,
    )
}

pub(crate) fn init_audio_cache(paths: &AppPaths, max_bytes: u64) -> Option<Arc<DiskLruCache>> {
    DiskLruCache::with_dir(paths.cache_dir.join("audio"), max_bytes)
        .ok()
        .map(Arc::new)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = APP_START.set(Instant::now());
    startup_trace("main entry");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create tokio runtime");
    let rt_handle = rt.handle().clone();

    startup_trace("pre-builder (runtime ready)");
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder
        // Must be first: a second launch hands off to the running instance
        // (focusing its window) and exits before doing any app work.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        return;
                    }
                    use tauri_plugin_global_shortcut::Code;
                    let state = app.state::<Arc<TauriAppState>>();
                    match shortcut.key {
                        Code::MediaPlayPause => state.handle_api_command(ApiCommand::TogglePlay),
                        Code::MediaTrackNext => state.handle_api_command(ApiCommand::Next),
                        Code::MediaTrackPrevious => {
                            if state.engine.snapshot().position_secs > 3.0 {
                                state.seek_to(0.0);
                            } else {
                                state.handle_api_command(ApiCommand::Previous);
                            }
                        }
                        Code::MediaStop => state.handle_api_command(ApiCommand::Pause),
                        _ => {}
                    }
                })
                .build(),
        );
    builder
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    if let Some(state) = window.try_state::<Arc<TauriAppState>>() {
                        let (close_to_tray, show_tray_icon) = {
                            let g = state.inner.lock().unwrap();
                            (g.settings.close_to_tray, g.settings.show_tray_icon)
                        };
                        if !state.allow_exit.load(Ordering::Acquire)
                            && close_to_tray
                            && show_tray_icon
                        {
                            api.prevent_close();
                            state.save_playback_state_now();
                            let _ = window.hide();
                        }
                    }
                }
            }
            #[cfg(not(desktop))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            commands::player_toggle,
            commands::player_set_paused,
            commands::player_next,
            commands::player_prev,
            commands::player_shuffle,
            commands::player_repeat,
            commands::player_ab_loop,
            commands::player_pitch,
            commands::player_speed,
            commands::player_mute,
            commands::player_seek,
            commands::player_volume,
            commands::player_like,
            commands::player_play_video,
            commands::search_all,
            commands::search_all_rest,
            commands::search_suggestions,
            commands::get_home,
            commands::get_home_cached,
            commands::get_home_more,
            commands::open_artist,
            commands::open_album,
            commands::open_playlist,
            commands::prefetch_page,
            commands::open_playlist_rest,
            commands::get_lyrics,
            commands::search_lyrics,
            commands::pick_lyrics,
            commands::get_library,
            commands::get_history,
            commands::stats_get,
            commands::stats_clear,
            commands::history_delete_item,
            commands::library_save_track,
            commands::playlists_mine,
            commands::playlist_create,
            commands::playlist_add_videos,
            commands::playlist_remove_videos,
            commands::playlist_add_to_library,
            commands::playlist_remove_from_library,
            commands::playlist_rename,
            commands::playlist_set_description,
            commands::playlist_delete,
            commands::get_queue,
            commands::queue_get,
            commands::queue_set,
            commands::queue_enqueue,
            commands::queue_play_next,
            commands::queue_remove_video,
            commands::queue_move_front,
            commands::queue_clear,
            commands::get_settings,
            commands::set_settings,
            commands::audio_list_devices,
            commands::audio_set_device,
            commands::cache_get_stats,
            commands::cache_clear,
            commands::settings_export,
            commands::settings_import,
            commands::pick_download_dir,
            commands::download_current,
            commands::download_track,
            commands::viz_active,
            commands::ui_hidden,
            commands::window_show,
            commands::startup_mark,
            commands::window_mini_mode,
            commands::window_set_always_on_top,
            commands::window_set_system_bar_theme,
            commands::window_set_high_refresh_rate,
            commands::share_link,
            commands::sleep_timer_set_minutes,
            commands::sleep_timer_set_track_end,
            commands::sleep_timer_clear,
            commands::updater_get_state,
            commands::updater_check,
            commands::updater_open_release,
            commands::updater_download_and_install,
            commands::updater_install,
            commands::lastfm_status,
            commands::lastfm_auth_start,
            commands::lastfm_auth_complete,
            commands::lastfm_disconnect,
            commands::discord_status,
            commands::auth_get_status,
            commands::auth_import_browser,
            commands::auth_import_file,
            commands::auth_import_header,
            commands::auth_open_login_window,
            commands::auth_sync_login_window,
            commands::auth_logout,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            startup_trace("setup begin (webview created)");

            let paths = AppPaths::resolve(app);
            // AuthStore is created first so settings secrets can be overlaid (and any
            // legacy secrets embedded in settings.json migrated out) at load time.
            #[cfg(desktop)]
            let (
                auth_store,
                settings_store,
                playback_state_store,
                home_cache_store,
                sqlite_store,
                initial_settings,
                has_saved_playback,
                auth_meta,
                audio_cache,
                ytm,
                resolver,
            ) = {
                let (
                    auth_store,
                    settings_store,
                    playback_state_store,
                    home_cache_store,
                    sqlite_store,
                ) = init_stores(&paths);
                let mut initial_settings = settings_store
                    .as_ref()
                    .map(|s| s.load_with_secrets(&auth_store))
                    .unwrap_or_default();
                let has_saved_playback = initial_settings.resume_playback
                    && playback_state_store
                        .as_ref()
                        .and_then(|s| s.load())
                        .is_some();
                startup_trace("stores + settings loaded");

                if std::env::var_os("LLM_VERIFY_LIGHTWEIGHT").is_some() {
                    initial_settings.lightweight_mode = true;
                }

                let auth_meta = auth_store.load_meta();
                let max_cache_bytes = initial_settings
                    .audio_cache_max_mb
                    .saturating_mul(1024 * 1024);
                let audio_cache = init_audio_cache(&paths, max_cache_bytes);
                let ytm = YtmClient::new().expect("Failed to initialize RustyPipe client");
                startup_trace("YtmClient (RustyPipe) built");
                let resolver: Arc<dyn AudioSourceResolver> =
                    Arc::new(YtDlpResolver::with_cookies(None));
                (
                    auth_store,
                    settings_store,
                    playback_state_store,
                    home_cache_store,
                    sqlite_store,
                    initial_settings,
                    has_saved_playback,
                    auth_meta,
                    audio_cache,
                    ytm,
                    resolver,
                )
            };
            #[cfg(desktop)]
            let preloaded_saved_playback: Option<llm_storage::SavedPlaybackState> = None;
            #[cfg(mobile)]
            let stream_client;
            #[cfg(mobile)]
            let (
                auth_store,
                settings_store,
                playback_state_store,
                home_cache_store,
                sqlite_store,
                initial_settings,
                has_saved_playback,
                preloaded_saved_playback,
                auth_meta,
                audio_cache,
                ytm,
                resolver,
            ) = {
                let _ = std::fs::create_dir_all(&paths.config_dir);
                let _ = std::fs::create_dir_all(&paths.cache_dir);
                let auth_store = AuthStore::with_dir(paths.config_dir.clone());
                let settings_store = Some(SettingsStore::with_path(
                    paths.config_dir.join("settings.json"),
                ));
                let mut initial_settings = settings_store
                    .as_ref()
                    .map(|s| s.load_with_secrets(&auth_store))
                    .unwrap_or_default();
                let notify_defaults_marker = paths.config_dir.join(".mobile_notify_defaults_v1");
                if !notify_defaults_marker.exists() {
                    initial_settings.toast_enabled = false;
                    initial_settings.notify_next_up = false;
                    if let Some(ref store) = settings_store {
                        let _ = store.save(&initial_settings, &auth_store);
                    }
                    let _ = std::fs::write(&notify_defaults_marker, b"1");
                }
                if std::env::var_os("LLM_VERIFY_LIGHTWEIGHT").is_some() {
                    initial_settings.lightweight_mode = true;
                }
                let auth_meta = auth_store.load_meta();
                let max_cache_bytes = initial_settings
                    .audio_cache_max_mb
                    .saturating_mul(1024 * 1024);
                let resume_playback = initial_settings.resume_playback;
                let rustypipe_dir = paths.cache_dir.join("rustypipe");
                let visitor_path = paths.cache_dir.join("visitor_id");
                let rt_for_resolver = rt_handle.clone();

                let (
                    (
                        playback_state_store,
                        has_saved_playback,
                        preloaded_saved_playback,
                        home_cache_store,
                        sqlite_store,
                    ),
                    audio_cache,
                    ytm,
                ) = std::thread::scope(|s| {
                    let h_stores = s.spawn(|| {
                        let playback_state_store = Some(PlaybackStateStore::with_path(
                            env_path_override("LLM_PLAYBACK_STATE_PATH")
                                .unwrap_or_else(|| paths.config_dir.join("playback-state.json")),
                        ));
                        let preloaded_saved_playback = if resume_playback {
                            playback_state_store.as_ref().and_then(|st| st.load())
                        } else {
                            None
                        };
                        let has_saved_playback = preloaded_saved_playback.is_some();
                        let home_cache_store = Some(HomeCacheStore::with_path(
                            env_path_override("LLM_HOME_CACHE_PATH")
                                .unwrap_or_else(|| paths.cache_dir.join("home-cache.json")),
                        ));
                        let sqlite_path = env_path_override("LLM_DB_PATH")
                            .unwrap_or_else(|| paths.config_dir.join("lunar.db"));
                        let sqlite_store = SqliteStore::with_path(sqlite_path).ok().map(Arc::new);
                        (
                            playback_state_store,
                            has_saved_playback,
                            preloaded_saved_playback,
                            home_cache_store,
                            sqlite_store,
                        )
                    });
                    let h_cache = s.spawn(|| init_audio_cache(&paths, max_cache_bytes));
                    let fallback_rp_dir = paths.cache_dir.join("rustypipe_fallback");
                    let h_ytm = s.spawn(|| {
                        YtmClient::with_storage_dir(rustypipe_dir.clone()).unwrap_or_else(|err| {
                            eprintln!(
                                "[llm] RustyPipe init failed in {:?}: {}; retrying fallback",
                                rustypipe_dir, err
                            );
                            YtmClient::with_storage_dir(fallback_rp_dir)
                                .or_else(|_| YtmClient::new())
                                .expect("Failed to initialize RustyPipe client")
                        })
                    });
                    (
                        h_stores.join().expect("stores init thread panicked"),
                        h_cache.join().expect("audio cache init thread panicked"),
                        h_ytm.join().expect("YtmClient init thread panicked"),
                    )
                });
                let rp_resolver = RustyPipeResolver::with_client(rt_for_resolver, ytm.rustypipe());
                stream_client = rp_resolver.stream_http_client();
                ytm.keep_visitor(&rt_handle, visitor_path);
                let resolver: Arc<dyn AudioSourceResolver> = Arc::new(rp_resolver);
                startup_trace("mobile parallel init complete");
                (
                    auth_store,
                    settings_store,
                    playback_state_store,
                    home_cache_store,
                    sqlite_store,
                    initial_settings,
                    has_saved_playback,
                    preloaded_saved_playback,
                    auth_meta,
                    audio_cache,
                    ytm,
                    resolver,
                )
            };
            let engine = match audio_cache {
                Some(ref cache) => AudioEngine::with_cache(
                    rt_handle.clone(),
                    Arc::clone(&resolver),
                    Arc::clone(cache),
                ),
                None => AudioEngine::new(rt_handle.clone(), Arc::clone(&resolver)),
            };
            #[cfg(mobile)]
            engine.set_stream_http_client(stream_client);
            engine.set_volume(initial_settings.volume);
            engine.apply_dsp_settings(initial_settings.dsp_settings());
            engine.set_fade_in(initial_settings.fade_in_sec);
            engine.set_preferred_codec(initial_settings.preferred_codec);
            engine.set_mobile_data_saver(initial_settings.mobile_data_saver);
            #[cfg(target_os = "android")]
            engine.set_mobile_data_check(Box::new(android_media::is_on_mobile_data));
            if !initial_settings.audio_output_device.trim().is_empty() {
                if let Err(e) =
                    engine.set_output_device(Some(initial_settings.audio_output_device.clone()))
                {
                    eprintln!("[llm] Failed to open saved audio output device: {}", e);
                }
            }
            startup_trace("AudioEngine built (output device opened)");

            let updater = UpdateController::new(env!("CARGO_PKG_VERSION").to_string());
            let should_check_updates = initial_settings.auto_check_updates
                && std::env::var_os("LLM_DISABLE_UPDATE_CHECK").is_none();

            #[cfg(desktop)]
            let mut discord_client = DiscordRpcClient::new(&rt_handle);
            #[cfg(desktop)]
            let discord_status = discord_client.status_handle();
            #[cfg(not(desktop))]
            let discord_status = Arc::new(Mutex::new("モバイル版では未対応".to_string()));

            let (auth_ready_tx, _) = tokio::sync::watch::channel(false);

            let liked_ids = sqlite_store
.as_ref()
.map(|db| db.liked_ids())
.unwrap_or_default();
            let app_state = Arc::new(TauriAppState {
                rt: rt_handle.clone(),
                ytm,
                resolver,
                engine,
                auth_store,
                auth_ready: auth_ready_tx,
                settings_store,
                playback_state_store,
                home_cache_store,
                restore_pending: AtomicBool::new(has_saved_playback),
                allow_exit: AtomicBool::new(false),
                login_watcher_gen: std::sync::atomic::AtomicU64::new(0),
                login_apply_lock: Mutex::new(()),
                last_updater_sig: Mutex::new(None),
                sqlite_store,
                audio_cache,
                updater,
                download_mgr: DownloadManager::new(),
                sponsorblock: Mutex::new(SponsorBlockClient::new()),
                lastfm: Mutex::new(LastfmController::new()),
                discord_status,
                mpris_task: Mutex::new(None),
                search_cache: Mutex::new(Vec::new()),
                search_rest: Mutex::new(None),
                loop_thread: std::sync::OnceLock::new(),
                lyrics_cache: cfg!(target_os = "android")
                    .then(|| lyrics_cache::LyricsCache::new(paths.cache_dir.join("lyrics"))),
                inner: Mutex::new(InnerState {
                    settings: initial_settings.clone(),
                    queue: QueueState::new(),
                    auth_jar: None,
                    auth_ytm: None,
                    auth_meta,
                    viz_active: false,
                    ui_hidden: false,
                    ab_loop: None,
                    liked_ids,
like_edits: 0,
                    sleep_deadline: None,
                    sleep_track_end: false,
                    mini_mode: false,
                    home_continuation: None,
                    home_guest_continuation: None,
                    settings_dirty_at: None,
                    radio_seq: 0,
                    queue_playlist_id: None,
                    artist_avatar_misses: HashMap::new(),
                    #[cfg(mobile)]
                    mobile_page_cache: HashMap::new(),
                }),
            });

            // Local Pear-compatible HTTP API (`127.0.0.1:26538`, desktop only)
            #[cfg(desktop)]
            let (api_snapshot, api_cmd_rx, api_cmd_tx_for_loop, ytm_for_api_sync, api_env_port, api_ctrl) = {
                let api_port = std::env::var("LLM_API_PORT")
                    .ok()
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(initial_settings.api_port);
                let api_enabled =
                    initial_settings.api_enabled || std::env::var_os("LLM_API_PORT").is_some();
                let api_snapshot = Arc::new(RwLock::new(ApiSnapshot::default()));
                let (api_cmd_tx, api_cmd_rx) = mpsc::unbounded_channel::<ApiCommand>();
                let ytm_for_api = app_state.ytm.clone();
                let search_fn: ApiSearchFn = Arc::new(move |q: String| {
                    let client = ytm_for_api.clone();
                    Box::pin(async move { client.search_tracks(&q).await })
                });
                let api_cmd_tx_for_loop = api_cmd_tx.clone();
                let ytm_for_api_sync = app_state.ytm.clone();
                let api_env_port = std::env::var("LLM_API_PORT")
                    .ok()
                    .and_then(|s| s.parse::<u16>().ok());
                let mut api_ctrl = ApiServerController::new();
                api_ctrl.sync(
                    &rt_handle,
                    api_enabled,
                    api_port,
                    &initial_settings.api_token,
                    Arc::clone(&api_snapshot),
                    api_cmd_tx,
                    search_fn,
                    Arc::new(|| {}),
                );
                (
                    api_snapshot,
                    api_cmd_rx,
                    api_cmd_tx_for_loop,
                    ytm_for_api_sync,
                    api_env_port,
                    api_ctrl,
                )
            };

            // Manage state BEFORE creating the main webview window so IPC calls never race setup.
            app.manage(Arc::clone(&app_state));
            let bg_state = Arc::clone(&app_state);
            let verify_login_url = std::env::var("LLM_VERIFY_LOGIN_WINDOW").ok();
            startup_trace("state + API server ready");

            // Match native WebView background to saved theme/opacity from frame 0.
            // Keep native transparency enabled so opacity changes apply live without restart.
            let (init_theme, init_opacity) = {
                let g = bg_state.inner.lock().unwrap();
                (g.settings.theme, g.settings.window_opacity)
            };
            let init_bg = if init_opacity < 0.995 {
                tauri::window::Color(0, 0, 0, 0)
            } else {
                match init_theme {
                    llm_core::ThemeMode::Light => tauri::window::Color(239, 237, 246, 255),
                    _ => tauri::window::Color(13, 12, 19, 255),
                }
            };
            #[cfg(desktop)]
            {
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("Lunar Light Music")
                    .inner_size(1180.0, 760.0)
                    .min_inner_size(820.0, 560.0)
                    .decorations(false)
                    .resizable(true)
                    .visible(true)
                    .transparent(true)
                    .background_color(init_bg)
                    .build()?;

                // Register OS media keys if the user enabled them.
                if bg_state.inner.lock().unwrap().settings.media_keys {
                    commands::sync_media_key_registration(&handle, true);
                }
                if bg_state.inner.lock().unwrap().settings.show_tray_icon {
                    if let Err(e) = tray::setup_tray(&handle, Arc::clone(&bg_state)) {
                        eprintln!("[llm] System tray setup failed: {}", e);
                    }
                }
            }
            #[cfg(not(desktop))]
            {
                let _ = init_bg;
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .build()?;
            }

            // Delay update check so it never competes with first paint / splash animation.
            if should_check_updates {
                let upd_state = Arc::clone(&bg_state);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(3));
                    upd_state.updater.check_now(&upd_state.rt);
                });
            }

            // Load keyring/cookie auth in the background so first frame renders immediately.
            let auth_state = Arc::clone(&bg_state);
            let auth_handle = handle.clone();
            std::thread::spawn(move || {
                let auth_jar = auth_state
                    .auth_store
                    .load_netscape_cookies()
                    .map(|raw| CookieJar::parse_netscape(&raw))
                    .filter(|j| j.is_authenticated());
                let auth_ytm = auth_jar.clone().map(AuthenticatedYtmClient::new);
                #[cfg(desktop)]
                {
                    let cookie_file = auth_state
                        .auth_store
                        .materialize_temp_cookie_file()
                        .ok()
                        .flatten();
                    auth_state.resolver.set_cookie_path(cookie_file);
                }
                {
                    let mut g = auth_state.inner.lock().unwrap();
                    if g.auth_jar.is_none() {
                        g.auth_jar = auth_jar;
                        g.auth_ytm = auth_ytm;
                    }
                }
                // `send` changes nothing while no one is subscribed, which made every wait time out.
                auth_state.auth_ready.send_replace(true);
                let _ = auth_handle.emit_to("main", "auth-ready", true);

                // Restore last playback session (paused at saved position) after cookies are ready.
                let saved_opt = if auth_state.restore_pending.load(Ordering::Acquire) {
                    let resume_enabled = auth_state.inner.lock().unwrap().settings.resume_playback;
                    if resume_enabled {
                        if let Some(preloaded) = preloaded_saved_playback {
                            Some(preloaded)
                        } else {
                            auth_state
                                .playback_state_store
                                .as_ref()
                                .and_then(|s| s.load())
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                // A song picked while this was waiting must not be replaced by the old one.
                let already_playing = auth_state.engine.snapshot().current_track.is_some();
                if let Some(saved) = saved_opt.filter(|_| !already_playing) {
                    let target_pos = if saved.position_secs > 2.0 {
                        if saved.duration_secs > 2.0 {
                            saved.position_secs.min((saved.duration_secs - 2.0).max(0.0))
                        } else {
                            saved.position_secs
                        }
                    } else {
                        0.0
                    };
                    {
                        let mut g = auth_state.inner.lock().unwrap();
                        if !saved.queue.is_empty() {
                            g.queue.items = saved.queue.clone();
                            g.queue.current_index = saved
                                .queue_index
                                .filter(|&idx| idx < g.queue.items.len())
                                .or_else(|| {
                                    g.queue.items.iter().position(|t| t.id == saved.track.id)
                                });
                        } else {
                            g.queue.items = vec![saved.track.clone()];
                            g.queue.current_index = Some(0);
                        }
                        g.queue.set_shuffle(saved.shuffle);
                        g.queue.repeat = saved.repeat;
                        g.queue_playlist_id = saved.playlist_id.clone();
                    }
                    auth_state.play_track(saved.track.clone());
                    auth_state.engine.set_paused(true);
                    if target_pos > 0.0 {
                        auth_state.engine.seek(target_pos);
                    }
                    let _ = auth_handle.emit_to("main", "queue-updated", true);
                    eprintln!(
                        "[lunar] playback state restored (paused): {} @ {:.1}s",
                        saved.track.id, target_pos
                    );
                }
                auth_state.restore_pending.store(false, Ordering::Release);
                #[cfg(mobile)]
                auth_state.resolver.warm_up();
            });

            #[cfg(desktop)]
            if let Some(target) = verify_login_url {
                let url_str = if target.starts_with("http") {
                    target
                } else {
                    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https://music.youtube.com/".to_string()
                };
                if let Ok(url) = url_str.parse::<url::Url>() {
                    let profile_dir = TauriAppState::webview_profile_dir();
                    let _ = std::fs::create_dir_all(&profile_dir);
                    let _ = WebviewWindowBuilder::new(&handle, "ytm-login", WebviewUrl::External(url))
                        .title("YouTube Music ログイン")
                        .inner_size(520.0, 720.0)
                        .data_directory(profile_dir)
                        .build();
                }
            }
            #[cfg(not(desktop))]
            let _ = verify_login_url;

            // Background coordinator loop: API commands, state emission, visualizer, A-B loop, stats
            let state_arc = Arc::clone(&bg_state);
            let app_handle = handle.clone();
            #[cfg(desktop)]
            let api_snap = Arc::clone(&api_snapshot);
            std::thread::spawn(move || {
                #[cfg(desktop)]
                let mut api_cmd_rx = api_cmd_rx;
                #[cfg(desktop)]
                let mut api_ctrl = api_ctrl;
                #[cfg(desktop)]
                let mut last_api_sig: Option<(bool, u16, String)> = None;
                let mut last_state_emit = Instant::now() - Duration::from_secs(1);
                let mut last_emitted_sig: Option<PlayerStateSig> = None;
                let mut last_viz_emit = Instant::now() - Duration::from_secs(1);
                let mut last_playback_save = Instant::now();
                let mut last_playback_sig: Option<(String, bool, bool, llm_core::RepeatMode, usize, Option<usize>)> = None;
                let mut last_nextup_sig: Option<(String, String)> = None;
                let mut last_tick = Instant::now();
                // Set when the sleep timer ended playback with the song, which then stays over.
                let mut asleep = false;
                // The song whose like was asked for, and whether the account was there.
                let mut like_asked: Option<(String, bool)> = None;
                // Unplayable songs passed over since one last played.
                let mut skipped = 0u32;
                let mut failed_since: Option<Instant> = None;
                let mut stats_tracker = stats_session::ListenSessionTracker::new();
                let mut ytm_history = llm_ytm::cookies::YtmHistorySyncer::new();
                #[cfg(target_os = "windows")]
                let mut smtc_ctrl = smtc::SmtcController::init(&app_handle, Arc::clone(&state_arc));
                #[cfg(target_os = "android")]
                let mut lyrics_ahead = lyrics_cache::LyricsAhead::default();
                #[cfg(target_os = "android")]
                let mut android_media_ctrl = android_media::AndroidMediaController::init(
                    app_handle.clone(),
                    Arc::clone(&state_arc),
                );

                #[cfg(mobile)]
                let mut loading_since: Option<Instant> = None;
                #[cfg(mobile)]
                let _ = state_arc.loop_thread.set(std::thread::current());

                loop {
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f64().min(1.0);
                    last_tick = now;

                    // Drain HTTP API commands (desktop only)
                    #[cfg(desktop)]
                    {
                        while let Ok(cmd) = api_cmd_rx.try_recv() {
                            state_arc.handle_api_command(cmd);
                        }
                        if let Ok(mut w) = api_snap.write() {
                            *w = state_arc.build_api_snapshot();
                        }
                    }

                    state_arc.engine.sync_output();
                    let snap = state_arc.engine.snapshot();
                    #[cfg(target_os = "windows")]
                    if let Some(ref mut ctrl) = smtc_ctrl {
                        ctrl.sync(&snap);
                    }
                    #[cfg(target_os = "android")]
                    android_media_ctrl.sync(&snap);
                    let is_playing = snap.status == PlaybackStatus::Playing;

                    // Local SQLite listening stats (one row per session, >=10s threshold)
                    let mut stats_actions = stats_tracker.tick(
                        snap.current_track.as_ref(),
                        is_playing,
                        snap.position_secs,
                        snap.duration_secs,
                        dt,
                    );
                    if snap.status == PlaybackStatus::Ended {
                        if let Some(a) = stats_tracker.flush() {
                            stats_actions.push(a);
                        }
                    }
                    if let Some(ref db) = state_arc.sqlite_store {
                        for action in stats_actions {
                            match action {
                                stats_session::SessionAction::Insert {
                                    track,
                                    listened_secs,
                                } => {
                                    if let Ok(row_id) = db.record_play(&track, listened_secs) {
                                        stats_tracker.set_row_id(&track.id, row_id);
                                    }
                                }
                                stats_session::SessionAction::Update {
                                    row_id,
                                    listened_secs,
                                } => {
                                    let _ = db.update_play_duration(row_id, listened_secs);
                                }
                            }
                        }
                    }

                    // A-B loop + Sleep timer + Ended auto-advance + debounced volume persistence
                    let (ab_loop, sleep_hit, sleep_track_end, viz_want, ui_hidden, flush_settings, auth_ytm, record_ytm_history, discord_settings, queue_sig) = {
                        let mut g = state_arc.inner.lock().unwrap();
                        let sleep_hit = g.sleep_deadline.is_some_and(|d| now >= d);
                        if sleep_hit {
                            g.sleep_deadline = None;
                        }
                        let viz_want = !g.ui_hidden
                            && g.viz_active
                            && g.settings.visualizer_enabled
                            && !g.settings.lightweight_mode;
                        let flush_settings = if g
                            .settings_dirty_at
                            .is_some_and(|t| t.elapsed() >= Duration::from_millis(400))
                        {
                            g.settings_dirty_at = None;
                            Some(g.settings.clone())
                        } else {
                            None
                        };
                        let queue_sig = (
                            g.queue.shuffle,
                            g.queue.repeat,
                            g.queue.items.len(),
                            g.queue.current_index,
                            (g.settings.playback_speed * 100.0).round() as u32,
                            g.settings.pitch_semitones,
                        );
                        (
                            g.ab_loop,
                            sleep_hit,
                            g.sleep_track_end,
                            viz_want,
                            g.ui_hidden,
                            flush_settings,
                            g.auth_ytm.clone(),
                            g.settings.ytm_history_sync,
                            g.settings.clone(),
                            queue_sig,
                        )
                    };

                    // Update Discord Rich Presence (desktop only, internally throttled to >= 500ms)
                    #[cfg(desktop)]
                    {
                        let discord_track = match snap.status {
                            PlaybackStatus::Idle | PlaybackStatus::Error(_) => None,
                            _ => snap.current_track.as_ref(),
                        };
                        discord_client.maybe_update(
                            &discord_settings,
                            discord_track,
                            snap.status == PlaybackStatus::Paused,
                            snap.position_secs,
                            snap.duration_secs,
                        );
                    }

                    // Local HTTP API sync (desktop only)
                    #[cfg(desktop)]
                    {
                        let eff_api_port = api_env_port.unwrap_or(discord_settings.api_port);
                        let eff_api_enabled = discord_settings.api_enabled || api_env_port.is_some();
                        let api_sig = (
                            eff_api_enabled,
                            eff_api_port,
                            discord_settings.api_token.clone(),
                        );
                        if last_api_sig.as_ref() != Some(&api_sig) {
                            last_api_sig = Some(api_sig);
                            let ytm_for_api = ytm_for_api_sync.clone();
                            let search_fn: ApiSearchFn = Arc::new(move |q: String| {
                                let client = ytm_for_api.clone();
                                Box::pin(async move { client.search_tracks(&q).await })
                            });
                            api_ctrl.sync(
                                &state_arc.rt,
                                eff_api_enabled,
                                eff_api_port,
                                &discord_settings.api_token,
                                Arc::clone(&api_snap),
                                api_cmd_tx_for_loop.clone(),
                                search_fn,
                                Arc::new(|| {}),
                            );
                        }
                    }

                    #[cfg(target_os = "android")]
                    lyrics_ahead.tick(
                        &state_arc,
                        snap.current_track.as_ref(),
                        is_playing,
                        snap.position_secs,
                        snap.duration_secs,
                    );

                    let like_wanted = snap
                        .current_track
                        .as_ref()
                        .map(|t| (t.id.clone(), auth_ytm.is_some()));
                    if like_wanted != like_asked {
                        if let Some((id, true)) = &like_wanted {
                            state_arc.load_like(id.clone());
                        }
                        like_asked = like_wanted;
                    }

                    // Last.fm scrobbling (now-playing at >=3s, scrobble at threshold)
                    state_arc.lastfm.lock().unwrap().on_tick(
                        &state_arc.rt,
                        &discord_settings,
                        snap.current_track.as_ref(),
                        is_playing,
                        snap.position_secs,
                        snap.duration_secs,
                    );

                    // Forward updater state changes (deduplicated with commands.rs
                    // via state_arc.last_updater_sig).
                    commands::emit_updater_state(&app_handle, &state_arc);

                    // SponsorBlock: fetch segments in the background and seek
                    // past non-music sections while playing.
                    if discord_settings.sponsor_block_enabled {
                        if is_playing {
                            if let Some(cur) = snap.current_track.as_ref() {
                                let skip = state_arc.sponsorblock.lock().unwrap().check_skip(
                                    &state_arc.rt,
                                    &cur.id,
                                    snap.position_secs,
                                    snap.duration_secs,
                                    &discord_settings.sponsor_block_categories,
                                );
                                if let Some((seg, target)) = skip {
                                    state_arc.engine.seek(target);
                                    let _ = app_handle.emit_to(
                                        "main",
                                        "sponsorblock-skipped",
                                        serde_json::json!({
                                            "category": seg.category,
                                            "start": seg.start,
                                            "end": seg.end,
                                            "videoId": cur.id,
                                        }),
                                    );
                                }
                            }
                        }
                    } else {
                        state_arc.sponsorblock.lock().unwrap().reset();
                    }

                    // "Up next" card: announce the queued next track once when
                    // playback enters its final 5 seconds (frontend hides it
                    // again on seek-back/track change; leaving the window
                    // re-arms the announcement here). Suppressed under shuffle,
                    // where the actual next track is not knowable in advance.
                    if discord_settings.notify_next_up {
                        let remaining = snap.duration_secs - snap.position_secs;
                        if remaining > 5.0 || remaining <= 0.0 || snap.duration_secs <= 0.0 {
                            last_nextup_sig = None;
                        } else if is_playing {
                            if let Some(cur) = snap.current_track.as_ref() {
                                let (next_t, shuffled) = {
                                    let mut g = state_arc.inner.lock().unwrap();
                                    (g.queue.peek_next().cloned(), g.queue.shuffle)
                                };
                                if let Some(nt) = next_t.filter(|t| !shuffled && t.id != cur.id) {
                                    let sig = (cur.id.clone(), nt.id.clone());
                                    if last_nextup_sig.as_ref() != Some(&sig) {
                                        last_nextup_sig = Some(sig);
                                        let _ = app_handle.emit_to(
                                            "main",
                                            "next-up-show",
                                            serde_json::json!({
                                                "videoId": nt.id,
                                                "title": nt.title,
                                                "artist": nt.artists.join(", "),
                                                "artwork": nt.thumbnail_url.clone().unwrap_or_default(),
                                            }),
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        last_nextup_sig = None;
                    }

                    // Sync playback history to YouTube Music account when enabled
                    let cur_vid = snap.current_track.as_ref().map(|t| t.id.as_str());
                    ytm_history.on_tick(
                        &state_arc.rt,
                        auth_ytm.as_ref(),
                        record_ytm_history,
                        cur_vid,
                        !is_playing,
                        snap.position_secs,
                        snap.duration_secs,
                        snap.volume,
                        snap.muted,
                    );

                    if let Some(settings) = flush_settings {
                        if let Some(ref store) = state_arc.settings_store {
                            if let Err(e) = store.save(&settings, &state_arc.auth_store) {
                                eprintln!("Failed to save debounced settings: {}", e);
                            }
                        }
                    }

                    if sleep_hit {
                        state_arc.engine.set_paused(true);
                        let _ = app_handle.emit_to(
                            "main",
                            "sleep-timer-state",
                            serde_json::Value::Null,
                        );
                    }
                    if is_playing {
                        if let Some((a, b)) = ab_loop {
                            if snap.position_secs >= b {
                                state_arc.engine.seek(a);
                            }
                        }
                    }
                    // Blend into the next song shortly before this one ends.
                    if llm_audio::should_trigger_crossfade(
                        discord_settings.crossfade_secs,
                        snap.position_secs,
                        snap.duration_secs,
                        !is_playing,
                        ab_loop.is_some(),
                        sleep_track_end,
                    ) {
                        let next_t = {
                            let mut g = state_arc.inner.lock().unwrap();
                            let ahead = g.queue.peek_next().map(|t| t.id.clone());
                            let cur = snap.current_track.as_ref().map(|t| t.id.clone());
                            if ahead.is_some() && ahead != cur {
                                g.queue.advance_next().cloned()
                            } else {
                                None
                            }
                        };
                        if let Some(t) = next_t {
                            // What is left of this song, which speed stretches.
                            let left = (snap.duration_secs - snap.position_secs)
                                / f64::from(discord_settings.playback_speed.max(0.1));
                            let fade = left.round().clamp(1.0, 12.0) as u32;
                            state_arc.play_track_with_fade(t, fade);
                        }
                    }

                    if is_playing {
                        skipped = 0;
                    }
                    match &snap.status {
                        // A song that cannot be played must not stop the queue.
                        PlaybackStatus::Error(e)
                            if skipped < MAX_SKIPS_IN_A_ROW
                                && !sleep_track_end
                                && !state_arc.engine.is_paused_intent()
                                && state_arc.engine.output_available()
                                && !is_network_error(e) =>
                        {
                            let since = *failed_since.get_or_insert(now);
                            if since.elapsed() >= SKIP_DELAY {
                                failed_since = None;
                                let next_t = {
                                    let mut g = state_arc.inner.lock().unwrap();
                                    if g.queue.repeat == llm_core::RepeatMode::One {
                                        None
                                    } else {
                                        g.queue.advance_next().cloned()
                                    }
                                };
                                match next_t {
                                    Some(t) => {
                                        skipped += 1;
                                        state_arc.play_track(t);
                                    }
                                    None => skipped = MAX_SKIPS_IN_A_ROW,
                                }
                            }
                        }
                        _ => failed_since = None,
                    }

                    asleep &= snap.status == PlaybackStatus::Ended;
                    if snap.status == PlaybackStatus::Ended && !asleep {
                        if sleep_track_end {
                            asleep = true;
                            let mut g = state_arc.inner.lock().unwrap();
                            g.sleep_track_end = false;
                            drop(g);
                            let _ = app_handle.emit_to(
                                "main",
                                "sleep-timer-state",
                                serde_json::Value::Null,
                            );
                        } else {
                            let next_t = {
                                let mut g = state_arc.inner.lock().unwrap();
                                g.queue.advance_next().cloned()
                            };
                            if let Some(t) = next_t {
                                state_arc.play_track(t);
                            }
                        }
                    }

                    // Persist playback state on signature change or every 5s while playing.
                    if matches!(snap.status, PlaybackStatus::Playing | PlaybackStatus::Paused) {
                        if let Some(ref cur) = snap.current_track {
                            let sig = {
                                let g = state_arc.inner.lock().unwrap();
                                (
                                    cur.id.clone(),
                                    snap.status == PlaybackStatus::Paused,
                                    g.queue.shuffle,
                                    g.queue.repeat,
                                    g.queue.items.len(),
                                    g.queue.current_index,
                                )
                            };
                            let sig_changed = last_playback_sig.as_ref() != Some(&sig);
                            #[cfg(mobile)]
                            const PLAYBACK_SAVE_INTERVAL: Duration = Duration::from_secs(20);
                            #[cfg(not(mobile))]
                            const PLAYBACK_SAVE_INTERVAL: Duration = Duration::from_secs(5);
                            if sig_changed
                                || (is_playing
                                    && last_playback_save.elapsed() >= PLAYBACK_SAVE_INTERVAL)
                            {
                                last_playback_sig = Some(sig);
                                last_playback_save = Instant::now();
                                state_arc.save_playback_state_now();
                            }
                        }
                    }

                    // Emit player-state immediately on state change, otherwise low-frequency sync.
                    let status_code = match snap.status {
                        PlaybackStatus::Idle => 0,
                        PlaybackStatus::Loading if state_arc.engine.is_paused_intent() => 6,
                        PlaybackStatus::Loading => 1,
                        PlaybackStatus::Playing => 2,
                        PlaybackStatus::Paused => 3,
                        PlaybackStatus::Ended => 4,
                        PlaybackStatus::Error(_) => 5,
                    };
                    let state_sig = (
                        snap.current_track.as_ref().map(|t| t.id.clone()),
                        status_code,
                        snap.muted,
                        queue_sig.0,
                        queue_sig.1,
                        queue_sig.2,
                        queue_sig.3,
                        (snap.volume * 100.0).round() as u32,
                        queue_sig.4,
                        queue_sig.5,
                        // Coming back to the screen must show the current state at once.
                        cfg!(mobile) && ui_hidden,
                    );
                    let state_sig_changed = last_emitted_sig.as_ref() != Some(&state_sig);
                    let state_interval = if ui_hidden {
                        // Nobody sees it; changes and the return to the screen are sent anyway.
                        Duration::from_millis(if cfg!(mobile) { 60_000 } else { 2000 })
                    } else if is_playing {
                        Duration::from_millis(500)
                    } else {
                        Duration::from_millis(1000)
                    };
                    if state_sig_changed || last_state_emit.elapsed() >= state_interval {
                        last_emitted_sig = Some(state_sig);
                        last_state_emit = Instant::now();
                        let payload = state_arc.build_player_state_json();
                        let _ = app_handle.emit_to("main", "player-state", payload);
                    }

                    // Emit visualizer-levels (~30fps when active and visible)
                    if is_playing && viz_want && !ui_hidden && last_viz_emit.elapsed() >= Duration::from_millis(33) {
                        last_viz_emit = Instant::now();
                        if let Some((bands, bass)) = state_arc.engine.poll_viz_bands() {
                            let _ = app_handle.emit_to(
                                "main",
                                "visualizer-levels",
                                visualizer_payload(&bands, bass),
                            );
                        }
                    }

                    let sleep_ms = if is_playing && !ui_hidden && (viz_want || ab_loop.is_some()) {
                        33
                    } else if ui_hidden {
                        250
                    } else {
                        100
                    };
                    #[cfg(mobile)]
                    {
                        // Only what has to be caught in the middle of a song needs the short sleep.
                        let relaxed = ui_hidden
                            && ab_loop.is_none()
                            && !discord_settings.sponsor_block_enabled
                            && discord_settings.crossfade_secs == 0;
                        let loading = snap.status == PlaybackStatus::Loading;
                        loading_since = loading.then(|| loading_since.unwrap_or(now));
                        let stuck = loading_since.is_some_and(|t| t.elapsed() > Duration::from_secs(5));
                        let sleep_ms = match (relaxed, stuck) {
                            (_, true) => sleep_ms.max(250),
                            (true, _) => mobile_poll_ms(HIDDEN_SLEEP_MS, &snap),
                            _ => mobile_poll_ms(sleep_ms, &snap),
                        };
                        std::thread::park_timeout(Duration::from_millis(sleep_ms));
                    }
                    #[cfg(not(mobile))]
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                }
            });

            startup_trace("setup end (background threads spawned)");
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |app, event| {
            if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
                if let Some(exit_state) = app.try_state::<Arc<TauriAppState>>() {
                    exit_state.save_playback_state_now();
                }
            }
            if matches!(event, RunEvent::Ready) {
                startup_trace("event loop ready (window mapped)");
            }
        });
    drop(rt);
}

/// How many unplayable songs are passed over before playback stops, in case the
/// reason is something else than the songs.
const MAX_SKIPS_IN_A_ROW: u32 = 3;
/// How long an unplayable song's message stays before the next one starts.
const SKIP_DELAY: Duration = Duration::from_secs(2);

/// Whether a song failed because of the connection. The next one would fail as well.
fn is_network_error(err: &str) -> bool {
    [
        "error sending request",
        "HTTP request error",
        "HTTP body read error",
        "Failed to resolve",
        "name resolution",
        "Network is unreachable",
        "Connection refused",
        "timed out",
    ]
    .iter()
    .any(|s| err.contains(s))
}

/// Rounded to four decimals: full `f32` text is three times as long, and this is
/// serialized, sent to the WebView and parsed 30 times a second.
fn visualizer_payload(bands: &[f32], bass: f32) -> serde_json::Value {
    let round = |v: f32| (f64::from(v) * 1e4).round() / 1e4;
    let bands: Vec<f64> = bands.iter().map(|&v| round(v)).collect();
    serde_json::json!({ "bands": bands, "bass": round(bass) })
}

/// The coordinator's sleep while the app is off screen. Below the second that the
/// listening time counts per round at most.
#[cfg(mobile)]
const HIDDEN_SLEEP_MS: u64 = 900;

/// Shortens the coordinator's sleep where its delay is felt: while a track loads,
/// and around the end of a track, which this loop has to notice to start the next.
#[cfg(any(mobile, test))]
fn mobile_poll_ms(default_ms: u64, snap: &llm_core::PlaybackSnapshot) -> u64 {
    const FAST_MS: u64 = 16;
    match snap.status {
        PlaybackStatus::Loading => FAST_MS.min(default_ms),
        PlaybackStatus::Playing if snap.duration_secs > 0.0 => {
            let left_ms = ((snap.duration_secs - snap.position_secs) * 1000.0)
                .round()
                .max(0.0) as u64;
            default_ms.min(left_ms.max(FAST_MS))
        }
        _ => default_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualizer_payload_is_compact() {
        let v = visualizer_payload(&[0.123_456_79, 1.0], 0.333_333_34);
        assert_eq!(v.to_string(), r#"{"bands":[0.1235,1.0],"bass":0.3333}"#);
    }

    #[test]
    fn mobile_poll_speeds_up_only_while_loading_and_near_the_end() {
        let snap = |status, position_secs| llm_core::PlaybackSnapshot {
            status,
            position_secs,
            duration_secs: 200.0,
            ..Default::default()
        };
        assert_eq!(mobile_poll_ms(100, &snap(PlaybackStatus::Loading, 0.0)), 16);
        assert_eq!(
            mobile_poll_ms(250, &snap(PlaybackStatus::Playing, 50.0)),
            250
        );
        assert_eq!(
            mobile_poll_ms(250, &snap(PlaybackStatus::Playing, 199.9)),
            100
        );
        assert_eq!(
            mobile_poll_ms(250, &snap(PlaybackStatus::Playing, 200.5)),
            16
        );
        assert_eq!(
            mobile_poll_ms(100, &snap(PlaybackStatus::Paused, 199.9)),
            100
        );
    }

    fn temp_app_paths(tag: &str) -> (PathBuf, AppPaths) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "llm-tauri-paths-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        let paths = AppPaths {
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
        };
        (root, paths)
    }

    #[test]
    fn init_stores_uses_injected_app_paths() {
        let (root, paths) = temp_app_paths("stores");
        let (auth, settings, playback, home_cache, sqlite) = init_stores(&paths);
        assert!(paths.config_dir.is_dir());
        assert!(paths.cache_dir.is_dir());
        assert!(settings.is_some());
        assert!(playback.is_some());
        assert!(home_cache.is_some());
        assert!(sqlite.is_some());

        let mut s = settings.as_ref().unwrap().load_with_secrets(&auth);
        s.volume = 0.42;
        settings.as_ref().unwrap().save(&s, &auth).unwrap();
        assert!(paths.config_dir.join("settings.json").is_file());
        let reloaded = settings.as_ref().unwrap().load_with_secrets(&auth);
        assert!((reloaded.volume - 0.42).abs() < 1e-4);

        let db_exists = paths.config_dir.join("lunar.db").is_file();
        assert!(db_exists || std::env::var_os("LLM_DB_PATH").is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn init_audio_cache_uses_injected_cache_dir() {
        let (root, paths) = temp_app_paths("cache");
        let cache = init_audio_cache(&paths, 1024 * 1024);
        assert!(cache.is_some());
        assert!(paths.cache_dir.join("audio").is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
