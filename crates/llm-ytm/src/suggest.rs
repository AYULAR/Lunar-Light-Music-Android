//! Suggestions under the search box.
//!
//! YouTube Music answers some visitors with a newer layout, which `rustypipe` reads as an
//! empty list. The visitor id is kept for days, so the suggestions stayed away as long.

use llm_core::{ArtistSummary, SearchResultItem};
use rustypipe::client::ClientType;
use serde_json::{json, Value};

use crate::artist::artists_in;
use crate::cookies::{extract_last_thumbnail, extract_runs_text, parse_list_item_track};
use crate::YtmClient;

impl YtmClient {
    /// Search terms, and the songs, videos and artists suggested with them.
    pub async fn search_suggestions(
        &self,
        query: &str,
    ) -> Result<(Vec<String>, Vec<SearchResultItem>), String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let body = json!({ "input": trimmed });
        let answer = self
            .query()
            .raw(
                ClientType::DesktopMusic,
                "music/get_search_suggestions",
                &body,
            )
            .await
            .map_err(|e| format!("YouTube Music suggestion failed: {}", e))?;
        let answer: Value = serde_json::from_str(&answer)
            .map_err(|e| format!("YouTube Music suggestion failed: {}", e))?;
        let (mut terms, mut items) = (Vec::new(), Vec::new());
        collect(&answer["contents"], &mut terms, &mut items);
        Ok((terms, items))
    }
}

/// Finds the entries at any depth, in order: only what surrounds them differs by layout.
fn collect(v: &Value, terms: &mut Vec<String>, items: &mut Vec<SearchResultItem>) {
    match v {
        Value::Array(list) => list.iter().for_each(|v| collect(v, terms, items)),
        Value::Object(map) => {
            if let Some(term) = map.get("searchSuggestionRenderer") {
                let term = extract_runs_text(term.get("suggestion"));
                if !term.is_empty() {
                    terms.push(term);
                }
            } else if let Some(row) = map.get("musicResponsiveListItemRenderer") {
                items.extend(parse_item(row));
            } else {
                map.values().for_each(|v| collect(v, terms, items));
            }
        }
        _ => {}
    }
}

fn parse_item(row: &Value) -> Option<SearchResultItem> {
    if let Some(id) = row
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|id| id.as_str())
    {
        let name = extract_runs_text(
            row.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text"),
        );
        return (id.starts_with("UC") && !name.is_empty()).then(|| {
            SearchResultItem::Artist(ArtistSummary {
                id: id.to_string(),
                name,
                avatar_url: extract_last_thumbnail(row.get("thumbnail")),
                subscriber_count: None,
            })
        });
    }
    let mut track = parse_list_item_track(row)?;
    // "Video • name • views": the first part only says what it is.
    let runs = row
        .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs")
        .and_then(|r| r.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let after_kind = runs
        .iter()
        .position(|r| r["text"].as_str().is_some_and(|t| t.trim() == "•"))
        .map_or(&runs[..0], |at| &runs[at + 1..]);
    track.artists = artists_in(after_kind);
    if track.artist_id.is_none() {
        track.artist_id = row.get("menu").and_then(find_artist_id);
    }
    Some(SearchResultItem::Track(track))
}

/// Where "go to artist" in a row's menu leads.
fn find_artist_id(v: &Value) -> Option<String> {
    match v {
        Value::Object(map) => map
            .get("browseId")
            .and_then(|id| id.as_str())
            .filter(|id| id.starts_with("UC"))
            .map(str::to_string)
            .or_else(|| map.values().find_map(find_artist_id)),
        Value::Array(list) => list.iter().find_map(find_artist_id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustypipe::model::MusicItem;

    fn entries() -> (Value, Value) {
        let text = |t: &str| {
            let runs: Vec<Value> = t.split('|').map(|t| json!({ "text": t })).collect();
            json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
        };
        (
            json!([{ "searchSuggestionRenderer": { "suggestion":
                { "runs": [{ "text": "yoa", "bold": true }, { "text": "sobi" }] } } }]),
            json!([
                { "musicResponsiveListItemRenderer": {
                    "flexColumns": [text("YOASOBI"), text("34M monthly audience")],
                    "navigationEndpoint": { "browseEndpoint": { "browseId": "UCx" } },
                } },
                { "musicResponsiveListItemRenderer": {
                    "flexColumns": [text("歌ってみた"), text("Video| • |誰か| • |3M views")],
                    "playlistItemData": { "videoId": "aaaaaaaaaaa" },
                } },
            ]),
        )
    }

    fn check(contents: Value) {
        let (mut terms, mut items) = (Vec::new(), Vec::new());
        collect(&contents, &mut terms, &mut items);
        assert_eq!(terms, ["yoasobi"]);
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0], SearchResultItem::Artist(a) if a.id == "UCx"));
        assert!(matches!(&items[1], SearchResultItem::Track(t) if t.artists == ["誰か"]));
    }

    #[test]
    fn reads_both_layouts() {
        let (terms, items) = entries();
        check(json!([
            { "searchSuggestionsSectionRenderer": { "contents": terms } },
            { "searchSuggestionsSectionRenderer": { "contents": items } },
        ]));
        let (terms, items) = entries();
        let all = [
            terms.as_array().unwrap().clone(),
            items.as_array().unwrap().clone(),
        ]
        .concat();
        check(json!([{ "sectionListRenderer": { "contents": [
            { "musicShelfRenderer": { "contents": all } },
        ] } }]));
    }

    fn read_by_rustypipe(item: MusicItem) -> Option<SearchResultItem> {
        match item {
            MusicItem::Track(t) => Some(SearchResultItem::Track(crate::convert_track(t))),
            MusicItem::Artist(a) => Some(SearchResultItem::Artist(crate::convert_artist(a))),
            _ => None,
        }
    }

    /// Needs the network: every new visitor gets suggestions, the same as `rustypipe` reads
    /// when it can read them.
    #[tokio::test]
    #[ignore]
    async fn every_visitor_gets_suggestions() {
        let mut unread = 0;
        for _ in 0..12 {
            let y = YtmClient::new().unwrap();
            let id = y.rp.query().get_visitor_data(true).await.unwrap();
            for q in ["yoasobi", "初音ミク", "歌ってみた"] {
                let old = y.rp.query().visitor_data(&id);
                let old = old.music_search_suggestion(q).await.unwrap();
                y.set_visitor(Some(id.clone()));
                let (terms, items) = y.search_suggestions(q).await.unwrap();
                assert!(!terms.is_empty() && !items.is_empty(), "{q}");
                if old.terms.is_empty() {
                    unread += 1;
                    continue;
                }
                assert_eq!(terms, old.terms);
                let old: Vec<_> = old
                    .items
                    .into_iter()
                    .filter_map(read_by_rustypipe)
                    .collect();
                assert_eq!(format!("{items:?}"), format!("{old:?}"));
            }
        }
        println!("answers only read now: {unread} of 36");
    }
}
