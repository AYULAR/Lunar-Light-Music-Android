use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use llm_core::{LibraryData, PlaylistSummary, Track};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::runtime::Handle;

const YTM_ORIGIN: &str = "https://music.youtube.com";
/// A phone opens pages minutes apart, and a new connection costs about 0.1 s.
#[cfg(target_os = "android")]
const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(230);
#[cfg(not(target_os = "android"))]
const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// How many pages of 100 tracks are fetched after a playlist's first one. YouTube Music
/// lets a playlist hold 5000 tracks.
pub(crate) const PLAYLIST_PAGES: usize = 50;

/// The parts of a playlist page that are read here, about a third of the whole answer.
const PLAYLIST_FIELDS: &str = "header,\
contents.singleColumnBrowseResultsRenderer,\
contents.twoColumnBrowseResultsRenderer.tabs,\
contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer.continuations,\
contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer.contents.musicPlaylistShelfRenderer.continuations,\
contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer.contents.musicPlaylistShelfRenderer.contents.continuationItemRenderer,\
contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer.contents.musicPlaylistShelfRenderer.contents.musicResponsiveListItemRenderer(thumbnail,flexColumns,fixedColumns,playlistItemData)";

/// The same for the later tracks of a playlist.
const PLAYLIST_REST_FIELDS: &str = "\
continuationContents.musicPlaylistShelfContinuation.continuations,\
continuationContents.musicPlaylistShelfContinuation.contents.musicResponsiveListItemRenderer(thumbnail,flexColumns,fixedColumns,playlistItemData),\
onResponseReceivedActions.appendContinuationItemsAction.continuationItems.continuationItemRenderer,\
onResponseReceivedActions.appendContinuationItemsAction.continuationItems.musicResponsiveListItemRenderer(thumbnail,flexColumns,fixedColumns,playlistItemData)";

pub(crate) const WEB_REMIX_CLIENT_VERSION: &str = "1.20260101.01.00";
pub(crate) const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const TRACKED_AUTH_KEYS: &[&str] = &[
    "SAPISID",
    "__Secure-1PAPISID",
    "__Secure-3PAPISID",
    "SID",
    "HSID",
    "SSID",
    "APISID",
    "__Secure-1PSID",
    "__Secure-3PSID",
    "__Secure-1PSIDTS",
    "__Secure-3PSIDTS",
    "LOGIN_INFO",
];

/// Managed cookie file path (`~/.config/lunar-light-music/cookies.txt`).
pub fn default_cookie_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lunar-light-music")
        .join("cookies.txt")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetscapeCookie {
    pub domain: String,
    pub http_only: bool,
    pub path: String,
    pub secure: bool,
    pub expires: u64,
    pub name: String,
    pub value: String,
}

/// Masked cookie diagnostics (never contains actual cookie values).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CookieDiagnostic {
    pub total_youtube_cookies: usize,
    pub http_only_count: usize,
    pub present_keys: Vec<String>,
    pub missing_keys: Vec<String>,
    pub has_sapisid: bool,
    pub has_secure_psid: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub signed_in: bool,
    pub account_name: Option<String>,
    pub channel_handle: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CookieJar {
    pub cookies: Vec<NetscapeCookie>,
}

fn domain_priority(domain: &str) -> u8 {
    let d = domain.trim().to_ascii_lowercase();
    if d == "music.youtube.com" {
        3
    } else if d == "www.youtube.com" {
        2
    } else if d == "youtube.com" || d == ".youtube.com" {
        1
    } else {
        0
    }
}

impl CookieJar {
    pub fn parse_netscape(content: &str) -> Self {
        let mut cookies = Vec::new();
        for raw_line in content.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (http_only, line) = if trimmed
                .get(..10)
                .is_some_and(|p| p.eq_ignore_ascii_case("#HttpOnly_"))
            {
                (true, &trimmed[10..])
            } else if trimmed.starts_with('#') {
                continue;
            } else {
                (false, trimmed)
            };

            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 7 {
                continue;
            }
            let domain = cols[0].trim().to_string();
            let path = cols[2].trim().to_string();
            let secure = cols[3].trim().eq_ignore_ascii_case("TRUE");
            let expires = cols[4].trim().parse::<u64>().unwrap_or(0);
            let name = cols[5].trim().to_string();
            let value = cols[6].trim().to_string();
            if !domain.is_empty() && !name.is_empty() {
                cookies.push(NetscapeCookie {
                    domain,
                    http_only,
                    path,
                    secure,
                    expires,
                    name,
                    value,
                });
            }
        }
        Self { cookies }
    }

    /// Parses a raw `Cookie:` header string (`name=val; name2=val2`) into `.youtube.com` cookies.
    pub fn parse_header(raw: &str) -> Self {
        let trimmed = raw.trim();
        let body = trimmed
            .strip_prefix("Cookie:")
            .or_else(|| trimmed.strip_prefix("cookie:"))
            .unwrap_or(trimmed);
        let mut cookies = Vec::new();
        for part in body.split(';') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            let Some((name, val)) = p.split_once('=') else {
                continue;
            };
            let name = name.trim();
            let value = val.trim();
            if name.is_empty() {
                continue;
            }
            let secure = name.starts_with("__Secure-") || name.starts_with("__Host-");
            cookies.push(NetscapeCookie {
                domain: ".youtube.com".to_string(),
                http_only: false,
                path: "/".to_string(),
                secure,
                expires: 0,
                name: name.to_string(),
                value: value.to_string(),
            });
        }
        Self { cookies }
    }

    /// Serializes cookies back to Netscape `cookies.txt` format (preserving `#HttpOnly_`).
    pub fn to_netscape(&self) -> String {
        let mut out = String::from("# Netscape HTTP Cookie File\n");
        for c in &self.cookies {
            let prefix = if c.http_only { "#HttpOnly_" } else { "" };
            let include_subdomains = if c.domain.starts_with('.') {
                "TRUE"
            } else {
                "FALSE"
            };
            let secure = if c.secure { "TRUE" } else { "FALSE" };
            out.push_str(&format!(
                "{}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                prefix, c.domain, include_subdomains, c.path, secure, c.expires, c.name, c.value
            ));
        }
        out
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let content =
            fs::read_to_string(path).map_err(|e| format!("Cookie ファイル読込エラー: {}", e))?;
        Ok(Self::parse_netscape(&content))
    }

    pub fn youtube_cookies(&self) -> Vec<&NetscapeCookie> {
        self.cookies
            .iter()
            .filter(|c| {
                let d = c.domain.trim_start_matches('.').to_ascii_lowercase();
                d == "youtube.com" || d.ends_with(".youtube.com")
            })
            .collect()
    }

    fn youtube_cookie_map(&self) -> HashMap<&str, (&NetscapeCookie, u8)> {
        let mut map: HashMap<&str, (&NetscapeCookie, u8)> = HashMap::new();
        for c in self.youtube_cookies() {
            if c.value.is_empty() {
                continue;
            }
            let prio = domain_priority(&c.domain);
            match map.get(c.name.as_str()) {
                Some((_, existing_prio)) if *existing_prio > prio => {}
                _ => {
                    map.insert(c.name.as_str(), (c, prio));
                }
            }
        }
        map
    }

    pub fn get_cookie_value(&self, name: &str) -> Option<&str> {
        self.youtube_cookie_map()
            .get(name)
            .map(|(c, _)| c.value.as_str())
    }

    pub fn sapisid(&self) -> Option<&str> {
        for name in ["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID"] {
            if let Some(val) = self.get_cookie_value(name) {
                return Some(val);
            }
        }
        None
    }

    pub fn is_authenticated(&self) -> bool {
        self.sapisid().is_some()
    }

    pub fn diagnostic(&self) -> CookieDiagnostic {
        let yt = self.youtube_cookies();
        let http_only_count = yt.iter().filter(|c| c.http_only).count();
        let map = self.youtube_cookie_map();
        let mut present_keys = Vec::new();
        let mut missing_keys = Vec::new();
        for &key in TRACKED_AUTH_KEYS {
            if map.contains_key(key) {
                present_keys.push(key.to_string());
            } else {
                missing_keys.push(key.to_string());
            }
        }
        let has_sapisid = map.contains_key("SAPISID")
            || map.contains_key("__Secure-1PAPISID")
            || map.contains_key("__Secure-3PAPISID");
        let has_secure_psid =
            map.contains_key("__Secure-1PSID") || map.contains_key("__Secure-3PSID");

        CookieDiagnostic {
            total_youtube_cookies: yt.len(),
            http_only_count,
            present_keys,
            missing_keys,
            has_sapisid,
            has_secure_psid,
        }
    }

    pub fn cookie_header(&self) -> String {
        let map = self.youtube_cookie_map();
        let mut pairs: Vec<(&str, &str)> = map
            .into_iter()
            .map(|(k, (c, _))| (k, c.value.as_str()))
            .collect();
        pairs.sort_by(|a, b| a.0.cmp(b.0));
        pairs
            .into_iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// Computes `SAPISIDHASH <timestamp>_<sha1(ts + " " + sapisid + " " + origin)>`.
pub fn compute_sapisidhash(sapisid: &str, origin: &str, timestamp_secs: u64) -> String {
    compute_prefixed_sapisidhash("SAPISIDHASH", sapisid, origin, timestamp_secs)
}

fn compute_prefixed_sapisidhash(
    scheme: &str,
    sapisid: &str,
    origin: &str,
    timestamp_secs: u64,
) -> String {
    let mut hasher = Sha1::new();
    let input = format!("{} {} {}", timestamp_secs, sapisid, origin);
    hasher.update(input.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    format!("{} {}_{}", scheme, timestamp_secs, hex)
}

fn set_private_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

/// Imports browser cookies via Python `yt_dlp.cookies.extract_cookies_from_browser`
/// (writes Netscape `cookies.txt` with `#HttpOnly_` preserved, never logging cookie values).
pub fn import_cookies_from_browser(browser: &str, dest: &Path) -> Result<CookieJar, String> {
    let browser = browser.trim().to_ascii_lowercase();
    if browser.is_empty() {
        return Err("ブラウザを選択してください".to_string());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("設定ディレクトリ作成エラー: {}", e))?;
    }
    // Preferred: the bundled yt-dlp binary exports browser cookies natively.
    // This needs no Python runtime, which matters on Windows where `python3`
    // usually does not exist. Fall back to the Python helper only when the
    // binary is not bundled (plain dev builds).
    match import_cookies_with_ytdlp(&browser, dest) {
        Ok(jar) => Ok(jar),
        Err(e) if e == PY_FALLBACK => import_cookies_with_python(&browser, dest),
        Err(e) => Err(e),
    }
}

/// Sentinel telling `import_cookies_from_browser` to try the Python helper.
const PY_FALLBACK: &str = "\u{1}python-fallback\u{1}";

/// Cookie extraction via the bundled yt-dlp binary. yt-dlp saves its cookie
/// jar on exit, so we check the file even when the (irrelevant) info
/// extraction for the dummy URL fails.
fn import_cookies_with_ytdlp(browser: &str, dest: &Path) -> Result<CookieJar, String> {
    let ytdlp = crate::resolve_bundled_tool("yt-dlp");
    let _ = std::fs::remove_file(dest);
    let mut cmd = Command::new(&ytdlp);
    cmd.args([
        "--cookies-from-browser",
        browser,
        "--cookies",
        &dest.to_string_lossy(),
        "--skip-download",
        "--no-playlist",
        "--quiet",
        "https://www.youtube.com/",
    ]);
    let output = match crate::output_with_timeout(&mut cmd, Duration::from_secs(90)) {
        Ok(out) => out,
        Err(e) => {
            if e.contains("No such file") || e.contains("not found") || e.contains("os error 2") {
                return Err(PY_FALLBACK.to_string());
            }
            return Err(format!("yt-dlp 実行エラー: {}", e));
        }
    };
    if dest.is_file() {
        set_private_permissions(dest);
        if let Ok(jar) = CookieJar::load_from_file(dest) {
            if jar.is_authenticated() {
                return Ok(jar);
            }
        }
        let _ = std::fs::remove_file(dest);
        if output.status.success() {
            return Err(format!(
                "{} に YouTube Music のログイン Cookie (SAPISID) が見つかりません",
                browser
            ));
        }
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let msg = stderr
        .lines()
        .rev()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .trim_end_matches(['.', '。']);
    let msg = if msg.is_empty() {
        if output.status.success() {
            return Err(format!(
                "{} に YouTube Music のログイン Cookie (SAPISID) が見つかりません",
                browser
            ));
        }
        format!("yt-dlp exited with {}", output.status)
    } else {
        msg.to_string()
    };
    // Chromium 127+ encrypts cookies with app-bound encryption, which no
    // external reader (yt-dlp included) can bypass on Windows.
    let lower = msg.to_ascii_lowercase();
    let hint = if lower.contains("dpapi")
        || lower.contains("decrypt")
        || lower.contains("app-bound")
        || lower.contains("appbound")
    {
        "。Chromium 系ブラウザは v127 から暗号化が強化され取得できない場合があります。Firefox からの取得か、アプリ内ログインをお試しください"
    } else {
        ""
    };
    Err(format!("Cookie 取得失敗 ({}): {}{}", browser, msg, hint))
}

/// Cookie extraction via a Python helper (yt_dlp package). Kept as a
/// fallback for dev builds without the bundled binary.
fn import_cookies_with_python(browser: &str, dest: &Path) -> Result<CookieJar, String> {
    let py_script = r##"
import sys
from yt_dlp.cookies import extract_cookies_from_browser

browser = sys.argv[1]
dest = sys.argv[2]
jar = extract_cookies_from_browser(browser)
count = 0
with open(dest, "w", encoding="utf-8") as f:
    f.write("# Netscape HTTP Cookie File\n")
    for c in jar:
        dom = (c.domain or "").lstrip(".").lower()
        if dom != "youtube.com" and not dom.endswith(".youtube.com"):
            continue
        is_http_only = bool(c._rest.get("HttpOnly") or c._rest.get("httponly") or c.has_nonstandard_attr("HttpOnly"))
        prefix = "#HttpOnly_" if is_http_only else ""
        sub = "TRUE" if (c.domain or "").startswith(".") else "FALSE"
        sec = "TRUE" if c.secure else "FALSE"
        exp = int(c.expires or 0)
        val = c.value or ""
        f.write(f"{prefix}{c.domain}\t{sub}\t{c.path or '/'}\t{sec}\t{exp}\t{c.name}\t{val}\n")
        count += 1
if count == 0:
    sys.stderr.write("No youtube.com cookies found in browser profile\n")
    sys.exit(2)
"##;

    // 60s: generous because an OS keyring approval prompt may wait for the
    // user. On Windows, `python3` usually only exists as the Microsoft Store
    // stub, so probe the common interpreter names in order.
    let candidates: Vec<(&str, Vec<&str>)> = if cfg!(windows) {
        vec![("python3", vec![]), ("python", vec![]), ("py", vec!["-3"])]
    } else {
        vec![("python3", vec![]), ("python", vec![])]
    };
    let mut last_err = String::from("Python インタプリタが見つかりません");
    let mut output = None;
    for (program, prefix) in candidates {
        let mut cookie_cmd = Command::new(program);
        cookie_cmd
            .args(&prefix)
            .args(["-c", py_script, browser, &dest.to_string_lossy()]);
        match crate::output_with_timeout(&mut cookie_cmd, Duration::from_secs(60)) {
            Ok(out) => {
                // 9009 is cmd's "command not found": the Microsoft Store
                // python3 stub reports this when Python is not installed.
                if out.status.code() == Some(9009) {
                    last_err = format!("{program}: not found (9009)");
                    continue;
                }
                let stderr_s = String::from_utf8_lossy(&out.stderr);
                if !out.status.success() && stderr_s.contains("No module named 'yt_dlp'") {
                    last_err = format!("{program}: yt_dlp module not installed");
                    continue;
                }
                output = Some(out);
                break;
            }
            Err(e) => {
                last_err = format!("{program}: {e}");
            }
        }
    }
    let output = output.ok_or(last_err)?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.lines().last().unwrap_or("unknown error").trim();
        return Err(format!("Cookie 取得失敗 ({}): {}", browser, msg));
    }
    set_private_permissions(dest);
    let jar = CookieJar::load_from_file(dest)?;
    if !jar.is_authenticated() {
        return Err(format!(
            "{} に YouTube Music のログイン Cookie (SAPISID) が見つかりません",
            browser
        ));
    }
    Ok(jar)
}

/// Imports and validates a Netscape `cookies.txt` file into `dest`.
pub fn import_cookies_from_file(src: &Path, dest: &Path) -> Result<CookieJar, String> {
    let jar = CookieJar::load_from_file(src)?;
    if !jar.is_authenticated() {
        return Err("指定ファイルに YouTube 認証 Cookie (SAPISID) が含まれていません".to_string());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("設定ディレクトリ作成エラー: {}", e))?;
    }
    if src != dest {
        fs::copy(src, dest).map_err(|e| format!("Cookie ファイル保存エラー: {}", e))?;
    }
    set_private_permissions(dest);
    Ok(jar)
}

/// Authenticated YouTube Music InnerTube client using imported browser cookies.
#[derive(Clone)]
pub struct AuthenticatedYtmClient {
    http: reqwest::Client,
    jar: CookieJar,
}

impl AuthenticatedYtmClient {
    pub fn new(jar: CookieJar) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(12))
                .pool_idle_timeout(POOL_IDLE_TIMEOUT)
                .tcp_keepalive(Duration::from_secs(30))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            jar,
        }
    }

    fn auth_headers(&self) -> Result<(String, String), String> {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut schemes = Vec::new();
        if let Some(s) = self.jar.get_cookie_value("SAPISID") {
            schemes.push(compute_prefixed_sapisidhash(
                "SAPISIDHASH",
                s,
                YTM_ORIGIN,
                ts,
            ));
        }
        if let Some(s1p) = self.jar.get_cookie_value("__Secure-1PAPISID") {
            schemes.push(compute_prefixed_sapisidhash(
                "SAPISID1PHASH",
                s1p,
                YTM_ORIGIN,
                ts,
            ));
        }
        if let Some(s3p) = self.jar.get_cookie_value("__Secure-3PAPISID") {
            schemes.push(compute_prefixed_sapisidhash(
                "SAPISID3PHASH",
                s3p,
                YTM_ORIGIN,
                ts,
            ));
        }
        if schemes.is_empty() {
            return Err("YouTube Music Cookie (SAPISID) が未設定です".to_string());
        }
        let auth = schemes.join(" ");
        let cookie = self.jar.cookie_header();
        Ok((auth, cookie))
    }

    async fn post_innertube(&self, endpoint: &str, body: Value) -> Result<Value, String> {
        self.post_innertube_fields(endpoint, body, None).await
    }

    /// `fields` limits the answer to those parts of it.
    async fn post_innertube_fields(
        &self,
        endpoint: &str,
        body: Value,
        fields: Option<&'static str>,
    ) -> Result<Value, String> {
        let (auth, cookie) = self.auth_headers()?;
        let url = format!(
            "https://music.youtube.com/youtubei/v1/{}?prettyPrint=false",
            endpoint
        );
        let mut req = self
            .http
            .post(&url)
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Authorization", auth)
            .header("Cookie", cookie)
            .header("Origin", YTM_ORIGIN)
            .header("X-Origin", YTM_ORIGIN)
            .header("Referer", "https://music.youtube.com/")
            .header("X-Goog-AuthUser", "0")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", WEB_REMIX_CLIENT_VERSION)
            .header("Content-Type", "application/json");
        if let Some(fields) = fields {
            req = req.header("X-Goog-FieldMask", fields);
        }
        let resp = req
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| format!("InnerTube {} 通信エラー: {}", endpoint, e))?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("InnerTube {} 読込エラー: {}", endpoint, e))?;
        if !status.is_success() {
            let detail = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(|m| m.as_str())
                        .map(|s| s.to_string())
                })
                .filter(|s| !s.is_empty());
            return match detail {
                Some(msg) => Err(format!("InnerTube {} HTTP {}: {}", endpoint, status, msg)),
                None => Err(format!("InnerTube {} HTTP {}", endpoint, status)),
            };
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("InnerTube {} JSON エラー: {}", endpoint, e))
    }

    /// Calls InnerTube `account/account_menu` to verify active signed-in status.
    pub async fn verify_account(&self) -> Result<AccountInfo, String> {
        let json = self
            .post_innertube(
                "account/account_menu",
                json!({ "context": Self::web_remix_context() }),
            )
            .await?;
        let account_name = find_first_string_at_key(&json, "accountName");
        let channel_handle = find_first_string_at_key(&json, "channelHandle");
        let signed_in = account_name.is_some();
        Ok(AccountInfo {
            signed_in,
            account_name,
            channel_handle,
        })
    }

    fn web_remix_context() -> Value {
        json!({
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": WEB_REMIX_CLIENT_VERSION,
                "hl": "ja",
                "gl": "JP"
            }
        })
    }

    pub async fn fetch_library(&self) -> Result<LibraryData, String> {
        let account_req = self.verify_account();
        let liked_req = self.post_innertube(
            "browse",
            json!({ "context": Self::web_remix_context(), "browseId": "FEmusic_liked_videos" }),
        );
        let playlists_req = self.post_innertube(
            "browse",
            json!({ "context": Self::web_remix_context(), "browseId": "FEmusic_liked_playlists" }),
        );
        let history_req = self.post_innertube(
            "browse",
            json!({ "context": Self::web_remix_context(), "browseId": "FEmusic_history" }),
        );

        let (account_res, liked_res, playlists_res, history_res) =
            tokio::join!(account_req, liked_req, playlists_req, history_req);

        let mut liked_songs = Vec::new();
        if let Ok(ref v) = liked_res {
            collect_tracks_from_json(v, &mut liked_songs);
        }
        let mut playlists = Vec::new();
        if let Ok(ref v) = playlists_res {
            collect_playlists_from_json(v, &mut playlists);
        }
        let mut history = Vec::new();
        if let Ok(ref v) = history_res {
            collect_tracks_from_json(v, &mut history);
        }

        if playlists_res.is_err() && history_res.is_err() {
            liked_res?;
        }

        let account_name = match account_res {
            Ok(info) if info.signed_in => info.account_name,
            _ => None,
        };

        Ok(LibraryData {
            liked_songs,
            playlists,
            history,
            account_name,
        })
    }

    /// Fetches authenticated YouTube Music Home feed (`FEmusic_home`) or a continuation page.
    pub async fn fetch_home_feed(
        &self,
        continuation: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>), String> {
        let body = if let Some(tok) = continuation.filter(|s| !s.is_empty()) {
            json!({ "context": Self::web_remix_context(), "continuation": tok })
        } else {
            json!({ "context": Self::web_remix_context(), "browseId": "FEmusic_home" })
        };
        let v = self.post_innertube("browse", body).await?;
        Ok(parse_shelves_from_browse(&v))
    }

    /// Fetches authenticated YouTube Music playback history (`FEmusic_history`) with pagination.
    pub async fn fetch_history_items(
        &self,
        max_pages: usize,
    ) -> Result<Vec<YtmHistoryItem>, String> {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut token: Option<String> = None;
        for _page in 0..max_pages.max(1) {
            let body = if let Some(ref tok) = token {
                json!({ "context": Self::web_remix_context(), "continuation": tok })
            } else {
                json!({ "context": Self::web_remix_context(), "browseId": "FEmusic_history" })
            };
            let v = self.post_innertube("browse", body).await?;
            let before = items.len();
            parse_ytm_history_items(&v, &mut seen, &mut items);
            if items.len() == before || items.len() >= 300 {
                break;
            }
            token = find_continuation_token(&v);
            if token.is_none() {
                break;
            }
        }
        items.truncate(300);
        Ok(items)
    }

    /// Fetches authenticated YouTube Music playback history (`FEmusic_history`).
    pub async fn fetch_history_tracks(&self) -> Result<Vec<Track>, String> {
        let items = self.fetch_history_items(1).await?;
        Ok(items.into_iter().map(|i| i.track).collect())
    }

    /// Deletes a track from YouTube Music playback history via `/feedback`: all the times it
    /// was played, since the list shows them as one.
    pub async fn delete_history_item(&self, video_id: &str) -> Result<bool, String> {
        let items = self.fetch_history_items(6).await?;
        let Some(item) = items.into_iter().find(|i| i.track.id == video_id) else {
            return Err("履歴アイテムが見つかりませんでした".to_string());
        };
        if item.delete_tokens.is_empty() {
            return Err("履歴アイテムの削除メニューが見つかりませんでした".to_string());
        }
        let fb = self
            .post_innertube(
                "feedback",
                json!({
                    "context": Self::web_remix_context(),
                    "feedbackTokens": item.delete_tokens
                }),
            )
            .await?;
        let done = fb["feedbackResponses"].as_array();
        Ok(done.is_some_and(|d| !d.is_empty() && d.iter().all(|r| r["isProcessed"] == true)))
    }

    /// Everything a library page lists: the first answer and those it continues with.
    async fn browse_pages(&self, browse_id: &str) -> Result<Vec<Value>, String> {
        let first = self
            .post_innertube(
                "browse",
                json!({ "context": Self::web_remix_context(), "browseId": browse_id }),
            )
            .await?;
        let mut token = find_continuation_token(&first);
        let mut pages = vec![first];
        while let Some(tok) = token.take() {
            if pages.len() >= LIBRARY_MAX_PAGES {
                break;
            }
            let body = json!({ "context": Self::web_remix_context(), "continuation": tok });
            let Ok(next) = self.post_innertube("browse", body).await else {
                break;
            };
            if parse_shelves_from_browse(&next).0.is_empty() {
                break;
            }
            token = find_continuation_token(&next).filter(|t| *t != tok);
            pages.push(next);
        }
        Ok(pages)
    }

    /// Fetches authenticated Library Landing (`FEmusic_library_landing`), returning only
    /// library items (playlists, liked playlist VLLM, saved albums, subscribed artists)
    /// without mixing raw liked songs into the library grid.
    pub async fn fetch_library_landing(&self) -> Result<(Vec<Value>, Option<String>), String> {
        let account_req = self.verify_account();
        let lib_req = self.browse_pages("FEmusic_library_landing");
        let (account_res, lib_res) = tokio::join!(account_req, lib_req);
        let pages = lib_res?;
        let sections = pages.iter().flat_map(|v| parse_shelves_from_browse(v).0);
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for sec in sections {
            if let Some(arr) = sec.get("items").and_then(|x| x.as_array()) {
                for it in arr {
                    let id = it.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    let kind = it.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                    if !id.is_empty()
                        && kind != "song"
                        && kind != "video"
                        && seen.insert(id.to_string())
                    {
                        items.push(it.clone());
                    }
                }
            }
        }
        let account_name = match account_res {
            Ok(info) if info.signed_in => info.account_name,
            _ => None,
        };
        Ok((items, account_name))
    }

    /// Fetches Up Next / Radio tracks via authenticated `/next`, following
    /// the automix preview endpoint or falling back to `RDAMVM<videoId>` just like
    /// YouTube Music's `getUpNext(videoId, automix = true)`.
    pub async fn fetch_up_next(
        &self,
        video_id: &str,
        playlist_id: Option<&str>,
    ) -> Result<Vec<Track>, String> {
        let explicit_pl = playlist_id.filter(|s| !s.is_empty());
        let mut body = json!({
            "context": Self::web_remix_context(),
            "videoId": video_id,
            "isAudioOnly": true,
            "enablePersistentPlaylistPanel": true
        });
        if let Some(pl) = explicit_pl {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("playlistId".to_string(), json!(pl));
            }
        }
        let v = self.post_innertube("next", body).await?;
        let mut out = Vec::new();
        collect_playlist_panel_tracks(&v, &mut out);

        if explicit_pl.is_none() && (out.len() <= 1 || extract_playlist_panel_id(&v).is_none()) {
            let (auto_pl, auto_params) = extract_automix_endpoint(&v)
                .unwrap_or_else(|| (format!("RDAMVM{}", video_id), None));
            let mut body2 = json!({
                "context": Self::web_remix_context(),
                "videoId": video_id,
                "playlistId": auto_pl,
                "isAudioOnly": true,
                "enablePersistentPlaylistPanel": true
            });
            if let Some(params) = auto_params.filter(|s| !s.is_empty()) {
                if let Some(obj) = body2.as_object_mut() {
                    obj.insert("params".to_string(), json!(params));
                }
            }
            if let Ok(v2) = self.post_innertube("next", body2).await {
                let mut auto_out = Vec::new();
                collect_playlist_panel_tracks(&v2, &mut auto_out);
                if auto_out.len() > out.len() {
                    return Ok(auto_out);
                }
            }
        }
        Ok(out)
    }

    /// Whether the account likes this song. `None` when the answer doesn't say.
    pub async fn fetch_liked(&self, video_id: &str) -> Result<Option<bool>, String> {
        let v = self
            .post_innertube_fields(
                "next",
                json!({
                    "context": Self::web_remix_context(),
                    "videoId": video_id,
                    "isAudioOnly": true
                }),
                Some(LIKE_FIELDS),
            )
            .await?;
        Ok(parse_liked(&v, video_id))
    }

    pub async fn rate_track(&self, video_id: &str, like: bool) -> Result<(), String> {
        let endpoint = if like { "like/like" } else { "like/removelike" };
        let _ = self
            .post_innertube(
                endpoint,
                json!({
                    "context": Self::web_remix_context(),
                    "target": { "videoId": video_id }
                }),
            )
            .await?;
        Ok(())
    }

    /// Fetches full playlist metadata and tracks (with `setVideoId` for removal) via authenticated `/browse`.
    pub async fn fetch_playlist_page(&self, playlist_id: &str) -> Result<YtmPlaylistPage, String> {
        let (mut page, token) = self.fetch_playlist_start(playlist_id).await?;
        if let Some(token) = token {
            let mut seen = page.tracks.iter().map(entry_key).collect();
            let (rest, _) = self.fetch_playlist_rest(token, &mut seen).await;
            page.tracks.extend(rest);
        }
        Ok(page)
    }

    /// The first page of a playlist (about 100 tracks), and the token for the rest.
    pub async fn fetch_playlist_start(
        &self,
        playlist_id: &str,
    ) -> Result<(YtmPlaylistPage, Option<String>), String> {
        if cfg!(target_os = "android") {
            if let Ok(start) = self
                .fetch_playlist_start_fields(playlist_id, Some(PLAYLIST_FIELDS))
                .await
            {
                // Without these the answer may have a shape the field list doesn't cover.
                let page = &start.0;
                let removable = page.owned != Some(true)
                    || page.tracks.iter().any(|t| t.set_video_id.is_some());
                if !page.title.is_empty() && !page.tracks.is_empty() && removable {
                    return Ok(start);
                }
            }
        }
        self.fetch_playlist_start_fields(playlist_id, None).await
    }

    async fn fetch_playlist_start_fields(
        &self,
        playlist_id: &str,
        fields: Option<&'static str>,
    ) -> Result<(YtmPlaylistPage, Option<String>), String> {
        let browse_id = browse_playlist_id(playlist_id);
        let first = self
            .post_innertube_fields(
                "browse",
                json!({
                    "context": Self::web_remix_context(),
                    "browseId": browse_id
                }),
                fields,
            )
            .await?;

        let (title, subtitle, description, thumbnail, owned) = parse_playlist_header(&first);
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        let token =
            if let Some(shelf) = find_first_object_by_key(&first, "musicPlaylistShelfRenderer") {
                parse_playlist_tracks(shelf, &mut seen, &mut tracks);
                find_continuation_token(shelf)
            } else {
                parse_playlist_tracks(&first, &mut seen, &mut tracks);
                find_continuation_token(&first)
            };

        Ok((
            YtmPlaylistPage {
                title,
                subtitle,
                description,
                thumbnail,
                owned,
                tracks,
            },
            token,
        ))
    }

    /// The tracks after [`Self::fetch_playlist_start`], leaving out those in `seen`,
    /// and whether they were all fetched without an error.
    pub async fn fetch_playlist_rest(
        &self,
        token: String,
        seen: &mut HashSet<String>,
    ) -> (Vec<YtmPlaylistTrack>, bool) {
        let mut tracks = Vec::new();
        let mut token = Some(token);
        let mut guard = 0usize;
        while let Some(tok) = token {
            if guard >= PLAYLIST_PAGES {
                break;
            }
            guard += 1;
            let body = json!({
                "context": Self::web_remix_context(),
                "continuation": tok
            });
            let before = tracks.len();
            if cfg!(target_os = "android") {
                if let Ok(next) = self
                    .post_innertube_fields("browse", body.clone(), Some(PLAYLIST_REST_FIELDS))
                    .await
                {
                    token = parse_playlist_rest(&next, seen, &mut tracks);
                    if tracks.len() > before {
                        continue;
                    }
                }
            }
            let Ok(next) = self.post_innertube("browse", body).await else {
                return (tracks, false);
            };
            token = parse_playlist_rest(&next, seen, &mut tracks);
            if tracks.len() == before {
                break;
            }
        }

        (tracks, true)
    }

    /// Lists playlists from the user's YouTube Music library (`FEmusic_library_landing` + fallback `FEmusic_liked_playlists`).
    pub async fn fetch_my_playlists(&self) -> Result<Vec<Value>, String> {
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        let (landing_res, liked_res) = tokio::join!(
            self.browse_pages("FEmusic_library_landing"),
            self.browse_pages("FEmusic_liked_playlists")
        );
        if liked_res.is_err() {
            if let Err(e) = landing_res {
                return Err(e);
            }
        }

        for v in [landing_res, liked_res].into_iter().flatten().flatten() {
            let (sections, _) = parse_shelves_from_browse(&v);
            for sec in sections {
                if let Some(arr) = sec.get("items").and_then(|x| x.as_array()) {
                    for it in arr {
                        let kind = it.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                        let id = it.get("id").and_then(|x| x.as_str()).unwrap_or("");
                        if kind == "playlist"
                            && !id.is_empty()
                            && seen.insert(bare_playlist_id(id).to_string())
                        {
                            let title = it.get("title").and_then(|x| x.as_str()).unwrap_or("");
                            let thumb = it.get("thumbnail").and_then(|x| x.as_str()).unwrap_or("");
                            items.push(json!({
                                "id": id,
                                "title": title,
                                "thumbnail": thumb,
                            }));
                        }
                    }
                }
            }
            let mut extra = Vec::new();
            collect_playlists_from_json(&v, &mut extra);
            for pl in extra {
                if !pl.id.is_empty() && seen.insert(bare_playlist_id(&pl.id).to_string()) {
                    items.push(json!({
                        "id": pl.id,
                        "title": pl.name,
                        "thumbnail": pl.thumbnail_url.unwrap_or_default(),
                    }));
                }
            }
        }
        Ok(items)
    }

    /// The playlists songs can be added to, and whether they are all in them already (`has`; null
    /// when the answer does not say).
    pub async fn fetch_playlists_for(&self, video_ids: &[String]) -> Result<Vec<Value>, String> {
        let v = self
            .post_innertube(
                "playlist/get_add_to_playlist",
                json!({ "context": Self::web_remix_context(), "videoIds": video_ids }),
            )
            .await?;
        let mut out = Vec::new();
        collect_add_options(&v, &mut out);
        Ok(out)
    }

    /// Creates a new YouTube Music playlist via `playlist/create`.
    pub async fn create_playlist(
        &self,
        title: &str,
        video_ids: &[String],
        privacy: &str,
        description: Option<&str>,
    ) -> Result<String, String> {
        let mut body = json!({
            "context": Self::web_remix_context(),
            "title": title,
            "privacyStatus": privacy
        });
        if let Some(obj) = body.as_object_mut() {
            if !video_ids.is_empty() {
                obj.insert("videoIds".to_string(), json!(video_ids));
            }
            if let Some(desc) = description.filter(|s| !s.is_empty()) {
                obj.insert("description".to_string(), json!(desc));
            }
        }
        let resp = self.post_innertube("playlist/create", body).await?;
        resp.get("playlistId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .ok_or_else(|| "プレイリスト ID が返されませんでした".to_string())
    }

    /// Sends changes to a playlist. A refusal comes with HTTP 200 and says so in `status`.
    async fn edit_playlist(&self, playlist_id: &str, actions: &[Value]) -> Result<(), String> {
        for part in actions.chunks(100) {
            let v = self
                .post_innertube(
                    "browse/edit_playlist",
                    json!({
                        "context": Self::web_remix_context(),
                        "playlistId": bare_playlist_id(playlist_id),
                        "actions": part
                    }),
                )
                .await?;
            if v["status"] == "STATUS_FAILED" {
                return Err("YouTube Music がこの変更を受け付けませんでした".to_string());
            }
        }
        Ok(())
    }

    /// Adds songs at the end. Those that are in the playlist already are left out, since
    /// YouTube Music refuses all of them when one is.
    pub async fn add_videos_to_playlist(
        &self,
        playlist_id: &str,
        video_ids: &[String],
    ) -> Result<(), String> {
        if video_ids.is_empty() {
            return Err("追加する曲がありません".to_string());
        }
        let add = |id: &String| json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": id });
        let all: Vec<Value> = video_ids.iter().map(add).collect();
        let Err(why) = self.edit_playlist(playlist_id, &all).await else {
            return Ok(());
        };
        let page = self
            .fetch_playlist_page(playlist_id)
            .await
            .map_err(|_| why.clone())?;
        let there: HashSet<&str> = page.tracks.iter().map(|t| t.track.id.as_str()).collect();
        let new: Vec<Value> = video_ids
            .iter()
            .filter(|id| !there.contains(id.as_str()))
            .map(add)
            .collect();
        if new.len() == all.len() {
            return Err(why);
        }
        self.edit_playlist(playlist_id, &new).await
    }

    /// Puts one place of a playlist before another, or at the end.
    pub async fn move_playlist_entry(
        &self,
        playlist_id: &str,
        set: &str,
        before: Option<&str>,
    ) -> Result<(), String> {
        let mut action = json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": set });
        if let Some(b) = before {
            action["movedSetVideoIdSuccessor"] = json!(b);
        }
        self.edit_playlist(playlist_id, &[action]).await
    }

    pub async fn add_track_to_playlist(
        &self,
        playlist_id: &str,
        video_id: &str,
    ) -> Result<(), String> {
        self.add_videos_to_playlist(playlist_id, &[video_id.to_string()])
            .await
    }

    pub async fn remove_videos_from_playlist(
        &self,
        playlist_id: &str,
        video_ids: &[String],
    ) -> Result<(), String> {
        if video_ids.is_empty() {
            return Err("削除する曲がありません".to_string());
        }
        let page = self.fetch_playlist_page(playlist_id).await?;
        let target: HashSet<&str> = video_ids.iter().map(|s| s.as_str()).collect();
        let entries: Vec<(String, String)> = page
            .tracks
            .iter()
            .filter(|t| target.contains(t.track.id.as_str()))
            .filter_map(|t| {
                let set = t.set_video_id.clone().filter(|s| !s.is_empty())?;
                Some((set, t.track.id.clone()))
            })
            .collect();
        if entries.is_empty() {
            return Err("プレイリスト内に該当の曲が見つかりませんでした".to_string());
        }
        self.remove_playlist_entries(playlist_id, &entries).await
    }

    /// Removes places of a playlist that are known already, as `(setVideoId, videoId)`.
    pub async fn remove_playlist_entries(
        &self,
        playlist_id: &str,
        entries: &[(String, String)],
    ) -> Result<(), String> {
        let actions: Vec<Value> = entries
            .iter()
            .map(|(set, video)| {
                json!({
                    "action": "ACTION_REMOVE_VIDEO",
                    "setVideoId": set,
                    "removedVideoId": video
                })
            })
            .collect();
        self.edit_playlist(playlist_id, &actions).await
    }

    pub async fn rename_playlist(&self, playlist_id: &str, name: &str) -> Result<(), String> {
        let action = json!({ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name });
        self.edit_playlist(playlist_id, &[action]).await
    }

    pub async fn set_playlist_description(
        &self,
        playlist_id: &str,
        description: &str,
    ) -> Result<(), String> {
        let action = json!({ "action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": description });
        self.edit_playlist(playlist_id, &[action]).await
    }

    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<(), String> {
        let _ = self
            .post_innertube(
                "playlist/delete",
                json!({
                    "context": Self::web_remix_context(),
                    "playlistId": bare_playlist_id(playlist_id)
                }),
            )
            .await?;
        Ok(())
    }

    pub async fn set_playlist_library_saved(
        &self,
        playlist_id: &str,
        add: bool,
    ) -> Result<(), String> {
        let endpoint = if add { "like/like" } else { "like/removelike" };
        let _ = self
            .post_innertube(
                endpoint,
                json!({
                    "context": Self::web_remix_context(),
                    "target": { "playlistId": bare_playlist_id(playlist_id) }
                }),
            )
            .await?;
        Ok(())
    }

    async fn fetch_tracking_urls(
        &self,
        video_id: &str,
    ) -> Result<(String, String, Option<String>), String> {
        let json = self
            .post_innertube(
                "player",
                json!({
                    "context": Self::web_remix_context(),
                    "videoId": video_id,
                    "playbackContext": {
                        "contentPlaybackContext": {
                            "vis": 0,
                            "splay": false,
                            "lactMilliseconds": "-1"
                        }
                    }
                }),
            )
            .await?;
        let playback = json
            .pointer("/playbackTracking/videostatsPlaybackUrl/baseUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let watchtime = json
            .pointer("/playbackTracking/videostatsWatchtimeUrl/baseUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let visitor_data = json
            .pointer("/responseContext/visitorData")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if playback.is_empty() || watchtime.is_empty() {
            return Err("Playback tracking URLs unavailable".to_string());
        }
        Ok((playback, watchtime, visitor_data))
    }

    async fn send_stats_ping(&self, url: &str, visitor_data: Option<&str>) -> Result<(), String> {
        let cookie = self.jar.cookie_header();
        let mut req = self
            .http
            .post(url)
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Cookie", cookie)
            .header("Origin", YTM_ORIGIN)
            .header("Referer", "https://music.youtube.com/")
            .header("X-Goog-AuthUser", "0")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", WEB_REMIX_CLIENT_VERSION)
            .header("Content-Length", "0")
            .body("");
        if let Some(vd) = visitor_data.filter(|s| !s.is_empty()) {
            req = req.header("X-Goog-Visitor-Id", vd);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("YTM stats ping error: {}", e))?;
        let status = resp.status();
        if !status.is_success() && status.as_u16() != 204 {
            return Err(format!("YTM stats ping HTTP {}", status));
        }
        Ok(())
    }
}

/// Strips a leading `VL` prefix used by InnerTube browse IDs for playlists.
pub fn bare_playlist_id(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

/// Ensures a playlist ID has the `VL` prefix required by InnerTube `/browse`.
pub fn browse_playlist_id(id: &str) -> String {
    if id.starts_with("VL") {
        id.to_string()
    } else {
        format!("VL{}", id)
    }
}

#[derive(Debug, Clone)]
pub struct YtmHistoryItem {
    pub track: Track,
    /// One for each time it was played, as far as the list says.
    pub delete_tokens: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct YtmPlaylistTrack {
    pub track: Track,
    pub set_video_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct YtmPlaylistPage {
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub thumbnail: String,
    pub owned: Option<bool>,
    pub tracks: Vec<YtmPlaylistTrack>,
}

/// Rewrites a YouTube stats tracking URL to `https://music.youtube.com`.
pub fn rewrite_stats_host(raw_url: &str) -> Result<reqwest::Url, String> {
    let mut u = reqwest::Url::parse(raw_url).map_err(|e| format!("Invalid tracking URL: {}", e))?;
    let _ = u.set_scheme("https");
    u.set_host(Some("music.youtube.com"))
        .map_err(|e| format!("Invalid tracking host: {}", e))?;
    Ok(u)
}

fn apply_common_stats_params(u: &mut reqwest::Url, cpn: &str, video_id: &str) {
    let mut pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            !matches!(
                k.as_ref(),
                "ver"
                    | "el"
                    | "c"
                    | "cver"
                    | "cplayer"
                    | "cplatform"
                    | "cpn"
                    | "ns"
                    | "afmt"
                    | "referrer"
            )
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.push(("ver".into(), "2".into()));
    pairs.push(("el".into(), "detailpage".into()));
    pairs.push(("c".into(), "WEB_REMIX".into()));
    pairs.push(("cver".into(), WEB_REMIX_CLIENT_VERSION.into()));
    pairs.push(("cplayer".into(), "UNIPLAYER".into()));
    pairs.push(("cplatform".into(), "DESKTOP".into()));
    pairs.push(("cpn".into(), cpn.into()));
    pairs.push(("ns".into(), "yt".into()));
    pairs.push(("afmt".into(), "251".into()));
    if !video_id.is_empty() {
        pairs.push((
            "referrer".into(),
            format!("https://music.youtube.com/watch?v={}", video_id),
        ));
    }
    let mut qp = u.query_pairs_mut();
    qp.clear();
    for (k, v) in pairs {
        qp.append_pair(&k, &v);
    }
}

/// Builds a `music.youtube.com/api/stats/playback` URL matching `LunarMusic`.
pub fn build_playback_stats_url(
    base_url: &str,
    cpn: &str,
    video_id: &str,
    current_time: f64,
    duration: f64,
    volume: f32,
    muted: bool,
) -> Result<String, String> {
    let mut u = rewrite_stats_host(base_url)?;
    apply_common_stats_params(&mut u, cpn, video_id);
    let mut pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            !matches!(
                k.as_ref(),
                "cmt" | "rt" | "rtn" | "len" | "volume" | "muted"
            )
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.push(("cmt".into(), format!("{:.3}", current_time.max(0.0))));
    pairs.push(("rt".into(), "0.5".into()));
    pairs.push(("rtn".into(), "13".into()));
    if duration > 0.0 {
        pairs.push(("len".into(), format!("{:.3}", duration)));
    }
    let vol_pct = (if volume <= 1.0 {
        volume * 100.0
    } else {
        volume
    })
    .round()
    .clamp(0.0, 100.0) as i32;
    pairs.push(("volume".into(), vol_pct.to_string()));
    if muted {
        pairs.push(("muted".into(), "1".into()));
    }
    let mut qp = u.query_pairs_mut();
    qp.clear();
    for (k, v) in pairs {
        qp.append_pair(&k, &v);
    }
    drop(qp);
    Ok(u.to_string())
}

/// Builds a `music.youtube.com/api/stats/watchtime` URL matching `LunarMusic`.
#[allow(clippy::too_many_arguments)]
pub fn build_watchtime_stats_url(
    base_url: &str,
    cpn: &str,
    video_id: &str,
    st: f64,
    et: f64,
    cmt: f64,
    rt: f64,
    duration: f64,
    state: &str,
    is_final: bool,
) -> Result<String, String> {
    let mut u = rewrite_stats_host(base_url)?;
    apply_common_stats_params(&mut u, cpn, video_id);
    let start_sec = st.max(0.0);
    let mut end_sec = et.max(start_sec);
    if state == "playing" && end_sec <= start_sec {
        end_sec = start_sec + 0.1;
    }
    let mut pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            !matches!(
                k.as_ref(),
                "st" | "et" | "cmt" | "rt" | "state" | "len" | "final"
            )
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.push(("st".into(), format!("{:.3}", start_sec)));
    pairs.push(("et".into(), format!("{:.3}", end_sec)));
    pairs.push(("cmt".into(), format!("{:.3}", cmt.max(0.0))));
    pairs.push(("rt".into(), format!("{:.3}", rt.max(0.1))));
    pairs.push((
        "state".into(),
        if state == "paused" {
            "paused"
        } else {
            "playing"
        }
        .into(),
    ));
    if duration > 0.0 {
        pairs.push(("len".into(), format!("{:.3}", duration)));
    }
    if is_final {
        pairs.push(("final".into(), "1".into()));
    }
    let mut qp = u.query_pairs_mut();
    qp.clear();
    for (k, v) in pairs {
        qp.append_pair(&k, &v);
    }
    drop(qp);
    Ok(u.to_string())
}

/// Parameters for a single watchtime stats ping.
struct WatchtimePing {
    video_id: String,
    cpn: String,
    st: f64,
    et: f64,
    cmt: f64,
    rt_sec: f64,
    duration: f64,
    state: &'static str,
    is_final: bool,
}

/// YouTube Music playback history sync (`api/stats/playback` + `api/stats/watchtime`).
pub struct YtmHistorySyncer {
    active_video_id: String,
    cpn: String,
    watchtime_url: Arc<Mutex<Option<String>>>,
    visitor_data: Arc<Mutex<Option<String>>>,
    started_at: Option<Instant>,
    last_ping_at: Option<Instant>,
    last_media_time: f64,
    last_duration: f64,
    first_watch_sent: bool,
    final_sent: bool,
}

impl Default for YtmHistorySyncer {
    fn default() -> Self {
        Self::new()
    }
}

impl YtmHistorySyncer {
    pub fn new() -> Self {
        Self {
            active_video_id: String::new(),
            cpn: String::new(),
            watchtime_url: Arc::new(Mutex::new(None)),
            visitor_data: Arc::new(Mutex::new(None)),
            started_at: None,
            last_ping_at: None,
            last_media_time: 0.0,
            last_duration: 0.0,
            first_watch_sent: false,
            final_sent: false,
        }
    }

    pub fn reset(&mut self) {
        self.active_video_id.clear();
        self.cpn.clear();
        *self.watchtime_url.lock().unwrap() = None;
        *self.visitor_data.lock().unwrap() = None;
        self.started_at = None;
        self.last_ping_at = None;
        self.last_media_time = 0.0;
        self.last_duration = 0.0;
        self.first_watch_sent = false;
        self.final_sent = false;
    }

    fn spawn_watchtime_ping(
        &self,
        rt: &Handle,
        client: &AuthenticatedYtmClient,
        ping: WatchtimePing,
    ) {
        let Some(wt_base) = self.watchtime_url.lock().unwrap().clone() else {
            return;
        };
        let visitor_data = self.visitor_data.lock().unwrap().clone();
        let Ok(url) = build_watchtime_stats_url(
            &wt_base,
            &ping.cpn,
            &ping.video_id,
            ping.st,
            ping.et,
            ping.cmt,
            ping.rt_sec,
            ping.duration,
            ping.state,
            ping.is_final,
        ) else {
            return;
        };
        let c = client.clone();
        rt.spawn(async move {
            if let Err(e) = c.send_stats_ping(&url, visitor_data.as_deref()).await {
                eprintln!("[llm] history watchtime failed: {}", e);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_tick(
        &mut self,
        rt: &Handle,
        client: Option<&AuthenticatedYtmClient>,
        enabled: bool,
        video_id: Option<&str>,
        paused: bool,
        current_time: f64,
        duration: f64,
        volume: f32,
        muted: bool,
    ) {
        let Some(client) = client else {
            self.reset();
            return;
        };
        if !enabled {
            self.reset();
            return;
        }
        let Some(vid) = video_id.filter(|s| !s.is_empty()) else {
            return;
        };

        if paused {
            if vid == self.active_video_id && !self.final_sent {
                let cur = current_time.max(0.0);
                let st = self.last_media_time;
                let et = cur.max(st);
                let rt_sec = self
                    .started_at
                    .map(|t| t.elapsed().as_secs_f64().max(0.1))
                    .unwrap_or(0.1);
                let dur = if duration > 0.0 {
                    duration
                } else {
                    self.last_duration
                };
                self.last_media_time = et;
                self.final_sent = true;
                self.spawn_watchtime_ping(
                    rt,
                    client,
                    WatchtimePing {
                        video_id: self.active_video_id.clone(),
                        cpn: self.cpn.clone(),
                        st,
                        et,
                        cmt: cur,
                        rt_sec,
                        duration: dur,
                        state: "paused",
                        is_final: true,
                    },
                );
            }
            return;
        }

        if vid != self.active_video_id {
            if !self.active_video_id.is_empty() && !self.final_sent {
                let st = self.last_media_time;
                let rt_sec = self
                    .started_at
                    .map(|t| t.elapsed().as_secs_f64().max(0.1))
                    .unwrap_or(0.1);
                self.spawn_watchtime_ping(
                    rt,
                    client,
                    WatchtimePing {
                        video_id: self.active_video_id.clone(),
                        cpn: self.cpn.clone(),
                        st,
                        et: st.max(1.0),
                        cmt: st.max(1.0),
                        rt_sec,
                        duration: self.last_duration,
                        state: "paused",
                        is_final: true,
                    },
                );
            }

            let cpn = generate_cpn();
            let wt_slot = Arc::new(Mutex::new(None));
            let vd_slot = Arc::new(Mutex::new(None));
            self.active_video_id = vid.to_string();
            self.cpn = cpn.clone();
            self.watchtime_url = Arc::clone(&wt_slot);
            self.visitor_data = Arc::clone(&vd_slot);
            self.started_at = Some(Instant::now());
            self.last_ping_at = Some(Instant::now());
            self.last_media_time = current_time.max(0.0);
            self.last_duration = duration.max(0.0);
            self.first_watch_sent = false;
            self.final_sent = false;

            let c = client.clone();
            let v = vid.to_string();
            let pos = current_time.max(0.0);
            let dur = duration.max(0.0);
            rt.spawn(async move {
                match c.fetch_tracking_urls(&v).await {
                    Ok((pb_base, wt_base, vd)) => {
                        *wt_slot.lock().unwrap() = Some(wt_base);
                        *vd_slot.lock().unwrap() = vd.clone();
                        if let Ok(url) =
                            build_playback_stats_url(&pb_base, &cpn, &v, pos, dur, volume, muted)
                        {
                            if let Err(e) = c.send_stats_ping(&url, vd.as_deref()).await {
                                eprintln!("[llm] history playback ping failed: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("[llm] history tracking URL fetch failed: {}", e);
                    }
                }
            });
            return;
        }

        // Resumed same track after pause.
        if self.final_sent {
            self.final_sent = false;
            self.last_media_time = current_time.max(0.0);
            self.last_ping_at = Some(Instant::now());
        }
        if duration > 0.0 {
            self.last_duration = duration;
        }
        let elapsed = self
            .last_ping_at
            .map(|t| t.elapsed())
            .unwrap_or(Duration::ZERO);
        let should_ping = (!self.first_watch_sent && elapsed >= Duration::from_secs(5))
            || elapsed >= Duration::from_secs(25);
        if !should_ping {
            return;
        }
        if self.watchtime_url.lock().unwrap().is_none() {
            return;
        }
        self.last_ping_at = Some(Instant::now());
        self.first_watch_sent = true;
        let cur = current_time.max(0.0);
        let st = self.last_media_time;
        let et = cur.max(st);
        self.last_media_time = et;
        let rt_sec = self
            .started_at
            .map(|t| t.elapsed().as_secs_f64().max(0.1))
            .unwrap_or(5.0);
        self.spawn_watchtime_ping(
            rt,
            client,
            WatchtimePing {
                video_id: self.active_video_id.clone(),
                cpn: self.cpn.clone(),
                st,
                et,
                cmt: cur,
                rt_sec,
                duration: self.last_duration,
                state: "playing",
                is_final: false,
            },
        );
    }
}

fn find_first_string_at_key(val: &Value, key: &str) -> Option<String> {
    match val {
        Value::Object(map) => {
            if let Some(target) = map.get(key) {
                let s = extract_runs_text(Some(target));
                if !s.is_empty() {
                    return Some(s);
                }
            }
            for v in map.values() {
                if let Some(found) = find_first_string_at_key(v, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for v in arr {
                if let Some(found) = find_first_string_at_key(v, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn generate_cpn() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9abc_def0);
    format!("{:016x}", nanos)
}

pub(crate) fn extract_runs_text(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.get("simpleText").and_then(|x| x.as_str()) {
        return s.to_string();
    }
    if let Some(runs) = v.get("runs").and_then(|x| x.as_array()) {
        return runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}

pub(crate) fn extract_last_thumbnail(val: Option<&Value>) -> Option<String> {
    val?.pointer("/musicThumbnailRenderer/thumbnail/thumbnails")
        .or_else(|| val?.get("thumbnails"))
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(|s| s.to_string())
}

fn parse_duration_str(raw: &str) -> Option<u64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut total = 0u64;
    for p in parts {
        let n = p.trim().parse::<u64>().ok()?;
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    if total > 0 {
        Some(total)
    } else {
        None
    }
}

fn collect_tracks_from_json(val: &Value, out: &mut Vec<Track>) {
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                if let Some(vid) = item
                    .pointer("/playlistItemData/videoId")
                    .and_then(|v| v.as_str())
                {
                    let cols = item.get("flexColumns").and_then(|v| v.as_array());
                    let title = cols
                        .and_then(|c| c.first())
                        .map(|c| {
                            extract_runs_text(
                                c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"),
                            )
                        })
                        .unwrap_or_default();
                    let subtitle_val = cols
                        .and_then(|c| c.get(1))
                        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"));
                    let (mut artist, artist_id, album_name, album_id) =
                        extract_artist_and_album_from_runs(subtitle_val);
                    if artist.is_empty() {
                        // No browse endpoint on the subtitle runs: fall back to text.
                        let raw_artist = extract_runs_text(subtitle_val);
                        artist = artist_in_text(&raw_artist);
                    }
                    let duration_secs = item
                        .get("fixedColumns")
                        .and_then(|v| v.as_array())
                        .and_then(|c| c.first())
                        .map(|c| {
                            extract_runs_text(
                                c.pointer("/musicResponsiveListItemFixedColumnRenderer/text"),
                            )
                        })
                        .and_then(|s| parse_duration_str(&s));
                    if !vid.is_empty() && !title.is_empty() && !out.iter().any(|t| t.id == vid) {
                        out.push(Track {
                            id: vid.to_string(),
                            title,
                            artists: if artist.is_empty() {
                                Vec::new()
                            } else {
                                vec![artist]
                            },
                            artist_id: (!artist_id.is_empty()).then_some(artist_id),
                            album: (!album_name.is_empty()).then_some(album_name),
                            album_id: (!album_id.is_empty()).then_some(album_id),
                            duration_secs,
                            thumbnail_url: extract_last_thumbnail(item.get("thumbnail")),
                        });
                    }
                }
            }
            for v in map.values() {
                collect_tracks_from_json(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_tracks_from_json(v, out);
            }
        }
        _ => {}
    }
}

fn collect_playlists_from_json(val: &Value, out: &mut Vec<PlaylistSummary>) {
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("musicTwoRowItemRenderer") {
                let browse_id = item
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if browse_id.starts_with("VL") || browse_id.starts_with("PL") {
                    let title = extract_runs_text(item.get("title"));
                    let subtitle = extract_runs_text(item.get("subtitle"));
                    if !title.is_empty() && !out.iter().any(|p| p.id == browse_id) {
                        out.push(PlaylistSummary {
                            id: browse_id.to_string(),
                            name: title,
                            author: if subtitle.is_empty() {
                                None
                            } else {
                                Some(subtitle)
                            },
                            track_count: None,
                            thumbnail_url: extract_last_thumbnail(item.get("thumbnailRenderer")),
                        });
                    }
                }
            }
            for v in map.values() {
                collect_playlists_from_json(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_playlists_from_json(v, out);
            }
        }
        _ => {}
    }
}

/// Fetches Up Next / Radio tracks without authentication via `/youtubei/v1/next`,
/// following the automix preview endpoint or falling back to `RDAMVM<videoId>`.
pub async fn fetch_up_next_public(
    video_id: &str,
    playlist_id: Option<&str>,
) -> Result<Vec<Track>, String> {
    static PUBLIC_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = PUBLIC_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    });
    let explicit_pl = playlist_id.filter(|s| !s.is_empty());
    let mut body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": WEB_REMIX_CLIENT_VERSION,
                "hl": "ja",
                "gl": "JP"
            }
        },
        "videoId": video_id,
        "isAudioOnly": true,
        "enablePersistentPlaylistPanel": true
    });
    if let Some(pl) = explicit_pl {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("playlistId".to_string(), json!(pl));
        }
    }
    let post_next = |b: Value| {
        client
            .post("https://music.youtube.com/youtubei/v1/next?prettyPrint=false")
            .header("User-Agent", BROWSER_USER_AGENT)
            .header("Content-Type", "application/json")
            .header("Origin", YTM_ORIGIN)
            .header("Referer", "https://music.youtube.com/")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", WEB_REMIX_CLIENT_VERSION)
            .json(&b)
            .send()
    };
    let resp = post_next(body)
        .await
        .map_err(|e| format!("Innertube next error: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Innertube next HTTP {}", resp.status()));
    }
    let v: Value = resp
        .json()
        .await
        .map_err(|e| format!("Innertube next JSON error: {}", e))?;
    let mut out = Vec::new();
    collect_playlist_panel_tracks(&v, &mut out);

    if explicit_pl.is_none() && (out.len() <= 1 || extract_playlist_panel_id(&v).is_none()) {
        let (auto_pl, auto_params) =
            extract_automix_endpoint(&v).unwrap_or_else(|| (format!("RDAMVM{}", video_id), None));
        let mut body2 = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": WEB_REMIX_CLIENT_VERSION,
                    "hl": "ja",
                    "gl": "JP"
                }
            },
            "videoId": video_id,
            "playlistId": auto_pl,
            "isAudioOnly": true,
            "enablePersistentPlaylistPanel": true
        });
        if let Some(params) = auto_params.filter(|s| !s.is_empty()) {
            if let Some(obj) = body2.as_object_mut() {
                obj.insert("params".to_string(), json!(params));
            }
        }
        if let Ok(resp2) = post_next(body2).await {
            if resp2.status().is_success() {
                if let Ok(v2) = resp2.json::<Value>().await {
                    let mut auto_out = Vec::new();
                    collect_playlist_panel_tracks(&v2, &mut auto_out);
                    if auto_out.len() > out.len() {
                        return Ok(auto_out);
                    }
                }
            }
        }
    }
    Ok(out)
}

fn format_duration_opt(secs: Option<u64>) -> String {
    let Some(s) = secs else {
        return String::new();
    };
    format!("{}:{:02}", s / 60, s % 60)
}

fn classify_browse_kind(browse_id: &str, nav_ep: &Value) -> Option<&'static str> {
    let page_type = nav_ep
        .pointer("/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    match page_type {
        "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => return Some("artist"),
        "MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK" => return Some("album"),
        "MUSIC_PAGE_TYPE_PLAYLIST" => return Some("playlist"),
        _ => {}
    }
    if browse_id.starts_with("UC") {
        Some("artist")
    } else if browse_id.starts_with("MPREb_") || browse_id.starts_with("OLAK") {
        Some("album")
    } else if browse_id.starts_with("VL")
        || browse_id.starts_with("PL")
        || browse_id.starts_with("RD")
    {
        Some("playlist")
    } else {
        None
    }
}

fn extract_artist_and_album_from_runs(val: Option<&Value>) -> (String, String, String, String) {
    let mut artist_parts: Vec<String> = Vec::new();
    let mut artist_id = String::new();
    let mut album_name = String::new();
    let mut album_id = String::new();
    let mut seen_sep = false;
    if let Some(runs) = val.and_then(|v| v.get("runs")).and_then(|r| r.as_array()) {
        for r in runs {
            let text = r.get("text").and_then(|t| t.as_str()).unwrap_or("");
            if text.contains('•') {
                seen_sep = true;
            }
            if let Some(ep) = r.pointer("/navigationEndpoint/browseEndpoint") {
                let bid = ep.get("browseId").and_then(|b| b.as_str()).unwrap_or("");
                let pt = ep
                    .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                    .and_then(|p| p.as_str())
                    .unwrap_or("");
                if pt == "MUSIC_PAGE_TYPE_ARTIST" || bid.starts_with("UC") {
                    if artist_id.is_empty() {
                        artist_id = bid.to_string();
                    }
                    if !seen_sep && !text.trim().is_empty() {
                        artist_parts.push(text.trim().to_string());
                    }
                } else if (pt == "MUSIC_PAGE_TYPE_ALBUM"
                    || bid.starts_with("MPREb_")
                    || bid.starts_with("OLAK"))
                    && album_id.is_empty()
                {
                    album_id = bid.to_string();
                    album_name = text.to_string();
                }
            } else if !seen_sep && !artist_parts.is_empty() && !text.trim().is_empty() {
                // Keep connector tokens between artist links (e.g. "&", "feat.", ",").
                artist_parts.push(text.trim().to_string());
            }
        }
    }
    let artist_name = artist_parts.join(" ").replace(" ,", ",").trim().to_string();
    (artist_name, artist_id, album_name, album_id)
}

fn parse_music_two_row_item(item: &Value) -> Option<Value> {
    let title = extract_runs_text(item.get("title"));
    if title.is_empty() {
        return None;
    }
    let subtitle = extract_runs_text(item.get("subtitle"));
    let thumbnail = extract_last_thumbnail(item.get("thumbnailRenderer")).unwrap_or_default();
    let nav = item.get("navigationEndpoint")?;

    if let Some(watch) = nav.get("watchEndpoint") {
        let vid = watch.get("videoId").and_then(|v| v.as_str()).unwrap_or("");
        if vid.is_empty() {
            return None;
        }
        let playlist_id = watch
            .get("playlistId")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let vtype = watch
            .pointer("/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let kind = if vtype == "MUSIC_VIDEO_TYPE_OMV" || vtype == "MUSIC_VIDEO_TYPE_UGC" {
            "video"
        } else {
            "song"
        };
        let (mut artist_name, artist_id, album_name, album_id) =
            extract_artist_and_album_from_runs(item.get("subtitle"));
        if artist_name.is_empty() {
            artist_name = artist_in_text(&subtitle);
        }
        return Some(json!({
            "id": vid,
            "title": title,
            "subtitle": subtitle,
            "kind": kind,
            "thumbnail": thumbnail,
            "artistId": artist_id,
            "artistName": artist_name,
            "albumId": album_id,
            "albumName": album_name,
            "duration": "",
            "durationSecs": Value::Null,
            "playlistId": playlist_id,
        }));
    }

    if let Some(browse) = nav.get("browseEndpoint") {
        let bid = browse
            .get("browseId")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if bid.is_empty() {
            return None;
        }
        let kind = classify_browse_kind(bid, nav)?;
        let (_, artist_id, _, _) = extract_artist_and_album_from_runs(item.get("subtitle"));
        return Some(json!({
            "id": bid,
            "title": title,
            "subtitle": subtitle,
            "kind": kind,
            "thumbnail": thumbnail,
            "artistId": artist_id,
        }));
    }

    None
}

fn parse_music_responsive_list_item(item: &Value) -> Option<Value> {
    let cols = item.get("flexColumns").and_then(|v| v.as_array())?;
    let title = cols
        .first()
        .map(|c| extract_runs_text(c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let sub_text_val = cols
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"));
    let subtitle = extract_runs_text(sub_text_val);
    let thumbnail = extract_last_thumbnail(item.get("thumbnail")).unwrap_or_default();

    if let Some(vid) = item
        .pointer("/playlistItemData/videoId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        let duration_str = item
            .get("fixedColumns")
            .and_then(|v| v.as_array())
            .and_then(|c| c.first())
            .map(|c| {
                extract_runs_text(c.pointer("/musicResponsiveListItemFixedColumnRenderer/text"))
            })
            .unwrap_or_default();
        let duration_secs = parse_duration_str(&duration_str);
        let (mut artist_name, artist_id, album_name, album_id) =
            extract_artist_and_album_from_runs(sub_text_val);
        if artist_name.is_empty() {
            artist_name = artist_in_text(&subtitle);
        }
        return Some(json!({
            "id": vid,
            "title": title,
            "subtitle": subtitle,
            "kind": "song",
            "thumbnail": thumbnail,
            "artistId": artist_id,
            "artistName": artist_name,
            "albumId": album_id,
            "albumName": album_name,
            "duration": if duration_str.is_empty() { format_duration_opt(duration_secs) } else { duration_str },
            "durationSecs": duration_secs,
        }));
    }

    if let Some(nav) = item.get("navigationEndpoint") {
        if let Some(bid) = nav
            .pointer("/browseEndpoint/browseId")
            .and_then(|v| v.as_str())
        {
            let kind = classify_browse_kind(bid, nav)?;
            return Some(json!({
                "id": bid,
                "title": title,
                "subtitle": subtitle,
                "kind": kind,
                "thumbnail": thumbnail,
            }));
        }
    }

    None
}

/// 25 entries each.
const LIBRARY_MAX_PAGES: usize = 40;

/// The places the like status has been in, the older one first.
const LIKE_FIELDS: &str = "playerOverlays.playerOverlayRenderer.actions.likeButtonRenderer(target,likeStatus),frameworkUpdates.entityBatchUpdate.mutations.payload.likeStatusEntity(key,likeStatus)";

fn parse_liked(v: &Value, video_id: &str) -> Option<bool> {
    let list = |at: &str| {
        v.pointer(at)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let button = list("/playerOverlays/playerOverlayRenderer/actions")
        .filter_map(|a| a.get("likeButtonRenderer"))
        .find(|b| b.pointer("/target/videoId").and_then(Value::as_str) == Some(video_id));
    let entity = || {
        list("/frameworkUpdates/entityBatchUpdate/mutations")
            .filter_map(|m| m.pointer("/payload/likeStatusEntity"))
            .find(|e| {
                e["key"]
                    .as_str()
                    .is_some_and(|k| entity_key_names(k, video_id))
            })
    };
    button
        .or_else(entity)?
        .get("likeStatus")?
        .as_str()
        .map(|s| s == "LIKE")
}

/// An entity's key is base64 with the video's id among other bytes.
fn entity_key_names(key: &str, video_id: &str) -> bool {
    use base64::Engine;
    let plain = key
        .replace("%3D", "")
        .replace("%2B", "+")
        .replace("%2F", "/")
        .replace('=', "")
        .replace('-', "+")
        .replace('_', "/");
    !video_id.is_empty()
        && base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(plain)
            .is_ok_and(|b| b.windows(video_id.len()).any(|w| w == video_id.as_bytes()))
}

fn collect_shelf_items(arr: &[Value]) -> Vec<Value> {
    let mut items = Vec::new();
    for entry in arr {
        if let Some(two) = entry.get("musicTwoRowItemRenderer") {
            if let Some(it) = parse_music_two_row_item(two) {
                items.push(it);
            }
        } else if let Some(list) = entry.get("musicResponsiveListItemRenderer") {
            if let Some(it) = parse_music_responsive_list_item(list) {
                items.push(it);
            }
        }
    }
    items
}

fn walk_shelves(val: &Value, sections: &mut Vec<Value>, continuation: &mut Option<String>) {
    match val {
        Value::Object(map) => {
            if continuation.is_none() {
                if let Some(tok) = val
                    .pointer("/nextContinuationData/continuation")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    *continuation = Some(tok.to_string());
                }
            }
            if let Some(shelf) = map.get("musicCarouselShelfRenderer") {
                let title = extract_runs_text(
                    shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title"),
                );
                let strapline = extract_runs_text(
                    shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer/strapline"),
                );
                if let Some(contents) = shelf.get("contents").and_then(|v| v.as_array()) {
                    let items = collect_shelf_items(contents);
                    if !items.is_empty() {
                        sections.push(
                            json!({ "title": title, "strapline": strapline, "items": items }),
                        );
                    }
                }
                return;
            }
            if let Some(shelf) = map.get("musicShelfRenderer") {
                let title = extract_runs_text(shelf.get("title"));
                if let Some(contents) = shelf.get("contents").and_then(|v| v.as_array()) {
                    let items = collect_shelf_items(contents);
                    if !items.is_empty() {
                        sections.push(json!({ "title": title, "items": items }));
                    }
                }
                if continuation.is_none() {
                    if let Some(tok) = shelf
                        .pointer("/continuations/0/nextContinuationData/continuation")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        *continuation = Some(tok.to_string());
                    }
                }
                return;
            }
            if let Some(grid) = map.get("gridRenderer") {
                let title = extract_runs_text(grid.pointer("/header/gridHeaderRenderer/title"));
                if let Some(contents) = grid.get("items").and_then(|v| v.as_array()) {
                    let items = collect_shelf_items(contents);
                    if !items.is_empty() {
                        sections.push(json!({ "title": title, "items": items }));
                    }
                }
                return;
            }
            // Later pages of a grid or a list come without the renderer around them.
            for (key, list) in [
                ("gridContinuation", "items"),
                ("musicShelfContinuation", "contents"),
                ("appendContinuationItemsAction", "continuationItems"),
            ] {
                if let Some(contents) = map
                    .get(key)
                    .and_then(|c| c.get(list))
                    .and_then(|v| v.as_array())
                {
                    let items = collect_shelf_items(contents);
                    if !items.is_empty() {
                        sections.push(json!({ "title": "", "items": items }));
                        return;
                    }
                }
            }
            for v in map.values() {
                walk_shelves(v, sections, continuation);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                walk_shelves(v, sections, continuation);
            }
        }
        _ => {}
    }
}

pub fn parse_shelves_from_browse(root: &Value) -> (Vec<Value>, Option<String>) {
    let mut sections = Vec::new();
    let mut continuation = None;
    walk_shelves(root, &mut sections, &mut continuation);
    (sections, continuation)
}

fn find_continuation_token(val: &Value) -> Option<String> {
    match val {
        Value::Object(map) => {
            if let Some(tok) = map
                .get("continuationItemRenderer")
                .and_then(|c| c.pointer("/continuationEndpoint/continuationCommand/token"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(tok.to_string());
            }
            if let Some(tok) = map
                .get("nextContinuationData")
                .and_then(|c| c.get("continuation"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(tok.to_string());
            }
            for v in map.values() {
                if let Some(tok) = find_continuation_token(v) {
                    return Some(tok);
                }
            }
            None
        }
        Value::Array(arr) => {
            for v in arr {
                if let Some(tok) = find_continuation_token(v) {
                    return Some(tok);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_video_id_from_list_item(r: &Value) -> String {
    if let Some(vid) = r
        .pointer("/playlistItemData/videoId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        return vid.to_string();
    }
    if let Some(cols) = r.get("flexColumns").and_then(|v| v.as_array()) {
        for col in cols {
            if let Some(runs) = col
                .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")
                .and_then(|v| v.as_array())
            {
                for run in runs {
                    if let Some(vid) = run
                        .pointer("/navigationEndpoint/watchEndpoint/videoId")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        return vid.to_string();
                    }
                }
            }
        }
    }
    if let Some(vid) = r
        .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/navigationEndpoint/watchEndpoint/videoId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        return vid.to_string();
    }
    String::new()
}

fn extract_history_delete_token(r: &Value) -> Option<String> {
    let menu = r.get("menu")?;
    let menu_obj = menu
        .get("musicMenuRenderer")
        .or_else(|| menu.get("menuRenderer"))
        .unwrap_or(menu);
    let items = menu_obj.get("items")?.as_array()?;
    for mi_raw in items {
        let mi = mi_raw
            .get("menuNavigationItemRenderer")
            .or_else(|| mi_raw.get("menuServiceItemRenderer"))
            .or_else(|| mi_raw.get("toggleMenuServiceItemRenderer"))
            .unwrap_or(mi_raw);
        let fb = mi
            .pointer("/serviceEndpoint/feedbackEndpoint")
            .or_else(|| mi.pointer("/defaultServiceEndpoint/feedbackEndpoint"));
        let Some(fb_obj) = fb else { continue };
        let Some(tok) = fb_obj
            .get("feedbackToken")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let icon = mi
            .pointer("/icon/iconType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let txt = extract_runs_text(mi.get("text"));
        let txt_lower = txt.to_lowercase();
        let fb_type = fb_obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if icon == "DELETE"
            || txt.contains("削除")
            || txt_lower.contains("remove")
            || fb_type == "HISTORY_DELETE"
        {
            return Some(tok.to_string());
        }
    }
    None
}

fn extract_set_video_id(r: &Value) -> Option<String> {
    if let Some(svid) = r
        .pointer("/playlistItemData/playlistSetVideoId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        return Some(svid.to_string());
    }
    let menu = r.get("menu")?;
    let menu_obj = menu
        .get("musicMenuRenderer")
        .or_else(|| menu.get("menuRenderer"))
        .unwrap_or(menu);
    let items = menu_obj.get("items")?.as_array()?;
    for mi_raw in items {
        let mi = mi_raw
            .get("menuServiceItemRenderer")
            .or_else(|| mi_raw.get("menuNavigationItemRenderer"))
            .unwrap_or(mi_raw);
        if let Some(actions) = mi
            .pointer("/serviceEndpoint/playlistEditEndpoint/actions")
            .and_then(|v| v.as_array())
        {
            for act in actions {
                if act.get("action").and_then(|v| v.as_str()) == Some("ACTION_REMOVE_VIDEO") {
                    if let Some(svid) = act
                        .get("setVideoId")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        return Some(svid.to_string());
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn parse_list_item_track(r: &Value) -> Option<Track> {
    let vid = extract_video_id_from_list_item(r);
    if vid.is_empty() {
        return None;
    }
    let cols = r.get("flexColumns").and_then(|v| v.as_array())?;
    let title = cols
        .first()
        .map(|c| extract_runs_text(c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }

    let mut artist_id: Option<String> = None;
    let mut artist_name = String::new();
    let mut album_id: Option<String> = None;
    let mut album_name: Option<String> = None;
    for col in cols {
        if let Some(runs) = col
            .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")
            .and_then(|v| v.as_array())
        {
            for run in runs {
                let bid = run
                    .pointer("/navigationEndpoint/browseEndpoint/browseId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let text = run.get("text").and_then(|v| v.as_str()).unwrap_or("");
                if bid.starts_with("UC") && artist_id.is_none() {
                    artist_id = Some(bid.to_string());
                    if text != "null" && !text.is_empty() {
                        artist_name = text.to_string();
                    }
                } else if bid.starts_with("MPRE") && album_id.is_none() {
                    album_id = Some(bid.to_string());
                    if text != "null" && !text.is_empty() {
                        album_name = Some(text.to_string());
                    }
                }
            }
        }
    }

    let raw_sub = cols
        .get(1)
        .map(|c| extract_runs_text(c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")))
        .unwrap_or_default();
    let fallback_artist = artist_in_text(&raw_sub);
    let artists = if !artist_name.is_empty() {
        vec![artist_name]
    } else if !fallback_artist.is_empty() {
        vec![fallback_artist]
    } else {
        Vec::new()
    };

    let duration_secs = r
        .get("fixedColumns")
        .and_then(|v| v.as_array())
        .and_then(|c| c.first())
        .map(|c| {
            extract_runs_text(
                c.pointer("/musicResponsiveListItemFixedColumnRenderer/text")
                    .or_else(|| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")),
            )
        })
        .and_then(|s| parse_duration_str(&s))
        .or_else(|| raw_sub.split(" • ").find_map(parse_duration_str));

    Some(Track {
        id: vid,
        title,
        artists,
        artist_id,
        album: album_name,
        album_id,
        duration_secs,
        thumbnail_url: extract_last_thumbnail(r.get("thumbnail")),
    })
}

fn parse_ytm_history_items(val: &Value, seen: &mut HashSet<String>, out: &mut Vec<YtmHistoryItem>) {
    match val {
        Value::Object(map) => {
            if let Some(r) = map.get("musicResponsiveListItemRenderer") {
                if let Some(track) = parse_list_item_track(r) {
                    let token = extract_history_delete_token(r);
                    if seen.insert(track.id.clone()) {
                        out.push(YtmHistoryItem {
                            track,
                            delete_tokens: token.into_iter().collect(),
                        });
                    } else if let Some(token) = token {
                        // Played on another day as well.
                        if let Some(there) = out.iter_mut().find(|i| i.track.id == track.id) {
                            if !there.delete_tokens.contains(&token) {
                                there.delete_tokens.push(token);
                            }
                        }
                    }
                }
            }
            for v in map.values() {
                parse_ytm_history_items(v, seen, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                parse_ytm_history_items(v, seen, out);
            }
        }
        _ => {}
    }
}

/// Adds the tracks of a playlist's later page and returns the token for the next one.
fn parse_playlist_rest(
    page: &Value,
    seen: &mut HashSet<String>,
    tracks: &mut Vec<YtmPlaylistTrack>,
) -> Option<String> {
    let part = find_first_object_by_key(page, "musicPlaylistShelfContinuation")
        .or_else(|| find_first_object_by_key(page, "appendContinuationItemsAction"))
        .unwrap_or(page);
    parse_playlist_tracks(part, seen, tracks);
    find_continuation_token(part)
}

fn collect_add_options(val: &Value, out: &mut Vec<Value>) {
    match val {
        Value::Object(map) => {
            if let Some(r) = map.get("playlistAddToOptionRenderer") {
                let id = r["playlistId"].as_str().unwrap_or("");
                let title = plain_text(&r["title"]);
                if !id.is_empty() && !title.is_empty() && !out.iter().any(|o| o["id"] == id) {
                    let has = match r["containsSelectedVideos"].as_str() {
                        Some("ALL") => json!(true),
                        Some("NONE" | "SOME") => json!(false),
                        _ => Value::Null,
                    };
                    let thumbnail = extract_last_thumbnail(Some(r)).unwrap_or_default();
                    out.push(
                        json!({ "id": id, "title": title, "kind": "playlist", "has": has,
                        "subtitle": plain_text(&r["shortBylineText"]), "thumbnail": thumbnail }),
                    );
                }
                return;
            }
            map.values().for_each(|v| collect_add_options(v, out));
        }
        Value::Array(arr) => arr.iter().for_each(|v| collect_add_options(v, out)),
        _ => {}
    }
}

fn plain_text(v: &Value) -> String {
    match v["simpleText"].as_str() {
        Some(t) => t.to_string(),
        None => extract_runs_text(Some(v)),
    }
}

/// The artist in a line such as "artist • album". On the home page the line may begin with what
/// kind of thing it is ("song • artist").
fn artist_in_text(line: &str) -> String {
    const KINDS: [&str; 6] = [
        "曲",
        "動画",
        "ビデオ",
        "ミュージック ビデオ",
        "Song",
        "Video",
    ];
    let mut parts = line
        .split(" • ")
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"));
    let first = parts.next().unwrap_or("");
    let artist = if KINDS.contains(&first) {
        parts.next().unwrap_or(first)
    } else {
        first
    };
    artist.to_string()
}

/// One place in a playlist: the same song can stand there twice.
fn entry_key(t: &YtmPlaylistTrack) -> String {
    t.set_video_id.clone().unwrap_or_else(|| t.track.id.clone())
}

fn parse_playlist_tracks(val: &Value, seen: &mut HashSet<String>, out: &mut Vec<YtmPlaylistTrack>) {
    match val {
        Value::Object(map) => {
            if let Some(r) = map.get("musicResponsiveListItemRenderer") {
                if let Some(track) = parse_list_item_track(r) {
                    let entry = YtmPlaylistTrack {
                        track,
                        set_video_id: extract_set_video_id(r),
                    };
                    if seen.insert(entry_key(&entry)) {
                        out.push(entry);
                    }
                }
            }
            for v in map.values() {
                parse_playlist_tracks(v, seen, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                parse_playlist_tracks(v, seen, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn find_first_object_by_key<'a>(val: &'a Value, key: &str) -> Option<&'a Value> {
    match val {
        Value::Object(map) => {
            if let Some(v) = map.get(key) {
                return Some(v);
            }
            for v in map.values() {
                if let Some(found) = find_first_object_by_key(v, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for v in arr {
                if let Some(found) = find_first_object_by_key(v, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn parse_playlist_header(root: &Value) -> (String, String, String, String, Option<bool>) {
    let editable = find_first_object_by_key(root, "musicEditablePlaylistDetailHeaderRenderer");
    let (header_obj, owned) = if let Some(ed) = editable {
        let inner = ed
            .pointer("/header/musicResponsiveHeaderRenderer")
            .or_else(|| ed.pointer("/header/musicDetailHeaderRenderer"))
            .or_else(|| ed.get("header"));
        (inner, Some(true))
    } else {
        let h = find_first_object_by_key(root, "musicResponsiveHeaderRenderer")
            .or_else(|| find_first_object_by_key(root, "musicDetailHeaderRenderer"));
        (h, None)
    };
    let Some(h) = header_obj else {
        return (
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            owned,
        );
    };
    let title = extract_runs_text(h.get("title"));
    let subtitle = extract_runs_text(h.get("subtitle"));
    let description = h
        .pointer("/description/musicDescriptionShelfRenderer/description")
        .or_else(|| h.get("description"))
        .map(|d| extract_runs_text(Some(d)))
        .unwrap_or_default();
    let thumbnail = extract_last_thumbnail(h.get("thumbnail")).unwrap_or_default();
    (title, subtitle, description, thumbnail, owned)
}

fn extract_automix_endpoint(val: &Value) -> Option<(String, Option<String>)> {
    match val {
        Value::Object(map) => {
            if let Some(ep) = map
                .get("automixPreviewVideoRenderer")
                .and_then(|a| {
                    a.pointer(
                        "/content/automixPlaylistVideoRenderer/navigationEndpoint/watchPlaylistEndpoint",
                    )
                })
            {
                let pl = ep.get("playlistId").and_then(|v| v.as_str()).unwrap_or("");
                if !pl.is_empty() {
                    let params = ep
                        .get("params")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string());
                    return Some((pl.to_string(), params));
                }
            }
            for v in map.values() {
                if let Some(found) = extract_automix_endpoint(v) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for v in arr {
                if let Some(found) = extract_automix_endpoint(v) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_playlist_panel_id(val: &Value) -> Option<String> {
    find_first_object_by_key(val, "playlistPanelRenderer")
        .and_then(|p| p.get("playlistId"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn collect_playlist_panel_tracks(val: &Value, out: &mut Vec<Track>) {
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("playlistPanelVideoRenderer") {
                let vid = item.get("videoId").and_then(|v| v.as_str()).unwrap_or("");
                let title = extract_runs_text(item.get("title"));
                let byline = item
                    .get("longBylineText")
                    .or_else(|| item.get("shortBylineText"));
                let (mut artist, artist_id, album_name, album_id) =
                    extract_artist_and_album_from_runs(byline);
                if artist.is_empty() {
                    // No browse endpoint on the byline runs: fall back to text.
                    let raw_artist = extract_runs_text(byline);
                    artist = artist_in_text(&raw_artist);
                }
                let duration_secs = parse_duration_str(&extract_runs_text(item.get("lengthText")));
                if !vid.is_empty() && !title.is_empty() && !out.iter().any(|t| t.id == vid) {
                    out.push(Track {
                        id: vid.to_string(),
                        title,
                        artists: if artist.is_empty() {
                            Vec::new()
                        } else {
                            vec![artist]
                        },
                        artist_id: (!artist_id.is_empty()).then_some(artist_id),
                        album: (!album_name.is_empty()).then_some(album_name),
                        album_id: (!album_id.is_empty()).then_some(album_id),
                        duration_secs,
                        thumbnail_url: extract_last_thumbnail(item.get("thumbnail")),
                    });
                }
            }
            for v in map.values() {
                collect_playlist_panel_tracks(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_playlist_panel_tracks(v, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netscape_cookie_parsing_httponly_and_sapisidhash() {
        let raw = "\
# Netscape HTTP Cookie File
.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSAPISID\tsecret_sapisid_val
#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-1PSID\tsecret_1psid_val
.google.com\tTRUE\t/\tTRUE\t1900000000\tSAPISID\tgoogle_shadow_val
.example.com\tTRUE\t/\tFALSE\t1900000000\tOTHER\tzzz
";
        let jar = CookieJar::parse_netscape(raw);
        assert!(jar.is_authenticated());
        assert_eq!(jar.sapisid(), Some("secret_sapisid_val"));
        assert_eq!(jar.youtube_cookies().len(), 2);
        assert_eq!(
            jar.cookie_header(),
            "SAPISID=secret_sapisid_val; __Secure-1PSID=secret_1psid_val"
        );

        let diag = jar.diagnostic();
        assert_eq!(diag.total_youtube_cookies, 2);
        assert_eq!(diag.http_only_count, 1);
        assert!(diag.has_sapisid);
        assert!(diag.has_secure_psid);
        assert!(diag.present_keys.contains(&"__Secure-1PSID".to_string()));
        let diag_str = format!("{:?}", diag);
        assert!(!diag_str.contains("secret_sapisid_val"));
        assert!(!diag_str.contains("secret_1psid_val"));

        // Round-trip Netscape serialization preserves #HttpOnly_
        let serialized = jar.to_netscape();
        assert!(serialized.contains("#HttpOnly_.youtube.com"));
        let reparsed = CookieJar::parse_netscape(&serialized);
        assert_eq!(reparsed.youtube_cookies().len(), 2);

        // Header paste parsing
        let pasted = CookieJar::parse_header("Cookie: SAPISID=abc; __Secure-1PAPISID=def");
        assert!(pasted.is_authenticated());
        assert_eq!(pasted.get_cookie_value("__Secure-1PAPISID"), Some("def"));

        let hash = compute_sapisidhash(
            "secret_sapisid_val",
            "https://music.youtube.com",
            1700000000,
        );
        assert!(hash.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(hash.len(), "SAPISIDHASH 1700000000_".len() + 40);
    }

    #[test]
    fn browse_shelves_and_playlist_panel_parsers_work() {
        let browse = json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "もう一度聴く" }] }
                                                }
                                            },
                                            "contents": [{
                                                "musicTwoRowItemRenderer": {
                                                    "title": { "runs": [{ "text": "Test Song" }] },
                                                    "subtitle": { "runs": [{ "text": "Test Artist" }] },
                                                    "navigationEndpoint": {
                                                        "watchEndpoint": { "videoId": "vid123" }
                                                    }
                                                }
                                            }, {
                                                "musicTwoRowItemRenderer": {
                                                    "title": { "runs": [{ "text": "高く評価した音楽" }] },
                                                    "subtitle": { "runs": [{ "text": "自動プレイリスト" }] },
                                                    "navigationEndpoint": {
                                                        "browseEndpoint": { "browseId": "VLLM" }
                                                    }
                                                }
                                            }]
                                        }
                                    }],
                                    "continuations": [{
                                        "nextContinuationData": { "continuation": "cont_tok_1" }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let (sections, cont) = parse_shelves_from_browse(&browse);
        assert_eq!(cont.as_deref(), Some("cont_tok_1"));
        assert_eq!(sections.len(), 1);
        let items = sections[0]["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["kind"], "song");
        assert_eq!(items[0]["id"], "vid123");
        assert_eq!(items[1]["kind"], "playlist");
        assert_eq!(items[1]["id"], "VLLM");

        let next_json = json!({
            "contents": {
                "singleColumnMusicWatchNextResultsRenderer": {
                    "tabbedRenderer": {
                        "watchNextTabbedResultsRenderer": {
                            "tabs": [{
                                "tabRenderer": {
                                    "content": {
                                        "musicQueueRenderer": {
                                            "content": {
                                                "playlistPanelRenderer": {
                                                    "contents": [{
                                                        "playlistPanelVideoRenderer": {
                                                            "videoId": "up1",
                                                            "title": { "runs": [{ "text": "Up Next Track" }] },
                                                            "longBylineText": { "runs": [{ "text": "Radio Artist • 2025" }] },
                                                            "lengthText": { "runs": [{ "text": "3:20" }] }
                                                        }
                                                    }]
                                                }
                                            }
                                        }
                                    }
                                }
                            }]
                        }
                    }
                }
            }
        });
        let mut tracks = Vec::new();
        collect_playlist_panel_tracks(&next_json, &mut tracks);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "up1");
        assert_eq!(tracks[0].artists, vec!["Radio Artist"]);
        assert_eq!(tracks[0].duration_secs, Some(200));
    }

    #[test]
    fn playlist_panel_tracks_extract_artist_and_album_browse_ids() {
        let next_json = json!({
            "contents": {
                "singleColumnMusicWatchNextResultsRenderer": {
                    "tabbedRenderer": {
                        "watchNextTabbedResultsRenderer": {
                            "tabs": [{
                                "tabRenderer": {
                                    "content": {
                                        "musicQueueRenderer": {
                                            "content": {
                                                "playlistPanelRenderer": {
                                                    "contents": [{
                                                        "playlistPanelVideoRenderer": {
                                                            "videoId": "cur1",
                                                            "title": { "runs": [{ "text": "Now Playing" }] },
                                                            "longBylineText": { "runs": [
                                                                {
                                                                    "text": "Real Artist",
                                                                    "navigationEndpoint": {
                                                                        "browseEndpoint": { "browseId": "UCreal123" }
                                                                    }
                                                                },
                                                                { "text": " • " },
                                                                {
                                                                    "text": "Real Album",
                                                                    "navigationEndpoint": {
                                                                        "browseEndpoint": { "browseId": "MPREb_album789" }
                                                                    }
                                                                }
                                                            ] },
                                                            "lengthText": { "runs": [{ "text": "3:00" }] }
                                                        }
                                                    }]
                                                }
                                            }
                                        }
                                    }
                                }
                            }]
                        }
                    }
                }
            }
        });
        let mut tracks = Vec::new();
        collect_playlist_panel_tracks(&next_json, &mut tracks);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].artists, vec!["Real Artist"]);
        assert_eq!(tracks[0].artist_id.as_deref(), Some("UCreal123"));
        assert_eq!(tracks[0].album.as_deref(), Some("Real Album"));
        assert_eq!(tracks[0].album_id.as_deref(), Some("MPREb_album789"));
    }

    #[test]
    fn shelf_tracks_extract_artist_and_album_browse_ids() {
        let shelf_json = json!({
            "musicShelfRenderer": {
                "contents": [{
                    "musicResponsiveListItemRenderer": {
                        "playlistItemData": { "videoId": "shelfvid1" },
                        "flexColumns": [
                            {
                                "musicResponsiveListItemFlexColumnRenderer": {
                                    "text": { "runs": [{ "text": "Shelf Song" }] }
                                }
                            },
                            {
                                "musicResponsiveListItemFlexColumnRenderer": {
                                    "text": { "runs": [
                                        {
                                            "text": "Shelf Artist",
                                            "navigationEndpoint": {
                                                "browseEndpoint": { "browseId": "UCshelfartist" }
                                            }
                                        },
                                        { "text": " • " },
                                        {
                                            "text": "Shelf Album",
                                            "navigationEndpoint": {
                                                "browseEndpoint": { "browseId": "MPREb_shelfalbum" }
                                            }
                                        }
                                    ] }
                                }
                            }
                        ],
                        "fixedColumns": [{
                            "musicResponsiveListItemFixedColumnRenderer": {
                                "text": { "runs": [{ "text": "3:21" }] }
                            }
                        }]
                    }
                }]
            }
        });
        let mut tracks = Vec::new();
        collect_tracks_from_json(&shelf_json, &mut tracks);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "shelfvid1");
        assert_eq!(tracks[0].artists, vec!["Shelf Artist"]);
        assert_eq!(tracks[0].artist_id.as_deref(), Some("UCshelfartist"));
        assert_eq!(tracks[0].album.as_deref(), Some("Shelf Album"));
        assert_eq!(tracks[0].album_id.as_deref(), Some("MPREb_shelfalbum"));
        assert_eq!(tracks[0].duration_secs, Some(201));
    }

    #[test]
    fn history_parser_extracts_metadata_and_delete_token() {
        let history_json = json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "playlistItemData": { "videoId": "abc12345678" },
                                                    "flexColumns": [
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": {
                                                                    "runs": [{
                                                                        "text": "History Song",
                                                                        "navigationEndpoint": { "watchEndpoint": { "videoId": "abc12345678" } }
                                                                    }]
                                                                }
                                                            }
                                                        },
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": {
                                                                    "runs": [
                                                                        {
                                                                            "text": "Some Artist",
                                                                            "navigationEndpoint": { "browseEndpoint": { "browseId": "UCartist123" } }
                                                                        },
                                                                        { "text": " • " },
                                                                        {
                                                                            "text": "Some Album",
                                                                            "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREalbum456" } }
                                                                        }
                                                                    ]
                                                                }
                                                            }
                                                        }
                                                    ],
                                                    "fixedColumns": [{
                                                        "musicResponsiveListItemFixedColumnRenderer": {
                                                            "text": { "runs": [{ "text": "4:05" }] }
                                                        }
                                                    }],
                                                    "menu": {
                                                        "menuRenderer": {
                                                            "items": [{
                                                                "menuServiceItemRenderer": {
                                                                    "icon": { "iconType": "DELETE" },
                                                                    "text": { "runs": [{ "text": "再生履歴から削除" }] },
                                                                    "serviceEndpoint": {
                                                                        "feedbackEndpoint": {
                                                                            "feedbackToken": "fb_del_tok_123"
                                                                        }
                                                                    }
                                                                }
                                                            }]
                                                        }
                                                    }
                                                }
                                            }]
                                        }
                                    }, {
                                        "continuationItemRenderer": {
                                            "continuationEndpoint": {
                                                "continuationCommand": { "token": "hist_cont_2" }
                                            }
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        parse_ytm_history_items(&history_json, &mut seen, &mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].track.id, "abc12345678");
        assert_eq!(items[0].track.title, "History Song");
        assert_eq!(items[0].track.artists, vec!["Some Artist"]);
        assert_eq!(items[0].track.artist_id.as_deref(), Some("UCartist123"));
        assert_eq!(items[0].track.album.as_deref(), Some("Some Album"));
        assert_eq!(items[0].track.album_id.as_deref(), Some("MPREalbum456"));
        assert_eq!(items[0].track.duration_secs, Some(245));
        assert_eq!(items[0].delete_tokens, ["fb_del_tok_123"]);
        // The same song on another day, with a token of its own: one row, and both go.
        let other_day = history_json.to_string().replace("fb_del_tok_123", "fb_del_tok_456");
        let other_day: Value = serde_json::from_str(&other_day).unwrap();
        parse_ytm_history_items(&other_day, &mut seen, &mut items);
        parse_ytm_history_items(&other_day, &mut seen, &mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].delete_tokens, ["fb_del_tok_123", "fb_del_tok_456"]);
        assert_eq!(
            find_continuation_token(&history_json).as_deref(),
            Some("hist_cont_2")
        );
    }

    #[test]
    fn automix_endpoint_and_stats_urls_match_spec() {
        let next_json = json!({
            "automixPreviewVideoRenderer": {
                "content": {
                    "automixPlaylistVideoRenderer": {
                        "navigationEndpoint": {
                            "watchPlaylistEndpoint": {
                                "playlistId": "RDAMVMxyz12345678",
                                "params": "wAEB"
                            }
                        }
                    }
                }
            }
        });
        assert_eq!(
            extract_automix_endpoint(&next_json),
            Some(("RDAMVMxyz12345678".to_string(), Some("wAEB".to_string())))
        );

        let pb_url = build_playback_stats_url(
            "https://s.youtube.com/api/stats/playback?cl=123",
            "0123456789abcdef",
            "xyz12345678",
            1.25,
            210.0,
            0.75,
            false,
        )
        .unwrap();
        assert!(pb_url.starts_with("https://music.youtube.com/api/stats/playback?"));
        assert!(pb_url.contains("c=WEB_REMIX"));
        assert!(pb_url.contains("cpn=0123456789abcdef"));
        assert!(pb_url.contains("cmt=1.250"));
        assert!(pb_url.contains("volume=75"));
        assert!(pb_url.contains("len=210.000"));

        let wt_url = build_watchtime_stats_url(
            "https://www.youtube.com/api/stats/watchtime?cl=123",
            "0123456789abcdef",
            "xyz12345678",
            5.0,
            10.5,
            10.5,
            10.8,
            210.0,
            "paused",
            true,
        )
        .unwrap();
        assert!(wt_url.starts_with("https://music.youtube.com/api/stats/watchtime?"));
        assert!(wt_url.contains("st=5.000"));
        assert!(wt_url.contains("et=10.500"));
        assert!(wt_url.contains("state=paused"));
        assert!(wt_url.contains("final=1"));
    }

    /// Needs the network: the field list leaves out nothing of a later playlist page.
    #[tokio::test]
    #[ignore]
    async fn the_rest_field_list_covers_the_page() {
        let y = crate::YtmClient::new().unwrap();
        let body = json!({ "browseId": "VLPLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI" });
        let first = y
            .post_guest_in("browse", body, "", ("ja", "JP"))
            .await
            .unwrap();
        let token = find_continuation_token(&first).expect("more than one page");
        let mut read = Vec::new();
        for fields in [None, Some(PLAYLIST_REST_FIELDS)] {
            let body = json!({ "continuation": token });
            let page = y
                .post_guest_fields("browse", body, "", ("ja", "JP"), fields)
                .await
                .unwrap();
            let mut tracks = Vec::new();
            let next = parse_playlist_rest(&page, &mut HashSet::new(), &mut tracks);
            println!("{} bytes, {} tracks", page.to_string().len(), tracks.len());
            assert!(!tracks.is_empty());
            read.push(format!("{tracks:?} {}", next.is_some()));
        }
        assert_eq!(read[0], read[1]);
    }

    #[test]
    fn like_status_is_read_for_the_right_song() {
        let v = json!({ "playerOverlays": { "playerOverlayRenderer": { "actions": [
            { "likeButtonRenderer": { "target": { "videoId": "a" }, "likeStatus": "LIKE" } }
        ] } } });
        assert_eq!(parse_liked(&v, "a"), Some(true));
        assert_eq!(parse_liked(&v, "b"), None);
        assert_eq!(parse_liked(&json!({}), "a"), None);
        use base64::Engine;
        let key = base64::engine::general_purpose::URL_SAFE
            .encode(b"\x12\x0bYK7MEcvpHnA \x3e(\x01")
            .replace('=', "%3D");
        let entity = |s: &str| {
            json!({ "frameworkUpdates": { "entityBatchUpdate": { "mutations": [
            { "payload": { "likeStatusEntity": { "key": key, "likeStatus": s } } } ] } } })
        };
        assert_eq!(parse_liked(&entity("LIKE"), "YK7MEcvpHnA"), Some(true));
        assert_eq!(
            parse_liked(&entity("INDIFFERENT"), "YK7MEcvpHnA"),
            Some(false)
        );
        assert_eq!(parse_liked(&entity("LIKE"), "HdjrIrRDhic"), None);
    }

    #[test]
    fn later_library_pages_are_read() {
        let item = |id: &str| {
            json!({ "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": id }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": id } }
            } })
        };
        let first = json!({ "contents": { "gridRenderer": {
            "items": [item("VLPLaaa")],
            "continuations": [{ "nextContinuationData": { "continuation": "t1" } }]
        } } });
        assert_eq!(find_continuation_token(&first).as_deref(), Some("t1"));
        assert_eq!(parse_shelves_from_browse(&first).0.len(), 1);
        let next = json!({ "continuationContents": { "gridContinuation": {
            "items": [item("VLPLbbb"), item("VLPLccc")]
        } } });
        let (sections, _) = parse_shelves_from_browse(&next);
        assert_eq!(sections[0]["items"].as_array().unwrap().len(), 2);
        assert_eq!(find_continuation_token(&next), None);
    }

    #[test]
    fn playlists_to_add_to_say_whether_they_have_the_song() {
        let option = |id: &str, has: Option<&str>| {
            json!({ "playlistAddToOptionRenderer": { "playlistId": id,
                "title": { "runs": [{ "text": id }] }, "containsSelectedVideos": has } })
        };
        let v = json!({ "contents": [{ "addToPlaylistRenderer": { "playlists": [
            option("PL1", Some("ALL")), option("PL2", Some("NONE")), option("PL3", None),
            option("PL1", Some("ALL"))
        ] } }] });
        let mut out = Vec::new();
        collect_add_options(&v, &mut out);
        let has: Vec<_> = out.iter().map(|o| o["has"].as_bool()).collect();
        assert_eq!(has, [Some(true), Some(false), None]);
        assert_eq!(out[0]["title"], "PL1");
    }

    #[test]
    fn the_kind_is_not_the_artist() {
        assert_eq!(artist_in_text("曲 • いよわ"), "いよわ");
        assert_eq!(artist_in_text("sanoma • 2.6万回視聴"), "sanoma");
        assert_eq!(artist_in_text("曲"), "曲");
        assert_eq!(artist_in_text(""), "");
    }

    #[test]
    fn a_song_can_stand_in_a_playlist_twice() {
        let row = |video: &str, set: &str| {
            json!({ "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": video, "playlistSetVideoId": set },
                "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{
                    "text": "Song", "navigationEndpoint": { "watchEndpoint": { "videoId": video } }
                }] } } }]
            } })
        };
        let page = json!([
            row("abc12345678", "A"),
            row("abc12345678", "B"),
            row("abc12345678", "A")
        ]);
        let mut out = Vec::new();
        parse_playlist_tracks(&page, &mut HashSet::new(), &mut out);
        let sets: Vec<_> = out
            .iter()
            .filter_map(|t| t.set_video_id.as_deref())
            .collect();
        assert_eq!(sets, ["A", "B"]);
    }
}
