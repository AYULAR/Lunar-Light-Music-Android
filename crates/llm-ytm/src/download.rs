use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use llm_core::{is_valid_video_id, DownloadState};
use tokio::runtime::Handle;

pub fn default_download_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("LunarLightMusic")
}

/// Resolves a custom download directory or falls back to `default_download_dir()`.
pub fn resolve_download_dir(custom_dir: &str) -> PathBuf {
    if custom_dir.trim().is_empty() {
        default_download_dir()
    } else {
        PathBuf::from(custom_dir.trim())
    }
}

#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub dir: PathBuf,
    pub file_path: Option<PathBuf>,
}

/// Manages `yt-dlp` MP3 track downloads with concurrency guard and progress state.
pub struct DownloadManager {
    downloading: Arc<AtomicBool>,
    state: Arc<Mutex<DownloadState>>,
    cancel_flag: Arc<AtomicBool>,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            downloading: Arc::new(AtomicBool::new(false)),
            state: Arc::new(Mutex::new(DownloadState::Idle)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn state(&self) -> DownloadState {
        self.state.lock().unwrap().clone()
    }

    pub fn clear_finished(&self) {
        if !self.downloading.load(Ordering::Relaxed) {
            *self.state.lock().unwrap() = DownloadState::Idle;
        }
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn download_blocking<F>(
        &self,
        video_id: String,
        title: String,
        custom_dir: &str,
        cookie_path: Option<PathBuf>,
        on_progress: F,
    ) -> Result<DownloadResult, String>
    where
        F: FnMut(f32) + Send + 'static,
    {
        if !is_valid_video_id(&video_id) {
            return Err("無効な動画 ID です".to_string());
        }
        if self
            .downloading
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("別のダウンロードが進行中です".to_string());
        }

        self.cancel_flag.store(false, Ordering::Relaxed);
        let out_dir = resolve_download_dir(custom_dir);
        let _ = fs::create_dir_all(&out_dir);

        *self.state.lock().unwrap() = DownloadState::Downloading {
            video_id: video_id.clone(),
            title: title.clone(),
            progress_pct: 0.0,
        };

        // Made aside, so that a song of the same name is not taken for this one.
        let work_dir = out_dir.join(format!(".download-{video_id}"));
        let _ = fs::remove_dir_all(&work_dir);
        // Cut to what file systems take, which count bytes: Japanese has 3 per letter.
        let template =
            work_dir.join("%(artist,creator,uploader|Unknown).80B - %(title).140B.%(ext)s");
        let url = format!("https://music.youtube.com/watch?v={}", video_id);
        let mut cmd = Command::new(crate::resolve_bundled_tool("yt-dlp"));
        cmd.args([
            "--extractor-args",
            "youtube:player_client=visionos,default",
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "0",
            "--embed-metadata",
            "--embed-thumbnail",
            "--windows-filenames",
            "--newline",
            "--progress",
        ]);
        let ffmpeg = crate::resolve_bundled_tool("ffmpeg");
        if ffmpeg.is_file() {
            cmd.args(["--ffmpeg-location", &ffmpeg.to_string_lossy()]);
        }
        if let Some(ref cp) = cookie_path {
            if cp.exists() {
                cmd.args(["--cookies", &cp.to_string_lossy()]);
            }
        }
        cmd.args(["-o", &template.to_string_lossy(), &url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        let last_err_line: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let on_progress_arc = Arc::new(Mutex::new(on_progress));

        let res = match cmd.spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                let state_c = Arc::clone(&self.state);
                let vid_c = video_id.clone();
                let title_c = title.clone();
                let cancel_c = Arc::clone(&self.cancel_flag);
                let prog_c = Arc::clone(&on_progress_arc);

                let out_handle = stdout.map(|out| {
                    std::thread::spawn(move || {
                        for line in lines_lossy(out) {
                            if cancel_c.load(Ordering::Relaxed) {
                                break;
                            }
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            if let Some(pct) = parse_ytdlp_progress(trimmed) {
                                *state_c.lock().unwrap() = DownloadState::Downloading {
                                    video_id: vid_c.clone(),
                                    title: title_c.clone(),
                                    progress_pct: pct,
                                };
                                if let Ok(mut cb) = prog_c.lock() {
                                    cb(pct);
                                }
                            }
                        }
                    })
                });

                let err_c = Arc::clone(&last_err_line);
                let prog_e = Arc::clone(&on_progress_arc);
                let cancel_e = Arc::clone(&self.cancel_flag);
                let err_handle = stderr.map(|err| {
                    std::thread::spawn(move || {
                        for line in lines_lossy(err) {
                            if cancel_e.load(Ordering::Relaxed) {
                                break;
                            }
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            if let Some(pct) = parse_ytdlp_progress(trimmed) {
                                if let Ok(mut cb) = prog_e.lock() {
                                    cb(pct);
                                }
                            }
                            *err_c.lock().unwrap() = trimmed.to_string();
                        }
                    })
                });

                loop {
                    if self.cancel_flag.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err("ダウンロードをキャンセルしました".to_string());
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            if let Some(h) = out_handle {
                                let _ = h.join();
                            }
                            if let Some(h) = err_handle {
                                let _ = h.join();
                            }
                            if status.success() {
                                break keep_download(&work_dir, &out_dir, &video_id).map(|path| {
                                    DownloadResult {
                                        dir: out_dir.clone(),
                                        file_path: Some(path),
                                    }
                                });
                            } else {
                                let tail = last_err_line.lock().unwrap().clone();
                                if !tail.is_empty() {
                                    break Err(tail);
                                }
                                break Err(format!("yt-dlp exited with {}", status));
                            }
                        }
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(120)),
                        Err(e) => break Err(format!("yt-dlp wait failed: {}", e)),
                    }
                }
            }
            Err(e) => Err(format!("yt-dlp 起動失敗: {}", e)),
        };

        let _ = fs::remove_dir_all(&work_dir);

        match &res {
            Ok(dr) => {
                let display = dr
                    .file_path
                    .as_ref()
                    .unwrap_or(&dr.dir)
                    .to_string_lossy()
                    .to_string();
                *self.state.lock().unwrap() = DownloadState::Completed {
                    title,
                    path: display,
                };
            }
            Err(err) => {
                *self.state.lock().unwrap() = DownloadState::Error(err.clone());
            }
        }
        self.downloading.store(false, Ordering::SeqCst);
        res
    }

    pub fn start_download(
        &self,
        rt: &Handle,
        video_id: String,
        title: String,
        custom_dir: &str,
        cookie_path: Option<PathBuf>,
    ) -> Result<(), String> {
        if !is_valid_video_id(&video_id) {
            return Err("無効な動画 ID です".to_string());
        }
        let dir = custom_dir.to_string();
        let mgr = DownloadManager {
            downloading: Arc::clone(&self.downloading),
            state: Arc::clone(&self.state),
            cancel_flag: Arc::clone(&self.cancel_flag),
        };
        rt.spawn_blocking(move || {
            let _ = mgr.download_blocking(video_id, title, &dir, cookie_path, |_| {});
        });
        Ok(())
    }
}

/// Lines of `yt-dlp`, which on Windows may not be UTF-8.
fn lines_lossy(out: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(out)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|line| String::from_utf8_lossy(&line).into_owned())
}

/// Moves the finished file from `work_dir` to `out_dir`. An earlier download of the same
/// song is replaced; another song of the same name is kept and this one gets its id added.
fn keep_download(work_dir: &Path, out_dir: &Path, video_id: &str) -> Result<PathBuf, String> {
    let made = fs::read_dir(work_dir)
        .map_err(|e| format!("保存先を開けません: {e}"))?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "mp3"))
        .ok_or("ダウンロードしたファイルが見つかりません")?;
    let mut target = out_dir.join(made.file_name().unwrap_or_default());
    if target.exists() && !is_download_of(&target, video_id) {
        let name = made.file_stem().unwrap_or_default().to_string_lossy();
        target = out_dir.join(format!("{name} [{video_id}].mp3"));
    }
    fs::rename(&made, &target).map_err(|e| format!("ファイルを保存できません: {e}"))?;
    Ok(target)
}

/// Whether the tags of an MP3, which name the page it came from, name this song.
fn is_download_of(path: &Path, video_id: &str) -> bool {
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(4 << 20).read_to_end(&mut head));
    if read.is_err() {
        return false;
    }
    // Tags are Latin-1, UTF-8 or UTF-16.
    let narrow = video_id.as_bytes();
    let wide: Vec<u8> = narrow.iter().flat_map(|&b| [b, 0]).collect();
    let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    has(narrow) || has(&wide[..wide.len() - 1])
}

fn parse_ytdlp_progress(line: &str) -> Option<f32> {
    let pct_idx = line.find('%')?;
    let prefix = &line[..pct_idx];
    let num_str: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if num_str.is_empty() {
        return None;
    }
    num_str.parse::<f32>().ok().map(|v| v.clamp(0.0, 100.0))
}

/// Parses destination file path lines emitted by `yt-dlp`.
pub fn parse_ytdlp_destination(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("[ExtractAudio] Destination:") {
        let p = rest.trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Some(rest) = trimmed.strip_prefix("[Merger] Merging formats into \"") {
        let p = rest.trim_end_matches('"').trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Some(rest) = trimmed.strip_prefix("[download] Destination:") {
        let p = rest.trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ytdlp_progress_line() {
        assert_eq!(
            parse_ytdlp_progress("[download]  45.2% of 3.50MiB at 1.20MiB/s"),
            Some(45.2)
        );
        assert_eq!(
            parse_ytdlp_progress("[download] 100% of 3.50MiB"),
            Some(100.0)
        );
        assert_eq!(
            parse_ytdlp_progress("[ExtractAudio] Destination: a.mp3"),
            None
        );
    }

    #[test]
    fn songs_of_the_same_name_are_both_kept() {
        let out = std::env::temp_dir().join(format!("llm-dl-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        let work = out.join(".download");
        let make = |id: &str, body: &str| {
            fs::create_dir_all(&work).unwrap();
            fs::write(
                work.join("米津玄師 - Lemon.mp3"),
                format!("ID3 watch?v={id} {body}"),
            )
            .unwrap();
            keep_download(&work, &out, id).unwrap()
        };
        let first = make("aaaaaaaaaaa", "one");
        assert_eq!(first, out.join("米津玄師 - Lemon.mp3"));
        let other = make("bbbbbbbbbbb", "two");
        assert_eq!(other, out.join("米津玄師 - Lemon [bbbbbbbbbbb].mp3"));
        assert_eq!(make("aaaaaaaaaaa", "again"), first);
        assert!(fs::read_to_string(&first).unwrap().ends_with("again"));
        assert_eq!(make("bbbbbbbbbbb", "again"), other);
        let wide: Vec<u8> = "xaaaaaaaaaaa"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(&first, wide).unwrap();
        assert!(is_download_of(&first, "aaaaaaaaaaa"));
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn parse_ytdlp_destination_and_default_dir() {
        assert_eq!(
            parse_ytdlp_destination("[ExtractAudio] Destination: /tmp/music/song.mp3"),
            Some(PathBuf::from("/tmp/music/song.mp3"))
        );
        assert_eq!(
            parse_ytdlp_destination("[Merger] Merging formats into \"/tmp/music/song.webm\""),
            Some(PathBuf::from("/tmp/music/song.webm"))
        );
        assert_eq!(
            parse_ytdlp_destination("[download] Destination: /tmp/music/raw.m4a"),
            Some(PathBuf::from("/tmp/music/raw.m4a"))
        );
        assert_eq!(resolve_download_dir(""), default_download_dir());
        assert_eq!(
            resolve_download_dir("/custom/music"),
            PathBuf::from("/custom/music")
        );
    }
}
