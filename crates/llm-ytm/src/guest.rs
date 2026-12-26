//! YouTube Music browsing without an account: the public home feed, the explore page
//! and the "related" tab of a track, all in Japanese for Japan.

use std::time::Duration;

use serde_json::{json, Value};

use crate::cookies::{parse_shelves_from_browse, BROWSER_USER_AGENT, WEB_REMIX_CLIENT_VERSION};
use crate::YtmClient;

const GUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the public home feed goes on: the token only works with its visitor id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestContinuation {
    pub token: String,
    pub visitor: String,
}

impl YtmClient {
    async fn post_guest(
        &self,
        endpoint: &str,
        body: Value,
        visitor: &str,
    ) -> Result<Value, String> {
        self.post_guest_in(endpoint, body, visitor, ("ja", "JP"))
            .await
    }

    /// [`Self::post_guest`] with the language and country to answer in.
    pub(crate) async fn post_guest_in(
        &self,
        endpoint: &str,
        body: Value,
        visitor: &str,
        lang: (&str, &str),
    ) -> Result<Value, String> {
        self.post_guest_fields(endpoint, body, visitor, lang, None)
            .await
    }

    /// [`Self::post_guest_in`], answered with only the parts that `fields` names.
    pub(crate) async fn post_guest_fields(
        &self,
        endpoint: &str,
        mut body: Value,
        visitor: &str,
        (hl, gl): (&str, &str),
        fields: Option<&'static str>,
    ) -> Result<Value, String> {
        let mut client = json!({
            "clientName": "WEB_REMIX",
            "clientVersion": WEB_REMIX_CLIENT_VERSION,
            "hl": hl,
            "gl": gl
        });
        if !visitor.is_empty() {
            client["visitorData"] = json!(visitor);
        }
        body["context"] = json!({ "client": client });
        let mut req = self
            .http
            .post(format!(
                "https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"
            ))
            .timeout(GUEST_TIMEOUT)
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Origin", "https://music.youtube.com");
        if !visitor.is_empty() {
            req = req.header("X-Goog-Visitor-Id", visitor);
        }
        if let Some(fields) = fields {
            req = req.header("X-Goog-FieldMask", fields);
        }
        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("InnerTube {endpoint} 通信エラー: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("InnerTube {endpoint} HTTP {}", resp.status()));
        }
        resp.json()
            .await
            .map_err(|e| format!("InnerTube {endpoint} JSON エラー: {e}"))
    }

    /// Shelves of the public home feed, or of its next page.
    pub async fn fetch_guest_home(
        &self,
        next: Option<&GuestContinuation>,
    ) -> Result<(Vec<Value>, Option<GuestContinuation>), String> {
        let (body, visitor) = match next {
            Some(c) => (json!({ "continuation": c.token }), c.visitor.as_str()),
            None => (json!({ "browseId": "FEmusic_home" }), ""),
        };
        let v = self.post_guest("browse", body, visitor).await?;
        let visitor = v
            .pointer("/responseContext/visitorData")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(visitor)
            .to_string();
        let (sections, token) = parse_shelves_from_browse(&v);
        Ok((
            sections,
            token.map(|token| GuestContinuation { token, visitor }),
        ))
    }

    /// Shelves of the explore page: new albums, trending songs and new videos.
    pub async fn fetch_guest_explore(&self) -> Result<Vec<Value>, String> {
        let v = self
            .post_guest("browse", json!({ "browseId": "FEmusic_explore" }), "")
            .await?;
        Ok(parse_shelves_from_browse(&v).0)
    }

    /// Shelves of a track's "related" tab: similar songs, playlists and artists.
    pub async fn fetch_related_shelves(&self, video_id: &str) -> Result<Vec<Value>, String> {
        let next = self
            .post_guest(
                "next",
                json!({ "videoId": video_id, "isAudioOnly": true }),
                "",
            )
            .await?;
        let id = find_related_id(&next).ok_or("関連タブが見つかりませんでした")?;
        let v = self
            .post_guest("browse", json!({ "browseId": id }), "")
            .await?;
        Ok(parse_shelves_from_browse(&v).0)
    }
}

fn find_related_id(v: &Value) -> Option<&str> {
    match v {
        Value::Object(map) => map
            .get("browseId")
            .and_then(|b| b.as_str())
            .filter(|s| s.starts_with("MPTR"))
            .or_else(|| map.values().find_map(find_related_id)),
        Value::Array(arr) => arr.iter().find_map(find_related_id),
        _ => None,
    }
}
