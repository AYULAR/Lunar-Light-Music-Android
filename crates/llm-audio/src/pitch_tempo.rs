use std::f32::consts::PI;

use crate::formant::FormantKeeper;

#[cfg(unix)]
mod rubberband_ffi {
    use std::ffi::{c_double, c_int, c_uint, c_void, CStr};
    use std::sync::OnceLock;

    pub const RB_OPTION_PROCESS_REALTIME: c_int = 0x0000_0001;
    pub const RB_OPTION_FORMANT_SHIFTED: c_int = 0x0000_0000;
    pub const RB_OPTION_FORMANT_PRESERVED: c_int = 0x0100_0000;
    pub const RB_OPTION_PITCH_HIGH_QUALITY: c_int = 0x0200_0000;
    pub const RB_OPTION_CHANNELS_TOGETHER: c_int = 0x1000_0000;
    pub const RB_OPTION_ENGINE_FINER: c_int = 0x2000_0000;

    #[repr(C)]
    pub struct RubberBandStateOpaque {
        _private: [u8; 0],
    }
    pub type RubberBandState = *mut RubberBandStateOpaque;

    pub struct RubberBandApi {
        _lib: *mut c_void,
        pub new: unsafe extern "C" fn(c_uint, c_uint, c_int, c_double, c_double) -> RubberBandState,
        pub delete: unsafe extern "C" fn(RubberBandState),
        pub reset: unsafe extern "C" fn(RubberBandState),
        pub set_time_ratio: unsafe extern "C" fn(RubberBandState, c_double),
        pub set_pitch_scale: unsafe extern "C" fn(RubberBandState, c_double),
        pub set_formant_option: unsafe extern "C" fn(RubberBandState, c_int),
        pub set_max_process_size: unsafe extern "C" fn(RubberBandState, c_uint),
        pub process: unsafe extern "C" fn(RubberBandState, *const *const f32, c_uint, c_int),
        pub available: unsafe extern "C" fn(RubberBandState) -> c_int,
        pub retrieve: unsafe extern "C" fn(RubberBandState, *const *mut f32, c_uint) -> c_uint,
    }

    unsafe impl Send for RubberBandApi {}
    unsafe impl Sync for RubberBandApi {}

    unsafe fn load_sym<T>(lib: *mut c_void, name: &CStr) -> Option<T> {
        let ptr = unsafe { libc::dlsym(lib, name.as_ptr()) };
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute_copy(&ptr) })
        }
    }

    pub fn get_api() -> Option<&'static RubberBandApi> {
        static API: OnceLock<Option<RubberBandApi>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let candidates: &[&CStr] = &[
                c"librubberband.so.3",
                c"librubberband.so.2",
                c"librubberband.so",
                c"librubberband.dylib",
            ];
            let mut lib = std::ptr::null_mut();
            for name in candidates {
                let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
                if !handle.is_null() {
                    lib = handle;
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }

            Some(RubberBandApi {
                _lib: lib,
                new: load_sym(lib, c"rubberband_new")?,
                delete: load_sym(lib, c"rubberband_delete")?,
                reset: load_sym(lib, c"rubberband_reset")?,
                set_time_ratio: load_sym(lib, c"rubberband_set_time_ratio")?,
                set_pitch_scale: load_sym(lib, c"rubberband_set_pitch_scale")?,
                set_formant_option: load_sym(lib, c"rubberband_set_formant_option")?,
                set_max_process_size: load_sym(lib, c"rubberband_set_max_process_size")?,
                process: load_sym(lib, c"rubberband_process")?,
                available: load_sym(lib, c"rubberband_available")?,
                retrieve: load_sym(lib, c"rubberband_retrieve")?,
            })
        })
        .as_ref()
    }

    pub struct RubberBandProcessor {
        api: &'static RubberBandApi,
        state: RubberBandState,
        channels: usize,
        planar_in: Vec<Vec<f32>>,
        planar_out: Vec<Vec<f32>>,
        in_ptrs: Vec<*const f32>,
        out_ptrs: Vec<*mut f32>,
        was_bypass: bool,
    }

    unsafe impl Send for RubberBandProcessor {}

    impl RubberBandProcessor {
        pub fn try_new(sample_rate: u32, channels: usize) -> Option<Self> {
            let api = get_api()?;
            let opts = RB_OPTION_PROCESS_REALTIME
                | RB_OPTION_ENGINE_FINER
                | RB_OPTION_PITCH_HIGH_QUALITY
                | RB_OPTION_CHANNELS_TOGETHER;
            let state = unsafe { (api.new)(sample_rate, channels as c_uint, opts, 1.0, 1.0) };
            if state.is_null() {
                return None;
            }
            unsafe {
                (api.set_max_process_size)(state, 4096);
            }
            Some(Self {
                api,
                state,
                channels,
                planar_in: vec![Vec::with_capacity(2048); channels],
                planar_out: vec![Vec::with_capacity(4096); channels],
                in_ptrs: vec![std::ptr::null(); channels],
                out_ptrs: vec![std::ptr::null_mut(); channels],
                was_bypass: true,
            })
        }

        pub fn set_params(&mut self, speed: f32, pitch_semitones: i32, preserve_formant: bool) {
            let time_ratio = 1.0 / speed as f64;
            let pitch_scale = 2.0_f64.powf(pitch_semitones as f64 / 12.0);
            let formant_opt = if preserve_formant {
                RB_OPTION_FORMANT_PRESERVED
            } else {
                RB_OPTION_FORMANT_SHIFTED
            };
            unsafe {
                (self.api.set_time_ratio)(self.state, time_ratio);
                (self.api.set_pitch_scale)(self.state, pitch_scale);
                (self.api.set_formant_option)(self.state, formant_opt);
            }
        }

        pub fn reset(&mut self) {
            unsafe {
                (self.api.reset)(self.state);
            }
            self.was_bypass = true;
        }

        pub fn process(&mut self, input: &[f32], is_bypass: bool, out: &mut Vec<f32>) {
            out.clear();
            if input.is_empty() {
                return;
            }
            if is_bypass {
                if !self.was_bypass {
                    self.reset();
                }
                out.extend_from_slice(input);
                return;
            }
            self.was_bypass = false;

            let ch = self.channels;
            let total_frames = input.len() / ch;
            const CHUNK_FRAMES: usize = 2048;

            let mut offset = 0;
            while offset < total_frames {
                let n = (total_frames - offset).min(CHUNK_FRAMES);
                for buf in self.planar_in.iter_mut().take(ch) {
                    buf.clear();
                    buf.reserve(n);
                }
                for frame in input[offset * ch..(offset + n) * ch].chunks_exact(ch) {
                    for (buf, sample) in self.planar_in.iter_mut().zip(frame.iter()) {
                        buf.push(*sample);
                    }
                }
                for c in 0..ch {
                    self.in_ptrs[c] = self.planar_in[c].as_ptr();
                }

                unsafe {
                    (self.api.process)(self.state, self.in_ptrs.as_ptr(), n as c_uint, 0);
                }

                loop {
                    let avail = unsafe { (self.api.available)(self.state) };
                    if avail <= 0 {
                        break;
                    }
                    let want = (avail as usize).min(4096);
                    for c in 0..ch {
                        self.planar_out[c].resize(want, 0.0);
                        self.out_ptrs[c] = self.planar_out[c].as_mut_ptr();
                    }
                    let got = unsafe {
                        (self.api.retrieve)(self.state, self.out_ptrs.as_ptr(), want as c_uint)
                    } as usize;
                    if got == 0 {
                        break;
                    }
                    out.reserve(got * ch);
                    for f in 0..got {
                        for ch_buf in self.planar_out.iter().take(ch) {
                            out.push(ch_buf[f]);
                        }
                    }
                }

                offset += n;
            }
        }
    }

    impl Drop for RubberBandProcessor {
        fn drop(&mut self) {
            if !self.state.is_null() {
                unsafe {
                    (self.api.delete)(self.state);
                }
                self.state = std::ptr::null_mut();
            }
        }
    }
}

/// Pure-Rust WSOLA fallback when `librubberband` is unavailable.
struct WsolaProcessor {
    channels: usize,
    speed: f32,
    pitch_semitones: i32,
    win_frames: usize,
    synth_hop: usize,
    search_radius: usize,
    hann: Vec<f32>,
    in_buf: Vec<f32>,
    in_cursor_f: f64,
    ola_buf: Vec<f32>,
    ola_norm: Vec<f32>,
    ola_ready: Vec<f32>,
    rs_pos: f64,
}

impl WsolaProcessor {
    fn new(sample_rate: u32, channels: usize) -> Self {
        let sr = sample_rate.max(8000);
        let ch = channels.max(1);
        let win_frames = ((sr as usize * 40) / 1000).max(64) & !1;
        let synth_hop = (win_frames / 2).max(32);
        let search_radius = ((sr as usize * 10) / 1000).max(16);

        let hann = (0..win_frames)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / win_frames as f32).cos()))
            .collect();

        Self {
            channels: ch,
            speed: 1.0,
            pitch_semitones: 0,
            win_frames,
            synth_hop,
            search_radius,
            hann,
            in_buf: Vec::with_capacity(win_frames * ch * 4),
            in_cursor_f: 0.0,
            ola_buf: vec![0.0; win_frames * ch],
            ola_norm: vec![0.0; win_frames],
            ola_ready: Vec::with_capacity(win_frames * ch * 2),
            rs_pos: 0.0,
        }
    }

    fn set_params(&mut self, speed: f32, pitch_semitones: i32) {
        self.speed = speed;
        self.pitch_semitones = pitch_semitones;
    }

    fn reset(&mut self) {
        self.in_buf.clear();
        self.in_cursor_f = 0.0;
        self.ola_buf.fill(0.0);
        self.ola_norm.fill(0.0);
        self.ola_ready.clear();
        self.rs_pos = 0.0;
    }

    fn process(&mut self, input: &[f32], is_bypass: bool, out: &mut Vec<f32>) {
        out.clear();
        if input.is_empty() {
            return;
        }
        if is_bypass {
            if !self.in_buf.is_empty() || !self.ola_ready.is_empty() {
                self.reset();
            }
            out.extend_from_slice(input);
            return;
        }

        self.in_buf.extend_from_slice(input);

        let pitch_factor = 2.0_f64.powf(self.pitch_semitones as f64 / 12.0);
        let stretch_ratio = pitch_factor / self.speed as f64;
        let analysis_hop_f = self.synth_hop as f64 / stretch_ratio;

        let ch = self.channels;
        loop {
            let total_in_frames = self.in_buf.len() / ch;
            let base_idx = self.in_cursor_f.round() as isize;
            let max_needed = base_idx + self.search_radius as isize + self.win_frames as isize;
            if max_needed > total_in_frames as isize {
                break;
            }

            let best_offset = self.find_best_offset(base_idx);
            let start_frame = (base_idx + best_offset).max(0) as usize;

            for f in 0..self.win_frames {
                let w = self.hann[f];
                self.ola_norm[f] += w;
                let src_base = (start_frame + f) * ch;
                let dst_base = f * ch;
                for c in 0..ch {
                    self.ola_buf[dst_base + c] += self.in_buf[src_base + c] * w;
                }
            }

            for f in 0..self.synth_hop {
                let norm = self.ola_norm[f].max(1e-6);
                let base = f * ch;
                for c in 0..ch {
                    self.ola_ready.push(self.ola_buf[base + c] / norm);
                }
            }

            let rem_frames = self.win_frames - self.synth_hop;
            self.ola_buf.copy_within(self.synth_hop * ch.., 0);
            self.ola_buf[rem_frames * ch..].fill(0.0);
            self.ola_norm.copy_within(self.synth_hop.., 0);
            self.ola_norm[rem_frames..].fill(0.0);

            self.in_cursor_f += analysis_hop_f;

            let safe_keep_from =
                (self.in_cursor_f.floor() as isize - self.search_radius as isize).max(0) as usize;
            if safe_keep_from > self.win_frames * 2 {
                self.in_buf.drain(..safe_keep_from * ch);
                self.in_cursor_f -= safe_keep_from as f64;
            }
        }

        self.resample_ready_to_out(pitch_factor, out);
    }

    fn find_best_offset(&self, base_idx: isize) -> isize {
        let ch = self.channels;
        let overlap_len = (self.win_frames - self.synth_hop).min(256);
        if overlap_len == 0 {
            return 0;
        }
        let mut energy = 0.0_f32;
        for f in 0..overlap_len {
            for c in 0..ch {
                let s = self.ola_buf[f * ch + c];
                energy += s * s;
            }
        }
        if energy < 1e-8 {
            return 0;
        }

        let min_off = -(self.search_radius as isize).min(base_idx);
        let max_off = self.search_radius as isize;
        let mut best_off = 0isize;
        let mut best_corr = f32::NEG_INFINITY;

        let mut off = min_off;
        while off <= max_off {
            let corr = self.cross_corr(base_idx + off, overlap_len);
            if corr > best_corr {
                best_corr = corr;
                best_off = off;
            }
            off += 4;
        }
        for refine in (best_off - 3).max(min_off)..=(best_off + 3).min(max_off) {
            let corr = self.cross_corr(base_idx + refine, overlap_len);
            if corr > best_corr {
                best_corr = corr;
                best_off = refine;
            }
        }
        best_off
    }

    #[inline]
    fn cross_corr(&self, start_frame: isize, overlap_len: usize) -> f32 {
        let ch = self.channels;
        let start = start_frame.max(0) as usize;
        let mut sum = 0.0_f32;
        for f in 0..overlap_len {
            let src_idx = (start + f) * ch;
            let ola_idx = f * ch;
            let mut a = 0.0_f32;
            let mut b = 0.0_f32;
            for c in 0..ch {
                a += self.ola_buf[ola_idx + c];
                b += self.in_buf[src_idx + c];
            }
            sum += a * b;
        }
        sum
    }

    fn resample_ready_to_out(&mut self, pitch_factor: f64, out: &mut Vec<f32>) {
        let ch = self.channels;
        let ready_frames = self.ola_ready.len() / ch;
        if ready_frames < 4 {
            return;
        }

        if (pitch_factor - 1.0).abs() < 1e-6 {
            let emit_frames = ready_frames - 2;
            out.extend_from_slice(&self.ola_ready[..emit_frames * ch]);
            self.ola_ready.drain(..emit_frames * ch);
            self.rs_pos = 0.0;
            return;
        }

        let max_pos = (ready_frames - 2) as f64;
        while self.rs_pos < max_pos {
            let idx = self.rs_pos.floor() as usize;
            let frac = (self.rs_pos - idx as f64) as f32;
            let i0 = idx.saturating_sub(1);
            let i1 = idx;
            let i2 = idx + 1;
            let i3 = (idx + 2).min(ready_frames - 1);

            for c in 0..ch {
                let y0 = self.ola_ready[i0 * ch + c];
                let y1 = self.ola_ready[i1 * ch + c];
                let y2 = self.ola_ready[i2 * ch + c];
                let y3 = self.ola_ready[i3 * ch + c];
                out.push(cubic_hermite(y0, y1, y2, y3, frac));
            }
            self.rs_pos += pitch_factor;
        }

        let consumed = (self.rs_pos.floor() as usize).saturating_sub(1);
        if consumed > 0 {
            self.ola_ready.drain(..consumed * ch);
            self.rs_pos -= consumed as f64;
        }
    }
}

#[inline]
fn cubic_hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

enum Backend {
    #[cfg(unix)]
    RubberBand(rubberband_ffi::RubberBandProcessor),
    Wsola(WsolaProcessor),
}

/// Studio-grade tempo-preserving pitch shifter and independent playback speed processor.
///
/// Uses RubberBand R3 (`EngineFiner` + optional formant preservation) when `librubberband`
/// is available, falling back to pure-Rust WSOLA + cubic Hermite resampling otherwise,
/// followed by [`FormantKeeper`] when the voice should keep its character.
pub struct PitchTempoProcessor {
    sample_rate: u32,
    speed: f32,
    pitch_semitones: i32,
    preserve_formant: bool,
    backend: Backend,
    /// Does for the built-in shifter what RubberBand does by itself.
    formant: FormantKeeper,
    formant_used: bool,
}

impl PitchTempoProcessor {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let sr = sample_rate.max(8000);
        let ch = channels.max(1);
        #[cfg(unix)]
        let backend = match rubberband_ffi::RubberBandProcessor::try_new(sr, ch) {
            Some(rb) => Backend::RubberBand(rb),
            None => Backend::Wsola(WsolaProcessor::new(sr, ch)),
        };
        #[cfg(not(unix))]
        let backend = Backend::Wsola(WsolaProcessor::new(sr, ch));

        Self {
            sample_rate: sr,
            speed: 1.0,
            pitch_semitones: 0,
            preserve_formant: false,
            backend,
            formant: FormantKeeper::new(sr, ch),
            formant_used: false,
        }
    }

    pub fn set_params(&mut self, speed: f32, pitch_semitones: i32, preserve_formant: bool) {
        let safe_speed = if speed.is_finite() { speed } else { 1.0 };
        let clamped_speed = safe_speed.clamp(0.5, 2.0);
        let clamped_pitch = pitch_semitones.clamp(-12, 12);
        if (self.speed - clamped_speed).abs() > 1e-4
            || self.pitch_semitones != clamped_pitch
            || self.preserve_formant != preserve_formant
        {
            self.speed = clamped_speed;
            self.pitch_semitones = clamped_pitch;
            self.preserve_formant = preserve_formant;
            match &mut self.backend {
                #[cfg(unix)]
                Backend::RubberBand(rb) => {
                    rb.set_params(clamped_speed, clamped_pitch, preserve_formant);
                }
                Backend::Wsola(w) => {
                    w.set_params(clamped_speed, clamped_pitch);
                }
            }
        }
    }

    #[inline]
    pub fn is_bypass(&self) -> bool {
        (self.speed - 1.0).abs() < 1e-4 && self.pitch_semitones == 0
    }

    pub fn is_rubberband_active(&self) -> bool {
        match &self.backend {
            #[cfg(unix)]
            Backend::RubberBand(_) => true,
            Backend::Wsola(_) => false,
        }
    }

    pub fn reset(&mut self) {
        match &mut self.backend {
            #[cfg(unix)]
            Backend::RubberBand(rb) => rb.reset(),
            Backend::Wsola(w) => w.reset(),
        }
        self.formant.reset();
    }

    /// Processes interleaved input PCM frames and appends processed interleaved frames to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let bypass = self.is_bypass();
        match &mut self.backend {
            #[cfg(unix)]
            Backend::RubberBand(rb) => rb.process(input, bypass, out),
            Backend::Wsola(w) => {
                w.process(input, bypass, out);
                if self.preserve_formant && self.pitch_semitones != 0 {
                    let factor = 2.0_f32.powf(self.pitch_semitones as f32 / 12.0);
                    self.formant.process(out, factor);
                } else if self.formant_used {
                    self.formant.reset();
                }
                self.formant_used = self.preserve_formant && self.pitch_semitones != 0;
            }
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_sine(freq: f32, sr: u32, secs: f32) -> Vec<f32> {
        let frames = (sr as f32 * secs) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (2.0 * PI * freq * i as f32 / sr as f32).sin() * 0.5;
            out.push(s);
            out.push(s);
        }
        out
    }

    #[test]
    fn bypass_is_exact() {
        let mut proc = PitchTempoProcessor::new(48000, 2);
        let input = make_sine(440.0, 48000, 0.1);
        let mut out = Vec::new();
        proc.process(&input, &mut out);
        assert_eq!(input, out);
    }

    #[test]
    fn speed_scales_output_length() {
        let input = make_sine(440.0, 48000, 2.0);

        let mut fast = PitchTempoProcessor::new(48000, 2);
        fast.set_params(1.5, 0, false);
        let mut out_fast = Vec::new();
        fast.process(&input, &mut out_fast);
        let ratio_fast = out_fast.len() as f32 / input.len() as f32;
        assert!(
            (ratio_fast - (1.0 / 1.5)).abs() < 0.12,
            "ratio_fast={ratio_fast}"
        );

        let mut slow = PitchTempoProcessor::new(48000, 2);
        slow.set_params(0.5, 0, false);
        let mut out_slow = Vec::new();
        slow.process(&input, &mut out_slow);
        let ratio_slow = out_slow.len() as f32 / input.len() as f32;
        assert!((ratio_slow - 2.0).abs() < 0.25, "ratio_slow={ratio_slow}");
    }

    #[test]
    fn pitch_shift_up_octave_preserves_duration_and_doubles_freq() {
        let sr = 48000;
        let input = make_sine(440.0, sr, 2.0);
        let mut proc = PitchTempoProcessor::new(sr, 2);
        proc.set_params(1.0, 12, true);
        let mut out = Vec::new();
        proc.process(&input, &mut out);

        let dur_ratio = out.len() as f32 / input.len() as f32;
        assert!((dur_ratio - 1.0).abs() < 0.12, "dur_ratio={dur_ratio}");

        let start = out.len() / 4;
        let end = (out.len() * 3) / 4;
        let mut crossings = 0usize;
        let mut prev = out[start];
        for i in (start + 2..end).step_by(2) {
            let cur = out[i];
            if prev <= 0.0 && cur > 0.0 {
                crossings += 1;
            }
            prev = cur;
        }
        let frames_measured = (end - start) / 2;
        let est_freq = crossings as f32 * sr as f32 / frames_measured as f32;
        assert!(
            (est_freq - 880.0).abs() < 45.0,
            "expected ~880Hz, got {est_freq}Hz"
        );
    }

    #[test]
    fn keeping_the_voice_works_without_rubberband() {
        let input = make_sine(440.0, 48000, 1.0);
        let shift = |keep: bool| {
            let mut proc = PitchTempoProcessor::new(48000, 2);
            proc.backend = Backend::Wsola(WsolaProcessor::new(48000, 2));
            proc.set_params(1.0, 5, keep);
            let mut out = Vec::new();
            let mut all = Vec::new();
            for chunk in input.chunks(960 * 2) {
                proc.process(chunk, &mut out);
                all.extend_from_slice(&out);
            }
            all
        };
        let (off, on) = (shift(false), shift(true));
        assert!(
            off.len() - on.len() <= 2048 * 2,
            "it only holds back one block"
        );
        assert!(off[..on.len()] != on[..]);
    }

    fn feed_chunks<F: FnMut(&[f32], &mut Vec<f32>)>(
        input: &[f32],
        chunk_samples: usize,
        mut process: F,
    ) -> usize {
        let mut out = Vec::new();
        let mut total_out = 0usize;
        for chunk in input.chunks(chunk_samples) {
            process(chunk, &mut out);
            total_out += out.len();
        }
        total_out
    }

    #[test]
    fn mid_stream_speed_changes_scale_opus_sized_chunks() {
        let sr = 48_000;
        let chunk_samples = 960 * 2; // 20ms stereo Opus packet
        let input = make_sine(440.0, sr, 1.5);
        let mut proc = PitchTempoProcessor::new(sr, 2);
        let mut out = Vec::new();

        // Warm up at 1.0x bypass
        let n1 = feed_chunks(&input[..sr as usize * 2 / 2], chunk_samples, |c, o| {
            proc.process(c, o);
            *o = o.clone();
        });
        assert_eq!(n1, sr as usize * 2 / 2);

        // Switch mid-stream to 1.5x
        proc.set_params(1.5, 0, false);
        let n15 = feed_chunks(&input, chunk_samples, |c, o| proc.process(c, o));
        let r15 = n15 as f32 / input.len() as f32;
        assert!(
            (r15 - (1.0 / 1.5)).abs() < 0.15,
            "mid-stream 1.5x ratio={r15}"
        );

        // Switch mid-stream to 0.5x
        proc.set_params(0.5, 0, false);
        let n05 = feed_chunks(&input, chunk_samples, |c, o| proc.process(c, o));
        let r05 = n05 as f32 / input.len() as f32;
        assert!((r05 - 2.0).abs() < 0.28, "mid-stream 0.5x ratio={r05}");

        // Switch mid-stream to 2.0x
        proc.set_params(2.0, 0, false);
        let n20 = feed_chunks(&input, chunk_samples, |c, o| proc.process(c, o));
        let r20 = n20 as f32 / input.len() as f32;
        assert!((r20 - 0.5).abs() < 0.15, "mid-stream 2.0x ratio={r20}");

        // Back to 1.0x bypass
        proc.set_params(1.0, 0, false);
        proc.process(&input[..chunk_samples], &mut out);
        assert_eq!(out.len(), chunk_samples);
    }

    #[test]
    fn wsola_mid_stream_speed_changes_scale_opus_sized_chunks() {
        let sr = 48_000;
        let chunk_samples = 960 * 2;
        let input = make_sine(440.0, sr, 1.5);
        let mut w = WsolaProcessor::new(sr, 2);

        w.set_params(1.5, 0);
        let n15 = feed_chunks(&input, chunk_samples, |c, o| w.process(c, false, o));
        let r15 = n15 as f32 / input.len() as f32;
        assert!((r15 - (1.0 / 1.5)).abs() < 0.15, "wsola 1.5x ratio={r15}");

        w.set_params(0.5, 0);
        let n05 = feed_chunks(&input, chunk_samples, |c, o| w.process(c, false, o));
        let r05 = n05 as f32 / input.len() as f32;
        assert!((r05 - 2.0).abs() < 0.28, "wsola 0.5x ratio={r05}");

        w.set_params(2.0, 0);
        let n20 = feed_chunks(&input, chunk_samples, |c, o| w.process(c, false, o));
        let r20 = n20 as f32 / input.len() as f32;
        assert!((r20 - 0.5).abs() < 0.15, "wsola 2.0x ratio={r20}");
    }
}
