//! Lyrics kept on disk, and fetched while a song plays so that they are there when
//! the lyrics are opened. Android only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use llm_core::{is_valid_video_id, Track};
use serde_json::Value;

use crate::state::TauriAppState;

const KEEP: usize = 500;
/// Lyrics without times are asked for again after this long: timed ones may exist by then.
const PLAIN_TTL: Duration = Duration::from_secs(7 * 24 * 3600);

pub struct LyricsCache {
    dir: PathBuf,
    /// Lyrics found without the user's help.
    found: PathBuf,
    /// One lock per song being fetched, so that it is asked for once.
    busy: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl LyricsCache {
    pub fn new(dir: PathBuf) -> Self {
        let found = dir.join("found");
        if std::fs::create_dir_all(&found).is_ok() {
            // Up to 0.2.10 these were kept in `dir` itself, some of them for the wrong song.
            for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if old.path().is_file() {
                    let _ = std::fs::remove_file(old.path());
                }
            }
        }
        Self {
            dir,
            found,
            busy: Mutex::new(HashMap::new()),
        }
    }

    fn path(&self, id: &str) -> Option<PathBuf> {
        is_valid_video_id(id).then(|| self.found.join(format!("{id}.json")))
    }

    /// Lyrics the user chose for this song. They come first and are never dropped.
    fn picked_path(&self, id: &str) -> Option<PathBuf> {
        is_valid_video_id(id).then(|| self.dir.join("picked").join(format!("{id}.json")))
    }

    pub fn pick(&self, id: &str, value: &Value) -> Result<(), String> {
        let path = self.picked_path(id).ok_or("この曲には保存できません")?;
        std::fs::create_dir_all(self.dir.join("picked")).map_err(|e| e.to_string())?;
        write_whole(&path, value).map_err(|e| e.to_string())
    }

    pub fn get(&self, id: &str) -> Option<Value> {
        if let Some(picked) = std::fs::read(self.picked_path(id)?)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
        {
            return Some(picked);
        }
        let path = self.path(id)?;
        let value: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        if value.get("synced").is_none() {
            let saved = std::fs::metadata(&path).ok()?.modified().ok()?;
            if saved.elapsed().unwrap_or_default() > PLAIN_TTL {
                return None;
            }
        }
        Some(value)
    }

    pub fn put(&self, id: &str, value: &Value) {
        let Some(path) = self.path(id) else { return };
        let _ = write_whole(&path, value);
        self.drop_oldest();
    }

    fn drop_oldest(&self) {
        let Ok(entries) = std::fs::read_dir(&self.found) else {
            return;
        };
        let mut files: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if files.len() <= KEEP {
            return;
        }
        files.sort();
        for (_, path) in &files[..files.len() - KEEP] {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The stored lyrics, or what `fetch` finds, which is stored when it is `ok`.
    pub async fn get_or_fetch<F>(&self, id: &str, fetch: F) -> Value
    where
        F: std::future::Future<Output = Value>,
    {
        let lock = Arc::clone(self.busy.lock().unwrap().entry(id.to_string()).or_default());
        let _guard = lock.lock().await;
        let value = match self.get(id) {
            Some(found) => found,
            None => {
                let value = fetch.await;
                if value["ok"] == true {
                    self.put(id, &value);
                }
                value
            }
        };
        self.busy.lock().unwrap().remove(id);
        value
    }
}

/// Written aside first, so that a killed app leaves no half file.
fn write_whole(path: &Path, value: &Value) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, value.to_string())?;
    std::fs::rename(&tmp, path)
}

/// Decides when the playing song's lyrics are fetched ahead.
#[derive(Default)]
pub struct LyricsAhead {
    done_for: String,
}

impl LyricsAhead {
    /// Skipped songs are left alone: only one that has played for a few seconds counts.
    const AFTER_SECS: f64 = 5.0;

    pub fn tick(
        &mut self,
        state: &Arc<TauriAppState>,
        track: Option<&Track>,
        playing: bool,
        position_secs: f64,
        duration_secs: f64,
    ) {
        let Some(track) = track.filter(|t| playing && t.id != self.done_for) else {
            return;
        };
        if position_secs < Self::AFTER_SECS {
            return;
        }
        self.done_for = track.id.clone();
        if !is_valid_video_id(&track.id) {
            return;
        }
        let state = Arc::clone(state);
        let (id, title) = (track.id.clone(), track.title.clone());
        let artist = track.artists.join(", ");
        state.rt.clone().spawn(async move {
            crate::commands::lyrics_for(&state, &id, &title, &artist, duration_secs).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn found_lyrics_are_fetched_once_and_misses_again() {
        let dir = std::env::temp_dir().join(format!("llm-lyrics-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = LyricsCache::new(dir.clone());
        let id = "dQw4w9WgXcQ";
        let miss = cache
            .get_or_fetch(id, async { json!({ "ok": false }) })
            .await;
        assert_eq!(miss["ok"], false);
        assert!(cache.get(id).is_none());
        let found = json!({ "ok": true, "synced": [{ "t": 1.0, "text": "a" }], "lines": ["a"] });
        cache.get_or_fetch(id, async { found.clone() }).await;
        let again = cache
            .get_or_fetch(id, async { panic!("fetched twice") })
            .await;
        assert_eq!(again, found);
        assert!(cache.busy.lock().unwrap().is_empty());
        let chosen = json!({ "ok": true, "lines": ["mine"] });
        cache.pick(id, &chosen).unwrap();
        cache.put(id, &found);
        assert_eq!(cache.get(id), Some(chosen));
        assert!(cache.pick("../evil", &found).is_err());
        std::fs::remove_dir_all(dir.join("picked")).unwrap();
        cache.put("../evil", &found);
        assert_eq!(std::fs::read_dir(dir.join("found")).unwrap().count(), 1);
        std::fs::write(dir.join("old.json"), "{}").unwrap();
        LyricsCache::new(dir.clone());
        assert!(!dir.join("old.json").exists());
        assert_eq!(cache.get(id), Some(found));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
