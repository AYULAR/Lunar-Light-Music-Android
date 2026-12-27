#![allow(unused_imports)]
use std::collections::HashSet;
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
    CookieJar, NetscapeCookie, YtmPlaylistTrack,
};
use llm_ytm::download::{default_download_dir, resolve_download_dir};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::state::{
    album_to_js_item, artist_to_js_item, fmt_duration, js_item_to_track, playlist_to_js_item,
    search_item_to_js, track_to_js_item, AuthStatusResponse, TauriAppState,
};

use super::*;

#[tauri::command]
pub async fn search_all(
    state: State<'_, Arc<TauriAppState>>,
    q: String,
    filter: Option<String>,
) -> Result<Value, String> {
    let q = q.trim().to_string();
    let filter_str = filter.unwrap_or_else(|| "all".to_string());
    let (f, _) = parse_search_filter(&filter_str);

    // 5-minute in-memory cache, mirroring the predecessor's search cache.
    let cache_key = search_cache_key(&q, &filter_str);
    if let Some(cached) = state.search_cache_get(&cache_key) {
        return Ok(cached);
    }

    // Mobile shows the first page of each category at once and asks for the rest after.
    if cfg!(mobile) {
        let (groups, more) = state.ytm.search_first(&q, f).await?;
        let mut result = search_groups_json(&groups);
        if more.is_empty() {
            state.search_cache_put(cache_key, result.clone());
            return Ok(result);
        }
        result["more"] = json!(true);
        let task = {
            let state = Arc::clone(state.inner());
            let key = cache_key.clone();
            let mut groups = groups;
            state.rt.clone().spawn(async move {
                let complete = state.ytm.search_more(&mut groups, more).await;
                let full = search_groups_json(&groups);
                // Searching again gets another chance at what is missing.
                if complete {
                    state.search_cache_put(key, full.clone());
                }
                full
            })
        };
        *state.search_rest.lock().unwrap() = Some((cache_key, task));
        return Ok(result);
    }

    let result = if f == SearchFilter::All {
        search_all_groups_response(Arc::clone(state.inner()), &q).await
    } else {
        search_filtered_response(Arc::clone(state.inner()), &q, f).await
    }?;
    if result.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        state.search_cache_put(cache_key, result.clone());
    }
    Ok(result)
}

/// Everything `search_all` found, once the pages it left out have arrived.
#[tauri::command]
pub async fn search_all_rest(
    state: State<'_, Arc<TauriAppState>>,
    q: String,
    filter: String,
) -> Result<Value, String> {
    let key = search_cache_key(&q, &filter);
    let task = state
        .search_rest
        .lock()
        .unwrap()
        .take_if(|(k, _)| *k == key);
    if let Some((_, task)) = task {
        if let Ok(full) = task.await {
            return Ok(full);
        }
    }
    Ok(state
        .search_cache_get(&key)
        .unwrap_or_else(|| json!({ "ok": false })))
}

fn parse_search_filter(filter: &str) -> (SearchFilter, &'static str) {
    match filter {
        "song" | "songs" => (SearchFilter::Tracks, "songs"),
        "video" | "videos" => (SearchFilter::Videos, "videos"),
        "album" | "albums" => (SearchFilter::Albums, "albums"),
        "artist" | "artists" => (SearchFilter::Artists, "artists"),
        "playlist" | "playlists" => (SearchFilter::Playlists, "playlists"),
        _ => (SearchFilter::All, "all"),
    }
}

fn search_cache_key(q: &str, filter: &str) -> String {
    format!(
        "{}:{}",
        parse_search_filter(filter).1,
        q.trim().to_lowercase()
    )
}

/// "All" view: composed full result sets per category.
async fn search_all_groups_response(state: Arc<TauriAppState>, q: &str) -> Result<Value, String> {
    let g = state.ytm.search_all_groups(q).await?;
    Ok(search_groups_json(&g))
}

fn search_groups_json(g: &llm_core::SearchGroups) -> Value {
    let videos = g
        .videos
        .iter()
        .map(|t| {
            let mut v = track_to_js_item(t);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("kind".to_string(), json!("video"));
            }
            v
        })
        .collect::<Vec<_>>();
    json!({
        "ok": true,
        "data": {
            "groups": {
                "songs": g.songs.iter().map(track_to_js_item).collect::<Vec<_>>(),
                "videos": videos,
                "albums": g.albums.iter().map(album_to_js_item).collect::<Vec<_>>(),
                "artists": g.artists.iter().map(artist_to_js_item).collect::<Vec<_>>(),
                "playlists": g.playlists.iter().map(playlist_to_js_item).collect::<Vec<_>>(),
            }
        }
    })
}

/// Filtered view: one category, first page + continuations.
async fn search_filtered_response(
    state: Arc<TauriAppState>,
    q: &str,
    f: SearchFilter,
) -> Result<Value, String> {
    match state.ytm.search_filtered(q, f).await {
        Ok(res) => {
            let mut songs = Vec::new();
            let mut videos = Vec::new();
            let mut albums = Vec::new();
            let mut artists = Vec::new();
            let mut playlists = Vec::new();
            for item in &res.items {
                match item {
                    SearchResultItem::Track(t) => {
                        if f == SearchFilter::Videos {
                            let mut v = track_to_js_item(t);
                            if let Some(obj) = v.as_object_mut() {
                                obj.insert("kind".to_string(), json!("video"));
                            }
                            videos.push(v);
                        } else {
                            songs.push(track_to_js_item(t));
                        }
                    }
                    SearchResultItem::Album(a) => albums.push(album_to_js_item(a)),
                    SearchResultItem::Artist(a) => artists.push(artist_to_js_item(a)),
                    SearchResultItem::Playlist(p) => playlists.push(playlist_to_js_item(p)),
                }
            }
            Ok(json!({
                "ok": true,
                "data": {
                    "groups": {
                        "songs": songs,
                        "videos": videos,
                        "albums": albums,
                        "artists": artists,
                        "playlists": playlists,
                    }
                }
            }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn search_suggestions(
    state: State<'_, Arc<TauriAppState>>,
    q: String,
) -> Result<Value, String> {
    let (terms, rich) = state.ytm.search_suggestions(&q).await?;
    Ok(json!({
        "ok": true,
        "suggestions": terms,
        "rich": rich.iter().map(search_item_to_js).collect::<Vec<_>>(),
    }))
}

#[tauri::command(async)]
pub fn get_home_cached(state: State<'_, Arc<TauriAppState>>) -> Value {
    let Some(ref cache) = state.home_cache_store else {
        return json!({ "ok": false });
    };
    let Some(entry) = cache.load() else {
        return json!({ "ok": false });
    };
    json!({
        "ok": true,
        "cached": true,
        "savedAt": entry.saved_at_ms,
        "authenticated": entry.authenticated,
        "page": entry.page
    })
}

#[tauri::command]
pub async fn get_home(state: State<'_, Arc<TauriAppState>>) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let auth_client = {
        let g = state.inner.lock().unwrap();
        g.auth_ytm.clone()
    };

    #[cfg(mobile)]
    if let Some(page) = mobile_home_page(&state, auth_client.as_ref()).await {
        if let Some(ref cache) = state.home_cache_store {
            let _ = cache.save(&page, auth_client.is_some());
        }
        return Ok(json!({ "ok": true, "page": page }));
    }

    if let Some(client) = auth_client {
        let (feed_res, hist_res) =
            tokio::join!(client.fetch_home_feed(None), client.fetch_history_tracks());
        if let Ok((sections, cont)) = feed_res {
            if !sections.is_empty() {
                {
                    let mut g = state.inner.lock().unwrap();
                    g.home_continuation = cont.clone();
                }
                let mut quick_picks: Vec<Value> = hist_res
                    .unwrap_or_default()
                    .iter()
                    .take(8)
                    .map(track_to_js_item)
                    .collect();
                if quick_picks.is_empty() {
                    for sec in &sections {
                        if let Some(items) = sec.get("items").and_then(|x| x.as_array()) {
                            for it in items {
                                let k = it.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                                if k == "song" || k == "video" {
                                    quick_picks.push(it.clone());
                                    if quick_picks.len() >= 8 {
                                        break;
                                    }
                                }
                            }
                        }
                        if quick_picks.len() >= 8 {
                            break;
                        }
                    }
                }
                let page = json!({
                    "title": "ホーム",
                    "subtitle": "",
                    "thumbnail": "",
                    "kind": "home",
                    "quickPicks": quick_picks,
                    "hasMore": cont.is_some(),
                    "sections": sections
                });
                if let Some(ref cache) = state.home_cache_store {
                    let _ = cache.save(&page, true);
                }
                return Ok(json!({
                    "ok": true,
                    "page": page
                }));
            }
        }
    }

    match state.ytm.fetch_home_feed().await {
        Ok(feed) => {
            let mut sections = Vec::new();
            if !feed.quick_picks.is_empty() {
                sections.push(json!({
                    "title": "クイックピック",
                    "items": feed.quick_picks.iter().map(track_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !feed.trending_tracks.is_empty() {
                sections.push(json!({
                    "title": "急上昇",
                    "items": feed.trending_tracks.iter().map(track_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !feed.new_albums.is_empty() {
                sections.push(json!({
                    "title": "おすすめアルバム",
                    "items": feed.new_albums.iter().map(album_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !feed.top_artists.is_empty() {
                sections.push(json!({
                    "title": "注目アーティスト",
                    "items": feed.top_artists.iter().map(artist_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !feed.chart_playlists.is_empty() {
                sections.push(json!({
                    "title": "おすすめプレイリスト",
                    "items": feed.chart_playlists.iter().map(playlist_to_js_item).collect::<Vec<_>>()
                }));
            }
            let quick_picks_js: Vec<Value> = feed
                .quick_picks
                .iter()
                .take(8)
                .map(track_to_js_item)
                .collect();
            let page = json!({
                "title": "ホーム",
                "subtitle": "",
                "thumbnail": "",
                "kind": "home",
                "quickPicks": quick_picks_js,
                "hasMore": false,
                "sections": sections
            });
            if let Some(ref cache) = state.home_cache_store {
                let _ = cache.save(&page, false);
            }
            Ok(json!({
                "ok": true,
                "page": page
            }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[cfg_attr(not(mobile), allow(dead_code))]
fn account_name(state: &TauriAppState) -> String {
    let g = state.inner.lock().unwrap();
    g.auth_meta
        .as_ref()
        .and_then(|m| m.account_name.clone())
        .unwrap_or_default()
}

/// Mobile home: the account's own feed when signed in, otherwise recommendations grown
/// from the play history. `None` falls back to the plain charts.
#[cfg_attr(not(mobile), allow(dead_code))]
async fn mobile_home_page(
    state: &TauriAppState,
    auth: Option<&AuthenticatedYtmClient>,
) -> Option<Value> {
    use crate::home_feed::{
        build_guest_page, pick_seeds, split_quick_picks, with_straplines, RelatedShelves,
    };
    if let Some(client) = auth {
        if let Ok((sections, cont)) = client.fetch_home_feed(None).await {
            if !sections.is_empty() {
                let has_more = cont.is_some();
                state.inner.lock().unwrap().home_continuation = cont;
                let (quick_picks, sections) =
                    split_quick_picks(with_straplines(sections, &account_name(state)));
                return Some(json!({
                    "title": "ホーム", "subtitle": "", "thumbnail": "", "kind": "home",
                    "quickPicks": quick_picks, "hasMore": has_more, "sections": sections
                }));
            }
        }
    }

    let played = state
        .sqlite_store
        .as_ref()
        .and_then(|db| db.recent_tracks(60).ok())
        .unwrap_or_default();
    let seeds = pick_seeds(&played);
    let related = |i: usize| {
        let seed = seeds.get(i).cloned();
        async move {
            let seed = seed?;
            let shelves = state.ytm.fetch_related_shelves(&seed.id).await.ok()?;
            Some(RelatedShelves { seed, shelves })
        }
    };
    let (home, explore, r0, r1, r2) = tokio::join!(
        state.ytm.fetch_guest_home(None),
        state.ytm.fetch_guest_explore(),
        related(0),
        related(1),
        related(2)
    );
    let (home, cont) = home.unwrap_or_default();
    let explore = explore.unwrap_or_default();
    let related: Vec<_> = [r0, r1, r2].into_iter().flatten().collect();
    if home.is_empty() && explore.is_empty() && related.is_empty() {
        return None;
    }
    let page = build_guest_page(&played, related, home, explore, cont.is_some());
    state.inner.lock().unwrap().home_guest_continuation = cont;
    Some(page)
}

#[tauri::command]
pub async fn get_home_more(state: State<'_, Arc<TauriAppState>>) -> Result<Value, String> {
    #[cfg(mobile)]
    {
        let guest = {
            let mut g = state.inner.lock().unwrap();
            let next = g.home_guest_continuation.take();
            next.filter(|_| g.home_continuation.is_none())
        };
        if let Some(next) = guest {
            return Ok(match state.ytm.fetch_guest_home(Some(&next)).await {
                Ok((sections, next)) => {
                    let has_more = next.is_some();
                    state.inner.lock().unwrap().home_guest_continuation = next;
                    json!({
                        "ok": true,
                        "sections": crate::home_feed::with_straplines(sections, ""),
                        "hasMore": has_more
                    })
                }
                Err(e) => {
                    state.inner.lock().unwrap().home_guest_continuation = Some(next);
                    json!({ "ok": false, "error": e })
                }
            });
        }
    }
    let (auth_client, token) = {
        let mut g = state.inner.lock().unwrap();
        (g.auth_ytm.clone(), g.home_continuation.take())
    };
    let (Some(client), Some(tok)) = (auth_client, token) else {
        return Ok(json!({ "ok": true, "sections": [], "hasMore": false }));
    };
    match client.fetch_home_feed(Some(&tok)).await {
        Ok((sections, next_cont)) => {
            let has_more = next_cont.is_some();
            state.inner.lock().unwrap().home_continuation = next_cont;
            #[cfg(mobile)]
            let sections = crate::home_feed::with_straplines(sections, &account_name(&state));
            Ok(json!({ "ok": true, "sections": sections, "hasMore": has_more }))
        }
        Err(e) => {
            // Kept, so that the next try goes on from here.
            let mut g = state.inner.lock().unwrap();
            if g.home_continuation.is_none() {
                g.home_continuation = Some(tok);
            }
            Ok(json!({ "ok": false, "error": e }))
        }
    }
}

#[tauri::command]
pub async fn open_artist(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
) -> Result<Value, String> {
    let quick = if cfg!(mobile) {
        state.ytm.fetch_artist_once(&id).await.ok()
    } else {
        None
    };
    let detail = match quick {
        Some(a) => Ok(a),
        None => state.ytm.fetch_artist_detail(&id).await,
    };
    match detail {
        Ok(a) => {
            let mut sections = Vec::new();
            if !a.tracks.is_empty() {
                sections.push(json!({
                    "title": "人気の曲",
                    "items": a.tracks.iter().map(track_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !a.albums.is_empty() {
                sections.push(json!({
                    "title": "アルバム",
                    "items": a.albums.iter().map(album_to_js_item).collect::<Vec<_>>()
                }));
            }
            if !a.playlists.is_empty() {
                sections.push(json!({
                    "title": "プレイリスト",
                    "items": a.playlists.iter().map(playlist_to_js_item).collect::<Vec<_>>()
                }));
            }
            let play_all = a.tracks.first().map(track_to_js_item);
            Ok(json!({
                "ok": true,
                "page": {
                    "title": a.name,
                    "subtitle": a.description.unwrap_or_default(),
                    "thumbnail": a.header_image_url.unwrap_or_default(),
                    "kind": "artist",
                    "playAll": play_all,
                    "sections": sections
                }
            }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn open_album(state: State<'_, Arc<TauriAppState>>, id: String) -> Result<Value, String> {
    match state.ytm.fetch_album_detail(&id).await {
        Ok(a) => {
            let mut sub_parts = vec![a.artists.join(", ")];
            if let Some(y) = a.year {
                sub_parts.push(y.to_string());
            }
            let mut items: Vec<Value> = a
                .tracks
                .iter()
                .map(|t| {
                    let mut v = track_to_js_item(t);
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("playlistId".into(), json!(id));
                    }
                    v
                })
                .collect();
            let play_all = items.first().cloned();
            Ok(json!({
                "ok": true,
                "page": {
                    "title": a.name,
                    "subtitle": sub_parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • "),
                    "thumbnail": a.cover_url.unwrap_or_default(),
                    "kind": "album",
                    "playAll": play_all,
                    "sections": [{
                        "title": "収録曲",
                        "items": std::mem::take(&mut items)
                    }]
                }
            }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

fn playlist_items(tracks: &[YtmPlaylistTrack], bare_id: &str) -> Vec<Value> {
    tracks
        .iter()
        .map(|pt| {
            let mut v = track_to_js_item(&pt.track);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("playlistId".into(), json!(bare_id));
            }
            v
        })
        .collect()
}

fn playlist_secs(tracks: &[YtmPlaylistTrack]) -> u64 {
    tracks.iter().filter_map(|t| t.track.duration_secs).sum()
}

fn playlist_subtitle(base: &str, count: usize, total_secs: u64) -> String {
    let mut parts = Vec::new();
    if !base.is_empty() {
        parts.push(base.to_string());
    }
    parts.push(format!("{count}曲"));
    if total_secs > 0 {
        parts.push(fmt_duration(Some(total_secs)));
    }
    parts.join(" • ")
}

/// The tracks after the first page of [`open_playlist`]. `seen` is the ids it had;
/// `secs` and `subtitle` come from its `more`.
#[tauri::command]
pub async fn open_playlist_rest(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
    token: String,
    seen: Vec<String>,
    secs: u64,
    subtitle: String,
) -> Result<Value, String> {
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(client) = client else {
        return Ok(json!({ "ok": false }));
    };
    let mut seen: HashSet<String> = seen.into_iter().collect();
    let shown = seen.len();
    let (tracks, complete) = client.fetch_playlist_rest(token, &mut seen).await;
    let items = playlist_items(&tracks, bare_playlist_id(&id));
    let subtitle = playlist_subtitle(
        &subtitle,
        shown + items.len(),
        secs + playlist_secs(&tracks),
    );
    Ok(json!({ "ok": true, "complete": complete, "items": items, "subtitle": subtitle }))
}

/// A page ahead of the tap: `open_playlist`, `open_album` or `open_artist`.
/// Does nothing on mobile data or offline.
#[tauri::command]
pub async fn prefetch_page(
    state: State<'_, Arc<TauriAppState>>,
    kind: String,
    id: String,
) -> Result<Value, String> {
    #[cfg(target_os = "android")]
    if crate::android_media::is_on_mobile_data() != Some(false) {
        return Ok(json!({ "ok": false }));
    }
    match kind.as_str() {
        "playlist" => open_playlist(state, id).await,
        "album" => open_album(state, id).await,
        "artist" => open_artist(state, id).await,
        _ => Ok(json!({ "ok": false })),
    }
}

#[tauri::command]
pub async fn open_playlist(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let auth_client = state.inner.lock().unwrap().auth_ytm.clone();
    let bare = bare_playlist_id(&id).to_string();

    if let Some(client) = auth_client {
        // Mobile shows the first page at once and asks for the rest afterwards.
        let fetched = if cfg!(mobile) {
            client.fetch_playlist_start(&id).await
        } else {
            client.fetch_playlist_page(&id).await.map(|p| (p, None))
        };
        if let Ok((p, more)) = fetched {
            let items = playlist_items(&p.tracks, &bare);
            let total_secs = playlist_secs(&p.tracks);
            let play_all = items.first().cloned();
            let subtitle = if more.is_some() {
                p.subtitle.clone()
            } else {
                playlist_subtitle(&p.subtitle, items.len(), total_secs)
            };
            let mut page = json!({
                "title": p.title,
                "subtitle": subtitle,
                "description": p.description,
                "thumbnail": p.thumbnail,
                "kind": "playlist",
                "owned": p.owned,
                "playAll": play_all,
                "sections": [{
                    "title": "収録曲",
                    "items": items
                }]
            });
            if let Some(token) = more {
                page["more"] = json!({
                    "token": token,
                    "secs": total_secs,
                    "subtitle": p.subtitle,
                });
            }
            return Ok(json!({ "ok": true, "page": page }));
        }
    }

    match state.ytm.fetch_playlist_detail(&id).await {
        Ok(p) => {
            let items: Vec<Value> = p
                .tracks
                .iter()
                .map(|t| {
                    let mut v = track_to_js_item(t);
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("playlistId".into(), json!(bare));
                    }
                    v
                })
                .collect();
            let total_secs: u64 = p.tracks.iter().filter_map(|t| t.duration_secs).sum();
            let mut sub_parts = Vec::new();
            if let Some(author) = p.author.filter(|s| !s.is_empty()) {
                sub_parts.push(author);
            }
            sub_parts.push(format!("{}曲", items.len()));
            if total_secs > 0 {
                sub_parts.push(fmt_duration(Some(total_secs)));
            }
            let play_all = items.first().cloned();
            Ok(json!({
                "ok": true,
                "page": {
                    "title": p.name,
                    "subtitle": sub_parts.join(" • "),
                    "description": "",
                    "thumbnail": p.thumbnail_url.unwrap_or_default(),
                    "kind": "playlist",
                    "owned": Value::Null,
                    "playAll": play_all,
                    "sections": [{
                        "title": "収録曲",
                        "items": items
                    }]
                }
            }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn get_lyrics(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
    title: String,
    artist: String,
    duration: f64,
) -> Result<Value, String> {
    Ok(lyrics_for(state.inner(), &id, &title, &artist, duration).await)
}

pub(crate) async fn lyrics_for(
    state: &Arc<TauriAppState>,
    id: &str,
    title: &str,
    artist: &str,
    duration: f64,
) -> Value {
    let fetch = fetch_lyrics_json(state, id, title, artist, duration);
    match &state.lyrics_cache {
        Some(cache) => cache.get_or_fetch(id, fetch).await,
        None => fetch.await,
    }
}

fn lyrics_json(data: &llm_core::LyricsData) -> Value {
    if data.synced.is_empty() {
        return json!({ "ok": true, "lines": data.plain, "source": data.source });
    }
    let synced: Vec<Value> = data
        .synced
        .iter()
        .map(|l| json!({ "t": l.time_secs, "text": l.text }))
        .collect();
    json!({
        "ok": true,
        "synced": synced,
        "lines": data.synced.iter().map(|l| l.text.clone()).collect::<Vec<_>>(),
        "source": data.source,
    })
}

/// Lyrics to choose from. With an empty `query` the song's own name is searched for.
#[tauri::command]
pub async fn search_lyrics(
    state: State<'_, Arc<TauriAppState>>,
    query: String,
    title: String,
    artist: String,
) -> Result<Value, String> {
    let (query, found) = state.ytm.search_lyrics(&query, &title, &artist).await;
    Ok(match found {
        Ok(matches) => json!({
            "ok": true,
            "query": query,
            "items": matches.iter().map(|m| json!({
                "title": m.title,
                "artist": m.artist,
                "duration": m.duration_secs,
                "lyrics": lyrics_json(&m.data),
            })).collect::<Vec<_>>(),
        }),
        Err(e) => json!({ "ok": false, "query": query, "error": e }),
    })
}

/// Keeps the lyrics the user chose for a song.
#[tauri::command]
pub async fn pick_lyrics(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
    lyrics: Value,
) -> Result<(), String> {
    match &state.lyrics_cache {
        Some(cache) => cache.pick(&id, &lyrics),
        None => Err("この端末では歌詞を保存できません".to_string()),
    }
}

async fn fetch_lyrics_json(
    state: &Arc<TauriAppState>,
    id: &str,
    title: &str,
    artist: &str,
    duration: f64,
) -> Value {
    let dur = if duration > 0.0 {
        Some(duration.round() as u64)
    } else {
        None
    };
    match state
        .ytm
        .fetch_lyrics(id, title, artist, dur, cfg!(mobile))
        .await
    {
        Ok(data) if !data.synced.is_empty() || !data.plain.is_empty() => lyrics_json(&data),
        Ok(_) => json!({ "ok": false, "error": "歌詞が見つかりませんでした" }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[tauri::command]
pub async fn get_library(
    state: State<'_, Arc<TauriAppState>>,
    fresh: Option<bool>,
) -> Result<Value, String> {
    #[cfg(mobile)]
    if fresh == Some(true) {
        state.mobile_page_cache_invalidate("library");
    }
    #[cfg(not(mobile))]
    let _ = fresh;
    #[cfg(mobile)]
    if let Some(cached) = state.mobile_page_cache_get("library", std::time::Duration::from_secs(60))
    {
        return Ok(cached);
    }
    state.wait_for_auth_ready().await;
    let client = {
        let g = state.inner.lock().unwrap();
        g.auth_ytm.clone()
    };
    let Some(client) = client else {
        return Ok(json!({
            "ok": false,
            "needsLogin": true,
            "error": "設定画面の「YouTube Music 認証」からログインしてください"
        }));
    };
    match client.fetch_library_landing().await {
        Ok((items, account_name)) => {
            let resp = json!({
                "ok": true,
                "page": {
                    "title": "ライブラリ",
                    "subtitle": account_name.unwrap_or_else(|| "認証済み".to_string()),
                    "thumbnail": "",
                    "kind": "library",
                    "sections": [{
                        "title": "",
                        "items": items
                    }]
                }
            });
            #[cfg(mobile)]
            state.mobile_page_cache_put("library", resp.clone());
            Ok(resp)
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn get_history(state: State<'_, Arc<TauriAppState>>) -> Result<Value, String> {
    #[cfg(mobile)]
    if let Some(cached) = state.mobile_page_cache_get("history", std::time::Duration::from_secs(60))
    {
        return Ok(cached);
    }
    state.wait_for_auth_ready().await;
    let client = {
        let g = state.inner.lock().unwrap();
        g.auth_ytm.clone()
    };
    let Some(client) = client else {
        return Ok(json!({
            "ok": true,
            "page": {
                "title": "履歴",
                "subtitle": "ログインが必要です",
                "thumbnail": "",
                "kind": "history",
                "sections": []
            }
        }));
    };
    #[cfg(mobile)]
    const HISTORY_PAGES: usize = 2;
    #[cfg(not(mobile))]
    const HISTORY_PAGES: usize = 6;
    match client.fetch_history_items(HISTORY_PAGES).await {
        Ok(items) => {
            let js_items: Vec<Value> = items.iter().map(|i| track_to_js_item(&i.track)).collect();
            let subtitle = if js_items.is_empty() {
                "再生履歴がありません"
            } else {
                ""
            };
            let sections = if js_items.is_empty() {
                vec![]
            } else {
                vec![json!({
                    "title": "最近再生した曲",
                    "items": js_items
                })]
            };
            let resp = json!({
                "ok": true,
                "page": {
                    "title": "履歴",
                    "subtitle": subtitle,
                    "thumbnail": "",
                    "kind": "history",
                    "sections": sections
                }
            });
            #[cfg(mobile)]
            state.mobile_page_cache_put("history", resp.clone());
            Ok(resp)
        }
        Err(e) => Ok(json!({
            "ok": false,
            "error": e,
            "page": {
                "title": "履歴",
                "subtitle": "履歴を取得できませんでした",
                "thumbnail": "",
                "kind": "history",
                "sections": []
            }
        })),
    }
}

#[tauri::command]
pub async fn stats_get(
    state: State<'_, Arc<TauriAppState>>,
    range: Option<String>,
) -> Result<Value, String> {
    let range_str = range.unwrap_or_else(|| "30d".to_string());
    let rng = match range_str.as_str() {
        "7d" => StatsRange::Days7,
        "365d" => StatsRange::Days365,
        "all" => StatsRange::All,
        _ => StatsRange::Days30,
    };
    let Some(ref db) = state.sqlite_store else {
        return Ok(json!({
            "ok": true,
            "stats": {
                "range": range_str,
                "totalPlays": 0,
                "totalSec": 0,
                "uniqueTracks": 0,
                "uniqueArtists": 0,
                "streakDays": 0,
                "peakHour": null,
                "topTracks": [],
                "topArtists": [],
                "hourly": vec![0u64; 24],
                "weekdays": vec![0u64; 7],
            }
        }));
    };
    #[cfg(mobile)]
    let mut summary = {
        let db_clone = Arc::clone(db);
        tokio::task::spawn_blocking(move || db_clone.query_stats(rng))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    };
    #[cfg(not(mobile))]
    let mut summary = db.query_stats(rng).unwrap_or_default();

    // Concurrently resolve missing artist avatars (cached in SQLite; negative cache 10 min)
    let miss_ttl = std::time::Duration::from_secs(600);
    let to_resolve: Vec<(usize, String, Option<String>)> = {
        let mut g = state.inner.lock().unwrap();
        g.artist_avatar_misses
            .retain(|_, ts| ts.elapsed() < miss_ttl);
        summary
            .top_artists
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.avatar_url.as_deref().is_none_or(|s| s.is_empty())
                    && !g.artist_avatar_misses.contains_key(&a.artist_name)
            })
            .map(|(idx, a)| (idx, a.artist_name.clone(), a.artist_id.clone()))
            .collect()
    };

    #[cfg(mobile)]
    if !to_resolve.is_empty() {
        // On mobile, never block stats_get on avatar network lookups; warm SQLite cache in background.
        let ytm = state.ytm.clone();
        let db_bg = Arc::clone(db);
        let state_bg = Arc::clone(&state);
        tokio::spawn(async move {
            let mut set = tokio::task::JoinSet::new();
            for (_, name, artist_id) in to_resolve {
                let ytm_c = ytm.clone();
                set.spawn(async move {
                    let res = tokio::time::timeout(
                        std::time::Duration::from_secs(4),
                        ytm_c.resolve_artist_avatar(&name, artist_id.as_deref()),
                    )
                    .await
                    .ok()
                    .flatten();
                    (name, artist_id, res)
                });
            }
            while let Some(joined) = set.join_next().await {
                if let Ok((name, fallback_id, res)) = joined {
                    if let Some((resolved_id, url)) = res {
                        let final_id = resolved_id.or(fallback_id);
                        let _ = db_bg.put_artist_avatar(&name, final_id.as_deref(), &url);
                    } else {
                        let mut g = state_bg.inner.lock().unwrap();
                        g.artist_avatar_misses
                            .insert(name, std::time::Instant::now());
                    }
                }
            }
        });
    }
    #[cfg(not(mobile))]
    if !to_resolve.is_empty() {
        let mut set = tokio::task::JoinSet::new();
        for (idx, name, artist_id) in to_resolve {
            let ytm = state.ytm.clone();
            set.spawn(async move {
                let res = tokio::time::timeout(
                    std::time::Duration::from_secs(4),
                    ytm.resolve_artist_avatar(&name, artist_id.as_deref()),
                )
                .await
                .ok()
                .flatten();
                (idx, name, artist_id, res)
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((idx, name, fallback_id, res)) = joined {
                if let Some((resolved_id, url)) = res {
                    let final_id = resolved_id.or(fallback_id);
                    let _ = db.put_artist_avatar(&name, final_id.as_deref(), &url);
                    if let Some(a) = summary.top_artists.get_mut(idx) {
                        a.avatar_url = Some(url);
                        if a.artist_id.is_none() {
                            a.artist_id = final_id;
                        }
                    }
                } else {
                    let mut g = state.inner.lock().unwrap();
                    g.artist_avatar_misses
                        .insert(name, std::time::Instant::now());
                }
            }
        }
    }

    let top_tracks: Vec<Value> = summary
        .top_tracks
        .iter()
        .map(|t| {
            json!({
                "id": t.video_id,
                "title": t.title,
                "artist": t.artist,
                "album": "",
                "thumbnail": t.thumbnail_url.clone().unwrap_or_default(),
                "plays": t.plays,
                "sec": t.total_secs,
                "duration": fmt_duration(None),
            })
        })
        .collect();
    let top_artists: Vec<Value> = summary
        .top_artists
        .iter()
        .map(|a| {
            json!({
                "name": a.artist_name,
                "artistId": a.artist_id.clone().unwrap_or_default(),
                "plays": a.plays,
                "sec": a.total_secs,
                "thumbnail": a.avatar_url.clone().unwrap_or_default(),
                "trackCount": a.track_count,
            })
        })
        .collect();
    let peak_hour = summary
        .hourly_secs
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| *v)
        .filter(|(_, v)| **v > 0)
        .map(|(h, _)| h);

    Ok(json!({
        "ok": true,
        "stats": {
            "range": range_str,
            "totalPlays": summary.total_plays,
            "totalSec": summary.total_secs,
            "uniqueTracks": summary.unique_tracks,
            "uniqueArtists": summary.unique_artists,
            "streakDays": summary.streak_days,
            "peakHour": peak_hour,
            "topTracks": top_tracks,
            "topArtists": top_artists,
            "hourly": summary.hourly_secs,
            "weekdays": summary.weekday_secs,
        }
    }))
}

#[tauri::command(async)]
pub fn stats_clear(state: State<'_, Arc<TauriAppState>>) -> Value {
    if let Some(ref db) = state.sqlite_store {
        let _ = db.clear_stats();
    }
    json!({ "ok": true })
}

#[tauri::command]
pub async fn history_delete_item(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.delete_history_item(&id).await {
        Ok(done) => {
            #[cfg(mobile)]
            if done {
                state.mobile_page_cache_invalidate("history");
            }
            Ok(json!({ "ok": done }))
        }
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn library_save_track(
    state: State<'_, Arc<TauriAppState>>,
    id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    if !is_valid_video_id(&id) {
        return Ok(json!({ "ok": false, "error": "不正な曲IDです" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.rate_track(&id, true).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlists_mine(state: State<'_, Arc<TauriAppState>>) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です", "items": [] }));
    };
    match c.fetch_my_playlists().await {
        Ok(items) => Ok(json!({ "ok": true, "items": items })),
        Err(e) => Ok(json!({ "ok": false, "error": e, "items": [] })),
    }
}

#[tauri::command]
pub async fn playlist_create(
    state: State<'_, Arc<TauriAppState>>,
    payload: Value,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Ok(json!({ "ok": false, "error": "タイトルを入力してください" }));
    }
    let video_ids: Vec<String> = payload
        .get("videoIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .filter(|s| is_valid_video_id(s))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    let privacy = match payload
        .get("privacy")
        .and_then(|v| v.as_str())
        .unwrap_or("PRIVATE")
    {
        "PUBLIC" => "PUBLIC",
        "UNLISTED" => "UNLISTED",
        _ => "PRIVATE",
    };
    let description = payload
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c
        .create_playlist(&title, &video_ids, privacy, description.as_deref())
        .await
    {
        Ok(id) => Ok(json!({ "ok": true, "id": id })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_add_videos(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
    video_ids: Vec<String>,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let valid_ids: Vec<String> = video_ids
        .into_iter()
        .filter(|v| is_valid_video_id(v))
        .collect();
    if playlist_id.trim().is_empty() || valid_ids.is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.add_videos_to_playlist(&playlist_id, &valid_ids).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_remove_videos(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
    video_ids: Vec<String>,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let valid_ids: Vec<String> = video_ids
        .into_iter()
        .filter(|v| is_valid_video_id(v))
        .collect();
    if playlist_id.trim().is_empty() || valid_ids.is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c
        .remove_videos_from_playlist(&playlist_id, &valid_ids)
        .await
    {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_add_to_library(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    if playlist_id.trim().is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.set_playlist_library_saved(&playlist_id, true).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_remove_from_library(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    if playlist_id.trim().is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.set_playlist_library_saved(&playlist_id, false).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_rename(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
    name: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    let title = name.trim();
    if playlist_id.trim().is_empty() || title.is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.rename_playlist(&playlist_id, title).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_set_description(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
    description: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    if playlist_id.trim().is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.set_playlist_description(&playlist_id, &description).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}

#[tauri::command]
pub async fn playlist_delete(
    state: State<'_, Arc<TauriAppState>>,
    playlist_id: String,
) -> Result<Value, String> {
    state.wait_for_auth_ready().await;
    if playlist_id.trim().is_empty() {
        return Ok(json!({ "ok": false, "error": "対象が不正です" }));
    }
    let client = state.inner.lock().unwrap().auth_ytm.clone();
    let Some(c) = client else {
        return Ok(json!({ "ok": false, "error": "ログインが必要です" }));
    };
    match c.delete_playlist(&playlist_id).await {
        Ok(()) => Ok(json!({ "ok": true })),
        Err(e) => Ok(json!({ "ok": false, "error": e })),
    }
}
