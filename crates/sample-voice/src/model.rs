// SPDX-License-Identifier: AGPL-3.0-or-later
//! The engine's model configuration: plain data a caller fills from a model file. The defaults are the built-in laws.
//! Each note latches its sound's model at note-on, so sounding notes keep the model they started with.
//!
//! Optional numeric knot tables (`KnotTable`) override the built-in filter, envelope, velocity, pan, and LFO curves
//! with data-driven model laws without hardcoding maker branches in engine DSP.

use crate::{laws, lfo, measured};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

/// Maximum number of `(x, y)` knots in a data-driven model curve table.
pub const MAX_KNOTS: usize = 16;

/// Piecewise-linear (or log-linear) lookup table of `(x, y)` knots loaded from a model JSON file.
/// When `len < 2`, the table is empty and the engine uses its built-in laws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnotTable {
    pub len: u8,
    pub x: [f32; MAX_KNOTS],
    pub y: [f32; MAX_KNOTS],
}

impl Default for KnotTable {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl KnotTable {
    pub const EMPTY: Self = Self { len: 0, x: [0.0; MAX_KNOTS], y: [0.0; MAX_KNOTS] };

    /// Constructs a table from `(x, y)` pairs (assumed sorted in ascending `x`, up to [`MAX_KNOTS`]).
    pub fn from_pairs(pairs: &[(f32, f32)]) -> Self {
        let mut t = Self::EMPTY;
        let n = pairs.len().min(MAX_KNOTS);
        t.len = n as u8;
        for (i, &(px, py)) in pairs.iter().take(n).enumerate() {
            t.x[i] = px;
            t.y[i] = py;
        }
        t
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len < 2
    }

    /// Piecewise-linear evaluation, clamped to the endpoint values outside `[x[0], x[len-1]]`.
    #[inline]
    pub fn eval(&self, v: f32) -> f32 {
        let n = usize::from(self.len);
        if n == 0 {
            return 0.0;
        }
        if n == 1 || v <= self.x[0] {
            return self.y[0];
        }
        if v >= self.x[n - 1] {
            return self.y[n - 1];
        }
        let mut k = 1;
        while k < n - 1 && v > self.x[k] {
            k += 1;
        }
        let (x0, x1) = (self.x[k - 1], self.x[k]);
        let (y0, y1) = (self.y[k - 1], self.y[k]);
        let span = x1 - x0;
        if span <= 0.0 {
            return y1;
        }
        let u = ((v - x0) / span).clamp(0.0, 1.0);
        y0 + (y1 - y0) * u
    }

    /// Log-linear evaluation when both bracketing `y` values are positive, falling back to linear otherwise.
    #[inline]
    pub fn eval_log(&self, v: f32) -> f32 {
        let n = usize::from(self.len);
        if n == 0 {
            return 0.0;
        }
        if n == 1 || v <= self.x[0] {
            return self.y[0];
        }
        if v >= self.x[n - 1] {
            return self.y[n - 1];
        }
        let mut k = 1;
        while k < n - 1 && v > self.x[k] {
            k += 1;
        }
        let (x0, x1) = (self.x[k - 1], self.x[k]);
        let (y0, y1) = (self.y[k - 1], self.y[k]);
        let span = x1 - x0;
        if span <= 0.0 {
            return y1;
        }
        let u = ((v - x0) / span).clamp(0.0, 1.0);
        if y0 > 0.0 && y1 > 0.0 {
            y0 * (y1 / y0).powf(u)
        } else {
            y0 + (y1 - y0) * u
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    /// -24..24 dB
    pub output_gain_db: f32,
    /// The output's polarity.
    pub inverted: bool,
    /// Elements 2 and up with the filter thru: -24..0 dB
    pub thru_element_db: f32,
    /// -120..-40 dB
    pub amp_floor_db: f32,
    /// -120..-40 dB
    pub release_end_db: f32,
    /// 0.001..1 s
    pub single_retrigger_seconds_per_60db: f32,
    /// 0.1..10
    pub attack_scale: f32,
    /// 0.1..10
    pub decay_scale: f32,
    /// 0.1..10
    pub release_scale: f32,
    /// 1000..9000 Hz
    pub filter_top_hz: f32,
    /// -2400..2400 cents
    pub cutoff_offset_cents: f32,
    /// 0.25..4
    pub resonance_scale: f32,
    /// The element LFO's rate: 0.1..50 Hz
    pub element_lfo_hz: f32,
    /// 0..0.5 s
    pub part_lfo_lag_seconds: f32,
    /// 0.001..0.1 s
    pub glide_tick_seconds: f32,
    /// Optional data-driven filter cutoff table: raw cutoff index (0..1023) -> Hz.
    pub filter_cutoff_knots: KnotTable,
    /// Optional data-driven filter resonance table: raw resonance (0..127) -> SVF damping.
    pub filter_res_knots: KnotTable,
    /// Optional data-driven envelope time table: raw time index (0..127) -> seconds.
    pub env_time_knots: KnotTable,
    /// Optional data-driven velocity curve table: velocity (1..127) -> linear gain (0..2).
    pub vel_curve_knots: KnotTable,
    /// Optional data-driven pan law table: raw pan (0..127, 64 center) -> left gain (right mirrored).
    pub pan_law_knots: KnotTable,
    /// Optional data-driven LFO rate table: raw LFO speed (0..127) -> Hz.
    pub lfo_rate_knots: KnotTable,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            output_gain_db: 0.0,
            inverted: false,
            thru_element_db: measured::THRU_ELEMENT_DB as f32,
            amp_floor_db: laws::FLOOR_DB as f32,
            release_end_db: measured::RELEASE_END_DB as f32,
            single_retrigger_seconds_per_60db: measured::SINGLE_RETRIGGER_SECONDS_PER_60DB as f32,
            attack_scale: 1.0,
            decay_scale: 1.0,
            release_scale: 1.0,
            filter_top_hz: laws::TOP_HZ as f32,
            cutoff_offset_cents: 0.0,
            resonance_scale: 1.0,
            element_lfo_hz: laws::LFO_HZ as f32,
            part_lfo_lag_seconds: lfo::LAG as f32,
            glide_tick_seconds: measured::GLIDE_TICK as f32,
            filter_cutoff_knots: KnotTable::EMPTY,
            filter_res_knots: KnotTable::EMPTY,
            env_time_knots: KnotTable::EMPTY,
            vel_curve_knots: KnotTable::EMPTY,
            pan_law_knots: KnotTable::EMPTY,
            lfo_rate_knots: KnotTable::EMPTY,
        }
    }
}

impl Model {
    /// The cents from 440 Hz a filter type's first section stops at, at a resonance.
    pub(crate) fn top_cents(&self, filter_type: i32, resonance: i32) -> f32 {
        if filter_type == 3 && self.filter_top_hz == laws::TOP_HZ as f32 {
            // the damping the section gets: a scale above 1 lowers the stable top (one below 1 leaves it, as measured)
            laws::section_top_cents(filter_type, laws::filter_damping(resonance) * self.resonance_scale.max(1.0))
        } else {
            (1200.0 * (f64::from(self.filter_top_hz) / 440.0).log2()) as f32
        }
    }

    /// Filter cutoff in cents from 440 Hz, using `filter_cutoff_knots` when present.
    #[inline]
    pub fn cutoff_cents(&self, index: f32) -> f32 {
        if !self.filter_cutoff_knots.is_empty() {
            let hz = self.filter_cutoff_knots.eval_log(index).max(1.0);
            (1200.0 * (f64::from(hz) / 440.0).log2()) as f32
        } else {
            laws::cutoff_cents(index)
        }
    }

    /// Filter SVF damping from raw resonance (0..127), using `filter_res_knots` when present.
    #[inline]
    pub fn filter_damping(&self, resonance: i32) -> f32 {
        if !self.filter_res_knots.is_empty() {
            self.filter_res_knots.eval(resonance.clamp(0, 127) as f32).max(0.02) * self.resonance_scale
        } else {
            laws::filter_damping(resonance) * self.resonance_scale
        }
    }

    /// Optional envelope segment duration in seconds from `env_time_knots`.
    #[inline]
    pub fn env_time_seconds(&self, index: i32) -> Option<f32> {
        if !self.env_time_knots.is_empty() {
            Some(self.env_time_knots.eval_log(index.clamp(0, 127) as f32).max(0.0))
        } else {
            None
        }
    }

    /// Optional velocity gain multiplier from `vel_curve_knots`.
    #[inline]
    pub fn vel_gain(&self, velocity: i32) -> Option<f32> {
        if !self.vel_curve_knots.is_empty() {
            Some(self.vel_curve_knots.eval(velocity.clamp(1, 127) as f32).clamp(0.0, 2.0))
        } else {
            None
        }
    }

    /// Left and right pan gains from raw pan (0..127, 64 center), using `pan_law_knots` when present.
    #[inline]
    pub fn pan_gains(&self, pan_raw: i32) -> [f32; 2] {
        if !self.pan_law_knots.is_empty() {
            let p = pan_raw.clamp(0, 127) as f32;
            [self.pan_law_knots.eval(p).clamp(0.0, 2.0), self.pan_law_knots.eval(127.0 - p).clamp(0.0, 2.0)]
        } else {
            laws::balance_gains(pan_raw)
        }
    }

    /// LFO rate in Hz from raw speed (0..127), using `lfo_rate_knots` when present.
    #[inline]
    pub fn lfo_hz(&self, speed: i32) -> f32 {
        if !self.lfo_rate_knots.is_empty() {
            self.lfo_rate_knots.eval_log(speed.clamp(0, 127) as f32).max(0.0)
        } else {
            lfo::hz(speed)
        }
    }
}
