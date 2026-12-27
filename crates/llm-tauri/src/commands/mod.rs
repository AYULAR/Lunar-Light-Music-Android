#![allow(unused_imports)]

mod browse;
mod integrations;
mod player;
mod settings;
mod window;

pub use browse::*;
pub use integrations::*;
pub use player::*;
pub use settings::*;
pub use window::*;

use std::sync::Arc;

use llm_core::{
    effective_key_bindings, AudioCodecPreference, ThemeMode, VizColorMode, VizStyle,
    KEY_ACTION_DEFS,
};
use llm_storage::AuthProvider;
use llm_ytm::cookies::{AuthenticatedYtmClient, CookieJar};
use serde_json::{json, Value};

use crate::state::{AuthStatusResponse, TauriAppState};

pub(super) fn save_settings_and_apply(state: &TauriAppState) {
    static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    {
        let g = state.inner.lock().unwrap();
        let s = &g.settings;
        state.engine.set_volume(s.volume);
        state.engine.apply_dsp_settings(s.dsp_settings());
        state.engine.set_fade_in(s.fade_in_sec);
        state.engine.set_preferred_codec(s.preferred_codec);
        state.engine.set_mobile_data_saver(s.mobile_data_saver);
    }
    if let Some(ref store) = state.settings_store {
        let _save_guard = SAVE_LOCK.lock().unwrap();
        let latest = {
            let g = state.inner.lock().unwrap();
            g.settings.clone()
        };
        if let Err(e) = store.save(&latest, &state.auth_store) {
            eprintln!("Failed to save settings: {}", e);
        }
    }
}

pub(super) fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

pub(super) fn settings_to_js(s: &llm_core::AppSettings) -> Value {
    let theme = match s.theme {
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
        ThemeMode::System => "system",
    };
    let preferred_codec = match s.preferred_codec {
        AudioCodecPreference::Auto => "auto",
        AudioCodecPreference::Opus => "opus",
        AudioCodecPreference::Aac => "aac",
    };
    let viz_style = if s.viz_style == VizStyle::Wave {
        "wave"
    } else {
        "bars"
    };
    let viz_color_mode = match s.viz_color_mode {
        VizColorMode::Accent => "accent",
        VizColorMode::Gaming => "gaming",
        VizColorMode::Custom => "custom",
    };
    let viz_custom_color = format!(
        "#{:02x}{:02x}{:02x}",
        s.viz_custom_color[0], s.viz_custom_color[1], s.viz_custom_color[2]
    );
    let mut kb = serde_json::Map::new();
    for def in KEY_ACTION_DEFS {
        kb.insert(
            def.id.to_string(),
            json!(effective_key_bindings(&s.key_bindings, def.id)),
        );
    }
    let mut map = serde_json::Map::new();
    map.insert("theme".into(), json!(theme));
    map.insert("preferredCodec".into(), json!(preferred_codec));
    map.insert("mobileDataSaver".into(), json!(s.mobile_data_saver));
    map.insert("startView".into(), json!(s.start_view));
    map.insert("showSplash".into(), json!(s.show_splash));
    map.insert("toastEnabled".into(), json!(s.toast_enabled));
    map.insert("reduceMotion".into(), json!(s.reduce_motion));
    map.insert("blurStrength".into(), json!(s.blur_strength.min(200)));
    map.insert("blurOpacity".into(), json!(s.blur_opacity.min(100)));
    map.insert("highRefreshRate".into(), json!(s.high_refresh_rate));
    map.insert("lowPowerMode".into(), json!(s.lightweight_mode));
    map.insert("volume".into(), json!((s.volume * 100.0).round()));
    map.insert("eqEnabled".into(), json!(s.eq_enabled));
    map.insert("eqGains".into(), json!(s.eq_gains_db));
    map.insert("preampDb".into(), json!(s.preamp_db));
    map.insert("limiter".into(), json!(s.limiter_enabled));
    map.insert("loudnessNormalize".into(), json!(s.loudness_normalize));
    map.insert("skipSilence".into(), json!(s.skip_silence));
    map.insert("fadeInSec".into(), json!(s.fade_in_sec));
    map.insert("playbackRate".into(), json!(s.playback_speed));
    map.insert("pitchSemitones".into(), json!(s.pitch_semitones));
    map.insert(
        "pitchPreserveFormant".into(),
        json!(s.pitch_preserve_formant),
    );
    map.insert("crossfadeSec".into(), json!(s.crossfade_secs));
    map.insert("visualizer".into(), json!(s.visualizer_enabled));
    map.insert("vizPreset".into(), json!(s.viz_preset));
    map.insert("vizColorMode".into(), json!(viz_color_mode));
    map.insert("vizCustomColor".into(), json!(viz_custom_color));
    map.insert("vizStyle".into(), json!(viz_style));
    map.insert("vizMode".into(), json!(viz_style));
    map.insert("vizIntensity".into(), json!(s.viz_intensity));
    map.insert("vizSensitivity".into(), json!(s.viz_sensitivity));
    map.insert("vizResponse".into(), json!(s.viz_response));
    map.insert("vizContrast".into(), json!(s.viz_contrast));
    map.insert("vizCeiling".into(), json!(s.viz_ceiling));
    map.insert("vizBarHeight".into(), json!(s.viz_bar_height));
    map.insert("vizBarWidth".into(), json!(s.viz_bar_width));
    map.insert("vizBarCount".into(), json!(s.viz_bar_count));
    map.insert("vizFps".into(), json!(s.viz_fps.clamp(10, 30)));
    map.insert("audioCacheMaxMb".into(), json!(s.audio_cache_max_mb));
    map.insert(
        "notifyOnTrackChange".into(),
        json!(s.notify_on_track_change),
    );
    map.insert("notifyNextUp".into(), json!(s.notify_next_up));
    map.insert("mediaKeys".into(), json!(s.media_keys));
    map.insert("showUnofficialNote".into(), json!(s.show_unofficial_note));
    map.insert("showAmbientClock".into(), json!(s.show_ambient_clock));
    map.insert("showMoonPhase".into(), json!(s.show_moon_phase));
    map.insert("expandPlayerActions".into(), json!(s.expand_player_actions));
    map.insert("windowOpacity".into(), json!(s.window_opacity));
    map.insert("showTrayIcon".into(), json!(s.show_tray_icon));
    map.insert("closeToTray".into(), json!(s.close_to_tray));
    map.insert("audioOutputDevice".into(), json!(s.audio_output_device));
    map.insert("miniAlwaysOnTop".into(), json!(s.mini_always_on_top));
    map.insert(
        "sidebarPlaylistsCollapsed".into(),
        json!(s.sidebar_playlists_collapsed),
    );
    map.insert("apiEnabled".into(), json!(s.api_enabled));
    map.insert("apiPort".into(), json!(s.api_port));
    map.insert("apiToken".into(), json!(s.api_token));
    map.insert("lyricsAutoScroll".into(), json!(s.lyrics_auto_scroll));
    map.insert("lyricsFontSize".into(), json!(s.lyrics_font_size));
    map.insert("accentColor".into(), json!(s.accent_color));
    map.insert("recordYtmHistory".into(), json!(s.ytm_history_sync));
    map.insert("ytmHistorySync".into(), json!(s.ytm_history_sync));
    map.insert("resumePlayback".into(), json!(s.resume_playback));
    map.insert("recordSearchHistory".into(), json!(s.record_search_history));
    map.insert("showRecentPlays".into(), json!(s.show_recent_plays));
    map.insert("discordPresence".into(), json!(s.discord_presence));
    map.insert("discordRpc".into(), json!(s.discord_presence));
    map.insert("discordClientId".into(), json!(s.discord_client_id));
    map.insert(
        "discordStatusDisplay".into(),
        json!(s.discord_status_display),
    );
    map.insert(
        "discordHideWhenPaused".into(),
        json!(s.discord_hide_when_paused),
    );
    map.insert("discordShowButtons".into(), json!(s.discord_show_buttons));
    map.insert("sponsorBlockEnabled".into(), json!(s.sponsor_block_enabled));
    map.insert("sponsorBlock".into(), json!(s.sponsor_block_enabled));
    map.insert(
        "sponsorBlockCategories".into(),
        json!(s.sponsor_block_categories),
    );
    map.insert("lastfmEnabled".into(), json!(s.lastfm_enabled));
    map.insert("lastfmApiKey".into(), json!(s.lastfm_api_key));
    map.insert("lastfmApiSecret".into(), json!(s.lastfm_api_secret));
    map.insert("lastfmUsername".into(), json!(s.lastfm_username));
    map.insert(
        "lastfmSessionKey".into(),
        json!(if s.lastfm_session_key.is_empty() {
            ""
        } else {
            "connected"
        }),
    );
    map.insert("downloadDir".into(), json!(s.download_dir));
    map.insert("autoCheckUpdates".into(), json!(s.auto_check_updates));
    map.insert("keyBindings".into(), json!(kb));
    Value::Object(map)
}

pub(crate) fn apply_auth_jar(
    state: &TauriAppState,
    jar: CookieJar,
    provider: AuthProvider,
    browser: Option<String>,
) -> Result<AuthStatusResponse, String> {
    if !jar.is_authenticated() {
        return Err("必須 Cookie (SAPISID) が見つかりませんでした".to_string());
    }
    let client = AuthenticatedYtmClient::new(jar.clone());
    let account = state
        .rt
        .block_on(async { client.verify_account().await })
        .ok();
    let account_name = account
        .as_ref()
        .filter(|a| a.signed_in)
        .and_then(|a| a.account_name.clone());

    let netscape = jar.to_netscape();
    let backend = state.auth_store.save_netscape_cookies(
        &netscape,
        provider,
        browser.clone(),
        account_name.clone(),
    )?;
    let meta = state.auth_store.load_meta();
    let cookie_file = state
        .auth_store
        .materialize_temp_cookie_file()
        .ok()
        .flatten();
    state.resolver.set_cookie_path(cookie_file);

    {
        let mut g = state.inner.lock().unwrap();
        g.auth_jar = Some(jar);
        g.auth_ytm = Some(client);
        g.auth_meta = meta;
    }
    if let Some(ref cache) = state.home_cache_store {
        cache.clear();
    }

    Ok(AuthStatusResponse {
        authenticated: true,
        account_name,
        provider: Some(provider),
        browser,
        backend: Some(backend),
        diagnostic: state
            .inner
            .lock()
            .unwrap()
            .auth_jar
            .as_ref()
            .map(|j| j.diagnostic()),
    })
}
