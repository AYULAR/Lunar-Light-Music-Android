//! Other recordings of the song that a title names: the original and covers of it.
//! A different song is worse than none, so everything here has to agree on the
//! song's name and roughly on its length.

use llm_core::Track;
use rustypipe::model::TrackItem;
use rustypipe::param::{Country, Language};

use crate::song_name::{is_cover, normalize, song_names};
use crate::{convert_track, YtmClient};

/// Recordings that are neither the original nor somebody singing it.
const OTHER_KINDS: &[&str] = &[
    "live",
    "ライブ",
    "remix",
    "instrumental",
    "inst",
    "off vocal",
    "カラオケ",
    "karaoke",
    "オルゴール",
    "music box",
    "piano",
    "ピアノ",
    "guitar",
    "ギター",
    "drum",
    "ドラム",
    "踊ってみた",
    "弾いてみた",
    "叩いてみた",
    "演奏してみた",
    "切り抜き",
    "解説",
    "歌い方",
    "ランキング",
    "メドレー",
    "medley",
    "nightcore",
    "short",
    "shorts",
    "reaction",
    "反応",
    "tutorial",
    "作業用",
    "1時間",
    "1 hour",
    "sped up",
    "slowed",
    "teaser",
    "予告",
    "first take",
    "acoustic",
    "立体音響",
    "8d",
    "歌詞動画",
    "再現",
];
const MAX_COVERS: usize = 30;

/// One thing a search found.
struct Found {
    track: Track,
    views: u64,
    /// From the catalogue of songs, not a video.
    song: bool,
}

#[derive(Debug, Default)]
pub struct SameSong {
    /// The song's name as searched for; empty when the title has none.
    pub name: String,
    /// `None` when it could not be told, or when it is the track itself.
    pub original: Option<Track>,
    pub covers: Vec<Track>,
}

fn word_in(text: &str, word: &str) -> bool {
    let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    text.match_indices(word).any(|(i, _)| {
        !(latin(word.chars().next()) && latin(text[..i].chars().next_back()))
            && !(latin(word.chars().next_back()) && latin(text[i + word.len()..].chars().next()))
    })
}

fn other_kind(title: &str) -> bool {
    let lower = title.to_lowercase();
    OTHER_KINDS.iter().any(|w| word_in(&lower, w))
}

/// Same singer, also when one name carries more ("まふまふ" and "まふまふちゃんねる").
fn same_singer(a: &str, b: &str) -> bool {
    let (a, b) = (normalize(a), normalize(b));
    let long = |s: &str| s.chars().count() >= 2;
    a == b || (long(&a) && b.contains(&a)) || (long(&b) && a.contains(&b))
}

/// Which of `names` the title goes by.
fn name_in<'a>(title: &str, names: &'a [String]) -> Option<&'a String> {
    let own: Vec<String> = song_names(title, "").iter().map(|n| normalize(n)).collect();
    names.iter().find(|n| own.contains(&normalize(n)))
}

/// Covers keep about the length of the song; another song of that name rarely does.
fn similar_length(a: Option<u64>, b: Option<u64>) -> bool {
    within(12, a, b)
}

fn within(percent: u64, a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if a > 0 && b > 0 => a.abs_diff(b) * 100 <= a.max(b) * percent,
        _ => false,
    }
}

/// The name without the ornaments around it, to search for.
fn plain(name: &str) -> String {
    let end = |c: char| !c.is_alphanumeric() && !"!！?？。…)）♡♥☆★".contains(c);
    let start = |c: char| !c.is_alphanumeric();
    name.trim_start_matches(start)
        .trim_end_matches(end)
        .to_string()
}

/// The title up to who covers it.
fn before_singer(title: &str) -> &str {
    let lower = title.to_ascii_lowercase();
    let at = ["covered by", "cover by"]
        .iter()
        .filter_map(|w| lower.find(w))
        .min();
    &title[..at.unwrap_or(title.len())]
}

/// The original among what was found, and which name it goes by. Who sang it is
/// told by this title or by the titles of other covers; only without either does
/// one that is watched far more than the rest count, if it is also in the catalogue.
fn pick_original<'a>(
    found: &'a [Found],
    names: &[String],
    this: &Track,
) -> Option<(&'a Track, String)> {
    let title_key = normalize(before_singer(&this.title));
    let mut others: Vec<(&str, String)> = found
        .iter()
        .filter(|f| f.track.id != this.id && is_cover(&f.track.title))
        // Covers of a namesake are mostly of another length.
        .filter(|f| within(6, f.track.duration_secs, this.duration_secs))
        .filter(|f| name_in(&f.track.title, names).is_some())
        .map(|f| {
            (
                f.track.id.as_str(),
                normalize(before_singer(&f.track.title)),
            )
        })
        .collect();
    others.sort();
    others.dedup();
    let this_covers = is_cover(&this.title);
    let fits: Vec<(&Found, &String, bool, usize)> = found
        .iter()
        .filter(|f| !is_cover(&f.track.title) && !other_kind(&f.track.title))
        .filter(|f| similar_length(f.track.duration_secs, this.duration_secs))
        .filter(|f| {
            !this_covers || !same_singer(&f.track.artists_display(), &this.artists_display())
        })
        .filter(|f| {
            let singer = normalize(&f.track.artists_display());
            singer.is_empty()
                || !normalize(&this.title[before_singer(&this.title).len()..]).contains(&singer)
        })
        .filter_map(|f| {
            let name = name_in(&f.track.title, names)?;
            let keys: Vec<String> = f.track.artists.iter().map(|a| normalize(a)).collect();
            let says = |t: &str| {
                keys.iter()
                    .any(|a| a.chars().count() >= 2 && *a != normalize(name) && t.contains(a))
            };
            let votes = others.iter().filter(|(_, t)| says(t)).count();
            Some((f, name, says(&title_key), votes))
        })
        .collect();
    let (best, name, named, votes) = fits.iter().max_by_key(|x| (x.2, x.3, x.0.views))?;
    let singer = best.track.artists_display();
    if !named && *votes < 2.max(others.len() / 7) {
        let rival = fits
            .iter()
            .filter(|x| !same_singer(&x.0.track.artists_display(), &singer))
            .map(|x| x.0.views)
            .max()
            .unwrap_or(0);
        let secs = |t: &Track| t.duration_secs.unwrap_or(0);
        let close = secs(&best.track).abs_diff(secs(this)) * 100 <= secs(this) * 7;
        let released = fits
            .iter()
            .any(|x| x.0.song && same_singer(&x.0.track.artists_display(), &singer));
        if best.views / 2 <= rival || !close || !released {
            return None;
        }
    }
    // The catalogue's recording by the same singer sounds better than the video.
    let song = fits
        .iter()
        .find(|x| x.0.song && x.1 == *name && same_singer(&x.0.track.artists_display(), &singer));
    Some((&song.map_or(*best, |s| s.0).track, name.to_string()))
}

/// Covers of `name`, one for each singer, in the order found.
fn pick_covers(
    found: Vec<Found>,
    name: &str,
    this: &Track,
    original: Option<&Track>,
) -> Vec<Track> {
    let names = [name.to_string()];
    let secs = original.map_or(this.duration_secs, |o| o.duration_secs);
    // Who else has a song of this name: covers that say so are of that one.
    let namesakes: Vec<String> = original.map_or(Vec::new(), |o| {
        found
            .iter()
            .filter(|f| f.song && !is_cover(&f.track.title))
            .filter(|f| name_in(&f.track.title, &names).is_some())
            .filter(|f| !same_singer(&f.track.artists_display(), &o.artists_display()))
            .flat_map(|f| f.track.artists.iter().map(|a| normalize(a)))
            .filter(|a| a.chars().count() >= 4 && !normalize(name).contains(a.as_str()))
            .collect()
    });
    let by = original.map(|o| normalize(&o.artists_display()));
    let mut out: Vec<Track> = Vec::new();
    for f in found {
        let t = f.track;
        let singer = t.artists_display();
        if t.id != this.id
            && is_cover(&t.title)
            && !other_kind(&t.title)
            && name_in(&t.title, &names).is_some()
            && similar_length(t.duration_secs, secs)
            && by.as_ref() != Some(&normalize(&singer))
            && !namesakes
                .iter()
                .any(|n| normalize(&t.title).contains(n) && !normalize(&singer).contains(n))
            && normalize(&singer) != normalize(&this.artists_display())
            && !out
                .iter()
                .any(|o| normalize(&o.artists_display()) == normalize(&singer))
        {
            out.push(t);
        }
    }
    out.truncate(MAX_COVERS);
    out
}

impl YtmClient {
    async fn found_songs(&self, query: String) -> Result<Vec<Found>, String> {
        let res = self
            .query()
            .lang(Language::Ja)
            .country(Country::Jp)
            .music_search_tracks(query)
            .await;
        Ok(listed(res.map_err(|e| e.to_string())?.items.items, true))
    }

    async fn found_videos(&self, query: String) -> Result<Vec<Found>, String> {
        let res = self
            .query()
            .lang(Language::Ja)
            .country(Country::Jp)
            .music_search_videos(query)
            .await;
        Ok(listed(res.map_err(|e| e.to_string())?.items.items, false))
    }

    /// Looks for the original of `this` and for others who cover it.
    pub async fn same_song(&self, this: &Track) -> Result<SameSong, String> {
        let singer = this.artists_display();
        let mut names: Vec<String> = song_names(&this.title, &singer)
            .iter()
            .map(|n| plain(n))
            .filter(|n| !n.is_empty())
            .collect();
        names.truncate(2);
        let Some(first) = names.first().cloned() else {
            return Ok(SameSong::default());
        };
        let both = names.join(" ");
        let (a, b, c, d, e, f) = tokio::join!(
            self.found_videos(format!("{both} 歌ってみた")),
            self.found_videos(format!("{first} 歌ってみた")),
            self.found_videos(format!("{first} cover")),
            self.found_videos(first.clone()),
            self.found_songs(first.clone()),
            async {
                if both == first {
                    Ok(Vec::new())
                } else {
                    self.found_songs(both.clone()).await
                }
            },
        );
        let mut error = None;
        let mut found = Vec::new();
        for part in [a, b, c, d, e, f] {
            match part {
                Ok(p) => found.extend(p),
                Err(e) => error = Some(e),
            }
        }
        if let (true, Some(e)) = (found.is_empty(), error) {
            return Err(e);
        }
        let picked = pick_original(&found, &names, this);
        let (original, name) = match picked {
            Some((t, name)) => (Some(t.clone()), name),
            None => (None, first),
        };
        Ok(SameSong {
            covers: pick_covers(found, &name, this, original.as_ref()),
            original: original
                .filter(|o| o.id != this.id && !same_singer(&o.artists_display(), &singer)),
            name,
        })
    }
}

fn listed(items: Vec<TrackItem>, song: bool) -> Vec<Found> {
    let one = |i: TrackItem| Found {
        views: i.view_count.unwrap_or(0),
        track: convert_track(i),
        song,
    };
    items.into_iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(title: &str, by: &str, secs: u64, views: u64, song: bool) -> Found {
        let track = Track {
            id: format!("{title}{by}{song}"),
            title: title.into(),
            artists: vec![by.into()],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(secs),
            thumbnail_url: None,
        };
        Found { track, views, song }
    }
    fn original(found: &[Found], title: &str, by: &str, secs: u64) -> Option<String> {
        let this = self::found(title, by, secs, 0, false).track;
        let names = song_names(title, by);
        pick_original(found, &names, &this).map(|(t, _)| t.artists_display())
    }

    #[test]
    fn the_title_names_the_original() {
        let all = [
            found("夜のしおり", "有名な歌手", 200, 9_000_000, true),
            found("夜のしおり", "作者A", 201, 5_000, true),
        ];
        let title = "【歌ってみた】夜のしおり / 作者A covered by 歌い手";
        assert_eq!(
            original(&all, title, "歌い手", 203).as_deref(),
            Some("作者A")
        );
        // Who it is covered by is not who made it.
        let title = "夜のしおり covered by 有名な歌手 × 歌い手";
        assert_eq!(
            original(&all, title, "歌い手", 203).as_deref(),
            Some("作者A")
        );
    }

    #[test]
    fn other_covers_name_the_original() {
        let mut all = vec![
            found("夜のしおり", "有名な歌手", 200, 9_000_000, true),
            found("夜のしおり", "作者A", 201, 5_000_000, true),
        ];
        assert_eq!(original(&all, "夜のしおり 歌ってみた", "歌い手", 203), None);
        for i in 0..4 {
            let title = format!("夜のしおり / 作者A 歌ってみた {i}");
            all.push(found(&title, &format!("別の人{i}"), 200, 10, false));
        }
        let got = original(&all, "夜のしおり 歌ってみた", "歌い手", 203);
        assert_eq!(got.as_deref(), Some("作者A"));
    }

    #[test]
    fn another_song_of_the_name_is_left_out() {
        let first = found("Sleepwalk", "なとり", 149, 1000, true);
        let all = vec![
            found("Sleepwalk", "Santo & Johnny", 142, 900, true),
            found("Sleepwalk / なとり (cover)", "甲", 150, 1, false),
            found("Santo & Johnny - Sleepwalk (cover)", "乙", 142, 1, false),
            found("Sleepwalk cover", "丙", 260, 1, false),
            found("Sleepwalk なとり 歌ってみた メドレー", "丁", 150, 1, false),
            found("Sleepwalker cover", "戊", 150, 1, false),
            found("Sleepwalk 歌ってみた", "歌い手", 150, 1, false),
            found("【歌ってみた】Sleepwalk", "甲", 150, 1, false),
        ];
        let this = found("Sleepwalk 歌ってみた", "歌い手", 148, 0, true).track;
        let covers = pick_covers(all, "Sleepwalk", &this, Some(&first.track));
        let singers: Vec<_> = covers.iter().map(Track::artists_display).collect();
        assert_eq!(singers, ["甲"]);
    }
}
