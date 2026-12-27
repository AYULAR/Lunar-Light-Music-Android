//! Album pages read directly.
//!
//! For an album with music videos in it `rustypipe` also opens the album's playlist, and
//! gives up on the whole album when that playlist is empty. The page itself has every song.

use llm_core::{AlbumDetail, Track};
use serde_json::{json, Value};

use crate::cookies::{
    extract_last_thumbnail, extract_runs_text, find_first_object_by_key, parse_list_item_track,
};
use crate::YtmClient;

impl YtmClient {
    pub(crate) async fn fetch_album_page(&self, album_id: &str) -> Result<AlbumDetail, String> {
        let body = json!({ "browseId": album_id });
        let page = self
            .post_guest_fields("browse", body, "", ("ja", "JP"), None)
            .await?;
        parse_album_page(&page, album_id)
            .ok_or_else(|| format!("Unexpected album page: {album_id}"))
    }
}

fn parse_album_page(page: &Value, album_id: &str) -> Option<AlbumDetail> {
    let header = find_first_object_by_key(page, "musicResponsiveHeaderRenderer")?;
    let name = extract_runs_text(header.get("title"));
    let shelf = find_first_object_by_key(page, "musicShelfRenderer")?;
    let artist_runs = header
        .pointer("/straplineTextOne/runs")
        .and_then(|r| r.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let artist_id = artist_runs.iter().find_map(|run| {
        run.pointer("/navigationEndpoint/browseEndpoint/browseId")?
            .as_str()
            .filter(|id| id.starts_with("UC"))
            .map(str::to_string)
    });
    let artists: Vec<String> = artist_runs
        .iter()
        .filter_map(|run| run.get("text")?.as_str())
        .map(str::trim)
        .filter(|t| !matches!(*t, "" | "&" | "," | "、" | "•"))
        .map(str::to_string)
        .collect();
    let cover_url = extract_last_thumbnail(header.get("thumbnail"));
    let tracks: Vec<Track> = shelf
        .get("contents")?
        .as_array()?
        .iter()
        .filter_map(|item| parse_list_item_track(item.get("musicResponsiveListItemRenderer")?))
        .map(|mut t| {
            if t.artists.is_empty() {
                t.artists = artists.clone();
                t.artist_id = artist_id.clone();
            }
            t.thumbnail_url = t.thumbnail_url.or_else(|| cover_url.clone());
            t.album = Some(name.clone());
            t.album_id = Some(album_id.to_string());
            t
        })
        .collect();
    if name.is_empty() || tracks.is_empty() {
        return None;
    }
    // "アルバム • 1999年"
    let subtitle = extract_runs_text(header.get("subtitle"));
    let mut parts = subtitle.split(" • ").map(str::trim);
    let album_type = parts.next().unwrap_or("アルバム").to_string();
    let year = parts.find_map(|p| p.trim_end_matches('年').parse().ok());
    let description = header
        .pointer("/description/musicDescriptionShelfRenderer/description")
        .map(|d| extract_runs_text(Some(d)))
        .filter(|d| !d.is_empty());
    Some(AlbumDetail {
        id: album_id.to_string(),
        name,
        artists,
        artist_id,
        year,
        cover_url,
        description,
        album_type,
        tracks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_album_page() {
        let row = |id: &str, title: &str, plays: &str| {
            let col = |text: Value| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": text } });
            json!({ "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": id },
                "flexColumns": [
                    col(json!({ "runs": [{ "text": title }] })),
                    col(json!({})),
                    col(json!({ "runs": [{ "text": plays }] })),
                ],
                "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer":
                    { "text": { "runs": [{ "text": "5:29" }] } } }],
            } })
        };
        let page = json!({ "contents": { "a": [
            { "musicResponsiveHeaderRenderer": {
                "title": { "runs": [{ "text": "First Love" }] },
                "subtitle": { "runs": [{ "text": "アルバム" }, { "text": " • " }, { "text": "1999年" }] },
                "straplineTextOne": { "runs": [{ "text": "宇多田ヒカル",
                    "navigationEndpoint": { "browseEndpoint": { "browseId": "UCx" } } }] },
            } },
            { "musicShelfRenderer": { "contents": [
                row("aaaaaaaaaaa", "Automatic", "再生回数 1億 回"),
                row("bbbbbbbbbbb", "In My Room", ""),
            ] } },
        ] } });
        let a = parse_album_page(&page, "MPREb_x").unwrap();
        assert_eq!((a.name.as_str(), a.year), ("First Love", Some(1999)));
        assert_eq!(a.album_type, "アルバム");
        assert_eq!(a.tracks.len(), 2);
        let t = &a.tracks[0];
        assert_eq!(t.artists, ["宇多田ヒカル"]);
        assert_eq!(t.artist_id.as_deref(), Some("UCx"));
        assert_eq!(t.duration_secs, Some(329));
        assert_eq!(t.album_id.as_deref(), Some("MPREb_x"));
        assert!(parse_album_page(&json!({}), "MPREb_x").is_none());
    }

    /// Needs the network: an album whose own playlist is empty, and an official playlist.
    #[tokio::test]
    #[ignore]
    async fn opens_what_used_to_fail() {
        let y = YtmClient::new().unwrap();
        println!(
            "{:?}",
            y.query().music_album("MPREb_nsw4baBI9Ul").await.err()
        );
        let a = y.fetch_album_detail("MPREb_nsw4baBI9Ul").await.unwrap();
        println!("{} {:?} {:?} {:?}", a.name, a.artists, a.year, a.tracks);
        assert_eq!(a.tracks.len(), 12);
        for id in [
            "VLRDCLAK5uy_kMSOMsrO8Y7pm_AkOv-_iYw1musz2ZM9Y",
            "VLRDCLAK5uy_kvhjcPWzH7xZL-WnqGbiA_euQGy5_cbHI",
        ] {
            let old = y.query().music_playlist(id).await;
            println!("{id} before: {:?}", old.err());
            let p = y.fetch_playlist_detail(id).await.unwrap();
            println!("{} {}", p.name, p.tracks.len());
            assert!(!p.tracks.is_empty());
        }
    }
}
