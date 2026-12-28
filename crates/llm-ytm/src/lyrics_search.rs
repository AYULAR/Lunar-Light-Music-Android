//! Lyrics looked for by hand, after the automatic way found none or the wrong ones.
//! That way wants one sure answer; here several places are asked at once and everything
//! that could be it is listed, the likeliest first, for the user to choose from.

use std::collections::HashSet;
use std::time::Duration;

use futures_util::future::join_all;
use llm_core::{LyricLine, LyricsData, Track};
use rustypipe::param::{Country, Language};
use serde_json::{json, Value};

use crate::lyrics::{self, LrcLibSong};
use crate::song_name::{is_cover, normalize, song_names};
use crate::{convert_track, LyricsMatch, YtmClient};

/// Up to here two recordings are taken to be equally long.
const SAME_LENGTH_SECS: f64 = 5.0;
const MAX_MATCHES: usize = 30;
/// Songs of one place whose lyrics are fetched one by one.
const MAX_FETCHED: usize = 5;
/// LRCLIB returns at most this many, so a common name may hide the right song.
const LRCLIB_PAGE: usize = 20;
const TIMEOUT: Duration = Duration::from_secs(6);
/// Fewer lines than this are a remark, not lyrics.
const MIN_LINES: usize = 6;
const MIN_LETTERS: usize = 60;
/// The place of subtitles that only translate the song: below any lyrics of that name.
const TRANSLATED: i32 = 20;
/// What one place may take; the others are shown without it.
const PATIENCE: Duration = Duration::from_secs(8);
const LRCLIB_PATIENCE: Duration = Duration::from_secs(14);

pub const FROM_CAPTIONS: &str = "動画の字幕";
pub const FROM_LISTENING: &str = "自動の聞き取り";
pub const FROM_DESCRIPTION: &str = "動画の説明欄";

/// The song that lyrics are looked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct LyricsWanted<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub artist: &'a str,
    pub duration_secs: Option<f64>,
}

/// What a match is compared with.
struct Aim {
    /// The names the song may go by, as compared.
    names: Vec<String>,
    /// Everything known about the song in one piece: a singer named in it is likely right.
    all: String,
    secs: f64,
}

impl Aim {
    fn new(names: &[String], query: &str, song: &LyricsWanted) -> Self {
        Self {
            names: names.iter().map(|n| normalize(n)).collect(),
            all: format!(
                "{}\n{}\n{}",
                normalize(query),
                normalize(song.title),
                normalize(song.artist)
            ),
            secs: song.duration_secs.unwrap_or(0.0),
        }
    }

    fn off_by(&self, secs: f64) -> Option<f64> {
        (self.secs > 0.0 && secs > 0.0).then(|| (secs - self.secs).abs())
    }

    /// 3: the likeliest name, 2: another name it may go by, 1: one holds the other,
    /// 0: something else. The singer's own
    /// name in either title says nothing about the song.
    fn name_fit(&self, title: &str, singer: &str) -> u8 {
        let long = |s: &str| s.chars().count() >= 3;
        let singer = normalize(singer);
        let of_song = |k: &str| !k.is_empty() && !singer.contains(k);
        let mut keys: Vec<String> = song_names(title, "").iter().map(|n| normalize(n)).collect();
        keys.push(normalize(title));
        if keys.iter().any(|k| of_song(k)) {
            keys.retain(|k| of_song(k));
        }
        let mut names: Vec<&String> = self.names.iter().filter(|n| of_song(n)).collect();
        if names.is_empty() {
            names = self.names.iter().collect();
        }
        if names.first().is_some_and(|n| keys.contains(n)) {
            return 3;
        }
        if keys.iter().any(|k| names.contains(&k)) {
            return 2;
        }
        let holds = |k: &String| {
            (long(k) && self.all.contains(k.as_str()))
                || names.iter().any(|n| long(n) && k.contains(n.as_str()))
        };
        if keys.iter().any(holds) {
            1
        } else {
            0
        }
    }

    /// Whether what is known of the song names this singer.
    fn names_singer(&self, singer: &str) -> bool {
        singer
            .split([',', '&', '、', '/', '(', ')'])
            .map(normalize)
            .chain([normalize(singer)])
            .any(|s| {
                s.chars().count() >= 2 && self.names.first() != Some(&s) && self.all.contains(&s)
            })
    }

    fn score(&self, m: &LyricsMatch) -> i32 {
        let own = match m.data.source.as_deref() {
            // For this very recording, but what a machine heard is full of mistakes.
            Some(FROM_CAPTIONS) if japanese(&m.title) && !japanese(&words(&m.data)) => {
                return TRANSLATED;
            }
            Some(FROM_CAPTIONS) => return 95,
            Some(FROM_DESCRIPTION) => return 75,
            Some(FROM_LISTENING) => return 30,
            _ => 0,
        };
        let fit = self.name_fit(&m.title, &m.artist);
        let name = [0, 25, 30, 40][fit as usize];
        // A name in second place is often the singer's, and other songs by them are not it.
        let singer = match self.names_singer(&m.artist) {
            true if fit == 1 || fit == 3 => 25,
            true => 5,
            false => 0,
        };
        let length = match self.off_by(m.duration_secs) {
            // By chance as long as this one.
            Some(d) if d <= SAME_LENGTH_SECS && name == 0 => 5,
            Some(d) if d <= SAME_LENGTH_SECS => 20,
            Some(d) if d <= 20.0 && name > 0 => 10,
            Some(d) if d > 90.0 => -8,
            _ => 0,
        };
        own + name + singer + length + if m.data.synced.is_empty() { 0 } else { 12 }
    }

    /// The likeliest first; the same words once.
    fn rank(&self, mut found: Vec<LyricsMatch>) -> Vec<LyricsMatch> {
        for m in &mut found {
            m.near = self
                .off_by(m.duration_secs)
                .is_some_and(|d| d <= SAME_LENGTH_SECS);
        }
        let mut found: Vec<(i32, f64, LyricsMatch)> = found
            .into_iter()
            .map(|m| {
                (
                    self.score(&m),
                    self.off_by(m.duration_secs).unwrap_or(f64::MAX),
                    m,
                )
            })
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
        let mut seen = HashSet::new();
        let mut out: Vec<LyricsMatch> = found
            .into_iter()
            .map(|(_, _, m)| m)
            .filter(|m| seen.insert((m.data.synced.is_empty(), words(&m.data), m.near)))
            .collect();
        out.truncate(MAX_MATCHES);
        out
    }
}

fn japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, 'ぁ'..='ヿ'))
}

/// The words alone, so that lyrics that only differ in spacing count as the same.
fn words(data: &LyricsData) -> String {
    if data.synced.is_empty() {
        data.plain.iter().map(|l| normalize(l)).collect()
    } else {
        data.synced.iter().map(|l| normalize(&l.text)).collect()
    }
}

fn timed(lines: Vec<LyricLine>, source: &str) -> LyricsData {
    LyricsData {
        synced: lines,
        plain: Vec::new(),
        source: Some(source.to_string()),
    }
}

fn from_lrclib(song: LrcLibSong) -> Option<LyricsMatch> {
    let mut data = LyricsData::default();
    let (title, artist) = (song.track_name.clone(), song.artist_name.clone());
    let duration_secs = song.duration.unwrap_or(0.0);
    YtmClient::apply_lrclib(&mut data, song);
    (!data.synced.is_empty() || !data.plain.is_empty()).then_some(LyricsMatch {
        title,
        artist,
        duration_secs,
        near: false,
        data,
    })
}

/// The queries for the places that want the name alone, the likeliest first.
fn name_queries(typed: &str, names: &[String], song: &LyricsWanted) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if !typed.is_empty() {
        out.push(typed.to_string());
    }
    out.extend(names.iter().take(2).cloned());
    // The singer of a cover is not the one the lyrics are filed under.
    if let (true, false, Some(name)) = (typed.is_empty(), is_cover(song.title), names.first()) {
        if !song.artist.trim().is_empty() {
            out.push(format!("{name} {}", song.artist.trim()));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|q| seen.insert(normalize(q)));
    out.truncate(3);
    out
}

async fn within<T: Default>(limit: Duration, work: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(limit, work).await.unwrap_or_default()
}

impl YtmClient {
    /// Everything that may be the lyrics of `song`, the likeliest first. Without a query
    /// the song's own name is searched for. Returns the text searched for as well.
    pub async fn search_lyrics(
        &self,
        query: &str,
        song: &LyricsWanted<'_>,
    ) -> (String, Result<Vec<LyricsMatch>, String>) {
        let typed = query.trim();
        let mut names = song_names(
            if typed.is_empty() { song.title } else { typed },
            if typed.is_empty() { song.artist } else { "" },
        );
        if names.is_empty() && typed.is_empty() && !song.title.trim().is_empty() {
            names.push(song.title.trim().to_string());
        }
        let shown = if typed.is_empty() {
            names.first().cloned().unwrap_or_default()
        } else {
            typed.to_string()
        };
        if shown.is_empty() {
            return (shown, Ok(Vec::new()));
        }
        let queries = name_queries(typed, &names, song);
        let mut aim = Aim::new(&names, typed, song);
        if !typed.is_empty() {
            aim.names.insert(0, normalize(typed));
        }

        let (lrclib, kugou, songs, own) = tokio::join!(
            self.lrclib_all(&queries),
            within(PATIENCE, self.kugou_all(&queries, &aim)),
            within(PATIENCE, self.catalogue(typed, &names, song)),
            within(PATIENCE, self.own_words(song)),
        );
        let (mut found, mut error) = lrclib;
        found.extend(kugou);
        // YouTube Music understands a title that is a whole sentence. What it names
        // is then looked for in the other places too.
        let named = songs
            .iter()
            .take(3)
            .map(|t| song_names(&t.title, &t.artists_display()))
            .find_map(|n| {
                n.into_iter().find(|n| {
                    let key = normalize(n);
                    // A few letters of a longer name may be another song.
                    let part = aim.names.iter().any(|n| n.contains(&key));
                    key.chars().count() >= if part { 5 } else { 3 }
                        && !aim.names.contains(&key)
                        && aim.all.contains(&key)
                })
            });
        let lost = !found.iter().any(|m| aim.name_fit(&m.title, &m.artist) >= 1);
        let again = async {
            match named.filter(|_| lost) {
                Some(name) => {
                    let query = [name.clone()];
                    let aim = Aim::new(&query, typed, song);
                    let (a, b) = tokio::join!(
                        self.lrclib_all(&query),
                        within(PATIENCE, self.kugou_all(&query, &aim))
                    );
                    (a.0.into_iter().chain(b).collect(), Some(normalize(&name)))
                }
                None => (Vec::new(), None),
            }
        };
        let (catalogue, (more, name)) =
            tokio::join!(within(PATIENCE, self.catalogue_words(&songs, &aim)), again);
        aim.names.splice(0..0, name);
        found.extend(catalogue);
        found.extend(more);
        found.extend(own);
        if !found.is_empty() {
            error = None;
        }
        let ranked = aim.rank(found);
        (shown, error.map_or(Ok(ranked), Err))
    }

    async fn lrclib_all(&self, queries: &[String]) -> (Vec<LyricsMatch>, Option<String>) {
        let late = || {
            (
                Vec::new(),
                Some("歌詞の検索に時間がかかりすぎました".to_string()),
            )
        };
        tokio::time::timeout(LRCLIB_PATIENCE, self.ask_lrclib(queries))
            .await
            .unwrap_or_else(|_| late())
    }

    async fn ask_lrclib(&self, queries: &[String]) -> (Vec<LyricsMatch>, Option<String>) {
        let ask = |q: String| async move {
            let first = lyrics::search_lrclib(&self.http, "q", &q).await;
            if first.is_err() {
                // Mostly "too many requests", which passes quickly.
                tokio::time::sleep(Duration::from_millis(1500)).await;
                return lyrics::search_lrclib(&self.http, "q", &q).await;
            }
            first
        };
        let mut answers = join_all(queries.iter().cloned().map(ask)).await;
        if let [first, second, ..] = queries {
            let full = answers[0].as_ref().is_ok_and(|a| a.len() >= LRCLIB_PAGE);
            if full && !second.starts_with(first.as_str()) {
                answers.push(ask(format!("{first} {second}")).await);
            }
        }
        let mut error = None;
        let mut found = Vec::new();
        for answer in answers {
            match answer {
                Ok(songs) => found.extend(songs.into_iter().filter_map(from_lrclib)),
                Err(e) => error = Some(e),
            }
        }
        (found, error)
    }

    async fn kugou_all(&self, queries: &[String], aim: &Aim) -> Vec<LyricsMatch> {
        let lists = join_all(queries.iter().map(|q| lyrics::search_kugou(&self.http, q))).await;
        let mut seen = HashSet::new();
        let mut songs: Vec<_> = lists
            .into_iter()
            .flatten()
            .filter(|s| {
                seen.insert(s.hash.clone()) && aim.name_fit(&s.songname, &s.singername) >= 1
            })
            .collect();
        songs.sort_by(|a, b| {
            let key = |s: &lyrics::KugouSong| {
                (
                    3 - aim.name_fit(&s.songname, &s.singername),
                    aim.off_by(s.duration as f64).unwrap_or(0.0) as u64,
                )
            };
            key(a).cmp(&key(b))
        });
        songs.truncate(MAX_FETCHED);
        let fetched = join_all(
            songs
                .iter()
                .map(|s| lyrics::fetch_kugou_lyrics(&self.http, &s.hash)),
        )
        .await;
        songs
            .into_iter()
            .zip(fetched)
            .filter_map(|(s, lines)| {
                Some(LyricsMatch {
                    title: s.songname,
                    artist: s.singername,
                    duration_secs: s.duration as f64,
                    near: false,
                    data: timed(lines?, "KuGou"),
                })
            })
            .collect()
    }

    /// Songs of YouTube Music's catalogue that the title may mean, in its order.
    async fn catalogue(
        &self,
        typed: &str,
        names: &[String],
        song: &LyricsWanted<'_>,
    ) -> Vec<Track> {
        let queries = if typed.is_empty() {
            vec![names.join(" "), song.title.trim().to_string()]
        } else {
            vec![typed.to_string()]
        };
        let ask = |q: String| async move {
            // In Japanese, or the names come back in Latin letters.
            self.query()
                .lang(Language::Ja)
                .country(Country::Jp)
                .music_search_tracks(q)
                .await
        };
        let lists = join_all(queries.into_iter().map(ask)).await;
        let mut seen = HashSet::from([song.id.to_string()]);
        lists
            .into_iter()
            .flatten()
            .flat_map(|r| r.items.items.into_iter().take(10))
            .map(convert_track)
            .filter(|t| seen.insert(t.id.clone()))
            .collect()
    }

    async fn catalogue_words(&self, songs: &[Track], aim: &Aim) -> Vec<LyricsMatch> {
        let mut songs: Vec<&Track> = songs
            .iter()
            .filter(|t| aim.name_fit(&t.title, &t.artists_display()) >= 1)
            .collect();
        // Covers are listed next to the original, which is the one with lyrics.
        songs.sort_by_key(|t| {
            (
                is_cover(&t.title),
                !aim.names_singer(&t.artists_display()),
                3 - aim.name_fit(&t.title, &t.artists_display()),
            )
        });
        songs.truncate(MAX_FETCHED);
        let ask = |t: &Track| {
            let t = t.clone();
            async move {
                Some(LyricsMatch {
                    data: self.ytm_words(&t.id).await?,
                    artist: t.artists_display(),
                    duration_secs: t.duration_secs.unwrap_or(0) as f64,
                    near: false,
                    title: t.title,
                })
            }
        };
        join_all(songs.into_iter().map(ask))
            .await
            .into_iter()
            .flatten()
            .collect()
    }

    /// YouTube Music's lyrics of a song, with times if it has them.
    async fn ytm_words(&self, id: &str) -> Option<LyricsData> {
        let lyrics_id = self.ytm_lyrics_id(id).await?;
        if let Some(lines) = lyrics::fetch_ytm_timed(&self.http, &lyrics_id).await {
            return Some(timed(lines, "YouTube Music"));
        }
        let page = self.query().music_lyrics(lyrics_id).await.ok()?;
        let plain: Vec<String> = page
            .body
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        (!plain.is_empty()).then(|| LyricsData {
            plain,
            source: Some("YouTube Music".into()),
            ..Default::default()
        })
    }

    /// What the video itself carries: its subtitles and the words in its description.
    async fn own_words(&self, song: &LyricsWanted<'_>) -> Vec<LyricsMatch> {
        if !llm_core::is_valid_video_id(song.id) {
            return Vec::new();
        }
        let Some(page) = fetch_video(&self.http, song.id).await else {
            return Vec::new();
        };
        let one = |data: LyricsData| LyricsMatch {
            title: song.title.to_string(),
            artist: song.artist.to_string(),
            duration_secs: song.duration_secs.unwrap_or(0.0),
            near: false,
            data,
        };
        let mut out = Vec::new();
        if let Some((url, by_machine)) = pick_captions(&page) {
            let source = if by_machine {
                FROM_LISTENING
            } else {
                FROM_CAPTIONS
            };
            let lines = fetch_captions(&self.http, &url).await.unwrap_or_default();
            let letters: usize = lines.iter().map(|l| l.text.chars().count()).sum();
            if lines.len() >= MIN_LINES && letters >= MIN_LETTERS {
                out.push(one(timed(lines, source)));
            }
        }
        let about = page["videoDetails"]["shortDescription"]
            .as_str()
            .unwrap_or_default();
        if let Some(plain) = described_lyrics(about) {
            out.push(one(LyricsData {
                plain,
                source: Some(FROM_DESCRIPTION.into()),
                ..Default::default()
            }));
        }
        out
    }
}

/// The mobile app's page of a video. Other clients get subtitles that cannot be opened.
async fn fetch_video(http: &reqwest::Client, id: &str) -> Option<Value> {
    let body = json!({
        "videoId": id,
        "context": { "client": {
            "clientName": "ANDROID",
            "clientVersion": "20.10.38",
            "androidSdkVersion": 34,
            "hl": "ja",
            "gl": "JP",
        }},
    });
    http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .timeout(TIMEOUT)
        .header(
            "User-Agent",
            "com.google.android.youtube/20.10.38 (Linux; U; Android 14) gzip",
        )
        .header("X-Goog-FieldMask", "captions,videoDetails.shortDescription")
        .json(&body)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()
}

/// The address of the best subtitles, and whether a machine wrote them. Written ones
/// come first, and Japanese before others. Speech heard as another language is noise.
fn pick_captions(page: &Value) -> Option<(String, bool)> {
    let tracks = page["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"].as_array()?;
    let (url, by_machine, _) = tracks
        .iter()
        .filter_map(|t| {
            let lang = t["languageCode"].as_str()?;
            let by_machine = t["kind"] == "asr";
            let place = if lang.starts_with("ja") {
                0
            } else if lang.starts_with("en") {
                1
            } else {
                2
            };
            (!by_machine || place == 0).then_some((t["baseUrl"].as_str()?, by_machine, place))
        })
        .min_by_key(|(_, by_machine, place)| (*by_machine, *place))?;
    // The address comes from the reply; nothing but YouTube is asked.
    url.starts_with("https://www.youtube.com/")
        .then(|| (url.to_string(), by_machine))
}

async fn fetch_captions(http: &reqwest::Client, url: &str) -> Option<Vec<LyricLine>> {
    let mut url = reqwest::Url::parse(url).ok()?;
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k != "fmt")
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(kept)
        .append_pair("fmt", "json3");
    let page: Value = http
        .get(url)
        .timeout(TIMEOUT)
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    Some(parse_captions(&page))
}

fn parse_captions(page: &Value) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    for event in page["events"].as_array().into_iter().flatten() {
        let text: String = event["segs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["utf8"].as_str())
            .collect();
        let text = without_sounds(&text);
        let (Some(ms), false) = (event["tStartMs"].as_f64(), normalize(&text).is_empty()) else {
            continue;
        };
        let time_secs = ms / 1000.0;
        // Two at the same moment are who sings and what, or two halves of a line.
        match lines.last_mut() {
            Some(last) if last.time_secs == time_secs => {
                if last.text != text {
                    last.text = format!("{} {text}", last.text);
                }
            }
            _ => lines.push(LyricLine { time_secs, text }),
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

/// Drops marks such as "[音楽]" and invisible characters, and makes one line of it.
fn without_sounds(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = 0.max(depth - 1),
            '\u{200b}'..='\u{200f}' | '\u{feff}' => {}
            _ if depth > 0 => {}
            c => out.push(if c.is_whitespace() { ' ' } else { c }),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lyrics below a heading such as "【歌詞】" in a video's description.
fn described_lyrics(about: &str) -> Option<Vec<String>> {
    let heading = |l: &str| {
        matches!(
            normalize(l).as_str(),
            "歌詞" | "lyrics" | "lyric" | "歌詞lyrics" | "lyrics歌詞" | "以下歌詞"
        )
    };
    let all: Vec<&str> = about.lines().map(str::trim).collect();
    let start = all.iter().position(|l| heading(l))? + 1;
    let mut lines = Vec::new();
    for l in &all[start..] {
        let rule = l.chars().count() >= 4 && normalize(l).is_empty();
        if rule && lines.is_empty() {
            continue;
        }
        if rule
            || l.contains("://")
            || l.starts_with(['#', '■', '▼', '◆', '●', '【', '▶'])
            || heading(l)
        {
            break;
        }
        if !l.is_empty() {
            lines.push(l.to_string());
        }
    }
    (lines.len() >= MIN_LINES).then_some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(title: &str, artist: &str, secs: f64, has_times: bool) -> LyricsMatch {
        let text = format!("{title}{artist}{secs}");
        let data = if has_times {
            timed(
                vec![LyricLine {
                    time_secs: 1.0,
                    text,
                }],
                "LRCLIB",
            )
        } else {
            LyricsData {
                plain: vec![text],
                ..Default::default()
            }
        };
        LyricsMatch {
            title: title.into(),
            artist: artist.into(),
            duration_secs: secs,
            near: false,
            data,
        }
    }
    fn ranked(title: &str, artist: &str, secs: f64, found: Vec<LyricsMatch>) -> Vec<String> {
        let song = LyricsWanted {
            id: "",
            title,
            artist,
            duration_secs: Some(secs),
        };
        let aim = Aim::new(&song_names(title, artist), "", &song);
        aim.rank(found)
            .into_iter()
            .map(|m| format!("{}/{}", m.title, m.artist))
            .collect()
    }

    #[test]
    fn the_named_original_comes_first() {
        let got = ranked(
            "【歌ってみた】夜のしおり / 作者A covered by 歌い手",
            "歌い手",
            200.0,
            vec![
                hit("別の曲", "だれか", 200.0, true),
                hit("夜のしおり", "同じ名の人", 201.0, true),
                hit("夜のしおり", "作者A", 230.0, true),
                hit("夜のしおり (Live)", "だれか", 300.0, false),
            ],
        );
        assert_eq!(
            got,
            [
                "夜のしおり/作者A",
                "夜のしおり/同じ名の人",
                "夜のしおり (Live)/だれか",
                "別の曲/だれか"
            ]
        );
    }

    #[test]
    fn other_songs_of_the_singer_come_last() {
        let got = ranked(
            "夜のしおり/作者A cover",
            "歌い手",
            200.0,
            vec![
                hit("作者A - 別の曲", "作者A", 200.0, true),
                hit("夜のしおり", "同じ名の人", 260.0, false),
            ],
        );
        assert_eq!(got[0], "夜のしおり/同じ名の人");
    }

    #[test]
    fn translated_subtitles_come_after_lyrics() {
        let caption = |text: &str| {
            let mut m = hit("夜のしおり / 作者A cover", "歌い手", 200.0, true);
            m.data = timed(
                vec![LyricLine {
                    time_secs: 1.0,
                    text: text.into(),
                }],
                FROM_CAPTIONS,
            );
            m
        };
        let first = |text: &str| {
            let found = vec![caption(text), hit("夜のしおり", "作者A", 300.0, true)];
            ranked("夜のしおり / 作者A cover", "歌い手", 200.0, found).remove(0)
        };
        assert_eq!(first("A bookmark"), "夜のしおり/作者A");
        assert_eq!(first("しおりをはさむ"), "夜のしおり / 作者A cover/歌い手");
    }

    #[test]
    fn a_name_inside_a_long_title_counts() {
        let got = ranked(
            "みんなが知っている夜のしおりを全力で歌った",
            "x",
            200.0,
            vec![
                hit("別の曲", "だれか", 200.0, true),
                hit("夜のしおり", "作者A", 260.0, true),
            ],
        );
        assert_eq!(got[0], "夜のしおり/作者A");
    }

    #[test]
    fn the_same_words_are_listed_once() {
        let twice = || {
            let mut m = hit("夜のしおり", "作者A", 200.0, true);
            m.data.synced[0].text = "ひとつ め".into();
            m
        };
        let mut other = twice();
        other.data.synced[0].text = "ひとつめ".into();
        assert_eq!(
            ranked("夜のしおり", "作者A", 200.0, vec![twice(), other]).len(),
            1
        );
    }

    #[test]
    fn queries_leave_out_who_covers() {
        let ask = |title, artist| {
            let song = LyricsWanted {
                title,
                artist,
                ..Default::default()
            };
            name_queries("", &song_names(title, artist), &song)
        };
        assert_eq!(
            ask("夜のしおり / 作者A 歌ってみた", "歌い手"),
            ["夜のしおり", "作者A"]
        );
        assert_eq!(
            ask("夜のしおり", "作者A"),
            ["夜のしおり", "夜のしおり 作者A"]
        );
    }

    #[test]
    fn captions_become_lines() {
        let page = json!({ "events": [
            { "tStartMs": 0 },
            { "tStartMs": 500, "segs": [{ "utf8": "[音楽]" }] },
            { "tStartMs": 1500, "segs": [{ "utf8": "ひとつ" }, { "utf8": "め[歌声]\nの\u{200b}行" }] },
            { "tStartMs": 1600, "segs": [{ "utf8": "\n" }] },
            { "tStartMs": 2500, "segs": [{ "utf8": "甲" }] },
            { "tStartMs": 2500, "segs": [{ "utf8": "ふたつめ" }] },
        ]});
        let got: Vec<_> = parse_captions(&page)
            .into_iter()
            .map(|l| (l.time_secs, l.text))
            .collect();
        assert_eq!(
            got,
            [
                (1.5, "ひとつめ の行".to_string()),
                (2.5, "甲 ふたつめ".to_string())
            ]
        );
        assert!(parse_captions(&json!({})).is_empty());
    }

    #[test]
    fn written_captions_come_before_heard_ones() {
        let page = |list: Value| json!({ "captions": { "playerCaptionsTracklistRenderer": { "captionTracks": list } } });
        let track = |lang: &str, kind: &str| {
            json!({ "languageCode": lang, "kind": kind,
            "baseUrl": format!("https://www.youtube.com/{lang}{kind}") })
        };
        let pick = |list: Value| {
            pick_captions(&page(list)).map(|(u, m)| (u.replace("https://www.youtube.com/", ""), m))
        };
        assert_eq!(
            pick(json!([
                track("ja", "asr"),
                track("en", ""),
                track("ja", "")
            ])),
            Some(("ja".into(), false))
        );
        assert_eq!(
            pick(json!([track("ja", "asr")])),
            Some(("jaasr".into(), true))
        );
        assert_eq!(pick(json!([track("ko", "asr")])), None);
        assert_eq!(
            pick(json!([{ "languageCode": "ja", "baseUrl": "https://example.com/x" }])),
            None
        );
        assert_eq!(pick_captions(&json!({})), None);
    }

    #[test]
    fn lyrics_in_a_description_are_taken_out() {
        let song = "一\n二\n\n三\n四\n五\n六";
        let about = format!("Mix：だれか\nhttps://example.com\n【歌詞】\n----\n{song}\n\n■ リンク\nhttps://example.com");
        assert_eq!(
            described_lyrics(&about).unwrap(),
            ["一", "二", "三", "四", "五", "六"]
        );
        assert!(described_lyrics("歌詞\n短い\nhttps://example.com").is_none());
        assert!(described_lyrics("歌詞はこちら\n一\n二\n三\n四\n五\n六").is_none());
    }
}
