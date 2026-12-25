#![allow(unused_imports)]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use llm_core::{
    effective_key_bindings, is_valid_video_id, AudioCodecPreference, SearchFilter,
    SearchResultItem, StatsRange, ThemeMode, Track, VizColorMode, VizStyle, KEY_ACTION_DEFS,
};
use llm_storage::AuthProvider;
use llm_ytm::cookies::{
    bare_playlist_id, fetch_up_next_public, import_cookies_from_browser, AuthenticatedYtmClient,
    CookieJar, NetscapeCookie,
};
use llm_ytm::download::{default_download_dir, resolve_download_dir};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::state::{
    album_to_js_item, artist_to_js_item, fmt_duration, js_item_to_track, playlist_to_js_item,
    search_item_to_js, track_to_js_item, AuthStatusResponse, TauriAppState,
};

use super::*;

#[tauri::command(async)]
pub fn get_settings(state: State<'_, Arc<TauriAppState>>) -> Value {
    let g = state.inner.lock().unwrap();
    settings_to_js(&g.settings)
}

/// OS media keys handled when the `mediaKeys` setting is enabled
/// (global-shortcut platforms; Linux uses MPRIS instead).
#[cfg(not(target_os = "linux"))]
const MEDIA_KEYS: [&str; 4] = [
    "MediaPlayPause",
    "MediaTrackNext",
    "MediaTrackPrevious",
    "MediaStop",
];

/// Registers/unregisters OS media keys according to the setting.
///
/// Linux uses MPRIS on the session D-Bus (Wayland routes media keys to the
/// MPRIS player; the global-hotkey backend is X11-only and would silently
/// do nothing there). Windows/macOS use global shortcut grabs.
pub fn sync_media_key_registration(_app: &AppHandle, _enabled: bool) {
    #[cfg(target_os = "linux")]
    {
        sync_mpris_registration(_app, _enabled);
    }
    #[cfg(all(desktop, not(target_os = "linux")))]
    {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;

        let gs = _app.global_shortcut();
        if _enabled {
            for key in MEDIA_KEYS {
                if !gs.is_registered(key) {
                    if let Err(e) = gs.register(key) {
                        eprintln!("[llm] media key {} registration failed: {}", key, e);
                    }
                }
            }
        } else {
            for key in MEDIA_KEYS {
                if gs.is_registered(key) {
                    let _ = gs.unregister(key);
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn sync_mpris_registration(app: &AppHandle, enabled: bool) {
    use tauri::Manager;

    let state: Arc<TauriAppState> = app.state::<Arc<TauriAppState>>().inner().clone();
    let mut slot = state.mpris_task.lock().unwrap();
    let alive = slot.as_ref().is_some_and(|h| !h.is_finished());
    if enabled && !alive {
        let handle = state
            .rt
            .spawn(crate::mpris::serve(app.clone(), state.clone()));
        *slot = Some(handle.abort_handle());
    } else if !enabled {
        if let Some(h) = slot.take() {
            h.abort();
        }
    }
}

pub fn apply_window_background(app: &AppHandle, theme: ThemeMode, window_opacity: f32) {
    use tauri::Manager;

    if let Some(win) = app.get_webview_window("main") {
        let bg = if window_opacity < 0.995 {
            tauri::window::Color(0, 0, 0, 0)
        } else {
            match theme {
                ThemeMode::Light => tauri::window::Color(239, 237, 246, 255),
                _ => tauri::window::Color(13, 12, 19, 255),
            }
        };
        let _ = win.set_background_color(Some(bg));
    }
}

#[tauri::command(async)]
pub fn set_settings(app: AppHandle, state: State<'_, Arc<TauriAppState>>, patch: Value) -> Value {
    let mut bg_changed = false;
    let mut tray_visibility_changed: Option<bool> = None;
    let mut new_cache_max_mb: Option<u64> = None;
    let mut new_output_device: Option<String> = None;
    {
        let mut g = state.inner.lock().unwrap();
        if let Some(obj) = patch.as_object() {
            if let Some(t) = obj.get("theme").and_then(|v| v.as_str()) {
                g.settings.theme = match t {
                    "light" => ThemeMode::Light,
                    "system" => ThemeMode::System,
                    _ => ThemeMode::Dark,
                };
                bg_changed = true;
            }
            if let Some(c) = obj.get("preferredCodec").and_then(|v| v.as_str()) {
                g.settings.preferred_codec = match c {
                    "opus" => AudioCodecPreference::Opus,
                    "aac" => AudioCodecPreference::Aac,
                    _ => AudioCodecPreference::Auto,
                };
            }
            if let Some(b) = obj.get("mobileDataSaver").and_then(|v| v.as_bool()) {
                g.settings.mobile_data_saver = b;
            }
            if let Some(s) = obj.get("startView").and_then(|v| v.as_str()) {
                g.settings.start_view = if s == "player" {
                    "player".to_string()
                } else {
                    "home".to_string()
                };
            }
            if let Some(b) = obj.get("showSplash").and_then(|v| v.as_bool()) {
                g.settings.show_splash = b;
            }
            if let Some(b) = obj.get("toastEnabled").and_then(|v| v.as_bool()) {
                g.settings.toast_enabled = b;
            }
            if let Some(b) = obj.get("reduceMotion").and_then(|v| v.as_bool()) {
                g.settings.reduce_motion = b;
            }
            if let Some(v) = obj.get("blurStrength").and_then(|v| v.as_u64()) {
                g.settings.blur_strength = v.min(200) as u32;
            }
            if let Some(v) = obj.get("blurOpacity").and_then(|v| v.as_u64()) {
                g.settings.blur_opacity = v.min(100) as u32;
            }
            if let Some(b) = obj.get("highRefreshRate").and_then(|v| v.as_bool()) {
                g.settings.high_refresh_rate = b;
            }
            if let Some(b) = obj.get("lowPowerMode").and_then(|v| v.as_bool()) {
                g.settings.lightweight_mode = b;
            }
            if let Some(v) = obj.get("volume").and_then(|v| v.as_f64()) {
                let vol = if v > 1.0 {
                    (v / 100.0) as f32
                } else {
                    v as f32
                };
                g.settings.volume = vol.clamp(0.0, 1.0);
            }
            if let Some(b) = obj.get("eqEnabled").and_then(|v| v.as_bool()) {
                g.settings.eq_enabled = b;
            }
            if let Some(arr) = obj.get("eqGains").and_then(|v| v.as_array()) {
                for (i, val) in arr.iter().take(5).enumerate() {
                    if let Some(n) = val.as_f64() {
                        g.settings.eq_gains_db[i] = (n as f32).clamp(-12.0, 12.0);
                    }
                }
            }
            if let Some(v) = obj.get("preampDb").and_then(|v| v.as_f64()) {
                g.settings.preamp_db = (v as f32).clamp(-12.0, 12.0);
            }
            if let Some(b) = obj.get("limiter").and_then(|v| v.as_bool()) {
                g.settings.limiter_enabled = b;
            }
            if let Some(b) = obj.get("loudnessNormalize").and_then(|v| v.as_bool()) {
                g.settings.loudness_normalize = b;
            }
            if let Some(b) = obj.get("skipSilence").and_then(|v| v.as_bool()) {
                g.settings.skip_silence = b;
            }
            if let Some(v) = obj.get("fadeInSec").and_then(|v| v.as_f64()) {
                g.settings.fade_in_sec = (v as f32).clamp(0.0, 10.0);
            }
            if let Some(v) = obj.get("playbackRate").and_then(|v| v.as_f64()) {
                g.settings.playback_speed = (v as f32).clamp(0.5, 2.0);
            }
            if let Some(v) = obj.get("pitchSemitones").and_then(|v| v.as_i64()) {
                g.settings.pitch_semitones = (v as i32).clamp(-12, 12);
            }
            if let Some(b) = obj.get("pitchPreserveFormant").and_then(|v| v.as_bool()) {
                g.settings.pitch_preserve_formant = b;
            }
            if let Some(v) = obj.get("crossfadeSec").and_then(|v| v.as_u64()) {
                g.settings.crossfade_secs = (v as u32).min(12);
            }
            if let Some(v) = obj.get("audioCacheMaxMb").and_then(|v| v.as_u64()) {
                let mb = v.clamp(16, 8192);
                g.settings.audio_cache_max_mb = mb;
                new_cache_max_mb = Some(mb);
            }
            if let Some(b) = obj.get("visualizer").and_then(|v| v.as_bool()) {
                g.settings.visualizer_enabled = b;
            }
            if let Some(s) = obj.get("vizPreset").and_then(|v| v.as_str()) {
                g.settings.viz_preset = s.to_string();
            }
            if let Some(s) = obj.get("vizColorMode").and_then(|v| v.as_str()) {
                g.settings.viz_color_mode = match s {
                    "gaming" => VizColorMode::Gaming,
                    "custom" => VizColorMode::Custom,
                    _ => VizColorMode::Accent,
                };
            }
            if let Some(s) = obj.get("vizCustomColor").and_then(|v| v.as_str()) {
                if let Some(rgb) = parse_hex_rgb(s) {
                    g.settings.viz_custom_color = rgb;
                }
            }
            if let Some(m) = obj
                .get("vizStyle")
                .or_else(|| obj.get("vizMode"))
                .and_then(|v| v.as_str())
            {
                g.settings.viz_style = if m == "wave" {
                    VizStyle::Wave
                } else {
                    VizStyle::Bars
                };
            }
            if let Some(v) = obj.get("vizIntensity").and_then(|v| v.as_f64()) {
                g.settings.viz_intensity = (v as f32).clamp(0.1, 3.0);
            }
            if let Some(v) = obj.get("vizSensitivity").and_then(|v| v.as_f64()) {
                g.settings.viz_sensitivity = (v as f32).clamp(0.1, 5.0);
            }
            if let Some(v) = obj.get("vizResponse").and_then(|v| v.as_f64()) {
                g.settings.viz_response = (v as f32).clamp(0.0, 100.0);
            }
            if let Some(v) = obj.get("vizContrast").and_then(|v| v.as_f64()) {
                g.settings.viz_contrast = (v as f32).clamp(0.5, 3.0);
            }
            if let Some(v) = obj.get("vizCeiling").and_then(|v| v.as_f64()) {
                g.settings.viz_ceiling = (v as f32).clamp(0.2, 5.0);
            }
            if let Some(v) = obj.get("vizBarHeight").and_then(|v| v.as_f64()) {
                g.settings.viz_bar_height = (v as f32).clamp(0.05, 1.0);
            }
            if let Some(v) = obj.get("vizBarWidth").and_then(|v| v.as_f64()) {
                g.settings.viz_bar_width = (v as f32).clamp(0.1, 1.0);
            }
            if let Some(v) = obj.get("vizBarCount").and_then(|v| v.as_u64()) {
                g.settings.viz_bar_count = (v as usize).clamp(8, 128);
            }
            if let Some(v) = obj.get("vizFps").and_then(|v| v.as_u64()) {
                g.settings.viz_fps = v.clamp(10, 30) as u32;
            }
            if let Some(b) = obj.get("notifyOnTrackChange").and_then(|v| v.as_bool()) {
                g.settings.notify_on_track_change = b;
            }
            if let Some(b) = obj.get("notifyNextUp").and_then(|v| v.as_bool()) {
                g.settings.notify_next_up = b;
            }
            if let Some(b) = obj.get("mediaKeys").and_then(|v| v.as_bool()) {
                g.settings.media_keys = b;
            }
            if let Some(b) = obj.get("showUnofficialNote").and_then(|v| v.as_bool()) {
                g.settings.show_unofficial_note = b;
            }
            if let Some(b) = obj.get("showAmbientClock").and_then(|v| v.as_bool()) {
                g.settings.show_ambient_clock = b;
            }
            if let Some(b) = obj.get("showMoonPhase").and_then(|v| v.as_bool()) {
                g.settings.show_moon_phase = b;
            }
            if let Some(b) = obj.get("expandPlayerActions").and_then(|v| v.as_bool()) {
                g.settings.expand_player_actions = b;
            }
            if let Some(v) = obj.get("windowOpacity").and_then(|v| v.as_f64()) {
                let op = (v as f32).clamp(0.25, 1.0);
                g.settings.window_opacity = if op.is_finite() { op } else { 1.0 };
                bg_changed = true;
            }
            if let Some(b) = obj.get("showTrayIcon").and_then(|v| v.as_bool()) {
                g.settings.show_tray_icon = b;
                tray_visibility_changed = Some(b);
            }
            if let Some(b) = obj.get("closeToTray").and_then(|v| v.as_bool()) {
                g.settings.close_to_tray = b;
            }
            if let Some(s) = obj.get("audioOutputDevice").and_then(|v| v.as_str()) {
                let trimmed = s.trim().to_string();
                g.settings.audio_output_device = trimmed.clone();
                new_output_device = Some(trimmed);
            }
            if let Some(b) = obj.get("miniAlwaysOnTop").and_then(|v| v.as_bool()) {
                g.settings.mini_always_on_top = b;
            }
            if let Some(b) = obj
                .get("sidebarPlaylistsCollapsed")
                .and_then(|v| v.as_bool())
            {
                g.settings.sidebar_playlists_collapsed = b;
            }
            if let Some(b) = obj.get("apiEnabled").and_then(|v| v.as_bool()) {
                g.settings.api_enabled = b;
            }
            if let Some(v) = obj.get("apiPort").and_then(|v| v.as_u64()) {
                if let Ok(port) = u16::try_from(v) {
                    if port > 0 {
                        g.settings.api_port = port;
                    }
                }
            }
            if let Some(s) = obj.get("apiToken").and_then(|v| v.as_str()) {
                g.settings.api_token = s.to_string();
            }
            if let Some(b) = obj.get("lyricsAutoScroll").and_then(|v| v.as_bool()) {
                g.settings.lyrics_auto_scroll = b;
            }
            if let Some(v) = obj.get("lyricsFontSize").and_then(|v| v.as_u64()) {
                g.settings.lyrics_font_size = (v as u32).clamp(12, 24);
            }
            if let Some(s) = obj.get("accentColor").and_then(|v| v.as_str()) {
                g.settings.accent_color = s.to_string();
            }
            if let Some(s) = obj.get("downloadDir").and_then(|v| v.as_str()) {
                g.settings.download_dir = s.to_string();
            }
            if let Some(b) = obj.get("autoCheckUpdates").and_then(|v| v.as_bool()) {
                g.settings.auto_check_updates = b;
            }
            if let Some(b) = obj
                .get("recordYtmHistory")
                .or_else(|| obj.get("ytmHistorySync"))
                .and_then(|v| v.as_bool())
            {
                g.settings.ytm_history_sync = b;
            }
            if let Some(b) = obj.get("resumePlayback").and_then(|v| v.as_bool()) {
                g.settings.resume_playback = b;
                if !b {
                    if let Some(ref store) = state.playback_state_store {
                        store.clear();
                    }
                }
            }
            if let Some(b) = obj.get("recordSearchHistory").and_then(|v| v.as_bool()) {
                g.settings.record_search_history = b;
            }
            if let Some(b) = obj.get("showRecentPlays").and_then(|v| v.as_bool()) {
                g.settings.show_recent_plays = b;
            }
            if let Some(b) = obj
                .get("discordPresence")
                .or_else(|| obj.get("discordRpc"))
                .and_then(|v| v.as_bool())
            {
                g.settings.discord_presence = b;
            }
            if let Some(s) = obj.get("discordClientId").and_then(|v| v.as_str()) {
                g.settings.discord_client_id = s.to_string();
            }
            if let Some(s) = obj.get("discordStatusDisplay").and_then(|v| v.as_str()) {
                g.settings.discord_status_display = s.to_string();
            }
            if let Some(b) = obj.get("discordHideWhenPaused").and_then(|v| v.as_bool()) {
                g.settings.discord_hide_when_paused = b;
            }
            if let Some(b) = obj.get("discordShowButtons").and_then(|v| v.as_bool()) {
                g.settings.discord_show_buttons = b;
            }
            if let Some(b) = obj
                .get("sponsorBlockEnabled")
                .or_else(|| obj.get("sponsorBlock"))
                .and_then(|v| v.as_bool())
            {
                g.settings.sponsor_block_enabled = b;
            }
            if let Some(arr) = obj.get("sponsorBlockCategories").and_then(|v| v.as_array()) {
                g.settings.sponsor_block_categories = arr
                    .iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect();
            }
            if let Some(b) = obj.get("lastfmEnabled").and_then(|v| v.as_bool()) {
                g.settings.lastfm_enabled = b;
            }
            if let Some(s) = obj.get("lastfmApiKey").and_then(|v| v.as_str()) {
                g.settings.lastfm_api_key = s.to_string();
            }
            if let Some(s) = obj.get("lastfmApiSecret").and_then(|v| v.as_str()) {
                g.settings.lastfm_api_secret = s.to_string();
            }
            if let Some(kb) = obj.get("keyBindings").and_then(|v| v.as_object()) {
                g.settings.key_bindings.clear();
                for (k, v) in kb {
                    if let Some(arr) = v.as_array() {
                        let keys: Vec<String> = arr
                            .iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect();
                        g.settings.key_bindings.insert(k.clone(), keys);
                    }
                }
            }
        }
    }
    save_settings_and_apply(&state);
    if let Some(mb) = new_cache_max_mb {
        if let Some(ref cache) = state.audio_cache {
            cache.set_max_bytes(mb.saturating_mul(1024 * 1024));
        }
    }
    if let Some(dev) = new_output_device {
        let arg = if dev.is_empty() { None } else { Some(dev) };
        if let Err(e) = state.engine.set_output_device(arg) {
            eprintln!("[llm] Failed to switch audio output device: {}", e);
        }
    }
    let (media_keys_enabled, theme, window_opacity) = {
        let g = state.inner.lock().unwrap();
        (
            g.settings.media_keys,
            g.settings.theme,
            g.settings.window_opacity,
        )
    };
    if bg_changed {
        apply_window_background(&app, theme, window_opacity);
    }
    #[cfg(desktop)]
    if let Some(vis) = tray_visibility_changed {
        if let Err(e) = crate::tray::set_tray_visible(&app, Arc::clone(state.inner()), vis) {
            eprintln!("[llm] Failed to update system tray visibility: {}", e);
        }
    }
    #[cfg(not(desktop))]
    let _ = tray_visibility_changed;
    sync_media_key_registration(&app, media_keys_enabled);
    get_settings(state)
}

#[tauri::command(async)]
pub async fn pick_download_dir(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
) -> Result<Value, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;

        let current = state.inner.lock().unwrap().settings.download_dir.clone();
        let start_dir = if current.trim().is_empty() {
            default_download_dir()
        } else {
            PathBuf::from(&current)
        };
        let initial_dir = if start_dir.is_dir() {
            Some(start_dir)
        } else {
            start_dir.parent().filter(|p| p.is_dir()).map(PathBuf::from)
        };
        let app_for_dialog = app.clone();
        let picked = tokio::task::spawn_blocking(move || {
            let mut dialog = app_for_dialog
                .dialog()
                .file()
                .set_title("ダウンロード先フォルダを選択");
            if let Some(dir) = initial_dir {
                dialog = dialog.set_directory(dir);
            }
            dialog.blocking_pick_folder()
        })
        .await
        .map_err(|e| format!("フォルダ選択ダイアログエラー: {}", e))?;
        match picked {
            None => Ok(json!({ "ok": true, "dir": current, "cancelled": true })),
            Some(fp) => match fp.into_path() {
                Ok(p) => {
                    let dir = p.to_string_lossy().to_string();
                    {
                        let mut g = state.inner.lock().unwrap();
                        g.settings.download_dir = dir.clone();
                    }
                    save_settings_and_apply(&state);
                    Ok(json!({ "ok": true, "dir": dir }))
                }
                Err(e) => Err(e.to_string()),
            },
        }
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        Err("モバイル版ではこのファイル操作は未対応です".to_string())
    }
}

#[tauri::command]
pub async fn download_current(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
) -> Result<Value, String> {
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        return Ok(json!({ "ok": false, "error": "モバイル版ではダウンロード機能は未対応です" }));
    }
    #[cfg(desktop)]
    {
        let cur = state.engine.snapshot().current_track;
        let Some(t) = cur else {
            return Ok(json!({ "ok": false, "error": "再生中の曲がありません" }));
        };
        download_track(app, state, t.id).await
    }
}

#[tauri::command]
pub async fn download_track(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
    id: String,
) -> Result<Value, String> {
    #[cfg(not(desktop))]
    {
        let _ = (app, state, id);
        return Ok(json!({ "ok": false, "error": "モバイル版ではダウンロード機能は未対応です" }));
    }
    #[cfg(desktop)]
    {
        let (dir, title) = {
            let g = state.inner.lock().unwrap();
            let title = state
                .engine
                .snapshot()
                .current_track
                .filter(|t| t.id == id)
                .map(|t| t.title)
                .unwrap_or_else(|| id.clone());
            let resolved = resolve_download_dir(&g.settings.download_dir)
                .to_string_lossy()
                .to_string();
            (resolved, title)
        };
        let cookie_file = state
            .auth_store
            .materialize_temp_cookie_file()
            .ok()
            .flatten();
        let st_arc = Arc::clone(&*state);
        let app_prog = app.clone();
        let dir_clone = dir.clone();
        let res = state
            .rt
            .spawn_blocking(move || {
                st_arc
                    .download_mgr
                    .download_blocking(id, title, &dir_clone, cookie_file, move |pct| {
                        let _ = app_prog.emit_to("main", "download-progress", pct);
                    })
            })
            .await
            .map_err(|e| format!("download task join error: {}", e))?;

        match res {
            Ok(dr) => {
                let _ = app.emit_to("main", "download-progress", 100.0);
                let dir_str = dr.dir.to_string_lossy().to_string();
                let path_str = dr
                    .file_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| dir_str.clone());
                Ok(json!({ "ok": true, "dir": dir_str, "path": path_str }))
            }
            Err(e) => Ok(json!({ "ok": false, "error": e })),
        }
    }
}

#[tauri::command(async)]
pub fn audio_list_devices(state: State<'_, Arc<TauriAppState>>) -> Value {
    let devices = llm_audio::list_output_devices();
    let selected = state
        .inner
        .lock()
        .unwrap()
        .settings
        .audio_output_device
        .clone();
    json!({ "ok": true, "devices": devices, "selected": selected })
}

#[tauri::command(async)]
pub fn audio_set_device(state: State<'_, Arc<TauriAppState>>, device: String) -> Value {
    let trimmed = device.trim().to_string();
    let arg = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.clone())
    };
    match state.engine.set_output_device(arg) {
        Ok(()) => {
            {
                let mut g = state.inner.lock().unwrap();
                g.settings.audio_output_device = trimmed.clone();
            }
            save_settings_and_apply(&state);
            json!({ "ok": true, "selected": trimmed })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[tauri::command(async)]
pub fn cache_get_stats(state: State<'_, Arc<TauriAppState>>) -> Value {
    let max_mb = state.inner.lock().unwrap().settings.audio_cache_max_mb;
    match state.audio_cache {
        Some(ref cache) => {
            let st = cache.stats();
            json!({
                "ok": true,
                "entries": st.entries,
                "totalBytes": st.total_bytes,
                "maxBytes": cache.max_bytes(),
                "maxMb": max_mb,
            })
        }
        None => json!({
            "ok": true,
            "entries": 0,
            "totalBytes": 0u64,
            "maxBytes": max_mb.saturating_mul(1024 * 1024),
            "maxMb": max_mb,
        }),
    }
}

#[tauri::command(async)]
pub fn cache_clear(state: State<'_, Arc<TauriAppState>>) -> Value {
    match state.audio_cache {
        Some(ref cache) => match cache.clear() {
            Ok(()) => {
                let st = cache.stats();
                json!({
                    "ok": true,
                    "entries": st.entries,
                    "totalBytes": st.total_bytes,
                    "maxBytes": cache.max_bytes(),
                })
            }
            Err(e) => json!({ "ok": false, "error": e }),
        },
        None => json!({ "ok": true, "entries": 0, "totalBytes": 0u64, "maxBytes": 0u64 }),
    }
}

const SETTINGS_EXPORT_FORMAT: &str = "lunar-light-music-settings";
const SETTINGS_IMPORT_MAX_BYTES: u64 = 1024 * 1024;

pub(crate) fn sanitize_settings_for_export(src: &llm_core::AppSettings) -> llm_core::AppSettings {
    let mut out = src.clone();
    out.api_token.clear();
    out.lastfm_api_key.clear();
    out.lastfm_api_secret.clear();
    out.lastfm_session_key.clear();
    out.lastfm_username.clear();
    out.cookie_browser.clear();
    out.cookie_file_path.clear();
    out
}

pub(crate) fn merge_imported_settings(
    current: &llm_core::AppSettings,
    raw_json: &str,
) -> Result<llm_core::AppSettings, String> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("JSONの読み込みに失敗しました: {}", e))?;
    let settings_val = if let Some(obj) = val.as_object() {
        if let Some(inner) = obj.get("settings") {
            inner.clone()
        } else {
            val
        }
    } else {
        return Err("設定ファイルの形式が正しくありません".to_string());
    };
    let mut imported: llm_core::AppSettings = serde_json::from_value(settings_val)
        .map_err(|e| format!("設定データの形式が正しくありません: {}", e))?;
    // Preserve local secrets and credentials.
    imported.api_token = current.api_token.clone();
    imported.lastfm_api_key = current.lastfm_api_key.clone();
    imported.lastfm_api_secret = current.lastfm_api_secret.clone();
    imported.lastfm_session_key = current.lastfm_session_key.clone();
    imported.lastfm_username = current.lastfm_username.clone();
    imported.cookie_browser = current.cookie_browser.clone();
    imported.cookie_file_path = current.cookie_file_path.clone();
    // Clamp numeric fields to safe ranges.
    imported.volume = imported.volume.clamp(0.0, 1.0);
    imported.audio_cache_max_mb = imported.audio_cache_max_mb.clamp(16, 8192);
    imported.crossfade_secs = imported.crossfade_secs.min(12);
    imported.playback_speed = imported.playback_speed.clamp(0.5, 2.0);
    imported.pitch_semitones = imported.pitch_semitones.clamp(-12, 12);
    imported.window_opacity = if imported.window_opacity.is_finite() {
        imported.window_opacity.clamp(0.25, 1.0)
    } else {
        1.0
    };
    imported.preamp_db = imported.preamp_db.clamp(-12.0, 12.0);
    imported.lyrics_font_size = imported.lyrics_font_size.clamp(11, 28);
    if imported.api_port < 1024 {
        imported.api_port = 26538;
    }
    Ok(imported)
}

#[tauri::command(async)]
pub async fn settings_export(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
) -> Result<Value, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;

        let safe = {
            let g = state.inner.lock().unwrap();
            sanitize_settings_for_export(&g.settings)
        };
        let payload = json!({
            "format": SETTINGS_EXPORT_FORMAT,
            "version": 1,
            "settings": safe,
        });
        let bytes = serde_json::to_vec_pretty(&payload)
            .map_err(|e| format!("設定のシリアライズに失敗しました: {}", e))?;

        let app_for_dialog = app.clone();
        let picked = tokio::task::spawn_blocking(move || {
            app_for_dialog
                .dialog()
                .file()
                .set_title("設定をエクスポート")
                .set_file_name("lunar-light-music-settings.json")
                .add_filter("JSON", &["json"])
                .blocking_save_file()
        })
        .await
        .map_err(|e| format!("保存ダイアログエラー: {}", e))?;

        match picked {
            None => Ok(json!({ "ok": true, "cancelled": true })),
            Some(fp) => {
                let path = fp.into_path().map_err(|e| e.to_string())?;
                std::fs::write(&path, bytes)
                    .map_err(|e| format!("ファイルの書き込みに失敗しました: {}", e))?;
                Ok(json!({ "ok": true, "path": path.to_string_lossy().to_string() }))
            }
        }
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        Err("モバイル版ではこのファイル操作は未対応です".to_string())
    }
}

#[tauri::command(async)]
pub async fn settings_import(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
) -> Result<Value, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;

        let app_for_dialog = app.clone();
        let picked = tokio::task::spawn_blocking(move || {
            app_for_dialog
                .dialog()
                .file()
                .set_title("設定をインポート")
                .add_filter("JSON", &["json"])
                .blocking_pick_file()
        })
        .await
        .map_err(|e| format!("ファイル選択ダイアログエラー: {}", e))?;

        let Some(fp) = picked else {
            return Ok(json!({ "ok": true, "cancelled": true }));
        };
        let path = fp.into_path().map_err(|e| e.to_string())?;
        let meta = std::fs::metadata(&path)
            .map_err(|e| format!("ファイルの読み込みに失敗しました: {}", e))?;
        if meta.len() > SETTINGS_IMPORT_MAX_BYTES {
            return Err("設定ファイルが大きすぎます（上限 1 MB）".to_string());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("ファイルの読み込みに失敗しました: {}", e))?;
        let merged = {
            let mut g = state.inner.lock().unwrap();
            let next = merge_imported_settings(&g.settings, &raw)?;
            g.settings = next.clone();
            next
        };
        save_settings_and_apply(&state);
        if let Some(ref cache) = state.audio_cache {
            cache.set_max_bytes(merged.audio_cache_max_mb.saturating_mul(1024 * 1024));
        }
        let dev_arg = if merged.audio_output_device.trim().is_empty() {
            None
        } else {
            Some(merged.audio_output_device.clone())
        };
        let _ = state.engine.set_output_device(dev_arg);
        apply_window_background(&app, merged.theme, merged.window_opacity);
        let _ = crate::tray::set_tray_visible(&app, Arc::clone(state.inner()), merged.show_tray_icon);
        sync_media_key_registration(&app, merged.media_keys);
        let out = settings_to_js(&merged);
        Ok(json!({ "ok": true, "settings": out, "path": path.to_string_lossy().to_string() }))
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        Err("モバイル版ではこのファイル操作は未対応です".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_strips_secrets() {
        let s = llm_core::AppSettings {
            api_token: "tok".into(),
            lastfm_api_key: "key".into(),
            lastfm_api_secret: "sec".into(),
            lastfm_session_key: "sess".into(),
            lastfm_username: "user".into(),
            cookie_browser: "firefox".into(),
            cookie_file_path: "/tmp/cookies.txt".into(),
            theme: ThemeMode::Light,
            audio_cache_max_mb: 1024,
            ..Default::default()
        };

        let cleaned = sanitize_settings_for_export(&s);
        assert!(cleaned.api_token.is_empty());
        assert!(cleaned.lastfm_api_key.is_empty());
        assert!(cleaned.lastfm_api_secret.is_empty());
        assert!(cleaned.lastfm_session_key.is_empty());
        assert!(cleaned.lastfm_username.is_empty());
        assert!(cleaned.cookie_browser.is_empty());
        assert!(cleaned.cookie_file_path.is_empty());
        assert_eq!(cleaned.theme, ThemeMode::Light);
        assert_eq!(cleaned.audio_cache_max_mb, 1024);
    }

    #[test]
    fn import_preserves_secrets_and_clamps() {
        let cur = llm_core::AppSettings {
            api_token: "keep-token".into(),
            lastfm_api_key: "keep-key".into(),
            lastfm_session_key: "keep-session".into(),
            cookie_browser: "chrome".into(),
            ..Default::default()
        };

        let incoming = json!({
            "format": SETTINGS_EXPORT_FORMAT,
            "version": 1,
            "settings": {
                "api_token": "overwrite-me",
                "lastfm_api_key": "",
                "volume": 5.0,
                "window_opacity": 0.01,
                "audio_cache_max_mb": 99999,
                "show_tray_icon": false,
                "close_to_tray": true,
                "mini_always_on_top": true,
            }
        });
        let merged = merge_imported_settings(&cur, &incoming.to_string()).unwrap();
        assert_eq!(merged.api_token, "keep-token");
        assert_eq!(merged.lastfm_api_key, "keep-key");
        assert_eq!(merged.lastfm_session_key, "keep-session");
        assert_eq!(merged.cookie_browser, "chrome");
        assert_eq!(merged.volume, 1.0);
        assert_eq!(merged.window_opacity, 0.25);
        assert_eq!(merged.audio_cache_max_mb, 8192);
        assert!(!merged.show_tray_icon);
        assert!(merged.close_to_tray);
        assert!(merged.mini_always_on_top);
    }
}
