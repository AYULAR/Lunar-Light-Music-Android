use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Represents a YouTube Music track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    pub album: Option<String>,
    #[serde(default)]
    pub album_id: Option<String>,
    pub duration_secs: Option<u64>,
    pub thumbnail_url: Option<String>,
}

impl Track {
    /// Returns a comma-separated artist display string.
    pub fn artists_display(&self) -> String {
        if self.artists.is_empty() {
            "Unknown Artist".to_string()
        } else {
            self.artists.join(", ")
        }
    }
}

/// Current playback status of the audio engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackStatus {
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error(String),
}

/// UI color theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// Preferred audio codec for yt-dlp stream resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioCodecPreference {
    #[default]
    Auto,
    Opus,
    Aac,
}

/// How large an audio stream to pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamQuality {
    /// The best stream of the preferred codec.
    #[default]
    High,
    /// A stream of at most [`DATA_SAVER_MAX_BPS`], for mobile data.
    DataSaver,
}

/// Upper bound for [`StreamQuality::DataSaver`], in bits per second. YouTube's
/// usual steps are about 50, 60 and 130 kbps, so this takes the 60 kbps one.
pub const DATA_SAVER_MAX_BPS: u64 = 80_000;

/// Visualizer rendering style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VizStyle {
    #[default]
    Bars,
    Wave,
}

/// Visualizer color mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VizColorMode {
    #[default]
    Accent,
    Gaming,
    Custom,
}

/// Real-time audio DSP settings passed to `AudioEngine`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspSettings {
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; 5],
    pub preamp_db: f32,
    pub limiter_enabled: bool,
    pub loudness_normalize: bool,
    pub skip_silence: bool,
    pub playback_speed: f32,
    pub pitch_semitones: i32,
    pub pitch_preserve_formant: bool,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            eq_enabled: false,
            eq_gains_db: [0.0; 5],
            preamp_db: 0.0,
            limiter_enabled: true,
            loudness_normalize: false,
            skip_silence: false,
            playback_speed: 1.0,
            pitch_semitones: 0,
            pitch_preserve_formant: false,
        }
    }
}

/// Queue repeat mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::All => "ALL",
            Self::One => "1",
        }
    }
}

/// Persisted application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub lightweight_mode: bool,
    pub volume: f32,
    pub audio_cache_max_mb: u64,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; 5],
    pub preamp_db: f32,
    pub limiter_enabled: bool,
    pub loudness_normalize: bool,
    pub skip_silence: bool,
    pub crossfade_secs: u32,
    pub playback_speed: f32,
    pub pitch_semitones: i32,
    pub visualizer_enabled: bool,
    pub viz_style: VizStyle,
    pub viz_color_mode: VizColorMode,
    pub viz_custom_color: [u8; 3],
    pub viz_bar_count: usize,
    /// Visualizer draws per second on mobile, 10 to 30.
    /// The stored name changed with the default, so builds that saved 30 pick up 20.
    #[serde(rename = "viz_draw_fps")]
    pub viz_fps: u32,
    pub viz_sensitivity: f32,
    pub viz_response: f32,
    pub viz_contrast: f32,
    pub viz_ceiling: f32,
    pub viz_bar_height: f32,
    pub viz_bar_width: f32,
    // Phase 5: HTTP API, Discord RPC, SponsorBlock, Last.fm, Download, Cookie Auth
    pub api_enabled: bool,
    pub api_port: u16,
    pub api_token: String,
    pub discord_presence: bool,
    pub discord_client_id: String,
    pub discord_status_display: String,
    pub discord_hide_when_paused: bool,
    pub discord_show_buttons: bool,
    pub sponsor_block_enabled: bool,
    pub sponsor_block_categories: Vec<String>,
    pub lastfm_enabled: bool,
    pub lastfm_api_key: String,
    pub lastfm_api_secret: String,
    pub lastfm_session_key: String,
    pub lastfm_username: String,
    pub download_dir: String,
    pub cookie_browser: String,
    pub cookie_file_path: String,
    pub ytm_history_sync: bool,
    // Phase 6: Keybindings & Auto-Update
    pub key_bindings: BTreeMap<String, Vec<String>>,
    pub auto_check_updates: bool,
    // Tauri v2 full settings parity
    pub preferred_codec: AudioCodecPreference,
    /// Pick smaller audio streams while Android is on mobile data.
    pub mobile_data_saver: bool,
    pub start_view: String,
    pub show_splash: bool,
    pub toast_enabled: bool,
    pub reduce_motion: bool,
    /// Blur strength on mobile, in percent of the designed look. 0 draws no blur.
    pub blur_strength: u32,
    /// How visible the blurs are on mobile, in percent. 0 draws none of them.
    pub blur_opacity: u32,
    /// Ask Android to run the display at its highest refresh rate while the app is open.
    pub high_refresh_rate: bool,
    pub fade_in_sec: f32,
    pub notify_on_track_change: bool,
    pub notify_next_up: bool,
    pub media_keys: bool,
    pub show_unofficial_note: bool,
    pub show_ambient_clock: bool,
    pub show_moon_phase: bool,
    pub expand_player_actions: bool,
    pub window_opacity: f32,
    pub show_tray_icon: bool,
    pub close_to_tray: bool,
    pub audio_output_device: String,
    pub mini_always_on_top: bool,
    pub sidebar_playlists_collapsed: bool,
    pub lyrics_auto_scroll: bool,
    pub lyrics_font_size: u32,
    pub accent_color: String,
    pub resume_playback: bool,
    pub record_search_history: bool,
    pub show_recent_plays: bool,
    pub viz_preset: String,
    pub viz_intensity: f32,
    pub pitch_preserve_formant: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            lightweight_mode: false,
            volume: 0.85,
            audio_cache_max_mb: 512,
            eq_enabled: false,
            eq_gains_db: [0.0; 5],
            preamp_db: 0.0,
            limiter_enabled: true,
            loudness_normalize: false,
            skip_silence: false,
            crossfade_secs: 0,
            playback_speed: 1.0,
            pitch_semitones: 0,
            visualizer_enabled: true,
            viz_style: VizStyle::Bars,
            viz_color_mode: VizColorMode::Accent,
            viz_custom_color: [192, 95, 142],
            viz_bar_count: 64,
            viz_fps: 20,
            viz_sensitivity: 1.15,
            viz_response: 65.0,
            viz_contrast: 1.15,
            viz_ceiling: 1.0,
            viz_bar_height: 0.26,
            viz_bar_width: 0.66,
            api_enabled: false,
            api_port: 26538,
            api_token: String::new(),
            discord_presence: false,
            discord_client_id: String::new(),
            discord_status_display: "app".to_string(),
            discord_hide_when_paused: false,
            discord_show_buttons: true,
            sponsor_block_enabled: false,
            sponsor_block_categories: vec![
                "music_offtopic".to_string(),
                "sponsor".to_string(),
                "intro".to_string(),
                "outro".to_string(),
            ],
            lastfm_enabled: false,
            lastfm_api_key: String::new(),
            lastfm_api_secret: String::new(),
            lastfm_session_key: String::new(),
            lastfm_username: String::new(),
            download_dir: String::new(),
            cookie_browser: String::new(),
            cookie_file_path: String::new(),
            ytm_history_sync: true,
            key_bindings: BTreeMap::new(),
            auto_check_updates: true,
            preferred_codec: AudioCodecPreference::Auto,
            mobile_data_saver: false,
            start_view: "home".to_string(),
            show_splash: false,
            toast_enabled: true,
            reduce_motion: false,
            blur_strength: 100,
            blur_opacity: 100,
            high_refresh_rate: false,
            fade_in_sec: 0.0,
            notify_on_track_change: false,
            notify_next_up: true,
            media_keys: false,
            show_unofficial_note: true,
            show_ambient_clock: true,
            show_moon_phase: false,
            expand_player_actions: false,
            window_opacity: 1.0,
            show_tray_icon: true,
            close_to_tray: false,
            audio_output_device: String::new(),
            mini_always_on_top: false,
            sidebar_playlists_collapsed: false,
            lyrics_auto_scroll: true,
            lyrics_font_size: 15,
            accent_color: String::new(),
            resume_playback: true,
            record_search_history: true,
            show_recent_plays: true,
            viz_preset: "standard".to_string(),
            viz_intensity: 0.8,
            pitch_preserve_formant: false,
        }
    }
}

impl AppSettings {
    /// Extracts the real-time audio DSP settings bundle.
    pub fn dsp_settings(&self) -> DspSettings {
        DspSettings {
            eq_enabled: self.eq_enabled,
            eq_gains_db: self.eq_gains_db,
            preamp_db: self.preamp_db.clamp(-12.0, 12.0),
            limiter_enabled: self.limiter_enabled,
            loudness_normalize: self.loudness_normalize,
            skip_silence: self.skip_silence,
            playback_speed: self.playback_speed.clamp(0.5, 2.0),
            pitch_semitones: self.pitch_semitones.clamp(-12, 12),
            pitch_preserve_formant: self.pitch_preserve_formant,
        }
    }
}

/// Play queue state with Play Next preservation, drag reorder, shuffle, and repeat.
#[derive(Debug, Clone, Default)]
pub struct QueueState {
    pub items: Vec<Track>,
    pub current_index: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    rng_state: u64,
    /// Songs played before the current one, oldest first. Shuffle goes back through them.
    back: Vec<String>,
    /// Songs already heard in this round of shuffle.
    heard: std::collections::HashSet<String>,
    /// The song shuffle has settled on next, so that it can be loaded ahead.
    picked: Option<String>,
    /// The current song as of the last look, to notice jumps made from outside.
    seen: Option<String>,
}

/// How many songs shuffle can go back through.
const SHUFFLE_BACK_MAX: usize = 500;

impl QueueState {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        Self {
            items: Vec::new(),
            current_index: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            rng_state: seed ^ 0x517c_c1b7_2722_0a95,
            ..Default::default()
        }
    }

    fn next_rand_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        // xorshift64*
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9e37_79b9_7f4a_7c15;
        }
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        ((x.wrapping_mul(0x2545_f491_4f6c_dd1d)) >> 16) as usize % upper
    }

    pub fn current(&self) -> Option<&Track> {
        self.current_index.and_then(|i| self.items.get(i))
    }

    fn current_id(&self) -> Option<String> {
        self.current().map(|t| t.id.clone())
    }

    /// Finds a song by id, preferring the one at `hint` when it appears more than once.
    pub fn find(&self, id: &str, hint: Option<usize>) -> Option<usize> {
        hint.filter(|&i| self.items.get(i).is_some_and(|t| t.id == id))
            .or_else(|| self.position_of(id))
    }

    fn position_of(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|t| t.id == id)
    }

    /// Turns shuffle on or off. Turning it on starts a new round.
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.restart_shuffle();
    }

    /// Forgets which songs shuffle has played, for a new queue.
    pub fn restart_shuffle(&mut self) {
        self.heard.clear();
        self.heard.extend(self.current_id());
        self.picked = None;
    }

    /// Records the current song if it changed since the last look.
    fn note_current(&mut self) {
        let cur = self.current_id();
        if cur == self.seen {
            return;
        }
        if let Some(old) = std::mem::replace(&mut self.seen, cur.clone()) {
            self.back.push(old);
            if self.back.len() > SHUFFLE_BACK_MAX {
                self.back.remove(0);
            }
        }
        if let Some(cur) = cur {
            if self.picked.as_deref() == Some(cur.as_str()) {
                self.picked = None;
            }
            // Choosing a song again after everything was heard starts a new round.
            if !self.heard.insert(cur.clone())
                && self.items.iter().all(|t| self.heard.contains(&t.id))
            {
                self.heard.clear();
                self.heard.insert(cur);
            }
        }
    }

    /// The index shuffle plays next: every song once, in random order.
    fn shuffle_next_index(&mut self) -> Option<usize> {
        let cur = self.current_index;
        if let Some(idx) = self.picked.as_ref().and_then(|id| self.position_of(id)) {
            if Some(idx) != cur {
                return Some(idx);
            }
        }
        self.picked = None;
        let left = |q: &Self| -> Vec<usize> {
            (0..q.items.len())
                .filter(|&i| Some(i) != cur && !q.heard.contains(&q.items[i].id))
                .collect()
        };
        let mut open = left(self);
        if open.is_empty() && self.repeat == RepeatMode::All {
            self.heard.clear();
            self.heard.extend(self.current_id());
            open = left(self);
        }
        if open.is_empty() {
            return None;
        }
        let idx = open[self.next_rand_usize(open.len())];
        self.picked = Some(self.items[idx].id.clone());
        Some(idx)
    }

    /// Returns the next track that will play when the current track finishes,
    /// used for background URL prefetching.
    pub fn peek_next(&mut self) -> Option<&Track> {
        if self.items.is_empty() {
            return None;
        }
        self.note_current();
        if self.shuffle && self.items.len() > 1 && self.repeat != RepeatMode::One {
            let idx = self.shuffle_next_index()?;
            return self.items.get(idx);
        }
        match self.repeat {
            RepeatMode::One => self.current(),
            RepeatMode::All => {
                let next_idx = match self.current_index {
                    Some(i) => (i + 1) % self.items.len(),
                    None => 0,
                };
                self.items.get(next_idx)
            }
            RepeatMode::Off => {
                let next_idx = match self.current_index {
                    Some(i) => i + 1,
                    None => 0,
                };
                self.items.get(next_idx)
            }
        }
    }

    /// Inserts `track` immediately after the current track (or at 0 if empty)
    /// and sets `current_index` to it, preserving any upcoming Play Next items.
    pub fn play_now_preserving_next(&mut self, track: Track) -> usize {
        let insert_idx = match self.current_index {
            Some(i) if i < self.items.len() => i + 1,
            _ => self.items.len(),
        };
        self.items.insert(insert_idx, track);
        self.current_index = Some(insert_idx);
        insert_idx
    }

    /// Inserts `track` right after the current track (or at 0 if empty).
    pub fn play_next(&mut self, track: Track) -> usize {
        let insert_idx = match self.current_index {
            Some(i) if i < self.items.len() => i + 1,
            _ => 0,
        };
        self.items.insert(insert_idx, track);
        insert_idx
    }

    /// Appends `track` to the end of the queue.
    pub fn enqueue_end(&mut self, track: Track) -> usize {
        self.items.push(track);
        self.items.len() - 1
    }

    /// Jumps `current_index` to `idx` if valid and returns the track.
    pub fn jump_to(&mut self, idx: usize) -> Option<&Track> {
        if idx < self.items.len() {
            self.current_index = Some(idx);
            self.items.get(idx)
        } else {
            None
        }
    }

    /// Moves an item from `from` to `to`, keeping `current_index` pointing to the same track.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.items.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);

        if let Some(cur) = self.current_index {
            self.current_index = Some(if cur == from {
                to
            } else if from < cur && cur <= to {
                cur - 1
            } else if to <= cur && cur < from {
                cur + 1
            } else {
                cur
            });
        }
        true
    }

    /// Removes the item at `idx`.
    /// Returns `(removed_current, next_track_to_play)` and keeps `current_index` valid.
    pub fn remove(&mut self, idx: usize) -> (bool, Option<Track>) {
        if idx >= self.items.len() {
            return (false, None);
        }
        self.items.remove(idx);

        if self.items.is_empty() {
            let was_cur = self.current_index == Some(idx);
            self.current_index = None;
            return (was_cur, None);
        }

        match self.current_index {
            Some(cur) if cur == idx => {
                let next_idx = idx.min(self.items.len() - 1);
                self.current_index = Some(next_idx);
                (true, Some(self.items[next_idx].clone()))
            }
            Some(cur) if idx < cur => {
                self.current_index = Some(cur - 1);
                (false, None)
            }
            _ => (false, None),
        }
    }

    /// Clears all upcoming tracks while keeping the currently playing track (and history before it).
    pub fn clear_upcoming(&mut self) {
        if let Some(cur) = self.current_index {
            if cur < self.items.len() {
                self.items.truncate(cur + 1);
            }
        } else {
            self.items.clear();
        }
    }

    /// Clears the entire queue and resets `current_index`.
    pub fn clear_all(&mut self) {
        self.items.clear();
        self.current_index = None;
    }

    /// Replaces the entire queue with `tracks`, optionally shuffling, and jumps to `start_idx`.
    pub fn replace_with_tracks(
        &mut self,
        mut tracks: Vec<Track>,
        start_idx: usize,
        shuffle: bool,
    ) -> Option<&Track> {
        if tracks.is_empty() {
            self.clear_all();
            return None;
        }
        self.shuffle = shuffle;
        if shuffle && tracks.len() > 1 {
            // Keep requested start track first when start_idx is valid, or shuffle all.
            if start_idx < tracks.len() && start_idx > 0 {
                tracks.swap(0, start_idx);
            }
            for i in (1..tracks.len()).rev() {
                let j = self.next_rand_usize(i + 1);
                tracks.swap(i, j);
            }
            self.items = tracks;
            self.current_index = Some(0);
        } else {
            let idx = start_idx.min(tracks.len() - 1);
            self.items = tracks;
            self.current_index = Some(idx);
        }
        self.restart_shuffle();
        self.current()
    }

    /// Advances to the next track according to `repeat` and `shuffle`.
    pub fn advance_next(&mut self) -> Option<&Track> {
        let len = self.items.len();
        if len == 0 {
            self.current_index = None;
            return None;
        }
        if self.repeat == RepeatMode::One {
            if self.current_index.is_none() {
                self.current_index = Some(0);
            }
            return self.current();
        }
        self.note_current();
        if self.shuffle && len > 1 {
            let idx = self.shuffle_next_index()?;
            self.current_index = Some(idx);
            self.note_current();
            return self.current();
        }
        let next_idx = match self.current_index {
            Some(i) => i + 1,
            None => 0,
        };
        if next_idx < len {
            self.current_index = Some(next_idx);
            self.current()
        } else if self.repeat == RepeatMode::All {
            self.current_index = Some(0);
            self.current()
        } else {
            None
        }
    }

    /// Goes to the previous track according to `repeat`.
    pub fn go_prev(&mut self) -> Option<&Track> {
        let len = self.items.len();
        if len == 0 {
            self.current_index = None;
            return None;
        }
        if self.repeat == RepeatMode::One {
            if self.current_index.is_none() {
                self.current_index = Some(0);
            }
            return self.current();
        }
        self.note_current();
        if self.shuffle && len > 1 {
            while let Some(id) = self.back.pop() {
                let Some(idx) = self.position_of(&id) else {
                    continue;
                };
                if Some(idx) == self.current_index {
                    continue;
                }
                // The song left behind comes next again.
                if let Some(cur) = self.current_id() {
                    self.heard.remove(&cur);
                    self.picked = Some(cur);
                }
                self.current_index = Some(idx);
                self.seen = Some(id);
                break;
            }
            return self.current();
        }
        let prev_idx = match self.current_index {
            Some(0) => {
                if self.repeat == RepeatMode::All {
                    len - 1
                } else {
                    0
                }
            }
            Some(i) => i - 1,
            None => 0,
        };
        self.current_index = Some(prev_idx);
        self.current()
    }
}

/// Point-in-time snapshot of playback state for UI rendering.
#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub status: PlaybackStatus,
    pub current_track: Option<Track>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f32,
    pub muted: bool,
    pub codec_label: String,
    pub buffered_secs: f64,
    pub underrun_count: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    /// Silent because the connection is gone; goes on by itself once it is back.
    pub waiting_for_network: bool,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            current_track: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume: 1.0,
            muted: false,
            codec_label: String::new(),
            buffered_secs: 0.0,
            underrun_count: 0,
            downloaded_bytes: 0,
            total_bytes: None,
            waiting_for_network: false,
        }
    }
}

/// Resolved audio stream URL and HTTP headers required for Range streaming.
#[derive(Debug, Clone)]
pub struct ResolvedAudioStream {
    pub url: String,
    pub is_opus: bool,
    pub ext_hint: String,
    pub codec_label: String,
    pub size: Option<u64>,
    pub headers: Vec<(String, String)>,
    pub source_label: String,
    pub duration_secs: Option<u64>,
}

/// Resolves a YouTube video ID to a direct playable audio stream URL.
pub trait AudioSourceResolver: Send + Sync {
    /// `quality` may be ignored by implementations that never run on mobile data.
    fn resolve(
        &self,
        video_id: &str,
        prefer_aac: bool,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String>;

    /// Re-resolves a stream URL after an HTTP 403 / expiration error.
    /// Implementations may prefer unauthenticated extraction to bypass
    /// cookie/PO-token 403 responses from YouTube CDN edge servers.
    fn resolve_for_retry(
        &self,
        video_id: &str,
        prefer_aac: bool,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        self.resolve(video_id, prefer_aac, quality)
    }

    /// Fetches what every resolve needs ahead of time, so the first track the
    /// user taps starts as fast as later ones. Blocks on the network.
    fn warm_up(&self) {}

    /// Updates the optional runtime cookie file used by external resolvers.
    /// Pure-Rust / mobile resolvers without cookie-file support may ignore this.
    fn set_cookie_path(&self, _path: Option<std::path::PathBuf>) {}
}

/// Formats seconds as `MM:SS` or `H:MM:SS`.
pub fn format_duration(secs: u64) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{}:{:02}:{:02}", hours, mins, rem)
    } else {
        format!("{:02}:{:02}", mins, rem)
    }
}

/// Search category filter matching YouTube Music / Lunar Music.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchFilter {
    #[default]
    All,
    Tracks,
    Videos,
    Albums,
    Artists,
    Playlists,
}

impl SearchFilter {
    pub fn all_variants() -> &'static [Self] {
        &[
            Self::All,
            Self::Tracks,
            Self::Videos,
            Self::Albums,
            Self::Artists,
            Self::Playlists,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "すべて",
            Self::Tracks => "曲",
            Self::Videos => "ビデオ",
            Self::Albums => "アルバム",
            Self::Artists => "アーティスト",
            Self::Playlists => "プレイリスト",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub subscriber_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummary {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    pub artist_id: Option<String>,
    pub year: Option<u16>,
    pub cover_url: Option<String>,
    pub album_type: String,
}

impl AlbumSummary {
    pub fn artists_display(&self) -> String {
        if self.artists.is_empty() {
            "Unknown Artist".to_string()
        } else {
            self.artists.join(", ")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub track_count: Option<u64>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchResultItem {
    Track(Track),
    Album(AlbumSummary),
    Artist(ArtistSummary),
    Playlist(PlaylistSummary),
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub filter: SearchFilter,
    pub items: Vec<SearchResultItem>,
}

/// Composed "All" search result: one full result set per category.
///
/// The YouTube Music main search page only returns small previews per shelf,
/// so the All view is assembled from parallel category searches instead.
#[derive(Debug, Clone, Default)]
pub struct SearchGroups {
    pub songs: Vec<Track>,
    pub videos: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub playlists: Vec<PlaylistSummary>,
}

#[derive(Debug, Clone, Default)]
pub struct HomeFeed {
    pub quick_picks: Vec<Track>,
    pub trending_tracks: Vec<Track>,
    pub new_albums: Vec<AlbumSummary>,
    pub top_artists: Vec<ArtistSummary>,
    pub chart_playlists: Vec<PlaylistSummary>,
}

#[derive(Debug, Clone)]
pub struct ArtistDetail {
    pub id: String,
    pub name: String,
    pub header_image_url: Option<String>,
    pub description: Option<String>,
    pub subscriber_count: Option<u64>,
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub playlists: Vec<PlaylistSummary>,
    pub similar_artists: Vec<ArtistSummary>,
}

#[derive(Debug, Clone)]
pub struct AlbumDetail {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    pub artist_id: Option<String>,
    pub year: Option<u16>,
    pub cover_url: Option<String>,
    pub description: Option<String>,
    pub album_type: String,
    pub tracks: Vec<Track>,
}

impl AlbumDetail {
    pub fn artists_display(&self) -> String {
        if self.artists.is_empty() {
            "Unknown Artist".to_string()
        } else {
            self.artists.join(", ")
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlaylistDetail {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub track_count: Option<u64>,
    pub thumbnail_url: Option<String>,
    pub tracks: Vec<Track>,
    /// What to ask for the tracks after these, and the visitor to ask as.
    pub more: Option<(String, Option<String>)>,
}

/// A single timestamped lyric line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_secs: f64,
    pub text: String,
}

/// Synced and/or plain lyrics payload.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LyricsData {
    pub synced: Vec<LyricLine>,
    pub plain: Vec<String>,
    pub source: Option<String>,
}

/// Parses LRC formatted synced lyrics (`[mm:ss.xx]` or `[mm:ss.xxx]`).
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        if rest.is_empty() {
            continue;
        }
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(secs) = parse_lrc_timestamp(tag) {
                timestamps.push(secs);
                rest = rest[close + 1..].trim_start();
            } else {
                // Metadata tag like [ar:Artist] or [ti:Title]
                if timestamps.is_empty() {
                    rest = "";
                }
                break;
            }
        }
        if timestamps.is_empty() {
            continue;
        }
        let text = if rest.is_empty() {
            "♪".to_string()
        } else {
            rest.to_string()
        };
        for time_secs in timestamps {
            out.push(LyricLine {
                time_secs,
                text: text.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    out
}

fn parse_lrc_timestamp(tag: &str) -> Option<f64> {
    let (min_str, sec_str) = tag.split_once(':')?;
    let mins: f64 = min_str.trim().parse().ok()?;
    let secs: f64 = sec_str.trim().parse().ok()?;
    if mins < 0.0 || secs < 0.0 {
        return None;
    }
    Some(mins * 60.0 + secs)
}

/// Returns the active lyric line index for `pos_secs` and per-track `offset_ms`.
///
/// Clicking a lyric line seeks to `line.time_secs + offset_secs`, so the active
/// line at `pos_secs` is the last line with `line.time_secs <= pos_secs - offset_secs`.
pub fn compute_active_lyric_index(
    lines: &[LyricLine],
    pos_secs: f64,
    offset_ms: i64,
) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let effective = pos_secs - (offset_ms as f64 / 1000.0);
    let mut active = None;
    for (i, line) in lines.iter().enumerate() {
        if line.time_secs <= effective + 0.05 {
            active = Some(i);
        } else {
            break;
        }
    }
    active
}

/// Time range filter for local listening statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatsRange {
    Days7,
    #[default]
    Days30,
    Days365,
    All,
}

impl StatsRange {
    pub fn all_variants() -> &'static [Self] {
        &[Self::Days7, Self::Days30, Self::Days365, Self::All]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Days7 => "今週",
            Self::Days30 => "今月",
            Self::Days365 => "今年",
            Self::All => "全期間",
        }
    }

    pub fn cutoff_epoch_secs(self, now_secs: i64) -> Option<i64> {
        match self {
            Self::Days7 => Some(now_secs - 7 * 86_400),
            Self::Days30 => Some(now_secs - 30 * 86_400),
            Self::Days365 => Some(now_secs - 365 * 86_400),
            Self::All => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopTrackStat {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: Option<String>,
    pub plays: u64,
    pub total_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopArtistStat {
    pub artist_name: String,
    pub artist_id: Option<String>,
    pub avatar_url: Option<String>,
    pub plays: u64,
    pub total_secs: u64,
    pub track_count: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ListeningStats {
    pub range: StatsRange,
    pub total_plays: u64,
    pub total_secs: u64,
    pub unique_tracks: u64,
    pub unique_artists: u64,
    pub streak_days: u64,
    pub peak_hour: Option<usize>,
    pub hourly_secs: [u64; 24],
    pub weekday_secs: [u64; 7],
    pub top_tracks: Vec<TopTrackStat>,
    pub top_artists: Vec<TopArtistStat>,
}

/// Formats listening duration in Japanese matching `LunarMusic` (`stats-page.js`).
pub fn format_listening_duration(secs: u64) -> String {
    if secs < 60 {
        return format!("{}秒", secs);
    }
    let total_min = secs / 60;
    let h = total_min / 60;
    let m = total_min % 60;
    if h == 0 {
        format!("{}分", m)
    } else if m > 0 {
        format!("{}時間 {}分", h, m)
    } else {
        format!("{}時間", h)
    }
}

/// Non-music segment returned by SponsorBlock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SponsorSegment {
    pub id: String,
    pub category: String,
    pub start: f64,
    pub end: f64,
}

/// Authenticated user's YouTube Music library data.
#[derive(Debug, Clone, Default)]
pub struct LibraryData {
    pub liked_songs: Vec<Track>,
    pub playlists: Vec<PlaylistSummary>,
    pub history: Vec<Track>,
    pub account_name: Option<String>,
}

/// State of an active or recent `yt-dlp` track download.
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadState {
    Idle,
    Downloading {
        video_id: String,
        title: String,
        progress_pct: f32,
    },
    Completed {
        title: String,
        path: String,
    },
    Error(String),
}

/// Validates an 11-character YouTube video ID (`[A-Za-z0-9_-]{11}`).
pub fn is_valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Customizable keyboard shortcut action definition matching `LunarMusic`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyActionDef {
    pub id: &'static str,
    pub label: &'static str,
    pub defaults: &'static [&'static str],
}

pub const KEY_ACTION_DEFS: &[KeyActionDef] = &[
    KeyActionDef {
        id: "toggle",
        label: "再生／一時停止",
        defaults: &["Space", "k"],
    },
    KeyActionDef {
        id: "seekBack",
        label: "5秒戻る",
        defaults: &["j", "ArrowLeft"],
    },
    KeyActionDef {
        id: "seekForward",
        label: "5秒進む",
        defaults: &["l", "ArrowRight"],
    },
    KeyActionDef {
        id: "volumeUp",
        label: "音量を上げる",
        defaults: &["ArrowUp"],
    },
    KeyActionDef {
        id: "volumeDown",
        label: "音量を下げる",
        defaults: &["ArrowDown"],
    },
    KeyActionDef {
        id: "mute",
        label: "ミュート切替",
        defaults: &["m"],
    },
    KeyActionDef {
        id: "next",
        label: "次の曲",
        defaults: &["n"],
    },
    KeyActionDef {
        id: "prev",
        label: "前の曲",
        defaults: &["p"],
    },
    KeyActionDef {
        id: "queue",
        label: "キューを開く",
        defaults: &["q"],
    },
    KeyActionDef {
        id: "lyrics",
        label: "歌詞を開く",
        defaults: &["y"],
    },
    KeyActionDef {
        id: "expanded",
        label: "拡大プレイヤー切替",
        defaults: &["f"],
    },
    KeyActionDef {
        id: "theater",
        label: "シアターモード切替",
        defaults: &["t"],
    },
    KeyActionDef {
        id: "abLoop",
        label: "A-Bリピート切替",
        defaults: &[],
    },
    KeyActionDef {
        id: "share",
        label: "リンクをコピー",
        defaults: &[],
    },
    KeyActionDef {
        id: "search",
        label: "検索にフォーカス",
        defaults: &["/"],
    },
    KeyActionDef {
        id: "shortcuts",
        label: "ショートカット一覧",
        defaults: &["?"],
    },
];

/// Returns the effective key bindings for `id` (custom if present, else defaults).
/// Note: an explicit empty vec in `custom` means cleared (unbound).
pub fn effective_key_bindings(custom: &BTreeMap<String, Vec<String>>, id: &str) -> Vec<String> {
    if let Some(v) = custom.get(id) {
        return v.clone();
    }
    KEY_ACTION_DEFS
        .iter()
        .find(|a| a.id == id)
        .map(|a| a.defaults.iter().map(|s| (*s).to_string()).collect())
        .unwrap_or_default()
}

/// Formats a key descriptor for display in `<kbd>` pills.
pub fn display_key_label(desc: &str) -> String {
    if desc.chars().count() == 1 {
        desc.to_uppercase()
    } else {
        desc.to_string()
    }
}

/// Assigns `descriptor` to `action_id`, removing any conflicting binding from other actions.
pub fn assign_key_binding(
    custom: &mut BTreeMap<String, Vec<String>>,
    action_id: &str,
    descriptor: &str,
) {
    for def in KEY_ACTION_DEFS {
        if def.id == action_id {
            continue;
        }
        let current = effective_key_bindings(custom, def.id);
        if current.iter().any(|k| k == descriptor) {
            let filtered: Vec<String> = current.into_iter().filter(|k| k != descriptor).collect();
            custom.insert(def.id.to_string(), filtered);
        }
    }
    custom.insert(action_id.to_string(), vec![descriptor.to_string()]);
}

/// Resets a single action's keybinding back to its default.
pub fn reset_key_binding(custom: &mut BTreeMap<String, Vec<String>>, action_id: &str) {
    custom.remove(action_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_duration_formats_minutes_and_hours() {
        assert_eq!(format_duration(0), "00:00");
        assert_eq!(format_duration(65), "01:05");
        assert_eq!(format_duration(3661), "1:01:01");
    }

    fn dummy_track(id: &str) -> Track {
        Track {
            id: id.to_string(),
            title: format!("Title {}", id),
            artists: vec!["Artist".to_string()],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(180),
            thumbnail_url: None,
        }
    }

    #[test]
    fn queue_play_now_preserves_play_next_and_reorders() {
        let mut q = QueueState::new();
        q.play_now_preserving_next(dummy_track("a"));
        q.play_next(dummy_track("b"));
        q.enqueue_end(dummy_track("c"));
        assert_eq!(
            q.items.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        assert_eq!(q.current_index, Some(0));
        assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("b"));

        // Move "c" (2) to index 0 (before current "a")
        assert!(q.move_item(2, 0));
        assert_eq!(
            q.items.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["c", "a", "b"]
        );
        assert_eq!(q.current().map(|t| t.id.as_str()), Some("a"));

        // Move "a" (1) to 2
        assert!(q.move_item(1, 2));
        assert_eq!(q.current_index, Some(2));
        assert_eq!(q.current().map(|t| t.id.as_str()), Some("a"));
    }

    #[test]
    fn queue_remove_and_repeat_modes() {
        let mut q = QueueState::new();
        q.enqueue_end(dummy_track("a"));
        q.enqueue_end(dummy_track("b"));
        q.enqueue_end(dummy_track("c"));
        q.jump_to(1);

        // Removing before current shifts current_index left
        let (removed_cur, next) = q.remove(0);
        assert!(!removed_cur);
        assert!(next.is_none());
        assert_eq!(q.current().map(|t| t.id.as_str()), Some("b"));

        // Removing current advances to replacement at same index
        let (removed_cur, next) = q.remove(0);
        assert!(removed_cur);
        assert_eq!(next.as_ref().map(|t| t.id.as_str()), Some("c"));
        assert_eq!(q.current().map(|t| t.id.as_str()), Some("c"));

        // Repeat::Off at end returns None
        assert!(q.advance_next().is_none());
        assert!(q.peek_next().is_none());

        // Repeat::All wraps
        q.repeat = RepeatMode::All;
        assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("c"));
        assert_eq!(q.advance_next().map(|t| t.id.as_str()), Some("c"));

        // Repeat::One stays on current
        q.repeat = RepeatMode::One;
        assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("c"));
        assert_eq!(q.advance_next().map(|t| t.id.as_str()), Some("c"));

        // clear_upcoming keeps current
        q.enqueue_end(dummy_track("d"));
        q.clear_upcoming();
        assert_eq!(q.items.len(), 1);
    }

    #[test]
    fn parse_lrc_and_compute_active_line() {
        let raw = "[ti:Song]\n[00:10.50]First line\n[00:20.00][00:35.00]Repeated chorus\n";
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 3);
        assert!((lines[0].time_secs - 10.5).abs() < 1e-6);
        assert_eq!(lines[0].text, "First line");
        assert!((lines[1].time_secs - 20.0).abs() < 1e-6);
        assert!((lines[2].time_secs - 35.0).abs() < 1e-6);

        assert_eq!(compute_active_lyric_index(&lines, 5.0, 0), None);
        assert_eq!(compute_active_lyric_index(&lines, 12.0, 0), Some(0));
        // +2500ms offset delays lyrics by 2.5s -> at 12.0s, effective = 9.5s (<10.5)
        assert_eq!(compute_active_lyric_index(&lines, 12.0, 2500), None);
        assert_eq!(compute_active_lyric_index(&lines, 21.0, 0), Some(1));
    }

    #[test]
    fn listening_duration_formatting_and_replace_queue() {
        assert_eq!(format_listening_duration(45), "45秒");
        assert_eq!(format_listening_duration(125), "2分");
        assert_eq!(format_listening_duration(3600), "1時間");
        assert_eq!(format_listening_duration(3720), "1時間 2分");

        let mut q = QueueState::new();
        let tracks = vec![dummy_track("1"), dummy_track("2"), dummy_track("3")];
        let cur = q.replace_with_tracks(tracks, 1, false).unwrap();
        assert_eq!(cur.id, "2");
        assert_eq!(q.current_index, Some(1));
    }

    #[test]
    fn video_id_validation() {
        assert!(is_valid_video_id("dQw4w9WgXcQ"));
        assert!(is_valid_video_id("a_B-1234567"));
        assert!(!is_valid_video_id("short"));
        assert!(!is_valid_video_id("toolong12345"));
        assert!(!is_valid_video_id("bad!char123"));
    }

    #[test]
    fn keybindings_defaults_assign_conflict_and_roundtrip() {
        let mut custom = BTreeMap::new();
        assert_eq!(
            effective_key_bindings(&custom, "toggle"),
            vec!["Space".to_string(), "k".to_string()]
        );
        assert_eq!(display_key_label("k"), "K");
        assert_eq!(display_key_label("Space"), "Space");

        // Rebind "abLoop" to "k": should remove "k" from "toggle"
        assign_key_binding(&mut custom, "abLoop", "k");
        assert_eq!(
            effective_key_bindings(&custom, "abLoop"),
            vec!["k".to_string()]
        );
        assert_eq!(
            effective_key_bindings(&custom, "toggle"),
            vec!["Space".to_string()]
        );

        reset_key_binding(&mut custom, "abLoop");
        assert!(effective_key_bindings(&custom, "abLoop").is_empty());
    }

    #[test]
    fn app_settings_new_ui_defaults() {
        let def = AppSettings::default();
        assert!(!def.expand_player_actions);
        assert!((def.window_opacity - 1.0).abs() < f32::EPSILON);
    }

    fn queue_of(n: usize) -> QueueState {
        let mut q = QueueState::new();
        for i in 0..n {
            q.enqueue_end(Track {
                id: format!("t{i}"),
                title: String::new(),
                artists: Vec::new(),
                artist_id: None,
                album: None,
                album_id: None,
                duration_secs: None,
                thumbnail_url: None,
            });
        }
        q.current_index = Some(0);
        q
    }

    #[test]
    fn shuffle_plays_every_song_once_then_ends() {
        let mut q = queue_of(30);
        q.set_shuffle(true);
        let mut heard = vec!["t0".to_string()];
        loop {
            let ahead = q.peek_next().map(|t| t.id.clone());
            let next = q.advance_next().map(|t| t.id.clone());
            assert_eq!(ahead, next, "what is loaded ahead is what plays");
            let Some(id) = next else { break };
            heard.push(id);
        }
        assert_eq!(heard.len(), 30);
        let unique: std::collections::HashSet<_> = heard.iter().collect();
        assert_eq!(unique.len(), 30);
        assert!(
            q.advance_next().is_none(),
            "asked again, it stays at the end"
        );

        // Choosing a song by hand afterwards starts a new round.
        q.current_index = q.current_index.map(|i| (i + 3) % 30);
        assert!(q.peek_next().is_some());
        // With repeat, the rounds follow each other.
        let mut q = queue_of(5);
        q.set_shuffle(true);
        q.repeat = RepeatMode::All;
        for _ in 0..40 {
            let before = q.current().unwrap().id.clone();
            assert_ne!(q.advance_next().unwrap().id, before);
        }
    }

    #[test]
    fn shuffle_goes_back_to_what_was_played() {
        let mut q = queue_of(20);
        q.set_shuffle(true);
        let a = q.advance_next().unwrap().id.clone();
        let b = q.advance_next().unwrap().id.clone();
        // A jump made by picking a song in the list counts too.
        let mut c = q.items.iter().map(|t| t.id.clone());
        let c = c.find(|id| *id != a && *id != b && id != "t0").unwrap();
        q.current_index = q.position_of(&c);
        q.peek_next();
        assert_eq!(q.go_prev().unwrap().id, b);
        assert_eq!(q.go_prev().unwrap().id, a);
        assert_eq!(q.go_prev().unwrap().id, "t0");
        assert_eq!(q.go_prev().unwrap().id, "t0");
        assert_eq!(q.advance_next().unwrap().id, a);
    }
}
