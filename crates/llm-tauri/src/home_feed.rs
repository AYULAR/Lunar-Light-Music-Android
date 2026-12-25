//! Builds the mobile Home the way YouTube Music does: quick picks and shelves that grow
//! out of what was played, followed by YouTube Music's own feed.

use std::collections::HashSet;

use llm_core::Track;
use llm_storage::PlayedTrack;
use serde_json::{json, Value};

use crate::state::track_to_js_item;

const QUICK_PICKS: usize = 8;
const SONG_ROWS: usize = 10;
const CARDS: usize = 10;

/// Shelves related to one track the person played.
pub struct RelatedShelves {
    pub seed: Track,
    pub shelves: Vec<Value>,
}

fn items_of(section: &Value) -> &[Value] {
    section["items"].as_array().map_or(&[], |v| v.as_slice())
}

fn is_song(item: &Value) -> bool {
    matches!(item["kind"].as_str(), Some("song" | "video"))
}

fn all_kind(section: &Value, kind: &str) -> bool {
    let items = items_of(section);
    !items.is_empty() && items.iter().all(|i| i["kind"] == kind)
}

/// Up to three tracks to recommend from: the latest one, then the most played,
/// each by a different artist.
pub fn pick_seeds(played: &[PlayedTrack]) -> Vec<Track> {
    let mut by_plays: Vec<&PlayedTrack> = played.iter().skip(1).collect();
    by_plays.sort_by_key(|p| std::cmp::Reverse(p.plays));
    let mut artists = HashSet::new();
    played
        .first()
        .into_iter()
        .chain(by_plays)
        .filter(|p| artists.insert(p.track.artists_display()))
        .take(3)
        .map(|p| p.track.clone())
        .collect()
}

/// YouTube Music prints a small line above some shelf titles ("他の動画" over an artist's
/// name). Without it the title alone does not say why the shelf is there. Over "listen
/// again" the line is only the account's name, which is left out.
pub fn with_straplines(mut sections: Vec<Value>, account: &str) -> Vec<Value> {
    for s in &mut sections {
        let strapline = s["strapline"].as_str().unwrap_or("");
        let title = s["title"].as_str().unwrap_or("");
        if !strapline.is_empty() && strapline != account && title != "もう一度聴く" {
            s["title"] = json!(format!("{strapline}：{title}"));
        }
    }
    sections
}

/// Signed in, the feed is already personal: its own quick picks become the tiles on top.
pub fn split_quick_picks(mut sections: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let named = sections.iter().position(|s| {
        let title = s["title"].as_str().unwrap_or("").to_lowercase();
        title.contains("クイック") || title.contains("quick picks")
    });
    let songs = || {
        sections
            .iter()
            .position(|s| items_of(s).len() >= 4 && items_of(s).iter().all(is_song))
    };
    let Some(at) = named.or_else(songs) else {
        return (Vec::new(), sections);
    };
    let mut picks = items_of(&sections[at]).to_vec();
    let rest = picks.split_off(picks.len().min(QUICK_PICKS));
    if rest.is_empty() {
        sections.remove(at);
    } else {
        sections[at] = json!({ "title": "おすすめの曲", "items": rest });
    }
    (picks, sections)
}

/// Signed out, the recommendations come from the play history on this device.
pub fn build_guest_page(
    played: &[PlayedTrack],
    related: Vec<RelatedShelves>,
    home: Vec<Value>,
    explore: Vec<Value>,
    has_more: bool,
) -> Value {
    let mut seen: HashSet<String> = HashSet::new();
    let mut sections = Vec::new();

    let again: Vec<Value> = played
        .iter()
        .take(6)
        .map(|p| track_to_js_item(&p.track))
        .collect();
    seen.extend(played.iter().take(6).map(|p| p.track.id.clone()));

    // Take turns between the seeds so one artist does not fill the top.
    let song_lists: Vec<&[Value]> = related
        .iter()
        .filter_map(|r| {
            r.shelves
                .iter()
                .map(items_of)
                .find(|items| !items.is_empty() && items.iter().all(is_song))
        })
        .collect();
    let mut songs = Vec::new();
    for i in 0..song_lists.iter().map(|l| l.len()).max().unwrap_or(0) {
        for list in &song_lists {
            if let Some(item) = list.get(i) {
                if seen.insert(item["id"].as_str().unwrap_or("").to_string()) {
                    songs.push(item.clone());
                }
            }
        }
    }
    let more_songs = songs.split_off(songs.len().min(QUICK_PICKS));
    let mut quick_picks = songs;

    if !again.is_empty() {
        sections.push(json!({ "title": "もう一度聴く", "items": again }));
    }
    let mut push = |title: &str, items: &[Value], seen: &mut HashSet<String>| {
        let limit = if items.iter().all(is_song) {
            SONG_ROWS
        } else {
            CARDS
        };
        let items: Vec<Value> = items
            .iter()
            .filter(|i| seen.insert(i["id"].as_str().unwrap_or("").to_string()))
            .take(limit)
            .cloned()
            .collect();
        if !items.is_empty() {
            sections.push(json!({ "title": title, "items": items }));
        }
    };
    for r in &related {
        let artist = r.seed.artists_display();
        for s in &r.shelves {
            if all_kind(s, "artist") {
                push(
                    &format!("{artist}に似ているアーティスト"),
                    items_of(s),
                    &mut seen,
                );
            } else if all_kind(s, "playlist") {
                push(
                    &format!("{artist}が好きな人へのプレイリスト"),
                    items_of(s),
                    &mut seen,
                );
            }
        }
    }
    // These were marked as seen while the turns were taken.
    push("おすすめの曲", &more_songs, &mut HashSet::new());
    for s in with_straplines(home, "")
        .iter()
        .chain(&with_straplines(explore, ""))
    {
        if quick_picks.is_empty() && items_of(s).iter().all(is_song) {
            // Nothing played yet: start with what the public feed offers.
            quick_picks = items_of(s).iter().take(QUICK_PICKS).cloned().collect();
            seen.extend(
                quick_picks
                    .iter()
                    .filter_map(|i| i["id"].as_str().map(String::from)),
            );
        }
        push(s["title"].as_str().unwrap_or(""), items_of(s), &mut seen);
    }

    json!({
        "title": "ホーム", "subtitle": "", "thumbnail": "", "kind": "home",
        "quickPicks": quick_picks, "hasMore": has_more, "sections": sections
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(id: &str, artist: &str, plays: u64) -> PlayedTrack {
        PlayedTrack {
            track: Track {
                id: id.into(),
                title: id.into(),
                artists: vec![artist.into()],
                artist_id: None,
                album: None,
                album_id: None,
                duration_secs: None,
                thumbnail_url: None,
            },
            plays,
        }
    }
    fn shelf(title: &str, kind: &str, ids: &[&str]) -> Value {
        let items: Vec<Value> = ids
            .iter()
            .map(|i| json!({ "id": i, "kind": kind }))
            .collect();
        json!({ "title": title, "items": items })
    }
    fn ids(items: &Value) -> Vec<&str> {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn seeds_are_latest_then_most_played_by_different_artists() {
        let p = [
            played("a", "A", 1),
            played("b", "B", 2),
            played("a2", "A", 9),
            played("c", "C", 5),
            played("d", "D", 1),
        ];
        let s: Vec<String> = pick_seeds(&p).into_iter().map(|t| t.id).collect();
        assert_eq!(s, ["a", "c", "b"]);
    }

    #[test]
    fn guest_page_mixes_seeds_and_repeats_nothing() {
        let p = [played("a", "A", 1), played("b", "B", 1)];
        let related = vec![
            RelatedShelves {
                seed: p[0].track.clone(),
                shelves: vec![
                    shelf("おすすめ", "song", &["x1", "b", "x2"]),
                    shelf("似ているアーティスト", "artist", &["ar"]),
                ],
            },
            RelatedShelves {
                seed: p[1].track.clone(),
                shelves: vec![shelf("おすすめ", "song", &["y1", "x1"])],
            },
        ];
        let page = build_guest_page(
            &p,
            related,
            vec![shelf("曲のミックス", "song", &["y1", "h"])],
            vec![],
            true,
        );
        assert_eq!(ids(&page["quickPicks"]), ["x1", "y1", "x2"]);
        let titles: Vec<&str> = page["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["title"].as_str().unwrap())
            .collect();
        assert_eq!(
            titles,
            ["もう一度聴く", "Aに似ているアーティスト", "曲のミックス"]
        );
        assert_eq!(ids(&page["sections"][2]["items"]), ["h"]);
    }

    #[test]
    fn guest_page_without_history_starts_from_the_public_feed() {
        let page = build_guest_page(
            &[],
            vec![],
            vec![shelf("曲のミックス", "song", &["h1", "h2"])],
            vec![shelf("新作", "album", &["al"])],
            false,
        );
        assert_eq!(ids(&page["quickPicks"]), ["h1", "h2"]);
        assert_eq!(page["sections"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn signed_in_quick_picks_come_from_the_feed() {
        let nine: Vec<String> = (0..9).map(|i| format!("q{i}")).collect();
        let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
        let (picks, rest) = split_quick_picks(vec![
            shelf("もう一度聴く", "song", &["1", "2", "3", "4"]),
            shelf("クイックピック", "song", &nine),
        ]);
        assert_eq!(picks.len(), 8);
        assert_eq!(rest[0]["title"], "もう一度聴く");
        assert_eq!(ids(&rest[1]["items"]), ["q8"]);
    }

    #[test]
    fn straplines_explain_titles_but_never_show_the_account() {
        let line = |title: &str, strapline: &str| json!({ "title": title, "strapline": strapline });
        let sections = vec![
            line("もう一度聴く", "x"),
            line("おすすめ", "me"),
            line("A", "他の動画"),
            line("B", ""),
        ];
        let out = with_straplines(sections, "me");
        let titles: Vec<&str> = out.iter().map(|s| s["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["もう一度聴く", "おすすめ", "他の動画：A", "B"]);
    }
}
