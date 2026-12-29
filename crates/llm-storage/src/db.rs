use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{Datelike, Local, NaiveDate, Timelike};
use llm_core::{ListeningStats, LyricsData, StatsRange, TopArtistStat, TopTrackStat, Track};
use rusqlite::{params, Connection, OptionalExtension};

const LYRICS_CACHE_TTL_SECS: i64 = 30 * 24 * 3600;

/// A track from the play history and how often it was played.
#[derive(Debug, Clone)]
pub struct PlayedTrack {
    pub track: Track,
    pub plays: u64,
}

/// SQLite-backed persistence for listening statistics, artist avatars,
/// per-track lyrics timing offsets, and cached lyrics.
pub struct SqliteStore {
    conn: Mutex<Connection>,
}

impl SqliteStore {
    /// Opens the default database (`LLM_DB_PATH` env override or `~/.config/lunar-light-music/lunar.db`).
    pub fn new_default() -> Result<Self, String> {
        if let Ok(override_path) = std::env::var("LLM_DB_PATH") {
            let trimmed = override_path.trim();
            if !trimmed.is_empty() {
                return Self::with_path(PathBuf::from(trimmed));
            }
        }
        let base = dirs::config_dir()
            .ok_or_else(|| "Could not determine system config directory".to_string())?;
        Self::with_path(base.join("lunar-light-music").join("lunar.db"))
    }

    /// Opens or creates the SQLite database at `path` and runs schema migrations.
    pub fn with_path(path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create DB dir {:?}: {}", parent, e))?;
        }
        let mut conn = Connection::open(&path)
            .map_err(|e| format!("Failed to open SQLite DB {:?}: {}", path, e))?;
        #[cfg(target_os = "android")]
        conn.execute_batch(
            "
            PRAGMA temp_store = MEMORY;
            PRAGMA cache_size = -8000;
            ",
        )
        .map_err(|e| format!("Failed to apply Android SQLite pragmas: {}", e))?;
        conn.execute_batch(
            "
            PRAGMA busy_timeout = 5000;
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS play_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                video_id TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                artist_id TEXT,
                album TEXT,
                thumbnail_url TEXT,
                played_at INTEGER NOT NULL,
                listened_secs INTEGER NOT NULL,
                local_hour INTEGER NOT NULL,
                local_weekday INTEGER NOT NULL,
                local_date TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_play_history_played_at
                ON play_history(played_at);
            CREATE INDEX IF NOT EXISTS idx_play_history_played_video
                ON play_history(played_at, video_id);
            CREATE INDEX IF NOT EXISTS idx_play_history_played_artist
                ON play_history(played_at, artist);
            CREATE INDEX IF NOT EXISTS idx_play_history_local_date
                ON play_history(local_date);

            CREATE TABLE IF NOT EXISTS artist_avatars (
                artist_name TEXT PRIMARY KEY,
                artist_id TEXT,
                avatar_url TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS lyrics_offsets (
                video_id TEXT PRIMARY KEY,
                offset_ms INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            -- Whether YouTube Music says that a song was made with AI.
            CREATE TABLE IF NOT EXISTS ai_songs (
                video_id TEXT PRIMARY KEY,
                ai INTEGER NOT NULL,
                asked_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS liked_tracks (
                video_id TEXT PRIMARY KEY,
                liked_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS lyrics_cache (
                video_id TEXT PRIMARY KEY,
                synced_json TEXT NOT NULL,
                plain_json TEXT NOT NULL,
                source TEXT,
                cached_at INTEGER NOT NULL
            );
            ",
        )
        .map_err(|e| format!("Failed to migrate SQLite schema: {}", e))?;

        let user_version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if user_version < 1 {
            Self::migrate_collapse_duplicate_plays(&mut conn)?;
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin migration v1 tx: {}", e))?;
            tx.execute_batch("PRAGMA user_version = 1;")
                .map_err(|e| format!("Failed to bump DB user_version: {}", e))?;
            tx.commit()
                .map_err(|e| format!("Failed to commit migration v1 tx: {}", e))?;
        }
        if user_version < 2 {
            // Clear artist avatars previously cached with a loose `items.first()` fallback.
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin migration v2 tx: {}", e))?;
            tx.execute_batch("DELETE FROM artist_avatars; PRAGMA user_version = 2;")
                .map_err(|e| format!("Failed to clear stale artist avatars: {}", e))?;
            tx.commit()
                .map_err(|e| format!("Failed to commit migration v2 tx: {}", e))?;
        }

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Collapses consecutive rows for the same `video_id` whose gap from the
    /// previous row of that run is <= 30s into the first row (summing `listened_secs`).
    fn migrate_collapse_duplicate_plays(conn: &mut Connection) -> Result<(), String> {
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to start dedup transaction: {}", e))?;
        let rows: Vec<(i64, String, i64, i64)> = {
            let mut stmt = tx
                .prepare("SELECT id, video_id, played_at, listened_secs FROM play_history ORDER BY played_at ASC, id ASC")
                .map_err(|e| e.to_string())?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(|e| e.to_string())?;
            iter.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };

        let mut keep_id: Option<i64> = None;
        let mut keep_vid = String::new();
        let mut keep_secs: i64 = 0;
        let mut prev_at: i64 = 0;
        let mut updates: Vec<(i64, i64)> = Vec::new();
        let mut deletes: Vec<i64> = Vec::new();
        let mut dirty = false;

        for (id, vid, played_at, secs) in rows {
            if keep_id.is_some() && vid == keep_vid && (played_at - prev_at).abs() <= 30 {
                keep_secs += secs.max(0);
                prev_at = played_at;
                deletes.push(id);
                dirty = true;
            } else {
                if dirty {
                    if let Some(kid) = keep_id {
                        updates.push((kid, keep_secs));
                    }
                }
                keep_id = Some(id);
                keep_vid = vid;
                keep_secs = secs.max(0);
                prev_at = played_at;
                dirty = false;
            }
        }
        if dirty {
            if let Some(kid) = keep_id {
                updates.push((kid, keep_secs));
            }
        }

        for (id, secs) in updates {
            tx.execute(
                "UPDATE play_history SET listened_secs = ?1 WHERE id = ?2",
                params![secs, id],
            )
            .map_err(|e| e.to_string())?;
        }
        for id in deletes {
            tx.execute("DELETE FROM play_history WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
        }

        tx.commit()
            .map_err(|e| format!("Failed to commit dedup transaction: {}", e))?;
        Ok(())
    }

    /// Records a new play session (typically once the track has been listened to for >= 10s).
    pub fn record_play(&self, track: &Track, listened_secs: u64) -> Result<i64, String> {
        let now = Local::now();
        let played_at = now.timestamp();
        let local_hour = now.hour() as i64;
        let local_weekday = now.weekday().num_days_from_sunday() as i64;
        let local_date = now.format("%Y-%m-%d").to_string();
        let primary_artist = track
            .artists
            .first()
            .cloned()
            .unwrap_or_else(|| "Unknown Artist".to_string());

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO play_history
                (video_id, title, artist, artist_id, album, thumbnail_url,
                 played_at, listened_secs, local_hour, local_weekday, local_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                track.id,
                track.title,
                primary_artist,
                track.artist_id,
                track.album,
                track.thumbnail_url,
                played_at,
                listened_secs as i64,
                local_hour,
                local_weekday,
                local_date,
            ],
        )
        .map_err(|e| format!("Failed to insert play_history: {}", e))?;
        Ok(conn.last_insert_rowid())
    }

    /// Updates the listened duration for an active play session row.
    pub fn update_play_duration(&self, row_id: i64, listened_secs: u64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE play_history SET listened_secs = ?1 WHERE id = ?2",
            params![listened_secs as i64, row_id],
        )
        .map_err(|e| format!("Failed to update play_history duration: {}", e))?;
        Ok(())
    }

    /// Queries aggregated listening statistics for the given time range.
    pub fn query_stats(&self, range: StatsRange) -> Result<ListeningStats, String> {
        let now_local = Local::now();
        let cutoff = range.cutoff_epoch_secs(now_local.timestamp()).unwrap_or(0);
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        let (total_plays, total_secs, unique_tracks, unique_artists): (i64, i64, i64, i64) = conn
            .query_row(
                "SELECT
                    COUNT(*),
                    COALESCE(SUM(listened_secs), 0),
                    COUNT(DISTINCT video_id),
                    COUNT(DISTINCT artist)
                 FROM play_history
                 WHERE played_at >= ?1",
                params![cutoff],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .map_err(|e| format!("Stats summary query failed: {}", e))?;

        let mut hourly_secs = [0u64; 24];
        {
            let mut stmt = conn
                .prepare(
                    "SELECT local_hour, COALESCE(SUM(listened_secs), 0)
                     FROM play_history
                     WHERE played_at >= ?1
                     GROUP BY local_hour",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                if (0..24).contains(&row.0) {
                    hourly_secs[row.0 as usize] = row.1.max(0) as u64;
                }
            }
        }

        let peak_hour = hourly_secs
            .iter()
            .enumerate()
            .filter(|(_, &s)| s > 0)
            .max_by_key(|(_, &s)| s)
            .map(|(h, _)| h);

        let mut weekday_secs = [0u64; 7];
        {
            let mut stmt = conn
                .prepare(
                    "SELECT local_weekday, COALESCE(SUM(listened_secs), 0)
                     FROM play_history
                     WHERE played_at >= ?1
                     GROUP BY local_weekday",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(|e| e.to_string())?;
            for row in rows.flatten() {
                if (0..7).contains(&row.0) {
                    weekday_secs[row.0 as usize] = row.1.max(0) as u64;
                }
            }
        }

        // Compute consecutive listening streak up to today (or yesterday if not played today yet).
        let streak_days = {
            let mut stmt = conn
                .prepare("SELECT DISTINCT local_date FROM play_history ORDER BY local_date DESC")
                .map_err(|e| e.to_string())?;
            let dates: HashSet<NaiveDate> = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .flatten()
                .filter_map(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
                .collect();

            let today = now_local.date_naive();
            let mut cursor = if dates.contains(&today) {
                Some(today)
            } else {
                today
                    .pred_opt()
                    .filter(|&yesterday| dates.contains(&yesterday))
            };
            let mut streak = 0u64;
            while let Some(d) = cursor {
                if dates.contains(&d) {
                    streak += 1;
                    cursor = d.pred_opt();
                } else {
                    break;
                }
            }
            streak
        };

        let top_tracks = {
            let mut stmt = conn
                .prepare(
                    "SELECT
                        video_id,
                        MAX(title) AS title,
                        MAX(artist) AS artist,
                        MAX(thumbnail_url) AS thumb,
                        COUNT(*) AS plays,
                        COALESCE(SUM(listened_secs), 0) AS total_secs
                     FROM play_history
                     WHERE played_at >= ?1
                     GROUP BY video_id
                     ORDER BY plays DESC, total_secs DESC
                     LIMIT 10",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff], |r| {
                    Ok(TopTrackStat {
                        video_id: r.get(0)?,
                        title: r.get(1)?,
                        artist: r.get(2)?,
                        thumbnail_url: r.get(3)?,
                        plays: r.get::<_, i64>(4)?.max(0) as u64,
                        total_secs: r.get::<_, i64>(5)?.max(0) as u64,
                    })
                })
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };

        // Top artists strictly join `artist_avatars` so track covers are never used as artist photos.
        let top_artists = {
            let mut stmt = conn
                .prepare(
                    "SELECT
                        p.artist,
                        COALESCE(MAX(p.artist_id), a.artist_id) AS artist_id,
                        a.avatar_url,
                        COUNT(*) AS plays,
                        COALESCE(SUM(p.listened_secs), 0) AS total_secs,
                        COUNT(DISTINCT p.video_id) AS track_count
                     FROM play_history p
                     LEFT JOIN artist_avatars a ON a.artist_name = p.artist
                     WHERE p.played_at >= ?1
                     GROUP BY p.artist
                     ORDER BY plays DESC, total_secs DESC
                     LIMIT 8",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff], |r| {
                    Ok(TopArtistStat {
                        artist_name: r.get(0)?,
                        artist_id: r.get(1)?,
                        avatar_url: r.get(2)?,
                        plays: r.get::<_, i64>(3)?.max(0) as u64,
                        total_secs: r.get::<_, i64>(4)?.max(0) as u64,
                        track_count: r.get::<_, i64>(5)?.max(0) as u64,
                    })
                })
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };

        Ok(ListeningStats {
            range,
            total_plays: total_plays.max(0) as u64,
            total_secs: total_secs.max(0) as u64,
            unique_tracks: unique_tracks.max(0) as u64,
            unique_artists: unique_artists.max(0) as u64,
            streak_days,
            peak_hour,
            hourly_secs,
            weekday_secs,
            top_tracks,
            top_artists,
        })
    }

    /// Tracks played most recently first, each once, with how often they were played.
    pub fn recent_tracks(&self, limit: usize) -> Result<Vec<PlayedTrack>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        // With a bare MAX(), SQLite takes the other columns from that newest row.
        let mut stmt = conn
            .prepare(
                "SELECT video_id, title, artist, artist_id, album, thumbnail_url,
                        COUNT(*), MAX(played_at)
                 FROM play_history
                 GROUP BY video_id
                 ORDER BY MAX(played_at) DESC, MAX(id) DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(PlayedTrack {
                    track: Track {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        artists: vec![r.get(2)?],
                        artist_id: r.get(3)?,
                        album: r.get(4)?,
                        album_id: None,
                        duration_secs: None,
                        thumbnail_url: r.get(5)?,
                    },
                    plays: r.get::<_, i64>(6)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    /// Clears all recorded play history.
    pub fn clear_stats(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM play_history", [])
            .map_err(|e| format!("Failed to clear play_history: {}", e))?;
        Ok(())
    }

    /// Returns the persisted per-track lyrics timing offset in milliseconds.
    pub fn get_lyrics_offset_ms(&self, video_id: &str) -> i64 {
        let Ok(conn) = self.conn.lock() else {
            return 0;
        };
        conn.query_row(
            "SELECT offset_ms FROM lyrics_offsets WHERE video_id = ?1",
            params![video_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
        .clamp(-5000, 5000)
    }

    /// Persists the per-track lyrics timing offset in milliseconds (clamped to ±5000 ms).
    pub fn set_lyrics_offset_ms(&self, video_id: &str, offset_ms: i64) -> Result<(), String> {
        let clamped = offset_ms.clamp(-5000, 5000);
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if clamped == 0 {
            conn.execute(
                "DELETE FROM lyrics_offsets WHERE video_id = ?1",
                params![video_id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            let now = Local::now().timestamp();
            conn.execute(
                "INSERT INTO lyrics_offsets (video_id, offset_ms, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(video_id) DO UPDATE SET offset_ms = excluded.offset_ms, updated_at = excluded.updated_at",
                params![video_id, clamped, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Whether a song was made with AI, if that was asked not too long ago. Songs can still
    /// get the mark later, so a no is asked again sooner.
    pub fn ai_song(&self, video_id: &str) -> Option<bool> {
        let conn = self.conn.lock().ok()?;
        let (ai, at): (bool, i64) = conn
            .query_row(
                "SELECT ai, asked_at FROM ai_songs WHERE video_id = ?1",
                params![video_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()??;
        let days = (Local::now().timestamp() - at) / 86_400;
        (days < if ai { 90 } else { 14 }).then_some(ai)
    }

    pub fn set_ai_song(&self, video_id: &str, ai: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO ai_songs (video_id, ai, asked_at) VALUES (?1, ?2, ?3)",
            params![video_id, ai, Local::now().timestamp()],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// The songs the user liked, as last known.
    pub fn liked_ids(&self) -> std::collections::HashSet<String> {
        let Ok(conn) = self.conn.lock() else {
            return Default::default();
        };
        let Ok(mut stmt) = conn.prepare("SELECT video_id FROM liked_tracks") else {
            return Default::default();
        };
        stmt.query_map([], |r| r.get(0))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn set_liked(&self, video_id: &str, liked: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if liked {
            conn.execute(
                "INSERT OR REPLACE INTO liked_tracks (video_id, liked_at) VALUES (?1, ?2)",
                params![video_id, Local::now().timestamp()],
            )
        } else {
            conn.execute(
                "DELETE FROM liked_tracks WHERE video_id = ?1",
                params![video_id],
            )
        }
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    pub fn clear_liked(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM liked_tracks", [])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Returns cached lyrics if present and within the 30-day TTL.
    pub fn get_cached_lyrics(&self, video_id: &str) -> Option<LyricsData> {
        let conn = self.conn.lock().ok()?;
        let row: Option<(String, String, Option<String>, i64)> = conn
            .query_row(
                "SELECT synced_json, plain_json, source, cached_at FROM lyrics_cache WHERE video_id = ?1",
                params![video_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten();

        let (synced_json, plain_json, source, cached_at) = row?;
        let now = Local::now().timestamp();
        if now - cached_at > LYRICS_CACHE_TTL_SECS {
            return None;
        }
        let synced = serde_json::from_str(&synced_json).ok()?;
        let plain = serde_json::from_str(&plain_json).ok()?;
        Some(LyricsData {
            synced,
            plain,
            source,
        })
    }

    /// Stores lyrics in the SQLite cache.
    pub fn put_cached_lyrics(&self, video_id: &str, data: &LyricsData) -> Result<(), String> {
        let synced_json = serde_json::to_string(&data.synced).map_err(|e| e.to_string())?;
        let plain_json = serde_json::to_string(&data.plain).map_err(|e| e.to_string())?;
        let now = Local::now().timestamp();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO lyrics_cache (video_id, synced_json, plain_json, source, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(video_id) DO UPDATE SET
                synced_json = excluded.synced_json,
                plain_json = excluded.plain_json,
                source = excluded.source,
                cached_at = excluded.cached_at",
            params![video_id, synced_json, plain_json, data.source, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Stores an artist profile avatar URL (separate from track covers).
    pub fn put_artist_avatar(
        &self,
        artist_name: &str,
        artist_id: Option<&str>,
        avatar_url: &str,
    ) -> Result<(), String> {
        let now = Local::now().timestamp();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO artist_avatars (artist_name, artist_id, avatar_url, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(artist_name) DO UPDATE SET
                artist_id = COALESCE(excluded.artist_id, artist_avatars.artist_id),
                avatar_url = excluded.avatar_url,
                updated_at = excluded.updated_at",
            params![artist_name, artist_id, avatar_url, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Returns a cached artist avatar URL if present.
    pub fn get_artist_avatar(&self, artist_name: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT avatar_url FROM artist_avatars WHERE artist_name = ?1",
            params![artist_name],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use llm_core::LyricLine;

    fn test_db_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("llm-db-test-{}-{}.db", tag, std::process::id()))
    }

    #[test]
    fn sqlite_stats_and_artist_avatar_separation() {
        let path = test_db_path("stats");
        let _ = fs::remove_file(&path);
        let store = SqliteStore::with_path(path.clone()).unwrap();

        let track1 = Track {
            id: "vid1".into(),
            title: "Song One".into(),
            artists: vec!["Artist A".into()],
            artist_id: Some("UC_A".into()),
            album: Some("Album X".into()),
            album_id: None,
            duration_secs: Some(200),
            thumbnail_url: Some("https://example.com/track1_cover.jpg".into()),
        };
        let row_id = store.record_play(&track1, 15).unwrap();
        store.update_play_duration(row_id, 120).unwrap();
        store.record_play(&track1, 180).unwrap();

        // Without artist_avatars entry, TopArtistStat.avatar_url MUST be None (never track cover).
        let stats = store.query_stats(StatsRange::Days30).unwrap();
        assert_eq!(stats.total_plays, 2);
        assert_eq!(stats.total_secs, 300);
        assert_eq!(stats.unique_tracks, 1);
        assert_eq!(stats.unique_artists, 1);
        assert_eq!(stats.streak_days, 1);
        assert_eq!(stats.top_tracks[0].plays, 2);
        assert_eq!(
            stats.top_tracks[0].thumbnail_url.as_deref(),
            Some("https://example.com/track1_cover.jpg")
        );
        assert!(stats.top_artists[0].avatar_url.is_none());

        // Once artist avatar is stored, TopArtistStat picks up the artist profile image.
        store
            .put_artist_avatar("Artist A", Some("UC_A"), "https://example.com/artist_a.jpg")
            .unwrap();
        let stats = store.query_stats(StatsRange::All).unwrap();
        assert_eq!(
            stats.top_artists[0].avatar_url.as_deref(),
            Some("https://example.com/artist_a.jpg")
        );

        store.clear_stats().unwrap();
        let empty = store.query_stats(StatsRange::All).unwrap();
        assert_eq!(empty.total_plays, 0);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn likes_survive_reopening() {
        let path = test_db_path("liked");
        let _ = fs::remove_file(&path);
        {
            let store = SqliteStore::with_path(path.clone()).unwrap();
            store.set_liked("a", true).unwrap();
            store.set_liked("a", true).unwrap();
            store.set_liked("b", true).unwrap();
            store.set_liked("b", false).unwrap();
        }
        let store = SqliteStore::with_path(path.clone()).unwrap();
        assert_eq!(store.liked_ids(), ["a".to_string()].into());
        store.clear_liked().unwrap();
        assert!(store.liked_ids().is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn sqlite_lyrics_offset_and_cache_roundtrip() {
        let path = test_db_path("lyrics");
        let _ = fs::remove_file(&path);
        let store = SqliteStore::with_path(path.clone()).unwrap();

        assert_eq!(store.get_lyrics_offset_ms("vid1"), 0);
        store.set_lyrics_offset_ms("vid1", 750).unwrap();
        assert_eq!(store.get_lyrics_offset_ms("vid1"), 750);
        store.set_lyrics_offset_ms("vid1", 99999).unwrap();
        assert_eq!(store.get_lyrics_offset_ms("vid1"), 5000);
        store.set_lyrics_offset_ms("vid1", 0).unwrap();
        assert_eq!(store.get_lyrics_offset_ms("vid1"), 0);

        let data = LyricsData {
            synced: vec![LyricLine {
                time_secs: 12.5,
                text: "Hello world".into(),
            }],
            plain: vec!["Hello world".into()],
            source: Some("LRCLIB".into()),
        };
        store.put_cached_lyrics("vid1", &data).unwrap();
        assert_eq!(store.get_cached_lyrics("vid1"), Some(data));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn migration_collapses_consecutive_duplicate_play_rows() {
        let path = test_db_path("dedup");
        let _ = fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE play_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    video_id TEXT NOT NULL,
                    title TEXT NOT NULL,
                    artist TEXT NOT NULL,
                    artist_id TEXT,
                    album TEXT,
                    thumbnail_url TEXT,
                    played_at INTEGER NOT NULL,
                    listened_secs INTEGER NOT NULL,
                    local_hour INTEGER NOT NULL,
                    local_weekday INTEGER NOT NULL,
                    local_date TEXT NOT NULL
                );",
            )
            .unwrap();
            let now = Local::now().timestamp();
            let inserts = [
                ("vidA", now - 200, 10),
                ("vidA", now - 195, 5),
                ("vidA", now - 190, 5),
                ("vidB", now - 180, 10),
                ("vidB", now - 175, 5),
                ("vidA", now - 100, 10),
                ("vidA", now - 95, 5),
            ];
            for (vid, ts, secs) in inserts {
                conn.execute(
                    "INSERT INTO play_history
                        (video_id, title, artist, played_at, listened_secs, local_hour, local_weekday, local_date)
                     VALUES (?1, 'T', 'A', ?2, ?3, 12, 1, '2026-12-19')",
                    params![vid, ts, secs],
                )
                .unwrap();
            }
        }

        let store = SqliteStore::with_path(path.clone()).unwrap();
        let stats = store.query_stats(StatsRange::All).unwrap();
        assert_eq!(stats.total_plays, 3);
        assert_eq!(stats.total_secs, 50);

        let uv: i64 = store
            .conn
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(uv, 2);

        let _ = fs::remove_file(&path);
    }
}
