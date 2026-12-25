use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use serde::{Deserialize, Serialize};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:016x}", hash)
}

/// Metadata stored alongside each cached audio file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedAudioMeta {
    pub codec_label: String,
    pub is_opus: bool,
    pub ext_hint: String,
    pub size: u64,
    pub last_accessed_ms: u64,
    /// Fetched on mobile data at reduced quality; replaced when better is wanted.
    #[serde(default)]
    pub low_quality: bool,
}

/// A valid disk cache hit for an audio track.
#[derive(Debug, Clone)]
pub struct CachedAudioEntry {
    pub path: PathBuf,
    pub meta: CachedAudioMeta,
}

/// Summary statistics for the disk cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub entries: usize,
    pub total_bytes: u64,
}

/// Capacity-bounded disk LRU cache for decoded/streamed audio files.
pub struct DiskLruCache {
    dir: PathBuf,
    max_bytes: AtomicU64,
    lock: Mutex<()>,
}

impl DiskLruCache {
    /// Creates a cache in the user's cache directory (`lunar-light-music/audio`).
    pub fn new_default(max_bytes: u64) -> Result<Self, String> {
        let base = dirs::cache_dir()
            .ok_or_else(|| "Could not determine system cache directory".to_string())?;
        Self::with_dir(base.join("lunar-light-music").join("audio"), max_bytes)
    }

    /// Creates a cache backed by `dir` with capacity `max_bytes`.
    pub fn with_dir(dir: PathBuf, max_bytes: u64) -> Result<Self, String> {
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create audio cache dir {:?}: {}", dir, e))?;
        Ok(Self {
            dir,
            max_bytes: AtomicU64::new(max_bytes),
            lock: Mutex::new(()),
        })
    }

    /// Returns the current capacity limit in bytes (`0` means unbounded).
    pub fn max_bytes(&self) -> u64 {
        self.max_bytes.load(Ordering::Relaxed)
    }

    /// Updates the capacity limit in bytes and immediately evicts oldest entries if over budget.
    pub fn set_max_bytes(&self, max_bytes: u64) {
        self.max_bytes.store(max_bytes, Ordering::Relaxed);
        let _guard = self.lock.lock().unwrap();
        self.evict_if_needed_locked();
    }

    fn meta_path(&self, safe_id: &str) -> PathBuf {
        self.dir.join(format!("{}.meta.json", safe_id))
    }

    fn data_path(&self, safe_id: &str, ext_hint: &str) -> PathBuf {
        let ext: String = ext_hint
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        let ext = if ext.is_empty() { "bin" } else { ext.as_str() };
        self.dir.join(format!("{}.{}", safe_id, ext))
    }

    /// Returns `true` if `video_id` has a valid non-empty cached entry.
    pub fn contains(&self, video_id: &str) -> bool {
        self.peek(video_id).is_some()
    }

    /// Metadata of a valid cached entry, without counting as an access.
    pub fn peek(&self, video_id: &str) -> Option<CachedAudioMeta> {
        let _guard = self.lock.lock().unwrap();
        let safe_id = sanitize_id(video_id);
        let raw = fs::read_to_string(self.meta_path(&safe_id)).ok()?;
        let meta: CachedAudioMeta = serde_json::from_str(&raw).ok()?;
        let file = fs::metadata(self.data_path(&safe_id, &meta.ext_hint)).ok()?;
        (file.is_file() && file.len() > 0).then_some(meta)
    }

    /// Looks up `video_id` and updates its `last_accessed_ms` timestamp on hit.
    pub fn get(&self, video_id: &str) -> Option<CachedAudioEntry> {
        let _guard = self.lock.lock().unwrap();
        let safe_id = sanitize_id(video_id);
        let meta_path = self.meta_path(&safe_id);
        let raw = fs::read_to_string(&meta_path).ok()?;
        let mut meta: CachedAudioMeta = serde_json::from_str(&raw).ok()?;
        let data_path = self.data_path(&safe_id, &meta.ext_hint);
        let file_meta = fs::metadata(&data_path).ok()?;
        if !file_meta.is_file() || file_meta.len() == 0 {
            return None;
        }
        meta.last_accessed_ms = now_ms();
        if let Ok(json) = serde_json::to_string(&meta) {
            let _ = atomic_write(&meta_path, json.as_bytes());
        }
        Some(CachedAudioEntry {
            path: data_path,
            meta,
        })
    }

    /// Writes `data` and `meta` atomically to disk and evicts oldest entries if over capacity.
    pub fn put(
        &self,
        video_id: &str,
        data: &[u8],
        mut meta: CachedAudioMeta,
    ) -> Result<PathBuf, String> {
        if data.is_empty() {
            return Err("Refusing to cache empty audio buffer".to_string());
        }
        let _guard = self.lock.lock().unwrap();
        let safe_id = sanitize_id(video_id);
        let data_path = self.data_path(&safe_id, &meta.ext_hint);
        let meta_path = self.meta_path(&safe_id);

        // Remove any old data file if the codec/extension changed for this video_id.
        if let Ok(raw) = fs::read_to_string(&meta_path) {
            if let Ok(old_meta) = serde_json::from_str::<CachedAudioMeta>(&raw) {
                let old_path = self.data_path(&safe_id, &old_meta.ext_hint);
                if old_path != data_path {
                    let _ = fs::remove_file(old_path);
                }
            }
        }

        meta.size = data.len() as u64;
        if meta.last_accessed_ms == 0 {
            meta.last_accessed_ms = now_ms();
        }

        atomic_write(&data_path, data)?;
        let json = serde_json::to_vec(&meta)
            .map_err(|e| format!("Failed to serialize cache metadata: {}", e))?;
        atomic_write(&meta_path, &json)?;

        self.evict_if_needed_locked();
        Ok(data_path)
    }

    /// Returns the number of cached tracks and total bytes on disk.
    pub fn stats(&self) -> CacheStats {
        let _guard = self.lock.lock().unwrap();
        let entries = self.collect_entries_locked();
        let total_bytes = entries.iter().map(|(_, _, sz)| *sz).sum();
        CacheStats {
            entries: entries.len(),
            total_bytes,
        }
    }

    /// Removes all cached audio files and metadata.
    pub fn clear(&self) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        let rd = fs::read_dir(&self.dir)
            .map_err(|e| format!("Failed to read cache dir {:?}: {}", self.dir, e))?;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    fn collect_entries_locked(&self) -> Vec<(PathBuf, u64, u64)> {
        let mut items = Vec::new();
        let Ok(rd) = fs::read_dir(&self.dir) else {
            return items;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.ends_with(".meta.json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<CachedAudioMeta>(&raw) else {
                continue;
            };
            let safe_id = name.trim_end_matches(".meta.json");
            let data_path = self.data_path(safe_id, &meta.ext_hint);
            let sz = fs::metadata(&data_path).map(|m| m.len()).unwrap_or(0);
            if sz == 0 {
                let _ = fs::remove_file(&path);
                let _ = fs::remove_file(&data_path);
                continue;
            }
            items.push((path, meta.last_accessed_ms, sz));
        }
        items
    }

    fn evict_if_needed_locked(&self) {
        let max_bytes = self.max_bytes.load(Ordering::Relaxed);
        if max_bytes == 0 {
            return;
        }
        let mut entries = self.collect_entries_locked();
        let mut total: u64 = entries.iter().map(|(_, _, sz)| *sz).sum();
        if total <= max_bytes {
            return;
        }
        entries.sort_by_key(|(_, ts, _)| *ts);
        for (meta_path, _, sz) in entries {
            if total <= max_bytes {
                break;
            }
            if let Some(name) = meta_path.file_name().and_then(|n| n.to_str()) {
                let safe_id = name.trim_end_matches(".meta.json");
                if let Ok(raw) = fs::read_to_string(&meta_path) {
                    if let Ok(meta) = serde_json::from_str::<CachedAudioMeta>(&raw) {
                        let data_path = self.data_path(safe_id, &meta.ext_hint);
                        let _ = fs::remove_file(data_path);
                    }
                }
            }
            let _ = fs::remove_file(&meta_path);
            total = total.saturating_sub(sz);
        }
    }
}

/// Lightweight disk cache for artwork thumbnails (`lunar-light-music/thumbs`).
pub struct ImageDiskCache {
    dir: PathBuf,
    max_bytes: u64,
    lock: Mutex<()>,
}

impl ImageDiskCache {
    pub fn new_default(max_bytes: u64) -> Result<Self, String> {
        let base = dirs::cache_dir()
            .ok_or_else(|| "Could not determine system cache directory".to_string())?;
        Self::with_dir(base.join("lunar-light-music").join("thumbs"), max_bytes)
    }

    pub fn with_dir(dir: PathBuf, max_bytes: u64) -> Result<Self, String> {
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create thumb cache dir {:?}: {}", dir, e))?;
        Ok(Self {
            dir,
            max_bytes,
            lock: Mutex::new(()),
        })
    }

    pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>> {
        let _guard = self.lock.lock().unwrap();
        let path = self.dir.join(format!("{}.img", fnv1a_hex(key)));
        fs::read(path).ok().filter(|b| !b.is_empty())
    }

    pub fn put_bytes(&self, key: &str, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let _guard = self.lock.lock().unwrap();
        let path = self.dir.join(format!("{}.img", fnv1a_hex(key)));
        if atomic_write(&path, bytes).is_ok() {
            self.evict_if_needed_locked();
        }
    }

    fn evict_if_needed_locked(&self) {
        let Ok(rd) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
        let mut total = 0u64;
        for entry in rd.flatten() {
            let p = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let len = meta.len();
                    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                    total += len;
                    files.push((p, modified, len));
                }
            }
        }
        if total <= self.max_bytes {
            return;
        }
        files.sort_by_key(|(_, t, _)| *t);
        for (p, _, len) in files {
            if total <= self.max_bytes {
                break;
            }
            if fs::remove_file(p).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

fn tmp_path_for(path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".tmp.{}.{}", std::process::id(), seq));
    PathBuf::from(name)
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = tmp_path_for(path);
    fs::write(&tmp, bytes).map_err(|e| format!("Failed to write {:?}: {}", tmp, e))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to rename {:?} -> {:?}: {}", tmp, path, e)
    })
}

pub(crate) fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = tmp_path_for(path);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("Failed to create {:?}: {}", tmp, e))?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to write {:?}: {}", tmp, e));
    }
    drop(file);
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 3 => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            Err(e) => {
                last_err = Some(e);
                break;
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!(
        "Failed to rename {:?} -> {:?}: {}",
        tmp,
        path,
        last_err.unwrap()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(label: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("llm-storage-test-{}-{}", label, now_ms()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn disk_lru_cache_put_get_and_evict() {
        let dir = temp_test_dir("lru");
        let cache = DiskLruCache::with_dir(dir.clone(), 20).unwrap();

        cache
            .put(
                "vid1",
                &[1u8; 10],
                CachedAudioMeta {
                    codec_label: "opus".into(),
                    is_opus: true,
                    ext_hint: "webm".into(),
                    size: 10,
                    last_accessed_ms: 100,
                    low_quality: false,
                },
            )
            .unwrap();
        cache
            .put(
                "vid2",
                &[2u8; 10],
                CachedAudioMeta {
                    codec_label: "opus".into(),
                    is_opus: true,
                    ext_hint: "webm".into(),
                    size: 10,
                    last_accessed_ms: 200,
                    low_quality: false,
                },
            )
            .unwrap();

        // Touch vid1 so vid2 becomes LRU
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(cache.get("vid1").is_some());

        // Adding vid3 (10 bytes) exceeds 20 bytes -> evicts vid2
        cache
            .put(
                "vid3",
                &[3u8; 10],
                CachedAudioMeta {
                    codec_label: "aac".into(),
                    is_opus: false,
                    ext_hint: "mp4".into(),
                    size: 10,
                    last_accessed_ms: 0,
                    low_quality: false,
                },
            )
            .unwrap();

        assert!(cache.contains("vid1"));
        assert!(!cache.contains("vid2"));
        assert!(cache.contains("vid3"));
        assert_eq!(cache.stats().total_bytes, 20);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn set_max_bytes_evicts_immediately() {
        let dir = temp_test_dir("live_limit");
        let cache = DiskLruCache::with_dir(dir.clone(), 100).unwrap();
        for (id, ts) in [("a", 10u64), ("b", 20u64), ("c", 30u64)] {
            cache
                .put(
                    id,
                    &[1u8; 20],
                    CachedAudioMeta {
                        codec_label: "opus".into(),
                        is_opus: true,
                        ext_hint: "webm".into(),
                        size: 20,
                        last_accessed_ms: ts,
                        low_quality: false,
                    },
                )
                .unwrap();
        }
        assert_eq!(cache.stats().total_bytes, 60);
        cache.set_max_bytes(35);
        assert_eq!(cache.max_bytes(), 35);
        let st = cache.stats();
        assert_eq!(st.entries, 1);
        assert_eq!(st.total_bytes, 20);
        assert!(cache.contains("c"));
        let _ = fs::remove_dir_all(dir);
    }
}
