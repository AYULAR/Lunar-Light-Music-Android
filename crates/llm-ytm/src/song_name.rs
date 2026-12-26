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
    "mv",
];
const COVER: &[&str] = &["歌", "うたってみた", "弾き語り", "カバー", "cover"];
/// What follows these, up to the next separator, is a singer.
const FEAT: &[&str] = &["feat.", "feat", "ft."];
const QUOTES: &[(char, char)] = &[('「', '」'), ('『', '』')];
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

/// The names the song may go by, the likeliest first.
pub(crate) fn song_names(title: &str, artist: &str) -> Vec<String> {
    let mut rest = title.to_string();
    take_enclosed(&mut rest, BRACKETS);
    let mut pieces = take_enclosed(&mut rest, QUOTES);

    for sep in ["／", "|", "｜", "＿", "_", "--", " - ", " – ", " — ", "\n"] {
        rest = rest.replace(sep, "/");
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
            .to_string();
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
