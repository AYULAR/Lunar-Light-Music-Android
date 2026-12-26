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

#[tauri::command]
pub fn window_show(app: AppHandle) {
    crate::startup_trace("frontend showWindow (page painted)");
    #[cfg(desktop)]
    if let Some(win) = app.get_webview_window("main") {
        if !win.is_visible().unwrap_or(false) {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
    #[cfg(not(desktop))]
    let _ = app;
}

/// Frontend startup diagnostics: forwards a perf mark to the startup trace.
#[tauri::command]
pub fn startup_mark(label: String) {
    crate::startup_trace(&format!("frontend: {label}"));
}

#[tauri::command]
pub fn window_mini_mode(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        return json!({ "ok": false });
    }
    #[cfg(desktop)]
    {
        let (next, pin) = {
            let mut g = state.inner.lock().unwrap();
            g.mini_mode = !g.mini_mode;
            (g.mini_mode, g.settings.mini_always_on_top)
        };
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_always_on_top(next && pin);
        }
        let _ = app.emit("mini-mode-changed", next);
        json!({ "ok": true, "mini": next })
    }
}

#[tauri::command]
pub fn window_set_always_on_top(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
    on: bool,
) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (app, state, on);
        return json!({ "ok": false });
    }
    #[cfg(desktop)]
    {
        let is_mini = {
            let mut g = state.inner.lock().unwrap();
            g.settings.mini_always_on_top = on;
            g.mini_mode
        };
        save_settings_and_apply(&state);
        if is_mini {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_always_on_top(on);
            }
        }
        let _ = app.emit("mini-always-on-top-changed", on);
        json!({ "ok": true, "alwaysOnTop": on })
    }
}

/// Opens the system share sheet. Only Android has one here.
#[tauri::command]
pub fn share_link(url: String, title: String) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return crate::android_media::share_android_link(&url, &title);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (url, title);
        Err("この環境では共有画面を利用できません".into())
    }
}

#[tauri::command]
pub fn window_set_system_bar_theme(light: bool, follow_system: bool) {
    #[cfg(target_os = "android")]
    crate::android_media::set_android_system_bar_theme(light, follow_system);
    #[cfg(not(target_os = "android"))]
    let _ = (light, follow_system);
}

/// Requests the display's highest refresh rate. Only Android needs asking.
#[tauri::command]
pub fn window_set_high_refresh_rate(on: bool) {
    #[cfg(target_os = "android")]
    crate::android_media::set_android_high_refresh_rate(on);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}
