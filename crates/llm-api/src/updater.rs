use std::cmp::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Client;
use serde_json::Value;
use tokio::runtime::Handle;

#[cfg(not(target_os = "android"))]
const REPO_URL: &str = "https://github.com/AYULAR/Lunar-Light-Music/";
#[cfg(not(target_os = "android"))]
pub const RELEASES_URL: &str = "https://github.com/AYULAR/Lunar-Light-Music/releases/latest";
#[cfg(not(target_os = "android"))]
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/AYULAR/Lunar-Light-Music/releases/latest";

// The Android app is released from its own repository, with its own versions.
#[cfg(target_os = "android")]
const REPO_URL: &str = "https://github.com/AYULAR/Lunar-Light-Music-Android/";
#[cfg(target_os = "android")]
pub const RELEASES_URL: &str =
    "https://github.com/AYULAR/Lunar-Light-Music-Android/releases/latest";
#[cfg(target_os = "android")]
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/AYULAR/Lunar-Light-Music-Android/releases/latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    Available,
    Downloading,
    Downloaded,
    NotAvailable,
    Error,
}

#[derive(Debug, Clone)]
pub struct UpdateState {
    pub status: UpdateStatus,
    pub current_version: String,
    pub available_version: String,
    pub release_url: String,
    pub message: String,
    /// Download progress in percent (0-100), only meaningful while
    /// `status` is `Downloading`.
    pub progress: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedVersion {
    nums: [u64; 3],
    pre: String,
}

fn parse_version(ver: &str) -> ParsedVersion {
    let cleaned = ver.trim().trim_start_matches(['v', 'V']);
    let (base_part, pre_part) = match cleaned.split_once('-') {
        Some((b, p)) => (b, p),
        None => (cleaned, ""),
    };
    let mut nums = [0u64; 3];
    for (i, part) in base_part.split('.').take(3).enumerate() {
        nums[i] = part.trim().parse::<u64>().unwrap_or(0);
    }
    ParsedVersion {
        nums,
        pre: pre_part.to_string(),
    }
}

/// Compares two semver-like version strings (`v0.1.0`, `0.2.0-beta.1`, etc.).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let pa = parse_version(a);
    let pb = parse_version(b);
    for i in 0..3 {
        match pa.nums[i].cmp(&pb.nums[i]) {
            Ordering::Equal => {}
            ord => return ord,
        }
    }
    match (pa.pre.is_empty(), pb.pre.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => pa.pre.cmp(&pb.pre),
    }
}

/// Ensures release URLs stay within the official repository namespace.
pub fn sanitize_release_url(url: Option<&str>) -> String {
    if let Some(u) = url {
        if u.starts_with(REPO_URL) {
            return u.to_string();
        }
    }
    RELEASES_URL.to_string()
}

/// Asynchronous GitHub Releases update checker.
#[derive(Clone)]
pub struct UpdateController {
    state: Arc<Mutex<UpdateState>>,
    gen: Arc<std::sync::atomic::AtomicU64>,
    client: Client,
}

impl UpdateController {
    pub fn new(current_version: String) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            state: Arc::new(Mutex::new(UpdateState {
                status: UpdateStatus::Idle,
                current_version,
                available_version: String::new(),
                release_url: RELEASES_URL.to_string(),
                message: String::new(),
                progress: 0,
            })),
            gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            client,
        }
    }

    pub fn state(&self) -> UpdateState {
        self.state.lock().unwrap().clone()
    }

    /// Transitions used by the native (tauri-plugin-updater) download flow
    /// in llm-tauri. The controller itself only discovers *availability*;
    /// the actual download/install is driven from the app layer.
    pub fn begin_download(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.status == UpdateStatus::Downloading {
            return false;
        }
        self.gen.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        st.status = UpdateStatus::Downloading;
        st.progress = 0;
        st.message.clear();
        true
    }

    pub fn download_progress(&self, progress: u8) {
        let mut st = self.state.lock().unwrap();
        st.status = UpdateStatus::Downloading;
        st.progress = progress.min(100);
    }

    pub fn finish_download(&self, version: &str) {
        let mut st = self.state.lock().unwrap();
        st.status = UpdateStatus::Downloaded;
        st.available_version = version.to_string();
        st.progress = 100;
        st.message.clear();
    }

    pub fn fail_download(&self, message: &str) {
        let mut st = self.state.lock().unwrap();
        st.status = UpdateStatus::Error;
        st.progress = 0;
        st.message = message.to_string();
    }

    /// The updater endpoint reported no update for the native flow.
    pub fn mark_not_available(&self) {
        let mut st = self.state.lock().unwrap();
        st.status = UpdateStatus::NotAvailable;
        st.available_version.clear();
        st.progress = 0;
        st.message.clear();
    }

    pub fn check_now(&self, rt: &Handle) {
        let current_version = {
            let mut st = self.state.lock().unwrap();
            if matches!(
                st.status,
                UpdateStatus::Checking | UpdateStatus::Downloading | UpdateStatus::Downloaded
            ) {
                return;
            }
            st.status = UpdateStatus::Checking;
            st.message.clear();
            st.current_version.clone()
        };

        let my_gen = self.gen.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let gen_ref = Arc::clone(&self.gen);
        let state_ref = Arc::clone(&self.state);
        let client = self.client.clone();

        rt.spawn(async move {
            let ua = format!("Lunar-Light-Music/{}", current_version);
            let res = client
                .get(RELEASES_API_URL)
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", ua)
                .send()
                .await;

            if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                return;
            }
            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.as_u16() == 404 {
                        let mut st = state_ref.lock().unwrap();
                        if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                            return;
                        }
                        st.status = UpdateStatus::NotAvailable;
                        st.available_version.clear();
                        st.release_url = RELEASES_URL.to_string();
                        st.message = "公開リリースはまだありません".to_string();
                        return;
                    }
                    if !status.is_success() {
                        let mut st = state_ref.lock().unwrap();
                        if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                            return;
                        }
                        st.status = UpdateStatus::Error;
                        st.message = format!("GitHub Releases 確認失敗 ({})", status.as_u16());
                        return;
                    }
                    match resp.bytes().await {
                        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                            Ok(data) => {
                                let raw_tag = data
                                    .get("tag_name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .trim();
                                let clean_tag = raw_tag.trim_start_matches(['v', 'V']);
                                let release_url = sanitize_release_url(
                                    data.get("html_url").and_then(|v| v.as_str()),
                                );
                                let mut st = state_ref.lock().unwrap();
                                if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                                    return;
                                }
                                st.release_url = release_url;
                                if !clean_tag.is_empty()
                                    && compare_versions(&current_version, clean_tag)
                                        == Ordering::Less
                                {
                                    st.status = UpdateStatus::Available;
                                    st.available_version = clean_tag.to_string();
                                    st.message.clear();
                                } else {
                                    st.status = UpdateStatus::NotAvailable;
                                    st.available_version.clear();
                                    st.message.clear();
                                }
                            }
                            Err(e) => {
                                let mut st = state_ref.lock().unwrap();
                                if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                                    return;
                                }
                                st.status = UpdateStatus::Error;
                                st.message = format!("応答解析エラー: {}", e);
                            }
                        },
                        Err(e) => {
                            let mut st = state_ref.lock().unwrap();
                            if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                                return;
                            }
                            st.status = UpdateStatus::Error;
                            st.message = format!("通信エラー: {}", e);
                        }
                    }
                }
                Err(e) => {
                    let mut st = state_ref.lock().unwrap();
                    if gen_ref.load(std::sync::atomic::Ordering::Acquire) != my_gen {
                        return;
                    }
                    st.status = UpdateStatus::Error;
                    st.message = format!("更新確認エラー: {}", e);
                }
            }
        });
    }

    /// Returns the sanitized release page URL for the frontend to open with
    /// the system handler (via tauri-plugin-opener, more reliable than
    /// spawning `xdg-open` / `cmd /C start` from inside the app process).
    pub fn release_page_url(&self) -> String {
        sanitize_release_url(Some(&self.state().release_url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert_eq!(compare_versions("0.1.0", "0.1.0"), Ordering::Equal);
        assert_eq!(compare_versions("v0.1.0", "0.2.0"), Ordering::Less);
        assert_eq!(compare_versions("0.2.0", "v0.1.9"), Ordering::Greater);
        assert_eq!(compare_versions("0.2.0-beta.1", "0.2.0"), Ordering::Less);
        assert_eq!(compare_versions("0.2.0", "0.2.0-rc.1"), Ordering::Greater);
        assert_eq!(
            compare_versions("0.2.0-alpha", "0.2.0-beta"),
            Ordering::Less
        );
    }

    #[test]
    fn sanitize_release_url_restricts_to_repo() {
        assert_eq!(
            sanitize_release_url(Some(
                "https://github.com/AYULAR/Lunar-Light-Music/releases/tag/v0.2.0"
            )),
            "https://github.com/AYULAR/Lunar-Light-Music/releases/tag/v0.2.0"
        );
        assert_eq!(
            sanitize_release_url(Some("https://evil.example/phish")),
            RELEASES_URL
        );
        assert_eq!(sanitize_release_url(None), RELEASES_URL);
    }
}
