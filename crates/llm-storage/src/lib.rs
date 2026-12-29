//! SQLite storage, settings persistence, and disk LRU cache for Lunar Light Music.

pub mod auth;
pub mod cache;
pub mod db;
pub mod home_cache;
pub mod local_lists;
pub mod playback_state;
pub mod settings;

pub use auth::{AppSecrets, AuthMeta, AuthProvider, AuthStorageBackend, AuthStore};
pub use cache::{CacheStats, CachedAudioEntry, CachedAudioMeta, DiskLruCache, ImageDiskCache};
pub use db::{PlayedTrack, SqliteStore};
pub use home_cache::{CachedHomePayload, HomeCacheStore};
pub use local_lists::{is_local_list, LocalLists, LOCAL_LABEL};
pub use playback_state::{PlaybackStateStore, SavedPlaybackState};
pub use settings::SettingsStore;
