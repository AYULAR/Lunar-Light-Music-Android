use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use llm_core::{
    AudioCodecPreference, AudioSourceResolver, DspSettings, PlaybackSnapshot, PlaybackStatus,
    ResolvedAudioStream, StreamQuality, Track,
};
use llm_storage::{CachedAudioEntry, CachedAudioMeta, DiskLruCache};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use rubato::{FftFixedInOut, Resampler};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::runtime::Handle;
use tokio::task::JoinHandle as TokioJoinHandle;

use crate::chunk_cache::{
    download_chunks_task, ChunkedMediaSource, ChunkedRangeCache, RefreshedStream, StreamHttp,
    StreamRefreshFn, OUTAGE_PATIENCE, OUTAGE_RETRY,
};
use crate::crossfade::equal_power_gains;
use crate::dsp::MasterDspChain;
use crate::pitch_tempo::PitchTempoProcessor;
use crate::visualizer::{VizAnalyzer, VIZ_BANDS};

const RING_BUFFER_MS: usize = 160;
const PREBUFFER_MS: usize = 60;
const NO_SEEK_MS: u64 = u64::MAX;
const NO_AB_MS: u64 = u64::MAX;
const PREFETCH_TTL: Duration = Duration::from_secs(15 * 60);
const PREFETCH_MAX_ENTRIES: usize = 4;

/// Says whether the device is on mobile data right now, or `None` while offline.
pub type MobileDataCheck = Box<dyn Fn() -> Option<bool> + Send + Sync>;

/// Whether a saved copy should play. Only a reduced one is ever passed over, and
/// only when a better one can be fetched; offline it is the only one there is.
fn cached_copy_is_fine(low_quality: bool, wanted: Option<StreamQuality>) -> bool {
    !low_quality || wanted != Some(StreamQuality::High)
}

struct PrefetchedStream {
    resolved: ResolvedAudioStream,
    quality: StreamQuality,
    fetched_at: Instant,
}

struct DeckMetrics {
    paused: AtomicBool,
    quit: AtomicBool,
    prebuffered: AtomicBool,
    decode_finished: AtomicBool,
    flush_ring: AtomicBool,
    pending_seek_ms: AtomicU64,
    played_milli_frames: AtomicU64,
    underrun_count: AtomicU64,
    pcm_buffered_samples: AtomicU64,
    speed_bits: AtomicU32,
    detected_duration_ms: AtomicU64,
    decode_error: Mutex<Option<String>>,
}

impl DeckMetrics {
    fn new(speed: f32) -> Self {
        Self {
            paused: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            prebuffered: AtomicBool::new(false),
            decode_finished: AtomicBool::new(false),
            flush_ring: AtomicBool::new(false),
            pending_seek_ms: AtomicU64::new(NO_SEEK_MS),
            played_milli_frames: AtomicU64::new(0),
            underrun_count: AtomicU64::new(0),
            pcm_buffered_samples: AtomicU64::new(0),
            speed_bits: AtomicU32::new(speed.to_bits()),
            detected_duration_ms: AtomicU64::new(0),
            decode_error: Mutex::new(None),
        }
    }
}

struct ActiveSession {
    session_id: u64,
    track: Track,
    codec_label: String,
    crossfade_frames: u64,
    cache: Option<Arc<ChunkedRangeCache>>,
    metrics: Arc<DeckMetrics>,
    dl_task: Option<TokioJoinHandle<()>>,
    dec_thread: Option<JoinHandle<()>>,
    resolve_task: Option<TokioJoinHandle<()>>,
}

struct SharedControl {
    mixer_available: AtomicBool,
    /// Output format after a recovery that changed it, until the engine adopts it.
    new_format: Mutex<Option<(u32, usize)>>,
    /// Seconds over which a track fades in when it starts, as `f32` bits.
    fade_in_bits: AtomicU32,
    #[cfg(target_os = "android")]
    android_out_rate: AtomicU32,
    #[cfg(target_os = "android")]
    android_out_channels: AtomicUsize,
    volume_bits: AtomicU32,
    muted: AtomicBool,
    dsp_gen: AtomicU64,
    pitch_tempo_gen: AtomicU64,
    dsp_settings: Mutex<DspSettings>,
    ab_a_ms: AtomicU64,
    ab_b_ms: AtomicU64,
    preferred_codec: AtomicU8,
    /// Stream smaller files while on mobile data.
    mobile_data_saver: AtomicBool,
    /// Asked before each track. Unset (desktop): never on mobile data.
    mobile_data_check: OnceLock<MobileDataCheck>,
    /// Client to download streams with. Unset: a new client per track.
    stream_client: OnceLock<reqwest::Client>,
    /// True while the mixer callback has nothing to output (paused or no track).
    #[cfg(target_os = "android")]
    output_idle: AtomicBool,
    #[cfg(target_os = "android")]
    wake_tx: OnceLock<mpsc::Sender<MixerOwnerControl>>,
}

impl SharedControl {
    fn new(volume: f32) -> Self {
        Self {
            // Provisional until the mixer owner reports its init result in
            // `AudioEngine::create`; the engine is not exposed before then.
            mixer_available: AtomicBool::new(true),
            new_format: Mutex::new(None),
            fade_in_bits: AtomicU32::new(0),
            #[cfg(target_os = "android")]
            android_out_rate: AtomicU32::new(48000),
            #[cfg(target_os = "android")]
            android_out_channels: AtomicUsize::new(2),
            volume_bits: AtomicU32::new(volume.to_bits()),
            muted: AtomicBool::new(false),
            dsp_gen: AtomicU64::new(1),
            pitch_tempo_gen: AtomicU64::new(1),
            dsp_settings: Mutex::new(DspSettings::default()),
            ab_a_ms: AtomicU64::new(NO_AB_MS),
            ab_b_ms: AtomicU64::new(NO_AB_MS),
            preferred_codec: AtomicU8::new(0),
            mobile_data_saver: AtomicBool::new(false),
            mobile_data_check: OnceLock::new(),
            stream_client: OnceLock::new(),
            #[cfg(target_os = "android")]
            output_idle: AtomicBool::new(false),
            #[cfg(target_os = "android")]
            wake_tx: OnceLock::new(),
        }
    }

    /// Restarts the output stream if it was suspended while nothing played.
    fn wake_output(&self) {
        #[cfg(target_os = "android")]
        if let Some(tx) = self.wake_tx.get() {
            let _ = tx.send(MixerOwnerControl::WakeOutput);
        }
    }
}

/// Init report from the mixer owner thread: chosen output format, or the
/// reason no stream could be started (surfaced to the UI as an error state).
#[cfg_attr(target_os = "android", allow(dead_code))]
struct MixerInit {
    sample_rate: u32,
    channels: usize,
    error: Option<String>,
}

enum MixerCommand {
    StartDeck {
        cons: HeapCons<f32>,
        metrics: Arc<DeckMetrics>,
        crossfade_frames: u64,
    },
    StopAll,
}

struct MixerDeckSlot {
    cons: HeapCons<f32>,
    metrics: Arc<DeckMetrics>,
    fade_in_frames: u64,
    faded_frames: u64,
}

impl MixerDeckSlot {
    fn new(cons: HeapCons<f32>, metrics: Arc<DeckMetrics>, fade_in_frames: u64) -> Self {
        Self {
            cons,
            metrics,
            fade_in_frames,
            faded_frames: 0,
        }
    }

    /// The gain of the next frame while the track fades in.
    fn fade_in_gain(&mut self) -> f32 {
        if self.faded_frames >= self.fade_in_frames {
            return 1.0;
        }
        self.faded_frames += 1;
        equal_power_gains(self.faded_frames as f32 / self.fade_in_frames as f32).1
    }
}

struct CrossfadeProgress {
    total_frames: u64,
    elapsed_frames: u64,
}

impl CrossfadeProgress {
    fn progress(&self) -> f32 {
        (self.elapsed_frames as f32 / self.total_frames.max(1) as f32).clamp(0.0, 1.0)
    }
}

struct EngineState {
    next_session_id: u64,
    status: PlaybackStatus,
    current_track: Option<Track>,
    codec_label: String,
    session: Option<ActiveSession>,
    outgoing_session: Option<ActiveSession>,
}

enum MixerOwnerControl {
    SwitchDevice {
        name: Option<String>,
        reply: mpsc::Sender<Result<(u32, usize), String>>,
    },
    RecoverStream,
    /// Playback is about to need the output: restart it if it was suspended.
    #[cfg(target_os = "android")]
    WakeOutput,
    Shutdown,
}

/// Enumerates deduplicated, sorted audio output device names from the default host.
pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    let mut names = std::collections::BTreeSet::new();
    for dev in devices {
        if let Ok(name) = dev.name() {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                names.insert(trimmed.to_string());
            }
        }
    }
    names.into_iter().collect()
}

/// Pure-Rust streaming audio engine (`symphonia` + `opus` + `cpal` + `ringbuf` + `rubato` + DSP).
pub struct AudioEngine {
    rt: Handle,
    resolver: Arc<dyn AudioSourceResolver>,
    state: Arc<Mutex<EngineState>>,
    shared: Arc<SharedControl>,
    out_rate: AtomicU32,
    out_channels: AtomicUsize,
    cmd_prod: Arc<Mutex<HeapProd<MixerCommand>>>,
    recycle_cons: Arc<Mutex<HeapCons<HeapCons<f32>>>>,
    viz_cons: Arc<Mutex<HeapCons<f32>>>,
    viz_analyzer: Mutex<VizAnalyzer>,
    mixer_ctrl_tx: Option<mpsc::Sender<MixerOwnerControl>>,
    mixer_thread: Option<JoinHandle<()>>,
    disk_cache: Option<Arc<DiskLruCache>>,
    prefetch_cache: Arc<Mutex<HashMap<String, PrefetchedStream>>>,
    prefetch_in_flight: Arc<Mutex<HashSet<String>>>,
}

impl AudioEngine {
    #[inline]
    fn current_out_rate(&self) -> u32 {
        #[cfg(target_os = "android")]
        {
            self.shared.android_out_rate.load(Ordering::Relaxed)
        }
        #[cfg(not(target_os = "android"))]
        {
            self.out_rate.load(Ordering::Relaxed)
        }
    }

    #[inline]
    fn current_out_channels(&self) -> usize {
        #[cfg(target_os = "android")]
        {
            self.shared.android_out_channels.load(Ordering::Relaxed)
        }
        #[cfg(not(target_os = "android"))]
        {
            self.out_channels.load(Ordering::Relaxed)
        }
    }

    pub fn new(rt: Handle, resolver: Arc<dyn AudioSourceResolver>) -> Self {
        Self::create(rt, resolver, None)
    }

    pub fn with_cache(
        rt: Handle,
        resolver: Arc<dyn AudioSourceResolver>,
        disk_cache: Arc<DiskLruCache>,
    ) -> Self {
        Self::create(rt, resolver, Some(disk_cache))
    }

    fn create(
        rt: Handle,
        resolver: Arc<dyn AudioSourceResolver>,
        disk_cache: Option<Arc<DiskLruCache>>,
    ) -> Self {
        let shared = Arc::new(SharedControl::new(0.85));

        let cmd_rb = HeapRb::<MixerCommand>::new(16);
        let (cmd_prod, cmd_cons) = cmd_rb.split();

        let recycle_rb = HeapRb::<HeapCons<f32>>::new(16);
        let (recycle_prod, recycle_cons) = recycle_rb.split();

        let viz_rb = HeapRb::<f32>::new(8192);
        let (viz_prod, viz_cons) = viz_rb.split();

        let (init_tx, init_rx) = mpsc::channel::<MixerInit>();
        let (ctrl_tx, ctrl_rx) = mpsc::channel::<MixerOwnerControl>();
        #[cfg(target_os = "android")]
        let _ = shared.wake_tx.set(ctrl_tx.clone());
        let ctrl_tx_err = ctrl_tx.clone();
        let shared_for_mixer = Arc::clone(&shared);

        let mixer_thread = std::thread::Builder::new()
            .name("llm-mixer-owner".to_string())
            .spawn(move || {
                run_mixer_owner(
                    shared_for_mixer,
                    cmd_cons,
                    recycle_prod,
                    viz_prod,
                    init_tx,
                    ctrl_rx,
                    ctrl_tx_err,
                );
            })
            .expect("Failed to spawn mixer thread");

        #[cfg(not(target_os = "android"))]
        let (out_rate, out_channels, initial_status) = {
            let init = init_rx.recv().unwrap_or(MixerInit {
                sample_rate: 48000,
                channels: 2,
                error: Some("Audio mixer thread failed to start".to_string()),
            });
            shared
                .mixer_available
                .store(init.error.is_none(), Ordering::Relaxed);
            let initial_status = match &init.error {
                Some(e) => PlaybackStatus::Error(e.clone()),
                None => PlaybackStatus::Idle,
            };
            (init.sample_rate, init.channels, initial_status)
        };
        #[cfg(target_os = "android")]
        let (out_rate, out_channels, initial_status) = {
            // Do not block Tauri setup/WebView creation on AAudio stream open.
            drop(init_rx);
            (48000u32, 2usize, PlaybackStatus::Idle)
        };

        Self {
            rt,
            resolver,
            state: Arc::new(Mutex::new(EngineState {
                next_session_id: 1,
                status: initial_status,
                current_track: None,
                codec_label: String::new(),
                session: None,
                outgoing_session: None,
            })),
            shared,
            out_rate: AtomicU32::new(out_rate),
            out_channels: AtomicUsize::new(out_channels),
            cmd_prod: Arc::new(Mutex::new(cmd_prod)),
            recycle_cons: Arc::new(Mutex::new(recycle_cons)),
            viz_cons: Arc::new(Mutex::new(viz_cons)),
            viz_analyzer: Mutex::new(VizAnalyzer::new()),
            mixer_ctrl_tx: Some(ctrl_tx),
            mixer_thread: Some(mixer_thread),
            disk_cache,
            prefetch_cache: Arc::new(Mutex::new(HashMap::new())),
            prefetch_in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn set_output_device(&self, name: Option<String>) -> Result<(), String> {
        let Some(ref tx) = self.mixer_ctrl_tx else {
            return Err("Audio mixer thread is not running".to_string());
        };
        let normalized = name.and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        });
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(MixerOwnerControl::SwitchDevice {
            name: normalized,
            reply: reply_tx,
        })
        .map_err(|_| "Audio mixer thread stopped".to_string())?;
        let (new_rate, new_ch) = reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out switching audio output device".to_string())??;
        if new_rate != self.current_out_rate() || new_ch != self.current_out_channels() {
            self.adopt_output_format(new_rate, new_ch);
        }
        Ok(())
    }

    /// Restarts the current track if the output came back in another format.
    /// Called regularly by whoever drives the engine.
    pub fn sync_output(&self) {
        let new_format = self.shared.new_format.lock().unwrap().take();
        if let Some((rate, channels)) = new_format {
            self.adopt_output_format(rate, channels);
        }
    }

    fn adopt_output_format(&self, rate: u32, channels: usize) {
        // Read with the old rate, which is what the position was counted in.
        let snap = self.snapshot();
        let was_paused = self.is_paused_intent();
        self.out_rate.store(rate, Ordering::Relaxed);
        self.out_channels.store(channels, Ordering::Relaxed);
        #[cfg(target_os = "android")]
        {
            self.shared.android_out_rate.store(rate, Ordering::Relaxed);
            self.shared
                .android_out_channels
                .store(channels, Ordering::Relaxed);
        }
        let Some(track) = snap.current_track else {
            return;
        };
        if matches!(
            snap.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Loading
        ) {
            self.start_track_internal(track, 0);
            if was_paused {
                self.set_paused(true);
            }
            if snap.position_secs > 0.5 {
                self.seek(snap.position_secs);
            }
        }
    }

    /// False while there is no audio device to play on.
    pub fn output_available(&self) -> bool {
        self.shared.mixer_available.load(Ordering::Relaxed)
    }

    /// Fades every track in over `secs` when it starts. 0 starts at full volume.
    pub fn set_fade_in(&self, secs: f32) {
        let secs = if secs.is_finite() {
            secs.clamp(0.0, 10.0)
        } else {
            0.0
        };
        self.shared
            .fade_in_bits
            .store(secs.to_bits(), Ordering::Relaxed);
    }

    fn drain_recycled(&self) {
        if let Ok(mut rc) = self.recycle_cons.try_lock() {
            while let Some(cons) = rc.try_pop() {
                drop(cons);
            }
        }
    }

    fn send_mixer_cmd(&self, cmd: MixerCommand) {
        self.drain_recycled();
        {
            let mut prod = self.cmd_prod.lock().unwrap();
            let _ = prod.try_push(cmd);
        }
        self.shared.wake_output();
    }

    pub fn apply_dsp_settings(&self, settings: DspSettings) {
        let (mixer_changed, pt_changed) = if let Ok(mut st) = self.shared.dsp_settings.lock() {
            let prev = *st;
            let mixer_changed = prev.eq_enabled != settings.eq_enabled
                || prev.eq_gains_db != settings.eq_gains_db
                || (prev.preamp_db - settings.preamp_db).abs() > 1e-4
                || prev.limiter_enabled != settings.limiter_enabled
                || prev.loudness_normalize != settings.loudness_normalize;
            let pt_changed = (prev.playback_speed - settings.playback_speed).abs() > 1e-4
                || prev.pitch_semitones != settings.pitch_semitones
                || prev.pitch_preserve_formant != settings.pitch_preserve_formant
                || prev.skip_silence != settings.skip_silence;
            *st = settings;
            (mixer_changed, pt_changed)
        } else {
            (false, false)
        };
        if mixer_changed {
            self.shared.dsp_gen.fetch_add(1, Ordering::Release);
        }
        if pt_changed {
            self.shared.pitch_tempo_gen.fetch_add(1, Ordering::Release);
        }
        let st = self.state.lock().unwrap();
        if let Some(ref sess) = st.session {
            sess.metrics.speed_bits.store(
                settings.playback_speed.clamp(0.5, 2.0).to_bits(),
                Ordering::Relaxed,
            );
        }
    }

    pub fn set_preferred_codec(&self, pref: AudioCodecPreference) {
        let code = match pref {
            AudioCodecPreference::Auto => 0,
            AudioCodecPreference::Opus => 1,
            AudioCodecPreference::Aac => 2,
        };
        self.shared.preferred_codec.store(code, Ordering::Relaxed);
    }

    pub fn set_mobile_data_saver(&self, on: bool) {
        self.shared.mobile_data_saver.store(on, Ordering::Relaxed);
    }

    /// Called on whichever thread starts a track, so it must be quick and must
    /// not take locks its callers may hold.
    pub fn set_mobile_data_check(&self, check: MobileDataCheck) {
        let _ = self.shared.mobile_data_check.set(check);
    }

    /// The quality to stream at right now, or `None` while offline.
    fn wanted_quality(&self) -> Option<StreamQuality> {
        let on_mobile_data = match self.shared.mobile_data_check.get() {
            Some(check) => check()?,
            None => false,
        };
        let saver = self.shared.mobile_data_saver.load(Ordering::Relaxed);
        Some(if on_mobile_data && saver {
            StreamQuality::DataSaver
        } else {
            StreamQuality::High
        })
    }

    fn current_preferred_codec(&self) -> AudioCodecPreference {
        match self.shared.preferred_codec.load(Ordering::Relaxed) {
            1 => AudioCodecPreference::Opus,
            2 => AudioCodecPreference::Aac,
            _ => AudioCodecPreference::Auto,
        }
    }

    /// Fills in the artist id on the live/current track (late resolution for
    /// tracks whose source metadata lacked it). No-op for other tracks.
    pub fn patch_track_artist_id(&self, video_id: &str, artist_id: &str) {
        let mut st = self.state.lock().unwrap();
        if st.current_track.as_ref().is_some_and(|t| t.id == video_id) {
            if let Some(t) = &mut st.current_track {
                if t.artist_id.is_none() {
                    t.artist_id = Some(artist_id.to_string());
                }
            }
        }
        if let Some(sess) = &mut st.session {
            if sess.track.id == video_id && sess.track.artist_id.is_none() {
                sess.track.artist_id = Some(artist_id.to_string());
            }
        }
    }

    pub fn set_ab_loop(&self, range: Option<(f64, f64)>) {
        match range {
            Some((a, b)) if b > a + 0.1 => {
                self.shared
                    .ab_a_ms
                    .store((a.max(0.0) * 1000.0).round() as u64, Ordering::Release);
                self.shared
                    .ab_b_ms
                    .store((b.max(0.0) * 1000.0).round() as u64, Ordering::Release);
            }
            _ => {
                self.shared.ab_a_ms.store(NO_AB_MS, Ordering::Release);
                self.shared.ab_b_ms.store(NO_AB_MS, Ordering::Release);
            }
        }
    }

    /// Drains all currently buffered audio samples from the mixer's lock-free ringbuffer
    /// and returns 48 FFT bands + bass energy reflecting live playback.
    pub fn poll_viz_bands(&self) -> Option<([f32; VIZ_BANDS], f32)> {
        let mut tmp = [0.0f32; 2048];
        let mut total_count = 0usize;
        let mut analyzer = self.viz_analyzer.lock().unwrap();
        {
            let Ok(mut cons) = self.viz_cons.try_lock() else {
                return None;
            };
            loop {
                let mut count = 0usize;
                while count < tmp.len() {
                    if let Some(s) = cons.try_pop() {
                        tmp[count] = s;
                        count += 1;
                    } else {
                        break;
                    }
                }
                if count == 0 {
                    break;
                }
                analyzer.push_samples(&tmp[..count]);
                total_count += count;
            }
        }
        if total_count == 0 {
            return None;
        }
        Some(analyzer.compute_bands())
    }

    /// Resolves a track URL in the background so it starts playing immediately when queued next.
    pub fn prefetch_track(&self, video_id: String) {
        if video_id.is_empty() {
            return;
        }
        let wanted = self.wanted_quality();
        let quality = wanted.unwrap_or_default();
        if let Some(ref dc) = self.disk_cache {
            if dc
                .peek(&video_id)
                .is_some_and(|m| cached_copy_is_fine(m.low_quality, wanted))
            {
                return;
            }
        }
        {
            let mut pc = self.prefetch_cache.lock().unwrap();
            pc.retain(|_, v| v.fetched_at.elapsed() < PREFETCH_TTL);
            if pc.get(&video_id).is_some_and(|p| p.quality == quality) {
                return;
            }
        }
        {
            let mut inflight = self.prefetch_in_flight.lock().unwrap();
            if !inflight.insert(video_id.clone()) {
                return;
            }
        }

        let resolver = Arc::clone(&self.resolver);
        let prefetch_cache = Arc::clone(&self.prefetch_cache);
        let prefetch_in_flight = Arc::clone(&self.prefetch_in_flight);
        let pref = self.current_preferred_codec();

        self.rt.spawn(async move {
            let vid = video_id.clone();
            let resolved = Self::resolve_with_fallback(&resolver, &vid, pref, quality).await;
            if let Ok(stream) = resolved {
                let mut pc = prefetch_cache.lock().unwrap();
                pc.retain(|_, v| v.fetched_at.elapsed() < PREFETCH_TTL);
                while pc.len() >= PREFETCH_MAX_ENTRIES {
                    let oldest_key = pc
                        .iter()
                        .min_by_key(|(_, v)| v.fetched_at)
                        .map(|(k, _)| k.clone());
                    if let Some(k) = oldest_key {
                        pc.remove(&k);
                    } else {
                        break;
                    }
                }
                pc.insert(
                    video_id.clone(),
                    PrefetchedStream {
                        resolved: stream,
                        quality,
                        fetched_at: Instant::now(),
                    },
                );
            }
            prefetch_in_flight.lock().unwrap().remove(&video_id);
        });
    }

    async fn resolve_with_fallback(
        resolver: &Arc<dyn AudioSourceResolver>,
        video_id: &str,
        pref: AudioCodecPreference,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        let prefer_aac_first = pref == AudioCodecPreference::Aac;
        let first_res = {
            let res_clone = Arc::clone(resolver);
            let vid = video_id.to_string();
            tokio::task::spawn_blocking(move || res_clone.resolve(&vid, prefer_aac_first, quality))
                .await
        };
        match first_res {
            Ok(Ok(stream)) => Ok(stream),
            Ok(Err(first_err)) => {
                let res_clone = Arc::clone(resolver);
                let vid = video_id.to_string();
                match tokio::task::spawn_blocking(move || {
                    res_clone.resolve(&vid, !prefer_aac_first, quality)
                })
                .await
                {
                    Ok(Ok(fallback_stream)) => Ok(fallback_stream),
                    Ok(Err(fallback_err)) => Err(format!(
                        "URL resolve failed: {} / fallback: {}",
                        first_err, fallback_err
                    )),
                    Err(e) => Err(format!("Resolver task panicked: {}", e)),
                }
            }
            Err(e) => Err(format!("Resolver task panicked: {}", e)),
        }
    }

    /// Like [`Self::resolve_with_fallback`], but on a phone without a connection it
    /// keeps trying until there is one again.
    async fn resolve_through_outage(
        shared: &SharedControl,
        resolver: &Arc<dyn AudioSourceResolver>,
        video_id: &str,
        pref: AudioCodecPreference,
        quality: StreamQuality,
    ) -> Result<ResolvedAudioStream, String> {
        let started = Instant::now();
        loop {
            let err = match Self::resolve_with_fallback(resolver, video_id, pref, quality).await {
                Ok(stream) => return Ok(stream),
                Err(e) => e,
            };
            let offline = shared
                .mobile_data_check
                .get()
                .is_some_and(|check| check().is_none());
            if started.elapsed() >= OUTAGE_PATIENCE || !(offline || is_connection_error(&err)) {
                return Err(err);
            }
            tokio::time::sleep(OUTAGE_RETRY).await;
        }
    }

    pub fn play_track(&self, track: Track) {
        self.start_track_internal(track, 0);
    }

    /// Starts `track` on the second deck and performs an equal-power crossfade over `fade_secs`.
    pub fn crossfade_to_track(&self, track: Track, fade_secs: u32) {
        self.start_track_internal(track, fade_secs);
    }

    fn start_track_internal(&self, track: Track, fade_secs: u32) {
        if !self.shared.mixer_available.load(Ordering::Relaxed) {
            // Never fake playback without an output stream: surface the error
            // instead of letting decode threads stall on a ring nobody drains.
            let mut st = self.state.lock().unwrap();
            st.status = PlaybackStatus::Error("音声出力デバイスが利用できません".to_string());
            st.current_track = Some(track);
            st.codec_label = String::new();
            return;
        }
        self.drain_recycled();
        let out_rate = self.current_out_rate();
        let out_channels = self.current_out_channels();
        let crossfade_frames = fade_secs as u64 * out_rate as u64;
        let session_id = self.begin_loading_session(track.clone(), crossfade_frames);

        let wanted = self.wanted_quality();
        let quality = wanted.unwrap_or_default();

        // 1. Check disk LRU cache first for instant playback (< 0.2s)
        if let Some(ref dc) = self.disk_cache {
            if let Some(entry) = dc
                .get(&track.id)
                .filter(|e| cached_copy_is_fine(e.meta.low_quality, wanted))
            {
                Self::start_cached_file_session(
                    &self.state,
                    &self.shared,
                    &self.cmd_prod,
                    out_rate,
                    out_channels,
                    session_id,
                    track,
                    entry,
                );
                return;
            }
        }

        // 2. Check in-memory URL prefetch cache
        let prefetched = {
            let mut pc = self.prefetch_cache.lock().unwrap();
            pc.retain(|_, v| v.fetched_at.elapsed() < PREFETCH_TTL);
            pc.remove(&track.id)
                .filter(|p| p.quality == quality)
                .map(|p| p.resolved)
        };
        if let Some(resolved) = prefetched {
            Self::start_resolved_session(
                &self.state,
                &self.shared,
                &self.cmd_prod,
                &self.rt,
                out_rate,
                out_channels,
                session_id,
                track,
                resolved,
                quality,
                self.disk_cache.clone(),
                Arc::clone(&self.resolver),
            );
            return;
        }

        // 3. Cold resolve via yt-dlp (Opus -> AAC fallback)
        let resolver = Arc::clone(&self.resolver);
        let state_arc = Arc::clone(&self.state);
        let shared = Arc::clone(&self.shared);
        let cmd_prod = Arc::clone(&self.cmd_prod);
        let rt = self.rt.clone();
        let disk_cache = self.disk_cache.clone();
        let out_rate = self.current_out_rate();
        let out_channels = self.current_out_channels();

        let pref = self.current_preferred_codec();
        let task = self.rt.spawn(async move {
            let resolved =
                match Self::resolve_through_outage(&shared, &resolver, &track.id, pref, quality)
                    .await
                {
                    Ok(stream) => stream,
                    Err(err) => {
                        Self::set_session_error(&state_arc, session_id, err);
                        return;
                    }
                };

            Self::start_resolved_session(
                &state_arc,
                &shared,
                &cmd_prod,
                &rt,
                out_rate,
                out_channels,
                session_id,
                track,
                resolved,
                quality,
                disk_cache,
                resolver,
            );
        });

        let mut st = self.state.lock().unwrap();
        if let Some(ref mut sess) = st.session {
            if sess.session_id == session_id {
                sess.resolve_task = Some(task);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_cached_file_session(
        state_arc: &Arc<Mutex<EngineState>>,
        shared: &Arc<SharedControl>,
        cmd_prod: &Arc<Mutex<HeapProd<MixerCommand>>>,
        out_rate: u32,
        out_channels: usize,
        session_id: u64,
        track: Track,
        entry: CachedAudioEntry,
    ) {
        let codec_label = format!("{} • cache", entry.meta.codec_label);
        let (metrics, crossfade_frames) = {
            let mut st = state_arc.lock().unwrap();
            let (metrics, xf) = {
                let Some(ref mut sess) = st.session else {
                    return;
                };
                if sess.session_id != session_id {
                    return;
                }
                sess.codec_label = codec_label.clone();
                (Arc::clone(&sess.metrics), sess.crossfade_frames)
            };
            st.codec_label = codec_label;
            st.status = if metrics.paused.load(Ordering::Relaxed) {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            };
            (metrics, xf)
        };

        let rb_samples =
            ((out_rate as usize * out_channels * RING_BUFFER_MS) / 1000).max(out_channels * 2048);
        let rb = HeapRb::<f32>::new(rb_samples);
        let (prod, cons) = rb.split();
        {
            let mut cp = cmd_prod.lock().unwrap();
            let _ = cp.try_push(MixerCommand::StartDeck {
                cons,
                metrics: Arc::clone(&metrics),
                crossfade_frames,
            });
        }
        shared.wake_output();

        let dec_metrics = Arc::clone(&metrics);
        let state_for_dec = Arc::clone(state_arc);
        let shared_for_dec = Arc::clone(shared);
        let ext_hint = entry.meta.ext_hint.clone();
        let is_opus = entry.meta.is_opus;
        let path = entry.path.clone();
        let track_dur = track.duration_secs.unwrap_or(0) as f64;

        let dec_thread = std::thread::spawn(move || {
            let file = match std::fs::File::open(&path) {
                Ok(f) => f,
                Err(e) => {
                    let msg = format!("Failed to open cached audio {:?}: {}", path, e);
                    *dec_metrics.decode_error.lock().unwrap() = Some(msg.clone());
                    Self::set_session_error(&state_for_dec, session_id, msg);
                    dec_metrics.decode_finished.store(true, Ordering::Relaxed);
                    return;
                }
            };

            decode_deck(
                file,
                &ext_hint,
                is_opus,
                out_rate,
                out_channels,
                track_dur,
                prod,
                Arc::clone(&dec_metrics),
                shared_for_dec,
            );

            if let Some(err) = dec_metrics.decode_error.lock().unwrap().clone() {
                if !dec_metrics.quit.load(Ordering::Relaxed) {
                    Self::set_session_error(&state_for_dec, session_id, err);
                }
            } else if !dec_metrics.quit.load(Ordering::Relaxed) {
                let mut st = state_for_dec.lock().unwrap();
                if st.session.as_ref().map(|s| s.session_id) == Some(session_id) {
                    st.status = PlaybackStatus::Ended;
                }
            }
        });

        let mut st = state_arc.lock().unwrap();
        if let Some(ref mut sess) = st.session {
            if sess.session_id == session_id {
                sess.track = track;
                sess.dec_thread = Some(dec_thread);
            }
        }
    }

    fn begin_loading_session(&self, track: Track, crossfade_frames: u64) -> u64 {
        let mut st = self.state.lock().unwrap();
        if crossfade_frames > 0 && st.session.is_some() {
            Self::stop_session_locked(st.outgoing_session.take());
            st.outgoing_session = st.session.take();
        } else {
            Self::stop_all_locked(&mut st);
            self.send_mixer_cmd(MixerCommand::StopAll);
        }

        let speed = self
            .shared
            .dsp_settings
            .lock()
            .map(|d| d.playback_speed)
            .unwrap_or(1.0);

        let session_id = st.next_session_id;
        st.next_session_id += 1;

        let metrics = Arc::new(DeckMetrics::new(speed));

        st.status = PlaybackStatus::Loading;
        st.current_track = Some(track.clone());
        st.codec_label = "Resolving...".to_string();
        st.session = Some(ActiveSession {
            session_id,
            track,
            codec_label: String::new(),
            crossfade_frames,
            cache: None,
            metrics,
            dl_task: None,
            dec_thread: None,
            resolve_task: None,
        });
        session_id
    }

    fn set_session_error(state_arc: &Arc<Mutex<EngineState>>, session_id: u64, err: String) {
        let mut st = state_arc.lock().unwrap();
        if st.session.as_ref().map(|s| s.session_id) == Some(session_id) {
            st.status = PlaybackStatus::Error(err);
        }
    }

    /// Downloads streams through `client` from now on, so its open connections are
    /// reused. Has an effect only once.
    pub fn set_stream_http_client(&self, client: reqwest::Client) {
        let _ = self.shared.stream_client.set(client);
    }

    fn stream_http(
        shared: &SharedControl,
        raw_headers: &[(String, String)],
    ) -> Result<StreamHttp, String> {
        let mut headers = HeaderMap::new();
        for (k, v) in raw_headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.insert(name, val);
            }
        }
        let client = match shared.stream_client.get() {
            Some(client) => client.clone(),
            None => reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(30))
                .build()
                .map_err(|e| format!("Failed to build HTTP client: {}", e))?,
        };
        Ok(StreamHttp { client, headers })
    }

    #[allow(clippy::too_many_arguments)]
    fn start_resolved_session(
        state_arc: &Arc<Mutex<EngineState>>,
        shared: &Arc<SharedControl>,
        cmd_prod: &Arc<Mutex<HeapProd<MixerCommand>>>,
        rt: &Handle,
        out_rate: u32,
        out_channels: usize,
        session_id: u64,
        track: Track,
        resolved: ResolvedAudioStream,
        quality: StreamQuality,
        disk_cache: Option<Arc<DiskLruCache>>,
        resolver: Arc<dyn AudioSourceResolver>,
    ) {
        let http = match Self::stream_http(shared, &resolved.headers) {
            Ok(c) => c,
            Err(e) => {
                Self::set_session_error(state_arc, session_id, e);
                return;
            }
        };

        let (metrics, crossfade_frames) = {
            let mut st = state_arc.lock().unwrap();
            let (metrics, xf) = {
                let Some(ref mut sess) = st.session else {
                    return;
                };
                if sess.session_id != session_id {
                    return;
                }
                sess.codec_label = resolved.codec_label.clone();
                (Arc::clone(&sess.metrics), sess.crossfade_frames)
            };
            st.codec_label = resolved.codec_label.clone();
            (metrics, xf)
        };

        if let Some(d) = resolved.duration_secs.filter(|&d| d > 0) {
            metrics
                .detected_duration_ms
                .store(d * 1000, Ordering::Relaxed);
        }

        let cache = Arc::new(ChunkedRangeCache::new(resolved.size));
        let dl_shared = Arc::clone(&cache.shared);
        let dl_notify = Arc::clone(&cache.notify);
        let dl_url = resolved.url.clone();
        let cache_for_dl = Arc::clone(&cache);
        let track_id_for_cache = track.id.clone();
        let meta_for_cache = CachedAudioMeta {
            codec_label: resolved.codec_label.clone(),
            is_opus: resolved.is_opus,
            ext_hint: resolved.ext_hint.clone(),
            size: 0,
            last_accessed_ms: 0,
            low_quality: quality == StreamQuality::DataSaver,
        };

        let refresh_vid = track.id.clone();
        let refresh_prefer_aac = !resolved.is_opus;
        let refresh_shared = Arc::clone(shared);
        let refresher: StreamRefreshFn = Arc::new(move || {
            let r = resolver.resolve_for_retry(&refresh_vid, refresh_prefer_aac, quality)?;
            let new_http = Self::stream_http(&refresh_shared, &r.headers)?;
            Ok(RefreshedStream {
                url: r.url,
                http: new_http,
                total_len: r.size,
            })
        });

        let dl_task = rt.spawn(async move {
            download_chunks_task(http, dl_url, dl_shared, dl_notify, Some(refresher)).await;
            if let Some(dc) = disk_cache {
                if let Some(bytes) = cache_for_dl.assemble_complete_bytes() {
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = dc.put(&track_id_for_cache, &bytes, meta_for_cache);
                    })
                    .await;
                }
            }
        });

        let rb_samples =
            ((out_rate as usize * out_channels * RING_BUFFER_MS) / 1000).max(out_channels * 2048);
        let rb = HeapRb::<f32>::new(rb_samples);
        let (prod, cons) = rb.split();
        {
            let mut cp = cmd_prod.lock().unwrap();
            let _ = cp.try_push(MixerCommand::StartDeck {
                cons,
                metrics: Arc::clone(&metrics),
                crossfade_frames,
            });
        }
        shared.wake_output();

        let dec_cache = Arc::clone(&cache);
        let dec_metrics = Arc::clone(&metrics);
        let ext_hint = resolved.ext_hint.clone();
        let is_opus = resolved.is_opus;
        let state_for_dec = Arc::clone(state_arc);
        let shared_for_dec = Arc::clone(shared);
        let track_dur = track.duration_secs.unwrap_or(0) as f64;

        let dec_thread = std::thread::spawn(move || {
            if let Err(e) = dec_cache.wait_for_initial_chunk() {
                if !dec_metrics.quit.load(Ordering::Relaxed) {
                    *dec_metrics.decode_error.lock().unwrap() = Some(e.clone());
                    Self::set_session_error(&state_for_dec, session_id, e);
                }
                dec_metrics.decode_finished.store(true, Ordering::Relaxed);
                return;
            }

            {
                let mut st = state_for_dec.lock().unwrap();
                if st.session.as_ref().map(|s| s.session_id) == Some(session_id)
                    && matches!(st.status, PlaybackStatus::Loading)
                {
                    st.status = if dec_metrics.paused.load(Ordering::Relaxed) {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    };
                }
            }

            let source = ChunkedMediaSource::new(
                Arc::clone(&dec_cache.shared),
                Arc::clone(&dec_cache.notify),
            );
            decode_deck(
                source,
                &ext_hint,
                is_opus,
                out_rate,
                out_channels,
                track_dur,
                prod,
                Arc::clone(&dec_metrics),
                shared_for_dec,
            );

            if let Some(err) = dec_metrics.decode_error.lock().unwrap().clone() {
                if !dec_metrics.quit.load(Ordering::Relaxed) {
                    Self::set_session_error(&state_for_dec, session_id, err);
                }
            } else if !dec_metrics.quit.load(Ordering::Relaxed) {
                let mut st = state_for_dec.lock().unwrap();
                if st.session.as_ref().map(|s| s.session_id) == Some(session_id) {
                    st.status = PlaybackStatus::Ended;
                }
            }
        });

        let mut st = state_arc.lock().unwrap();
        if let Some(ref mut sess) = st.session {
            if sess.session_id == session_id {
                sess.track = track;
                sess.cache = Some(cache);
                sess.dl_task = Some(dl_task);
                sess.dec_thread = Some(dec_thread);
            } else {
                dl_task.abort();
                cache.cancel();
            }
        } else {
            dl_task.abort();
            cache.cancel();
        }
    }

    fn stop_session_locked(sess_opt: Option<ActiveSession>) {
        if let Some(mut sess) = sess_opt {
            sess.metrics.quit.store(true, Ordering::Release);
            if let Some(ref cache) = sess.cache {
                cache.cancel();
            }
            if let Some(handle) = sess.resolve_task.take() {
                handle.abort();
            }
            if let Some(handle) = sess.dl_task.take() {
                handle.abort();
            }
            if let Some(thread) = sess.dec_thread.take() {
                std::thread::spawn(move || {
                    let _ = thread.join();
                });
            }
        }
    }

    fn stop_all_locked(st: &mut EngineState) {
        Self::stop_session_locked(st.session.take());
        Self::stop_session_locked(st.outgoing_session.take());
    }

    pub fn play_or_pause(&self) {
        let mut st = self.state.lock().unwrap();
        if st.status == PlaybackStatus::Ended {
            // Nothing is left to continue; the track has to be started again.
            return;
        }
        let Some(ref sess) = st.session else {
            return;
        };
        let was_paused = sess.metrics.paused.load(Ordering::Relaxed);
        let now_paused = !was_paused;
        sess.metrics.paused.store(now_paused, Ordering::Relaxed);
        if let Some(ref out) = st.outgoing_session {
            out.metrics.paused.store(now_paused, Ordering::Relaxed);
        }
        if !now_paused {
            self.shared.wake_output();
        }
        if !matches!(
            st.status,
            PlaybackStatus::Loading | PlaybackStatus::Error(_)
        ) {
            st.status = if now_paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            };
        }
    }

    pub fn set_paused(&self, paused: bool) {
        let mut st = self.state.lock().unwrap();
        if st.status == PlaybackStatus::Ended {
            return;
        }
        let Some(ref sess) = st.session else {
            return;
        };
        sess.metrics.paused.store(paused, Ordering::Relaxed);
        if let Some(ref out) = st.outgoing_session {
            out.metrics.paused.store(paused, Ordering::Relaxed);
        }
        if !paused {
            self.shared.wake_output();
        }
        if !matches!(
            st.status,
            PlaybackStatus::Loading | PlaybackStatus::Error(_)
        ) {
            st.status = if paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            };
        }
    }

    pub fn is_paused_intent(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.session
            .as_ref()
            .is_some_and(|s| s.metrics.paused.load(Ordering::Relaxed))
    }

    pub fn seek(&self, target_secs: f64) {
        if !target_secs.is_finite() {
            return;
        }
        let st = self.state.lock().unwrap();
        if let Some(ref sess) = st.session {
            let clamped = target_secs.max(0.0);
            let ms = (clamped * 1000.0).round() as u64;
            sess.metrics.pending_seek_ms.store(ms, Ordering::Release);
            let out_rate = self.current_out_rate();
            let new_milli = (clamped * out_rate as f64 * 1000.0).round() as u64;
            sess.metrics
                .played_milli_frames
                .store(new_milli, Ordering::Relaxed);
            self.shared.wake_output();
        }
    }

    pub fn set_volume(&self, volume: f32) {
        if !volume.is_finite() {
            return;
        }
        let clamped = volume.clamp(0.0, 1.0);
        self.shared
            .volume_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    pub fn toggle_mute(&self) {
        self.shared.muted.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        {
            let mut st = self.state.lock().unwrap();
            Self::stop_all_locked(&mut st);
            st.status = PlaybackStatus::Idle;
        }
        self.send_mixer_cmd(MixerCommand::StopAll);
        self.viz_analyzer.lock().unwrap().reset();
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let mut st = self.state.lock().unwrap();
        // The mixer is done with a track that has faded out.
        if st
            .outgoing_session
            .as_ref()
            .is_some_and(|s| s.metrics.quit.load(Ordering::Relaxed))
        {
            Self::stop_session_locked(st.outgoing_session.take());
        }
        let track_dur = st
            .current_track
            .as_ref()
            .and_then(|t| t.duration_secs)
            .filter(|&d| d > 0)
            .map(|d| d as f64);
        let detected_dur = st
            .session
            .as_ref()
            .map(|s| s.metrics.detected_duration_ms.load(Ordering::Relaxed))
            .filter(|&ms| ms > 0)
            .map(|ms| ms as f64 / 1000.0);
        let duration_secs = track_dur.or(detected_dur).unwrap_or(0.0);

        let out_rate = self.current_out_rate().max(1) as f64;
        let out_ch = self.current_out_channels().max(1) as f64;

        let in_outage = st
            .session
            .as_ref()
            .and_then(|s| s.cache.as_ref())
            .is_some_and(|c| c.in_outage());
        let (position_secs, buffered_secs, underrun_count, downloaded_bytes, total_bytes) =
            if let Some(ref sess) = st.session {
                let pos = sess.metrics.played_milli_frames.load(Ordering::Relaxed) as f64
                    / (1000.0 * out_rate);
                let buf = sess.metrics.pcm_buffered_samples.load(Ordering::Relaxed) as f64
                    / (out_rate * out_ch);
                let underruns = sess.metrics.underrun_count.load(Ordering::Relaxed);
                let (dl, tot, _) = sess
                    .cache
                    .as_ref()
                    .map(|c| c.stats())
                    .unwrap_or((0, None, None));
                (pos, buf, underruns, dl, tot)
            } else {
                (0.0, 0.0, 0, 0, None)
            };

        PlaybackSnapshot {
            status: st.status.clone(),
            current_track: st.current_track.clone(),
            position_secs,
            duration_secs,
            volume: f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            muted: self.shared.muted.load(Ordering::Relaxed),
            codec_label: st.codec_label.clone(),
            buffered_secs,
            underrun_count,
            downloaded_bytes,
            total_bytes,
            waiting_for_network: in_outage
                && buffered_secs < 0.1
                && st.status == PlaybackStatus::Playing,
        }
    }
}

/// Whether resolving failed on the way to the server, not because of its answer.
fn is_connection_error(err: &str) -> bool {
    err.contains("error sending request") && !err.contains("unplayable")
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        {
            let mut st = self.state.lock().unwrap();
            Self::stop_all_locked(&mut st);
        }
        self.send_mixer_cmd(MixerCommand::StopAll);
        if let Some(tx) = self.mixer_ctrl_tx.take() {
            let _ = tx.send(MixerOwnerControl::Shutdown);
        }
        if let Some(th) = self.mixer_thread.take() {
            let _ = th.join();
        }
    }
}

fn pick_mixer_cpal_config(device: &cpal::Device) -> Result<(StreamConfig, SampleFormat), String> {
    if let Ok(configs) = device.supported_output_configs() {
        let mut best_exact: Option<(StreamConfig, SampleFormat)> = None;
        for range in configs {
            if range.channels() == 2
                && range.min_sample_rate().0 <= 48000
                && range.max_sample_rate().0 >= 48000
            {
                let fmt = range.sample_format();
                let cfg = range.with_sample_rate(cpal::SampleRate(48000)).config();
                if fmt == SampleFormat::F32 {
                    return Ok((cfg, fmt));
                }
                if best_exact.is_none() && matches!(fmt, SampleFormat::I16 | SampleFormat::U16) {
                    best_exact = Some((cfg, fmt));
                }
            }
        }
        if let Some(res) = best_exact {
            return Ok(res);
        }
    }

    let def = device
        .default_output_config()
        .map_err(|e| format!("default_output_config failed: {}", e))?;
    let fmt = def.sample_format();
    let cfg = def.config();
    Ok((cfg, fmt))
}

struct MixerCallbackState {
    shared: Arc<SharedControl>,
    cmd_cons: HeapCons<MixerCommand>,
    recycle_prod: HeapProd<HeapCons<f32>>,
    viz_prod: HeapProd<f32>,
    active: Option<MixerDeckSlot>,
    outgoing: Option<MixerDeckSlot>,
    xfade: Option<CrossfadeProgress>,
    dsp: MasterDspChain,
    last_dsp_gen: u64,
    channels: usize,
    out_rate: u32,
    pause_gain: f32,
    pause_fade_step: f32,
    was_fully_paused: bool,
    smoothed_vol: f32,
    vol_smooth_alpha: f32,
}

impl MixerCallbackState {
    fn recycle_slot(&mut self, slot_opt: Option<MixerDeckSlot>) {
        if let Some(slot) = slot_opt {
            slot.metrics.quit.store(true, Ordering::Release);
            let _ = self.recycle_prod.try_push(slot.cons);
        }
    }

    fn process_commands(&mut self) {
        while let Some(cmd) = self.cmd_cons.try_pop() {
            match cmd {
                MixerCommand::StartDeck {
                    cons,
                    metrics,
                    crossfade_frames,
                } => {
                    if crossfade_frames > 0 && self.active.is_some() {
                        let prev_out = self.outgoing.take();
                        self.recycle_slot(prev_out);
                        self.outgoing = self.active.take();
                        self.active = Some(MixerDeckSlot::new(cons, metrics, 0));
                        self.xfade = Some(CrossfadeProgress {
                            total_frames: crossfade_frames,
                            elapsed_frames: 0,
                        });
                    } else {
                        let prev_out = self.outgoing.take();
                        self.recycle_slot(prev_out);
                        let prev_act = self.active.take();
                        self.recycle_slot(prev_act);
                        self.xfade = None;
                        let fade_in =
                            f32::from_bits(self.shared.fade_in_bits.load(Ordering::Relaxed));
                        let frames = (fade_in * self.out_rate as f32) as u64;
                        self.active = Some(MixerDeckSlot::new(cons, metrics, frames));
                        self.dsp.reset_state();
                        self.pause_gain = 0.0;
                        self.was_fully_paused = true;
                    }
                }
                MixerCommand::StopAll => self.drop_decks(),
            }
        }
    }

    /// Tells the owner thread whether this callback has anything to output.
    #[cfg(target_os = "android")]
    fn publish_idle(&self) {
        let silent = self.outgoing.is_none()
            && self.pause_gain == 0.0
            && self.active.as_ref().is_none_or(|a| {
                let m = &a.metrics;
                let held = m.paused.load(Ordering::Relaxed)
                    && m.prebuffered.load(Ordering::Relaxed)
                    && !m.flush_ring.load(Ordering::Relaxed);
                let ended = m.decode_finished.load(Ordering::Relaxed) && a.cons.is_empty();
                held || ended
            });
        self.shared.output_idle.store(silent, Ordering::Relaxed);
    }

    fn drop_decks(&mut self) {
        let prev_out = self.outgoing.take();
        self.recycle_slot(prev_out);
        let prev_act = self.active.take();
        self.recycle_slot(prev_act);
        self.xfade = None;
        self.pause_gain = 0.0;
        self.was_fully_paused = true;
    }

    fn sync_dsp_if_needed(&mut self) {
        let gen = self.shared.dsp_gen.load(Ordering::Acquire);
        if gen != self.last_dsp_gen {
            if let Ok(settings) = self.shared.dsp_settings.try_lock() {
                self.dsp.update_settings(*settings);
                self.last_dsp_gen = gen;
            }
        }
    }

    fn render_frame(&mut self) -> (f32, f32) {
        let target_vol = if self.shared.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            let raw = f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed));
            if raw.is_finite() {
                raw.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        if !self.smoothed_vol.is_finite() {
            self.smoothed_vol = target_vol;
        } else {
            self.smoothed_vol += self.vol_smooth_alpha * (target_vol - self.smoothed_vol);
        }

        // Always process flush_ring even while paused so seeking while paused
        // drains stale pre-seek samples instead of stalling decode_deck.
        if let Some(slot) = self.active.as_mut() {
            if slot.metrics.flush_ring.swap(false, Ordering::AcqRel) {
                let avail = slot.cons.occupied_len();
                if avail > 0 {
                    slot.cons.skip(avail);
                }
                slot.metrics
                    .pcm_buffered_samples
                    .store(0, Ordering::Relaxed);
            }
        }

        let active_ready = self
            .active
            .as_ref()
            .is_some_and(|a| a.metrics.prebuffered.load(Ordering::Acquire));
        let active_paused = self
            .active
            .as_ref()
            .is_none_or(|a| a.metrics.paused.load(Ordering::Relaxed));

        // Handle clean micro-fade-out & freeze DSP state while paused (no crackle on resume).
        if active_ready && active_paused {
            if self.pause_gain > 0.0 {
                let (mut act_l, mut act_r) =
                    pop_deck_frame_force(self.active.as_mut(), self.channels);
                // A crossfade holds still until playback goes on.
                if let Some(ref xf) = self.xfade {
                    let (out_gain, in_gain) = equal_power_gains(xf.progress());
                    let (out_l, out_r) =
                        pop_deck_frame_force(self.outgoing.as_mut(), self.channels);
                    act_l = act_l * in_gain + out_l * out_gain;
                    act_r = act_r * in_gain + out_r * out_gain;
                }
                self.pause_gain = (self.pause_gain - self.pause_fade_step).max(0.0);
                let (dsp_l, dsp_r) = self
                    .dsp
                    .process_frame(act_l * self.pause_gain, act_r * self.pause_gain);
                if self.pause_gain == 0.0 {
                    self.dsp.reset_filters();
                    self.was_fully_paused = true;
                }
                return (
                    (dsp_l * self.smoothed_vol).clamp(-0.99, 0.99),
                    (dsp_r * self.smoothed_vol).clamp(-0.99, 0.99),
                );
            }
            return (0.0, 0.0);
        }

        let (out_gain, in_gain) = if let Some(ref mut xf) = self.xfade {
            if active_ready {
                let prog = xf.progress();
                xf.elapsed_frames += 1;
                equal_power_gains(prog)
            } else {
                (1.0, 0.0)
            }
        } else {
            (0.0, 1.0)
        };

        let (act_l, act_r) = if active_ready && !active_paused {
            if self.was_fully_paused {
                self.dsp.reset_filters();
                self.was_fully_paused = false;
            }
            self.pause_gain = (self.pause_gain + self.pause_fade_step).min(1.0);
            let (l, r) = pop_deck_frame(self.active.as_mut(), self.channels);
            let fade = self.active.as_mut().map_or(1.0, |a| a.fade_in_gain());
            let gain = self.pause_gain * fade;
            (l * gain, r * gain)
        } else {
            (0.0, 0.0)
        };

        let (out_l, out_r) = pop_deck_frame(self.outgoing.as_mut(), self.channels);

        if let Some(ref xf) = self.xfade {
            if xf.elapsed_frames >= xf.total_frames {
                let prev_out = self.outgoing.take();
                self.recycle_slot(prev_out);
                self.xfade = None;
            }
        }

        let out_gain = out_gain * self.pause_gain;
        let mixed_l = act_l * in_gain + out_l * out_gain;
        let mixed_r = act_r * in_gain + out_r * out_gain;

        let (dsp_l, dsp_r) = self.dsp.process_frame(mixed_l, mixed_r);

        // Feed lock-free mono downmix to visualizer (pre-volume, post-DSP)
        if active_ready && !active_paused {
            let _ = self.viz_prod.try_push(0.5 * (dsp_l + dsp_r));
        }

        (
            (dsp_l * self.smoothed_vol).clamp(-0.99, 0.99),
            (dsp_r * self.smoothed_vol).clamp(-0.99, 0.99),
        )
    }
}

#[inline]
fn pop_deck_frame_force(slot_opt: Option<&mut MixerDeckSlot>, channels: usize) -> (f32, f32) {
    let Some(slot) = slot_opt else {
        return (0.0, 0.0);
    };
    let occupied = slot.cons.occupied_len();
    if occupied >= channels {
        let l = slot.cons.try_pop().unwrap_or(0.0);
        let r = if channels >= 2 {
            slot.cons.try_pop().unwrap_or(l)
        } else {
            l
        };
        for _ in 2..channels {
            let _ = slot.cons.try_pop();
        }
        slot.metrics
            .pcm_buffered_samples
            .store(slot.cons.occupied_len() as u64, Ordering::Relaxed);
        (l, r)
    } else {
        (0.0, 0.0)
    }
}

#[inline]
fn pop_deck_frame(slot_opt: Option<&mut MixerDeckSlot>, channels: usize) -> (f32, f32) {
    let Some(slot) = slot_opt else {
        return (0.0, 0.0);
    };

    if slot.metrics.flush_ring.swap(false, Ordering::AcqRel) {
        let avail = slot.cons.occupied_len();
        if avail > 0 {
            slot.cons.skip(avail);
        }
        slot.metrics
            .pcm_buffered_samples
            .store(0, Ordering::Relaxed);
        return (0.0, 0.0);
    }

    if slot.metrics.paused.load(Ordering::Relaxed) {
        slot.metrics
            .pcm_buffered_samples
            .store(slot.cons.occupied_len() as u64, Ordering::Relaxed);
        return (0.0, 0.0);
    }

    let occupied = slot.cons.occupied_len();
    if occupied >= channels {
        let l = slot.cons.try_pop().unwrap_or(0.0);
        let r = if channels >= 2 {
            slot.cons.try_pop().unwrap_or(l)
        } else {
            l
        };
        for _ in 2..channels {
            let _ = slot.cons.try_pop();
        }
        let speed = f32::from_bits(slot.metrics.speed_bits.load(Ordering::Relaxed)).clamp(0.5, 2.0);
        let inc = (speed * 1000.0).round() as u64;
        slot.metrics
            .played_milli_frames
            .fetch_add(inc, Ordering::Relaxed);
        slot.metrics
            .pcm_buffered_samples
            .store(slot.cons.occupied_len() as u64, Ordering::Relaxed);
        (l, r)
    } else {
        if !slot.metrics.decode_finished.load(Ordering::Relaxed) {
            slot.metrics.underrun_count.fetch_add(1, Ordering::Relaxed);
        }
        slot.metrics
            .pcm_buffered_samples
            .store(occupied as u64, Ordering::Relaxed);
        (0.0, 0.0)
    }
}

fn find_output_device(host: &cpal::Host, desired: Option<&str>) -> Option<cpal::Device> {
    if let Some(target) = desired.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(devices) = host.output_devices() {
            for dev in devices {
                if let Ok(name) = dev.name() {
                    if name.trim() == target {
                        return Some(dev);
                    }
                }
            }
        }
    }
    host.default_output_device()
}

fn build_mixer_stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    mixer_arc: Arc<Mutex<MixerCallbackState>>,
    channels: usize,
    recover_pending: Arc<AtomicBool>,
    ctrl_tx: mpsc::Sender<MixerOwnerControl>,
) -> Result<cpal::Stream, String> {
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let Ok(mut mixer) = mixer_arc.try_lock() else {
                    for sample in data.iter_mut() {
                        *sample = T::from_sample(0.0);
                    }
                    return;
                };
                mixer.process_commands();
                #[cfg(target_os = "android")]
                mixer.publish_idle();
                mixer.sync_dsp_if_needed();
                for chunk in data.chunks_mut(channels) {
                    let (l, r) = mixer.render_frame();
                    if channels == 1 {
                        chunk[0] = T::from_sample(0.5 * (l + r));
                    } else {
                        chunk[0] = T::from_sample(l);
                        chunk[1] = T::from_sample(r);
                        for extra in chunk.iter_mut().skip(2) {
                            *extra = T::from_sample(0.0);
                        }
                    }
                }
            },
            move |err| {
                eprintln!("cpal mixer error: {}", err);
                if !recover_pending.swap(true, Ordering::AcqRel) {
                    let _ = ctrl_tx.send(MixerOwnerControl::RecoverStream);
                }
            },
            None,
        )
        .map_err(|e| format!("build_output_stream failed: {}", e))?;
    stream
        .play()
        .map_err(|e| format!("mixer stream.play() failed: {}", e))?;
    Ok(stream)
}

fn open_stream_on_device(
    host: &cpal::Host,
    desired_name: Option<&str>,
    mixer_arc: &Arc<Mutex<MixerCallbackState>>,
    recover_pending: &Arc<AtomicBool>,
    ctrl_tx: &mpsc::Sender<MixerOwnerControl>,
) -> Result<(cpal::Stream, u32, usize), String> {
    let Some(device) = find_output_device(host, desired_name) else {
        return Err("No default audio output device found".to_string());
    };
    let (cfg, sample_format) = pick_mixer_cpal_config(&device)
        .map_err(|e| format!("Audio output config failed: {}", e))?;
    let out_rate = cfg.sample_rate.0.max(8000);
    let out_channels = (cfg.channels as usize).max(1);
    {
        let mut mixer = mixer_arc.lock().unwrap();
        mixer.channels = out_channels;
        mixer.out_rate = out_rate;
        mixer.dsp = MasterDspChain::new(out_rate);
        mixer.last_dsp_gen = 0;
        mixer.pause_fade_step = 1.0 / (out_rate as f32 * 0.010).max(64.0);
        mixer.vol_smooth_alpha = 1.0 - (-1.0 / (0.005 * out_rate as f32)).exp();
    }
    let stream = match sample_format {
        SampleFormat::F32 => build_mixer_stream::<f32>(
            &device,
            &cfg,
            Arc::clone(mixer_arc),
            out_channels,
            Arc::clone(recover_pending),
            ctrl_tx.clone(),
        )?,
        SampleFormat::I16 => build_mixer_stream::<i16>(
            &device,
            &cfg,
            Arc::clone(mixer_arc),
            out_channels,
            Arc::clone(recover_pending),
            ctrl_tx.clone(),
        )?,
        SampleFormat::U16 => build_mixer_stream::<u16>(
            &device,
            &cfg,
            Arc::clone(mixer_arc),
            out_channels,
            Arc::clone(recover_pending),
            ctrl_tx.clone(),
        )?,
        other => return Err(format!("Unsupported cpal sample format: {:?}", other)),
    };
    Ok((stream, out_rate, out_channels))
}

#[cfg(target_os = "android")]
const OUTPUT_IDLE_POLL: Duration = Duration::from_secs(1);
/// Silence before the output is suspended. Long enough that pausing and resuming
/// within a few seconds stays instant.
#[cfg(target_os = "android")]
const OUTPUT_IDLE_LIMIT: Duration = Duration::from_secs(5);

/// Suspends the output stream while nothing plays. Android keeps its audio
/// hardware and mixer threads running for as long as a stream is started, even
/// a silent one, which drains the battery of a paused app.
#[cfg(target_os = "android")]
#[derive(Default)]
struct OutputSuspend {
    idle_since: Option<Instant>,
    suspended: bool,
}

#[cfg(target_os = "android")]
impl OutputSuspend {
    fn tick(&mut self, stream: &cpal::Stream, shared: &SharedControl) {
        if self.suspended {
            return;
        }
        if !shared.output_idle.load(Ordering::Relaxed) {
            self.idle_since = None;
            return;
        }
        let since = *self.idle_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= OUTPUT_IDLE_LIMIT {
            self.suspended = stream.pause().is_ok();
            self.idle_since = None;
        }
    }

    /// Returns false if the stream could not be restarted and must be reopened.
    fn wake(&mut self, stream: &cpal::Stream) -> bool {
        self.idle_since = None;
        if !self.suspended {
            return true;
        }
        self.suspended = false;
        stream.play().is_ok()
    }
}

/// Pause between attempts to get a lost output back, doubled up to the maximum.
const OUTPUT_RETRY_FIRST: Duration = Duration::from_secs(2);
const OUTPUT_RETRY_MAX: Duration = Duration::from_secs(32);

fn run_mixer_owner(
    shared: Arc<SharedControl>,
    cmd_cons: HeapCons<MixerCommand>,
    recycle_prod: HeapProd<HeapCons<f32>>,
    viz_prod: HeapProd<f32>,
    init_tx: mpsc::Sender<MixerInit>,
    ctrl_rx: mpsc::Receiver<MixerOwnerControl>,
    ctrl_tx: mpsc::Sender<MixerOwnerControl>,
) {
    let host = cpal::default_host();
    let init_vol = if shared.muted.load(Ordering::Relaxed) {
        0.0
    } else {
        f32::from_bits(shared.volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    };
    let mixer_arc = Arc::new(Mutex::new(MixerCallbackState {
        shared: Arc::clone(&shared),
        cmd_cons,
        recycle_prod,
        viz_prod,
        active: None,
        outgoing: None,
        xfade: None,
        dsp: MasterDspChain::new(48000),
        last_dsp_gen: 0,
        channels: 2,
        out_rate: 48000,
        pause_gain: 0.0,
        pause_fade_step: 1.0 / (48000.0 * 0.010),
        was_fully_paused: true,
        smoothed_vol: init_vol,
        vol_smooth_alpha: 1.0 - (-1.0 / (0.005 * 48000.0_f32)).exp(),
    }));
    let recover_pending = Arc::new(AtomicBool::new(false));
    let mut desired_device: Option<String> = None;
    let mut format: Option<(u32, usize)> = None;
    let mut retry_wait = OUTPUT_RETRY_FIRST;

    let init_open = open_stream_on_device(
        &host,
        desired_device.as_deref(),
        &mixer_arc,
        &recover_pending,
        &ctrl_tx,
    );
    #[cfg(target_os = "android")]
    let init_open = match init_open {
        Ok(ok) => Ok(ok),
        Err(first_err) => {
            eprintln!(
                "Initial Android audio stream open failed ({}); retrying once after 250ms",
                first_err
            );
            std::thread::sleep(Duration::from_millis(250));
            open_stream_on_device(
                &host,
                desired_device.as_deref(),
                &mixer_arc,
                &recover_pending,
                &ctrl_tx,
            )
        }
    };
    let mut active_stream = match init_open {
        Ok((stream, out_rate, out_channels)) => {
            format = Some((out_rate, out_channels));
            shared.mixer_available.store(true, Ordering::Relaxed);
            #[cfg(target_os = "android")]
            {
                shared.android_out_rate.store(out_rate, Ordering::Relaxed);
                shared
                    .android_out_channels
                    .store(out_channels, Ordering::Relaxed);
            }
            let _ = init_tx.send(MixerInit {
                sample_rate: out_rate,
                channels: out_channels,
                error: None,
            });
            Some(stream)
        }
        Err(e) => {
            eprintln!("Audio stream start failed: {}", e);
            shared.mixer_available.store(false, Ordering::Relaxed);
            let _ = init_tx.send(MixerInit {
                sample_rate: 48000,
                channels: 2,
                error: Some(e),
            });
            None
        }
    };

    #[cfg(target_os = "android")]
    let mut suspend = OutputSuspend::default();
    #[cfg(target_os = "android")]
    let mut last_try = Instant::now();

    loop {
        #[cfg(target_os = "android")]
        let msg = match ctrl_rx.recv_timeout(OUTPUT_IDLE_POLL) {
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(ref stream) = active_stream {
                    suspend.tick(stream, &shared);
                    continue;
                }
                if last_try.elapsed() < retry_wait {
                    continue;
                }
                Some(MixerOwnerControl::RecoverStream)
            }
            other => other.ok(),
        };
        #[cfg(not(target_os = "android"))]
        let msg = if active_stream.is_some() {
            ctrl_rx.recv().ok()
        } else {
            match ctrl_rx.recv_timeout(retry_wait) {
                Err(mpsc::RecvTimeoutError::Timeout) => Some(MixerOwnerControl::RecoverStream),
                other => other.ok(),
            }
        };
        let Some(msg) = msg else { break };

        // Every message other than a wake replaces or drops the stream.
        #[cfg(target_os = "android")]
        let msg = if matches!(msg, MixerOwnerControl::WakeOutput) {
            match active_stream {
                Some(ref stream) if !suspend.wake(stream) => MixerOwnerControl::RecoverStream,
                _ => continue,
            }
        } else {
            suspend = OutputSuspend::default();
            msg
        };

        match msg {
            #[cfg(target_os = "android")]
            MixerOwnerControl::WakeOutput => {}
            MixerOwnerControl::SwitchDevice { name, reply } => {
                desired_device = name;
                drop(active_stream.take());
                recover_pending.store(false, Ordering::Release);
                match open_stream_on_device(
                    &host,
                    desired_device.as_deref(),
                    &mixer_arc,
                    &recover_pending,
                    &ctrl_tx,
                ) {
                    Ok((stream, rate, ch)) => {
                        active_stream = Some(stream);
                        format = Some((rate, ch));
                        retry_wait = OUTPUT_RETRY_FIRST;
                        *shared.new_format.lock().unwrap() = None;
                        shared.mixer_available.store(true, Ordering::Relaxed);
                        let _ = reply.send(Ok((rate, ch)));
                    }
                    Err(e) => {
                        shared.mixer_available.store(false, Ordering::Relaxed);
                        let _ = reply.send(Err(e));
                    }
                }
            }
            MixerOwnerControl::RecoverStream => {
                #[cfg(target_os = "android")]
                {
                    last_try = Instant::now();
                }
                drop(active_stream.take());
                let mut recovered = false;
                for attempt in 0..if retry_wait == OUTPUT_RETRY_FIRST {
                    5
                } else {
                    1
                } {
                    if attempt > 0 {
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    match open_stream_on_device(
                        &host,
                        desired_device.as_deref(),
                        &mixer_arc,
                        &recover_pending,
                        &ctrl_tx,
                    ) {
                        Ok((stream, rate, ch)) => {
                            active_stream = Some(stream);
                            shared.mixer_available.store(true, Ordering::Relaxed);
                            recovered = true;
                            if format.replace((rate, ch)) != Some((rate, ch)) {
                                // What was decoded for the old format would play wrong.
                                mixer_arc.lock().unwrap().drop_decks();
                                *shared.new_format.lock().unwrap() = Some((rate, ch));
                            }
                            eprintln!("[llm] Audio output stream recovered");
                            break;
                        }
                        Err(e) => {
                            eprintln!(
                                "[llm] Audio stream recovery attempt {} failed: {}",
                                attempt + 1,
                                e
                            );
                        }
                    }
                }
                if recovered {
                    retry_wait = OUTPUT_RETRY_FIRST;
                } else {
                    shared.mixer_available.store(false, Ordering::Relaxed);
                    retry_wait = (retry_wait * 2).min(OUTPUT_RETRY_MAX);
                }
                recover_pending.store(false, Ordering::Release);
            }
            MixerOwnerControl::Shutdown => {
                drop(active_stream.take());
                break;
            }
        }
    }
}

fn push_interleaved_samples(
    prod: &mut HeapProd<f32>,
    samples: &[f32],
    metrics: &DeckMetrics,
    prebuffer_target_samples: usize,
) {
    let mut idx = 0;
    while idx < samples.len() {
        if metrics.quit.load(Ordering::Relaxed)
            || metrics.pending_seek_ms.load(Ordering::Relaxed) != NO_SEEK_MS
        {
            return;
        }
        let pushed = prod.push_slice(&samples[idx..]);
        idx += pushed;
        let occupied = prod.occupied_len();
        metrics
            .pcm_buffered_samples
            .store(occupied as u64, Ordering::Relaxed);

        if !metrics.prebuffered.load(Ordering::Relaxed) && occupied >= prebuffer_target_samples {
            metrics.prebuffered.store(true, Ordering::Release);
        }

        if idx < samples.len() {
            std::thread::sleep(ring_full_wait(metrics));
        }
    }
}

/// How long the decoder waits before it retries a full ring buffer.
#[cfg(not(target_os = "android"))]
fn ring_full_wait(_metrics: &DeckMetrics) -> Duration {
    Duration::from_millis(2)
}
/// The ring holds 160 ms, so waking 500 times a second only costs battery.
#[cfg(target_os = "android")]
fn ring_full_wait(metrics: &DeckMetrics) -> Duration {
    Duration::from_millis(if metrics.paused.load(Ordering::Relaxed) {
        25
    } else {
        10
    })
}

#[allow(clippy::too_many_arguments)]
fn decode_deck<M: MediaSource + 'static>(
    source: M,
    ext_hint: &str,
    is_opus: bool,
    out_rate: u32,
    out_channels: usize,
    track_duration_secs: f64,
    mut prod: HeapProd<f32>,
    metrics: Arc<DeckMetrics>,
    shared: Arc<SharedControl>,
) {
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext_hint);

    let probed = match symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(e) => {
            *metrics.decode_error.lock().unwrap() = Some(format!("Probe error: {}", e));
            metrics.decode_finished.store(true, Ordering::Relaxed);
            return;
        }
    };

    let mut format = probed.format;
    let track = match format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
    {
        Some(t) => t.clone(),
        None => {
            *metrics.decode_error.lock().unwrap() =
                Some("No supported audio track found".to_string());
            metrics.decode_finished.store(true, Ordering::Relaxed);
            return;
        }
    };

    let track_id = track.id;
    let time_base = track.codec_params.time_base;
    let source_rate = track
        .codec_params
        .sample_rate
        .unwrap_or(if is_opus { 48000 } else { 44100 });
    let source_channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(2)
        .clamp(1, 2);

    if metrics.detected_duration_ms.load(Ordering::Relaxed) == 0 {
        if let Some(n_frames) = track.codec_params.n_frames {
            let dur_secs = time_base
                .map(|tb| {
                    let t = tb.calc_time(n_frames);
                    t.seconds as f64 + t.frac
                })
                .unwrap_or_else(|| n_frames as f64 / source_rate.max(1) as f64);
            if dur_secs > 0.0 {
                metrics
                    .detected_duration_ms
                    .store((dur_secs * 1000.0).round() as u64, Ordering::Relaxed);
            }
        }
    }

    let mut resampler = if out_rate != source_rate {
        match FftFixedInOut::<f32>::new(source_rate as usize, out_rate as usize, 1024, out_channels)
        {
            Ok(r) => Some(r),
            Err(e) => {
                *metrics.decode_error.lock().unwrap() =
                    Some(format!("Resampler init error: {}", e));
                metrics.decode_finished.store(true, Ordering::Relaxed);
                return;
            }
        }
    } else {
        None
    };

    let opus_channels = if source_channels == 1 {
        opus::Channels::Mono
    } else {
        opus::Channels::Stereo
    };

    let mut opus_decoder = if is_opus {
        match opus::Decoder::new(source_rate, opus_channels) {
            Ok(d) => Some(d),
            Err(e) => {
                *metrics.decode_error.lock().unwrap() =
                    Some(format!("Opus decoder init error: {}", e));
                metrics.decode_finished.store(true, Ordering::Relaxed);
                return;
            }
        }
    } else {
        None
    };

    let mut symphonia_decoder = if !is_opus {
        match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())
        {
            Ok(d) => Some(d),
            Err(e) => {
                *metrics.decode_error.lock().unwrap() =
                    Some(format!("Symphonia AAC decoder init error: {}", e));
                metrics.decode_finished.store(true, Ordering::Relaxed);
                return;
            }
        }
    } else {
        None
    };

    let mut opus_pcm = vec![0.0f32; 5760 * source_channels];
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut resample_in: Vec<Vec<f32>> = vec![Vec::new(); out_channels];
    let mut interleaved_out = Vec::new();
    let mut pitch_tempo = PitchTempoProcessor::new(out_rate, out_channels);
    let mut pt_out = Vec::new();

    let prebuffer_target_samples = (out_rate as usize * out_channels * PREBUFFER_MS) / 1000;
    let mut last_pt_gen = u64::MAX;
    let mut skip_silence_enabled = false;
    let mut silent_frames_streak: usize = 0;

    'decode_loop: loop {
        if metrics.quit.load(Ordering::Relaxed) {
            break;
        }

        // Sync speed/pitch/formant/skip-silence params only when pitch_tempo_gen changes
        let pt_gen = shared.pitch_tempo_gen.load(Ordering::Acquire);
        if pt_gen != last_pt_gen {
            if let Ok(dsp_st) = shared.dsp_settings.lock() {
                pitch_tempo.set_params(
                    dsp_st.playback_speed,
                    dsp_st.pitch_semitones,
                    dsp_st.pitch_preserve_formant,
                );
                skip_silence_enabled = dsp_st.skip_silence;
                last_pt_gen = pt_gen;
            }
        }

        // Check A-B repeat boundary
        let ab_a = shared.ab_a_ms.load(Ordering::Relaxed);
        let ab_b = shared.ab_b_ms.load(Ordering::Relaxed);
        if ab_a != NO_AB_MS && ab_b != NO_AB_MS && ab_b > ab_a {
            let played_ms =
                metrics.played_milli_frames.load(Ordering::Relaxed) / out_rate.max(1) as u64;
            if played_ms >= ab_b && metrics.pending_seek_ms.load(Ordering::Relaxed) == NO_SEEK_MS {
                metrics.pending_seek_ms.store(ab_a, Ordering::Release);
            }
        }

        let seek_ms = metrics.pending_seek_ms.swap(NO_SEEK_MS, Ordering::AcqRel);
        if seek_ms != NO_SEEK_MS {
            let target_secs = seek_ms as f64 / 1000.0;
            let seek_to = SeekTo::Time {
                time: Time::from(target_secs),
                track_id: Some(track_id),
            };
            match format.seek(SeekMode::Coarse, seek_to) {
                Ok(seeked_to) => {
                    let actual_secs = time_base
                        .map(|tb| {
                            let t = tb.calc_time(seeked_to.actual_ts);
                            t.seconds as f64 + t.frac
                        })
                        .unwrap_or(target_secs);
                    let new_milli = (actual_secs * out_rate as f64 * 1000.0) as u64;
                    metrics
                        .played_milli_frames
                        .store(new_milli, Ordering::Relaxed);
                    metrics.flush_ring.store(true, Ordering::Release);
                    for v in &mut resample_in {
                        v.clear();
                    }
                    pitch_tempo.reset();
                    silent_frames_streak = 0;
                    if is_opus {
                        if let Ok(new_dec) = opus::Decoder::new(source_rate, opus_channels) {
                            opus_decoder = Some(new_dec);
                        }
                    } else if let Some(ref mut dec) = symphonia_decoder {
                        dec.reset();
                    }
                }
                Err(e) => {
                    eprintln!("Seek failed: {}", e);
                }
            }
        }

        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e)) if e.kind() == io::ErrorKind::UnexpectedEof => {
                metrics.prebuffered.store(true, Ordering::Release);
                metrics.decode_finished.store(true, Ordering::Relaxed);
                while !metrics.quit.load(Ordering::Relaxed)
                    && metrics.pcm_buffered_samples.load(Ordering::Relaxed) > 0
                {
                    if metrics.pending_seek_ms.load(Ordering::Relaxed) != NO_SEEK_MS {
                        metrics.decode_finished.store(false, Ordering::Relaxed);
                        continue 'decode_loop;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                continue;
            }
            Err(e) => {
                if !metrics.quit.load(Ordering::Relaxed) {
                    *metrics.decode_error.lock().unwrap() =
                        Some(format!("Packet read error: {}", e));
                }
                break;
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        let (decoded_interleaved, actual_channels): (&[f32], usize) =
            if let Some(ref mut dec) = opus_decoder {
                match dec.decode_float(&packet.data, &mut opus_pcm, false) {
                    Ok(frames) => (&opus_pcm[..frames * source_channels], source_channels),
                    Err(e) => {
                        *metrics.decode_error.lock().unwrap() =
                            Some(format!("Opus decode error: {}", e));
                        break;
                    }
                }
            } else if let Some(ref mut dec) = symphonia_decoder {
                match dec.decode(&packet) {
                    Ok(audio_buf) => {
                        let spec = *audio_buf.spec();
                        let ch = spec.channels.count().max(1);
                        let capacity = audio_buf.capacity() as u64;
                        let need_new = match sample_buf.as_ref() {
                            Some(s) => (audio_buf.capacity() * ch) > s.capacity(),
                            None => true,
                        };
                        if need_new {
                            sample_buf = Some(SampleBuffer::new(capacity, spec));
                        }
                        let sbuf = sample_buf.as_mut().unwrap();
                        sbuf.copy_interleaved_ref(audio_buf);
                        (sbuf.samples(), ch)
                    }
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(e) => {
                        *metrics.decode_error.lock().unwrap() =
                            Some(format!("AAC decode error: {}", e));
                        break;
                    }
                }
            } else {
                break;
            };

        let frames_in = decoded_interleaved.len() / actual_channels;
        if let Some(ref mut rs) = resampler {
            for frame in decoded_interleaved.chunks_exact(actual_channels) {
                for (ch, buf) in resample_in.iter_mut().enumerate() {
                    let src_ch = ch.min(actual_channels - 1);
                    buf.push(frame[src_ch]);
                }
            }
            let needed = rs.input_frames_next();
            while resample_in[0].len() >= needed {
                if metrics.quit.load(Ordering::Acquire)
                    || metrics.pending_seek_ms.load(Ordering::Acquire) != NO_SEEK_MS
                {
                    break;
                }
                let chunk_refs: Vec<&[f32]> = resample_in.iter().map(|v| &v[..needed]).collect();
                match rs.process(&chunk_refs, None) {
                    Ok(out_planar) => {
                        for v in &mut resample_in {
                            v.drain(..needed);
                        }
                        let out_frames = out_planar[0].len();
                        interleaved_out.clear();
                        interleaved_out.reserve(out_frames * out_channels);
                        let n_ch = out_planar.len().min(out_channels);
                        for f in 0..out_frames {
                            for ch_buf in out_planar.iter().take(n_ch) {
                                interleaved_out.push(ch_buf[f]);
                            }
                            if n_ch < out_channels {
                                interleaved_out
                                    .resize(interleaved_out.len() + (out_channels - n_ch), 0.0);
                            }
                        }
                        emit_processed_chunk(
                            &interleaved_out,
                            out_rate,
                            out_channels,
                            track_duration_secs,
                            skip_silence_enabled,
                            &mut silent_frames_streak,
                            &mut pitch_tempo,
                            &mut pt_out,
                            &mut prod,
                            &metrics,
                            prebuffer_target_samples,
                        );
                    }
                    Err(e) => {
                        *metrics.decode_error.lock().unwrap() =
                            Some(format!("Resample error: {}", e));
                        break 'decode_loop;
                    }
                }
            }
        } else if actual_channels == out_channels {
            emit_processed_chunk(
                decoded_interleaved,
                out_rate,
                out_channels,
                track_duration_secs,
                skip_silence_enabled,
                &mut silent_frames_streak,
                &mut pitch_tempo,
                &mut pt_out,
                &mut prod,
                &metrics,
                prebuffer_target_samples,
            );
        } else {
            interleaved_out.clear();
            interleaved_out.reserve(frames_in * out_channels);
            for f in 0..frames_in {
                for ch in 0..out_channels {
                    let src_ch = ch.min(actual_channels - 1);
                    interleaved_out.push(decoded_interleaved[f * actual_channels + src_ch]);
                }
            }
            emit_processed_chunk(
                &interleaved_out,
                out_rate,
                out_channels,
                track_duration_secs,
                skip_silence_enabled,
                &mut silent_frames_streak,
                &mut pitch_tempo,
                &mut pt_out,
                &mut prod,
                &metrics,
                prebuffer_target_samples,
            );
        }
    }

    metrics.prebuffered.store(true, Ordering::Release);
    metrics.decode_finished.store(true, Ordering::Relaxed);
}

#[allow(clippy::too_many_arguments)]
fn emit_processed_chunk(
    pcm: &[f32],
    out_rate: u32,
    out_channels: usize,
    track_duration_secs: f64,
    skip_silence_enabled: bool,
    silent_frames_streak: &mut usize,
    pitch_tempo: &mut PitchTempoProcessor,
    pt_out: &mut Vec<f32>,
    prod: &mut HeapProd<f32>,
    metrics: &DeckMetrics,
    prebuffer_target_samples: usize,
) {
    if pcm.is_empty() {
        return;
    }

    let chunk_frames = pcm.len() / out_channels.max(1);
    if skip_silence_enabled {
        let pos_secs = metrics.played_milli_frames.load(Ordering::Relaxed) as f64
            / (1000.0 * out_rate.max(1) as f64);
        let near_intro = pos_secs > 1.5 && pos_secs < 15.0;
        let near_outro = track_duration_secs > 0.0 && pos_secs > track_duration_secs - 20.0;
        if near_intro || near_outro {
            let sum_sq: f64 = pcm.iter().map(|&s| (s as f64) * (s as f64)).sum();
            let rms = (sum_sq / pcm.len() as f64).sqrt();
            if rms < 0.005 {
                *silent_frames_streak += chunk_frames;
                if *silent_frames_streak >= (out_rate as usize * 4) / 5 {
                    metrics
                        .played_milli_frames
                        .fetch_add(chunk_frames as u64 * 1000, Ordering::Relaxed);
                    return;
                }
            } else {
                *silent_frames_streak = 0;
            }
        } else {
            *silent_frames_streak = 0;
        }
    }

    pitch_tempo.process(pcm, pt_out);
    if !pt_out.is_empty() {
        push_interleaved_samples(prod, pt_out, metrics, prebuffer_target_samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct UnresolvedResolver;
    impl AudioSourceResolver for UnresolvedResolver {
        fn resolve(
            &self,
            _video_id: &str,
            _prefer_aac: bool,
            _quality: StreamQuality,
        ) -> Result<ResolvedAudioStream, String> {
            Err("unused in tests".to_string())
        }
    }

    fn test_track(id: &str, artist_id: Option<&str>) -> Track {
        Track {
            id: id.to_string(),
            title: "Test Song".to_string(),
            artists: vec!["Test Artist".to_string()],
            artist_id: artist_id.map(|s| s.to_string()),
            album: None,
            album_id: None,
            duration_secs: None,
            thumbnail_url: None,
        }
    }

    #[test]
    fn reduced_copies_are_replaced_only_when_better_can_be_fetched() {
        assert!(cached_copy_is_fine(false, Some(StreamQuality::DataSaver)));
        assert!(cached_copy_is_fine(false, Some(StreamQuality::High)));
        assert!(cached_copy_is_fine(true, Some(StreamQuality::DataSaver)));
        assert!(cached_copy_is_fine(true, None));
        assert!(!cached_copy_is_fine(true, Some(StreamQuality::High)));
    }

    #[test]
    fn patch_track_artist_id_fills_missing_id_on_current_track_only() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let engine = AudioEngine::new(rt.handle().clone(), Arc::new(UnresolvedResolver));

        // Headless: no mixer, but the track metadata is still recorded.
        engine.play_track(test_track("vid1", None));
        engine.patch_track_artist_id("vid1", "UCartist1");
        let snap = engine.snapshot();
        assert_eq!(
            snap.current_track.as_ref().unwrap().artist_id.as_deref(),
            Some("UCartist1")
        );

        // An existing id is never overwritten.
        engine.patch_track_artist_id("vid1", "UCother");
        let snap = engine.snapshot();
        assert_eq!(
            snap.current_track.as_ref().unwrap().artist_id.as_deref(),
            Some("UCartist1")
        );

        // Patches for a different video id are ignored.
        engine.play_track(test_track("vid2", None));
        engine.patch_track_artist_id("vid1", "UCstale");
        let snap = engine.snapshot();
        assert_eq!(snap.current_track.as_ref().unwrap().id, "vid2");
        assert_eq!(snap.current_track.as_ref().unwrap().artist_id, None);

        // A track that already carries an id stays untouched.
        engine.play_track(test_track("vid3", Some("UCalready")));
        engine.patch_track_artist_id("vid3", "UCnew");
        let snap = engine.snapshot();
        assert_eq!(
            snap.current_track.as_ref().unwrap().artist_id.as_deref(),
            Some("UCalready")
        );
    }
}
