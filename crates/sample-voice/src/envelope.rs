// SPDX-License-Identifier: AGPL-3.0-or-later AND BSD-2-Clause
//
// The segment shapes are derived from the sample-engine fork of sfizz (its element and pitch envelopes, re-implemented
// here sample for sample) and are also under its licence:
//   This code is part of the sfizz library and is licensed under a BSD 2-clause
//   license. You should have receive a LICENSE.md file along with the code.
//   If not, contact the sfizz maintainers at https://github.com/sfztools/sfizz

//! The envelopes' control side, in double precision: advanced to each control step's frame, segment by segment.

use crate::laws;
use crate::measured::filter_release_factor;
use crate::model::Model;
use crate::SUB;
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

fn to_db(gain: f64, floor: f64) -> f64 {
    if gain > 0.0 {
        (20.0 * gain.log10()).max(floor)
    } else {
        floor
    }
}
fn from_db(db: f64) -> f64 {
    laws::gain_of(db)
}

/// The whole samples of `total` a segment with `left` to go uses: at least one, at most `total`.
fn used(left: f64, total: i64) -> i64 {
    (left.ceil() as i64).max(1).min(total)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    Attack,
    Decay1,
    Decay2,
    Sustain,
    Release,
    /// A straight fade out (a choke or a shed).
    Fade,
    #[default]
    Done,
}

/// The per-sample chain that carries the amplitude between control steps: g = min(max(g m + a, lo), hi).
pub(crate) struct Chain {
    pub g: f32,
    pub m: f32,
    pub a: f32,
    pub lo: f32,
    pub hi: f32,
}

const UNBOUND: f32 = 1e30;

/// The amplitude envelope: a straight line in amplitude for attacks and short releases, in dB for the others.
#[derive(Clone, Debug)]
#[repr(C)]
pub(crate) struct AmpEnvelope {
    // what a control step reads comes first, in one cache line
    /// The engine clock of the last sample `gain` includes.
    last: i64,
    /// Where the per-sample chain stands after sample `last`.
    pub gain: f64,
    pub db: f64,
    /// Per sample: amplitude (ramp) or dB.
    step: f64,
    /// dB segments: the gain factor per sample and per control step.
    ratio: [f64; 2],
    /// Amplitude (ramp) or dB.
    target: f64,
    pub stage: Stage,
    /// A straight line in amplitude; else in dB.
    ramp: bool,
    /// A release entered again (a new index while releasing) keeps the index's rate from where it stands.
    pub again: bool,
    /// A release at this many seconds per 60 dB instead of its index's.
    pub fixed_release: Option<f64>,
    /// Attack, decay 1 and decay 2 times, and the release's: shifted indices.
    pub times: [i32; 3],
    pub release_time: i32,
    /// Initial, attack, decay 1 and decay 2 levels.
    pub levels: [i32; 4],
}

impl AmpEnvelope {
    /// Starts its attack at the engine clock.
    pub fn new(times: [i32; 3], release_time: i32, levels: [i32; 4], clock: i64, rate: f64, model: &Model) -> Self {
        let gain = f64::from(laws::level_gain(levels[0]));
        let mut e = Self {
            stage: Stage::Attack,
            ramp: false,
            gain,
            db: to_db(gain, f64::from(model.amp_floor_db)),
            step: 0.0,
            ratio: [1.0; 2],
            target: 0.0,
            fixed_release: None,
            again: false,
            last: clock - 1,
            times,
            release_time,
            levels,
        };
        e.enter(Stage::Attack, rate, model);
        e
    }

    pub fn enter(&mut self, stage: Stage, rate: f64, model: &Model) {
        self.stage = stage;
        self.ramp = false;
        match stage {
            Stage::Attack => {
                self.ramp = true;
                self.target = f64::from(laws::level_gain(self.levels[1]));
                let base_sec =
                    model.env_time_seconds(self.times[0]).unwrap_or_else(|| laws::attack_seconds(self.times[0]));
                let seconds = f64::from(base_sec)
                    * f64::from(laws::attack_duration_factor(self.levels[0], self.levels[1]))
                    * f64::from(model.attack_scale);
                let distance = self.target - self.gain;
                self.step = if seconds > 0.0 { distance / (seconds * rate) } else { distance };
                if self.step == 0.0 {
                    self.step = 1e-12; // equal levels: the attack ends at once
                }
            }
            Stage::Release if self.fixed_release.is_none() && self.release_time < 32 => {
                self.ramp = true;
                self.target = 0.0;
                let seconds = f64::from(laws::release_ramp_seconds(self.release_time)) * f64::from(model.release_scale);
                let samples = seconds * rate;
                self.step = if samples >= 1.0 { -1.0 / samples } else { -self.gain };
                if self.step == 0.0 {
                    self.step = -1e-12;
                }
            }
            Stage::Decay1 => self.decay(self.times[1], self.levels[2], rate, model),
            Stage::Decay2 => self.decay(self.times[2], self.levels[3], rate, model),
            Stage::Release => {
                // a release reads its level down to its own end, below the decays' floor: one entered again from under
                // the floor must not climb back to it, or re-entries every few blocks would hold the voice for ever
                let end = f64::from(model.release_end_db);
                let per_60db = self.fixed_release.unwrap_or_else(|| {
                    let base_sec = model
                        .env_time_seconds(self.release_time)
                        .unwrap_or_else(|| laws::release_seconds_per_60db(self.release_time));
                    f64::from(base_sec) * f64::from(model.release_scale)
                });
                self.db = to_db(self.gain, end);
                self.target = end;
                // a segment takes the full-scale segment's time; a release entered again keeps the index's rate from
                // where it stands (measured: a half damper element's release when the pedal moves,
                // docs/acceptance.md (g))
                let span = if self.again { (self.db - end).max(1e-9) } else { -end };
                self.line(per_60db * (span / 60.0) * rate);
            }
            Stage::Sustain => {
                if self.gain <= 0.0 {
                    self.stage = Stage::Done; // held at level 0: nothing more can sound
                }
            }
            Stage::Fade => self.ramp = true,
            Stage::Done => self.gain = 0.0,
        }
    }

    fn decay(&mut self, time: i32, level: i32, rate: f64, model: &Model) {
        let floor = f64::from(model.amp_floor_db);
        self.target = to_db(f64::from(laws::level_gain(level)), floor);
        self.db = to_db(self.gain, floor);
        let distance = (self.target - self.db).abs();
        let base_sec = model.env_time_seconds(time).unwrap_or_else(|| laws::decay_seconds_per_60db(time));
        if base_sec <= 0.0 || distance == 0.0 {
            self.line(1.0);
            return;
        }
        let full_scale = f64::from(base_sec) * (-floor / 60.0);
        let slope = laws::decay_slope(distance / full_scale, self.stage == Stage::Decay2 && level == 0);
        self.line(distance / slope * f64::from(model.decay_scale) * rate);
    }

    /// A straight line in dB to the target.
    fn line(&mut self, samples: f64) {
        if self.gain <= 0.0 && self.target > self.db {
            self.gain = from_db(self.db); // from level 0 a rise starts at the floor
        }
        self.step = (self.target - self.db) / samples.max(1.0);
        self.ratio = [from_db(self.step), from_db(self.step * SUB as f64)];
    }

    /// Fades out in a straight line over `frames`, from no less than `least`.
    pub fn fade(&mut self, frames: u32, least: f64) {
        self.stage = Stage::Fade;
        self.ramp = true;
        self.target = 0.0;
        self.step = -self.gain.max(least) / f64::from(frames.max(1));
        if self.step == 0.0 {
            self.step = -1e-12;
        }
    }

    /// Holds a new level in the sustain.
    pub fn hold(&mut self, level: i32, model: &Model) {
        self.gain = f64::from(laws::level_gain(level));
        self.db = to_db(self.gain, f64::from(model.amp_floor_db));
        self.target = self.gain;
    }

    /// Brings the envelope to include sample `to` (the engine clock), segment ends included.
    pub fn advance(&mut self, to: i64, rate: f64, model: &Model) {
        let mut steps = to - self.last;
        if steps <= 0 {
            return;
        }
        self.last = to;
        while steps > 0 {
            if matches!(self.stage, Stage::Sustain | Stage::Done) {
                return;
            }
            let at = if self.ramp { self.gain } else { self.db };
            // > 0 while short of the target; a segment at its target already ends after one sample
            let left = if self.step != 0.0 { (self.target - at) / self.step } else { 0.0 };
            if (steps as f64) < left {
                let by = self.step * steps as f64;
                if self.ramp {
                    self.gain += by;
                } else {
                    self.db += by;
                    self.gain *= if steps == SUB as i64 { self.ratio[1] } else { self.ratio[0].powf(steps as f64) };
                }
                return;
            }
            steps -= used(left, steps);
            if self.ramp {
                self.gain = self.target;
            } else {
                self.db = self.target;
                self.gain = if self.db <= f64::from(model.amp_floor_db) { 0.0 } else { from_db(self.db) };
            }
            let next = match self.stage {
                Stage::Attack => Stage::Decay1,
                Stage::Decay1 => Stage::Decay2,
                Stage::Decay2 => Stage::Sustain,
                _ => Stage::Done,
            };
            self.enter(next, rate, model);
        }
    }

    pub fn chain(&self) -> Chain {
        let mut c = Chain { g: self.gain as f32, m: 1.0, a: 0.0, lo: -UNBOUND, hi: UNBOUND };
        match self.stage {
            Stage::Attack if self.step >= 0.0 => (c.a, c.hi) = (self.step as f32, self.target as f32),
            Stage::Attack => (c.a, c.lo) = (self.step as f32, self.target as f32),
            Stage::Fade => (c.a, c.lo) = (self.step as f32, 0.0),
            Stage::Release if self.ramp => (c.a, c.lo) = (self.step as f32, 0.0),
            Stage::Decay1 | Stage::Decay2 | Stage::Release => {
                c.m = self.ratio[0] as f32;
                let target = from_db(self.target) as f32;
                (c.lo, c.hi) = if self.step >= 0.0 { (0.0, target) } else { (target, UNBOUND) };
            }
            Stage::Sustain => {}
            Stage::Done => c.g = 0.0,
        }
        c
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CentsStage {
    Hold,
    Attack,
    Decay1,
    Decay2,
    Sustain,
    Release,
    #[default]
    Done,
}

/// The pitch and filter envelopes: straight lines in cents taking their segment's time. Read once a control step, at the
/// step's first sample.
#[derive(Clone, Debug, Default)]
#[repr(C)]
pub(crate) struct CentsEnvelope {
    // what a control step reads comes first
    /// The engine clock of the last sample `cents` includes.
    last: i64,
    /// Samples left in the segment.
    left: i64,
    pub cents: f64,
    step: f64,
    target: f64,
    pub stage: CentsStage,
    /// The filter envelope's release law differs.
    filter: bool,
    /// Hold, attack, decay 1, decay 2, release: indices (0..127), shifted.
    pub times: [i16; 5],
    /// Their target cents.
    levels: [f32; 5],
}

impl CentsEnvelope {
    pub fn new(times: [i32; 5], levels: [f32; 5], filter: bool, clock: i64, rate: f64) -> Self {
        let cents = f64::from(levels[0]); // the hold level (the hold segment's target is the same level)
        let mut e = Self { cents, last: clock - 1, times: times.map(|t| t as i16), levels, filter, ..Self::default() };
        e.enter(if times[0] > 0 { CentsStage::Hold } else { CentsStage::Attack }, rate);
        e
    }

    pub fn moving(&self) -> bool {
        !matches!(self.stage, CentsStage::Sustain | CentsStage::Done)
    }

    fn enter(&mut self, stage: CentsStage, rate: f64) {
        self.stage = stage;
        let at = match stage {
            CentsStage::Hold => 0,
            CentsStage::Attack => 1,
            CentsStage::Decay1 => 2,
            CentsStage::Decay2 => 3,
            CentsStage::Release => 4,
            CentsStage::Sustain | CentsStage::Done => {
                self.step = 0.0;
                self.left = 0;
                return;
            }
        };
        let time = i32::from(self.times[at]);
        let mut seconds = match stage {
            CentsStage::Hold => f64::from(laws::pitch_hold_seconds(time)),
            _ => 1.5 * f64::from(laws::decay_seconds_per_60db(time)),
        };
        if stage == CentsStage::Release && self.filter {
            seconds *= f64::from(filter_release_factor(time));
        }
        self.left = ((seconds * rate).round() as i64).max(1);
        self.target = f64::from(self.levels[at]);
        self.step = (self.target - self.cents) / self.left as f64;
    }

    /// Brings the envelope to include sample `to`; returns the cents there.
    pub fn advance(&mut self, to: i64, rate: f64) -> f32 {
        let mut steps = to - self.last;
        if steps > 0 {
            self.last = to;
            while steps > 0 && self.moving() {
                if steps < self.left {
                    self.cents += self.step * steps as f64;
                    self.left -= steps;
                    break;
                }
                steps -= self.left;
                self.cents = self.target; // a segment's last sample is its target
                let next = match self.stage {
                    CentsStage::Hold => CentsStage::Attack,
                    CentsStage::Attack => CentsStage::Decay1,
                    CentsStage::Decay1 => CentsStage::Decay2,
                    CentsStage::Decay2 => CentsStage::Sustain,
                    _ => CentsStage::Done,
                };
                self.enter(next, rate);
            }
        }
        self.cents as f32
    }

    /// Enters its release after sample `at`, once.
    pub fn release(&mut self, at: i64, rate: f64) {
        self.advance(at, rate);
        if !matches!(self.stage, CentsStage::Release | CentsStage::Done) {
            self.enter(CentsStage::Release, rate);
        }
    }
}
