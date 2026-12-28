//! Finds the song's own name in a video title such as
//! "【歌ってみた】プロポーズ / なとり Covered by someone".

/// Words that only say what kind of video it is. Longer ones come first.
const NOISE: &[&str] = &[
    "歌わせていただきました",
    "歌ってみました",
    "歌ってみた",
    "うたってみた",
    "歌いました",
    "弾き語り",
    "カバー",
    "official music video",
    "music video",
    "official video",
    "official",
    "covered by",
    "covered",
    "cover by",
    "cover",
    "オリジナルmv",
    "オリジナルpv",
    "オリジナル曲",
    "フルバージョン",
    "フルver",
    "full ver",
    "mv",
    "pv",
];
const COVER: &[&str] = &["歌", "うたってみた", "弾き語り", "カバー", "cover"];
/// What follows these, up to the next separator, is a singer.
const FEAT: &[&str] = &["feat.", "feat", "ft."];
const QUOTES: &[(char, char)] = &[('「', '」'), ('『', '』'), ('｢', '｣')];
const BRACKETS: &[(char, char)] = &[
    ('【', '】'),
    ('[', ']'),
    ('［', '］'),
    ('(', ')'),
    ('（', '）'),
    ('《', '》'),
    ('〈', '〉'),
];
const MAX_NAMES: usize = 3;

/// Lowercase letters and digits only, so spacing and punctuation don't matter.
pub(crate) fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Where `word` stands in `text` (already lowercase), not inside a longer Latin word.
fn find_word(text: &str, word: &str) -> Option<usize> {
    let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    text.match_indices(word).map(|(i, _)| i).find(|&i| {
        let end = i + word.len();
        !(latin(word.chars().next()) && latin(text[..i].chars().next_back()))
            && !(latin(word.chars().next_back()) && latin(text[end..].chars().next()))
    })
}

pub(crate) fn is_cover(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    NOISE
        .iter()
        .filter(|w| COVER.iter().any(|c| w.starts_with(c)))
        .any(|w| find_word(&lower, w).is_some())
}

/// Takes out every `open…close` part and returns what was inside.
fn take_enclosed(text: &mut String, pairs: &[(char, char)]) -> Vec<String> {
    let mut inside = Vec::new();
    for &(open, close) in pairs {
        while let Some(start) = text.find(open) {
            let after = start + open.len_utf8();
            let Some(len) = text[after..].find(close) else {
                break;
            };
            inside.push(text[after..after + len].to_string());
            text.replace_range(start..after + len + close.len_utf8(), "/");
        }
    }
    inside
}

/// Stands for a slash that belongs to a name.
const KEPT_SLASH: char = '\u{1}';

/// Keeps the slashes of names such as "D/N/A": single letters on both sides.
fn keep_slashes(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let letter = |i: Option<usize>| {
        i.and_then(|i| c.get(i))
            .is_some_and(char::is_ascii_alphanumeric)
    };
    let alone = |i: usize, beyond: Option<usize>| letter(Some(i)) && !letter(beyond);
    (0..c.len())
        .map(|i| {
            let inside = c[i] == '/' && i > 0;
            if inside && alone(i - 1, i.checked_sub(2)) && alone(i + 1, Some(i + 2)) {
                KEPT_SLASH
            } else {
                c[i]
            }
        })
        .collect()
}

/// Takes out hashtags, except one that the title opens with: that can be the name.
fn drop_hashtags(text: &str) -> String {
    let words = text.split(' ').enumerate();
    let kept: Vec<&str> = words
        .filter(|(i, w)| *i == 0 || !w.starts_with(['#', '＃']))
        .map(|(_, w)| w)
        .collect();
    kept.join(" ")
}

/// Splits "夜想-Nocturne-" but not "J-POP": a hyphen next to a letter that is not Latin.
fn split_at_hyphens(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let other = |i: Option<usize>| {
        i.and_then(|i| c.get(i))
            .is_some_and(|c| c.is_alphabetic() && !c.is_ascii())
    };
    (0..c.len())
        .map(|i| match c[i] {
            '-' if other(i.checked_sub(1)) || other(Some(i + 1)) => '/',
            c => c,
        })
        .collect()
}

fn split_at_marks(text: &str) -> String {
    let mut text = split_at_hyphens(text);
    for sep in [
        "／", "|", "｜", "＿", "_", "--", " -", "- ", " – ", " — ", "\n", "✦", "◆", "◇", " ★ ",
        " ☆ ", " ♪ ",
    ] {
        text = text.replace(sep, "/");
    }
    text
}

/// The names the song may go by, the likeliest first.
pub(crate) fn song_names(title: &str, artist: &str) -> Vec<String> {
    let mut rest = drop_hashtags(&keep_slashes(title));
    take_enclosed(&mut rest, BRACKETS);
    let mut pieces: Vec<String> = take_enclosed(&mut rest, QUOTES)
        .iter()
        .flat_map(|q| {
            split_at_marks(q)
                .split('/')
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .collect();
    rest = split_at_marks(&rest);
    // "…を歌ってみた": the particle is not part of the name.
    for verb in ["歌", "うた"] {
        rest = rest.replace(&format!("を{verb}"), &format!("/{verb}"));
    }
    for word in NOISE {
        // ASCII lowercasing keeps every byte position.
        while let Some(i) = find_word(&rest.to_ascii_lowercase(), word) {
            rest.replace_range(i..i + word.len(), "/");
        }
    }
    for piece in rest.split('/') {
        let lower = piece.to_ascii_lowercase();
        let end = FEAT.iter().filter_map(|w| find_word(&lower, w)).min();
        pieces.push(piece[..end.unwrap_or(piece.len())].to_string());
    }

    let artist = normalize(artist);
    let mut seen: Vec<String> = Vec::new();
    let mut names = Vec::new();
    for piece in pieces {
        let name = piece
            .trim_matches(|c: char| c.is_whitespace() || "*＊-:：・~～".contains(c))
            .replace(KEPT_SLASH, "/");
        let key = normalize(&name);
        if key.is_empty() || artist.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        names.push(name);
    }
    names.truncate(MAX_NAMES);
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_in_cover_titles() {
        for (title, artist, want) in [
            ("SUN 歌ってみた＿sanoma", "sanoma", "SUN"),
            (
                "気まぐれロマンティック Cover/藪坂",
                "藪坂-Yabusaka",
                "気まぐれロマンティック",
            ),
            ("プロポーズ/ なとり cover 9Lana", "9Lana", "プロポーズ"),
            ("【cover】プロポーズ/咲鐘 星架", "咲鐘 星架", "プロポーズ"),
            (
                "【オリジナルMV】モニタリング 歌ってみた --- Aokiro!",
                "Aokiro!",
                "モニタリング",
            ),
            ("カグヤ / Cover* ななひら", "ななひら", "カグヤ"),
            (
                "私は、わたしの事が好き。 Covered by 名取さな",
                "さなちゃんねる",
                "私は、わたしの事が好き。",
            ),
            ("歌ってみた『ナンセンス文学』", "x", "ナンセンス文学"),
            ("だめだね（feat. 花隈千冬）", "monet", "だめだね"),
            ("バカ通信 feat. 知声", "isonosuke", "バカ通信"),
            ("【Rap ver.】D/N/A / 初兎【歌ってみた】", "初兎", "D/N/A"),
            (
                "ラビットホール -ユノ Cover- - Rabbit Hole -Yuno Cover-",
                "x",
                "ラビットホール",
            ),
            ("『晩餐歌 - tuki.』男性キーで歌ってみた", "x", "晩餐歌"),
            (
                "旧支配者のキャロル ✦ The Carol of the Old Ones",
                "x",
                "旧支配者のキャロル",
            ),
            ("ホロウ / 重音テトSV #ボカロ #オリジナル曲", "x", "ホロウ"),
            (
                "[歌ってみた]低音ボイス女が｢lemon｣を歌ってみた",
                "x",
                "lemon",
            ),
            ("レモンを歌ってみた", "x", "レモン"),
            ("夜想-Nocturne-", "x", "夜想"),
            ("J-POPの歌", "x", "J-POPの歌"),
            ("#あの色 / だれか", "だれか", "#あの色"),
            (
                "マジLOVE1000％　オリジナルPV【歌ってみた】",
                "x",
                "マジLOVE1000％",
            ),
            (
                "初音ミクオリジナル曲 「初音ミクの暴走（LONG VERSION）」",
                "x",
                "初音ミクの暴走",
            ),
        ] {
            assert_eq!(song_names(title, artist)[0], want, "{title}");
        }
        assert!(is_cover("カグヤ / Cover* ななひら"));
        assert!(is_cover("SUN 歌ってみた"));
        assert!(!is_cover("Discovery"));
        assert!(!is_cover("歌姫"));
        assert_eq!(song_names("Recover", "x"), ["Recover"]);
        assert!(song_names("", "").is_empty());
        assert!(song_names("【MV】", "x").is_empty());
    }
}
