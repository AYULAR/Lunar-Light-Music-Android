//! Lyrics sources beyond LRCLIB: YouTube Music's timed lyrics and KuGou.

use std::time::Duration;

use base64::Engine;
use llm_core::{parse_lrc, LyricLine};
use serde::Deserialize;
use serde_json::{json, Value};

const TIMEOUT: Duration = Duration::from_secs(6);
/// Without this the reply is over 600 KB, nearly all of it unrelated.
const YTM_TIMED_FIELDS: &str = "contents.elementRenderer.newElement.type.componentType\
    .model.timedLyricsModel.lyricsData.timedLyricsData";
/// KuGou results further than this from the track's length are another recording.
const MAX_DURATION_DIFF_SECS: u64 = 3;

/// Timed lyrics for a YouTube Music lyrics id. Only the mobile app's client gets
/// the times, and not for every video; without them this returns `None`.
pub(crate) async fn fetch_ytm_timed(
    http: &reqwest::Client,
    lyrics_id: &str,
) -> Option<Vec<LyricLine>> {
    let body = json!({
        "browseId": lyrics_id,
        "context": { "client": {
            "clientName": "ANDROID_MUSIC",
            "clientVersion": "8.10.52",
            "androidSdkVersion": 34,
            "hl": "ja",
            "gl": "JP",
        }},
    });
    let resp = http
        .post("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false")
        .timeout(TIMEOUT)
        .header(
            "User-Agent",
            "com.google.android.apps.youtube.music/8.10.52 (Linux; U; Android 14) gzip",
        )
        .header("X-Goog-FieldMask", YTM_TIMED_FIELDS)
        .json(&body)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    parse_ytm_timed(&resp.json().await.ok()?)
}

fn parse_ytm_timed(page: &Value) -> Option<Vec<LyricLine>> {
    let rows = find_key(page, "timedLyricsData")?.as_array()?;
    let mut lines: Vec<LyricLine> = rows
        .iter()
        .filter_map(|row| {
            let start = row.get("cueRange")?.get("startTimeMilliseconds")?;
            let ms = start
                .as_f64()
                .or_else(|| start.as_str().and_then(|s| s.parse().ok()))?;
            let text = row.get("lyricLine")?.as_str()?.trim();
            Some(LyricLine {
                time_secs: ms / 1000.0,
                text: if text.is_empty() { "♪" } else { text }.to_string(),
            })
        })
        .collect();
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    (!lines.is_empty()).then_some(lines)
}

fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|v| find_key(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

#[derive(Deserialize)]
struct KugouSearch {
    data: KugouSearchData,
}

#[derive(Deserialize)]
struct KugouSearchData {
    info: Vec<KugouSong>,
}

#[derive(Deserialize)]
struct KugouSong {
    songname: String,
    singername: String,
    duration: u64,
    hash: String,
}

#[derive(Deserialize)]
struct KugouCandidates {
    candidates: Vec<KugouCandidate>,
}

#[derive(Deserialize)]
struct KugouCandidate {
    id: String,
    accesskey: String,
}

#[derive(Deserialize)]
struct KugouLyrics {
    content: String,
}

/// Synced lyrics from KuGou, for the song that matches by name and length.
pub(crate) async fn fetch_kugou(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_secs: u64,
) -> Option<Vec<LyricLine>> {
    let keyword = format!("{title} {artist}");
    let found: KugouSearch = get_json(
        http,
        "https://mobileservice.kugou.com/api/v3/search/song",
        &[
            ("version", "9108"),
            ("plat", "0"),
            ("showtype", "0"),
            ("pagesize", "8"),
            ("keyword", keyword.trim()),
        ],
    )
    .await?;
    let song = pick_kugou_song(&found.data.info, title, artist, duration_secs)?;
    let list: KugouCandidates = get_json(
        http,
        "https://lyrics.kugou.com/search",
        &[
            ("ver", "1"),
            ("man", "yes"),
            ("client", "pc"),
            ("hash", &song.hash),
        ],
    )
    .await?;
    let best = list.candidates.first()?;
    let file: KugouLyrics = get_json(
        http,
        "https://lyrics.kugou.com/download",
        &[
            ("ver", "1"),
            ("client", "pc"),
            ("fmt", "lrc"),
            ("charset", "utf8"),
            ("id", &best.id),
            ("accesskey", &best.accesskey),
        ],
    )
    .await?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(file.content)
        .ok()?;
    parse_kugou_lrc(&String::from_utf8_lossy(&raw))
}

// These endpoints label their JSON as text, so it is parsed by hand.
async fn get_json<T: for<'de> Deserialize<'de>>(
    http: &reqwest::Client,
    url: &str,
    query: &[(&str, &str)],
) -> Option<T> {
    let resp = http
        .get(url)
        .timeout(TIMEOUT)
        .query(query)
        .send()
        .await
        .ok()?;
    let body = resp.error_for_status().ok()?.bytes().await.ok()?;
    serde_json::from_slice(&body).ok()
}

/// Lowercase letters and digits only, so spacing and punctuation don't matter.
fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn overlaps(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a))
}

/// The same title and length is enough. When one title only contains the other
/// (video titles carry extra words), the artist has to agree as well.
fn pick_kugou_song<'a>(
    songs: &'a [KugouSong],
    title: &str,
    artist: &str,
    duration_secs: u64,
) -> Option<&'a KugouSong> {
    let title = normalize(title);
    let artist = normalize(artist);
    songs
        .iter()
        .filter(|s| s.duration.abs_diff(duration_secs) <= MAX_DURATION_DIFF_SECS)
        .filter_map(|s| {
            let name = normalize(&s.songname);
            let same_title = !name.is_empty() && name == title;
            let same_artist = overlaps(&normalize(&s.singername), &artist);
            (same_title || (same_artist && overlaps(&name, &title))).then_some((
                !same_artist,
                !same_title,
                s,
            ))
        })
        .min_by_key(|(a, t, s)| (*a, *t, s.duration.abs_diff(duration_secs)))
        .map(|(_, _, s)| s)
}

fn parse_kugou_lrc(raw: &str) -> Option<Vec<LyricLine>> {
    let mut lines = parse_lrc(raw.trim_start_matches('\u{feff}'));
    // The files open with "Title - Artist" and credits such as "作词：…".
    let credits = lines
        .iter()
        .enumerate()
        .take_while(|(i, l)| l.text.contains('：') || (*i == 0 && l.text.contains(" - ")))
        .count();
    lines.drain(..credits);
    // "纯音乐，请欣赏" marks an instrumental.
    if lines.len() < 2 || lines.iter().any(|l| l.text.contains("纯音乐")) {
        return None;
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str, singer: &str, duration: u64) -> KugouSong {
        KugouSong {
            songname: name.into(),
            singername: singer.into(),
            duration,
            hash: format!("{name}/{singer}/{duration}"),
        }
    }

    #[test]
    fn ytm_timed_lyrics_are_found_and_sorted() {
        let page = json!({ "contents": [{ "x": { "timedLyricsData": [
            { "lyricLine": "second", "cueRange": { "startTimeMilliseconds": "2500" } },
            { "lyricLine": " ", "cueRange": { "startTimeMilliseconds": 1000 } },
            { "lyricLine": "no time" },
        ]}}]});
        let lines = parse_ytm_timed(&page).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].time_secs, lines[0].text.as_str()), (1.0, "♪"));
        assert_eq!(
            (lines[1].time_secs, lines[1].text.as_str()),
            (2.5, "second")
        );
        assert!(parse_ytm_timed(&json!({ "timedLyricsData": [] })).is_none());
        assert!(parse_ytm_timed(&json!({ "contents": {} })).is_none());
    }

    #[test]
    fn kugou_match_needs_the_length_and_name() {
        let songs = [
            song("Into The Night", "YOASOBI", 262),
            song("夜に駆ける", "Someone Else", 261),
            song("夜に駆ける", "YOASOBI", 262),
            song("夜に駆ける (Live)", "YOASOBI", 300),
        ];
        let hit = |t: &str, a: &str, d| pick_kugou_song(&songs, t, a, d).map(|s| s.hash.as_str());
        assert_eq!(
            hit("夜に駆ける", "YOASOBI", 261),
            Some("夜に駆ける/YOASOBI/262")
        );
        assert_eq!(
            hit("YOASOBI「夜に駆ける」 Official Music Video", "YOASOBI", 261),
            Some("夜に駆ける/YOASOBI/262")
        );
        assert_eq!(hit("夜に駆ける", "YOASOBI", 200), None);
        assert_eq!(hit("別の曲", "YOASOBI", 261), None);
        assert_eq!(hit("", "", 261), None);
    }

    #[test]
    fn kugou_credits_and_instrumentals_are_dropped() {
        let lines = parse_kugou_lrc(
            "\u{feff}[ar:A]\n[00:00.06]T - A\n[00:00.70]作词：X\n[00:01.67]one\n[00:03.43]two：2",
        )
        .unwrap();
        let text: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, ["one", "two：2"]);
        assert!(parse_kugou_lrc("[00:00.00]T - A\n[00:01.00]纯音乐，请欣赏").is_none());
        assert!(parse_kugou_lrc("").is_none());
    }
}
