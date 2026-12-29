//! Whether YouTube Music says of a song that it was made with AI. Only the mobile app's
//! player is told, one song at a time; lists and searches do not say it.

use std::time::Duration;

use serde_json::{json, Value};

use crate::YtmClient;

const TIMEOUT: Duration = Duration::from_secs(8);
/// Versions before 9.40 are not told.
const VERSION: &str = "9.48.51";
/// The whole answer would be 3 MB; these parts of it are at most a few hundred bytes.
const FIELDS: &str = "playerOverlays.playerOverlayRenderer.subtitleBadges.musicInlineBadgeRenderer(icon,label.accessibility)";

impl YtmClient {
    /// An error means that it is not known. Asked without the account.
    pub async fn is_ai_song(&self, id: &str) -> Result<bool, String> {
        let body = json!({
            "videoId": id,
            "context": { "client": {
                "clientName": "ANDROID_MUSIC",
                "clientVersion": VERSION,
                "androidSdkVersion": 34,
                "osName": "Android",
                "osVersion": "14",
                "hl": "en",
                "gl": "JP",
            }},
        });
        let answer = self
            .http
            .post("https://music.youtube.com/youtubei/v1/next?prettyPrint=false")
            .timeout(TIMEOUT)
            .header(
                "User-Agent",
                format!("com.google.android.apps.youtube.music/{VERSION} (Linux; U; Android 14) gzip"),
            )
            .header("X-Goog-FieldMask", FIELDS)
            .json(&body)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?;
        says_ai(&answer.json().await.map_err(|e| e.to_string())?).ok_or_else(|| "no player".into())
    }
}

/// `None` when the answer has no player that could say it.
fn says_ai(v: &Value) -> Option<bool> {
    let player = v.pointer("/playerOverlays/playerOverlayRenderer")?;
    let badges = player["subtitleBadges"].as_array();
    Some(badges.into_iter().flatten().any(|b| {
        // The mark for explicit songs stands in the same place, without these words.
        b.pointer("/musicInlineBadgeRenderer/label/accessibility/accessibilityData/label")
            .and_then(Value::as_str)
            .is_some_and(|l| l == "AI" || l.starts_with("AI:"))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(badge: Value) -> Value {
        json!({ "playerOverlays": { "playerOverlayRenderer": { "subtitleBadges": [
            { "musicInlineBadgeRenderer": badge }
        ] } } })
    }

    #[test]
    fn only_the_mark_for_ai_counts() {
        let label =
            |l: &str| json!({ "label": { "accessibility": { "accessibilityData": { "label": l } } } });
        assert_eq!(says_ai(&with(label("AI: Content was made with AI"))), Some(true));
        assert_eq!(says_ai(&with(label("Aired live"))), Some(false));
        let explicit = json!({ "icon": { "iconType": "MUSIC_EXPLICIT_BADGE" } });
        assert_eq!(says_ai(&with(explicit)), Some(false));
        let none = json!({ "playerOverlays": { "playerOverlayRenderer": {} } });
        assert_eq!(says_ai(&none), Some(false));
        assert_eq!(says_ai(&json!({})), None);
    }

    /// The real thing: `cargo test -p llm-ytm -- --ignored --nocapture ai_songs`.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn ai_songs_are_told_from_others() {
        let ytm = YtmClient::new().unwrap();
        for (id, ai) in [
            ("eQJ9IWoclhk", true),
            ("izrUfSWD4lA", true),
            ("VJDbgtc692k", false),
            ("AFSlEd6Sp9o", false),
            ("H4RELGc9su8", false),
        ] {
            assert_eq!(ytm.is_ai_song(id).await, Ok(ai), "{id}");
        }
    }
}
