//! Turns what was found into the items the screens show. From Lunar's `state.rs`.

use llm_core::{AlbumSummary, ArtistSummary, PlaylistSummary, SearchResultItem, Track};
use serde_json::{json, Value};

pub fn fmt_duration(secs: Option<u64>) -> String {
    let Some(s) = secs else {
        return String::new();
    };
    let m = s / 60;
    let rem = s % 60;
    format!("{}:{:02}", m, rem)
}

pub fn track_to_js_item(t: &Track) -> Value {
    let artist_name = t.artists.join(", ");
    let mut parts = Vec::new();
    if !artist_name.is_empty() {
        parts.push(artist_name.clone());
    }
    if let Some(ref alb) = t.album {
        if !alb.is_empty() {
            parts.push(alb.clone());
        }
    }
    json!({
        "id": t.id,
        "title": t.title,
        "subtitle": parts.join(" • "),
        "kind": "song",
        "thumbnail": t.thumbnail_url.clone().unwrap_or_default(),
        "artistId": t.artist_id.clone().unwrap_or_default(),
        "artistName": artist_name,
        "albumId": t.album_id.clone().unwrap_or_default(),
        "albumName": t.album.clone().unwrap_or_default(),
        "duration": fmt_duration(t.duration_secs),
        "durationSecs": t.duration_secs,
    })
}

pub fn album_to_js_item(a: &AlbumSummary) -> Value {
    let mut parts = Vec::new();
    if !a.album_type.is_empty() {
        parts.push(a.album_type.clone());
    }
    let artist_name = a.artists.join(", ");
    if !artist_name.is_empty() {
        parts.push(artist_name.clone());
    }
    if let Some(y) = a.year {
        parts.push(y.to_string());
    }
    json!({
        "id": a.id,
        "title": a.name,
        "subtitle": parts.join(" • "),
        "kind": "album",
        "thumbnail": a.cover_url.clone().unwrap_or_default(),
        "artistId": a.artist_id.clone().unwrap_or_default(),
        "artistName": artist_name,
    })
}

pub fn artist_to_js_item(a: &ArtistSummary) -> Value {
    let sub = a
        .subscriber_count
        .map(|n| format!("登録者 {}", n))
        .unwrap_or_else(|| "アーティスト".to_string());
    json!({
        "id": a.id,
        "title": a.name,
        "subtitle": sub,
        "kind": "artist",
        "thumbnail": a.avatar_url.clone().unwrap_or_default(),
    })
}

pub fn playlist_to_js_item(p: &PlaylistSummary) -> Value {
    let mut parts = Vec::new();
    if let Some(ref auth) = p.author {
        if !auth.is_empty() {
            parts.push(auth.clone());
        }
    }
    if let Some(cnt) = p.track_count {
        parts.push(format!("{}曲", cnt));
    }
    json!({
        "id": p.id,
        "title": p.name,
        "subtitle": parts.join(" • "),
        "kind": "playlist",
        "thumbnail": p.thumbnail_url.clone().unwrap_or_default(),
    })
}

pub fn search_item_to_js(item: &SearchResultItem) -> Value {
    match item {
        SearchResultItem::Track(t) => track_to_js_item(t),
        SearchResultItem::Album(a) => album_to_js_item(a),
        SearchResultItem::Artist(a) => artist_to_js_item(a),
        SearchResultItem::Playlist(p) => playlist_to_js_item(p),
    }
}

pub fn parse_duration_str(raw: &str) -> Option<u64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut total = 0u64;
    for p in parts {
        let n = p.trim().parse::<u64>().ok()?;
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    if total > 0 {
        Some(total)
    } else {
        None
    }
}

pub fn js_item_to_track(v: &Value, fallback_id: &str) -> Track {
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_id)
        .to_string();
    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or(&id)
        .to_string();
    let artist = v
        .get("artistName")
        .or_else(|| v.get("artist"))
        .and_then(|x| x.as_str())
        .or_else(|| {
            v.get("subtitle")
                .and_then(|x| x.as_str())
                .and_then(|s| s.split(" • ").next())
        })
        .unwrap_or("YouTube Music");
    let thumbnail_url = v
        .get("thumbnail")
        .or_else(|| v.get("artwork"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let artist_id = v
        .get("artistId")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let album = v
        .get("albumName")
        .or_else(|| v.get("album"))
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let album_id = v
        .get("albumId")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    Track {
        id,
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![artist.to_string()]
        },
        artist_id,
        album,
        album_id,
        duration_secs: v.get("durationSecs").and_then(|x| x.as_u64()).or_else(|| {
            v.get("duration")
                .and_then(|x| x.as_str())
                .and_then(parse_duration_str)
        }),
        thumbnail_url,
    }
}

