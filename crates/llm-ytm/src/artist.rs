//! Artist pages in one request.
//!
//! An artist can have two channel ids. `rustypipe` throws the page away and asks again
//! under the other id, although both answer with the same page.

use llm_core::{AlbumSummary, ArtistDetail, ArtistSummary, PlaylistSummary, Track};
use serde_json::{json, Value};

use crate::cookies::{extract_last_thumbnail, extract_runs_text, parse_list_item_track};
use crate::YtmClient;

/// The parts of an artist page that are read here.
const ARTIST_FIELDS: &str = "header.musicImmersiveHeaderRenderer(title,description,thumbnail),\
header.musicVisualHeaderRenderer(title,thumbnail),\
contents.singleColumnBrowseResultsRenderer.tabs.tabRenderer.content.sectionListRenderer.contents.musicShelfRenderer.contents.musicResponsiveListItemRenderer(thumbnail,flexColumns,fixedColumns,playlistItemData),\
contents.singleColumnBrowseResultsRenderer.tabs.tabRenderer.content.sectionListRenderer.contents.musicCarouselShelfRenderer.contents.musicResponsiveListItemRenderer(thumbnail,flexColumns,fixedColumns,playlistItemData),\
contents.singleColumnBrowseResultsRenderer.tabs.tabRenderer.content.sectionListRenderer.contents.musicCarouselShelfRenderer.contents.musicTwoRowItemRenderer(title,subtitle,thumbnailRenderer,navigationEndpoint)";

impl YtmClient {
    /// The artist page, or an error when it is not laid out as a normal artist's.
    pub async fn fetch_artist_once(&self, artist_id: &str) -> Result<ArtistDetail, String> {
        if let Ok(page) = self.artist_page(artist_id, Some(ARTIST_FIELDS)).await {
            if let Some(a) = parse_artist_page(&page, artist_id).filter(|a| !a.tracks.is_empty()) {
                return Ok(a);
            }
        }
        // Without songs the answer may have a shape the field list doesn't cover.
        let page = self.artist_page(artist_id, None).await?;
        parse_artist_page(&page, artist_id)
            .ok_or_else(|| format!("Unexpected artist page: {artist_id}"))
    }

    async fn artist_page(
        &self,
        artist_id: &str,
        fields: Option<&'static str>,
    ) -> Result<Value, String> {
        let body = json!({ "browseId": artist_id });
        self.post_guest_fields("browse", body, "", ("en", "US"), fields)
            .await
    }
}

fn parse_artist_page(page: &Value, artist_id: &str) -> Option<ArtistDetail> {
    // Channels without a music profile have the second kind of header.
    let header = page
        .pointer("/header/musicImmersiveHeaderRenderer")
        .or_else(|| page.pointer("/header/musicVisualHeaderRenderer"))?;
    let name = extract_runs_text(header.get("title"));
    if name.is_empty() {
        return None;
    }
    let shelves = page
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")?
        .as_array()?;
    let mut out = ArtistDetail {
        id: artist_id.to_string(),
        name,
        header_image_url: extract_last_thumbnail(header.get("thumbnail")),
        description: Some(extract_runs_text(header.get("description"))).filter(|s| !s.is_empty()),
        subscriber_count: None,
        tracks: Vec::new(),
        albums: Vec::new(),
        playlists: Vec::new(),
        similar_artists: Vec::new(),
    };
    for shelf in shelves {
        if let Some(list) = shelf.get("musicShelfRenderer") {
            for item in items_of(list) {
                out.tracks.extend(parse_row(item));
            }
        } else if let Some(carousel) = shelf.get("musicCarouselShelfRenderer") {
            for item in items_of(carousel) {
                if let Some(tile) = item.get("musicTwoRowItemRenderer") {
                    add_tile(tile, &mut out);
                } else {
                    out.tracks.extend(parse_row(item));
                }
            }
        }
    }
    Some(out)
}

fn parse_row(item: &Value) -> Option<Track> {
    let row = item.get("musicResponsiveListItemRenderer")?;
    let mut track = parse_list_item_track(row)?;
    let byline = byline_artists(
        row.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs"),
    );
    if !byline.is_empty() {
        track.artists = byline;
    }
    Some(track)
}

/// Every artist named before the first " • ".
fn byline_artists(runs: Option<&Value>) -> Vec<String> {
    artists_in(runs.and_then(|r| r.as_array()).map_or(&[], Vec::as_slice))
}

pub(crate) fn artists_in(runs: &[Value]) -> Vec<String> {
    runs.iter()
        .filter_map(|run| run.get("text")?.as_str())
        .map(str::trim)
        .take_while(|t| *t != "•")
        .filter(|t| !matches!(*t, "" | "&" | ","))
        .map(str::to_string)
        .collect()
}

fn items_of(shelf: &Value) -> &[Value] {
    shelf
        .get("contents")
        .and_then(|c| c.as_array())
        .map_or(&[], |a| a.as_slice())
}

fn add_tile(tile: &Value, out: &mut ArtistDetail) {
    let name = extract_runs_text(tile.get("title"));
    if name.is_empty() {
        return;
    }
    let picture = extract_last_thumbnail(tile.get("thumbnailRenderer"));
    let subtitle = extract_runs_text(tile.get("subtitle"));
    let parts: Vec<&str> = subtitle.split(" • ").map(str::trim).collect();
    let str_at = |path: &str| tile.pointer(path).and_then(|v| v.as_str());

    if let Some(id) = str_at("/navigationEndpoint/watchEndpoint/videoId") {
        let link = tile
            .pointer("/subtitle/runs")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
            .find_map(|run| {
                let id = run
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")?
                    .as_str()?;
                id.starts_with("UC").then(|| id.to_string())
            });
        out.tracks.push(Track {
            id: id.to_string(),
            title: name,
            artists: byline_artists(tile.pointer("/subtitle/runs")),
            artist_id: link,
            album: None,
            album_id: None,
            duration_secs: None,
            thumbnail_url: picture,
        });
        return;
    }

    let Some(id) = str_at("/navigationEndpoint/browseEndpoint/browseId") else {
        return;
    };
    if id.starts_with("MPRE") {
        let kind = match parts[0].to_lowercase().as_str() {
            "single" => "シングル",
            "ep" => "EP",
            "audiobook" => "オーディオブック",
            _ => "アルバム",
        };
        out.albums.push(AlbumSummary {
            id: id.to_string(),
            name,
            artists: vec![out.name.clone()],
            artist_id: Some(out.id.clone()),
            year: parts.last().and_then(|y| y.parse().ok()),
            cover_url: picture,
            album_type: kind.to_string(),
        });
    } else if let Some(bare) = id.strip_prefix("VL") {
        out.playlists.push(PlaylistSummary {
            id: bare.to_string(),
            name,
            // YouTube Music's own playlists have no channel to name.
            author: parts
                .get(1)
                .filter(|a| **a != "YouTube Music" && !a.is_empty())
                .map(|a| a.to_string()),
            track_count: None,
            thumbnail_url: picture,
        });
    } else if id.starts_with("UC") {
        out.similar_artists.push(ArtistSummary {
            id: id.to_string(),
            name,
            avatar_url: picture,
            subscriber_count: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(title: &str, subtitle: &str, endpoint: Value) -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": title }] },
            "subtitle": { "runs": [{ "text": subtitle }] },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "u" }] } } },
            "navigationEndpoint": endpoint
        } })
    }

    #[test]
    fn sorts_tiles_into_their_kinds() {
        let browse = |id: &str| json!({ "browseEndpoint": { "browseId": id } });
        let page = json!({
            "header": { "musicImmersiveHeaderRenderer": { "title": { "runs": [{ "text": "A" }] } } },
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
                "sectionListRenderer": { "contents": [{ "musicCarouselShelfRenderer": { "contents": [
                    tile("al", "2024", browse("MPREb_1")),
                    tile("si", "Single • 2023", browse("MPREb_2")),
                    tile("v", "A • 1M views", json!({ "watchEndpoint": { "videoId": "vid" } })),
                    tile("p", "Playlist • YouTube Music", browse("VLRD1")),
                    tile("s", "1M monthly audience", browse("UC2")),
                ] } }] }
            } } }] } }
        });
        let a = parse_artist_page(&page, "UC1").unwrap();
        assert_eq!(a.albums[0].year, Some(2024));
        assert_eq!(a.albums[0].album_type, "アルバム");
        assert_eq!(a.albums[1].album_type, "シングル");
        assert_eq!(a.tracks[0].id, "vid");
        assert_eq!(a.playlists[0].id, "RD1");
        assert_eq!(a.playlists[0].author, None);
        assert_eq!(a.similar_artists[0].id, "UC2");
    }

    /// Needs the network: the field list leaves out nothing that is read.
    #[tokio::test]
    #[ignore]
    async fn the_field_list_covers_the_page() {
        let y = YtmClient::new().unwrap();
        for id in ["UCI6B8NkZKqlFWoiC_xE-hzA", "UCQvm0E8dQ9tSyTtq6mnHaCQ"] {
            let full = y.artist_page(id, None).await.unwrap();
            let part = y.artist_page(id, Some(ARTIST_FIELDS)).await.unwrap();
            println!("{} -> {}", full.to_string().len(), part.to_string().len());
            let read = |page: &Value| {
                let mut a = parse_artist_page(page, id).unwrap();
                assert!(!a.tracks.is_empty());
                // These come in a new order each time.
                a.similar_artists.sort_by(|x, y| x.id.cmp(&y.id));
                format!("{a:?}")
            };
            assert_eq!(read(&full), read(&part));
        }
    }

    /// Needs the network: the same page as `rustypipe` reads, for each kind of channel.
    #[tokio::test]
    #[ignore]
    async fn matches_rustypipe() {
        let y = YtmClient::new().unwrap();
        for id in ["UCI6B8NkZKqlFWoiC_xE-hzA", "UCQvm0E8dQ9tSyTtq6mnHaCQ"] {
            let new = y.fetch_artist_once(id).await.unwrap();
            let old = y.fetch_artist_detail(id).await.unwrap();
            assert_eq!(new.name, old.name);
            assert_eq!(new.header_image_url, old.header_image_url);
            assert_eq!(new.tracks.len(), old.tracks.len());
            assert_eq!(new.albums.len(), old.albums.len());
            assert_eq!(new.playlists.len(), old.playlists.len());
        }
    }
}
