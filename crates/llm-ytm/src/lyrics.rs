//! Lyrics sources beyond LRCLIB: YouTube Music's timed lyrics and KuGou.

use std::time::Duration;

use base64::Engine;
use llm_core::{parse_lrc, LyricLine};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::song_name::{is_cover, normalize, song_names};

const TIMEOUT: Duration = Duration::from_secs(6);
/// Without this the reply is over 600 KB, nearly all of it unrelated.
const YTM_TIMED_FIELDS: &str = "contents.elementRenderer.newElement.type.componentType\
    .model.timedLyricsModel.lyricsData.timedLyricsData";
/// KuGou results further than this from the track's length are another recording.
const MAX_DURATION_DIFF_SECS: u64 = 3;
/// LRCLIB's search alone can take several seconds.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(12);
/// A cover sung over the same backing track is this close to the original.
const SAME_LENGTH_SECS: f64 = 5.0;
/// Up to here it is likely the same song with another intro or ending.
const NEAR_LENGTH_SECS: f64 = 20.0;
/// Up to here a video may only have a longer opening than the song. Beyond it, times
/// of the other recording are of no use.
const OTHER_LENGTH_SECS: f64 = 60.0;

/// How KuGou's credit lines start.
const CREDITS: &[&str] = &["作詞", "作曲", "編曲", "作词", "编曲", "詞:", "曲:"];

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
pub(crate) struct KugouSong {
    pub songname: String,
    pub singername: String,
    pub duration: u64,
    pub hash: String,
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
    let songs = search_kugou(http, &format!("{title} {artist}")).await;
    let song = pick_kugou_song(&songs, title, artist, duration_secs)?;
    fetch_kugou_lyrics(http, &song.hash).await
}

pub(crate) async fn search_kugou(http: &reqwest::Client, keyword: &str) -> Vec<KugouSong> {
    let found: Option<KugouSearch> = get_json(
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
    .await;
    found.map(|f| f.data.info).unwrap_or_default()
}

pub(crate) async fn fetch_kugou_lyrics(
    http: &reqwest::Client,
    hash: &str,
) -> Option<Vec<LyricLine>> {
    let list: KugouCandidates = get_json(
        http,
        "https://lyrics.kugou.com/search",
        &[
            ("ver", "1"),
            ("man", "yes"),
            ("client", "pc"),
            ("hash", hash),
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

/// One LRCLIB entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LrcLibSong {
    #[serde(default)]
    pub track_name: String,
    #[serde(default)]
    pub artist_name: String,
    pub duration: Option<f64>,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
}

impl LrcLibSong {
    fn has_times(&self) -> bool {
        self.synced_lyrics.as_ref().is_some_and(|s| !s.is_empty())
    }

    fn without_times(mut self) -> Self {
        if self.plain_lyrics.as_ref().is_none_or(|p| p.is_empty()) {
            let lines = parse_lrc(self.synced_lyrics.as_deref().unwrap_or_default());
            let text: Vec<String> = lines.into_iter().map(|l| l.text).collect();
            self.plain_lyrics = Some(text.join("\n"));
        }
        self.synced_lyrics = None;
        self
    }
}

/// `key` is `q` for anything, or `track_name` for names only.
pub(crate) async fn search_lrclib(
    http: &reqwest::Client,
    key: &str,
    text: &str,
) -> Result<Vec<LrcLibSong>, String> {
    let resp = http
        .get("https://lrclib.net/api/search")
        .timeout(SEARCH_TIMEOUT)
        .query(&[(key, text)])
        .send()
        .await
        .map_err(|_| "歌詞の検索に接続できませんでした".to_string())?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("検索が混み合っています。少し待ってからお試しください".to_string());
    }
    resp.error_for_status()
        .map_err(|e| format!("歌詞の検索に失敗しました: {e}"))?
        .json()
        .await
        .map_err(|e| format!("歌詞の検索結果を読めませんでした: {e}"))
}

/// The timed lyrics from a search that fit this recording best, and whether they are for
/// one of the same length; only the words when the lengths are far apart. A song is there many times over: the album's, the video's with
/// its longer opening, live ones. Each has times of its own.
pub(crate) fn pick_recording(
    songs: &[LrcLibSong],
    title: &str,
    artist: &str,
    duration_secs: Option<u64>,
) -> Option<(LrcLibSong, bool)> {
    let names: Vec<String> = song_names(title, artist)
        .iter()
        .map(|n| normalize(n))
        .chain([normalize(title)])
        .collect();
    let artist = normalize(artist);
    let timed = songs.iter().filter(|s| {
        let name = normalize(&s.track_name);
        s.has_times() && names.iter().any(|n| overlaps(n, &name))
    });
    let Some(secs) = duration_secs else {
        return timed.into_iter().next().map(|s| (s.clone(), false));
    };
    let (diff, song) = timed
        .filter_map(|s| Some(((s.duration? - secs as f64).abs(), s)))
        .filter(|(diff, s)| {
            *diff <= SAME_LENGTH_SECS || overlaps(&normalize(&s.artist_name), &artist)
        })
        .min_by(|a, b| {
            let rank = |x: &(f64, &LrcLibSong)| {
                let same_artist = overlaps(&normalize(&x.1.artist_name), &artist);
                (x.0 > SAME_LENGTH_SECS, !same_artist)
            };
            rank(a).cmp(&rank(b)).then(a.0.total_cmp(&b.0))
        })?;
    let mut song = song.clone();
    if diff > OTHER_LENGTH_SECS {
        song = song.without_times();
    }
    Some((song, diff <= SAME_LENGTH_SECS))
}

/// Lyrics of the song that a video title names: a cover has the words of the original.
pub(crate) async fn fetch_by_song_name(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_secs: u64,
) -> Option<LrcLibSong> {
    let mut words_only = None;
    for name in song_names(title, artist) {
        let Ok(songs) = search_lrclib(http, "track_name", &name).await else {
            break;
        };
        match pick_original(&songs, &name, title, duration_secs) {
            Some(song) if song.has_times() => return Some(song),
            found => words_only = words_only.or(found),
        }
    }
    words_only
}

/// The name has to be the same. The times are used only when the length agrees too;
/// a cover that is a little longer or shorter gets the words without times.
fn pick_original(
    songs: &[LrcLibSong],
    name: &str,
    title: &str,
    duration_secs: u64,
) -> Option<LrcLibSong> {
    let (name, title_key) = (normalize(name), normalize(title));
    let (diff, named, song) = songs
        .iter()
        .filter(|s| normalize(&s.track_name) == name)
        .filter(|s| s.has_times() || s.plain_lyrics.as_ref().is_some_and(|p| !p.is_empty()))
        .filter_map(|s| {
            let singer = normalize(&s.artist_name);
            // The title often names who sang the original.
            let named = !singer.is_empty() && singer != name && title_key.contains(&singer);
            let diff = (s.duration? - duration_secs as f64).abs();
            Some((diff, named, s))
        })
        .min_by(|a, b| {
            let rank =
                |x: &(f64, bool, &LrcLibSong)| (!x.1, x.0 > SAME_LENGTH_SECS, !x.2.has_times());
            rank(a).cmp(&rank(b)).then(a.0.total_cmp(&b.0))
        })?;
    let song = song.clone();
    if diff <= SAME_LENGTH_SECS {
        return Some(song);
    }
    if !named && !(is_cover(title) && diff <= NEAR_LENGTH_SECS) {
        return None;
    }
    Some(song.without_times())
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
        .take_while(|(i, l)| {
            let t = &l.text;
            t.contains('：')
                || CREDITS.iter().any(|c| t.starts_with(c))
                || (*i == 0 && (t.contains(" - ") || t.contains(" ‐ ")))
        })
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
            "\u{feff}[ar:A]\n[00:00.06]T - A\n[00:00.70]作词：X\n[00:00.90]編曲Y\n[00:01.67]one\n[00:03.43]two：2",
        )
        .unwrap();
        let text: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, ["one", "two：2"]);
        assert!(parse_kugou_lrc("[00:00.00]T - A\n[00:01.00]纯音乐，请欣赏").is_none());
        assert!(parse_kugou_lrc("").is_none());
    }

    fn lrc(name: &str, artist: &str, duration: f64) -> LrcLibSong {
        LrcLibSong {
            track_name: name.into(),
            artist_name: artist.into(),
            duration: Some(duration),
            synced_lyrics: Some("[00:01.00]a\n[00:02.00]b".into()),
            plain_lyrics: None,
        }
    }

    #[test]
    fn a_search_gives_the_recording_of_the_same_length() {
        let songs = [
            lrc("アイドル", "YOASOBI", 226.0),
            lrc("アイドル", "YOASOBI", 214.0),
            lrc("アイドル", "Someone Else", 213.0),
            lrc("アイドル", "Someone Else", 260.0),
            lrc("別の曲", "YOASOBI", 240.0),
        ];
        let pick = |title: &str, secs| {
            pick_recording(&songs, title, "YOASOBI", secs)
                .map(|(s, same)| (s.duration.unwrap(), same))
        };
        assert_eq!(pick("アイドル", Some(213)), Some((214.0, true)));
        assert_eq!(pick("アイドル - Idol", Some(225)), Some((226.0, true)));
        // Another length only of the same singer, and without times when it is far off.
        assert_eq!(pick("アイドル", Some(250)), Some((226.0, false)));
        let (far, same) = pick_recording(&songs, "アイドル", "YOASOBI", Some(400)).unwrap();
        assert!(!same && !far.has_times());
        assert_eq!(far.plain_lyrics.as_deref(), Some("a\nb"));
        assert_eq!(pick("アイドル", None), Some((226.0, false)));
        assert_eq!(pick("違う", Some(240)), None);
    }

    #[test]
    fn covers_get_the_original_by_length_and_named_singer() {
        let songs = [
            lrc("プロポーズ", "すとぷり", 277.0),
            lrc("プロポーズ", "なとり", 178.0),
        ];
        let pick = |title: &str, secs| pick_original(&songs, "プロポーズ", title, secs);
        // The length alone tells the two songs apart.
        let found = pick("プロポーズ cover", 180).unwrap();
        assert_eq!(found.artist_name, "なとり");
        assert!(found.has_times());
        // The named singer wins over a closer length, without times.
        let found = pick("プロポーズ / なとり cover", 270).unwrap();
        assert_eq!(found.artist_name, "なとり");
        assert!(!found.has_times());
        assert_eq!(found.plain_lyrics.as_deref(), Some("a\nb"));
        // Near is enough only for a cover, and far is not.
        assert!(!pick("プロポーズ 歌ってみた", 190).unwrap().has_times());
        assert!(pick("プロポーズ", 190).is_none());
        assert!(pick("プロポーズ 歌ってみた", 225).is_none());
        assert!(pick_original(&songs, "プロ", "プロ cover", 178).is_none());
    }
}
