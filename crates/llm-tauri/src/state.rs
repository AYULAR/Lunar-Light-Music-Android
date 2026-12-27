use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use llm_api::{ApiCommand, ApiSnapshot, LastfmController, UpdateController};
use llm_audio::AudioEngine;
use llm_core::{
    AlbumSummary, AppSettings, ArtistSummary, AudioSourceResolver, PlaybackStatus, PlaylistSummary,
    QueueState, RepeatMode, SearchResultItem, Track,
};
use llm_storage::{
    AuthMeta, AuthStore, DiskLruCache, HomeCacheStore, PlaybackStateStore, SavedPlaybackState,
    SettingsStore, SqliteStore,
};
use llm_ytm::cookies::{fetch_up_next_public, AuthenticatedYtmClient, CookieDiagnostic, CookieJar};
use llm_ytm::download::DownloadManager;
use llm_ytm::sponsorblock::SponsorBlockClient;
use llm_ytm::YtmClient;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatusResponse {
    pub authenticated: bool,
    pub account_name: Option<String>,
    pub provider: Option<llm_storage::AuthProvider>,
    pub browser: Option<String>,
    pub backend: Option<llm_storage::AuthStorageBackend>,
    pub diagnostic: Option<CookieDiagnostic>,
}

pub struct InnerState {
    pub settings: AppSettings,
    pub queue: QueueState,
    pub auth_jar: Option<CookieJar>,
    pub auth_ytm: Option<AuthenticatedYtmClient>,
    pub auth_meta: Option<AuthMeta>,
    // Mute state lives solely in the audio engine's shared control; it is read
    // back via `engine.snapshot().muted` when building state payloads.
    pub viz_active: bool,
    pub ui_hidden: bool,
    pub ab_loop: Option<(f64, f64)>,
    pub liked_ids: HashSet<String>,
    /// Counts likes given or taken here, so that an older answer doesn't undo one.
    pub like_edits: u64,
    pub sleep_deadline: Option<Instant>,
    pub sleep_track_end: bool,
    pub mini_mode: bool,
    pub home_continuation: Option<String>,
    pub home_guest_continuation: Option<llm_ytm::guest::GuestContinuation>,
    pub settings_dirty_at: Option<Instant>,
    pub radio_seq: u64,
    pub queue_playlist_id: Option<String>,
    pub artist_avatar_misses: HashMap<String, Instant>,
    #[cfg(mobile)]
    pub mobile_page_cache: HashMap<String, (Instant, Value)>,
}

pub struct TauriAppState {
    pub rt: tokio::runtime::Handle,
    pub ytm: YtmClient,
    pub resolver: Arc<dyn AudioSourceResolver>,
    pub engine: AudioEngine,
    pub auth_store: AuthStore,
    pub auth_ready: tokio::sync::watch::Sender<bool>,
    pub settings_store: Option<SettingsStore>,
    pub playback_state_store: Option<PlaybackStateStore>,
    pub home_cache_store: Option<HomeCacheStore>,
    pub restore_pending: AtomicBool,
    pub allow_exit: AtomicBool,
    /// Generation counter for the login-window auto-sync watcher, so closing
    /// and reopening quickly never skips spawning a watcher for the new window.
    pub login_watcher_gen: std::sync::atomic::AtomicU64,
    /// Serializes cookie application between the watcher and manual sync button.
    pub login_apply_lock: Mutex<()>,
    /// Last updater-state signature emitted to the frontend (deduplicates emits).
    pub last_updater_sig: Mutex<Option<(String, String, u8, String)>>,
    pub sqlite_store: Option<Arc<SqliteStore>>,
    pub audio_cache: Option<Arc<DiskLruCache>>,
    pub updater: UpdateController,
    pub download_mgr: DownloadManager,
    pub sponsorblock: Mutex<SponsorBlockClient>,
    pub lastfm: Mutex<LastfmController>,
    pub discord_status: Arc<Mutex<String>>,
    /// Abort handle of the MPRIS D-Bus service task (Linux media keys).
    pub mpris_task: Mutex<Option<tokio::task::AbortHandle>>,
    /// Small in-memory search cache: (key, saved_at, response json).
    /// Mirrors the predecessor's 5-minute search cache.
    pub search_cache: Mutex<Vec<(String, Instant, Value)>>,
    /// Set on Android only.
    pub lyrics_cache: Option<crate::lyrics_cache::LyricsCache>,
    /// The coordinator thread, woken by [`Self::wake_loop`] from its longer sleeps.
    pub loop_thread: std::sync::OnceLock<std::thread::Thread>,
    /// The rest of the last search, still being fetched: (cache key, task).
    pub search_rest: Mutex<Option<(String, tokio::task::JoinHandle<Value>)>>,
    pub inner: Mutex<InnerState>,
}

/// Maximum entries kept in the search cache.
pub const SEARCH_CACHE_MAX: usize = 48;

/// How long a cached search response stays fresh.
pub const SEARCH_CACHE_TTL: Duration = Duration::from_secs(300);

impl TauriAppState {
    /// Returns a fresh cached search response, pruning stale entries.
    pub fn search_cache_get(&self, key: &str) -> Option<Value> {
        let mut cache = self.search_cache.lock().unwrap();
        cache.retain(|(_, at, _)| at.elapsed() < SEARCH_CACHE_TTL);
        cache
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, v)| v.clone())
    }

    /// Stores a search response, evicting the oldest entries when full.
    pub fn search_cache_put(&self, key: String, value: Value) {
        let mut cache = self.search_cache.lock().unwrap();
        if cache.iter().any(|(k, _, _)| *k == key) {
            return;
        }
        cache.push((key, Instant::now(), value));
        while cache.len() > SEARCH_CACHE_MAX {
            cache.remove(0);
        }
    }

    #[cfg(mobile)]
    pub fn mobile_page_cache_get(&self, key: &str, ttl: Duration) -> Option<Value> {
        let mut g = self.inner.lock().unwrap();
        g.mobile_page_cache
            .get(key)
            .filter(|(at, _)| at.elapsed() < ttl)
            .map(|(_, v)| v.clone())
            .or_else(|| {
                g.mobile_page_cache.remove(key);
                None
            })
    }

    #[cfg(mobile)]
    pub fn mobile_page_cache_put(&self, key: &str, value: Value) {
        let mut g = self.inner.lock().unwrap();
        g.mobile_page_cache
            .insert(key.to_string(), (Instant::now(), value));
    }

    #[cfg(mobile)]
    pub fn mobile_page_cache_invalidate(&self, key: &str) {
        let mut g = self.inner.lock().unwrap();
        g.mobile_page_cache.remove(key);
    }
}

impl TauriAppState {
    pub async fn wait_for_auth_ready(&self) {
        let mut rx = self.auth_ready.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(1200),
            rx.wait_for(|ready| *ready),
        )
        .await;
    }

    pub fn save_playback_state_now(&self) {
        if self.restore_pending.load(Ordering::Acquire) {
            return;
        }
        let Some(ref store) = self.playback_state_store else {
            return;
        };
        let snap = self.engine.snapshot();
        if !matches!(
            snap.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused
        ) {
            return;
        }
        let Some(track) = snap.current_track else {
            return;
        };
        let (resume_enabled, queue, queue_index, shuffle, repeat, playlist_id) = {
            let g = self.inner.lock().unwrap();
            (
                g.settings.resume_playback,
                g.queue.items.clone(),
                g.queue.current_index,
                g.queue.shuffle,
                g.queue.repeat,
                g.queue_playlist_id.clone(),
            )
        };
        if !resume_enabled {
            return;
        }
        let saved_at = chrono::Utc::now().timestamp();
        let saved = SavedPlaybackState {
            track,
            position_secs: snap.position_secs.max(0.0),
            duration_secs: snap.duration_secs.max(0.0),
            queue,
            queue_index,
            shuffle,
            repeat,
            playlist_id,
            saved_at,
        };
        if let Err(e) = store.save(&saved) {
            eprintln!("Failed to save playback state: {}", e);
        }
    }
    pub fn auth_status(&self) -> AuthStatusResponse {
        let g = self.inner.lock().unwrap();
        let authenticated = g.auth_jar.as_ref().is_some_and(|j| j.is_authenticated());
        let diagnostic = g.auth_jar.as_ref().map(|j| j.diagnostic());
        let meta = g.auth_meta.as_ref();
        AuthStatusResponse {
            authenticated,
            account_name: meta.and_then(|m| m.account_name.clone()),
            provider: meta.map(|m| m.provider),
            browser: meta.and_then(|m| m.browser.clone()),
            backend: meta.map(|m| m.backend),
            diagnostic,
        }
    }

    /// Has the coordinator look at once instead of after its sleep (mobile only).
    pub fn wake_loop(&self) {
        if let Some(t) = self.loop_thread.get() {
            t.unpark();
        }
    }

    /// Starts the current track again if it ended or failed, since the engine has
    /// nothing left to continue then. Returns whether it did.
    fn restart_if_over(self: &Arc<Self>) -> bool {
        let snap = self.engine.snapshot();
        if !matches!(
            snap.status,
            PlaybackStatus::Ended | PlaybackStatus::Error(_)
        ) {
            return false;
        }
        let Some(track) = snap.current_track else {
            return false;
        };
        self.play_track(track);
        true
    }

    pub fn toggle_play(self: &Arc<Self>) {
        if !self.restart_if_over() {
            self.engine.play_or_pause();
        }
    }

    pub fn set_paused(self: &Arc<Self>, paused: bool) {
        if paused || !self.restart_if_over() {
            self.engine.set_paused(paused);
        }
    }

    pub fn seek_to(self: &Arc<Self>, secs: f64) {
        self.restart_if_over();
        self.engine.seek(secs.max(0.0));
    }

    fn remember_like(&self, id: &str, liked: bool) {
        let changed = {
            let mut g = self.inner.lock().unwrap();
            if liked {
                g.liked_ids.insert(id.to_string())
            } else {
                g.liked_ids.remove(id)
            }
        };
        if let Some(store) = self.sqlite_store.as_ref().filter(|_| changed) {
            if let Err(e) = store.set_liked(id, liked) {
                eprintln!("[llm] Could not store a like: {e}");
            }
        }
    }

    /// Likes the playing song or takes the like back, `None` meaning the other of the
    /// two, here and in the account. Returns the outcome, or `None` without a song.
    pub fn set_liked(self: &Arc<Self>, liked: Option<bool>) -> Option<bool> {
        let playing = self.engine.snapshot().current_track.map(|t| t.id);
        let (id, liked, client, edit) = {
            let mut g = self.inner.lock().unwrap();
            let id = playing.or_else(|| g.queue.current().map(|t| t.id.clone()))?;
            let liked = liked.unwrap_or_else(|| !g.liked_ids.contains(&id));
            g.like_edits += 1;
            (id, liked, g.auth_ytm.clone(), g.like_edits)
        };
        self.remember_like(&id, liked);
        if let Some(client) = client {
            let state = Arc::clone(self);
            self.rt.spawn(async move {
                if let Err(e) = client.rate_track(&id, liked).await {
                    eprintln!("[llm] Could not send a like: {e}");
                    // Show what the account has instead.
                    if state.inner.lock().unwrap().like_edits == edit {
                        state.remember_like(&id, !liked);
                        state.wake_loop();
                    }
                }
            });
        }
        Some(liked)
    }

    /// Takes over whether the account likes a song that started playing.
    pub fn load_like(self: &Arc<Self>, id: String) {
        let state = Arc::clone(self);
        self.rt.spawn(async move {
            // Songs that are only skipped past are not asked for.
            tokio::time::sleep(Duration::from_millis(700)).await;
            let playing = state.engine.snapshot().current_track;
            if playing.is_none_or(|t| t.id != id) {
                return;
            }
            let (client, edits) = {
                let g = state.inner.lock().unwrap();
                (g.auth_ytm.clone(), g.like_edits)
            };
            let Some(client) = client else { return };
            if let Ok(Some(liked)) = client.fetch_liked(&id).await {
                let unchanged = {
                    let g = state.inner.lock().unwrap();
                    g.like_edits == edits && g.auth_ytm.is_some()
                };
                if unchanged {
                    state.remember_like(&id, liked);
                    state.wake_loop();
                }
            }
        });
    }

    pub fn play_track(self: &Arc<Self>, track: Track) {
        self.play_track_with_fade(track, 0);
    }

    /// Plays `track`, blending it with the one playing over `fade_secs`.
    pub fn play_track_with_fade(self: &Arc<Self>, track: Track, fade_secs: u32) {
        let prefetch_next = {
            let mut g = self.inner.lock().unwrap();
            let vid = track.id.clone();
            if g.queue.current().map(|t| t.id.as_str()) != Some(vid.as_str()) {
                if let Some(idx) = g.queue.items.iter().position(|t| t.id == vid) {
                    g.queue.current_index = Some(idx);
                } else {
                    g.queue.play_now_preserving_next(track.clone());
                }
            }
            g.ab_loop = None;
            g.queue.peek_next().cloned()
        };

        self.engine.set_ab_loop(None);
        let needs_artist_id = track.artist_id.is_none();
        let played_id = track.id.clone();
        if fade_secs > 0 {
            self.engine.crossfade_to_track(track, fade_secs);
        } else {
            self.engine.play_track(track);
        }
        self.wake_loop();
        if let Some(next_t) = prefetch_next {
            self.engine.prefetch_track(next_t.id);
        }
        if needs_artist_id {
            self.resolve_artist_id_later(played_id);
        }
    }

    /// Late artist-id resolution for a track that started playing without one:
    /// copies the id from the queue's copy when available, otherwise fetches
    /// the up-next panel (whose byline runs carry the artist browse id) in the
    /// background and patches the engine. Without this the frontend can only
    /// name-search the artist, which may open a same-named different channel.
    pub fn resolve_artist_id_later(self: &Arc<Self>, video_id: String) {
        // Cheap path first: the queue may already carry richer metadata.
        let queued_id = {
            let g = self.inner.lock().unwrap();
            g.queue
                .items
                .iter()
                .find(|t| t.id == video_id)
                .and_then(|t| t.artist_id.clone())
        };
        if let Some(aid) = queued_id {
            self.engine.patch_track_artist_id(&video_id, &aid);
            return;
        }
        let st = Arc::clone(self);
        self.rt.spawn(async move {
            let auth_client = {
                let g = st.inner.lock().unwrap();
                g.auth_ytm.clone()
            };
            let find_aid = |tracks: &[Track]| -> Option<String> {
                tracks
                    .iter()
                    .find(|t| t.id == video_id)
                    .and_then(|t| t.artist_id.clone())
            };
            let mut found_aid = None;
            if let Some(c) = auth_client {
                if let Ok(v) = c.fetch_up_next(&video_id, None).await {
                    found_aid = find_aid(&v);
                }
            }
            if found_aid.is_none() {
                if let Ok(v) = fetch_up_next_public(&video_id, None).await {
                    found_aid = find_aid(&v);
                }
            }
            let Some(aid) = found_aid else {
                return;
            };
            st.engine.patch_track_artist_id(&video_id, &aid);
            let mut g = st.inner.lock().unwrap();
            for item in g.queue.items.iter_mut() {
                if item.id == video_id && item.artist_id.is_none() {
                    item.artist_id = Some(aid.clone());
                }
            }
        });
    }

    pub fn build_player_state_json(&self) -> Value {
        let snap = self.engine.snapshot();
        let g = self.inner.lock().unwrap();
        let cur = snap.current_track.as_ref().or_else(|| g.queue.current());
        let video_id = cur.map(|t| t.id.as_str()).unwrap_or("");
        let title = cur.map(|t| t.title.as_str()).unwrap_or("");
        let artist = cur.map(|t| t.artists.join(", ")).unwrap_or_default();
        let artist_id = cur.and_then(|t| t.artist_id.as_deref()).unwrap_or("");
        let album = cur.and_then(|t| t.album.as_deref()).unwrap_or("");
        let album_id = cur.and_then(|t| t.album_id.as_deref()).unwrap_or("");
        let artwork = cur.and_then(|t| t.thumbnail_url.as_deref()).unwrap_or("");

        let repeat_label = match g.queue.repeat {
            RepeatMode::Off => "Repeat off",
            RepeatMode::All => "Repeat all",
            RepeatMode::One => "Repeat one",
        };
        let liked = !video_id.is_empty() && g.liked_ids.contains(video_id);
        let paused_intent = self.engine.is_paused_intent();
        let waiting = snap.waiting_for_network;
        let loading = waiting || (matches!(snap.status, PlaybackStatus::Loading) && !paused_intent);
        let paused = waiting || snap.status != PlaybackStatus::Playing;
        let error_msg = match &snap.status {
            PlaybackStatus::Error(e) => Some(e.clone()),
            _ => None,
        };
        let ab_loop = g.ab_loop.map(|(a, b)| json!({ "a": a, "b": b }));

        json!({
            "videoId": video_id,
            "title": title,
            "artist": artist,
            "artistId": artist_id,
            "album": album,
            "albumId": album_id,
            "artwork": artwork,
            "paused": paused,
            "loading": loading,
            "waitingForNetwork": waiting,
            "isAd": false,
            "currentTime": snap.position_secs,
            "duration": snap.duration_secs,
            "volume": snap.volume,
            "muted": snap.muted,
            "shuffle": g.queue.shuffle,
            "shuffleActive": g.queue.shuffle,
            "repeat": repeat_label,
            "repeatLabel": repeat_label,
            "liked": liked,
            "playbackRate": g.settings.playback_speed,
            "pitchSemitones": g.settings.pitch_semitones,
            "abLoop": ab_loop,
            "codec": snap.codec_label,
            "error": error_msg,
        })
    }

    pub fn build_api_snapshot(&self) -> ApiSnapshot {
        let snap = self.engine.snapshot();
        let g = self.inner.lock().unwrap();
        let cur = snap
            .current_track
            .clone()
            .or_else(|| g.queue.current().cloned());
        let video_id = cur.as_ref().map(|t| t.id.as_str()).unwrap_or("");
        ApiSnapshot {
            current_track: cur.clone(),
            is_paused: snap.status != PlaybackStatus::Playing,
            position_secs: snap.position_secs,
            duration_secs: snap.duration_secs,
            volume: snap.volume,
            muted: snap.muted,
            shuffle: g.queue.shuffle,
            repeat: g.queue.repeat,
            liked: !video_id.is_empty() && g.liked_ids.contains(video_id),
            fullscreen: false,
            queue_items: g.queue.items.clone(),
            queue_index: g.queue.current_index,
            underrun_count: snap.underrun_count,
        }
    }

    pub fn handle_api_command(self: &Arc<Self>, cmd: ApiCommand) {
        match cmd {
            ApiCommand::TogglePlay => self.toggle_play(),
            ApiCommand::Play => self.set_paused(false),
            ApiCommand::Pause => self.set_paused(true),
            ApiCommand::Next => {
                let next_t = {
                    let mut g = self.inner.lock().unwrap();
                    g.queue.advance_next().cloned()
                };
                if let Some(t) = next_t {
                    self.play_track(t);
                }
            }
            ApiCommand::Previous => {
                let prev_t = {
                    let mut g = self.inner.lock().unwrap();
                    g.queue.go_prev().cloned()
                };
                if let Some(t) = prev_t {
                    self.play_track(t);
                }
            }
            ApiCommand::SeekTo(sec) => self.seek_to(sec),
            ApiCommand::GoBack(delta) => {
                let pos = self.engine.snapshot().position_secs;
                self.seek_to(pos - delta);
            }
            ApiCommand::GoForward(delta) => {
                let pos = self.engine.snapshot().position_secs;
                self.seek_to(pos + delta);
            }
            ApiCommand::SetVolume(vol) => {
                if !vol.is_finite() {
                    return;
                }
                let v = vol.clamp(0.0, 1.0);
                self.engine.set_volume(v);
                self.engine.set_muted(v <= 0.001);
                let mut g = self.inner.lock().unwrap();
                g.settings.volume = v;
            }
            ApiCommand::ToggleMute => {
                self.engine.toggle_mute();
            }
            ApiCommand::ToggleShuffle => {
                let mut g = self.inner.lock().unwrap();
                let on = !g.queue.shuffle;
                g.queue.set_shuffle(on);
            }
            ApiCommand::SwitchRepeat(step) => {
                let mut g = self.inner.lock().unwrap();
                for _ in 0..step.max(1) {
                    g.queue.repeat = g.queue.repeat.next();
                }
            }
            ApiCommand::PlaySong {
                video_id,
                title,
                artist,
                thumbnail,
                ..
            } => {
                let track = if !title.is_empty() {
                    Track {
                        id: video_id,
                        title,
                        artists: if artist.is_empty() {
                            vec!["YouTube Music".to_string()]
                        } else {
                            vec![artist]
                        },
                        artist_id: None,
                        album: None,
                        album_id: None,
                        duration_secs: None,
                        thumbnail_url: if thumbnail.is_empty() {
                            None
                        } else {
                            Some(thumbnail)
                        },
                    }
                } else {
                    let ytm = self.ytm.clone();
                    let vid = video_id.clone();
                    self.rt
                        .block_on(async move { ytm.search_tracks(&vid).await })
                        .ok()
                        .and_then(|v| v.into_iter().find(|t| t.id == video_id))
                        .unwrap_or_else(|| Track {
                            id: video_id.clone(),
                            title: video_id,
                            artists: vec!["YouTube Music".to_string()],
                            artist_id: None,
                            album: None,
                            album_id: None,
                            duration_secs: None,
                            thumbnail_url: None,
                        })
                };
                self.play_track(track);
            }
            ApiCommand::QueueAdd {
                track,
                insert_after_current,
            } => {
                let mut g = self.inner.lock().unwrap();
                if insert_after_current {
                    g.queue.play_next(track);
                } else {
                    g.queue.enqueue_end(track);
                }
            }
            ApiCommand::QueueJump(idx) => {
                let t = {
                    let mut g = self.inner.lock().unwrap();
                    g.queue.jump_to(idx).cloned()
                };
                if let Some(track) = t {
                    self.play_track(track);
                }
            }
            ApiCommand::QueueClear => {
                let mut g = self.inner.lock().unwrap();
                g.queue.clear_upcoming();
            }
            ApiCommand::QueueMove { rel_from, rel_to } => {
                let mut g = self.inner.lock().unwrap();
                let base = g.queue.current_index.map(|i| i + 1).unwrap_or(0);
                g.queue.move_item(base + rel_from, base + rel_to);
            }
            ApiCommand::QueueRemove(idx) => {
                let mut g = self.inner.lock().unwrap();
                g.queue.remove(idx);
            }
            ApiCommand::Like => {
                self.set_liked(Some(true));
            }
            ApiCommand::Dislike => {
                self.set_liked(Some(false));
            }
            ApiCommand::SetFullscreen(_) | ApiCommand::Focus => {}
        }
    }

    #[cfg(desktop)]
    pub fn webview_profile_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("lunar-light-music")
            .join("webview-auth-profile")
    }
}

pub fn fmt_duration(secs: Option<u64>) -> String {
    let Some(s) = secs else {
        return String::new();
    };
    let m = s / 60;
    let rem = s % 60;
    format!("{}:{:02}", m, rem)
}

pub fn track_to_js_item(t: &Track) -> Value {
    let artist_name = t.artists.join(", ");
    let mut parts = Vec::new();
    if !artist_name.is_empty() {
        parts.push(artist_name.clone());
    }
    if let Some(ref alb) = t.album {
        if !alb.is_empty() {
            parts.push(alb.clone());
        }
    }
    json!({
        "id": t.id,
        "title": t.title,
        "subtitle": parts.join(" • "),
        "kind": "song",
        "thumbnail": t.thumbnail_url.clone().unwrap_or_default(),
        "artistId": t.artist_id.clone().unwrap_or_default(),
        "artistName": artist_name,
        "albumId": t.album_id.clone().unwrap_or_default(),
        "albumName": t.album.clone().unwrap_or_default(),
        "duration": fmt_duration(t.duration_secs),
        "durationSecs": t.duration_secs,
    })
}

pub fn album_to_js_item(a: &AlbumSummary) -> Value {
    let mut parts = Vec::new();
    if !a.album_type.is_empty() {
        parts.push(a.album_type.clone());
    }
    let artist_name = a.artists.join(", ");
    if !artist_name.is_empty() {
        parts.push(artist_name.clone());
    }
    if let Some(y) = a.year {
        parts.push(y.to_string());
    }
    json!({
        "id": a.id,
        "title": a.name,
        "subtitle": parts.join(" • "),
        "kind": "album",
        "thumbnail": a.cover_url.clone().unwrap_or_default(),
        "artistId": a.artist_id.clone().unwrap_or_default(),
        "artistName": artist_name,
    })
}

pub fn artist_to_js_item(a: &ArtistSummary) -> Value {
    let sub = a
        .subscriber_count
        .map(|n| format!("登録者 {}", n))
        .unwrap_or_else(|| "アーティスト".to_string());
    json!({
        "id": a.id,
        "title": a.name,
        "subtitle": sub,
        "kind": "artist",
        "thumbnail": a.avatar_url.clone().unwrap_or_default(),
    })
}

pub fn playlist_to_js_item(p: &PlaylistSummary) -> Value {
    let mut parts = Vec::new();
    if let Some(ref auth) = p.author {
        if !auth.is_empty() {
            parts.push(auth.clone());
        }
    }
    if let Some(cnt) = p.track_count {
        parts.push(format!("{}曲", cnt));
    }
    json!({
        "id": p.id,
        "title": p.name,
        "subtitle": parts.join(" • "),
        "kind": "playlist",
        "thumbnail": p.thumbnail_url.clone().unwrap_or_default(),
    })
}

pub fn search_item_to_js(item: &SearchResultItem) -> Value {
    match item {
        SearchResultItem::Track(t) => track_to_js_item(t),
        SearchResultItem::Album(a) => album_to_js_item(a),
        SearchResultItem::Artist(a) => artist_to_js_item(a),
        SearchResultItem::Playlist(p) => playlist_to_js_item(p),
    }
}

pub fn parse_duration_str(raw: &str) -> Option<u64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut total = 0u64;
    for p in parts {
        let n = p.trim().parse::<u64>().ok()?;
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    if total > 0 {
        Some(total)
    } else {
        None
    }
}

pub fn js_item_to_track(v: &Value, fallback_id: &str) -> Track {
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_id)
        .to_string();
    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or(&id)
        .to_string();
    let artist = v
        .get("artistName")
        .or_else(|| v.get("artist"))
        .and_then(|x| x.as_str())
        .or_else(|| {
            v.get("subtitle")
                .and_then(|x| x.as_str())
                .and_then(|s| s.split(" • ").next())
        })
        .unwrap_or("YouTube Music");
    let thumbnail_url = v
        .get("thumbnail")
        .or_else(|| v.get("artwork"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let artist_id = v
        .get("artistId")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let album = v
        .get("albumName")
        .or_else(|| v.get("album"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let album_id = v
        .get("albumId")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    Track {
        id,
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![artist.to_string()]
        },
        artist_id,
        album,
        album_id,
        duration_secs: v.get("durationSecs").and_then(|x| x.as_u64()).or_else(|| {
            v.get("duration")
                .and_then(|x| x.as_str())
                .and_then(parse_duration_str)
        }),
        thumbnail_url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_duration_and_js_item_to_track_work() {
        assert_eq!(parse_duration_str("3:45"), Some(225));
        assert_eq!(parse_duration_str("1:02:03"), Some(3723));
        assert_eq!(parse_duration_str("0:00"), None);
        assert_eq!(parse_duration_str(""), None);

        let item = json!({
            "id": "abc123",
            "title": "Test Song",
            "subtitle": "Artist A • Album B",
            "duration": "4:12",
            "thumbnail": "https://example.com/a.jpg"
        });
        let tr = js_item_to_track(&item, "fallback");
        assert_eq!(tr.id, "abc123");
        assert_eq!(tr.title, "Test Song");
        assert_eq!(tr.duration_secs, Some(252));
    }
}
