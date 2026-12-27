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

pub fn updater_state_json(u: &llm_api::UpdateState) -> Value {
    use llm_api::UpdateStatus;
    let status = match u.status {
        UpdateStatus::Idle => "idle",
        UpdateStatus::Checking => "checking",
        UpdateStatus::Available => "available",
        UpdateStatus::Downloading => "downloading",
        UpdateStatus::Downloaded => "downloaded",
        UpdateStatus::NotAvailable => "not-available",
        UpdateStatus::Error => "error",
    };
    json!({
        "status": status,
        "currentVersion": u.current_version,
        "availableVersion": u.available_version,
        "releaseUrl": u.release_url,
        "message": u.message,
        "progress": u.progress,
        // Android has no in-app installer: the UI offers the release page instead.
        "canInstall": cfg!(desktop) && matches!(u.status, UpdateStatus::Available | UpdateStatus::Downloaded),
        "fallbackToManual": matches!(u.status, UpdateStatus::Error),
    })
}

#[tauri::command(async)]
pub fn updater_get_state(state: State<'_, Arc<TauriAppState>>) -> Value {
    updater_state_json(&state.updater.state())
}

#[tauri::command(async)]
pub fn updater_check(state: State<'_, Arc<TauriAppState>>) -> Value {
    state.updater.check_now(&state.rt);
    updater_get_state(state)
}

#[tauri::command(async)]
pub fn updater_open_release(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    // Actually open the sanitized release page with the system handler
    // (tauri-plugin-opener), not just hand the URL back to the frontend.
    use tauri_plugin_opener::OpenerExt;
    let url = state.updater.release_page_url();
    let opened = app.opener().open_url(&url, None::<&str>).is_ok();
    json!({ "ok": opened, "url": url })
}

pub(crate) fn emit_updater_state(app: &AppHandle, state: &TauriAppState) {
    let u = state.updater.state();
    let sig = (
        format!("{:?}", u.status),
        u.available_version.clone(),
        u.progress,
        u.message.clone(),
    );
    {
        let mut last = state.last_updater_sig.lock().unwrap();
        if last.as_ref() == Some(&sig) {
            return;
        }
        *last = Some(sig);
    }
    let _ = app.emit_to("main", "updater-state", updater_state_json(&u));
}

/// Native in-app update: check the updater endpoint, download with progress
/// reporting and stage/install the update (tauri-plugin-updater). Runs in
/// the background; progress is pushed to the frontend via `updater-state`
/// events. Windows: the NSIS installer exits the app when done. Linux/macOS:
/// call `updater_install` (app restart) once the state reaches `downloaded`.
#[tauri::command(async)]
pub fn updater_download_and_install(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        return json!({ "ok": false, "error": "not supported on mobile" });
    }
    #[cfg(desktop)]
    {
        use tauri_plugin_updater::UpdaterExt;

    let st = Arc::clone(state.inner());
    let emitter = app.clone();
    state.rt.spawn(async move {
        let updater = match emitter.updater() {
            Ok(u) => u,
            Err(e) => {
                st.updater
                    .fail_download(&format!("アップデーターの初期化に失敗: {}", e));
                emit_updater_state(&emitter, &st);
                return;
            }
        };

        if !st.updater.begin_download() {
            return;
        }
        emit_updater_state(&emitter, &st);

        let update = match updater.check().await {
            Ok(Some(u)) => u,
            Ok(None) => {
                st.updater.fail_download(
                    "この環境向けの自動更新パッケージが見つかりません。リリースページから手動で更新してください。",
                );
                emit_updater_state(&emitter, &st);
                return;
            }
            Err(e) => {
                st.updater
                    .fail_download(&format!("更新の確認に失敗: {}", e));
                emit_updater_state(&emitter, &st);
                return;
            }
        };

        let version = update.version.clone();
        let st_progress = Arc::clone(&st);
        let st_before_exit = Arc::clone(&st);
        let emitter_progress = emitter.clone();
        let mut received: u64 = 0;
        let mut last_reported: u8 = 0;
        let result = update
            .download_and_install(
                move |chunk, total| {
                    received += chunk as u64;
                    if let Some(total) = total.filter(|t| *t > 0) {
                        let pct = ((received * 100 / total) as u8).min(99);
                        if pct != last_reported {
                            last_reported = pct;
                            st_progress.updater.download_progress(pct);
                            emit_updater_state(&emitter_progress, &st_progress);
                        }
                    }
                },
                move || {
                    st_before_exit.save_playback_state_now();
                },
            )
            .await;

        match result {
            Ok(()) => {
                st.updater.finish_download(&version);
            }
            Err(e) => {
                st.updater
                    .fail_download(&format!("ダウンロード/インストールに失敗: {}", e));
            }
        }
        emit_updater_state(&emitter, &st);
    });
    json!({ "ok": true })
    }
}

/// Restart the app to run the downloaded update (Linux/macOS). On Windows
/// the installer launched by `updater_download_and_install` already exits
/// the app, so this is a no-op there in practice.
#[tauri::command(async)]
pub fn updater_install(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        return json!({ "ok": false, "error": "not supported on mobile" });
    }
    #[cfg(desktop)]
    {
        use llm_api::updater::UpdateStatus;
        if state.updater.state().status != UpdateStatus::Downloaded {
            return json!({ "ok": false, "error": "ダウンロード済みの更新がありません" });
        }
        state.save_playback_state_now();
        tauri_plugin_single_instance::destroy(&app);
        app.request_restart();
        json!({ "ok": true })
    }
}

#[tauri::command(async)]
pub fn lastfm_status(state: State<'_, Arc<TauriAppState>>) -> Value {
    let (connected, username) = {
        let g = state.inner.lock().unwrap();
        (
            !g.settings.lastfm_session_key.is_empty(),
            g.settings.lastfm_username.clone(),
        )
    };
    let ctrl = state.lastfm.lock().unwrap().status();
    json!({
        "connected": connected,
        "username": username,
        "pendingAuth": ctrl.pending_auth,
        "lastError": ctrl.last_error,
        "lastScrobbled": ctrl.last_scrobbled,
    })
}

/// Polls a Last.fm auth result slot until the spawned task fills it or the
/// deadline passes. The underlying HTTP client times out at 8s, so 10s is ample.
fn wait_lastfm_slot<T: Clone>(
    slot: &std::sync::Arc<std::sync::Mutex<Option<Result<T, String>>>>,
) -> Option<Result<T, String>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(res) = slot.lock().unwrap().clone() {
            return Some(res);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[tauri::command(async)]
pub fn lastfm_auth_start(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    let _ = &app;
    let (api_key, secret) = {
        let g = state.inner.lock().unwrap();
        (
            g.settings.lastfm_api_key.clone(),
            g.settings.lastfm_api_secret.clone(),
        )
    };
    let slot = Arc::new(std::sync::Mutex::new(None));
    state
        .lastfm
        .lock()
        .unwrap()
        .start_auth(&state.rt, api_key, secret, Arc::clone(&slot));
    match wait_lastfm_slot(&slot) {
        Some(Ok(url)) => {
            #[cfg(target_os = "android")]
            {
                use tauri_plugin_opener::OpenerExt;
                let _ = app.opener().open_url(&url, None::<&str>);
            }
            json!({ "ok": true, "pendingAuth": true, "url": url })
        }
        Some(Err(e)) => json!({ "ok": false, "error": e }),
        None => json!({ "ok": false, "error": "認証トークンの取得がタイムアウトしました" }),
    }
}

#[tauri::command(async)]
pub fn lastfm_auth_complete(state: State<'_, Arc<TauriAppState>>) -> Value {
    let (api_key, secret) = {
        let g = state.inner.lock().unwrap();
        (
            g.settings.lastfm_api_key.clone(),
            g.settings.lastfm_api_secret.clone(),
        )
    };
    let slot = Arc::new(std::sync::Mutex::new(None));
    state
        .lastfm
        .lock()
        .unwrap()
        .complete_auth(&state.rt, api_key, secret, Arc::clone(&slot));
    match wait_lastfm_slot(&slot) {
        Some(Ok((session_key, username))) => {
            {
                let mut g = state.inner.lock().unwrap();
                g.settings.lastfm_session_key = session_key;
                g.settings.lastfm_username = username.clone();
                g.settings.lastfm_enabled = true;
            }
            save_settings_and_apply(&state);
            json!({ "ok": true, "username": username })
        }
        Some(Err(e)) => json!({ "ok": false, "error": e }),
        None => json!({ "ok": false, "error": "セッション取得がタイムアウトしました" }),
    }
}

#[tauri::command(async)]
pub fn lastfm_disconnect(state: State<'_, Arc<TauriAppState>>) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        g.settings.lastfm_session_key.clear();
        g.settings.lastfm_username.clear();
        g.settings.lastfm_enabled = false;
    }
    state.lastfm.lock().unwrap().disconnect();
    save_settings_and_apply(&state);
    json!({ "ok": true })
}

// ---------------- 3-Tier Hybrid Auth Commands ----------------

#[tauri::command(async)]
pub fn discord_status(state: State<'_, Arc<TauriAppState>>) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = state;
        return json!({ "connected": false, "status": "モバイル版では未対応" });
    }
    #[cfg(desktop)]
    {
        let status = state.discord_status.lock().unwrap().clone();
        json!({ "status": status })
    }
}

#[tauri::command]
pub async fn auth_get_status(
    state: State<'_, Arc<TauriAppState>>,
) -> Result<AuthStatusResponse, String> {
    state.wait_for_auth_ready().await;
    Ok(state.auth_status())
}

#[tauri::command(async)]
pub fn auth_import_browser(state: State<'_, Arc<TauriAppState>>, browser: String) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (state, browser);
        return json!({ "ok": false, "error": "モバイル版では未対応です" });
    }
    #[cfg(desktop)]
    {
        let tmp = state.auth_store.ytdlp_runtime_cookie_path();
        match import_cookies_from_browser(&browser, &tmp) {
            Ok(jar) => match apply_auth_jar(&state, jar, AuthProvider::BrowserImport, Some(browser)) {
                Ok(status) => json!({ "ok": true, "status": status }),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            Err(e) => json!({ "ok": false, "error": e }),
        }
    }
}

#[tauri::command(async)]
pub fn auth_import_file(state: State<'_, Arc<TauriAppState>>, path: String) -> Value {
    #[cfg(not(desktop))]
    {
        let _ = (state, path);
        return json!({ "ok": false, "error": "モバイル版では未対応です" });
    }
    #[cfg(desktop)]
    {
        let p = PathBuf::from(path.trim());
        match CookieJar::load_from_file(&p) {
            Ok(jar) => match apply_auth_jar(&state, jar, AuthProvider::CookiesFile, None) {
                Ok(status) => json!({ "ok": true, "status": status }),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            Err(e) => json!({ "ok": false, "error": e }),
        }
    }
}

#[tauri::command(async)]
pub fn auth_import_header(state: State<'_, Arc<TauriAppState>>, header: String) -> Value {
    let jar = CookieJar::parse_header(&header);
    match apply_auth_jar(&state, jar, AuthProvider::HeaderPaste, None) {
        Ok(status) => json!({ "ok": true, "status": status }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// Opens the YouTube Music login window. This MUST stay an `async` command:
/// on Windows, creating a webview from a synchronous command deadlocks the
/// main thread (WebView2 needs the message loop during initialization), which
/// shows up as a white window and a frozen app.
#[tauri::command(async)]
pub fn auth_open_login_window(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    #[cfg(target_os = "android")]
    {
        let _ = (app, state);
        return match crate::android_media::open_android_login_window() {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
    }
    #[cfg(all(not(desktop), not(target_os = "android")))]
    {
        let _ = (app, state);
        return json!({ "ok": false, "error": "ログインウィンドウはモバイルで未対応です" });
    }
    #[cfg(desktop)]
    {
        let spawned = match app.get_webview_window("ytm-login") {
            Some(existing) => {
                let _ = existing.show();
                let _ = existing.set_focus();
                true
            }
            None => {
                let profile_dir = TauriAppState::webview_profile_dir();
                if state.inner.lock().unwrap().auth_ytm.is_none() {
                    // Left over from an account that was logged out.
                    let _ = std::fs::remove_dir_all(&profile_dir);
                }
                let _ = std::fs::create_dir_all(&profile_dir);
                let url: url::Url = match "https://music.youtube.com/".parse() {
                    Ok(u) => u,
                    Err(e) => return json!({ "ok": false, "error": format!("URL エラー: {}", e) }),
                };
                match WebviewWindowBuilder::new(&app, "ytm-login", WebviewUrl::External(url))
                    .title("YouTube Music ログイン")
                    .inner_size(520.0, 720.0)
                    .data_directory(profile_dir)
                    .build()
                {
                    Ok(_) => true,
                    Err(e) => {
                        return json!({ "ok": false, "error": format!("ログインウィンドウ作成失敗: {}", e) })
                    }
                }
            }
        };
        if spawned {
            spawn_login_watcher(app, Arc::clone(state.inner()));
        }
        json!({ "ok": true })
    }
}

/// Extracts login cookies from the login window. Threading requirements
/// differ per webview backend, so the command stays `async` and dispatches
/// per platform:
/// - Linux (WebKitGTK): wry pumps `gtk::main_iteration()` from the calling
///   thread, so the read must run on the MAIN thread.
/// - Windows (WebView2) / macOS: the read waits for an async cookie-manager
///   callback that needs the message loop, so it must NOT block the main
///   thread (running it there deadlocks). The async worker is correct.
#[tauri::command(async)]
pub fn auth_sync_login_window(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    let state_arc = Arc::clone(state.inner());
    #[cfg(target_os = "android")]
    {
        return match crate::android_media::read_android_login_cookies() {
            Ok(header) => {
                let jar = CookieJar::parse_header(&header);
                let diag = jar.diagnostic();
                if !jar.is_authenticated() {
                    return json!({
                        "ok": false,
                        "error": format!(
                            "ログイン Cookie (SAPISID) が未検出です (検出: {}件)",
                            diag.total_youtube_cookies
                        ),
                        "diagnostic": diag
                    });
                }
                match apply_auth_jar(
                    &state_arc,
                    jar,
                    AuthProvider::WebViewLogin,
                    Some("AndroidWebView".to_string()),
                ) {
                    Ok(status) => {
                        let _ = app.emit_to("main", "auth-ready", true);
                        json!({ "ok": true, "status": status })
                    }
                    Err(e) => json!({ "ok": false, "error": e, "diagnostic": diag }),
                }
            }
            Err(e) => json!({ "ok": false, "error": e }),
        };
    }
    #[cfg(not(target_os = "android"))]
    match sync_login_window_cookies(&app, &state_arc) {
        Ok(status) => {
            let _ = app.emit_to("main", "auth-ready", true);
            json!({ "ok": true, "status": status })
        }
        Err((e, diag)) => json!({ "ok": false, "error": e, "diagnostic": diag }),
    }
}

/// Reads cookies from the `ytm-login` webview window. On Linux (WebKitGTK),
/// wry pumps `gtk::main_iteration()` from the calling thread, so ONLY the
/// cookie read is dispatched to the main thread; network verification stays
/// on the caller's background thread so the UI never freezes.
fn read_login_cookies_cross_thread(app: &AppHandle) -> Result<CookieJar, (String, Value)> {
    #[cfg(target_os = "linux")]
    {
        let app2 = app.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatched = app.run_on_main_thread(move || {
            let res = match app2.get_webview_window("ytm-login") {
                Some(win) => Ok(collect_login_cookies(&win)),
                None => Err((
                    "ログインウィンドウが開いていません".to_string(),
                    Value::Null,
                )),
            };
            let _ = tx.send(res);
        });
        match dispatched {
            Ok(()) => rx
                .recv_timeout(std::time::Duration::from_secs(15))
                .unwrap_or_else(|e| {
                    Err((format!("Cookie 読み取りタイムアウト: {}", e), Value::Null))
                }),
            Err(e) => Err((
                format!("メインスレッドへのディスパッチ失敗: {}", e),
                Value::Null,
            )),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        match app.get_webview_window("ytm-login") {
            Some(win) => Ok(collect_login_cookies(&win)),
            None => Err((
                "ログインウィンドウが開いていません".to_string(),
                Value::Null,
            )),
        }
    }
}

fn sync_login_window_cookies(
    app: &AppHandle,
    state: &TauriAppState,
) -> Result<AuthStatusResponse, (String, Value)> {
    let _apply_guard = state.login_apply_lock.lock().unwrap();
    collect_and_apply_login_cookies(app, state)
}

/// Reads the login window's cookies: the per-URI lookup first, then (for
/// WebView2 quirks) the whole store filtered to YouTube/Google domains.
fn collect_login_cookies(win: &tauri::WebviewWindow) -> CookieJar {
    let mut cookies = Vec::new();
    let mut seen: std::collections::HashSet<(String, String, String)> =
        std::collections::HashSet::new();
    let push_cookie =
        |c: tauri::webview::cookie::Cookie<'static>,
         cookies: &mut Vec<NetscapeCookie>,
         seen: &mut std::collections::HashSet<(String, String, String)>| {
            let key = (
                c.name().to_string(),
                c.domain().unwrap_or_default().to_string(),
                c.path().unwrap_or_default().to_string(),
            );
            if !seen.insert(key) {
                return;
            }
            let expires = c
                .expires()
                .and_then(|exp| match exp {
                    tauri::webview::cookie::Expiration::DateTime(dt) => {
                        u64::try_from(dt.unix_timestamp()).ok()
                    }
                    tauri::webview::cookie::Expiration::Session => Some(0),
                })
                .unwrap_or(0);
            cookies.push(NetscapeCookie {
                domain: c.domain().unwrap_or(".youtube.com").to_string(),
                http_only: c.http_only().unwrap_or(false),
                path: c.path().unwrap_or("/").to_string(),
                secure: c.secure().unwrap_or(false),
                expires,
                name: c.name().to_string(),
                value: c.value().to_string(),
            });
        };
    for target in ["https://music.youtube.com/", "https://www.youtube.com/"] {
        if let Ok(url) = target.parse::<url::Url>() {
            if let Ok(list) = win.cookies_for_url(url) {
                for c in list {
                    push_cookie(c, &mut cookies, &mut seen);
                }
            }
        }
    }
    let has_sapisid = |cookies: &[NetscapeCookie]| {
        cookies.iter().any(|c| {
            c.name == "SAPISID" || c.name == "__Secure-1PAPISID" || c.name == "__Secure-3PAPISID"
        })
    };
    if !has_sapisid(&cookies) {
        if let Ok(list) = win.cookies() {
            for c in list {
                let domain = c
                    .domain()
                    .unwrap_or_default()
                    .trim_start_matches('.')
                    .to_ascii_lowercase();
                if domain == "youtube.com" || domain.ends_with(".youtube.com") {
                    push_cookie(c, &mut cookies, &mut seen);
                }
            }
        }
    }
    CookieJar { cookies }
}

/// Applies the login window's cookies when they carry a YouTube login.
/// Errors carry a cookie-name diagnostic so a failing platform can be
/// diagnosed from the message alone.
fn collect_and_apply_login_cookies(
    app: &AppHandle,
    state: &TauriAppState,
) -> Result<AuthStatusResponse, (String, Value)> {
    let jar = read_login_cookies_cross_thread(app)?;
    let diag = jar.diagnostic();
    if !jar.is_authenticated() {
        let mut names: Vec<String> = jar.cookies.iter().map(|c| c.name.clone()).collect();
        names.sort();
        names.dedup();
        names.truncate(10);
        return Err((
            format!(
                "ログイン Cookie (SAPISID) が未検出です (検出: {}件, HttpOnly: {}件, cookies: [{}])",
                diag.total_youtube_cookies,
                diag.http_only_count,
                names.join(", ")
            ),
            json!(diag),
        ));
    }
    match apply_auth_jar(
        state,
        jar,
        AuthProvider::WebViewLogin,
        Some("WebViewLogin".to_string()),
    ) {
        Ok(status) => {
            if let Some(win) = app.get_webview_window("ytm-login") {
                let _ = win.close();
            }
            Ok(status)
        }
        Err(e) => Err((e, json!(diag))),
    }
}

/// Polls the login window every 2 s (up to 10 min) until YouTube login
/// cookies appear — i.e. the user finished signing in — then applies them
/// and closes the window automatically. Uses a generation counter so a fast
/// close/reopen always gets a fresh watcher, and only reads cookies on the
/// main thread (Linux) so network verification never blocks the UI.
fn spawn_login_watcher(app: AppHandle, state: Arc<TauriAppState>) {
    use std::sync::atomic::Ordering;
    let gen = state.login_watcher_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        for _ in 0..300 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if state.login_watcher_gen.load(Ordering::SeqCst) != gen {
                break; // superseded by a newer login window
            }
            if app.get_webview_window("ytm-login").is_none() {
                break; // user closed the window
            }
            let Ok(jar) = read_login_cookies_cross_thread(&app) else {
                continue;
            };
            if !jar.is_authenticated() {
                continue;
            }
            if state.login_watcher_gen.load(Ordering::SeqCst) != gen
                || app.get_webview_window("ytm-login").is_none()
            {
                break;
            }
            let _apply_guard = state.login_apply_lock.lock().unwrap();
            if app.get_webview_window("ytm-login").is_none() {
                break;
            }
            match apply_auth_jar(
                &state,
                jar,
                AuthProvider::WebViewLogin,
                Some("WebViewLogin".to_string()),
            ) {
                Ok(_) => {
                    if let Some(w) = app.get_webview_window("ytm-login") {
                        let _ = w.close();
                    }
                    let _ = app.emit_to("main", "auth-ready", true);
                }
                Err(e) => {
                    eprintln!("[auth] login watcher apply failed: {}", e);
                }
            }
            break;
        }
    });
}

#[tauri::command(async)]
pub fn auth_logout(
    #[cfg_attr(mobile, allow(unused_variables))] app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
) -> AuthStatusResponse {
    #[cfg(desktop)]
    {
        // The login window would sign in again by itself.
        state.login_watcher_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(login) = app.get_webview_window("ytm-login") {
            let _ = login.clear_all_browsing_data();
            let _ = login.close();
        }
    }
    let _apply_guard = state
        .login_apply_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = state.auth_store.clear();
    state.resolver.set_cookie_path(None);
    {
        let mut g = state.inner.lock().unwrap();
        g.auth_jar = None;
        g.auth_ytm = None;
        g.auth_meta = None;
        g.liked_ids.clear();
        g.like_edits += 1;
    }
    if let Some(ref cache) = state.home_cache_store {
        cache.clear();
    }
    if let Some(ref db) = state.sqlite_store {
        let _ = db.clear_liked();
    }
    #[cfg(desktop)]
    // Otherwise the login window would still be signed in, whoever opens it next.
    std::thread::spawn(|| {
        let dir = TauriAppState::webview_profile_dir();
        for _ in 0..10 {
            if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
                return;
            }
            // Its files are in use for a moment after the window closed.
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
    #[cfg(target_os = "android")]
    crate::android_media::clear_android_login_cookies();
    state.auth_status()
}
