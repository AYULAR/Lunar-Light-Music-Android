use std::collections::BTreeMap;
#[cfg(not(target_os = "android"))]
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use llm_core::{AppSettings, Track};
use md5::{Digest, Md5};
use serde_json::Value;
use tokio::runtime::Handle;

const LASTFM_API_URL: &str = "https://ws.audioscrobbler.com/2.0/";

/// `(session_key, username)` result slot for [`LastfmController::complete_auth`].
type SessionAuthDoneSlot = Arc<Mutex<Option<Result<(String, String), String>>>>;

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Computes Last.fm API MD5 signature (`api_sig`) from sorted parameters + secret.
pub fn sign_lastfm_params(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut base = String::new();
    for (k, v) in params {
        if k == "format" || k == "callback" {
            continue;
        }
        base.push_str(k);
        base.push_str(v);
    }
    base.push_str(secret);
    let mut hasher = Md5::new();
    hasher.update(base.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Strips YouTube Music auto-generated `" - Topic"` suffix from artist names.
pub fn clean_artist_for_scrobble(artist: &str) -> String {
    let trimmed = artist.trim();
    if let Some(idx) = trimmed.to_ascii_lowercase().rfind("- topic") {
        let suffix = trimmed[idx..].trim();
        if suffix.eq_ignore_ascii_case("- topic") {
            return trimmed[..idx].trim_end().to_string();
        }
    }
    trimmed.to_string()
}

/// Last.fm scrobble threshold: track >= 30s and played >= min(240s, duration / 2).
pub fn scrobble_threshold_sec(duration: f64) -> f64 {
    if !duration.is_finite() || duration < 30.0 {
        return f64::INFINITY;
    }
    (duration / 2.0).min(240.0)
}

#[derive(Debug, Clone, Default)]
pub struct LastfmStatus {
    pub pending_auth: bool,
    pub last_scrobbled: Option<String>,
    pub last_error: Option<String>,
}

struct ActiveScrobble {
    video_id: String,
    title: String,
    artist: String,
    album: String,
    duration: f64,
    start_timestamp: u64,
    last_pos_secs: f64,
    last_tick: Option<Instant>,
    played_secs: f64,
    now_playing_sent: bool,
    scrobbled: bool,
}

pub struct LastfmController {
    http: reqwest::Client,
    pending_token: Arc<Mutex<Option<String>>>,
    status: Arc<Mutex<LastfmStatus>>,
    active: Option<ActiveScrobble>,
}

impl Default for LastfmController {
    fn default() -> Self {
        Self::new()
    }
}

impl LastfmController {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(8))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            pending_token: Arc::new(Mutex::new(None)),
            status: Arc::new(Mutex::new(LastfmStatus::default())),
            active: None,
        }
    }

    pub fn status(&self) -> LastfmStatus {
        self.status.lock().unwrap().clone()
    }

    async fn call_api(
        http: &reqwest::Client,
        api_key: &str,
        secret: &str,
        mut params: BTreeMap<String, String>,
        post: bool,
    ) -> Result<Value, String> {
        params.insert("api_key".to_string(), api_key.to_string());
        let sig = sign_lastfm_params(&params, secret);
        params.insert("api_sig".to_string(), sig);
        params.insert("format".to_string(), "json".to_string());

        let body_form: String = params
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
            .collect::<Vec<_>>()
            .join("&");

        let resp = if post {
            http.post(LASTFM_API_URL)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded; charset=utf-8",
                )
                .body(body_form)
                .send()
                .await
                .map_err(|e| format!("Last.fm request failed: {}", e))?
        } else {
            http.get(format!("{}?{}", LASTFM_API_URL, body_form))
                .send()
                .await
                .map_err(|e| format!("Last.fm request failed: {}", e))?
        };
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Last.fm read failed: {}", e))?;
        let json: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                if !status.is_success() {
                    return Err(format!("Last.fm HTTP {}", status));
                }
                return Err(format!("Last.fm invalid JSON: {}", e));
            }
        };
        if let Some(err_code) = json.get("error").and_then(|v| v.as_i64()) {
            let msg = json
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Last.fm API error");
            return Err(format!("{} ({})", msg, err_code));
        }
        if !status.is_success() {
            return Err(format!("Last.fm HTTP {}", status));
        }
        Ok(json)
    }

    /// Starts Last.fm desktop auth, opens browser, and stores pending token.
    pub fn start_auth(
        &self,
        rt: &Handle,
        api_key: String,
        secret: String,
        on_done: Arc<Mutex<Option<Result<String, String>>>>,
    ) {
        let key = api_key.trim().to_string();
        let sec = secret.trim().to_string();
        if key.is_empty() || sec.is_empty() {
            *on_done.lock().unwrap() = Some(Err(
                "Last.fm API Key と Shared Secret を先に入力してください".to_string(),
            ));
            return;
        }
        let http = self.http.clone();
        let pending_ref = Arc::clone(&self.pending_token);
        let status_ref = Arc::clone(&self.status);
        rt.spawn(async move {
            let mut params = BTreeMap::new();
            params.insert("method".to_string(), "auth.getToken".to_string());
            match Self::call_api(&http, &key, &sec, params, false).await {
                Ok(json) => {
                    let token = json
                        .get("token")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if token.is_empty() {
                        *on_done.lock().unwrap() =
                            Some(Err("認証トークンを取得できませんでした".to_string()));
                        return;
                    }
                    *pending_ref.lock().unwrap() = Some(token.clone());
                    {
                        let mut st = status_ref.lock().unwrap();
                        st.pending_auth = true;
                        st.last_error = None;
                    }
                    let url = format!(
                        "https://www.last.fm/api/auth/?api_key={}&token={}",
                        key, token
                    );
                    #[cfg(target_os = "linux")]
                    let _ = Command::new("xdg-open").arg(&url).spawn();
                    #[cfg(target_os = "macos")]
                    let _ = Command::new("open").arg(&url).spawn();
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        let _ = Command::new("cmd")
                            .args(["/C", "start", "", &url])
                            .creation_flags(0x0800_0000)
                            .spawn();
                    }
                    *on_done.lock().unwrap() = Some(Ok(url));
                }
                Err(err) => {
                    status_ref.lock().unwrap().last_error = Some(err.clone());
                    *on_done.lock().unwrap() = Some(Err(err));
                }
            }
        });
    }

    /// Completes Last.fm auth and returns `(session_key, username)` via `on_done`.
    pub fn complete_auth(
        &self,
        rt: &Handle,
        api_key: String,
        secret: String,
        on_done: SessionAuthDoneSlot,
    ) {
        let Some(token) = self.pending_token.lock().unwrap().clone() else {
            *on_done.lock().unwrap() = Some(Err(
                "先に「認証を開始」を押してブラウザで承認してください".to_string(),
            ));
            return;
        };
        let key = api_key.trim().to_string();
        let sec = secret.trim().to_string();
        let http = self.http.clone();
        let pending_ref = Arc::clone(&self.pending_token);
        let status_ref = Arc::clone(&self.status);
        rt.spawn(async move {
            let mut params = BTreeMap::new();
            params.insert("method".to_string(), "auth.getSession".to_string());
            params.insert("token".to_string(), token);
            match Self::call_api(&http, &key, &sec, params, false).await {
                Ok(json) => {
                    let session_key = json
                        .pointer("/session/key")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let username = json
                        .pointer("/session/name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if session_key.is_empty() {
                        let msg = "セッションを取得できませんでした（ブラウザで承認済みか確認してください）".to_string();
                        status_ref.lock().unwrap().last_error = Some(msg.clone());
                        *on_done.lock().unwrap() = Some(Err(msg));
                        return;
                    }
                    *pending_ref.lock().unwrap() = None;
                    {
                        let mut st = status_ref.lock().unwrap();
                        st.pending_auth = false;
                        st.last_error = None;
                    }
                    *on_done.lock().unwrap() = Some(Ok((session_key, username)));
                }
                Err(err) => {
                    status_ref.lock().unwrap().last_error = Some(err.clone());
                    *on_done.lock().unwrap() = Some(Err(err));
                }
            }
        });
    }

    pub fn disconnect(&mut self) {
        *self.pending_token.lock().unwrap() = None;
        let mut st = self.status.lock().unwrap();
        st.pending_auth = false;
        st.last_error = None;
        self.active = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_tick(
        &mut self,
        rt: &Handle,
        settings: &AppSettings,
        track: Option<&Track>,
        is_playing: bool,
        position_secs: f64,
        duration_secs: f64,
    ) {
        if !settings.lastfm_enabled
            || settings.lastfm_api_key.trim().is_empty()
            || settings.lastfm_api_secret.trim().is_empty()
            || settings.lastfm_session_key.trim().is_empty()
        {
            self.active = None;
            return;
        }
        let Some(t) = track else {
            self.active = None;
            return;
        };
        let artist = clean_artist_for_scrobble(&t.artists_display());
        if t.id.is_empty() || t.title.trim().is_empty() || artist.is_empty() {
            return;
        }

        let now = Instant::now();
        let replay_restart = self.active.as_ref().is_some_and(|a| {
            a.video_id == t.id
                && is_playing
                && duration_secs > 10.0
                && a.last_pos_secs > (duration_secs - 5.0)
                && position_secs < 3.0
        });
        if replay_restart
            || self
                .active
                .as_ref()
                .map(|a| a.video_id != t.id)
                .unwrap_or(true)
        {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            self.active = Some(ActiveScrobble {
                video_id: t.id.clone(),
                title: t.title.trim().to_string(),
                artist,
                album: t.album.as_deref().unwrap_or("").trim().to_string(),
                duration: duration_secs.max(t.duration_secs.unwrap_or(0) as f64),
                start_timestamp: ts,
                last_pos_secs: position_secs,
                last_tick: if is_playing { Some(now) } else { None },
                played_secs: 0.0,
                now_playing_sent: false,
                scrobbled: false,
            });
            return;
        }

        let Some(ref mut act) = self.active else {
            return;
        };
        act.last_pos_secs = position_secs;
        if duration_secs > 0.0 {
            act.duration = duration_secs;
        }
        if !is_playing {
            act.last_tick = None;
            return;
        }
        if let Some(prev) = act.last_tick {
            let dt = now.duration_since(prev).as_secs_f64();
            if dt > 0.0 && dt <= 5.0 {
                act.played_secs += dt;
            }
        }
        act.last_tick = Some(now);

        let key = settings.lastfm_api_key.trim().to_string();
        let sec = settings.lastfm_api_secret.trim().to_string();
        let sk = settings.lastfm_session_key.trim().to_string();

        if !act.now_playing_sent && act.played_secs >= 3.0 {
            act.now_playing_sent = true;
            let mut params = BTreeMap::new();
            params.insert("method".to_string(), "track.updateNowPlaying".to_string());
            params.insert("sk".to_string(), sk.clone());
            params.insert("artist".to_string(), act.artist.clone());
            params.insert("track".to_string(), act.title.clone());
            if !act.album.is_empty() {
                params.insert("album".to_string(), act.album.clone());
            }
            if act.duration >= 1.0 {
                params.insert(
                    "duration".to_string(),
                    (act.duration.round() as u64).to_string(),
                );
            }
            let http = self.http.clone();
            let key_c = key.clone();
            let sec_c = sec.clone();
            let status_ref = Arc::clone(&self.status);
            rt.spawn(async move {
                match Self::call_api(&http, &key_c, &sec_c, params, true).await {
                    Ok(_) => status_ref.lock().unwrap().last_error = None,
                    Err(e) => status_ref.lock().unwrap().last_error = Some(e),
                }
            });
        }

        let threshold = scrobble_threshold_sec(act.duration);
        if !act.scrobbled && act.duration >= 30.0 && act.played_secs >= threshold {
            act.scrobbled = true;
            let mut params = BTreeMap::new();
            params.insert("method".to_string(), "track.scrobble".to_string());
            params.insert("sk".to_string(), sk);
            params.insert("artist".to_string(), act.artist.clone());
            params.insert("track".to_string(), act.title.clone());
            params.insert("timestamp".to_string(), act.start_timestamp.to_string());
            if !act.album.is_empty() {
                params.insert("album".to_string(), act.album.clone());
            }
            if act.duration >= 1.0 {
                params.insert(
                    "duration".to_string(),
                    (act.duration.round() as u64).to_string(),
                );
            }
            let summary = format!("{} — {}", act.title, act.artist);
            let http = self.http.clone();
            let status_ref = Arc::clone(&self.status);
            rt.spawn(async move {
                match Self::call_api(&http, &key, &sec, params, true).await {
                    Ok(_) => {
                        let mut st = status_ref.lock().unwrap();
                        st.last_error = None;
                        st.last_scrobbled = Some(summary);
                    }
                    Err(e) => status_ref.lock().unwrap().last_error = Some(e),
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lastfm_signing_and_helpers() {
        let mut params = BTreeMap::new();
        params.insert("method".to_string(), "auth.getToken".to_string());
        params.insert("api_key".to_string(), "mykey".to_string());
        params.insert("format".to_string(), "json".to_string());
        let sig = sign_lastfm_params(&params, "mysecret");
        let expected = format!(
            "{:x}",
            Md5::digest(b"api_keymykeymethodauth.getTokenmysecret")
        );
        assert_eq!(sig, expected);

        assert_eq!(clean_artist_for_scrobble("YOASOBI - Topic"), "YOASOBI");
        assert_eq!(clean_artist_for_scrobble("Ado"), "Ado");

        assert!(scrobble_threshold_sec(20.0).is_infinite());
        assert!((scrobble_threshold_sec(180.0) - 90.0).abs() < 1e-6);
        assert!((scrobble_threshold_sec(600.0) - 240.0).abs() < 1e-6);
    }
}
