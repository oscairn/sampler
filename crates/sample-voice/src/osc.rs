// SPDX-License-Identifier: AGPL-3.0-or-later
//! Band-limited `no_std` Virtual Analog, SuperSAW (7-detuned saws), and White/Pink Noise oscillators
//! for per-element synthesis in `sample-voice`, with zero heap allocations and sample-accurate
//! hard sync and audio-rate cross-modulation (XMOD) hooks.

use crate::SUB;
use core::f32::consts::TAU;
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

/// Per-element oscillator waveform mode (`Param::OscType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum OscType {
    /// Standard PCM sample playback (default).
    #[default]
    Pcm = 0,
    /// Band-limited PolyBLEP sawtooth.
    VaSaw = 1,
    /// Band-limited PolyBLEP square / variable pulse width (PWM).
    VaPulse = 2,
    /// Band-limited PolyBLAMP triangle.
    VaTri = 3,
    /// Pure sine wave.
    VaSine = 4,
    /// 7-detuned band-limited saws (SuperSAW) with detune spread and side-osc mix.
    SuperSaw = 5,
    /// Uniform PRNG white noise.
    NoiseWhite = 6,
    /// -3 dB/octave Voss/Kellet pink noise.
    NoisePink = 7,
}

impl OscType {
    #[inline]
    pub const fn of(raw: i32) -> Self {
        match raw {
            1 => Self::VaSaw,
            2 => Self::VaPulse,
            3 => Self::VaTri,
            4 => Self::VaSine,
            5 => Self::SuperSaw,
            6 => Self::NoiseWhite,
            7 => Self::NoisePink,
            _ => Self::Pcm,
        }
    }

    #[inline]
    pub const fn is_pcm(self) -> bool {
        matches!(self, Self::Pcm)
    }
}

/// Seven-saw SuperSAW detune ratios (symmetric around center saw 3).
const SUPERSAW_RATIOS: [f32; 7] =
    [-0.110_023_13, -0.062_884_39, -0.019_523_56, 0.0, 0.019_912_21, 0.062_165_38, 0.107_452_42];

/// Staggered initial phases for SuperSAW voices to avoid a coherent click on note-on.
const SUPERSAW_INIT_PHASES: [f32; 7] = [0.13, 0.29, 0.47, 0.0, 0.61, 0.79, 0.91];

/// 2nd-order PolyBLEP residual for a step discontinuity at phase `t` in `[0, 1)` with step `dt`.
#[inline(always)]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let u = t / dt;
        u + u - u * u - 1.0
    } else if t > 1.0 - dt {
        let u = (t - 1.0) / dt;
        u * u + u + u + 1.0
    } else {
        0.0
    }
}

/// 2nd-order PolyBLAMP residual for a slope discontinuity (triangle peaks) at phase `t` with step `dt`.
#[inline(always)]
fn poly_blamp(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let u = t / dt - 1.0;
        -(dt / 3.0) * u * u * u
    } else if t > 1.0 - dt {
        let u = (t - 1.0) / dt + 1.0;
        (dt / 3.0) * u * u * u
    } else {
        0.0
    }
}

/// Per-voice oscillator state (no heap allocations; plain floats + xorshift state).
#[derive(Clone, Debug)]
pub struct OscState {
    /// Primary phase (and 6 side phases for SuperSAW), all in `[0, 1)`.
    pub phases: [f32; 7],
    /// Xorshift32 PRNG state for white/pink noise.
    rng: u32,
    /// Paul Kellet 7-pole pink noise filter state.
    pink: [f32; 7],
}

impl Default for OscState {
    fn default() -> Self {
        Self::new(0x1234_5678)
    }
}

impl OscState {
    pub fn new(seed: u32) -> Self {
        Self { phases: SUPERSAW_INIT_PHASES, rng: if seed == 0 { 0x9e37_79b9 } else { seed }, pink: [0.0; 7] }
    }

    pub fn reset(&mut self, seed: u32) {
        self.phases = SUPERSAW_INIT_PHASES;
        self.phases[0] = 0.0;
        self.rng = if seed == 0 { 0x9e37_79b9 } else { seed };
        self.pink = [0.0; 7];
    }

    #[inline(always)]
    fn next_white(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        // Map u32 to [-1.0, 1.0]
        (x >> 8) as f32 * (2.0 / 16_777_215.0) - 1.0
    }

    #[inline(always)]
    fn next_pink(&mut self) -> f32 {
        let w = self.next_white();
        let b = &mut self.pink;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.153_852;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let out = (b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362) * 0.18;
        b[6] = w * 0.115926;
        out.clamp(-1.0, 1.0)
    }

    /// Renders `n` (at most [`SUB`]) samples into `out` in `[-1, 1]` nominal scale.
    ///
    /// - `sync_in`: when `Some`, a `true` sample hard-resets the oscillator phase to 0.
    /// - `xmod_in`: when `Some`, modulates the instantaneous frequency/phase increment by `xmod_in[s] * xmod_depth`.
    /// - `sync_out`: when `Some`, records `true` on every sample where the primary phase wraps past 1.0.
    #[allow(clippy::too_many_arguments)]
    pub fn render_chunk(
        &mut self,
        osc_type: OscType,
        freq_hz: f32,
        rate: f32,
        pw_raw: i32,
        detune_raw: i32,
        mix_raw: i32,
        n: usize,
        sync_in: Option<&[bool; SUB]>,
        xmod_in: Option<&[f32; SUB]>,
        xmod_depth: f32,
        out: &mut [f32; SUB],
        mut sync_out: Option<&mut [bool; SUB]>,
    ) {
        let n = n.min(SUB);
        let base_dt = (freq_hz / rate).clamp(0.0, 0.49);

        if let Some(so) = sync_out.as_deref_mut() {
            so[..n].fill(false);
        }

        match osc_type {
            OscType::Pcm => {
                out[..n].fill(0.0);
            }
            OscType::VaSaw => {
                let mut p = self.phases[0];
                for s in 0..n {
                    if sync_in.is_some_and(|si| si[s]) {
                        p = 0.0;
                    }
                    let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                    let dt = (base_dt * (1.0 + mod_val)).clamp(0.0, 0.49);
                    out[s] = (2.0 * p - 1.0) - poly_blep(p, dt);
                    p += dt;
                    if p >= 1.0 {
                        p -= p.floor();
                        if let Some(so) = sync_out.as_deref_mut() {
                            so[s] = true;
                        }
                    }
                }
                self.phases[0] = p;
            }
            OscType::VaPulse => {
                let duty = 0.05 + 0.90 * (pw_raw.clamp(0, 127) as f32 / 127.0);
                let dc = 2.0 * duty - 1.0;
                let mut p = self.phases[0];
                for s in 0..n {
                    if sync_in.is_some_and(|si| si[s]) {
                        p = 0.0;
                    }
                    let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                    let dt = (base_dt * (1.0 + mod_val)).clamp(0.0, 0.49);
                    let mut p2 = p - duty;
                    if p2 < 0.0 {
                        p2 += 1.0;
                    }
                    let raw = if p < duty { 1.0 } else { -1.0 };
                    out[s] = (raw + poly_blep(p, dt) - poly_blep(p2, dt) - dc) * 0.85;
                    p += dt;
                    if p >= 1.0 {
                        p -= p.floor();
                        if let Some(so) = sync_out.as_deref_mut() {
                            so[s] = true;
                        }
                    }
                }
                self.phases[0] = p;
            }
            OscType::VaTri => {
                let mut p = self.phases[0];
                for s in 0..n {
                    if sync_in.is_some_and(|si| si[s]) {
                        p = 0.0;
                    }
                    let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                    let dt = (base_dt * (1.0 + mod_val)).clamp(0.0, 0.49);
                    let naive = if p < 0.5 { 4.0 * p - 1.0 } else { 3.0 - 4.0 * p };
                    let mut p_half = p - 0.5;
                    if p_half < 0.0 {
                        p_half += 1.0;
                    }
                    // Slope changes by +8 at p=0 and -8 at p=0.5.
                    out[s] = naive + 8.0 * poly_blamp(p, dt) - 8.0 * poly_blamp(p_half, dt);
                    p += dt;
                    if p >= 1.0 {
                        p -= p.floor();
                        if let Some(so) = sync_out.as_deref_mut() {
                            so[s] = true;
                        }
                    }
                }
                self.phases[0] = p;
            }
            OscType::VaSine => {
                let mut p = self.phases[0];
                for s in 0..n {
                    if sync_in.is_some_and(|si| si[s]) {
                        p = 0.0;
                    }
                    let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                    let dt = (base_dt * (1.0 + mod_val)).clamp(0.0, 0.49);
                    out[s] = (p * TAU).sin();
                    p += dt;
                    if p >= 1.0 {
                        p -= p.floor();
                        if let Some(so) = sync_out.as_deref_mut() {
                            so[s] = true;
                        }
                    }
                }
                self.phases[0] = p;
            }
            OscType::SuperSaw => {
                let u = detune_raw.clamp(0, 127) as f32 / 127.0;
                // Smooth quadratic detune curve up to ~±1 semitone at detune=127.
                let detune_amt = u * (0.25 + 0.75 * u) * 0.55;
                let mix = mix_raw.clamp(0, 127) as f32 / 127.0;
                let center_gain = 1.0 - 0.45 * mix;
                let side_gain = (0.75 * mix) / 6.0f32.sqrt();
                let norm = 1.0 / (center_gain * center_gain + 6.0 * side_gain * side_gain).sqrt();
                let cg = center_gain * norm;
                let sg = side_gain * norm;

                for s in 0..n {
                    if sync_in.is_some_and(|si| si[s]) {
                        for k in 0..7 {
                            self.phases[k] = 0.0;
                        }
                    }
                    let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                    let mut sum = 0.0f32;
                    for k in 0..7 {
                        let dt = (base_dt * (1.0 + SUPERSAW_RATIOS[k] * detune_amt) * (1.0 + mod_val)).clamp(0.0, 0.49);
                        let p = self.phases[k];
                        let saw = (2.0 * p - 1.0) - poly_blep(p, dt);
                        sum += saw * if k == 3 { cg } else { sg };
                        let mut next = p + dt;
                        if next >= 1.0 {
                            next -= next.floor();
                            if k == 3 {
                                if let Some(so) = sync_out.as_deref_mut() {
                                    so[s] = true;
                                }
                            }
                        }
                        self.phases[k] = next;
                    }
                    out[s] = sum;
                }
            }
            OscType::NoiseWhite => {
                for s in 0..n {
                    out[s] = self.next_white();
                }
            }
            OscType::NoisePink => {
                for s in 0..n {
                    out[s] = self.next_pink();
                }
            }
        }
    }
}
