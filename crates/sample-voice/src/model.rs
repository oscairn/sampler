// SPDX-License-Identifier: AGPL-3.0-or-later
//! The engine's model configuration: plain data a caller fills from a model file. The defaults are the built-in laws.
//! Each note latches its sound's model at note-on, so sounding notes keep the model they started with.

use crate::{laws, lfo, measured};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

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
}
