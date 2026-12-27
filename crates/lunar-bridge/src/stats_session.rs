//! Pure play-session tracker for local listening statistics.
//! Ensures one play session inserts at most one row into `play_history`
//! and subsequently updates its `listened_secs` instead of double-counting.

use llm_core::Track;

/// Minimum listened seconds before a play counts as a recorded session.
pub const MIN_PLAY_SEC: f64 = 10.0;
/// Maximum delta seconds accepted per tick to ignore sleep/suspend jumps.
pub const MAX_TICK_DELTA_SEC: f64 = 5.0;
/// Interval between periodic duration updates after initial insert.
pub const UPDATE_INTERVAL_SEC: f64 = 5.0;
/// Pausing this long commits the active session so resuming starts a new one.
pub const PAUSE_COMMIT_SEC: f64 = 300.0;

#[derive(Debug, Clone, PartialEq)]
pub enum SessionAction {
    /// Insert a new row for `track` with `listened_secs`.
    Insert { track: Track, listened_secs: u64 },
    /// Update the existing row's `listened_secs`.
    Update { row_id: i64, listened_secs: u64 },
}

#[derive(Debug, Default)]
pub struct ListenSessionTracker {
    active_track: Option<Track>,
    row_id: Option<i64>,
    insert_attempted: bool,
    listened_secs: f64,
    last_persisted_secs: u64,
    paused_secs: f64,
    last_pos_secs: f64,
}

impl ListenSessionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Associates the DB row id returned after handling `SessionAction::Insert`.
    pub fn set_row_id(&mut self, track_id: &str, row_id: i64) {
        if self.active_track.as_ref().map(|t| t.id.as_str()) == Some(track_id) {
            self.row_id = Some(row_id);
        }
    }

    /// Advances the tracker and returns at most one DB action(s) to apply.
    pub fn tick(
        &mut self,
        track: Option<&Track>,
        is_playing: bool,
        position_secs: f64,
        duration_secs: f64,
        dt: f64,
    ) -> Vec<SessionAction> {
        let mut actions = Vec::new();
        let dt = if dt.is_finite() && dt > 0.0 && dt <= MAX_TICK_DELTA_SEC {
            dt
        } else {
            0.0
        };

        let Some(cur) = track else {
            if let Some(a) = self.finalize_active() {
                actions.push(a);
            }
            return actions;
        };

        let track_changed =
            self.active_track.as_ref().map(|t| t.id.as_str()) != Some(cur.id.as_str());

        let repeat_one_restart = !track_changed
            && is_playing
            && duration_secs > 10.0
            && self.last_pos_secs > (duration_secs - 5.0)
            && position_secs < 3.0;

        if track_changed || repeat_one_restart {
            if let Some(a) = self.finalize_active() {
                actions.push(a);
            }
            self.active_track = Some(cur.clone());
            self.row_id = None;
            self.insert_attempted = false;
            self.listened_secs = 0.0;
            self.last_persisted_secs = 0;
            self.paused_secs = 0.0;
        }

        if is_playing {
            self.paused_secs = 0.0;
            self.listened_secs += dt;
            let rounded = self.listened_secs.round() as u64;

            if self.row_id.is_none() {
                if !self.insert_attempted && self.listened_secs >= MIN_PLAY_SEC {
                    self.insert_attempted = true;
                    self.last_persisted_secs = rounded;
                    actions.push(SessionAction::Insert {
                        track: cur.clone(),
                        listened_secs: rounded,
                    });
                }
            } else if self.listened_secs - (self.last_persisted_secs as f64) >= UPDATE_INTERVAL_SEC
            {
                if let Some(rid) = self.row_id {
                    self.last_persisted_secs = rounded;
                    actions.push(SessionAction::Update {
                        row_id: rid,
                        listened_secs: rounded,
                    });
                }
            }
        } else {
            self.paused_secs += dt;
            if self.paused_secs >= PAUSE_COMMIT_SEC {
                if let Some(a) = self.finalize_active() {
                    actions.push(a);
                }
            }
        }

        self.last_pos_secs = position_secs;
        actions
    }

    /// Flushes the active session if any duration remains unpersisted.
    #[allow(dead_code)]
    pub fn flush(&mut self) -> Option<SessionAction> {
        self.finalize_active()
    }

    fn finalize_active(&mut self) -> Option<SessionAction> {
        let action = if let Some(rid) = self.row_id.take() {
            let rounded = self.listened_secs.round() as u64;
            if rounded > self.last_persisted_secs {
                Some(SessionAction::Update {
                    row_id: rid,
                    listened_secs: rounded,
                })
            } else {
                None
            }
        } else {
            None
        };
        self.active_track = None;
        self.insert_attempted = false;
        self.listened_secs = 0.0;
        self.last_persisted_secs = 0;
        self.paused_secs = 0.0;
        self.last_pos_secs = 0.0;
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(id: &str) -> Track {
        Track {
            id: id.into(),
            title: "Song".into(),
            artists: vec!["Artist".into()],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(180),
            thumbnail_url: None,
        }
    }

    #[test]
    fn inserts_once_and_updates_thereafter() {
        let mut tr = ListenSessionTracker::new();
        let t = mk_track("a");
        let mut inserts = 0;
        let mut updates = 0;
        for i in 0..30 {
            let actions = tr.tick(Some(&t), true, i as f64, 180.0, 1.0);
            for a in actions {
                match a {
                    SessionAction::Insert {
                        track,
                        listened_secs,
                    } => {
                        inserts += 1;
                        assert_eq!(listened_secs, 10);
                        tr.set_row_id(&track.id, 42);
                    }
                    SessionAction::Update {
                        row_id,
                        listened_secs,
                    } => {
                        updates += 1;
                        assert_eq!(row_id, 42);
                        assert!(listened_secs >= 15);
                    }
                }
            }
        }
        assert_eq!(inserts, 1);
        assert!(updates >= 3);
    }

    #[test]
    fn ignores_large_dt_jumps() {
        let mut tr = ListenSessionTracker::new();
        let t = mk_track("a");
        let actions = tr.tick(Some(&t), true, 0.0, 180.0, 60.0);
        assert!(actions.is_empty());
    }

    #[test]
    fn repeat_one_restart_starts_new_session() {
        let mut tr = ListenSessionTracker::new();
        let t = mk_track("a");
        for i in 0..12 {
            let actions = tr.tick(Some(&t), true, i as f64, 180.0, 1.0);
            for a in actions {
                if let SessionAction::Insert { track, .. } = a {
                    tr.set_row_id(&track.id, 1);
                }
            }
        }
        // Jump near end then back to 0 (repeat-one replay)
        let _ = tr.tick(Some(&t), true, 178.0, 180.0, 1.0);
        let flush = tr.tick(Some(&t), true, 1.0, 180.0, 1.0);
        assert!(flush
            .iter()
            .any(|a| matches!(a, SessionAction::Update { row_id: 1, .. })));

        let mut second_insert = false;
        for i in 1..12 {
            for a in tr.tick(Some(&t), true, i as f64, 180.0, 1.0) {
                if matches!(a, SessionAction::Insert { .. }) {
                    second_insert = true;
                }
            }
        }
        assert!(second_insert);
    }

    #[test]
    fn long_pause_commits_and_starts_fresh_session() {
        let mut tr = ListenSessionTracker::new();
        let t = mk_track("a");
        for i in 0..11 {
            for a in tr.tick(Some(&t), true, i as f64, 180.0, 1.0) {
                if let SessionAction::Insert { track, .. } = a {
                    tr.set_row_id(&track.id, 7);
                }
            }
        }
        // Pause for 305s in 5s steps
        let mut committed = false;
        for _ in 0..62 {
            for a in tr.tick(Some(&t), false, 11.0, 180.0, 5.0) {
                if matches!(a, SessionAction::Update { row_id: 7, .. }) {
                    committed = true;
                }
            }
        }
        assert!(committed);
    }
}
