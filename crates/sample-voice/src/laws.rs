// SPDX-License-Identifier: BSD-2-Clause

// This code is part of the sfizz library and is licensed under a BSD 2-clause
// license. You should have receive a LICENSE.md file along with the code.
// If not, contact the sfizz maintainers at https://github.com/sfztools/sfizz

//! The reference's element laws, carried over from the sample-engine fork (its src/sfizz/oscairn: ElementEnvelope,
//! ElementLevel, ElementPitch, ElementFilter, ElementLfo), where each is documented with its measurement and fit (the
//! fork's doc/oscairn-plan.md, K1-K65). The functions are the fork's with the types made plain; the per-sample machinery
//! that uses them is this engine's own.
#![allow(clippy::excessive_precision)]

use crate::tables;
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

fn index(i: i32) -> usize {
    i.clamp(0, 127) as usize
}

/// A sensitivity's top step: +63 counts as 64.
#[inline]
pub(crate) fn full(s: i32) -> i32 {
    if s >= 63 {
        64
    } else {
        s
    }
}

/// 10^(`db` / 20).
#[inline]
pub fn gain_of(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

// ---- envelope ----

/// Level 0 as a decay or release target: segments are straight lines in dB that end here.
pub const FLOOR_DB: f64 = -90.0;

/// Amplitude of a level index: (level / 127)^2 on a grid of 0.375 dB steps, rounded to the nearest step, as the
/// reference's levels measure (element and envelope levels 8-127).
pub fn level_gain(level: i32) -> f32 {
    let l = index(level);
    if l == 0 {
        return 0.0;
    }
    let steps = (40.0 * (127.0 / l as f64).log10() / 0.375).round();
    10f64.powf(-0.375 * steps / 20.0) as f32
}

/// Seconds a full-scale attack (silence to level 127) takes at an attack index.
pub fn attack_seconds(i: i32) -> f32 {
    tables::ATTACK_SECONDS[index(i)]
}

/// An attack's time between two levels, as a multiple of [`attack_seconds`].
pub fn attack_duration_factor(from: i32, to: i32) -> f32 {
    // Fitted to attacks at one index from levels 0-112 to 127 (eight renders) and 32 to 96; the factor depends only on
    // the ratio of the smaller level to the larger one, the same up and down.
    // shortcut: measured knots, linear in between; ratios between 0 and 1/16 are not measured.
    const Q: [f32; 9] = [0.0, 0.063, 0.126, 0.252, 0.333, 0.504, 0.756, 0.882, 1.0];
    const G: [f32; 9] = [1.0, 2.02, 2.60, 3.82, 4.28, 6.11, 8.31, 8.97, 9.3];
    let (from, to) = (index(from), index(to));
    let (lo, hi) = (from.min(to), from.max(to));
    if hi == 0 {
        return 0.0;
    }
    let r = lo as f32 / hi as f32;
    let mut i = 1;
    while i < 8 && r > Q[i] {
        i += 1;
    }
    let f = (r - Q[i - 1]) / (Q[i] - Q[i - 1]);
    let mut factor = G[i - 1] + f.clamp(0.0, 1.0) * (G[i] - G[i - 1]);
    if lo == 0 {
        // From (or to) level 0 the time grows a little as the other level falls: measured 1.29, 1.166, 1.08 and 1 times
        // at 32, 64, 96 and 127 (indices 80 and 96)
        const LEVELS: [f32; 4] = [32.0, 64.0, 96.0, 127.0];
        const SLOW: [f32; 4] = [1.29, 1.166, 1.08, 1.0];
        let h = hi as f32;
        let mut k = 1;
        while k < 3 && h > LEVELS[k] {
            k += 1;
        }
        let u = ((h - LEVELS[k - 1]) / (LEVELS[k] - LEVELS[k - 1])).clamp(0.0, 1.0);
        factor = if h < LEVELS[0] { SLOW[0] } else { SLOW[k - 1] + u * (SLOW[k] - SLOW[k - 1]) };
    }
    level_gain(hi as i32) * factor
}

/// Seconds a decay at an index takes per 60 dB (a full-scale segment, 0 dB to the floor, takes 1.5 times).
pub fn decay_seconds_per_60db(i: i32) -> f32 {
    tables::DECAY_SECONDS_PER_60DB[index(i)]
}

/// The slope, in dB a second, a decay plays for one of `slope` (its distance over the full-scale segment's time):
/// measured to come in steps, eight an octave, and never slower than 0.57, so a long decay over a few dB ends early.
/// `to_silence`: decay 2 to level 0, one step faster.
pub fn decay_slope(slope: f64, to_silence: bool) -> f64 {
    const UNIT: f64 = 1.01283; // the steps are 8 to 15 of it in the octave from 8.1 dB a second
    const SLOWEST: f64 = 0.5625;
    let step = |x: f64| x.log2().floor().exp2() / 8.0;
    let x = (slope / UNIT).max(SLOWEST);
    let x = (x / step(x)).round() * step(x);
    UNIT * if to_silence { x + step(x) } else { x }
}

/// Seconds the release at an index (32 and up) takes per 60 dB.
pub fn release_seconds_per_60db(i: i32) -> f32 {
    tables::RELEASE_SECONDS_PER_60DB[index(i)]
}

/// Below release index 32: seconds the release's straight line in amplitude takes from level 127 to silence; 0 above.
pub fn release_ramp_seconds(i: i32) -> f32 {
    tables::RELEASE_RAMP_SECONDS.get(index(i)).copied().unwrap_or(0.0)
}

/// How a note's key and velocity shift the time indices of an envelope.
pub struct TimeScaling {
    /// 0 attack, 1 attack and decay, 2 decay, 3 attack and release, 4 all
    pub segments: i32,
    pub velocity: i32,
    pub key_follow: i32,
    pub center: i32,
    pub release_adjust: i32,
}

/// Time-index shifts for a note, subtracted from each segment's index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeShifts {
    pub attack: i32,
    pub decay: i32,
    pub release: i32,
}

/// Fitted to renders: sensitivity x velocity / 128 index steps, and key-follow sensitivity per 64 steps a semitone from
/// the center, both truncated toward zero, with +63 counting as 64 (velocity 60 at +63 shifts by 30). The release gets
/// the key shift scaled by 2^((adjustment - 127) / 32): all of it at 127, a quarter at 64.
pub fn time_shifts(p: &TimeScaling, key: i32, velocity: i32) -> TimeShifts {
    let vel = full(p.velocity) * velocity / 128;
    let key_shift = (key - p.center) * full(p.key_follow) / 64;
    // truncated: adjustment 0 gave a shift of 1 where 24 * 2^(-127/32) = 1.53
    let release_key = (f64::from(key_shift) * (f64::from(p.release_adjust - 127) / 32.0).exp2()) as i32;
    let on = |segments: &[i32]| if segments.contains(&p.segments) { vel } else { 0 };
    TimeShifts {
        attack: key_shift + on(&[0, 1, 3, 4]),
        decay: key_shift + on(&[1, 2, 4]),
        release: release_key + on(&[3, 4]),
    }
}

// ---- level ----

const KNOTS: usize = 33;
/// Velocity curves 0, 1, 2 and 4 in dB at measured velocities (sensitivity +32, offset 0, where the scale is the
/// velocity's): velocity 1 and every fourth; linear in dB between them. Curve 3 is (scale / 2047)^2.
#[rustfmt::skip]
const KNOT_VELOCITY: [i32; KNOTS] = [
    1, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64, 68, 72, 76, 80, 84, 88, 92, 96, 100, 104, 108, 112,
    116, 120, 124, 127,
];
#[rustfmt::skip]
const CURVE_DB: [[f32; KNOTS]; 5] = [
    [
        -84.29, -71.49, -64.34, -59.83, -56.07, -53.06, -50.42, -47.79, -45.53, -43.27, -41.39,
        -39.51, -37.63, -35.37, -33.49, -31.61, -30.1, -28.22, -26.34, -24.46, -22.58, -21.07,
        -19.19, -17.31, -15.43, -13.17, -11.29, -9.41, -7.53, -5.64, -3.76, -1.88, 0.0,
    ],
    [
        -95.2, -92.94, -89.93, -86.92, -83.91, -80.9, -77.89, -74.88, -71.87, -68.86, -65.85,
        -62.84, -59.83, -56.82, -53.81, -50.8, -47.79, -44.78, -41.77, -38.76, -35.75, -32.74,
        -29.73, -26.72, -23.71, -20.32, -17.31, -14.3, -11.29, -8.28, -5.27, -2.26, 0.0,
    ],
    [
        -94.45, -90.69, -85.42, -80.9, -75.63, -71.12, -66.98, -62.46, -58.32, -54.19, -50.42,
        -46.66, -42.9, -39.51, -36.12, -32.74, -29.73, -26.72, -24.08, -21.45, -18.81, -16.56,
        -14.3, -12.04, -10.16, -8.28, -6.4, -5.27, -3.76, -2.26, -1.51, -0.38, 0.0,
    ],
    [0.0; 33], // curve 3 is a law
    [
        -95.2, -92.94, -89.93, -86.92, -83.54, -80.52, -77.51, -74.5, -71.12, -67.73, -64.72,
        -61.33, -57.57, -53.81, -49.67, -44.03, -30.1, -16.93, -13.55, -11.29, -9.78, -8.28,
        -7.15, -6.02, -5.27, -4.14, -3.39, -3.01, -2.26, -1.51, -1.13, -0.38, 0.0,
    ],
];

/// A note velocity, or a velocity offset, 1-127 on the 0-2047 scale the response works on: 16 a step up to 64, then
/// 1023 / 63 a step.
pub fn scale_2048(v: i32) -> i32 {
    let v = v.clamp(0, 127);
    if v <= 64 {
        16 * v
    } else {
        (1024.0 + f64::from(v - 64) * 1023.0 / 63.0).round() as i32
    }
}

/// The sensitivity's factor, in 2048ths: |s| / 31.75 up to 31, then 31.75 / (63.75 - |s|), and 127 at 64 (so that only
/// the end of the range sounds).
fn factor_2048(s: i32) -> i64 {
    let a = s.abs();
    if a >= 64 {
        return 127 * 2048;
    }
    let a = f64::from(a);
    (if a < 32.0 { 2048.0 * a / 31.75 } else { 2048.0 * 31.75 / (63.75 - a) }).round() as i64
}

fn curve_db_at(curve: usize, r: i32) -> f64 {
    let mut i = 1;
    while i < KNOTS - 1 && r > scale_2048(KNOT_VELOCITY[i]) {
        i += 1;
    }
    let (a, b) = (f64::from(scale_2048(KNOT_VELOCITY[i - 1])), f64::from(scale_2048(KNOT_VELOCITY[i])));
    let f = ((f64::from(r) - a) / (b - a)).clamp(0.0, 1.0);
    let c = &CURVE_DB[curve];
    f64::from(c[i - 1]) + f * f64::from(c[i] - c[i - 1])
}

/// An element's response to velocity.
#[derive(Clone, Copy, Debug)]
pub struct Velocity {
    pub sensitivity: i32,
    pub offset: i32,
    pub curve: i32,
}

impl Velocity {
    /// The response at a velocity on the 0-2047 scale, on that scale.
    pub fn scale(&self, velocity: i32) -> i32 {
        let s = full(self.sensitivity.max(-64));
        let offset = if self.offset > 0 { scale_2048(self.offset) } else { 0 };
        let moved = if s >= 0 { 2047 - (velocity + offset).min(2047) } else { (velocity - offset).clamp(0, 2047) };
        2047 - (i64::from(moved) * factor_2048(s) / 2048).min(2047) as i32
    }

    /// The gain at a velocity on the 0-2047 scale.
    pub fn gain(&self, velocity: i32) -> f32 {
        let r = self.scale(velocity.clamp(0, 2047));
        if r <= 0 {
            return 0.0;
        }
        let steps = if matches!(self.curve, 0 | 1 | 2 | 4) {
            (-curve_db_at(self.curve as usize, r) / 0.375).round()
        } else {
            (40.0 * (2047.0 / f64::from(r)).log10() / 0.375).round()
        };
        if steps >= 255.0 {
            return 0.0;
        }
        10f64.powf(-0.375 * steps.max(0.0) / 20.0) as f32
    }
}

/// An element's level over the keyboard.
pub struct LevelScaling {
    pub keys: [i32; 4],
    pub offsets: [i32; 4],
    pub key_follow: i32,
    pub level: i32,
}

pub fn level_scaling_gain(s: &LevelScaling, key: i32) -> f32 {
    let mut offset = f64::from(s.offsets[0]);
    if key >= s.keys[3] {
        offset = f64::from(s.offsets[3]);
    } else {
        for i in 0..3 {
            if key >= s.keys[i] && key < s.keys[i + 1] {
                let f = f64::from(key - s.keys[i]) / f64::from(s.keys[i + 1] - s.keys[i]);
                offset = f64::from(s.offsets[i]) + f * f64::from(s.offsets[i + 1] - s.offsets[i]);
            }
        }
    }
    offset = offset.round() + f64::from(full(s.key_follow) * (key - 60)) / 32.0;
    if s.level <= 0 {
        return 1.0;
    }
    let grid_db = |level: f64| -0.375 * (40.0 * (127.0 / level).log10() / 0.375).round();
    let level = f64::from(s.level);
    let scaled = (level * (128.0 + offset) / 128.0).min(127.0);
    if scaled <= 0.0 {
        return 0.0;
    }
    gain_of(grid_db(scaled) - grid_db(level)) as f32
}

/// The gains (left, right) at a pan of 0-127, 64 the centre.
pub fn balance_gains(pan: i32) -> [f32; 2] {
    let p = pan.clamp(1, 127);
    // The far side: sin^2 of the distance from the edge over 64, on the 0.375 dB grid
    let far = |distance: i32| {
        let s = f64::from(core::f32::consts::FRAC_PI_2 * distance as f32 / 64.0).sin();
        if s <= 0.0 {
            return 0.0;
        }
        let steps = (-40.0 * s.log10() / 0.375).round();
        10f64.powf(-0.375 * steps / 20.0) as f32
    };
    match p {
        ..64 => [1.0, far(p - 1)],
        64 => [1.0, 1.0],
        _ => [far(127 - p), 1.0],
    }
}

// ---- pitch and filter envelopes ----

/// Cents of a raw level 0-255 at a depth.
pub fn pitch_level_cents(level: i32, depth: i32) -> f32 {
    let steps = if level >= 255 { 128 } else { level.max(0) - 128 };
    steps as f32 * 37.5 * full(depth.max(-64)) as f32 / 64.0
}

pub fn pitch_hold_seconds(i: i32) -> f32 {
    // Measured at 16, 32, 64 and 80; interpolated in log time, extended beyond 80 at the 64-80 slope.
    const AT: [f32; 4] = [16.0, 32.0, 64.0, 80.0];
    const SECONDS: [f32; 4] = [0.027, 0.075, 0.421, 0.978];
    if i <= 0 {
        return 0.0;
    }
    let x = i as f32;
    if i <= 16 {
        return SECONDS[0] * x / 16.0;
    }
    let mut k = 1;
    while k < 3 && x > AT[k] {
        k += 1;
    }
    let f = (x - AT[k - 1]) / (AT[k] - AT[k - 1]);
    (SECONDS[k - 1].ln() + f * (SECONDS[k].ln() - SECONDS[k - 1].ln())).exp()
}

pub fn filter_depth_velocity_factor(sensitivity: i32, curve: i32, velocity: i32) -> f32 {
    // Measured at sensitivity +63: the depth at velocity v on each curve, as a share of the depth without sensitivity;
    // other sensitivities scale the distance from 1 by sensitivity / 64 (+63 counts as 64), negative ones mirror the
    // velocity (128 - v).
    const V9: [f32; 9] = [1.0, 16.0, 32.0, 48.0, 64.0, 80.0, 96.0, 112.0, 127.0];
    const V6: [f32; 6] = [1.0, 16.0, 48.0, 80.0, 112.0, 127.0];
    const CURVES: [(&[f32], &[f32]); 5] = [
        (&V6, &[0.0, 0.247, 0.511, 0.576, 0.898, 1.125]),
        (&V6, &[0.0, 0.012, 0.152, 0.435, 0.883, 1.125]),
        (&V9, &[0.0, 0.123, 0.281, 0.418, 0.538, 0.715, 0.854, 0.985, 1.125]),
        (&V6, &[0.0, 0.263, 0.687, 0.973, 1.094, 1.125]),
        (&V6, &[0.0, 0.018, 0.330, 0.816, 1.077, 1.125]),
    ];
    if sensitivity == 0 {
        return 1.0;
    }
    let s = full(sensitivity.max(-64));
    let v = (if s > 0 { velocity } else { 128 - velocity }).clamp(1, 127) as f32;
    let (x, y) = CURVES[curve.clamp(0, 4) as usize];
    let k = (1..x.len()).find(|&k| v <= x[k]).unwrap_or(x.len() - 1);
    let g = y[k - 1] + (y[k] - y[k - 1]) * (v - x[k - 1]) / (x[k] - x[k - 1]);
    1.0 + s.abs() as f32 / 64.0 * (g - 1.0)
}

// ---- filter ----

pub const REFERENCE_RATE: f64 = 44100.0;
/// The highest cutoff the reference's sections reach.
pub const TOP_HZ: f64 = 7290.0;

/// Cutoff in cents from 440 Hz, linear in cents between knots (index, cents). From 264 up: the fork's knots, measured
/// every 8 indices (white noise, resonance 0; K20). From 0 to 256: this engine's measurement (docs/acceptance.md (d)):
/// a saw's harmonics at note 36 through the two sections, resonance 0, the cutoff fitted every 16 indices (harmonics
/// within 0.26 dB rms).
#[rustfmt::skip]
const CUTOFF_KNOTS: [(i32, f32); 99] = [
    (0, -5932.0), (16, -5612.0), (32, -5382.0), (48, -5200.0), (64, -5058.0), (80, -4934.0), (96, -4814.0), (112, -4539.0),
    (128, -4281.0), (144, -4082.0), (160, -3921.0), (176, -3784.0), (192, -3658.0), (208, -3465.0), (224, -3173.0), (240, -2955.0),
    (256, -2773.0), (264, -2703.0), (272, -2647.0), (280, -2529.0), (288, -2502.0), (296, -2442.0), (304, -2390.0), (312, -2215.0),
    (320, -2065.0), (328, -1978.0), (336, -1809.0), (344, -1724.0), (352, -1627.0), (360, -1549.0), (368, -1508.0), (376, -1391.0),
    (384, -1356.0), (392, -1325.0), (400, -1247.0), (408, -1199.0), (416, -1029.0), (424, -839.0), (432, -753.0), (440, -638.0),
    (448, -519.0), (456, -446.0), (464, -337.0), (472, -282.0), (480, -225.0), (488, -162.0), (496, -81.0), (504, -57.0),
    (512, 23.0), (520, 214.0), (528, 347.0), (536, 482.0), (544, 598.0), (552, 696.0), (560, 774.0), (568, 846.0),
    (576, 925.0), (584, 984.0), (592, 1057.0), (600, 1116.0), (608, 1171.0), (616, 1252.0), (624, 1437.0), (632, 1570.0),
    (640, 1701.0), (648, 1812.0), (656, 1895.0), (664, 1989.0), (672, 2059.0), (680, 2147.0), (688, 2209.0), (696, 2263.0),
    (704, 2316.0), (712, 2370.0), (720, 2502.0), (728, 2663.0), (736, 2802.0), (744, 2918.0), (752, 3026.0), (760, 3122.0),
    (768, 3214.0), (776, 3291.0), (784, 3363.0), (792, 3429.0), (800, 3490.0), (808, 3544.0), (816, 3598.0), (824, 3745.0),
    (832, 3906.0), (840, 4047.0), (848, 4168.0), (856, 4279.0), (864, 4375.0), (872, 4467.0), (880, 4545.0), (888, 4621.0),
    (896, 4688.0), (904, 4753.0), (912, 4812.0),
];

pub const DAMPING_KNOTS: usize = 13;
/// The damping limit as a function of cents from 440 Hz: 2 below the first knot, then linear in cents between knots, 1
/// from the last on.
#[rustfmt::skip]
pub const DAMPING_KNOT_CENTS: [f32; DAMPING_KNOTS] = [
    3598.0, 3745.0, 3906.0, 4047.0, 4168.0, 4279.0, 4375.0, 4467.0, 4545.0, 4621.0, 4688.0, 4753.0, 4812.0,
];
/// 2 - 0.0104 (index - 816) at indices 816, 824, ..., 912
#[rustfmt::skip]
pub const DAMPING_KNOT_LIMIT: [f32; DAMPING_KNOTS] = [
    2.0, 1.9168, 1.8336, 1.7504, 1.6672, 1.584, 1.5008, 1.4176, 1.3344, 1.2512, 1.168, 1.0848, 1.0016,
];

/// Cents from 440 Hz of a cutoff index 0-1023.
pub fn cutoff_cents(i: f32) -> f32 {
    let i = i.clamp(0.0, 1023.0);
    let last = CUTOFF_KNOTS.len() - 1;
    if i <= CUTOFF_KNOTS[0].0 as f32 {
        return CUTOFF_KNOTS[0].1;
    }
    if i >= CUTOFF_KNOTS[last].0 as f32 {
        return 1200.0 * (TOP_HZ as f32 / 440.0).log2();
    }
    let hi = CUTOFF_KNOTS.partition_point(|k| k.0 as f32 <= i);
    let ((i0, c0), (i1, c1)) = (CUTOFF_KNOTS[hi - 1], CUTOFF_KNOTS[hi]);
    c0 + (i - i0 as f32) / (i1 - i0) as f32 * (c1 - c0)
}

/// Damping limit at resonance 0, measured: 2 up to index 816, then falling by 0.0104 an index to 1 (about index 912);
/// expressed through the knots so that cutoff shifts in cents move along it the same way.
pub fn damping_limit(hz: f64) -> f32 {
    let cents = 1200.0 * (hz / 440.0).log2() as f32;
    let knots = &CUTOFF_KNOTS[CUTOFF_KNOTS.partition_point(|k| k.0 < 816)..];
    if cents <= knots[0].1 {
        return 2.0;
    }
    let i = knots.windows(2).find(|w| cents <= w[1].1).map_or(knots[knots.len() - 1].0 as f32, |w| {
        w[0].0 as f32 + (w[1].0 - w[0].0) as f32 * (cents - w[0].1) / (w[1].1 - w[0].1)
    });
    (2.0 - 0.0104 * (i - 816.0)).max(1.0)
}

pub fn filter_cutoff_hz(i: i32, cents: f32) -> f32 {
    440.0 * ((cutoff_cents(i as f32) + cents) / 1200.0).exp2()
}

/// Measured: the cutoff index moves by 0.115 x sensitivity x (velocity - 115), +63 counting as 64, negative
/// sensitivities mirroring the velocity (128 - v).
pub fn cutoff_velocity_cents(cutoff: i32, sensitivity: i32, velocity: i32) -> f32 {
    if sensitivity == 0 {
        return 0.0;
    }
    let s = full(sensitivity.max(-64));
    let v = (if s > 0 { velocity } else { 128 - velocity }) as f32;
    let shift = 0.115 * s.abs() as f32 * (v - 115.0);
    cutoff_cents(cutoff as f32 + shift) - cutoff_cents(cutoff as f32)
}

pub fn filter_damping(resonance: i32) -> f32 {
    2.0 * (-(resonance.clamp(0, 127) as f32) / 16.0).exp2()
}

/// Type 3's section above the cutoff, in cutoff indices, and its cents an index past the table's top (measured).
const TYPE_THREE_STEPS: f32 = 340.0;
const TYPE_THREE_SLOPE: f32 = 9.0;

/// Cents the first section of a filter type sits above the cutoff at a cutoff index and resonance (width): type 3 its
/// section (above [`TOP_HZ`] the design holds it there and damps it, measured), type 10 its low-pass section (the
/// high-pass as far below); 0 for the other types.
pub fn filter_offset_cents(kind: i32, i: f32, resonance: i32) -> f32 {
    match kind {
        // measured (the fork's K23): each section 38.2 cents a width step above 7.5 from the cutoff
        10 => 38.2 * (resonance as f32 - 7.5).max(0.0),
        // the section 340 cutoff indices above the cutoff; past the table's top it goes on rising at the table's last
        // slope (kept as cents above TOP_HZ, where the design damps it)
        3 => {
            let j = i.clamp(0.0, 1023.0) + TYPE_THREE_STEPS;
            let top = (1200.0 * (TOP_HZ / 440.0).log2()) as f32;
            let at = if j < 912.0 { cutoff_cents(j) } else { top + TYPE_THREE_SLOPE * (j - 912.0) };
            at - cutoff_cents(i)
        }
        _ => 0.0,
    }
}

/// Type 3's section past [`TOP_HZ`] rises only while its damping (the resonance's, at most 1) stays within 0.9 of the
/// section's stability bound (f^2 + 2 f d < 4): the cents from 440 Hz it stops at (measured: docs/acceptance.md (t));
/// the other types' sections stop at `TOP_HZ`.
pub fn section_top_cents(kind: i32, damping: f32) -> f32 {
    if kind != 3 {
        return (1200.0 * (TOP_HZ / 440.0).log2()) as f32;
    }
    let d = f64::from(damping.min(1.0)) / 0.9;
    let f = (d * d + 4.0).sqrt() - d; // f^2 + 2 f d = 4
    let hz = (REFERENCE_RATE / core::f64::consts::PI * (f / 2.0).asin()).min(22000.0);
    (1200.0 * (hz.max(TOP_HZ) / 440.0).log2()) as f32
}

/// Passband level measured at these values (dB), linear in dB between them; about 0.375 dB a step below 64; 0 is silent.
pub fn filter_gain(gain: i32) -> f32 {
    const AT: [f32; 5] = [64.0, 128.0, 192.0, 230.0, 255.0];
    const DB: [f32; 5] = [-68.34, -44.38, -20.18, -5.45, 3.25];
    let g = gain.clamp(0, 255) as f32;
    if g == 0.0 {
        return 0.0;
    }
    let mut level = DB[0] - 0.375 * (AT[0] - g);
    for k in 0..4 {
        if g >= AT[k] && g <= AT[k + 1] {
            level = DB[k] + (DB[k + 1] - DB[k]) * (g - AT[k]) / (AT[k + 1] - AT[k]);
        }
    }
    10f32.powf(level / 20.0)
}

// ---- element LFO, reference mode ----
pub const LFO_HZ: f64 = 4.848;

// ---- element selection ----

/// An element's key-on delay in seconds at a time length 0-127: the onset of a delayed sine element after an undelayed
/// one, linear between the knots; hold-outs at 10, 36, 60, 100, 108 within 0.2, 0.4, 9.8, 1.2 and 5.9 ms (K52).
pub fn key_on_delay_seconds(time_length: i32) -> f64 {
    #[rustfmt::skip]
    const AT: [(i32, f64); 29] = [
        (0, 0.0), (1, 0.0096), (2, 0.0199), (3, 0.0301), (4, 0.0488), (5, 0.0589), (6, 0.0792), (7, 0.1010),
        (8, 0.1304), (12, 0.2388), (16, 0.3651), (20, 0.5089), (24, 0.6670), (28, 0.8382), (32, 1.0226), (40, 1.4259),
        (48, 1.8773), (56, 2.3709), (64, 2.8961), (72, 3.4594), (80, 4.0444), (88, 4.6681), (96, 5.3127),
        (104, 5.9875), (112, 6.7014), (116, 7.0541), (120, 7.4254), (124, 7.7998), (127, 8.0847),
    ];
    let i = time_length.clamp(0, 127);
    let k = AT.partition_point(|a| a.0 < i).max(1);
    let ((i0, s0), (i1, s1)) = (AT[k - 1], AT[k]);
    s0 + f64::from(i - i0) / f64::from(i1 - i0) * (s1 - s0)
}
