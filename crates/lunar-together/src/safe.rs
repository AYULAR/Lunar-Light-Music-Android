//! What comes from others is only taken as far as it can do no harm: nothing is loaded from an
//! address they chose, and no text fills the screen.
use llm_core::Track;

/// The longest queue that is kept.
pub const LONGEST: usize = 3000;

/// `None` for something that is no song of YouTube Music.
pub fn safe_track(t: Track) -> Option<Track> {
    fn id(s: &str) -> bool {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }
    fn text(s: String) -> String {
        s.chars().filter(|c| !c.is_control()).take(300).collect()
    }
    id(&t.id).then(|| Track {
        title: text(t.title),
        artists: t.artists.into_iter().take(20).map(text).collect(),
        artist_id: t.artist_id.filter(|s| id(s)),
        album: t.album.map(text),
        album_id: t.album_id.filter(|s| id(s)),
        thumbnail_url: t.thumbnail_url.filter(|u| safe_picture(u)),
        ..t
    })
}

/// Pictures come only from where YouTube Music keeps them.
fn safe_picture(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    url.len() < 2000
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && [".googleusercontent.com", ".ggpht.com", ".ytimg.com"]
            .iter()
            .any(|h| host.ends_with(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_places_are_asked_for_pictures() {
        for ok in [
            "https://lh3.googleusercontent.com/abc=w120-h120",
            "https://i.ytimg.com/vi/x/hqdefault.jpg?a=b",
        ] {
            assert!(safe_picture(ok), "{ok}");
        }
        for bad in [
            "http://i.ytimg.com/a",
            "https://evil.example/i.ytimg.com",
            "https://i.ytimg.com.evil.example/",
            "https://i.ytimg.com@evil.example/",
            "https://evil.example\\.ytimg.com/",
            "https://evilytimg.com/",
            "https://i.ytimg.com:8080/",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!safe_picture(bad), "{bad}");
        }
    }

    #[test]
    fn a_song_is_cut_to_size() {
        let t = Track {
            id: "abc-_123".into(),
            title: "a\n".repeat(900),
            artists: vec!["x".into(); 50],
            artist_id: Some("../x".into()),
            album: None,
            album_id: Some("MPRE1".into()),
            duration_secs: Some(1),
            thumbnail_url: Some("http://localhost/".into()),
        };
        let s = safe_track(t.clone()).unwrap();
        assert_eq!((s.title.len(), s.artists.len()), (300, 20));
        assert_eq!(
            (s.artist_id, s.album_id.as_deref(), s.thumbnail_url),
            (None, Some("MPRE1"), None)
        );
        for id in ["", "../../x", "a b", "あ"] {
            assert!(safe_track(Track {
                id: id.into(),
                ..t.clone()
            })
            .is_none());
        }
    }
}
