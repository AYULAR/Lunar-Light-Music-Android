use std::fs;
use std::path::PathBuf;

use llm_core::{RepeatMode, Track};
use serde::{Deserialize, Serialize};

use crate::cache::atomic_write;

pub const MAX_SAVED_QUEUE_ITEMS: usize = 500;

/// Persisted snapshot of the last playback session for restoring on launch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPlaybackState {
    pub track: Track,
    pub position_secs: f64,
    pub duration_secs: f64,
    #[serde(default)]
    pub queue: Vec<Track>,
    #[serde(default)]
    pub queue_index: Option<usize>,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: RepeatMode,
    #[serde(default)]
    pub playlist_id: Option<String>,
    /// The songs of the queue nobody chose.
    #[serde(default)]
    pub automatic: Vec<String>,
    #[serde(default)]
    pub saved_at: i64,
}

/// JSON-backed playback state store (`~/.config/lunar-light-music/playback-state.json`).
#[derive(Debug, Clone)]
pub struct PlaybackStateStore {
    path: PathBuf,
}

impl PlaybackStateStore {
    pub fn new_default() -> Result<Self, String> {
        if let Ok(override_path) = std::env::var("LLM_PLAYBACK_STATE_PATH") {
            let trimmed = override_path.trim();
            if !trimmed.is_empty() {
                return Ok(Self::with_path(PathBuf::from(trimmed)));
            }
        }
        let base = dirs::config_dir()
            .ok_or_else(|| "Could not determine system config directory".to_string())?;
        Ok(Self::with_path(
            base.join("lunar-light-music").join("playback-state.json"),
        ))
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Option<SavedPlaybackState> {
        let raw = fs::read_to_string(&self.path).ok()?;
        let state: SavedPlaybackState = serde_json::from_str(&raw).ok()?;
        if state.track.id.trim().is_empty() {
            return None;
        }
        Some(state)
    }

    pub fn save(&self, state: &SavedPlaybackState) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir {:?}: {}", parent, e))?;
        }
        let mut trimmed = state.clone();
        if trimmed.queue.len() > MAX_SAVED_QUEUE_ITEMS {
            trimmed.queue.truncate(MAX_SAVED_QUEUE_ITEMS);
            if let Some(idx) = trimmed.queue_index {
                if idx >= trimmed.queue.len() {
                    trimmed.queue_index = None;
                }
            }
        }
        let json = serde_json::to_vec_pretty(&trimmed)
            .map_err(|e| format!("Failed to serialize playback state: {}", e))?;
        atomic_write(&self.path, &json)
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(id: &str) -> Track {
        Track {
            id: id.into(),
            title: format!("Title {}", id),
            artists: vec!["Artist".into()],
            artist_id: Some("UC123".into()),
            album: Some("Album".into()),
            album_id: None,
            duration_secs: Some(210),
            thumbnail_url: Some("https://example.com/t.jpg".into()),
        }
    }

    #[test]
    fn playback_state_roundtrip_and_queue_cap() {
        let path = std::env::temp_dir().join(format!(
            "llm-playback-state-test-{}.json",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let store = PlaybackStateStore::with_path(path.clone());
        assert!(store.load().is_none());

        let queue: Vec<Track> = (0..(MAX_SAVED_QUEUE_ITEMS + 25))
            .map(|i| mk_track(&format!("v{}", i)))
            .collect();
        let saved = SavedPlaybackState {
            track: mk_track("v3"),
            position_secs: 62.5,
            duration_secs: 210.0,
            queue,
            queue_index: Some(3),
            shuffle: true,
            repeat: RepeatMode::All,
            playlist_id: Some("PL123".into()),
            automatic: vec!["v4".into()],
            saved_at: 1_700_000_000,
        };
        store.save(&saved).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded.track.id, "v3");
        assert!((loaded.position_secs - 62.5).abs() < 0.001);
        assert_eq!(loaded.queue.len(), MAX_SAVED_QUEUE_ITEMS);
        assert_eq!(loaded.queue_index, Some(3));
        assert!(loaded.shuffle);
        assert_eq!(loaded.repeat, RepeatMode::All);
        assert_eq!(loaded.playlist_id.as_deref(), Some("PL123"));
        assert_eq!(loaded.automatic, ["v4"]);

        store.clear();
        assert!(store.load().is_none());
    }
}
