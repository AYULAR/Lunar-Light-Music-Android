//! Finds versions of a song without its singing, to sing over or to listen to.

use llm_core::Track;

use crate::covers::{is_remix, name_in, plain, same_singer, subtitle, within, word_in, Found};
use crate::song_name::{normalize, song_names};
use crate::YtmClient;

/// Words of a title that say the singing is left out.
const BACKING: &[&str] = &[
    "カラオケ",
    "からおけ",
    "ニコカラ",
    "karaoke",
    "videoke",
    "off vocal",
    "offvocal",
    "off-vocal",
    "オフボーカル",
    "オフヴォーカル",
    "ボーカルなし",
    "ボーカルレス",
    "vocal off",
    "instrumental",
    "inst",
    "インスト",
    "インストゥルメンタル",
    "オケ音源",
    "伴奏",
];
/// And those that say it is something else after all.
const NOT_BACKING: &[&str] = &[
    "on vocal",
    "onvocal",
    "on-vocal",
    "オンボーカル",
    "ボーカル有",
    "ボーカルあり",
    "歌ってみた",
    "うたってみた",
    "歌いました",
    "歌います",
    "covered",
    "cover",
    "カバー",
    "採点",
    "100点",
    "弾いてみた",
    "叩いてみた",
    "踊ってみた",
    "演奏してみた",
    "piano",
    "ピアノ",
    "guitar",
    "ギター",
    "アコギ",
    "drum",
    "ドラム",
    "bass",
    "ベース",
    "オルゴール",
    "music box",
    "8bit",
    "8-bit",
    "live",
    "ライブ",
    "acoustic",
    "アコースティック",
    "slowed",
    "sped up",
    "nightcore",
    "reaction",
    "作業用",
    "1時間",
    "メドレー",
    "medley",
    "short",
    "shorts",
    "tv size",
    "女性キー",
    "男性キー",
    "キー変更",
    "キー上げ",
    "キー下げ",
    "半音",
    "オク下",
    // Someone who sings, at a karaoke box or on a stream.
    "カラオケに行",
    "カラオケ行",
    "カラオケで",
    "カラオケ大会",
    "karaoke:",
    "bitcrushed",
    "modified",
];
const GUIDE: &[&str] = &["ガイド", "guide", "wg"];
const NO_GUIDE: &[&str] = &[
    "ガイドなし",
    "ガイド無し",
    "ガイドメロディなし",
    "ガイドメロディ無し",
    "ガイドメロディー無し",
    "ガイドメロディーなし",
    "no guide",
    "without guide",
];
const MAX_BACKINGS: usize = 8;

fn says(title: &str, words: &[&str]) -> bool {
    let lower = title.to_lowercase();
    words.iter().any(|w| word_in(&lower, w))
}

/// "Key+2", "キー-3", "+2Key": sung higher or lower than the song.
fn other_key(title: &str) -> bool {
    let c: Vec<char> = title
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let sign = |i: Option<&char>| i.is_some_and(|c| "+-＋－−±♯♭#".contains(*c));
    let digit = |i: Option<&char>| i.is_some_and(|c| c.is_numeric());
    // "off vocal +1", with no word for what is changed.
    let alone = title
        .split(|c: char| c.is_whitespace() || "【】[]()（）「」『』/／".contains(c))
        .any(|w| {
            let w: Vec<char> = w.chars().collect();
            w.len() == 2 && sign(w.first()) && digit(w.last())
        });
    if alone {
        return true;
    }
    ["key", "キー"].iter().any(|word| {
        let w: Vec<char> = word.chars().collect();
        c.windows(w.len()).enumerate().any(|(i, x)| {
            let after = i + w.len();
            x == w.as_slice()
                && ((sign(c.get(after)) && digit(c.get(after + 1)))
                    || (i >= 2 && digit(c.get(i - 1)) && sign(c.get(i - 2))))
        })
    })
}

/// The title without the words that say it is a backing track.
fn bare(title: &str) -> String {
    let mut words: Vec<&&str> = BACKING.iter().chain(GUIDE).chain(NO_GUIDE).collect();
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    let mut out = title.to_string();
    for word in words {
        // ASCII lowercasing keeps every byte position.
        while let Some(at) = out.to_ascii_lowercase().find(*word) {
            out.replace_range(at..at + word.len(), " / ");
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct Backing {
    pub track: Track,
    /// From who made the song.
    pub official: bool,
    /// Whether the melody is played along, where the title says so.
    pub guide: Option<bool>,
    /// Its title says whose song it is, so that no namesake is meant.
    pub named: bool,
}

/// Backing tracks of `song`, which goes by `name`, the surest first.
pub(crate) fn pick_backings(found: Vec<Found>, name: &str, song: &Track) -> Vec<Backing> {
    let names = [name.to_string()];
    let makers: Vec<String> = song
        .artists
        .iter()
        .flat_map(|a| a.split(['/', '／', '(', '（', '【']))
        .map(normalize)
        .filter(|a| a.chars().count() >= 2 && *a != normalize(name))
        .collect();
    let mut out: Vec<Backing> = Vec::new();
    for f in found {
        let t = f.track;
        if t.id == song.id
            || !says(&t.title, BACKING)
            || says(&t.title, NOT_BACKING)
            || other_key(&t.title)
            || is_remix(&t.title) != is_remix(&song.title)
        {
            continue;
        }
        let title = bare(&t.title);
        if name_in(&title, &names).is_none() {
            continue;
        }
        // "Who-Song-Instrumental": there the song is no subtitle.
        let sub = subtitle(&title).filter(|s| *s != normalize(name));
        if sub != subtitle(&song.title) {
            continue;
        }
        let by = t.artists_display();
        let official = same_singer(&by, &song.artists_display())
            || t.artists.iter().any(|a| makers.contains(&normalize(a)));
        let whole = normalize(&t.title);
        let parts: Vec<String> = song_names(&title, &by)
            .iter()
            .map(|n| normalize(n))
            .filter(|n| *n != normalize(name))
            .collect();
        let short =
            |p: &String| p.chars().count() >= 3 && makers.iter().any(|m| m.contains(p.as_str()));
        // A short Latin name is a part of many words.
        let lower = t.title.to_lowercase();
        let names_maker = |m: &String| {
            if m.len() <= 4 && m.is_ascii() {
                word_in(&lower, m)
            } else {
                whole.contains(m.as_str())
            }
        };
        let named = official || makers.iter().any(names_maker) || parts.iter().any(short);
        // Someone else's name there means someone else's song.
        let other = !parts.is_empty();
        let near = within(
            if named { 8 } else { 3 },
            t.duration_secs,
            song.duration_secs,
        );
        if !near || (!named && (other || f.song)) || out.iter().any(|o| o.track.id == t.id) {
            continue;
        }
        let guide = if says(&t.title, NO_GUIDE) {
            Some(false)
        } else {
            says(&t.title, GUIDE).then_some(true)
        };
        out.push(Backing {
            track: t,
            official,
            guide,
            named,
        });
    }
    let off = |t: &Track| {
        let secs = |t: &Track| t.duration_secs.unwrap_or(0);
        secs(t).abs_diff(secs(song))
    };
    out.sort_by_key(|b| (!b.official, !b.named, b.guide == Some(true), off(&b.track)));
    let mut by: Vec<(String, Option<bool>)> = Vec::new();
    out.retain(|b| {
        let key = (normalize(&b.track.artists_display()), b.guide);
        let new = !by.contains(&key);
        by.push(key);
        new
    });
    out.truncate(MAX_BACKINGS);
    out
}

impl YtmClient {
    /// Looks for `song`, the original where it is known, without its singing.
    pub(crate) async fn backings(&self, name: &str, song: &Track) -> Result<Vec<Backing>, String> {
        let name = plain(name);
        let by = song.artists.first().cloned().unwrap_or_default();
        let (a, b, c, d, e, f, g) = tokio::join!(
            self.found_videos(format!("{name} {by} カラオケ")),
            self.found_videos(format!("{name} {by} off vocal")),
            self.found_videos(format!("{name} カラオケ off vocal")),
            self.found_songs(format!("{name} {by} instrumental")),
            self.found_songs(format!("{name} カラオケ")),
            self.found_videos(format!("{name} {by} ニコカラ")),
            self.found_videos(format!("{name} {by} instrumental")),
        );
        let mut found = Vec::new();
        let mut error = None;
        for part in [a, b, c, d, e, f, g] {
            match part {
                Ok(p) => found.extend(p),
                Err(e) => error = Some(e),
            }
        }
        match error {
            Some(e) if found.is_empty() => Err(e),
            _ => Ok(pick_backings(found, &name, song)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(title: &str, by: &str, secs: u64, song: bool) -> Found {
        let track = Track {
            id: format!("{title}{by}"),
            title: title.into(),
            artists: vec![by.into()],
            artist_id: None,
            album: None,
            album_id: None,
            duration_secs: Some(secs),
            thumbnail_url: None,
        };
        Found {
            track,
            views: 0,
            song,
        }
    }

    #[test]
    fn only_backings_of_this_song_are_kept() {
        let song = found("夜のしおり", "作者A / Kai", 200, true).track;
        let all = vec![
            found(
                "【ガイドあり】夜のしおり / 作者A【カラオケ】",
                "店1",
                206,
                false,
            ),
            found(
                "【ガイドなし】夜のしおり / 作者A【カラオケ】",
                "店1",
                206,
                false,
            ),
            found("【ニコカラ】夜のしおり【off vocal】", "店2", 201, false),
            found("夜のしおり (Instrumental)", "作者A", 200, true),
            found("作者A-夜のしおり-Instrumental-", "店3", 202, false),
            // Not of this song, or not without singing.
            found("夜のしおり / 作者B【カラオケ】", "店1", 200, false),
            found("夜のしおり カラオケ", "店4", 230, false),
            found("【ニコカラ】夜のしおり【off vocal +1】", "店5", 200, false),
            found("夜のしおり / 作者A Cover Ver. カラオケ", "店6", 200, false),
            found("夜のしおり / 作者A【カラオケ】Key+2", "店1", 200, false),
            found(
                "【ニコカラ】夜のしおり / 作者A【on vocal】",
                "店2",
                200,
                false,
            ),
            found("夜のしおり 作者A カラオケで歌ってみた", "甲", 200, false),
            found(
                "夜のしおり-作者A 3人でカラオケに行きました",
                "乙",
                200,
                false,
            ),
            found("Someone Karaoke: 夜のしおり - 作者A", "丙", 200, false),
            found("夜のしおり / 作者A", "丁", 200, false),
            found("夜のしおり - 甲乙丙 | sekai instrumental", "丁", 200, false),
        ];
        let got = pick_backings(all, "夜のしおり", &song);
        let by: Vec<_> = got
            .iter()
            .map(|b| (b.track.artists_display(), b.guide))
            .collect();
        let want = [
            ("作者A", None),
            ("店3", None),
            ("店1", Some(false)),
            ("店1", Some(true)),
            ("店2", None),
        ];
        assert_eq!(by, want.map(|(n, g)| (n.to_string(), g)));
        assert!(got[0].official && !got[1].official);
    }
}
