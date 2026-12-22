// SPDX-License-Identifier: AGPL-3.0-or-later
//! The low-frequency oscillators' laws, measured on the reference (docs/acceptance.md): the element LFO in the
//! reference's mode, one a voice, and the part LFO, one oscillator for the sound ((p)).

#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

// ---- the element LFO's depth ----
// Measured on sines (round 5, batch B): a box from knob 1 on the element LFO's pitch or amplitude depth at ratios 8, 16,
// 32, 63 and stored values 16-1023; the depth is one function of o = c x ratio / 8 whatever the ratio and the source;
// peak to peak by zero crossings (pitch) and the demodulated envelope (amplitude). Between the knots log-linear (pitch),
// linear (amplitude). The reference's depths come in steps (0.92 cent, about 0.3 dB at small depths); the knots keep its
// values.

fn between(knots: &[(f32, f32)], x: f32, log: bool) -> f32 {
    if x <= knots[0].0 {
        return knots[0].1;
    }
    let Some(k) = knots.iter().position(|p| x <= p.0) else { return knots[knots.len() - 1].1 };
    let ((x0, y0), (x1, y1)) = (knots[k - 1], knots[k]);
    let u = (x - x0) / (x1 - x0);
    if log && y0 > 0.0 {
        y0 * (y1 / y0).powf(u)
    } else {
        y0 + (y1 - y0) * u
    }
}

/// The pitch depth, peak to peak in cents, from the box output driving it (nothing up to 32).
pub fn element_pitch_cents(o: f32) -> f32 {
    #[rustfmt::skip]
    const AT: [(f32, f32); 15] = [
        (32., 0.), (64., 4.61), (128., 4.61), (256., 5.53), (512., 6.45), (1008., 8.30), (1024., 9.22), (1536., 12.91),
        (2016., 17.52), (2048., 18.44), (3072., 35.97), (4092., 71.95), (6048., 263.86), (8056., 1047.3),
        (8192., 1146.), // one more step of the last doubling (inferred)
    ];
    between(&AT, o, true)
}

/// The amplitude depth, peak to peak in dB, from the box output driving it (nothing up to 0).
pub fn element_amp_db(o: f32) -> f32 {
    #[rustfmt::skip]
    const AT: [(f32, f32); 12] = [
        (0., 0.), (256., 0.8), (512., 1.5), (768., 2.2), (1024., 2.56), (1536., 4.04), (2048., 5.14), (3072., 8.45),
        (4092., 12.13), (6048., 23.17), (8056., 82.46), (8192., 83.),
    ];
    between(&AT, o, false)
}

/// The element LFO's rate at a base rate and raw speed steps (a box on destination 63, the part LFO's on 69): measured
/// at +31, +63 and +64 steps and at -64, where it stands still.
pub fn element_hz(base: f32, steps: f32) -> f32 {
    const AT: [(f32, f32); 5] = [(-60., 0.), (0., 1.), (31., 1.774), (63., 5.281), (128., 20.)];
    if steps <= -60.0 || base <= 0.0 {
        0.0
    } else if steps == 0.0 {
        base
    } else {
        base * between(&AT, steps, false)
    }
}

// ---- the part LFO ----

/// The part LFO's destinations the core moves; a slot's depth moves each by [`Dest::depth`] x the wave, in raw steps
/// added before the parameter's limits (cents for the pitch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    Level,
    Pitch,
    Cutoff,
    Resonance,
    Pan,
    ElementSpeed,
}

pub const DESTS: usize = 6;

impl Dest {
    /// By the reference's LFO destination number, 64-69; None: not built.
    pub fn of(reference: i32) -> Option<Self> {
        Some(match reference {
            64 => Self::Level,
            65 => Self::Pitch,
            66 => Self::Cutoff,
            67 => Self::Resonance,
            68 => Self::Pan,
            69 => Self::ElementSpeed,
            _ => return None,
        })
    }

    pub fn depth(self, depth: i32) -> f32 {
        let depth = depth.clamp(0, 127);
        let d = depth as f32;
        match self {
            // cents of the wave's full swing (a bipolar wave +-, a unipolar one 0..): whole cents measured every 4 steps
            // on a square's plateaus (round 6, batch K: 33 depths, each plateau within 0.1 cent of whole), linear between
            Self::Pitch => {
                #[rustfmt::skip]
                const KNOT: [i16; 32] = [
                    0, 6, 7, 9, 10, 13, 16, 19, 23, 29, 35, 42, 51, 62, 76, 92, 112, 136, 166, 201, 244, 297, 360, 438,
                    531, 646, 785, 953, 1158, 1406, 1708, 2074,
                ];
                let k = depth as usize / 4;
                if k == 31 {
                    return 2074.0 + (2400.0 - 2074.0) * (depth - 124) as f32 / 3.0;
                }
                f32::from(KNOT[k]) + f32::from(KNOT[k + 1] - KNOT[k]) * (depth % 4) as f32 / 4.0
            }
            Self::Level => d, // level steps (a square at 17 depths: within 0.8 step, the level's grid)
            Self::Cutoff => 8.0 * d, // index steps (a square on white noise at 8 depths)
            // raw pan steps, saturating: a square's far side at 8 depths on the balance law's grid (within 0.23 dB): 34,
            // 50, 57, 61, 62 at 16-80, the far side silent from 96; linear between
            Self::Pan => {
                const KNOT: [i8; 8] = [0, 34, 50, 57, 61, 62, 63, 63];
                let k = depth as usize / 16;
                if k >= 7 {
                    return 63.0;
                }
                f32::from(KNOT[k]) + f32::from(KNOT[k + 1] - KNOT[k]) * (depth % 16) as f32 / 16.0
            }
            Self::Resonance => 0.5 * d, // raw resonance steps (measured at 16, 32 and 48)
            Self::ElementSpeed => d,    // raw steps into element_hz (measured at 64)
        }
    }
}

/// Destinations outside the engine: the insertion effects' parameters.
pub const fn host_dest(reference: i32) -> bool {
    matches!(reference, 0..=23 | 32..=55)
}

/// Seconds the oscillator starts after its note (measured 6-14 ms on four takes).
pub const LAG: f64 = 0.010;

/// Cycles a second at a speed. Measured (round 6, batch K): speeds 2-31 by a saw's resets over 6-70 s takes, 32-63 by a
/// triangle's zero crossings (round 5, batch D): one exponential, doubling every 8.026 steps, within 0.7 % at 19 speeds;
/// speed 1 a 565 s cycle (a saw rising 0.199 cents a second over 68 s), speed 0 no motion.
pub fn hz(speed: i32) -> f32 {
    match speed {
        ..=0 => 0.0,
        1 => 0.00177,
        _ => (-4.26258 + 0.124591 * speed as f32).exp2(),
    }
}

/// Beats (quarter notes) of the reference's tempo-sync note lengths, 5-24: 16th, 8th/3, 16th., 8th, 4th/3, 8th., 4th,
/// 2nd/3, 4th., 2nd, whole/3, 2nd., 4th x 4, 5, 6, 7, 8, 16, 32, 64. Below 5 reads as 5. Verified on the reference at 120
/// BPM (5, 8, 11, 14, 17, and 0 and 4 clamping to 5).
pub fn note_beats(raw: i32) -> f32 {
    #[rustfmt::skip]
    const BEATS: [f32; 20] = [
        0.25, 1.0 / 3.0, 0.375, 0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 8.0 / 3.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0,
        16.0, 32.0, 64.0,
    ];
    BEATS[raw.clamp(5, 24) as usize - 5]
}

/// Random speed multiplier, drawn once a cycle when free-running (depth 0..127): 1 + u x depth / 127 with u in [-1, 1],
/// clamped below at 0.05 so a cycle never stalls.
pub fn random_speed(depth: i32, state: &mut u32) -> f32 {
    if depth <= 0 {
        return 1.0;
    }
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    let u = ((*state >> 8) & 0xffff) as f32 * (2.0 / 65535.0) - 1.0;
    (1.0 + u * (depth.min(127) as f32 / 127.0)).max(0.05)
}

/// Seconds of a delay, fade or hold time (0: none). One law for the four (round 6, batch M: a square at 6.5 Hz; delays
/// and holds every 8 / 16 steps, fades every 16), within 4 % at 40-120 (11 points) and 0.02 s below.
pub fn seconds(raw: i32) -> f32 {
    if raw <= 0 {
        0.0
    } else {
        0.017476 * (raw as f32 / 13.635).exp2()
    }
}

/// The LFO's envelope: nothing for the delay; the fade in a straight line in dB from -26 dB to full; the hold (negative:
/// for ever); the fade out a straight line in dB to -26 dB, then nothing. Seconds.
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    pub delay: f32,
    pub fade_in: f32,
    pub hold: f32,
    pub fade_out: f32,
}

impl Envelope {
    /// The level, 0..1, `t` seconds from the start.
    pub fn at(&self, t: f32) -> f32 {
        const FLOOR_DB: f32 = -26.0;
        let faded = |share: f32| 10f32.powf(FLOOR_DB * share / 20.0);
        if t < self.delay {
            return 0.0;
        }
        let t = t - self.delay;
        if t < self.fade_in {
            return faded(1.0 - t / self.fade_in);
        }
        let t = t - self.fade_in;
        if self.hold < 0.0 || t < self.hold {
            return 1.0;
        }
        let t = t - self.hold;
        if t < self.fade_out {
            faded(t / self.fade_out)
        } else {
            0.0
        }
    }
}

/// The part LFO's wave.
#[derive(Clone, Copy, Debug)]
pub struct Wave {
    pub kind: u8,
    /// The user wave: its steps as displayed, how many of them play, and which steps ramp to the next (0 none, 1 rising,
    /// 2 falling, 3 all).
    pub step: [i8; 16],
    pub cycle: u8,
    pub slope: u8,
}

impl Wave {
    /// The value at a phase (cycles from the start): bipolar waves within -1..1, triangle+ and saw up 0..1, saw down
    /// -1..0; the sample and hold waves one value a cycle (`seed` picks the sequence); the user wave its steps / 64.
    pub fn at(&self, phase: f64, seed: u32) -> f32 {
        let whole = phase.floor();
        let p = (phase - whole) as f32;
        let triangle = || {
            if p < 0.25 {
                4.0 * p
            } else if p < 0.75 {
                2.0 - 4.0 * p
            } else {
                4.0 * p - 4.0
            }
        };
        match self.kind {
            0 => triangle(), // from zero rising
            1 if p < 0.5 => 2.0 * p,
            1 => 2.0 - 2.0 * p,
            2 => p,
            3 => -p,
            4..=8 => {
                const DUTY: [f32; 5] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75];
                if p < DUTY[usize::from(self.kind) - 4] {
                    1.0
                } else {
                    -1.0
                }
            }
            9 => (2.0 * triangle()).clamp(-1.0, 1.0), // trapezoid
            // sample and hold: a value a cycle, uniform within -1..1; S/H 2 holds 0 on about half the cycles
            10 | 11 => {
                let mut h = (whole as i64 as u32).wrapping_mul(0x9e37_79b1) ^ seed;
                h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
                h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
                h ^= h >> 15;
                if self.kind == 11 && h & 1 != 0 {
                    0.0
                } else {
                    (h >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
                }
            }
            // user: each step to the next by a straight line where the slope says, else held; +63 plays as +64
            _ => {
                let at = |k: usize| if self.step[k] >= 63 { 1.0 } else { f32::from(self.step[k]) / 64.0 };
                let n = usize::from(self.cycle).clamp(1, 16);
                let x = p * n as f32;
                let k = (x as usize).min(n - 1);
                let (a, b) = (at(k), at((k + 1) % n));
                let ramp = match self.slope {
                    1 => b > a,
                    2 => b < a,
                    s => s == 3,
                };
                if ramp {
                    a + (b - a) * (x - k as f32)
                } else {
                    a
                }
            }
        }
    }
}
