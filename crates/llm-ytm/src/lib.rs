mod album;
mod artist;
pub mod cookies;
mod covers;
pub mod download;
pub mod guest;
mod lyrics;
pub mod search_staged;
mod song_name;
pub mod sponsorblock;
mod suggest;
mod visitor;

use std::collections::{HashMap, HashSet};
use std::env;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use llm_core::{
    parse_lrc, AlbumDetail, AlbumSummary, ArtistDetail, ArtistSummary, AudioSourceResolver,
    HomeFeed, LyricsData, PlaylistDetail, PlaylistSummary, ResolvedAudioStream, SearchFilter,
    SearchGroups, SearchResultItem, SearchResults, StreamQuality, Track, DATA_SAVER_MAX_BPS,
};
use rustypipe::client::RustyPipe;
use rustypipe::model::richtext::ToPlaintext;
use rustypipe::model::{
    AlbumItem, AlbumType, ArtistItem, MusicItem, MusicPlaylistItem, Thumbnail, TrackItem,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct YtDlpFormat {
    url: Option<String>,
    acodec: Option<String>,
    ext: Option<String>,
    abr: Option<f64>,
    tbr: Option<f64>,
    filesize: Option<u64>,
    protocol: Option<String>,
    http_headers: Option<HashMap<String, String>>,
}

#[derive(Deserialize)]
struct YtDlpOutput {
    url: Option<String>,
    acodec: Option<String>,
    ext: Option<String>,
    abr: Option<f64>,
    tbr: Option<f64>,
    duration: Option<f64>,
    filesize: Option<u64>,
    protocol: Option<String>,
    http_headers: Option<HashMap<String, String>>,
    requested_formats: Option<Vec<YtDlpFormat>>,
}

/// Per-attempt timeout for one `yt-dlp` URL resolution run.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(20);

/// Runs `cmd` capturing stdout/stderr, killing it once `timeout` elapses.
///
/// Returns `Err` on spawn failure or timeout so callers can apply their
/// existing fallback/retry logic instead of blocking forever on a hung child.
pub(crate) fn output_with_timeout(cmd: &mut Command, timeout: Duration) -> Result<Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;

    let out_thread = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let err_thread = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = out_thread {
                        let _ = h.join();
                    }
                    if let Some(h) = err_thread {
                        let _ = h.join();
                    }
                    return Err(format!("command timed out after {timeout:?}"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e.to_string()),
        }
    };

    let stdout = out_thread
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = err_thread
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Resolves a bundled helper binary (`yt-dlp`, `ffmpeg`) next to the executable
/// across Windows, macOS, and Linux Tauri bundle layouts, falling back to `PATH`.
pub fn resolve_bundled_tool(name: &str) -> PathBuf {
    let bin_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let candidates = [
                exe_dir.join("resources").join("yt-dlp").join(&bin_name),
                exe_dir.join("yt-dlp").join(&bin_name),
                exe_dir
                    .join("../Resources/resources/yt-dlp")
                    .join(&bin_name),
                exe_dir.join("../Resources/yt-dlp").join(&bin_name),
                exe_dir
                    .join("../lib/Lunar Light Music/resources/yt-dlp")
                    .join(&bin_name),
                exe_dir
                    .join("../lib/lunar-light-music-tauri/resources/yt-dlp")
                    .join(&bin_name),
            ];
            for candidate in candidates {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }

    PathBuf::from(name)
}

/// Default `AudioSourceResolver` using on-demand `yt-dlp` JSON extraction.
#[derive(Debug, Default, Clone)]
pub struct YtDlpResolver {
    cookie_path: std::sync::Arc<std::sync::RwLock<Option<PathBuf>>>,
}

impl YtDlpResolver {
    pub fn with_cookies(cookie_path: Option<PathBuf>) -> Self {
        Self {
            cookie_path: std::sync::Arc::new(std::sync::RwLock::new(cookie_path)),
        }
    }

    pub fn set_cookie_path(&self, cookie_path: Option<PathBuf>) {
        if let Ok(mut w) = self.cookie_path.write() {
            *w = cookie_path;
        }
    }

    fn current_cookie_path(&self) -> Option<PathBuf> {
        self.cookie_path.read().ok().and_then(|r| r.clone())
    }
}

impl YtDlpResolver {
    fn resolve_inner(
        &self,
        video_id: &str,
        prefer_aac: bool,
        prefer_unauthenticated: bool,
    ) -> Result<ResolvedAudioStream, String> {
        let format_sel = if prefer_aac {
            "bestaudio[acodec^=mp4a][protocol=https]/bestaudio[ext=m4a][protocol=https]/bestaudio[protocol=https]/bestaudio[protocol!*=m3u8]"
        } else {
            "bestaudio[acodec=opus][protocol=https]/bestaudio[ext=webm][protocol=https]/bestaudio[protocol=https]/bestaudio[protocol!*=m3u8]"
        };
        let watch_url = format!("https://music.youtube.com/watch?v={}", video_id);
        let cookie_path = self.current_cookie_path();
        let has_cookies = cookie_path.as_ref().is_some_and(|p| p.exists());

        let run_ytdlp = |with_cookies: bool, prefer_visionos: bool| {
            let mut cmd = Command::new(resolve_bundled_tool("yt-dlp"));
            if prefer_visionos {
                cmd.args([
                    "--no-js-runtimes",
                    "--extractor-args",
                    "youtube:player_client=visionos",
                ]);
            } else {
                cmd.args([
                    "--js-runtimes",
                    "deno",
                    "--js-runtimes",
                    "node",
                    "--js-runtimes",
                    "bun",
                    "--js-runtimes",
                    "quickjs",
                    "--extractor-args",
                    "youtube:player_client=visionos,default",
                ]);
            }
            cmd.args(["-f", format_sel, "--no-playlist", "-j"]);
            if with_cookies {
                if let Some(ref cp) = cookie_path {
                    if cp.exists() {
                        cmd.args(["--cookies", &cp.to_string_lossy()]);
                    }
                }
            }
            cmd.arg(&watch_url);
            output_with_timeout(&mut cmd, RESOLVE_TIMEOUT)
        };

        let (first_with_cookies, first_visionos, second_with_cookies, second_visionos) =
            if prefer_unauthenticated {
                (false, true, has_cookies, false)
            } else {
                (has_cookies, false, false, true)
            };

        let mut output = match run_ytdlp(first_with_cookies, first_visionos) {
            Ok(o) => o,
            Err(e) => match run_ytdlp(second_with_cookies, second_visionos) {
                Ok(o) => o,
                Err(_) => return Err(format!("Failed to execute yt-dlp: {}", e)),
            },
        };
        if !output.status.success() {
            if let Ok(fallback) = run_ytdlp(second_with_cookies, second_visionos) {
                output = fallback;
            }
        }

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "yt-dlp failed ({}): {}",
                output.status,
                stderr.trim()
            ));
        }

        let parsed: YtDlpOutput = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("Failed to parse yt-dlp JSON: {}", e))?;
        let fallback_fmt = parsed
            .requested_formats
            .as_ref()
            .and_then(|fmts| fmts.last());

        let url = parsed
            .url
            .or_else(|| fallback_fmt.and_then(|f| f.url.clone()))
            .ok_or_else(|| "yt-dlp JSON did not contain a stream url".to_string())?;
        let protocol = parsed
            .protocol
            .or_else(|| fallback_fmt.and_then(|f| f.protocol.clone()))
            .unwrap_or_default();

        let protocol_lower = protocol.to_ascii_lowercase();
        if protocol_lower.contains("m3u8")
            || protocol_lower.contains("dash")
            || url.split('?').next().unwrap_or("").ends_with(".m3u8")
        {
            return Err(format!(
                "yt-dlp returned non-direct manifest (protocol={}): {}",
                protocol, url
            ));
        }

        let acodec = parsed
            .acodec
            .or_else(|| fallback_fmt.and_then(|f| f.acodec.clone()))
            .unwrap_or_else(|| "unknown".to_string());
        let ext = parsed
            .ext
            .or_else(|| fallback_fmt.and_then(|f| f.ext.clone()))
            .unwrap_or_else(|| "webm".to_string());
        let bitrate_kbps = parsed
            .abr
            .or(parsed.tbr)
            .or_else(|| fallback_fmt.and_then(|f| f.abr.or(f.tbr)))
            .unwrap_or(0.0);
        let size = parsed
            .filesize
            .or_else(|| fallback_fmt.and_then(|f| f.filesize));
        let raw_headers = parsed
            .http_headers
            .or_else(|| fallback_fmt.and_then(|f| f.http_headers.clone()))
            .unwrap_or_default();

        let headers = raw_headers
            .into_iter()
            .filter(|(k, _)| {
                let lower = k.to_ascii_lowercase();
                lower != "accept-encoding" && lower != "range"
            })
            .collect();

        let is_opus = acodec.to_ascii_lowercase().contains("opus");
        let ext_hint = match ext.to_ascii_lowercase().as_str() {
            "webm" => "webm".to_string(),
            "m4a" | "mp4" => "mp4".to_string(),
            _ if is_opus => "webm".to_string(),
            _ => "mp4".to_string(),
        };
        let codec_label = format!("{} ({}, {:.0} kbps)", acodec, ext, bitrate_kbps);

        let duration_secs = parsed
            .duration
            .filter(|d| *d > 0.0)
            .map(|d| d.round() as u64);

        Ok(ResolvedAudioStream {
            url,
            is_opus,
            ext_hint,
            codec_label,
            size,
            headers,
            source_label: "yt-dlp".to_string(),
            duration_secs,
        })
    }
}

impl AudioSourceResolver for YtDlpResolver {
    fn resolve(
        &self,
        video_id: &str,
        prefer_aac: bool,
        _quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        self.resolve_inner(video_id, prefer_aac, true)
    }

    fn resolve_for_retry(
        &self,
        video_id: &str,
        prefer_aac: bool,
        _quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        self.resolve_inner(video_id, prefer_aac, true)
    }

    fn set_cookie_path(&self, path: Option<PathBuf>) {
        YtDlpResolver::set_cookie_path(self, path);
    }
}

/// Pure-Rust `AudioSourceResolver` backed by direct InnerTube player requests
/// (`IOS` -> `ANDROID_VR`) with `rustypipe` as a fallback.
/// Intended for mobile targets (Android/iOS) where bundling `yt-dlp` is not viable.
pub struct RustyPipeResolver {
    rt: tokio::runtime::Handle,
    rp: RustyPipe,
    http: reqwest::Client,
    visitor_data: std::sync::Mutex<Option<(String, Instant)>>,
    /// Held while visitor data is fetched, so concurrent resolves share one request.
    visitor_fetch: std::sync::Mutex<()>,
}

#[derive(Clone, Copy)]
struct InnerTubeClientCfg {
    label: &'static str,
    client_name: &'static str,
    client_id: &'static str,
    client_version: &'static str,
    user_agent: &'static str,
    device_make: &'static str,
    device_model: &'static str,
    os_name: &'static str,
    os_version: &'static str,
    android_sdk_version: Option<u32>,
}

const INNERTUBE_VISIONOS_CLIENT: InnerTubeClientCfg = InnerTubeClientCfg {
    label: "innertube-visionos",
    client_name: "VISIONOS",
    client_id: "101",
    client_version: "1.02",
    user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
    device_make: "Apple",
    device_model: "RealityDevice17,1",
    os_name: "visionOS",
    os_version: "26.5.23O471",
    android_sdk_version: None,
};

const INNERTUBE_IOS_CLIENT: InnerTubeClientCfg = InnerTubeClientCfg {
    label: "innertube-ios",
    client_name: "IOS",
    client_id: "5",
    client_version: "20.10.4",
    user_agent: "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
    device_make: "Apple",
    device_model: "iPhone16,2",
    os_name: "iPhone",
    os_version: "18.3.2.22D82",
    android_sdk_version: None,
};

const INNERTUBE_ANDROID_VR_CLIENT: InnerTubeClientCfg = InnerTubeClientCfg {
    label: "innertube-android-vr",
    client_name: "ANDROID_VR",
    client_id: "28",
    client_version: "1.65.10",
    user_agent: "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
    device_make: "Oculus",
    device_model: "Quest 3",
    os_name: "Android",
    os_version: "12L",
    android_sdk_version: Some(32),
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerTubeAudioFormat {
    pub url: String,
    pub mime_type: String,
    pub is_opus: bool,
    pub is_aac: bool,
    pub bitrate: u64,
    pub average_bitrate: u64,
    pub size: Option<u64>,
    pub duration_ms: Option<u64>,
}

fn parse_u64_json(v: Option<&serde_json::Value>) -> Option<u64> {
    match v {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.parse::<u64>().ok(),
        _ => None,
    }
}

/// Selects the best direct-URL audio format from a YouTube InnerTube `/player` JSON payload.
/// Opus, AAC, bits per second.
type StreamInfo = (bool, bool, u64);

/// Picks a stream by codec preference and quality.
fn pick_audio_stream<'a, T>(
    streams: &'a [T],
    prefer_aac: bool,
    quality: StreamQuality,
    info: impl Fn(&T) -> StreamInfo,
) -> Option<&'a T> {
    let bps = |s: &&T| info(s).2;
    let best_within = |max_bps: u64| {
        let best_of = |want: fn(StreamInfo) -> bool| {
            streams
                .iter()
                .filter(|s| want(info(s)) && bps(s) <= max_bps)
                .max_by_key(bps)
        };
        let (first, second): (fn(StreamInfo) -> bool, fn(StreamInfo) -> bool) = if prefer_aac {
            (|i| i.1, |i| i.0)
        } else {
            (|i| i.0, |i| i.1)
        };
        best_of(first)
            .or_else(|| best_of(second))
            .or_else(|| best_of(|_| true))
    };
    match quality {
        StreamQuality::High => best_within(u64::MAX),
        // Nothing small enough: the smallest there is.
        StreamQuality::DataSaver => {
            best_within(DATA_SAVER_MAX_BPS).or_else(|| streams.iter().min_by_key(bps))
        }
    }
}

pub fn select_innertube_audio_format(
    payload: &serde_json::Value,
    prefer_aac: bool,
    quality: StreamQuality,
) -> Option<InnerTubeAudioFormat> {
    let formats = payload
        .get("streamingData")?
        .get("adaptiveFormats")?
        .as_array()?;

    let candidates: Vec<InnerTubeAudioFormat> = formats
        .iter()
        .filter_map(|f| {
            let mime = f.get("mimeType")?.as_str()?;
            let mime_lower = mime.to_ascii_lowercase();
            if !mime_lower.starts_with("audio/") {
                return None;
            }
            let url = f.get("url")?.as_str()?.trim();
            if url.is_empty() {
                return None;
            }
            let is_opus = mime_lower.contains("opus");
            let is_aac = mime_lower.contains("mp4a") || mime_lower.contains("aac");
            let bitrate = parse_u64_json(f.get("bitrate")).unwrap_or(0);
            let average_bitrate = parse_u64_json(f.get("averageBitrate")).unwrap_or(0);
            let size = parse_u64_json(f.get("contentLength")).filter(|&n| n > 0);
            let duration_ms = parse_u64_json(f.get("approxDurationMs")).filter(|&n| n > 0);
            Some(InnerTubeAudioFormat {
                url: url.to_string(),
                mime_type: mime.to_string(),
                is_opus,
                is_aac,
                bitrate,
                average_bitrate,
                size,
                duration_ms,
            })
        })
        .collect();

    pick_audio_stream(&candidates, prefer_aac, quality, |f| {
        let bps = if f.average_bitrate > 0 {
            f.average_bitrate
        } else {
            f.bitrate
        };
        (f.is_opus, f.is_aac, bps)
    })
    .cloned()
}

const VISITOR_DATA_TTL: Duration = Duration::from_secs(30 * 60);

async fn fetch_visitor_data(http: &reqwest::Client) -> Option<String> {
    let body = serde_json::json!({
        "context": {
            "client": {
                "clientName": "WEB",
                "clientVersion": "2.20260101.00.00",
            }
        }
    });
    let resp = http
        .post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
        .timeout(RESOLVER_REQUEST_TIMEOUT)
        .header("User-Agent", "Mozilla/5.0")
        .json(&body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let payload: serde_json::Value = resp.json().await.ok()?;
    payload
        .get("responseContext")
        .and_then(|rc| rc.get("visitorData"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Picks a tiny Range probe offset past YouTube's 512 KiB / 1 MiB PO-token
/// enforcement boundary when `content_length` is known, so poisoned
/// `visitorData` buckets are rejected during stream resolution instead of
/// failing mid-playback with HTTP 403.
fn select_stream_probe_range(content_length: Option<u64>) -> String {
    match content_length {
        Some(size) if size > 524_288 => {
            let start = ((size * 3) / 4).max(524_288).min(size - 1);
            let end = (start + 1023).min(size - 1);
            format!("bytes={start}-{end}")
        }
        _ => "bytes=0-16383".to_string(),
    }
}

async fn resolve_via_innertube_client(
    http: &reqwest::Client,
    video_id: &str,
    prefer_aac: bool,
    quality: StreamQuality,
    cfg: InnerTubeClientCfg,
    visitor_data: Option<&str>,
) -> Result<ResolvedAudioStream, String> {
    let mut client = serde_json::json!({
        "clientName": cfg.client_name,
        "clientVersion": cfg.client_version,
        "deviceMake": cfg.device_make,
        "deviceModel": cfg.device_model,
        "osName": cfg.os_name,
        "osVersion": cfg.os_version,
        "hl": "en",
        "gl": "US",
    });
    if let Some(sdk) = cfg.android_sdk_version {
        client["androidSdkVersion"] = serde_json::json!(sdk);
    }
    if let Some(vd) = visitor_data {
        client["visitorData"] = serde_json::json!(vd);
    }
    let body = serde_json::json!({
        "videoId": video_id,
        "context": { "client": client },
        "contentCheckOk": true,
        "racyCheckOk": true,
    });

    let mut req = http
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .timeout(RESOLVER_REQUEST_TIMEOUT)
        .header("User-Agent", cfg.user_agent)
        .header("X-YouTube-Client-Name", cfg.client_id)
        .header("X-YouTube-Client-Version", cfg.client_version)
        .json(&body);
    if let Some(vd) = visitor_data {
        req = req.header("X-Goog-Visitor-Id", vd);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("{} request failed: {e}", cfg.label))?;

    if !resp.status().is_success() {
        return Err(format!("{} HTTP {}", cfg.label, resp.status()));
    }

    let payload: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("{} JSON decode failed: {e}", cfg.label))?;

    if let Some(status) = payload
        .get("playabilityStatus")
        .and_then(|ps| ps.get("status"))
        .and_then(|s| s.as_str())
    {
        if status != "OK" {
            let reason = payload
                .get("playabilityStatus")
                .and_then(|ps| ps.get("reason"))
                .and_then(|r| r.as_str())
                .unwrap_or("unknown");
            return Err(format!("{} unplayable ({status}: {reason})", cfg.label));
        }
    }

    let fmt = select_innertube_audio_format(&payload, prefer_aac, quality)
        .ok_or_else(|| format!("{} returned no direct audio URLs", cfg.label))?;

    let probe_range = select_stream_probe_range(fmt.size);
    let probe = http
        .get(&fmt.url)
        .timeout(RESOLVER_REQUEST_TIMEOUT)
        .header("User-Agent", cfg.user_agent)
        .header("Range", probe_range)
        .send()
        .await
        .map_err(|e| format!("{} stream probe failed: {e}", cfg.label))?;
    if !probe.status().is_success() {
        return Err(format!(
            "{} stream probe failed: HTTP {}",
            cfg.label,
            probe.status()
        ));
    }
    // Read the (tiny) body to its end: only then does the connection go back to
    // the pool, where the download of this same stream picks it up.
    let _ = probe.bytes().await;

    let mime_lower = fmt.mime_type.to_ascii_lowercase();
    let ext_hint = if mime_lower.contains("webm") || fmt.is_opus {
        "webm".to_string()
    } else {
        "m4a".to_string()
    };
    let codec_name = if fmt.is_opus {
        "opus"
    } else if fmt.is_aac {
        "mp4a"
    } else {
        "audio"
    };
    let bitrate_kbps = (if fmt.average_bitrate > 0 {
        fmt.average_bitrate
    } else {
        fmt.bitrate
    }) as f64
        / 1000.0;
    let codec_label = format!("{} ({}, {:.0} kbps)", codec_name, ext_hint, bitrate_kbps);
    let duration_secs = fmt.duration_ms.map(|d| (d + 500) / 1000);

    eprintln!(
        "[android-resolver] resolved {video_id} via {} ({codec_label})",
        cfg.label
    );

    Ok(ResolvedAudioStream {
        url: fmt.url,
        is_opus: fmt.is_opus,
        ext_hint,
        codec_label,
        size: fmt.size,
        headers: vec![("User-Agent".to_string(), cfg.user_agent.to_string())],
        source_label: cfg.label.to_string(),
        duration_secs,
    })
}

/// Overall limit for one resolver request. Set per request because the client is
/// shared with the audio download, which may legitimately run longer.
const RESOLVER_REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

fn build_resolver_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("Failed to build resolver HTTP client: {e}"))
}

impl RustyPipeResolver {
    pub fn new(rt: tokio::runtime::Handle) -> Result<Self, String> {
        Self::with_storage_dir(rt, env::temp_dir().join("lunar-light-music-rp"))
    }

    pub fn with_storage_dir(
        rt: tokio::runtime::Handle,
        storage_dir: std::path::PathBuf,
    ) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(&storage_dir);
        let rp = RustyPipe::builder()
            .no_botguard()
            .storage_dir(&storage_dir)
            .build()
            .map_err(|e| format!("Failed to build RustyPipe client: {e}"))?;
        let http = build_resolver_http_client()?;
        Ok(Self {
            rt,
            rp,
            http,
            visitor_data: std::sync::Mutex::new(None),
            visitor_fetch: std::sync::Mutex::new(()),
        })
    }

    pub fn with_client(rt: tokio::runtime::Handle, rp: RustyPipe) -> Self {
        let http = build_resolver_http_client().unwrap_or_else(|_| reqwest::Client::new());
        Self {
            rt,
            rp,
            http,
            visitor_data: std::sync::Mutex::new(None),
            visitor_fetch: std::sync::Mutex::new(()),
        }
    }

    fn invalidate_visitor_data(&self) {
        if let Ok(mut guard) = self.visitor_data.lock() {
            *guard = None;
        }
    }

    fn cached_visitor_data(&self) -> Option<String> {
        let guard = self.visitor_data.lock().ok()?;
        let (vd, fetched_at) = guard.as_ref()?;
        (fetched_at.elapsed() < VISITOR_DATA_TTL).then(|| vd.clone())
    }

    fn get_or_fetch_visitor_data(&self) -> Option<String> {
        if let Some(vd) = self.cached_visitor_data() {
            return Some(vd);
        }
        let _single_flight = self.visitor_fetch.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(vd) = self.cached_visitor_data() {
            return Some(vd);
        }
        let fetched = self.rt.block_on(fetch_visitor_data(&self.http));
        if let Some(ref vd) = fetched {
            if let Ok(mut guard) = self.visitor_data.lock() {
                *guard = Some((vd.clone(), Instant::now()));
            }
        }
        fetched
    }

    /// The client that probed the stream URL. Downloading through it reuses the
    /// probe's open connection instead of a new TCP + TLS handshake.
    pub fn stream_http_client(&self) -> reqwest::Client {
        self.http.clone()
    }
}

/// Picks the highest-bitrate matching audio stream returned by `rustypipe`.
pub fn select_rustypipe_audio_stream(
    streams: &[rustypipe::model::AudioStream],
    prefer_aac: bool,
    quality: StreamQuality,
) -> Option<&rustypipe::model::AudioStream> {
    use rustypipe::model::AudioCodec;

    pick_audio_stream(streams, prefer_aac, quality, |s| {
        let mime = s.mime.to_ascii_lowercase();
        let is_opus = s.codec == AudioCodec::Opus || mime.contains("opus");
        let is_aac = s.codec == AudioCodec::Mp4a || mime.contains("mp4a") || mime.contains("aac");
        let bps = if s.average_bitrate > 0 {
            s.average_bitrate
        } else {
            s.bitrate
        };
        (is_opus, is_aac, bps as u64)
    })
}

impl AudioSourceResolver for RustyPipeResolver {
    fn warm_up(&self) {
        // Also leaves an open connection to the host every resolve talks to.
        let _ = self.get_or_fetch_visitor_data();
    }

    fn resolve(
        &self,
        video_id: &str,
        prefer_aac: bool,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        use rustypipe::client::ClientType;
        use rustypipe::model::{AudioCodec, AudioFormat};

        let video_id = video_id.to_string();
        let http = self.http.clone();
        let rp = self.rp.clone();
        let mut errors = Vec::new();

        const MAX_VISIONOS_ATTEMPTS: usize = 5;
        for attempt in 0..MAX_VISIONOS_ATTEMPTS {
            if attempt > 0 {
                self.invalidate_visitor_data();
            }
            let vd = self.get_or_fetch_visitor_data();
            let http = http.clone();
            let vid = video_id.clone();
            match self.rt.block_on(resolve_via_innertube_client(
                &http,
                &vid,
                prefer_aac,
                quality,
                INNERTUBE_VISIONOS_CLIENT,
                vd.as_deref(),
            )) {
                Ok(resolved) => return Ok(resolved),
                Err(e) => {
                    eprintln!("[android-resolver] {e}");
                    let should_rotate_vd = e.contains("stream probe failed")
                        || e.contains("HTTP 403")
                        || e.contains("LOGIN_REQUIRED");
                    errors.push(e);
                    if !should_rotate_vd {
                        break;
                    }
                }
            }
        }

        let visitor_data = self.get_or_fetch_visitor_data();
        for cfg in [INNERTUBE_IOS_CLIENT, INNERTUBE_ANDROID_VR_CLIENT] {
            let http = http.clone();
            let vid = video_id.clone();
            let vd = visitor_data.clone();
            match self.rt.block_on(resolve_via_innertube_client(
                &http,
                &vid,
                prefer_aac,
                quality,
                cfg,
                vd.as_deref(),
            )) {
                Ok(resolved) => return Ok(resolved),
                Err(e) => {
                    eprintln!("[android-resolver] {e}");
                    errors.push(e);
                }
            }
        }

        let vid = video_id.clone();
        let player = self
            .rt
            .block_on(async move {
                rp.query()
                    .player_from_clients(&vid, &[ClientType::Ios, ClientType::Tv])
                    .await
            })
            .map_err(|e| {
                let msg = format!("rustypipe player failed: {e}");
                eprintln!("[android-resolver] {msg}");
                errors.push(msg);
                errors.join("; ")
            })?;

        let stream = select_rustypipe_audio_stream(&player.audio_streams, prefer_aac, quality)
            .ok_or_else(|| "rustypipe returned no playable audio streams".to_string())?;

        let is_opus =
            stream.codec == AudioCodec::Opus || stream.mime.to_ascii_lowercase().contains("opus");
        let ext_hint = match stream.format {
            AudioFormat::Webm => "webm".to_string(),
            AudioFormat::M4a => "m4a".to_string(),
            _ if is_opus => "webm".to_string(),
            _ => "m4a".to_string(),
        };
        let bitrate_kbps = (if stream.average_bitrate > 0 {
            stream.average_bitrate
        } else {
            stream.bitrate
        }) as f64
            / 1000.0;
        let codec_name = match stream.codec {
            AudioCodec::Opus => "opus",
            AudioCodec::Mp4a => "mp4a",
            AudioCodec::Ac3 => "ac-3",
            AudioCodec::Ec3 => "ec-3",
            _ => "audio",
        };
        let codec_label = format!("{} ({}, {:.0} kbps)", codec_name, ext_hint, bitrate_kbps);
        let duration_secs = stream
            .duration_ms
            .filter(|&d| d > 0)
            .map(|d| (d as u64 + 500) / 1000);

        eprintln!("[android-resolver] resolved {video_id} via rustypipe ({codec_label})");

        Ok(ResolvedAudioStream {
            url: stream.url.clone(),
            is_opus,
            ext_hint,
            codec_label,
            size: (stream.size > 0).then_some(stream.size),
            headers: Vec::new(),
            source_label: "rustypipe".to_string(),
            duration_secs,
        })
    }

    fn resolve_for_retry(
        &self,
        video_id: &str,
        prefer_aac: bool,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        self.invalidate_visitor_data();
        self.resolve(video_id, prefer_aac, quality)
    }
}

/// YouTube Music metadata & search client backed by `rustypipe`.
#[derive(Clone)]
pub struct YtmClient {
    rp: RustyPipe,
    http: reqwest::Client,
    visitor: visitor::SavedVisitor,
}

/// One result of a lyrics search.
pub struct LyricsMatch {
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub data: LyricsData,
}

fn best_thumbnail(thumbs: &[Thumbnail]) -> Option<String> {
    thumbs.iter().max_by_key(|t| t.width).map(|t| t.url.clone())
}

fn album_type_label(t: AlbumType) -> String {
    match t {
        AlbumType::Single => "シングル".to_string(),
        AlbumType::Ep => "EP".to_string(),
        AlbumType::Album => "アルバム".to_string(),
        AlbumType::Audiobook => "オーディオブック".to_string(),
        AlbumType::Show => "番組".to_string(),
        _ => "アルバム".to_string(),
    }
}

fn convert_track(item: TrackItem) -> Track {
    let thumbnail_url = best_thumbnail(&item.cover);
    let artist_id = item
        .artist_id
        .or_else(|| item.artists.iter().find_map(|a| a.id.clone()));
    let album_id = item.album.as_ref().map(|a| a.id.clone());
    Track {
        id: item.id,
        title: item.name,
        artists: item.artists.into_iter().map(|a| a.name).collect(),
        artist_id,
        album: item.album.map(|a| a.name),
        album_id,
        duration_secs: item.duration.map(|d| d as u64),
        thumbnail_url,
    }
}

fn convert_album(item: AlbumItem) -> AlbumSummary {
    let cover_url = best_thumbnail(&item.cover);
    let artist_id = item
        .artist_id
        .or_else(|| item.artists.iter().find_map(|a| a.id.clone()));
    AlbumSummary {
        id: item.id,
        name: item.name,
        artists: item.artists.into_iter().map(|a| a.name).collect(),
        artist_id,
        year: item.year,
        cover_url,
        album_type: album_type_label(item.album_type),
    }
}

fn convert_artist(item: ArtistItem) -> ArtistSummary {
    ArtistSummary {
        id: item.id,
        name: item.name,
        avatar_url: best_thumbnail(&item.avatar),
        subscriber_count: item.subscriber_count,
    }
}

fn convert_playlist(item: MusicPlaylistItem) -> PlaylistSummary {
    PlaylistSummary {
        id: item.id,
        name: item.name,
        author: item.channel.map(|c| c.name),
        track_count: item.track_count,
        thumbnail_url: best_thumbnail(&item.thumbnail),
    }
}

fn convert_music_item(item: MusicItem) -> Option<SearchResultItem> {
    match item {
        MusicItem::Track(t) => Some(SearchResultItem::Track(convert_track(t))),
        MusicItem::Album(a) => Some(SearchResultItem::Album(convert_album(a))),
        MusicItem::Artist(a) => Some(SearchResultItem::Artist(convert_artist(a))),
        MusicItem::Playlist(p) => Some(SearchResultItem::Playlist(convert_playlist(p))),
        MusicItem::User(_) => None,
    }
}

/// Continuation pages fetched per category search (first page + N-1).
const SEARCH_PAGES: usize = 3;

impl YtmClient {
    /// Creates a new `YtmClient` with botguard disabled and temp storage.
    pub fn new() -> Result<Self, String> {
        Self::with_storage_dir(env::temp_dir().join("lunar-light-music-rp"))
    }

    /// Creates a new `YtmClient` storing cache/reports under `storage_dir`.
    pub fn with_storage_dir(storage_dir: std::path::PathBuf) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(&storage_dir);
        let rp = RustyPipe::builder()
            .no_botguard()
            .storage_dir(&storage_dir)
            .build()
            .map_err(|e| format!("Failed to build RustyPipe client: {}", e))?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .user_agent("LunarLightMusic/0.1 (unofficial desktop client)")
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
        Ok(Self {
            rp,
            http,
            visitor: Default::default(),
        })
    }

    /// Returns a cloned handle to the underlying `RustyPipe` client so callers
    /// can share a single storage directory and HTTP/cipher state.
    pub fn rustypipe(&self) -> RustyPipe {
        self.rp.clone()
    }

    /// Searches YouTube Music tracks for the given query string.
    pub async fn search_tracks(&self, query: &str) -> Result<Vec<Track>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let res = self
            .query()
            .music_search_tracks(trimmed)
            .await
            .map_err(|e| format!("YouTube Music search failed: {}", e))?;

        Ok(res.items.items.into_iter().map(convert_track).collect())
    }

    /// Searches YouTube Music with a category filter (`All`, `Tracks`, `Videos`, `Albums`, `Artists`, `Playlists`).
    /// Fetches up to `max_pages` pages of a track/video search, deduplicating by id.
    async fn search_tracks_paged(
        &self,
        query: &str,
        videos: bool,
        max_pages: usize,
    ) -> Result<Vec<Track>, String> {
        let q = self.query();
        let mut res = if videos {
            q.music_search_videos(query).await
        } else {
            q.music_search_tracks(query).await
        }
        .map_err(|e| format!("YouTube Music search failed: {}", e))?;
        let mut out: Vec<Track> = Vec::new();
        for t in res.items.items.drain(..) {
            if !out.iter().any(|x| x.id == t.id) {
                out.push(convert_track(t));
            }
        }
        let mut ctoken = res.items.ctoken.clone();
        let visitor_data = res.items.visitor_data.clone();
        let endpoint = res.items.endpoint;
        let mut page = 1;
        while page < max_pages {
            let Some(ct) = ctoken.clone() else { break };
            let Ok(more) = q
                .continuation::<TrackItem, _>(&ct, endpoint, visitor_data.as_deref())
                .await
            else {
                break;
            };
            for t in more.items {
                if !out.iter().any(|x| x.id == t.id) {
                    out.push(convert_track(t));
                }
            }
            ctoken = more.ctoken;
            page += 1;
        }
        Ok(out)
    }

    async fn search_albums_paged(
        &self,
        query: &str,
        max_pages: usize,
    ) -> Result<Vec<AlbumSummary>, String> {
        let q = self.query();
        let mut res = q
            .music_search_albums(query)
            .await
            .map_err(|e| format!("YouTube Music search failed: {}", e))?;
        let mut out: Vec<AlbumSummary> = Vec::new();
        for a in res.items.items.drain(..) {
            if !out.iter().any(|x| x.id == a.id) {
                out.push(convert_album(a));
            }
        }
        let mut ctoken = res.items.ctoken.clone();
        let visitor_data = res.items.visitor_data.clone();
        let endpoint = res.items.endpoint;
        let mut page = 1;
        while page < max_pages {
            let Some(ct) = ctoken.clone() else { break };
            let Ok(more) = q
                .continuation::<AlbumItem, _>(&ct, endpoint, visitor_data.as_deref())
                .await
            else {
                break;
            };
            for a in more.items {
                if !out.iter().any(|x| x.id == a.id) {
                    out.push(convert_album(a));
                }
            }
            ctoken = more.ctoken;
            page += 1;
        }
        Ok(out)
    }

    /// User/community playlists (what the YouTube Music playlist filter shows).
    async fn search_playlists_paged(
        &self,
        query: &str,
        max_pages: usize,
    ) -> Result<Vec<PlaylistSummary>, String> {
        let q = self.query();
        let mut res = q
            .music_search_playlists(query, true)
            .await
            .map_err(|e| format!("YouTube Music search failed: {}", e))?;
        let mut out: Vec<PlaylistSummary> = Vec::new();
        for p in res.items.items.drain(..) {
            if !out.iter().any(|x| x.id == p.id) {
                out.push(convert_playlist(p));
            }
        }
        let mut ctoken = res.items.ctoken.clone();
        let visitor_data = res.items.visitor_data.clone();
        let endpoint = res.items.endpoint;
        let mut page = 1;
        while page < max_pages {
            let Some(ct) = ctoken.clone() else { break };
            let Ok(more) = q
                .continuation::<MusicPlaylistItem, _>(&ct, endpoint, visitor_data.as_deref())
                .await
            else {
                break;
            };
            for p in more.items {
                if !out.iter().any(|x| x.id == p.id) {
                    out.push(convert_playlist(p));
                }
            }
            ctoken = more.ctoken;
            page += 1;
        }
        Ok(out)
    }

    /// Composed "All" search: full result sets per category, fetched in
    /// parallel. The YouTube Music main search page only returns small
    /// shelf previews, so the All view is built from category searches.
    pub async fn search_all_groups(&self, query: &str) -> Result<SearchGroups, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchGroups::default());
        }
        let songs_f = self.search_tracks_paged(trimmed, false, SEARCH_PAGES);
        let videos_f = self.search_tracks_paged(trimmed, true, 2);
        let albums_f = self.search_albums_paged(trimmed, 2);
        let artists_f = async {
            self.query()
                .music_search_artists(trimmed)
                .await
                .map(|r| r.items.items.into_iter().map(convert_artist).collect())
                .map_err(|e| format!("YouTube Music search failed: {}", e))
        };
        let playlists_f = self.search_playlists_paged(trimmed, 2);
        let (songs, videos, albums, artists, playlists) =
            tokio::join!(songs_f, videos_f, albums_f, artists_f, playlists_f);
        // A failing category only loses its own group, not the whole page.
        // If every category failed, return an error so empty results are not cached.
        if songs.is_err()
            && videos.is_err()
            && albums.is_err()
            && artists.is_err()
            && playlists.is_err()
        {
            return Err("YouTube Music search failed".to_string());
        }
        let groups = SearchGroups {
            songs: songs.unwrap_or_default(),
            videos: videos.unwrap_or_default(),
            albums: albums.unwrap_or_default(),
            artists: artists.unwrap_or_default(),
            playlists: playlists.unwrap_or_default(),
        };
        Ok(groups)
    }

    pub async fn search_filtered(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResults, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchResults {
                filter,
                items: Vec::new(),
            });
        }

        let q = self.query();
        match filter {
            SearchFilter::All => {
                let res = q
                    .music_search_main(trimmed)
                    .await
                    .map_err(|e| format!("YouTube Music search failed: {}", e))?;
                let converted: Vec<SearchResultItem> = res
                    .items
                    .items
                    .into_iter()
                    .filter_map(convert_music_item)
                    .collect();
                Ok(SearchResults {
                    filter,
                    items: converted,
                })
            }
            SearchFilter::Tracks => {
                let tracks = self
                    .search_tracks_paged(trimmed, false, SEARCH_PAGES)
                    .await?;
                Ok(SearchResults {
                    filter,
                    items: tracks.into_iter().map(SearchResultItem::Track).collect(),
                })
            }
            SearchFilter::Videos => {
                let videos = self.search_tracks_paged(trimmed, true, 2).await?;
                Ok(SearchResults {
                    filter,
                    items: videos.into_iter().map(SearchResultItem::Track).collect(),
                })
            }
            SearchFilter::Albums => {
                let albums = self.search_albums_paged(trimmed, 2).await?;
                Ok(SearchResults {
                    filter,
                    items: albums.into_iter().map(SearchResultItem::Album).collect(),
                })
            }
            SearchFilter::Artists => {
                let res = q
                    .music_search_artists(trimmed)
                    .await
                    .map_err(|e| format!("YouTube Music search failed: {}", e))?;
                Ok(SearchResults {
                    filter,
                    items: res
                        .items
                        .items
                        .into_iter()
                        .map(|a| SearchResultItem::Artist(convert_artist(a)))
                        .collect(),
                })
            }
            SearchFilter::Playlists => {
                let playlists = self.search_playlists_paged(trimmed, 2).await?;
                Ok(SearchResults {
                    filter,
                    items: playlists
                        .into_iter()
                        .map(SearchResultItem::Playlist)
                        .collect(),
                })
            }
        }
    }

    /// Fetches the Home explore feed (Quick Picks, New Albums, Top Artists, Trending Tracks).
    pub async fn fetch_home_feed(&self) -> Result<HomeFeed, String> {
        let q_charts = self.query();
        let q_albums = self.query();
        let q_videos = self.query();
        let (charts_res, albums_res, videos_res) = tokio::join!(
            q_charts.music_charts(None),
            q_albums.music_new_albums(),
            q_videos.music_new_videos(),
        );

        let mut feed = HomeFeed::default();
        let mut any_ok = false;

        if let Ok(charts) = charts_res {
            any_ok = true;
            for t in charts.top_tracks {
                feed.quick_picks.push(convert_track(t));
            }
            for t in charts.trending_tracks {
                feed.trending_tracks.push(convert_track(t));
            }
            feed.top_artists = charts
                .artists
                .into_iter()
                .take(12)
                .map(convert_artist)
                .collect();
            feed.chart_playlists = charts
                .playlists
                .into_iter()
                .take(12)
                .map(convert_playlist)
                .collect();
        }

        if let Ok(albums) = albums_res {
            any_ok = true;
            feed.new_albums = albums.into_iter().take(16).map(convert_album).collect();
        }

        if let Ok(videos) = videos_res {
            any_ok = true;
            let mut seen: HashSet<String> = feed.quick_picks.iter().map(|t| t.id.clone()).collect();
            for v in videos {
                let tr = convert_track(v);
                if seen.insert(tr.id.clone()) && feed.quick_picks.len() < 12 {
                    feed.quick_picks.push(tr.clone());
                }
                if feed.trending_tracks.len() < 20 {
                    feed.trending_tracks.push(tr);
                }
            }
        }

        feed.quick_picks.truncate(12);

        if feed.quick_picks.is_empty() {
            if let Ok(res) = self.query().music_search_tracks("top hits").await {
                let mut seen: HashSet<String> =
                    feed.quick_picks.iter().map(|t| t.id.clone()).collect();
                for t in res.items.items.into_iter().take(12) {
                    let tr = convert_track(t);
                    if seen.insert(tr.id.clone()) {
                        feed.quick_picks.push(tr);
                    }
                }
                if !feed.quick_picks.is_empty() {
                    any_ok = true;
                }
            }
        }

        if !any_ok {
            return Err(
                "ホームフィードの取得に失敗しました（ネットワーク接続を確認してください）"
                    .to_string(),
            );
        }
        Ok(feed)
    }

    /// Fetches full artist detail page data.
    pub async fn fetch_artist_detail(&self, artist_id: &str) -> Result<ArtistDetail, String> {
        let a = self
            .query()
            .music_artist(artist_id, false)
            .await
            .map_err(|e| format!("Failed to load artist {}: {}", artist_id, e))?;
        Ok(ArtistDetail {
            id: a.id,
            name: a.name,
            header_image_url: best_thumbnail(&a.header_image),
            description: a.description,
            subscriber_count: a.subscriber_count,
            tracks: a.tracks.into_iter().map(convert_track).collect(),
            albums: a.albums.into_iter().map(convert_album).collect(),
            playlists: a.playlists.into_iter().map(convert_playlist).collect(),
            similar_artists: a.similar_artists.into_iter().map(convert_artist).collect(),
        })
    }

    /// Fetches full album detail page data.
    pub async fn fetch_album_detail(&self, album_id: &str) -> Result<AlbumDetail, String> {
        let a = match self.query().music_album(album_id).await {
            Ok(a) => a,
            Err(e) => {
                return self
                    .fetch_album_page(album_id)
                    .await
                    .map_err(|_| format!("Failed to load album {}: {}", album_id, e));
            }
        };
        let cover_url = best_thumbnail(&a.cover);
        let artist_id = a
            .artist_id
            .or_else(|| a.artists.iter().find_map(|ar| ar.id.clone()));
        let album_name = a.name.clone();
        let album_id_val = a.id.clone();
        let mut tracks: Vec<Track> = a.tracks.into_iter().map(convert_track).collect();
        for t in &mut tracks {
            if t.thumbnail_url.is_none() {
                t.thumbnail_url = cover_url.clone();
            }
            if t.album.is_none() {
                t.album = Some(album_name.clone());
            }
            if t.album_id.is_none() {
                t.album_id = Some(album_id_val.clone());
            }
        }
        Ok(AlbumDetail {
            id: a.id,
            name: a.name,
            artists: a.artists.into_iter().map(|ar| ar.name).collect(),
            artist_id,
            year: a.year,
            cover_url,
            description: a.description.map(|r| r.to_plaintext()),
            album_type: album_type_label(a.album_type),
            tracks,
        })
    }

    /// Fetches full playlist detail page data.
    pub async fn fetch_playlist_detail(&self, playlist_id: &str) -> Result<PlaylistDetail, String> {
        let p = self
            .query()
            .music_playlist(cookies::bare_playlist_id(playlist_id))
            .await
            .map_err(|e| format!("Failed to load playlist {}: {}", playlist_id, e))?;
        Ok(PlaylistDetail {
            id: p.id,
            name: p.name,
            author: p.channel.map(|c| c.name),
            description: p.description.map(|r| r.to_plaintext()),
            track_count: p.track_count,
            thumbnail_url: best_thumbnail(&p.thumbnail),
            more: p.tracks.ctoken.map(|t| (t, p.tracks.visitor_data)),
            tracks: p.tracks.items.into_iter().map(convert_track).collect(),
        })
    }

    /// The tracks after [`Self::fetch_playlist_detail`], and whether they were all fetched
    /// without an error.
    pub async fn fetch_playlist_detail_rest(
        &self,
        token: &str,
        visitor: Option<&str>,
    ) -> (Vec<Track>, bool) {
        let q = self.query();
        let mut out = Vec::new();
        let mut token = Some(token.to_string());
        for _ in 0..cookies::PLAYLIST_PAGES {
            let Some(t) = token else { break };
            let Ok(next) = q
                .continuation::<TrackItem, _>(&t, rustypipe::model::paginator::ContinuationEndpoint::MusicBrowse, visitor)
                .await
            else {
                return (out, false);
            };
            if next.items.is_empty() {
                break;
            }
            out.extend(next.items.into_iter().map(convert_track));
            token = next.ctoken;
        }
        (out, true)
    }

    /// Resolves an artist's profile avatar URL (never falls back to a track cover
    /// or an unrelated search result).
    pub async fn resolve_artist_avatar(
        &self,
        artist_name: &str,
        artist_id: Option<&str>,
    ) -> Option<(Option<String>, String)> {
        let trimmed_id = artist_id.map(str::trim).filter(|s| !s.is_empty());
        let norm_name = artist_name.trim().to_lowercase();

        if let Some(id) = trimmed_id {
            // Prefer exact artist_id match in search results to get a square avatar
            // rather than a wide header banner, without ever matching a different artist.
            if !norm_name.is_empty() {
                if let Ok(res) = self.query().music_search_artists(artist_name).await {
                    if let Some(a) = res.items.items.iter().find(|a| a.id == id) {
                        if let Some(url) = best_thumbnail(&a.avatar) {
                            return Some((Some(a.id.clone()), url));
                        }
                    }
                }
            }
            // Fall back to direct artist lookup by channel ID.
            if let Ok(detail) = self.query().music_artist(id, false).await {
                if let Some(url) = best_thumbnail(&detail.header_image) {
                    return Some((Some(detail.id), url));
                }
            }
            return None;
        }

        if norm_name.is_empty() {
            return None;
        }
        // Without an artist_id, require an exact normalized name match (never `items.first()`).
        if let Ok(res) = self.query().music_search_artists(artist_name).await {
            if let Some(a) = res
                .items
                .items
                .iter()
                .find(|a| a.name.trim().to_lowercase() == norm_name)
            {
                if let Some(url) = best_thumbnail(&a.avatar) {
                    return Some((Some(a.id.clone()), url));
                }
            }
        }
        None
    }

    /// Fetches synced lyrics from LRCLIB, falling back to YouTube Music plain lyrics.
    /// With `more_sources`, timed lyrics from YouTube Music and KuGou are tried too,
    /// and plain text is settled for only when none of them has times.
    pub async fn fetch_lyrics(
        &self,
        video_id: &str,
        title: &str,
        artist: &str,
        duration_secs: Option<u64>,
        more_sources: bool,
    ) -> Result<LyricsData, String> {
        let mut data = LyricsData::default();
        let mut ytm_lyrics_id = None;

        // 1. Try LRCLIB exact match
        let mut params = vec![("track_name", title.to_string())];
        if !artist.trim().is_empty() {
            params.push(("artist_name", artist.to_string()));
        }
        if let Some(d) = duration_secs.filter(|&d| d > 0) {
            params.push(("duration", d.to_string()));
        }

        if let Ok(resp) = self
            .http
            .get("https://lrclib.net/api/get")
            .query(&params)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(lrc) = resp.json::<lyrics::LrcLibSong>().await {
                    Self::apply_lrclib(&mut data, lrc);
                }
            }
        }

        // 2. YouTube Music's own timed lyrics, which are for this very video
        if more_sources && data.synced.is_empty() {
            ytm_lyrics_id = self.ytm_lyrics_id(video_id).await;
            if let Some(ref id) = ytm_lyrics_id {
                if let Some(lines) = lyrics::fetch_ytm_timed(&self.http, id).await {
                    data.synced = lines;
                    data.source = Some("YouTube Music".to_string());
                }
            }
        }

        // 3. If exact match returned nothing, try LRCLIB search
        if data.synced.is_empty()
            && (more_sources || data.plain.is_empty())
            && !title.trim().is_empty()
        {
            let search_q = if artist.trim().is_empty() {
                title.to_string()
            } else {
                format!("{} {}", title, artist)
            };
            if let Ok(resp) = self
                .http
                .get("https://lrclib.net/api/search")
                .query(&[("q", search_q)])
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(list) = resp.json::<Vec<lyrics::LrcLibSong>>().await {
                        if let Some(best) = list
                            .into_iter()
                            .find(|r| r.synced_lyrics.as_ref().is_some_and(|s| !s.is_empty()))
                        {
                            Self::apply_lrclib(&mut data, best);
                        }
                    }
                }
            }
        }

        // 4. KuGou, checked against the track's length
        if more_sources && data.synced.is_empty() && !title.trim().is_empty() {
            if let Some(d) = duration_secs.filter(|&d| d > 0) {
                if let Some(lines) = lyrics::fetch_kugou(&self.http, title, artist, d).await {
                    data.synced = lines;
                    data.source = Some("KuGou".to_string());
                }
            }
        }

        // 5. A cover or a video title: the original, by the song's own name
        if more_sources && data.synced.is_empty() {
            if let Some(d) = duration_secs.filter(|&d| d > 0) {
                if let Some(song) = lyrics::fetch_by_song_name(&self.http, title, artist, d).await {
                    if data.plain.is_empty() || song.synced_lyrics.is_some() {
                        Self::apply_lrclib(&mut data, song);
                    }
                }
                let name = song_name::song_names(title, artist).into_iter().next();
                if let Some(name) = name.filter(|n| data.synced.is_empty() && n != title) {
                    if let Some(lines) = lyrics::fetch_kugou(&self.http, &name, "", d).await {
                        data.synced = lines;
                        data.source = Some("KuGou".to_string());
                    }
                }
            }
        }

        // 6. Fallback to YouTube Music plain lyrics if needed
        if data.synced.is_empty() && data.plain.is_empty() {
            if ytm_lyrics_id.is_none() && !more_sources {
                ytm_lyrics_id = self.ytm_lyrics_id(video_id).await;
            }
            if let Some(lyrics_id) = ytm_lyrics_id {
                if let Ok(ytm_lyrics) = self.query().music_lyrics(lyrics_id).await {
                    let lines: Vec<String> = ytm_lyrics
                        .body
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    if !lines.is_empty() {
                        data.plain = lines;
                        data.source = Some("YouTube Music".to_string());
                    }
                }
            }
        }

        Ok(data)
    }

    /// LRCLIB entries for what the user typed, or for the song's own name when that is
    /// empty. Returns the text searched for and the entries with their lyrics.
    pub async fn search_lyrics(
        &self,
        query: &str,
        title: &str,
        artist: &str,
    ) -> (String, Result<Vec<LyricsMatch>, String>) {
        let query = match query.trim() {
            "" => song_name::song_names(title, artist)
                .into_iter()
                .next()
                .unwrap_or_else(|| title.trim().to_string()),
            typed => typed.to_string(),
        };
        if query.is_empty() {
            return (query, Ok(Vec::new()));
        }
        let found = lyrics::search_lrclib(&self.http, "q", &query).await;
        let matches = found.map(|songs| {
            songs
                .into_iter()
                .filter_map(|song| {
                    let mut data = LyricsData::default();
                    let (title, artist) = (song.track_name.clone(), song.artist_name.clone());
                    let duration_secs = song.duration.unwrap_or(0.0);
                    Self::apply_lrclib(&mut data, song);
                    (!data.synced.is_empty() || !data.plain.is_empty()).then_some(LyricsMatch {
                        title,
                        artist,
                        duration_secs,
                        data,
                    })
                })
                .collect()
        });
        (query, matches)
    }

    async fn ytm_lyrics_id(&self, video_id: &str) -> Option<String> {
        let details = self.query().music_details(video_id).await.ok()?;
        details.lyrics_id
    }

    fn apply_lrclib(data: &mut LyricsData, lrc: lyrics::LrcLibSong) {
        if let Some(synced_raw) = lrc.synced_lyrics {
            let parsed = parse_lrc(&synced_raw);
            if !parsed.is_empty() {
                data.synced = parsed;
                data.source = Some("LRCLIB".to_string());
            }
        }
        if let Some(plain_raw) = lrc.plain_lyrics {
            let lines: Vec<String> = plain_raw
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if !lines.is_empty() {
                data.plain = lines;
                if data.source.is_none() {
                    data.source = Some("LRCLIB".to_string());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_bundled_tool_falls_back_to_path_when_not_bundled() {
        assert_eq!(resolve_bundled_tool("yt-dlp"), PathBuf::from("yt-dlp"));
    }

    #[cfg(unix)]
    #[test]
    fn output_with_timeout_captures_fast_command() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf hello; printf err >&2"]);
        let out = output_with_timeout(&mut cmd, Duration::from_secs(5)).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"hello");
        assert_eq!(out.stderr, b"err");
    }

    #[cfg(unix)]
    #[test]
    fn output_with_timeout_kills_hung_command() {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let started = Instant::now();
        let err = output_with_timeout(&mut cmd, Duration::from_millis(150)).unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    fn sample_stream(
        itag: u32,
        codec: rustypipe::model::AudioCodec,
        format: rustypipe::model::AudioFormat,
        mime: &str,
        bitrate: u32,
        average_bitrate: u32,
    ) -> rustypipe::model::AudioStream {
        serde_json::from_value(serde_json::json!({
            "url": format!("https://example.com/{itag}"),
            "itag": itag,
            "bitrate": bitrate,
            "average_bitrate": average_bitrate,
            "size": 1024,
            "index_range": null,
            "init_range": null,
            "duration_ms": 180000,
            "mime": mime,
            "format": format,
            "codec": codec,
            "channels": 2,
            "loudness_db": null,
            "track": null,
            "drm_track_type": null,
            "drm_systems": []
        }))
        .unwrap()
    }

    #[test]
    fn select_rustypipe_audio_stream_respects_codec_preference_and_bitrate() {
        use rustypipe::model::{AudioCodec, AudioFormat};

        let streams = vec![
            sample_stream(
                140,
                AudioCodec::Mp4a,
                AudioFormat::M4a,
                "audio/mp4; codecs=\"mp4a.40.2\"",
                130_000,
                128_000,
            ),
            sample_stream(
                250,
                AudioCodec::Opus,
                AudioFormat::Webm,
                "audio/webm; codecs=\"opus\"",
                75_000,
                70_000,
            ),
            sample_stream(
                251,
                AudioCodec::Opus,
                AudioFormat::Webm,
                "audio/webm; codecs=\"opus\"",
                160_000,
                150_000,
            ),
        ];

        assert_eq!(
            select_rustypipe_audio_stream(&streams, false, StreamQuality::High)
                .unwrap()
                .itag,
            251
        );
        assert_eq!(
            select_rustypipe_audio_stream(&streams, true, StreamQuality::High)
                .unwrap()
                .itag,
            140
        );
    }

    #[test]
    fn data_saver_stays_under_the_limit_then_takes_the_smallest() {
        // (opus, aac, bps), as YouTube offers them.
        let all = [
            (false, true, 48_813),
            (false, true, 129_502),
            (true, false, 46_234),
            (true, false, 61_149),
            (true, false, 128_930),
        ];
        let pick = |list: &[(bool, bool, u64)], aac, q| {
            pick_audio_stream(list, aac, q, |s| *s).map(|s| s.2)
        };
        assert_eq!(pick(&all, false, StreamQuality::DataSaver), Some(61_149));
        assert_eq!(pick(&all, true, StreamQuality::DataSaver), Some(48_813));
        assert_eq!(pick(&all, false, StreamQuality::High), Some(128_930));
        // The other codec is better than going over the limit.
        assert_eq!(
            pick(&all[1..4], true, StreamQuality::DataSaver),
            Some(61_149)
        );
        let big = [(true, false, 128_930), (false, true, 129_502)];
        assert_eq!(pick(&big, true, StreamQuality::DataSaver), Some(128_930));
        assert_eq!(pick(&[], false, StreamQuality::DataSaver), None);
    }

    #[test]
    fn select_rustypipe_audio_stream_falls_back_and_handles_empty() {
        use rustypipe::model::{AudioCodec, AudioFormat};

        assert!(select_rustypipe_audio_stream(&[], false, StreamQuality::High).is_none());

        let only_aac = vec![sample_stream(
            140,
            AudioCodec::Mp4a,
            AudioFormat::M4a,
            "audio/mp4; codecs=\"mp4a.40.2\"",
            130_000,
            128_000,
        )];
        assert_eq!(
            select_rustypipe_audio_stream(&only_aac, false, StreamQuality::High)
                .unwrap()
                .itag,
            140
        );

        let only_opus = vec![sample_stream(
            251,
            AudioCodec::Opus,
            AudioFormat::Webm,
            "audio/webm; codecs=\"opus\"",
            160_000,
            150_000,
        )];
        assert_eq!(
            select_rustypipe_audio_stream(&only_opus, true, StreamQuality::High)
                .unwrap()
                .itag,
            251
        );
    }

    #[test]
    fn select_innertube_audio_format_prefers_codec_and_ignores_cipher_only() {
        let payload = serde_json::json!({
            "streamingData": {
                "adaptiveFormats": [
                    {
                        "mimeType": "video/mp4; codecs=\"avc1.64001f\"",
                        "bitrate": 500_000,
                        "url": "https://example.com/video"
                    },
                    {
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 250_000,
                        "averageBitrate": 240_000,
                        "signatureCipher": "s=abc&url=https%3A%2F%2Fexample.com%2Fcipher"
                    },
                    {
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 148_000,
                        "averageBitrate": 130_862,
                        "contentLength": "4605080",
                        "approxDurationMs": "281521",
                        "url": "https://example.com/opus"
                    },
                    {
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 130_587,
                        "averageBitrate": 129_495,
                        "contentLength": "4557665",
                        "approxDurationMs": "281565",
                        "url": "https://example.com/aac"
                    }
                ]
            }
        });

        let opus = select_innertube_audio_format(&payload, false, StreamQuality::High).unwrap();
        assert_eq!(opus.url, "https://example.com/opus");
        assert!(opus.is_opus);
        assert_eq!(opus.size, Some(4_605_080));
        assert_eq!(opus.duration_ms, Some(281_521));

        let aac = select_innertube_audio_format(&payload, true, StreamQuality::High).unwrap();
        assert_eq!(aac.url, "https://example.com/aac");
        assert!(aac.is_aac);
        assert_eq!(aac.size, Some(4_557_665));
        assert_eq!(aac.duration_ms, Some(281_565));
    }

    #[test]
    fn select_stream_probe_range_checks_past_po_token_boundary() {
        assert_eq!(select_stream_probe_range(None), "bytes=0-16383");
        assert_eq!(select_stream_probe_range(Some(200_000)), "bytes=0-16383");
        assert_eq!(
            select_stream_probe_range(Some(870_396)),
            "bytes=652797-653820"
        );
        assert_eq!(
            select_stream_probe_range(Some(1_731_505)),
            "bytes=1298628-1299651"
        );
        assert_eq!(
            select_stream_probe_range(Some(2_263_121)),
            "bytes=1697340-1698363"
        );
    }

    /// Needs the network: `cargo test -p llm-ytm live_cover -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_cover_lyrics() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let ytm = YtmClient::new().unwrap();
            for (title, artist, secs) in [
                ("プロポーズ/ なとり cover 9Lana", "9Lana", 180),
                ("モニタリング 歌ってみた --- Aokiro!", "Aokiro!", 178),
                ("ナンセンス文学 Cover/藪坂", "藪坂-Yabusaka", 212),
            ] {
                let found = lyrics::fetch_by_song_name(&ytm.http, title, artist, secs)
                    .await
                    .unwrap();
                println!(
                    "{title} -> {} / {} times: {}",
                    found.track_name,
                    found.artist_name,
                    found.synced_lyrics.is_some()
                );
            }
            let (query, found) = ytm
                .search_lyrics("", "気まぐれロマンティック Cover/藪坂", "藪坂-Yabusaka")
                .await;
            println!("{query}: {}", found.unwrap().len());
        });
    }

    /// Needs the network: `cargo test -p llm-ytm live_lyrics -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_lyrics_sources() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let ytm = YtmClient::new().unwrap();
            let id = ytm.ytm_lyrics_id("LgSLygQdHS4").await.unwrap();
            let timed = lyrics::fetch_ytm_timed(&ytm.http, &id).await.unwrap();
            println!("ytm {:?}", &timed[..3]);
            let kugou = lyrics::fetch_kugou(&ytm.http, "夜に駆ける", "YOASOBI", 261)
                .await
                .unwrap();
            println!("kugou {:?}", &kugou[..3]);
            // LRCLIB may answer first; what matters is that the chain ends with times.
            let all = ytm
                .fetch_lyrics("LgSLygQdHS4", "Lemon", "米津玄師", Some(256), true)
                .await
                .unwrap();
            println!("chain {:?} {}", all.source, all.synced.len());
            assert!(!all.synced.is_empty());
        });
    }
}
