//! Other recordings of the song that a title names: the original and covers of it.
//! A different song is worse than none, so everything here has to agree on the
//! song's name and roughly on its length.

use llm_core::Track;
use rustypipe::model::TrackItem;
use rustypipe::param::{Country, Language};

use crate::backings::Backing;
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
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Found {
    pub(crate) track: Track,
    pub(crate) views: u64,
    /// From the catalogue of songs, not a video.
    pub(crate) song: bool,
}

#[derive(Debug, Default)]
pub struct SameSong {
    /// The song's name as searched for; empty when the title has none.
    pub name: String,
    /// `None` when it could not be told, or when it is the track itself.
    pub original: Option<Track>,
    /// The track itself is the original, or by who made it.
    pub is_original: bool,
    pub covers: Vec<Track>,
    /// The song without its singing, the surest first.
    pub backings: Vec<Backing>,
}

pub(crate) fn word_in(text: &str, word: &str) -> bool {
    let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    text.match_indices(word).any(|(i, _)| {
        !(latin(word.chars().next()) && latin(text[..i].chars().next_back()))
            && !(latin(word.chars().next_back()) && latin(text[i + word.len()..].chars().next()))
    })
}

/// Not a plain recording. A remix is one when `this` is of the remix too.
fn other_kind(title: &str, this: &str) -> bool {
    let lower = title.to_lowercase();
    let mut kinds = OTHER_KINDS.iter().filter(|w| word_in(&lower, w));
    kinds.any(|w| *w != "remix" || !is_remix(this))
}

pub(crate) fn is_remix(title: &str) -> bool {
    word_in(&title.to_lowercase(), "remix")
}

/// "Again" of "Night -Again-": what sets a version of a song apart.
pub(crate) fn subtitle(title: &str) -> Option<String> {
    let c: Vec<char> = title.chars().collect();
    let dash = |i: usize| c[i] == '-';
    let word = |i: usize| c.get(i).is_some_and(|c| c.is_alphanumeric());
    let from = (0..c.len()).find(|&i| dash(i) && word(i + 1))?;
    let to = (from + 1..c.len()).find(|&i| dash(i))?;
    let inside: String = c[from + 1..to].iter().collect();
    let ends = !c[to - 1].is_whitespace() && !word(to + 1);
    (ends && !is_cover(&inside)).then(|| normalize(&inside))
}

fn same_version(a: &str, b: &str) -> bool {
    is_remix(a) == is_remix(b) && subtitle(a) == subtitle(b)
}

/// Same singer, also when one name carries more ("まふまふ" and "まふまふちゃんねる").
pub(crate) fn same_singer(a: &str, b: &str) -> bool {
    let (a, b) = (normalize(a), normalize(b));
    let long = |s: &str| s.chars().count() >= 2;
    a == b || (long(&a) && b.contains(&a)) || (long(&b) && a.contains(&b))
}

/// Which of `names` the title goes by.
pub(crate) fn name_in<'a>(title: &str, names: &'a [String]) -> Option<&'a String> {
    let own: Vec<String> = song_names(title, "").iter().map(|n| normalize(n)).collect();
    names.iter().find(|n| own.contains(&normalize(n)))
}

/// Covers keep about the length of the song; another song of that name rarely does.
fn similar_length(a: Option<u64>, b: Option<u64>) -> bool {
    within(12, a, b)
}

pub(crate) fn within(percent: u64, a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if a > 0 && b > 0 => a.abs_diff(b) * 100 <= a.max(b) * percent,
        _ => false,
    }
}

/// The name without the ornaments around it, to search for.
pub(crate) fn plain(name: &str) -> String {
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

/// Without the names that are a singer's: "singer - song" is as common as the reverse.
fn songs_only(names: Vec<String>, found: &[Found]) -> Vec<String> {
    let singer = |n: &String| {
        let n = normalize(n);
        let mut by = found
            .iter()
            .filter(|f| f.song)
            .flat_map(|f| &f.track.artists);
        by.any(|a| normalize(a) == n)
    };
    let songs: Vec<String> = names.iter().filter(|n| !singer(n)).cloned().collect();
    if songs.is_empty() {
        names
    } else {
        songs
    }
}

/// What the titles of other covers name most besides the song, mostly who made it.
fn named_most(found: &[Found], names: &[String], this: &Track) -> Option<String> {
    let mut said: Vec<(String, String, usize)> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for t in found.iter().map(|f| &f.track) {
        if t.id == this.id
            || seen.contains(&t.id.as_str())
            || !is_cover(&t.title)
            || !within(6, t.duration_secs, this.duration_secs)
            || name_in(&t.title, names).is_none()
        {
            continue;
        }
        seen.push(&t.id);
        for part in song_names(before_singer(&t.title), &t.artists_display()) {
            let key = normalize(&part);
            if names.iter().any(|n| normalize(n) == key) {
                continue;
            }
            match said.iter_mut().find(|x| x.0 == key) {
                Some(x) => x.2 += 1,
                None => said.push((key, plain(&part), 1)),
            }
        }
    }
    let best = said.into_iter().max_by_key(|x| x.2)?;
    (best.2 >= 2 && !best.1.is_empty()).then_some(best.1)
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
        .filter(|f| !is_cover(&f.track.title) && !other_kind(&f.track.title, &this.title))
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
    let (best, name, named, votes) = fits.iter().max_by_key(|x| {
        let same_kind = same_version(&x.0.track.title, &this.title);
        (x.2, x.3, same_kind, x.0.views)
    })?;
    let singer = best.track.artists_display();
    if !named && *votes < 2.max(others.len() / 7) {
        let sub = subtitle(&this.title);
        let rival = fits
            .iter()
            .filter(|x| !same_singer(&x.0.track.artists_display(), &singer))
            // Of "Night -Again-", songs that are just "Night" are no rivals.
            .filter(|x| sub.is_none() || subtitle(&x.0.track.title) == sub)
            .map(|x| x.0.views)
            .max()
            .unwrap_or(0);
        let secs = |t: &Track| t.duration_secs.unwrap_or(0);
        let close = secs(&best.track).abs_diff(secs(this)) * 100 <= secs(this) * 7;
        let released = fits
            .iter()
            .any(|x| x.0.song && same_singer(&x.0.track.artists_display(), &singer));
        // Clips are all about as long, and a title that names someone else means them.
        let clip = secs(this) < 90;
        let parts = song_names(before_singer(&this.title), &this.artists_display());
        let other = parts.iter().any(|n| {
            let key = normalize(n);
            key != normalize(name)
                && Some(&key) != sub.as_ref()
                && !same_singer(n, &singer)
                && !same_singer(n, &this.artists_display())
        });
        if best.views / 2 <= rival || !close || !released || clip || other {
            return None;
        }
    }
    // The catalogue's recording by the same singer sounds better than the video.
    let song = fits.iter().find(|x| {
        x.0.song
            && x.1 == *name
            && same_version(&x.0.track.title, &best.track.title)
            && same_singer(&x.0.track.artists_display(), &singer)
    });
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
    // With only a cover to go by, a namesake's covers could not be told apart.
    let known = original.is_some() || !is_cover(&this.title);
    let percent = if known { 12 } else { 4 };
    let version = subtitle(&this.title).filter(|_| known);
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
            && !other_kind(&t.title, &this.title)
            && name_in(&t.title, &names).is_some()
            && within(percent, t.duration_secs, secs)
            && (version.is_none() || subtitle(&t.title) == version)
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
    pub(crate) async fn found_songs(&self, query: String) -> Result<Vec<Found>, String> {
        let res = self
            .query()
            .lang(Language::Ja)
            .country(Country::Jp)
            .music_search_tracks(query)
            .await;
        Ok(listed(res.map_err(|e| e.to_string())?.items.items, true))
    }

    pub(crate) async fn found_videos(&self, query: String) -> Result<Vec<Found>, String> {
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
        let both = if names.len() == 1 && !is_cover(&this.title) {
            format!("{first} {singer}")
        } else {
            names.join(" ")
        };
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
        // In "Night -Again-", the first is the song whoever else is called that.
        let names = match subtitle(&this.title) {
            Some(sub) if names.get(1).is_some_and(|n| normalize(n) == sub) => names,
            _ => songs_only(names, &found),
        };
        let mut picked = pick_original(&found, &names, this).map(|(t, n)| (t.clone(), n));
        if picked.is_none() && is_cover(&this.title) {
            // Asked for by its maker, the original comes up more surely.
            if let Some(by) = named_most(&found, &names, this) {
                let query = format!("{} {by}", names[0]);
                let (a, b) =
                    tokio::join!(self.found_songs(query.clone()), self.found_videos(query));
                found.extend(a.into_iter().chain(b).flatten());
                picked = pick_original(&found, &names, this).map(|(t, n)| (t.clone(), n));
            }
        }
        let (original, name) = match picked {
            Some((t, name)) => (Some(t), name),
            None => (None, names[0].clone()),
        };
        let is_original = original
            .as_ref()
            .is_some_and(|o| o.id == this.id || same_singer(&o.artists_display(), &singer));
        let covers = pick_covers(found, &name, this, original.as_ref());
        // Its maker may have uploaded it again in another length, or by another name of theirs.
        let mut song = original.clone().unwrap_or_else(|| this.clone());
        if is_original {
            song.id = this.id.clone();
            song.title = this.title.clone();
            song.duration_secs = this.duration_secs;
            song.artists.extend(this.artists.iter().cloned());
            song.artists.dedup();
        }
        let original = original.filter(|_| !is_original);
        // These are an extra: without them the others are still worth showing.
        let backings = self.backings(&name, &song).await.unwrap_or_default();
        Ok(SameSong {
            covers,
            original,
            is_original,
            backings,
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

    #[test]
    fn a_singer_before_the_song_is_not_the_song() {
        let all = [found("別の曲", "作者A", 200, 1, true)];
        let names = vec!["作者A".to_string(), "夜のしおり".to_string()];
        assert_eq!(songs_only(names, &all), ["夜のしおり"]);
        let only = vec!["作者A".to_string()];
        assert_eq!(songs_only(only, &all), ["作者A"]);
    }

    #[test]
    fn covers_tell_who_made_it() {
        let all = [
            found("夜のしおり / 作者A 歌ってみた", "甲", 200, 1, false),
            found("【歌ってみた】作者A - 夜のしおり", "乙", 201, 1, false),
            found("夜のしおり / 作者B 歌ってみた", "丙", 199, 1, false),
        ];
        let this = found("夜のしおり 歌ってみた", "歌い手", 200, 0, false).track;
        let names = ["夜のしおり".to_string()];
        assert_eq!(named_most(&all, &names, &this).as_deref(), Some("作者A"));
        assert_eq!(named_most(&all[2..], &names, &this), None);
    }

    #[test]
    fn a_cover_of_a_remix_has_the_remix_as_original() {
        let all = [
            found("夜のしおり", "作者A", 200, 900, true),
            found("夜のしおり (Night Remix)", "作者A", 200, 5, true),
        ];
        let got = |title: &str| {
            let this = found(title, "歌い手", 200, 0, false).track;
            let names = ["夜のしおり".to_string()];
            pick_original(&all, &names, &this).map(|(t, _)| t.title.clone())
        };
        let title = "夜のしおり (Night Remix) / 作者A 歌ってみた";
        assert_eq!(got(title).as_deref(), Some("夜のしおり (Night Remix)"));
        assert_eq!(
            got("夜のしおり / 作者A 歌ってみた").as_deref(),
            Some("夜のしおり")
        );
    }

    #[test]
    fn a_version_of_a_song_is_kept_apart() {
        assert_eq!(
            subtitle("夜のしおり -Again- / 甲").as_deref(),
            Some("again")
        );
        assert_eq!(subtitle("夜のしおり - Night"), None);
        assert_eq!(subtitle("夜のしおり -甲 Cover-"), None);
        let all = [
            found("夜のしおり", "作者A", 200, 900, true),
            found("夜のしおり -Again-", "作者A", 208, 5, true),
            found("夜のしおり / 作者A 歌ってみた", "乙", 200, 1, false),
            found("夜のしおり -Again- / 作者A 歌ってみた", "丙", 208, 1, false),
        ];
        let names = ["夜のしおり".to_string(), "Again".to_string()];
        let this = found(
            "夜のしおり -Again- / 作者A 歌ってみた",
            "歌い手",
            208,
            0,
            false,
        )
        .track;
        let (original, name) = pick_original(&all, &names, &this).unwrap();
        assert_eq!(original.title, "夜のしおり -Again-");
        let covers = pick_covers(all.to_vec(), &name, &this, Some(original));
        assert_eq!(covers.len(), 1);
        assert_eq!(covers[0].artists, ["丙"]);
    }

    #[test]
    fn someone_else_in_the_title_is_not_overruled_by_views() {
        let all = [found("夜のしおり", "作者B", 200, 900, true)];
        let got = |title: &str, secs: u64, names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            let this = found(title, "歌い手", secs, 0, false).track;
            pick_original(&all, &names, &this).is_some()
        };
        assert!(got("夜のしおり 歌ってみた", 200, &["夜のしおり"]));
        assert!(!got("夜のしおり 歌ってみた", 60, &["夜のしおり"]));
        let title = "夜のしおり / 作者A 歌ってみた";
        assert!(!got(title, 200, &["夜のしおり", "作者A"]));
        assert!(!got(title, 200, &["夜のしおり"]));
    }
}
