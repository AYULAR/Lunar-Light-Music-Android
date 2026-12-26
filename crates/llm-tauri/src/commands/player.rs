#![allow(unused_imports)]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use llm_core::{
    effective_key_bindings, is_valid_video_id, AudioCodecPreference, SearchFilter,
    SearchResultItem, StatsRange, ThemeMode, Track, VizColorMode, VizStyle, KEY_ACTION_DEFS,
};
use llm_storage::AuthProvider;
use llm_ytm::cookies::{
    bare_playlist_id, fetch_up_next_public, import_cookies_from_browser, AuthenticatedYtmClient,
    CookieJar, NetscapeCookie,
};
use llm_ytm::download::{default_download_dir, resolve_download_dir};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::state::{
    album_to_js_item, artist_to_js_item, fmt_duration, js_item_to_track, playlist_to_js_item,
    search_item_to_js, track_to_js_item, AuthStatusResponse, TauriAppState,
};

use super::*;

#[tauri::command(async)]
pub fn player_toggle(state: State<'_, Arc<TauriAppState>>) {
    let snap = state.engine.snapshot();
    if matches!(
        snap.status,
        llm_core::PlaybackStatus::Error(_) | llm_core::PlaybackStatus::Ended
    ) {
        if let Some(track) = snap.current_track {
            state.play_track(track);
            return;
        }
    }
    state.engine.play_or_pause();
}

/// Explicit pause/resume, used by the seek-drag UX: playback pauses while
/// the user scrubs and resumes on release (only if it was playing before).
#[tauri::command(async)]
pub fn player_set_paused(state: State<'_, Arc<TauriAppState>>, paused: bool) {
    state.engine.set_paused(paused);
}

#[tauri::command(async)]
pub fn player_next(state: State<'_, Arc<TauriAppState>>) {
    let next_t = {
        let mut g = state.inner.lock().unwrap();
        g.queue.advance_next().cloned()
    };
    if let Some(t) = next_t {
        state.play_track(t);
    }
}

#[tauri::command(async)]
pub fn player_prev(state: State<'_, Arc<TauriAppState>>) {
    let pos = state.engine.snapshot().position_secs;
    if pos > 3.0 {
        state.engine.seek(0.0);
        return;
    }
    let prev_t = {
        let mut g = state.inner.lock().unwrap();
        g.queue.go_prev().cloned()
    };
    if let Some(t) = prev_t {
        state.play_track(t);
    }
}

#[tauri::command(async)]
pub fn player_shuffle(state: State<'_, Arc<TauriAppState>>) {
    let mut g = state.inner.lock().unwrap();
    g.queue.shuffle = !g.queue.shuffle;
}

#[tauri::command(async)]
pub fn player_repeat(state: State<'_, Arc<TauriAppState>>) {
    let mut g = state.inner.lock().unwrap();
    g.queue.repeat = g.queue.repeat.next();
}

#[tauri::command(async)]
pub fn player_ab_loop(state: State<'_, Arc<TauriAppState>>, range: Option<Value>) {
    let ab = range.and_then(|v| {
        let a = v.get("a")?.as_f64()?;
        let b = v.get("b")?.as_f64()?;
        if b > a {
            Some((a, b))
        } else {
            None
        }
    });
    state.engine.set_ab_loop(ab);
    let mut g = state.inner.lock().unwrap();
    g.ab_loop = ab;
}

#[tauri::command(async)]
pub fn player_pitch(state: State<'_, Arc<TauriAppState>>, semis: i32) {
    {
        let mut g = state.inner.lock().unwrap();
        g.settings.pitch_semitones = semis.clamp(-12, 12);
    }
    save_settings_and_apply(&state);
}

#[tauri::command(async)]
pub fn player_speed(state: State<'_, Arc<TauriAppState>>, rate: f32) {
    {
        let mut g = state.inner.lock().unwrap();
        g.settings.playback_speed = rate.clamp(0.5, 2.0);
    }
    save_settings_and_apply(&state);
}

#[tauri::command(async)]
pub fn player_mute(state: State<'_, Arc<TauriAppState>>) {
    state.engine.toggle_mute();
}

#[tauri::command(async)]
pub fn player_seek(state: State<'_, Arc<TauriAppState>>, sec: f64) {
    state.engine.seek(sec.max(0.0));
}

#[tauri::command(async)]
pub fn player_volume(state: State<'_, Arc<TauriAppState>>, vol: f32) {
    let v = if vol > 1.0 {
        (vol / 100.0).clamp(0.0, 1.0)
    } else {
        vol.clamp(0.0, 1.0)
    };
    // Update atomic gain immediately (lock-free); debounce disk persistence in coordinator loop.
    state.engine.set_volume(v);
    state.engine.set_muted(v <= 0.001);
    let mut g = state.inner.lock().unwrap();
    g.settings.volume = v;
    g.settings_dirty_at = Some(Instant::now());
}

#[tauri::command(async)]
pub fn player_like(state: State<'_, Arc<TauriAppState>>) -> Value {
    let (vid, auth_client, now_liked) = {
        let mut g = state.inner.lock().unwrap();
        let vid = state
            .engine
            .snapshot()
            .current_track
            .map(|t| t.id)
            .or_else(|| g.queue.current().map(|t| t.id.clone()))
            .unwrap_or_default();
        if vid.is_empty() {
            return json!({ "ok": false, "error": "再生中の曲がありません" });
        }
        let next = if g.liked_ids.contains(&vid) {
            g.liked_ids.remove(&vid);
            false
        } else {
            g.liked_ids.insert(vid.clone());
            true
        };
        (vid, g.auth_ytm.clone(), next)
    };
    if let Some(client) = auth_client {
        let rt = state.rt.clone();
        rt.spawn(async move {
            let _ = client.rate_track(&vid, now_liked).await;
        });
    }
    json!({ "ok": true, "liked": now_liked })
}

#[tauri::command(async)]
pub fn player_play_video(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
    id: String,
    playlist_id: Option<String>,
    meta: Option<Value>,
) {
    let track = if let Some(ref m) = meta {
        js_item_to_track(m, &id)
    } else {
        let ytm = state.ytm.clone();
        let vid = id.clone();
        state
            .rt
            .block_on(async move { ytm.search_tracks(&vid).await })
            .ok()
            .and_then(|v| v.into_iter().find(|t| t.id == id))
            .unwrap_or_else(|| Track {
                id: id.clone(),
                title: id.clone(),
                artists: vec!["YouTube Music".to_string()],
                artist_id: None,
                album: None,
                album_id: None,
                duration_secs: None,
                thumbnail_url: None,
            })
    };
    let pl = playlist_id.filter(|s| !s.is_empty());
    let vid = id.clone();

    // Check if this is an in-queue jump (same playlist or no explicit playlistId)
    let (is_queue_jump, seq_opt, prefetch_next) = {
        let mut g = state.inner.lock().unwrap();
        let same_pl = pl.is_none() || pl == g.queue_playlist_id;
        if same_pl && g.queue.items.len() > 1 {
            if let Some(idx) = g.queue.items.iter().position(|t| t.id == vid) {
                g.queue.current_index = Some(idx);
                g.ab_loop = None;
                (true, None, g.queue.peek_next().cloned())
            } else {
                g.radio_seq = g.radio_seq.wrapping_add(1);
                g.queue.items = vec![track.clone()];
                g.queue.current_index = Some(0);
                g.queue_playlist_id = pl.clone();
                g.ab_loop = None;
                (false, Some(g.radio_seq), None)
            }
        } else {
            g.radio_seq = g.radio_seq.wrapping_add(1);
            g.queue.items = vec![track.clone()];
            g.queue.current_index = Some(0);
            g.queue_playlist_id = pl.clone();
            g.ab_loop = None;
            (false, Some(g.radio_seq), None)
        }
    };

    state.engine.set_ab_loop(None);
    state.engine.play_track(track.clone());
    if let Some(next_t) = prefetch_next {
        state.engine.prefetch_track(next_t.id);
    }
    let _ = app.emit_to("main", "queue-updated", true);

    if is_queue_jump {
        if track.artist_id.is_none() {
            state.resolve_artist_id_later(vid.clone());
        }
        return;
    }
    let Some(seq) = seq_opt else {
        return;
    };

    // Seed Up Next / radio tracks in background matching LunarMusic's automix behavior
    let st_arc = Arc::clone(&*state);
    state.rt.spawn(async move {
        let auth_client = {
            let g = st_arc.inner.lock().unwrap();
            g.auth_ytm.clone()
        };
        let up_next = match auth_client {
            Some(c) => match c.fetch_up_next(&vid, pl.as_deref()).await {
                Ok(v) if v.len() > 1 => Ok(v),
                Ok(v) => match fetch_up_next_public(&vid, pl.as_deref()).await {
                    Ok(pub_v) if pub_v.len() > v.len() => Ok(pub_v),
                    _ => Ok(v),
                },
                Err(_) => fetch_up_next_public(&vid, pl.as_deref()).await,
            },
            None => fetch_up_next_public(&vid, pl.as_deref()).await,
        };
        let Ok(tracks) = up_next else {
            return;
        };
        // Late artist-id resolution: the panel's byline runs carry the
        // artist browse id; patch the live track so the frontend can open
        // the exact artist channel instead of name-searching.
        if track.artist_id.is_none() {
            if let Some(aid) = tracks
                .iter()
                .find(|t| t.id == vid)
                .and_then(|t| t.artist_id.as_deref())
            {
                st_arc.engine.patch_track_artist_id(&vid, aid);
            }
        }
        if tracks.is_empty() {
            return;
        }
        let prefetch_next = {
            let mut g = st_arc.inner.lock().unwrap();
            if g.radio_seq != seq {
                return;
            }
            let cur_matches = g.queue.current().is_some_and(|t| t.id == vid);
            if !cur_matches || g.queue.items.len() > 1 {
                None
            } else {
                if let Some(pos) = tracks.iter().position(|t| t.id == vid) {
                    let mut list = tracks;
                    // Preserve any richer metadata from the clicked track item.
                    if let Some(existing) = list.get_mut(pos) {
                        if existing.thumbnail_url.is_none() {
                            existing.thumbnail_url = track.thumbnail_url.clone();
                        }
                        if existing.artists.is_empty() && !track.artists.is_empty() {
                            existing.artists = track.artists.clone();
                        }
                    }
                    g.queue.items = list;
                    g.queue.current_index = Some(pos);
                } else {
                    let mut seen: std::collections::HashSet<String> =
                        g.queue.items.iter().map(|t| t.id.clone()).collect();
                    for t in tracks {
                        if seen.insert(t.id.clone()) {
                            g.queue.items.push(t);
                        }
                    }
                }
                g.queue.peek_next().cloned()
            }
        };
        if let Some(next_t) = prefetch_next {
            st_arc.engine.prefetch_track(next_t.id);
        }
        let _ = app.emit_to("main", "queue-updated", true);
    });
}

#[tauri::command]
pub async fn get_queue(
    state: State<'_, Arc<TauriAppState>>,
    id: Option<String>,
) -> Result<Value, String> {
    let vid = id.unwrap_or_default();
    let (existing_items, has_multiple, auth_client, current_pl) = {
        let g = state.inner.lock().unwrap();
        let items: Vec<Value> = g.queue.items.iter().map(track_to_js_item).collect();
        let has_multi = g.queue.items.len() > 1
            && (vid.is_empty() || g.queue.items.iter().any(|t| t.id == vid));
        (
            items,
            has_multi,
            g.auth_ytm.clone(),
            g.queue_playlist_id.clone(),
        )
    };
    if has_multiple || vid.is_empty() {
        return Ok(json!({
            "ok": true,
            "page": {
                "title": "Up next",
                "subtitle": "",
                "thumbnail": "",
                "kind": "queue",
                "sections": [{ "title": "", "items": existing_items }]
            }
        }));
    }

    let up_next = match auth_client {
        Some(c) => match c.fetch_up_next(&vid, current_pl.as_deref()).await {
            Ok(v) if v.len() > 1 => Ok(v),
            Ok(v) => match fetch_up_next_public(&vid, current_pl.as_deref()).await {
                Ok(pub_v) if pub_v.len() > v.len() => Ok(pub_v),
                _ => Ok(v),
            },
            Err(_) => fetch_up_next_public(&vid, current_pl.as_deref()).await,
        },
        None => fetch_up_next_public(&vid, current_pl.as_deref()).await,
    };

    let items = match up_next {
        Ok(tracks) if !tracks.is_empty() => {
            let mut g = state.inner.lock().unwrap();
            let cur_matches = g.queue.current().is_some_and(|t| t.id == vid);
            if cur_matches && g.queue.items.len() <= 1 {
                if let Some(pos) = tracks.iter().position(|t| t.id == vid) {
                    g.queue.items = tracks.clone();
                    g.queue.current_index = Some(pos);
                } else {
                    let mut seen: std::collections::HashSet<String> =
                        g.queue.items.iter().map(|t| t.id.clone()).collect();
                    for t in &tracks {
                        if seen.insert(t.id.clone()) {
                            g.queue.items.push(t.clone());
                        }
                    }
                }
                g.queue.items.iter().map(track_to_js_item).collect()
            } else {
                tracks.iter().map(track_to_js_item).collect()
            }
        }
        _ => existing_items,
    };

    Ok(json!({
        "ok": true,
        "page": {
            "title": "Up next",
            "subtitle": "",
            "thumbnail": "",
            "kind": "queue",
            "sections": [{ "title": "", "items": items }]
        }
    }))
}

#[tauri::command(async)]
pub fn queue_get(state: State<'_, Arc<TauriAppState>>) -> Value {
    let g = state.inner.lock().unwrap();
    let items: Vec<Value> = g.queue.items.iter().map(track_to_js_item).collect();
    json!({
        "ok": true,
        "items": items,
        "index": g.queue.current_index.map(|i| i as i64).unwrap_or(-1)
    })
}

#[tauri::command(async)]
pub fn queue_set(state: State<'_, Arc<TauriAppState>>, items: Value) -> Value {
    let (raw_items, explicit_index) = if let Some(arr) = items.as_array() {
        (arr.clone(), None)
    } else if let Some(obj) = items.as_object() {
        let arr = obj
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let idx = obj.get("index").and_then(|v| v.as_i64());
        (arr, idx)
    } else {
        (Vec::new(), None)
    };
    {
        let mut g = state.inner.lock().unwrap();
        g.queue.items = raw_items.iter().map(|v| js_item_to_track(v, "")).collect();
        if g.queue.items.is_empty() {
            g.queue.current_index = None;
        } else if let Some(idx) = explicit_index {
            if idx >= 0 && (idx as usize) < g.queue.items.len() {
                g.queue.current_index = Some(idx as usize);
            } else {
                g.queue.current_index = Some(0);
            }
        } else {
            g.queue.current_index = Some(
                g.queue
                    .current_index
                    .unwrap_or(0)
                    .min(g.queue.items.len() - 1),
            );
        }
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn queue_enqueue(state: State<'_, Arc<TauriAppState>>, item: Value) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        let t = js_item_to_track(&item, "");
        g.queue.enqueue_end(t);
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn queue_play_next(state: State<'_, Arc<TauriAppState>>, item: Value) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        let t = js_item_to_track(&item, "");
        g.queue.play_next(t);
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn queue_remove_video(state: State<'_, Arc<TauriAppState>>, video_id: String) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        if let Some(pos) = g.queue.items.iter().position(|t| t.id == video_id) {
            g.queue.remove(pos);
        }
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn queue_move_front(state: State<'_, Arc<TauriAppState>>, video_id: String) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        if let Some(pos) = g.queue.items.iter().position(|t| t.id == video_id) {
            let target = g
                .queue
                .current_index
                .map(|c| (c + 1).min(g.queue.items.len().saturating_sub(1)))
                .unwrap_or(0);
            if pos != target {
                g.queue.move_item(pos, target);
            }
        }
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn queue_clear(state: State<'_, Arc<TauriAppState>>) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        g.queue.clear_upcoming();
    }
    queue_get(state)
}

#[tauri::command(async)]
pub fn viz_active(state: State<'_, Arc<TauriAppState>>, on: bool) {
    state.inner.lock().unwrap().viz_active = on;
}

#[tauri::command(async)]
pub fn ui_hidden(state: State<'_, Arc<TauriAppState>>, hidden: bool) {
    state.inner.lock().unwrap().ui_hidden = hidden;
    state.wake_loop();
}

#[tauri::command(async)]
/// Current sleep-timer state in the shape the frontend tracks:
/// `null` when inactive, `{mode:"minutes", deadline:<epoch ms>}`, or
/// `{mode:"trackEnd"}`.
pub fn sleep_timer_state_json(state: &TauriAppState) -> Value {
    let g = state.inner.lock().unwrap();
    if g.sleep_track_end {
        json!({ "ok": true, "mode": "trackEnd" })
    } else if let Some(deadline) = g.sleep_deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        json!({
            "ok": true,
            "mode": "minutes",
            "deadline": now_ms + remaining.as_millis() as u64,
        })
    } else {
        Value::Null
    }
}

fn emit_sleep_timer_state(app: &AppHandle, state: &TauriAppState) -> Value {
    let payload = sleep_timer_state_json(state);
    let _ = app.emit_to("main", "sleep-timer-state", payload.clone());
    payload
}

#[tauri::command(async)]
pub fn sleep_timer_set_minutes(
    app: AppHandle,
    state: State<'_, Arc<TauriAppState>>,
    minutes: u64,
) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        g.sleep_track_end = false;
        let clamped = minutes.clamp(1, 24 * 60);
        g.sleep_deadline = Some(Instant::now() + Duration::from_secs(clamped.saturating_mul(60)));
    }
    emit_sleep_timer_state(&app, &state)
}

#[tauri::command(async)]
pub fn sleep_timer_set_track_end(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        g.sleep_deadline = None;
        g.sleep_track_end = true;
    }
    emit_sleep_timer_state(&app, &state)
}

#[tauri::command(async)]
pub fn sleep_timer_clear(app: AppHandle, state: State<'_, Arc<TauriAppState>>) -> Value {
    {
        let mut g = state.inner.lock().unwrap();
        g.sleep_deadline = None;
        g.sleep_track_end = false;
    }
    emit_sleep_timer_state(&app, &state)
}
