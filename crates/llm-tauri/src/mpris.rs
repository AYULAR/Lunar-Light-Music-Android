//! Minimal MPRIS D-Bus player service (Linux media keys / desktop widgets).
//!
//! Wayland has no X11-style global grabs for media keys; the compositor
//! routes them to the MPRIS player on the session bus, so this is the
//! correct Linux integration (the global-shortcut plugin covers
//! Windows/macOS/X11). Property getters read live engine state on each
//! call; [`serve`] announces what changed, since widgets keep what they read.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use llm_api::ApiCommand;
use llm_core::{PlaybackStatus, RepeatMode};

use zbus::object_server::SignalEmitter;

use crate::state::TauriAppState;

pub struct MprisPlayer {
    state: Arc<TauriAppState>,
}

fn track_object_path(track_id: &str) -> String {
    let mut object_id: String = track_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if object_id.is_empty() {
        object_id.push('_');
    }
    format!("/org/mpris/MediaPlayer2/track/{object_id}")
}

impl MprisPlayer {
    fn snapshot(&self) -> llm_core::PlaybackSnapshot {
        self.state.engine.snapshot()
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn play(&self) {
        self.state.handle_api_command(ApiCommand::Play);
    }

    fn pause(&self) {
        self.state.handle_api_command(ApiCommand::Pause);
    }

    fn play_pause(&self) {
        self.state.handle_api_command(ApiCommand::TogglePlay);
    }

    fn stop(&self) {
        self.state.engine.set_paused(true);
        // Not `seek_to`, which would start a finished song again.
        self.state.engine.seek(0.0);
    }

    fn next(&self) {
        self.state.handle_api_command(ApiCommand::Next);
    }

    fn previous(&self) {
        if self.snapshot().position_secs > 3.0 {
            self.state.seek_to(0.0);
        } else {
            self.state.handle_api_command(ApiCommand::Previous);
        }
    }

    fn seek(&self, offset_us: i64) {
        let pos = self.snapshot().position_secs + offset_us as f64 / 1_000_000.0;
        self.state.seek_to(pos.max(0.0));
    }

    fn set_position(&self, track_id: zbus::zvariant::ObjectPath<'_>, position_us: i64) {
        if position_us < 0 {
            return;
        }
        let snap = self.snapshot();
        let Some(track) = snap.current_track else {
            return;
        };
        let expected = track_object_path(&track.id);
        if track_id.as_str() != expected {
            return;
        }
        self.state
            .seek_to((position_us as f64 / 1_000_000.0).max(0.0));
    }

    #[zbus(property)]
    fn playback_status(&self) -> &'static str {
        let snap = self.snapshot();
        match snap.status {
            PlaybackStatus::Playing => "Playing",
            PlaybackStatus::Loading if !self.state.engine.is_paused_intent() => "Playing",
            PlaybackStatus::Paused | PlaybackStatus::Loading => "Paused",
            PlaybackStatus::Ended | PlaybackStatus::Idle | PlaybackStatus::Error(_) => "Stopped",
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, zbus::zvariant::Value<'_>> {
        let mut map = HashMap::new();
        let snap = self.snapshot();
        let Some(track) = snap.current_track else {
            return map;
        };
        if let Ok(path) = zbus::zvariant::ObjectPath::try_from(track_object_path(&track.id)) {
            map.insert("mpris:trackid", zbus::zvariant::Value::ObjectPath(path));
        }
        if snap.duration_secs > 0.0 {
            map.insert(
                "mpris:length",
                zbus::zvariant::Value::I64((snap.duration_secs * 1_000_000.0) as i64),
            );
        }
        map.insert(
            "xesam:title",
            zbus::zvariant::Value::Str(zbus::zvariant::Str::from(track.title.clone())),
        );
        if !track.artists.is_empty() {
            map.insert(
                "xesam:artist",
                zbus::zvariant::Value::new(track.artists.clone()),
            );
        }
        if let Some(album) = &track.album {
            if !album.is_empty() {
                map.insert(
                    "xesam:album",
                    zbus::zvariant::Value::Str(zbus::zvariant::Str::from(album.clone())),
                );
            }
        }
        if let Some(thumb) = &track.thumbnail_url {
            if !thumb.is_empty() {
                map.insert(
                    "mpris:artUrl",
                    zbus::zvariant::Value::Str(zbus::zvariant::Str::from(thumb.clone())),
                );
            }
        }
        map
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        (self.snapshot().position_secs * 1_000_000.0) as i64
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.snapshot().volume as f64
    }

    #[zbus(property)]
    async fn set_volume(&self, volume: f64) {
        if !volume.is_finite() {
            return;
        }
        let v = volume.clamp(0.0, 1.0) as f32;
        self.state.handle_api_command(ApiCommand::SetVolume(v));
    }

    #[zbus(property)]
    fn loop_status(&self) -> &'static str {
        let g = self.state.inner.lock().unwrap();
        match g.queue.repeat {
            RepeatMode::Off => "None",
            RepeatMode::All => "Playlist",
            RepeatMode::One => "Track",
        }
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.inner.lock().unwrap().queue.shuffle
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub struct MprisRoot {
    app: tauri::AppHandle,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl MprisRoot {
    fn raise(&self) {
        use tauri::Manager;
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    fn quit(&self) {
        // Deliberately a no-op: accidental media-key quits lose playback.
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn identity(&self) -> &'static str {
        "Lunar Light Music"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<&'static str> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<&'static str> {
        Vec::new()
    }
}

/// Serves the MPRIS interfaces on the session bus until the task is aborted.
pub async fn serve(app: tauri::AppHandle, state: Arc<TauriAppState>) {
    let player = MprisPlayer { state };
    let root = MprisRoot { app };
    let builder = match zbus::connection::Builder::session() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[llm] MPRIS session bus unavailable: {}", e);
            return;
        }
    };
    let builder = match builder.name("org.mpris.MediaPlayer2.lunarlightmusic") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[llm] MPRIS registration failed: {}", e);
            return;
        }
    };
    let builder = match builder.serve_at("/org/mpris/MediaPlayer2", player) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[llm] MPRIS registration failed: {}", e);
            return;
        }
    };
    let builder = match builder.serve_at("/org/mpris/MediaPlayer2", root) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[llm] MPRIS registration failed: {}", e);
            return;
        }
    };
    let conn = match builder.build().await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[llm] MPRIS registration failed: {}", e);
            return;
        }
    };
    eprintln!("[llm] MPRIS player registered");
    if let Err(e) = announce_changes(&conn).await {
        eprintln!("[llm] MPRIS updates stopped: {}", e);
        // The getters go on answering.
        std::future::pending::<()>().await;
    }
}

/// How far playback may be from where it was expected before that counts as a seek.
const SEEK_TOLERANCE_SECS: f64 = 1.5;

/// Tells the bus what changed since the last look, until an error.
async fn announce_changes(conn: &zbus::Connection) -> zbus::Result<()> {
    let iface = conn
        .object_server()
        .interface::<_, MprisPlayer>("/org/mpris/MediaPlayer2")
        .await?;
    let emitter = iface.signal_emitter();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut last: Option<Announced> = None;
    let mut position = (0.0, Instant::now());
    loop {
        tick.tick().await;
        let player = iface.get().await;
        let snap = player.snapshot();
        let speed = f64::from(player.state.inner.lock().unwrap().settings.playback_speed);
        let now = Announced {
            status: player.playback_status(),
            track: snap.current_track,
            length: snap.duration_secs.round() as i64,
            volume: snap.volume,
            loop_status: player.loop_status(),
            shuffle: player.shuffle(),
        };
        let expected = if now.status == "Playing" {
            position.0 + position.1.elapsed().as_secs_f64() * speed
        } else {
            position.0
        };
        position = (snap.position_secs, Instant::now());
        let Some(before) = last.replace(now) else {
            continue;
        };
        let now = last.as_ref().unwrap();
        if before.status != now.status {
            player.playback_status_changed(emitter).await?;
        }
        let same_song = before.track.as_ref().map(|t| &t.id) == now.track.as_ref().map(|t| &t.id);
        if before.track != now.track || before.length != now.length {
            player.metadata_changed(emitter).await?;
        }
        if before.volume != now.volume {
            player.volume_changed(emitter).await?;
        }
        if before.loop_status != now.loop_status {
            player.loop_status_changed(emitter).await?;
        }
        if before.shuffle != now.shuffle {
            player.shuffle_changed(emitter).await?;
        }
        if same_song && (snap.position_secs - expected).abs() > SEEK_TOLERANCE_SECS {
            MprisPlayer::seeked(emitter, (snap.position_secs * 1_000_000.0) as i64).await?;
        }
    }
}

/// What the bus was last told.
struct Announced {
    status: &'static str,
    track: Option<llm_core::Track>,
    length: i64,
    volume: f32,
    loop_status: &'static str,
    shuffle: bool,
}
