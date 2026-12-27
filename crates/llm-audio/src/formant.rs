use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

const SIZE: usize = 2048;
const HOP: usize = SIZE / 4;
/// The spectrum's outline follows changes slower than this, which leaves out the
/// single harmonics of voices up to about 550 Hz.
const OUTLINE_SECS: f32 = 0.0018;
/// Largest correction per frequency, as a natural logarithm (12 dB).
const MAX_LOG_GAIN: f32 = 1.386;

/// Moves the resonances of a pitch-shifted voice back to where they were.
///
/// Shifting by resampling scales the whole spectrum, so its outline (which makes a
/// voice sound like that person) moves with the notes. This measures the outline and
/// reshapes the spectrum with the one it had before the shift.
pub struct FormantKeeper {
    channels: usize,
    lifter: usize,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex<f32>>,
    window: Vec<f32>,
    input: Vec<Vec<f32>>,
    overlap: Vec<Vec<f32>>,
    spectra: Vec<Vec<Complex<f32>>>,
    outline: Vec<Complex<f32>>,
}

impl FormantKeeper {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(SIZE);
        let inverse = planner.plan_fft_inverse(SIZE);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let zero = Complex::new(0.0, 0.0);
        Self {
            channels,
            lifter: ((sample_rate as f32 * OUTLINE_SECS) as usize).clamp(8, SIZE / 4),
            forward,
            inverse,
            scratch: vec![zero; scratch],
            // Applied before and after, so that four overlapping blocks add up to 2.
            window: (0..SIZE)
                .map(|i| (0.5 * (1.0 - (2.0 * PI * i as f32 / SIZE as f32).cos())).sqrt())
                .collect(),
            input: vec![Vec::new(); channels],
            overlap: vec![vec![0.0; SIZE]; channels],
            spectra: vec![vec![zero; SIZE]; channels],
            outline: vec![zero; SIZE],
        }
    }

    pub fn reset(&mut self) {
        self.input.iter_mut().for_each(Vec::clear);
        self.overlap.iter_mut().for_each(|o| o.fill(0.0));
    }

    /// Replaces the interleaved `samples`, shifted by `pitch_factor`, with corrected ones.
    pub fn process(&mut self, samples: &mut Vec<f32>, pitch_factor: f32) {
        for frame in samples.chunks_exact(self.channels) {
            for (buf, s) in self.input.iter_mut().zip(frame) {
                buf.push(*s);
            }
        }
        samples.clear();
        while self.input[0].len() >= SIZE {
            self.process_block(pitch_factor);
            for f in 0..HOP {
                samples.extend(self.overlap.iter().map(|o| o[f]));
            }
            for (o, i) in self.overlap.iter_mut().zip(&mut self.input) {
                o.copy_within(HOP.., 0);
                o[SIZE - HOP..].fill(0.0);
                i.drain(..HOP);
            }
        }
    }

    fn process_block(&mut self, pitch_factor: f32) {
        for (spec, input) in self.spectra.iter_mut().zip(&self.input) {
            for ((x, s), w) in spec.iter_mut().zip(input).zip(&self.window) {
                *x = Complex::new(s * w, 0.0);
            }
            self.forward.process_with_scratch(spec, &mut self.scratch);
        }

        // One outline for all channels, so that the stereo image stays put.
        for i in 0..SIZE {
            let power: f32 = self.spectra.iter().map(|s| s[i].norm_sqr()).sum();
            self.outline[i] = Complex::new(0.5 * (power + 1e-9).ln(), 0.0);
        }
        self.inverse
            .process_with_scratch(&mut self.outline, &mut self.scratch);
        for i in 0..=SIZE / 2 {
            let keep = if i < self.lifter {
                0.5 * (1.0 + (PI * i as f32 / self.lifter as f32).cos()) / SIZE as f32
            } else {
                0.0
            };
            self.outline[i] *= keep;
            if i > 0 && i < SIZE / 2 {
                self.outline[SIZE - i] *= keep;
            }
        }
        self.forward
            .process_with_scratch(&mut self.outline, &mut self.scratch);

        for i in 0..=SIZE / 2 {
            let from = (i as f32 * pitch_factor).min((SIZE / 2) as f32);
            let (lo, frac) = (from as usize, from.fract());
            let hi = (lo + 1).min(SIZE / 2);
            let wanted = self.outline[lo].re * (1.0 - frac) + self.outline[hi].re * frac;
            let gain = (wanted - self.outline[i].re)
                .clamp(-MAX_LOG_GAIN, MAX_LOG_GAIN)
                .exp();
            for spec in &mut self.spectra {
                spec[i] *= gain;
                if i > 0 && i < SIZE / 2 {
                    spec[SIZE - i] *= gain;
                }
            }
        }

        for (spec, out) in self.spectra.iter_mut().zip(&mut self.overlap) {
            self.inverse.process_with_scratch(spec, &mut self.scratch);
            for ((o, x), w) in out.iter_mut().zip(spec.iter()).zip(&self.window) {
                *o += x.re * w / (2 * SIZE) as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A 150 Hz voice with a resonance at `formant` Hz, in stereo.
    fn vowel(pitch: f32, formant: f32) -> Vec<f32> {
        let harmonics: Vec<(f32, f32)> = (1..60)
            .map(|h| h as f32 * pitch)
            .map(|f| (f, (-((f - formant) / 250.0).powi(2)).exp() + 0.01))
            .collect();
        (0..RATE)
            .flat_map(|i| {
                let t = i as f32 / RATE as f32;
                let s: f32 = harmonics
                    .iter()
                    .map(|(f, a)| a * (2.0 * PI * f * t).sin())
                    .sum();
                [s * 0.05; 2]
            })
            .collect()
    }

    /// Where the energy between 100 Hz and 3 kHz sits on average.
    fn centre(samples: &[f32]) -> f32 {
        let start = samples.len() / 2 / 2;
        let mut x: Vec<Complex<f32>> = (0..8192)
            .map(|i| {
                let w = 0.5 * (1.0 - (2.0 * PI * i as f32 / 8192.0).cos());
                Complex::new(samples[(start + i) * 2] * w, 0.0)
            })
            .collect();
        FftPlanner::new().plan_fft_forward(8192).process(&mut x);
        let hz = |i: usize| i as f32 * RATE as f32 / 8192.0;
        let band = (0..4096).filter(|&i| (100.0..3000.0).contains(&hz(i)));
        let (sum, weighted) = band.fold((0.0, 0.0), |(s, w), i| {
            let p = x[i].norm_sqr();
            (s + p, w + p * hz(i))
        });
        weighted / sum
    }

    #[test]
    fn unshifted_sound_passes_unchanged() {
        let input = vowel(150.0, 900.0);
        let mut out = input.clone();
        FormantKeeper::new(RATE, 2).process(&mut out, 1.0);
        // The first blocks have nothing to overlap with.
        for i in SIZE * 2..out.len() {
            assert!((out[i] - input[i]).abs() < 1e-3, "at {i}");
        }
    }

    #[test]
    fn resonance_returns_to_where_it_was() {
        for semitones in [-5.0_f32, 5.0] {
            let p = 2.0_f32.powf(semitones / 12.0);
            let mut out = vowel(150.0 * p, 900.0 * p);
            let shifted = centre(&out);
            FormantKeeper::new(RATE, 2).process(&mut out, p);
            let kept = centre(&out);
            assert!(
                (kept - 900.0).abs() < (shifted - 900.0).abs() * 0.4,
                "{semitones}: shifted to {shifted}, corrected to {kept}"
            );
        }
    }
}
