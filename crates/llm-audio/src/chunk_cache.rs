use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use symphonia::core::io::MediaSource;
use tokio::sync::Notify;

pub const CHUNK_SIZE: u64 = 512 * 1024; // 512 KiB per cache block
#[cfg(target_os = "android")]
pub const STREAM_WINDOW_BYTES: u64 = 512 * 1024; // 512 KiB avoids YouTube mobile Range >= 1 MiB 403s
#[cfg(not(target_os = "android"))]
pub const STREAM_WINDOW_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB bounded Range request (bypasses googlevideo open-GET throttling)
/// How much of the first chunk must have arrived before decoding starts.
/// 64 KiB is about 3 s of audio, so mobile playback need not wait for the whole chunk.
#[cfg(target_os = "android")]
pub const INITIAL_READY_BYTES: u64 = 64 * 1024;
#[cfg(not(target_os = "android"))]
pub const INITIAL_READY_BYTES: u64 = CHUNK_SIZE;
/// How long a download outlives a lost connection. A phone loses it in tunnels and
/// lifts, and between Wi-Fi and mobile data.
#[cfg(target_os = "android")]
pub const OUTAGE_PATIENCE: Duration = Duration::from_secs(600);
#[cfg(not(target_os = "android"))]
pub const OUTAGE_PATIENCE: Duration = Duration::ZERO;
/// Pause between attempts while the connection is gone.
pub const OUTAGE_RETRY: Duration = Duration::from_secs(2);
pub const MAX_IN_MEMORY_BYTES: u64 = 32 * 1024 * 1024; // 32 MiB cap for in-memory chunk buffers
/// How many chunks past the one being read are fetched of a track that does not fit
/// in memory. The rest of the room keeps what was just played, for short jumps back.
const LONG_TRACK_AHEAD_CHUNKS: u64 = MAX_IN_MEMORY_BYTES / CHUNK_SIZE - 12;

pub struct CacheState {
    pub chunks: BTreeMap<u64, Vec<u8>>,
    /// The chunk being received (index, bytes so far), readable before it completes.
    pub partial: Option<(u64, Vec<u8>)>,
    pub total_len: Option<u64>,
    pub downloaded_bytes: u64,
    pub priority_chunk: Option<u64>,
    pub read_chunk: u64,
    pub next_seq_chunk: u64,
    pub finished_all: bool,
    pub error: Option<String>,
    pub cancelled: bool,
    /// The download is waiting for the connection to come back.
    pub outage: bool,
}

impl CacheState {
    pub fn new(total_len: Option<u64>) -> Self {
        Self {
            chunks: BTreeMap::new(),
            partial: None,
            total_len,
            downloaded_bytes: 0,
            priority_chunk: None,
            read_chunk: 0,
            next_seq_chunk: 0,
            finished_all: false,
            error: None,
            cancelled: false,
            outage: false,
        }
    }
}

pub struct ChunkedRangeCache {
    pub shared: Arc<(Mutex<CacheState>, Condvar)>,
    pub notify: Arc<Notify>,
}

impl ChunkedRangeCache {
    pub fn new(initial_total_len: Option<u64>) -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(CacheState::new(initial_total_len)),
                Condvar::new(),
            )),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn cancel(&self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            state.cancelled = true;
            state.chunks.clear();
            state.partial = None;
            state.downloaded_bytes = 0;
            state.priority_chunk = None;
            cvar.notify_all();
        }
        self.notify.notify_one();
    }

    pub fn in_outage(&self) -> bool {
        self.shared.0.lock().unwrap().outage
    }

    pub fn stats(&self) -> (u64, Option<u64>, Option<String>) {
        let (lock, _) = &*self.shared;
        let state = lock.lock().unwrap();
        (state.downloaded_bytes, state.total_len, state.error.clone())
    }

    /// Assembles the full downloaded audio bytes if all chunks finished without error.
    pub fn assemble_complete_bytes(&self) -> Option<Vec<u8>> {
        let (lock, _) = &*self.shared;
        let state = lock.lock().unwrap();
        if !state.finished_all || state.error.is_some() || state.chunks.is_empty() {
            return None;
        }
        let num_chunks = if let Some(total) = state.total_len {
            if total == 0 {
                return None;
            }
            total.div_ceil(CHUNK_SIZE) as usize
        } else {
            state.chunks.len()
        };
        let mut out = Vec::with_capacity(state.total_len.unwrap_or(0) as usize);
        for idx in 0..num_chunks {
            let chunk = state.chunks.get(&(idx as u64))?;
            out.extend_from_slice(chunk);
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// Blocks until enough of chunk 0 is available, or an error/cancellation occurs.
    pub fn wait_for_initial_chunk(&self) -> Result<(), String> {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap();
        loop {
            if state.cancelled {
                return Err("Playback cancelled".to_string());
            }
            if let Some(ref err) = state.error {
                return Err(err.clone());
            }
            let partial_ready = matches!(&state.partial,
                Some((0, bytes)) if bytes.len() as u64 >= INITIAL_READY_BYTES);
            if partial_ready || state.chunks.contains_key(&0) || state.finished_all {
                return Ok(());
            }
            let (guard, _) = cvar
                .wait_timeout(state, Duration::from_millis(100))
                .unwrap();
            state = guard;
        }
    }
}

pub fn parse_content_range_total(val: &str) -> Option<u64> {
    let slash = val.rfind('/')?;
    let total_part = val[slash + 1..].trim();
    if total_part == "*" {
        return None;
    }
    total_part.parse::<u64>().ok()
}

fn next_missing_chunk(state: &CacheState) -> Option<u64> {
    if let Some(prio) = state.priority_chunk {
        if !state.chunks.contains_key(&prio) {
            return Some(prio);
        }
    }
    if let Some(len) = state.total_len {
        let total_chunks = len.div_ceil(CHUNK_SIZE);
        let start = state.read_chunk.min(total_chunks);
        let missing = |idx: &u64| !state.chunks.contains_key(idx);
        if len <= MAX_IN_MEMORY_BYTES {
            // What a jump forward skipped is fetched once the rest is there.
            return (start..total_chunks).chain(0..start).find(missing);
        }
        // Too long to keep: only what is about to play, or the chunks dropped to make
        // room for the end would be fetched over and over.
        (start..total_chunks.min(start + LONG_TRACK_AHEAD_CHUNKS)).find(missing)
    } else {
        // Total length unknown: advance sequentially past the highest fetched chunk.
        let mut idx = state.next_seq_chunk;
        while state.chunks.contains_key(&idx) {
            idx += 1;
        }
        (idx < state.read_chunk + LONG_TRACK_AHEAD_CHUNKS).then_some(idx)
    }
}

/// Whether nothing is left to fetch, as opposed to enough being there for now.
fn all_chunks_here(state: &CacheState) -> bool {
    state
        .total_len
        .is_some_and(|len| state.chunks.len() as u64 >= len.div_ceil(CHUNK_SIZE))
}

/// An HTTP client plus the headers its stream URL requires. The headers are sent
/// per request so that one client (and its open connections) can serve many streams.
#[derive(Clone)]
pub struct StreamHttp {
    pub client: reqwest::Client,
    pub headers: HeaderMap,
}

impl From<reqwest::Client> for StreamHttp {
    fn from(client: reqwest::Client) -> Self {
        Self {
            client,
            headers: HeaderMap::new(),
        }
    }
}

pub struct RefreshedStream {
    pub url: String,
    pub http: StreamHttp,
    pub total_len: Option<u64>,
}

pub type StreamRefreshFn = Arc<dyn Fn() -> Result<RefreshedStream, String> + Send + Sync>;

fn insert_chunk_locked(state: &mut CacheState, chunk_idx: u64, chunk_vec: Vec<u8>, cvar: &Condvar) {
    let chunk_len = chunk_vec.len() as u64;
    if !state.chunks.contains_key(&chunk_idx) {
        state.downloaded_bytes += chunk_len;
        state.chunks.insert(chunk_idx, chunk_vec);
    }
    if chunk_idx >= state.next_seq_chunk {
        state.next_seq_chunk = chunk_idx + 1;
    }
    // Keep in-memory buffers bounded for very long tracks/videos.
    while state.downloaded_bytes > MAX_IN_MEMORY_BYTES && state.chunks.len() > 2 {
        let prio = state.priority_chunk;
        let read = state.read_chunk;
        let spare = |&k: &u64| k != chunk_idx && k != read && Some(k) != prio;
        // What was played longest ago goes first, then what is furthest ahead.
        let victim = state
            .chunks
            .keys()
            .copied()
            .find(|k| *k < read && spare(k))
            .or_else(|| state.chunks.keys().copied().rev().find(spare));
        if let Some(v) = victim {
            if let Some(removed) = state.chunks.remove(&v) {
                state.downloaded_bytes =
                    state.downloaded_bytes.saturating_sub(removed.len() as u64);
            }
        } else {
            break;
        }
    }
    if state.priority_chunk == Some(chunk_idx) {
        state.priority_chunk = None;
    }
    if all_chunks_here(state) {
        state.finished_all = true;
    }
    cvar.notify_all();
}

/// Waits before trying again during an outage that began at `since`. False once
/// `patience` is used up. The caller checks for a cancelled download.
async fn sit_out_outage(
    shared: &(Mutex<CacheState>, Condvar),
    notify: &Notify,
    since: &mut Option<Instant>,
    patience: Duration,
) -> bool {
    if since.get_or_insert_with(Instant::now).elapsed() >= patience {
        return false;
    }
    shared.0.lock().unwrap().outage = true;
    let pause = tokio::time::sleep(OUTAGE_RETRY.min(patience));
    tokio::pin!(pause);
    loop {
        tokio::select! {
            _ = &mut pause => return true,
            // The reader asks for its chunk over and over; only cancelling ends the wait.
            _ = notify.notified() => {
                if shared.0.lock().unwrap().cancelled {
                    return true;
                }
            }
        }
    }
}

pub async fn download_chunks_task(
    http: StreamHttp,
    url: String,
    shared: Arc<(Mutex<CacheState>, Condvar)>,
    notify: Arc<Notify>,
    refresher: Option<StreamRefreshFn>,
) {
    download_chunks(http, url, shared, notify, refresher, OUTAGE_PATIENCE).await
}

async fn download_chunks(
    mut http: StreamHttp,
    mut url: String,
    shared: Arc<(Mutex<CacheState>, Condvar)>,
    notify: Arc<Notify>,
    refresher: Option<StreamRefreshFn>,
    patience: Duration,
) {
    let mut outage_since: Option<Instant> = None;
    let mut same_url_403_retries: u32 = 0;
    let mut refresh_count: u32 = 0;
    let mut transient_retries: u32 = 0;

    'outer: loop {
        let (next, total_len) = {
            let (lock, _) = &*shared;
            let mut state = lock.lock().unwrap();
            if state.cancelled {
                break;
            }
            if let Some(prio) = state.priority_chunk {
                if state.chunks.contains_key(&prio) {
                    state.priority_chunk = None;
                }
            }
            let next = next_missing_chunk(&state);
            if next.is_none() && all_chunks_here(&state) {
                state.finished_all = true;
                shared.1.notify_all();
                break;
            }
            (next, state.total_len)
        };

        let Some(chunk_idx) = next else {
            // Enough is loaded ahead: go on when the reader moves.
            notify.notified().await;
            continue;
        };

        let start = chunk_idx * CHUNK_SIZE;
        if let Some(total) = total_len {
            if start >= total {
                let (lock, cvar) = &*shared;
                let mut state = lock.lock().unwrap();
                state.finished_all = true;
                cvar.notify_all();
                break;
            }
        }

        // Issue a bounded 2 MiB Range request to bypass YouTube googlevideo's
        // open-ended GET throttling (~32 KiB/s) while keeping request count low.
        let end = match total_len {
            Some(total) if total > 0 => (start + STREAM_WINDOW_BYTES - 1).min(total - 1),
            _ => start + STREAM_WINDOW_BYTES - 1,
        };
        let window_len = end - start + 1;
        let req = http
            .client
            .get(&url)
            .headers(http.headers.clone())
            .header(RANGE, format!("bytes={}-{}", start, end));

        let mut resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                if transient_retries < 3 {
                    let delay_ms = 300u64 * (1u64 << transient_retries);
                    transient_retries += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                        _ = notify.notified() => {}
                    }
                    continue;
                }
                if sit_out_outage(&shared, &notify, &mut outage_since, patience).await {
                    continue;
                }
                let (lock, cvar) = &*shared;
                let mut state = lock.lock().unwrap();
                state.error = Some(format!("HTTP request error: {}", e));
                cvar.notify_all();
                break;
            }
        };

        let status = resp.status();
        if status.as_u16() == 403 {
            eprintln!("[chunk-cache] HTTP 403 at offset {start} (refresh={refresh_count})");
            const MAX_403_REFRESHES: u32 = 4;
            if same_url_403_retries == 0 && (refresher.is_none() || start > 0) {
                same_url_403_retries += 1;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                    _ = notify.notified() => {}
                }
                continue;
            }
            if let Some(ref refresh_fn) = refresher {
                if refresh_count < MAX_403_REFRESHES {
                    refresh_count += 1;
                    same_url_403_retries = 0;
                    if refresh_count > 1 {
                        let delay_ms = 200u64 * u64::from(refresh_count - 1);
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                            _ = notify.notified() => {}
                        }
                    }
                    if shared.0.lock().unwrap().cancelled {
                        break;
                    }
                    let rf = Arc::clone(refresh_fn);
                    let refreshed = tokio::task::spawn_blocking(move || rf()).await;
                    if shared.0.lock().unwrap().cancelled {
                        break;
                    }
                    match refreshed {
                        Ok(Ok(new_stream)) => {
                            let compatible = chunk_idx == 0
                                || total_len.is_none()
                                || new_stream.total_len.is_none()
                                || new_stream.total_len == total_len;
                            if compatible {
                                url = new_stream.url;
                                http = new_stream.http;
                                if chunk_idx == 0 {
                                    if let Some(new_total) = new_stream.total_len {
                                        shared.0.lock().unwrap().total_len = Some(new_total);
                                    }
                                }
                                continue;
                            }
                            if refresh_count < MAX_403_REFRESHES {
                                continue;
                            }
                            let (lock, cvar) = &*shared;
                            let mut state = lock.lock().unwrap();
                            state.error = Some(format!(
                                "HTTP error {} at offset {} (refreshed stream size mismatch)",
                                status, start
                            ));
                            cvar.notify_all();
                            break;
                        }
                        _ if refresh_count < MAX_403_REFRESHES => {
                            continue;
                        }
                        // The new network may not carry anything yet.
                        Ok(Err(_))
                            if sit_out_outage(&shared, &notify, &mut outage_since, patience)
                                .await =>
                        {
                            refresh_count -= 1;
                            continue;
                        }
                        _ => {
                            let (lock, cvar) = &*shared;
                            let mut state = lock.lock().unwrap();
                            state.error =
                                Some(format!("HTTP error {} at offset {}", status, start));
                            cvar.notify_all();
                            break;
                        }
                    }
                }
            } else if same_url_403_retries < 4 {
                same_url_403_retries += 1;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(300)) => {}
                    _ = notify.notified() => {}
                }
                continue;
            }
            let (lock, cvar) = &*shared;
            let mut state = lock.lock().unwrap();
            state.error = Some(format!("HTTP error {} at offset {}", status, start));
            cvar.notify_all();
            break;
        }
        if status.as_u16() == 416 && chunk_idx > 0 {
            let (lock, cvar) = &*shared;
            let mut state = lock.lock().unwrap();
            state.finished_all = true;
            cvar.notify_all();
            break;
        }
        if (status.as_u16() == 429 || status.is_server_error()) && transient_retries < 3 {
            let delay_ms = 300u64 * (1u64 << transient_retries);
            transient_retries += 1;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                _ = notify.notified() => {}
            }
            continue;
        }
        if status.as_u16() != 200 && status.as_u16() != 206 {
            let (lock, cvar) = &*shared;
            let mut state = lock.lock().unwrap();
            state.error = Some(format!("HTTP error {} at offset {}", status, start));
            cvar.notify_all();
            break;
        }

        let mut parsed_total = total_len;
        if parsed_total.is_none() {
            if let Some(cr) = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
            {
                parsed_total = parse_content_range_total(cr);
            } else if status.as_u16() == 200 {
                parsed_total = resp
                    .headers()
                    .get(CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
            }
        }
        if let Some(t) = parsed_total {
            let (lock, _) = &*shared;
            let mut state = lock.lock().unwrap();
            if state.cancelled {
                break;
            }
            state.total_len = Some(t);
        }

        same_url_403_retries = 0;
        shared.0.lock().unwrap().outage = false;

        // If server ignored Range on a non-zero start and returned 200 OK,
        // stream from byte 0 (chunk 0) instead of overwriting chunk_idx.
        let mut cur_chunk_idx = if status.as_u16() == 200 && start > 0 {
            0
        } else {
            chunk_idx
        };
        let chunk_sz = CHUNK_SIZE as usize;
        shared.0.lock().unwrap().partial = Some((cur_chunk_idx, Vec::with_capacity(chunk_sz)));
        let mut window_bytes_read: u64 = 0;

        loop {
            let next_piece = tokio::select! {
                res = resp.chunk() => res,
                _ = notify.notified() => {
                    let (lock, _) = &*shared;
                    let state = lock.lock().unwrap();
                    if state.cancelled {
                        break 'outer;
                    }
                    if let Some(prio) = state.priority_chunk {
                        if !state.chunks.contains_key(&prio)
                            && (prio < cur_chunk_idx || prio > cur_chunk_idx + 2)
                        {
                            continue 'outer;
                        }
                    }
                    continue;
                }
            };

            match next_piece {
                Ok(Some(bytes)) => {
                    window_bytes_read += bytes.len() as u64;
                    let (lock, cvar) = &*shared;
                    let mut state = lock.lock().unwrap();
                    if state.cancelled {
                        break 'outer;
                    }
                    let mut pending = state.partial.take().map(|(_, b)| b).unwrap_or_default();
                    pending.extend_from_slice(&bytes);
                    while pending.len() >= chunk_sz {
                        let mut tail = Vec::with_capacity(chunk_sz);
                        tail.extend_from_slice(&pending[chunk_sz..]);
                        pending.truncate(chunk_sz);
                        let full_chunk = std::mem::replace(&mut pending, tail);
                        insert_chunk_locked(&mut state, cur_chunk_idx, full_chunk, cvar);
                        transient_retries = 0;
                        refresh_count = 0;
                        outage_since = None;
                        cur_chunk_idx += 1;
                        if let Some(prio) = state.priority_chunk {
                            if !state.chunks.contains_key(&prio)
                                && (prio < cur_chunk_idx || prio > cur_chunk_idx + 2)
                            {
                                continue 'outer;
                            }
                        }
                    }
                    state.partial = Some((cur_chunk_idx, pending));
                    cvar.notify_all();
                }
                Ok(None) => {
                    let (lock, cvar) = &*shared;
                    let mut state = lock.lock().unwrap();
                    if state.cancelled {
                        break 'outer;
                    }
                    let pending = state.partial.take().map(|(_, b)| b).unwrap_or_default();
                    let tail_len = pending.len() as u64;
                    if !pending.is_empty() {
                        insert_chunk_locked(&mut state, cur_chunk_idx, pending, cvar);
                    }
                    let reached_end = (status.as_u16() == 200
                        && (start == 0 || cur_chunk_idx == 0))
                        || match state.total_len {
                            // The end of the file is not the end of the download
                            // when a jump forward left a gap.
                            Some(_) => all_chunks_here(&state),
                            None if status.as_u16() == 200 || window_bytes_read < window_len => {
                                state.total_len = Some(cur_chunk_idx * CHUNK_SIZE + tail_len);
                                true
                            }
                            None => false,
                        };
                    if reached_end {
                        state.finished_all = true;
                        cvar.notify_all();
                        break 'outer;
                    }
                    // Server ended 206 early before total_len: resume from next missing chunk.
                    continue 'outer;
                }
                Err(e) => {
                    if transient_retries < 3 {
                        let delay_ms = 300u64 * (1u64 << transient_retries);
                        transient_retries += 1;
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                            _ = notify.notified() => {}
                        }
                        continue 'outer;
                    }
                    if sit_out_outage(&shared, &notify, &mut outage_since, patience).await {
                        continue 'outer;
                    }
                    let (lock, cvar) = &*shared;
                    let mut state = lock.lock().unwrap();
                    state.error = Some(format!("HTTP body read error: {}", e));
                    cvar.notify_all();
                    break 'outer;
                }
            }
        }
    }
}

pub struct ChunkedMediaSource {
    shared: Arc<(Mutex<CacheState>, Condvar)>,
    notify: Arc<Notify>,
    pos: u64,
}

impl ChunkedMediaSource {
    pub fn new(shared: Arc<(Mutex<CacheState>, Condvar)>, notify: Arc<Notify>) -> Self {
        Self {
            shared,
            notify,
            pos: 0,
        }
    }
}

impl Read for ChunkedMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap();
        loop {
            if state.cancelled {
                return Ok(0);
            }
            if let Some(ref err) = state.error {
                return Err(io::Error::other(err.clone()));
            }
            if let Some(total) = state.total_len {
                if self.pos >= total {
                    return Ok(0);
                }
            }

            let chunk_idx = self.pos / CHUNK_SIZE;
            let within = (self.pos % CHUNK_SIZE) as usize;
            if state.read_chunk != chunk_idx {
                state.read_chunk = chunk_idx;
                self.notify.notify_one();
            }

            if let Some(chunk) = state.chunks.get(&chunk_idx) {
                if within < chunk.len() {
                    let avail = chunk.len() - within;
                    let to_copy = avail.min(buf.len());
                    buf[..to_copy].copy_from_slice(&chunk[within..within + to_copy]);
                    self.pos += to_copy as u64;
                    return Ok(to_copy);
                }
                if state.finished_all || (chunk.len() as u64) < CHUNK_SIZE {
                    return Ok(0);
                }
            } else if state.finished_all {
                return Ok(0);
            } else if let Some((_, bytes)) =
                state.partial.as_ref().filter(|(idx, _)| *idx == chunk_idx)
            {
                if within < bytes.len() {
                    let to_copy = (bytes.len() - within).min(buf.len());
                    buf[..to_copy].copy_from_slice(&bytes[within..within + to_copy]);
                    self.pos += to_copy as u64;
                    return Ok(to_copy);
                }
            }

            state.priority_chunk = Some(chunk_idx);
            self.notify.notify_one();

            let (guard, _) = cvar
                .wait_timeout(state, Duration::from_millis(100))
                .unwrap();
            state = guard;
        }
    }
}

impl Seek for ChunkedMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let (lock, _) = &*self.shared;
        let state = lock.lock().unwrap();
        let new_pos: i64 = match pos {
            SeekFrom::Start(offset) => offset as i64,
            SeekFrom::Current(offset) => self.pos as i64 + offset,
            SeekFrom::End(offset) => {
                if let Some(total) = state.total_len {
                    total as i64 + offset
                } else {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "total length unknown",
                    ));
                }
            }
        };
        if new_pos < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        let mut target = new_pos as u64;
        if let Some(total) = state.total_len {
            target = target.min(total);
        }
        self.pos = target;
        Ok(self.pos)
    }
}

impl MediaSource for ChunkedMediaSource {
    fn is_seekable(&self) -> bool {
        self.byte_len().is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap().total_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_releases_in_memory_chunks() {
        let cache = ChunkedRangeCache::new(Some(CHUNK_SIZE * 2));
        {
            let (lock, _) = &*cache.shared;
            let mut state = lock.lock().unwrap();
            state.chunks.insert(0, vec![0xAA; 1024]);
            state.chunks.insert(1, vec![0xBB; 1024]);
            state.downloaded_bytes = 2048;
        }
        cache.cancel();
        let (lock, _) = &*cache.shared;
        let state = lock.lock().unwrap();
        assert!(state.cancelled);
        assert!(state.chunks.is_empty());
        assert_eq!(state.downloaded_bytes, 0);
    }

    #[test]
    fn parse_content_range_extracts_total() {
        assert_eq!(
            parse_content_range_total("bytes 0-524287/3842100"),
            Some(3842100)
        );
        assert_eq!(parse_content_range_total("bytes 0-10/*"), None);
        assert_eq!(parse_content_range_total("invalid"), None);
    }

    #[test]
    fn chunked_source_reads_and_seeks_across_chunks() {
        let cache = ChunkedRangeCache::new(Some(CHUNK_SIZE + 10));
        {
            let (lock, _) = &*cache.shared;
            let mut state = lock.lock().unwrap();
            state.chunks.insert(0, vec![0xAA; CHUNK_SIZE as usize]);
            state.chunks.insert(1, vec![0xBB; 10]);
            state.finished_all = true;
        }

        let mut src = ChunkedMediaSource::new(Arc::clone(&cache.shared), Arc::clone(&cache.notify));
        assert!(src.is_seekable());
        assert_eq!(src.byte_len(), Some(CHUNK_SIZE + 10));

        // Seek near end of chunk 0 and read across boundary into chunk 1
        let pos = src.seek(SeekFrom::Start(CHUNK_SIZE - 4)).unwrap();
        assert_eq!(pos, CHUNK_SIZE - 4);

        let mut buf = [0u8; 8];
        let n1 = src.read(&mut buf[..4]).unwrap();
        assert_eq!(n1, 4);
        assert_eq!(&buf[..4], &[0xAA; 4]);

        let n2 = src.read(&mut buf[4..8]).unwrap();
        assert_eq!(n2, 4);
        assert_eq!(&buf[4..8], &[0xBB; 4]);

        // Seek from end
        let end_pos = src.seek(SeekFrom::End(-2)).unwrap();
        assert_eq!(end_pos, CHUNK_SIZE + 8);
        let mut tail = [0u8; 4];
        let n3 = src.read(&mut tail).unwrap();
        assert_eq!(n3, 2);
        assert_eq!(&tail[..2], &[0xBB; 2]);
    }

    #[test]
    fn chunked_source_reads_partial_chunk_then_waits_for_the_rest() {
        let cache = ChunkedRangeCache::new(Some(6));
        cache.shared.0.lock().unwrap().partial = Some((0, vec![1, 2, 3, 4]));
        let mut src = ChunkedMediaSource::new(Arc::clone(&cache.shared), Arc::clone(&cache.notify));
        let mut buf = [0u8; 8];
        assert_eq!(src.read(&mut buf).unwrap(), 4);
        assert_eq!(&buf[..4], &[1, 2, 3, 4]);

        // At the end of what has arrived it must wait, not report end of file.
        let shared = Arc::clone(&cache.shared);
        let feeder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let mut state = shared.0.lock().unwrap();
            state.partial = None;
            state.chunks.insert(0, vec![1, 2, 3, 4, 5, 6]);
            state.finished_all = true;
            shared.1.notify_all();
        });
        assert_eq!(src.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], &[5, 6]);
        assert_eq!(src.read(&mut buf).unwrap(), 0);
        feeder.join().unwrap();
    }

    #[test]
    fn next_missing_chunk_skips_evicted_chunks_behind_read_cursor() {
        let mut state = CacheState::new(Some(CHUNK_SIZE * 5));
        state.chunks.insert(2, vec![0; 4]);
        state.chunks.insert(3, vec![0; 4]);
        state.read_chunk = 2;
        assert_eq!(next_missing_chunk(&state), Some(4));

        // What was skipped comes last.
        state.chunks.insert(4, vec![0; 4]);
        assert_eq!(next_missing_chunk(&state), Some(0));

        // Of a track too long to keep, only what comes up next is fetched.
        state.total_len = Some(MAX_IN_MEMORY_BYTES * 2);
        assert_eq!(next_missing_chunk(&state), Some(5));
        for idx in 5..2 + LONG_TRACK_AHEAD_CHUNKS {
            state.chunks.insert(idx, Vec::new());
        }
        assert_eq!(next_missing_chunk(&state), None);
        assert!(!all_chunks_here(&state));

        // Explicit priority_chunk behind read_chunk is still fetched.
        state.priority_chunk = Some(0);
        assert_eq!(next_missing_chunk(&state), Some(0));
    }

    #[test]
    fn next_missing_chunk_advances_sequentially_when_total_len_unknown() {
        let mut state = CacheState::new(None);
        assert_eq!(next_missing_chunk(&state), Some(0));
        state.chunks.insert(0, vec![0; CHUNK_SIZE as usize]);
        state.next_seq_chunk = 1;
        assert_eq!(next_missing_chunk(&state), Some(1));
    }

    async fn spawn_range_test_server(
        body: Vec<u8>,
        fail_first_offset: Option<u64>,
        max_response_bytes: Option<usize>,
    ) -> (
        String,
        String,
        Arc<std::sync::atomic::AtomicUsize>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let bad_url = format!("http://{}/bad", addr);
        let good_url = format!("http://{}/good", addr);
        let req_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let req_count_srv = Arc::clone(&req_count);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let body = body.clone();
                let req_count_conn = Arc::clone(&req_count_srv);
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    req_count_conn.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let is_bad = first_line.contains("/bad");
                    let mut has_range = false;
                    let mut range_start: u64 = 0;
                    let mut range_end: u64 = body.len().saturating_sub(1) as u64;
                    for line in req.lines() {
                        if let Some(val) = line
                            .strip_prefix("range: bytes=")
                            .or_else(|| line.strip_prefix("Range: bytes="))
                        {
                            has_range = true;
                            let mut parts = val.trim().split('-');
                            if let Some(s) = parts.next().and_then(|p| p.parse::<u64>().ok()) {
                                range_start = s;
                            }
                            if let Some(e) = parts.next().and_then(|p| p.parse::<u64>().ok()) {
                                range_end = e.min(body.len().saturating_sub(1) as u64);
                            }
                        }
                    }
                    if is_bad && fail_first_offset == Some(range_start) {
                        let resp =
                            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    if let Some(cap) = max_response_bytes {
                        let capped_end = range_start.saturating_add(cap as u64).saturating_sub(1);
                        range_end = range_end.min(capped_end);
                    }
                    let slice = &body[range_start as usize..=range_end as usize];
                    let hdr = if has_range || max_response_bytes.is_some() {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            range_start,
                            range_end,
                            body.len(),
                            slice.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            slice.len()
                        )
                    };
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(slice).await;
                });
            }
        });
        (bad_url, good_url, req_count, handle)
    }

    #[tokio::test]
    async fn download_resumes_after_an_outage() {
        let data: Vec<u8> = (0..2048u32).map(|i| (i % 251) as u8).collect();
        let (_bad, good_url, _reqs, server) =
            spawn_range_test_server(data.clone(), None, None).await;
        // Nothing listens here, like a phone without signal.
        let dead_url = "http://127.0.0.1:1/x".to_string();
        let cache = Arc::new(ChunkedRangeCache::new(Some(data.len() as u64)));

        let mut since = None;
        let short = Duration::from_millis(50);
        assert!(sit_out_outage(&cache.shared, &cache.notify, &mut since, short).await);
        assert!(cache.in_outage());
        assert!(!sit_out_outage(&cache.shared, &cache.notify, &mut since, short).await);

        download_chunks(
            reqwest::Client::new().into(),
            good_url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            None,
            short,
        )
        .await;
        assert!(!cache.in_outage());
        assert_eq!(cache.assemble_complete_bytes(), Some(data));

        // A cancelled download does not wait for the signal.
        let gone = Arc::new(ChunkedRangeCache::new(None));
        let task = tokio::spawn(download_chunks(
            reqwest::Client::new().into(),
            dead_url,
            Arc::clone(&gone.shared),
            Arc::clone(&gone.notify),
            None,
            Duration::from_secs(60),
        ));
        while !gone.in_outage() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(gone.stats().2.is_none());
        gone.cancel();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("stops at once")
            .unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn download_refreshes_stream_on_403_at_nonzero_offset() {
        let total = (CHUNK_SIZE as usize) + 1024;
        let data: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        let (bad_url, good_url, _reqs, server) =
            spawn_range_test_server(data.clone(), Some(CHUNK_SIZE), Some(CHUNK_SIZE as usize))
                .await;
        let cache = Arc::new(ChunkedRangeCache::new(Some(total as u64)));
        let refreshed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let refreshed_cb = Arc::clone(&refreshed);
        let good_cb = good_url.clone();
        let refresher: StreamRefreshFn = Arc::new(move || {
            refreshed_cb.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(RefreshedStream {
                url: good_cb.clone(),
                http: reqwest::Client::new().into(),
                total_len: Some(total as u64),
            })
        });

        download_chunks_task(
            reqwest::Client::new().into(),
            bad_url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            Some(refresher),
        )
        .await;
        server.abort();

        assert_eq!(refreshed.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(cache.stats().2.is_none(), "expected no error after refresh");
        assert_eq!(cache.assemble_complete_bytes(), Some(data));
    }

    #[tokio::test]
    async fn download_refreshes_stream_on_403_at_offset_zero() {
        let total = 2048usize;
        let data: Vec<u8> = (0..total).map(|i| (i % 199) as u8).collect();
        let (bad_url, good_url, _reqs, server) =
            spawn_range_test_server(data.clone(), Some(0), None).await;
        let cache = Arc::new(ChunkedRangeCache::new(Some(total as u64)));
        let refreshed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let refreshed_cb = Arc::clone(&refreshed);
        let good_cb = good_url.clone();
        let refresher: StreamRefreshFn = Arc::new(move || {
            refreshed_cb.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(RefreshedStream {
                url: good_cb.clone(),
                http: reqwest::Client::new().into(),
                total_len: Some(total as u64),
            })
        });

        download_chunks_task(
            reqwest::Client::new().into(),
            bad_url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            Some(refresher),
        )
        .await;
        server.abort();

        assert_eq!(refreshed.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(cache.stats().2.is_none(), "expected no error after refresh");
        assert_eq!(cache.assemble_complete_bytes(), Some(data));
    }

    #[tokio::test]
    async fn download_streams_entire_body_in_single_request() {
        let total = (CHUNK_SIZE as usize) * 2 + 123;
        let data: Vec<u8> = (0..total).map(|i| (i % 241) as u8).collect();
        let (_bad_url, good_url, reqs, server) =
            spawn_range_test_server(data.clone(), None, None).await;
        let cache = Arc::new(ChunkedRangeCache::new(Some(total as u64)));

        download_chunks_task(
            reqwest::Client::new().into(),
            good_url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            None,
        )
        .await;
        server.abort();

        assert_eq!(reqs.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(cache.stats().2.is_none(), "expected no error");
        assert_eq!(cache.assemble_complete_bytes(), Some(data));
    }

    #[tokio::test]
    async fn download_streams_across_multiple_bounded_windows() {
        let total = (STREAM_WINDOW_BYTES as usize) + 12345;
        let data: Vec<u8> = (0..total).map(|i| (i % 239) as u8).collect();
        let (_bad_url, good_url, reqs, server) =
            spawn_range_test_server(data.clone(), None, None).await;
        let cache = Arc::new(ChunkedRangeCache::new(Some(total as u64)));

        download_chunks_task(
            reqwest::Client::new().into(),
            good_url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            None,
        )
        .await;
        server.abort();

        assert_eq!(reqs.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert!(cache.stats().2.is_none(), "expected no error");
        assert_eq!(cache.assemble_complete_bytes(), Some(data));
    }

    /// Downloads `mib` MiB while reading all of it, and returns the number of requests.
    async fn read_through(mib: usize, pause_every: usize) -> usize {
        let data: Vec<u8> = (0..mib * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let len = data.len();
        let (_bad, url, reqs, server) = spawn_range_test_server(data, None, None).await;
        let cache = ChunkedRangeCache::new(Some(len as u64));
        let mut src = ChunkedMediaSource::new(Arc::clone(&cache.shared), Arc::clone(&cache.notify));
        let task = tokio::spawn(download_chunks(
            reqwest::Client::new().into(),
            url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            None,
            Duration::ZERO,
        ));
        tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; 65536];
            let (mut pos, mut reads) = (0usize, 0usize);
            loop {
                let n = src.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                assert!(
                    (0..n).all(|i| buf[i] == ((pos + i) % 251) as u8),
                    "at {pos}"
                );
                pos += n;
                reads += 1;
                if reads.is_multiple_of(pause_every) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            assert_eq!(pos, len, "the track ended early");
        })
        .await
        .unwrap();
        cache.cancel();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("the download outlives its track")
            .unwrap();
        server.abort();
        reqs.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn long_tracks_play_to_the_end_without_loading_twice() {
        let needed = (40 * 1024 * 1024u64).div_ceil(STREAM_WINDOW_BYTES) as usize;
        let requests = read_through(40, 2).await;
        assert!(requests <= needed * 2, "{requests} requests for {needed}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn jumping_to_the_end_and_back_keeps_the_track_going() {
        let data: Vec<u8> = (0..8 * 1024 * 1024usize).map(|i| (i % 251) as u8).collect();
        let len = data.len() as u64;
        let (_bad, url, _reqs, server) = spawn_range_test_server(data.clone(), None, None).await;
        let cache = ChunkedRangeCache::new(Some(len));
        let mut src = ChunkedMediaSource::new(Arc::clone(&cache.shared), Arc::clone(&cache.notify));
        let reader = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; 4096];
            src.seek(SeekFrom::Start(len - 4096)).unwrap();
            src.read_exact(&mut buf).unwrap();
            assert_eq!(src.read(&mut buf).unwrap(), 0);
            std::thread::sleep(Duration::from_millis(100));
            src.seek(SeekFrom::Start(len / 2)).unwrap();
            assert!(src.read(&mut buf).unwrap() > 0, "the track ended early");
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        download_chunks(
            reqwest::Client::new().into(),
            url,
            Arc::clone(&cache.shared),
            Arc::clone(&cache.notify),
            None,
            Duration::ZERO,
        )
        .await;
        reader.await.unwrap();
        assert_eq!(cache.assemble_complete_bytes(), Some(data));
        server.abort();
    }
}
