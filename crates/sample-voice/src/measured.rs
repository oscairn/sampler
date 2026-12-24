// SPDX-License-Identifier: AGPL-3.0-or-later
//! The laws of a note this engine measured on the reference itself (docs/acceptance.md), beside the fork's in
//! [`crate::laws`]: velocity, pan, pitch, tuning, portamento, releases. The rest are in [`crate::boxes`], [`crate::eq`]
//! and [`crate::lfo`].

use crate::laws::{full, scale_2048};
use crate::pan_draw;

/// A release's end: a straight line in dB at the release's rate down to here, where the voice ends (measured at release
/// 96, 104 and 112, element levels 127 and 64, re the envelope's full scale; docs/acceptance.md (e)).
pub const RELEASE_END_DB: f64 = -96.45;

/// A key assign Single re-struck key: the sound's earlier note on the key falls on a straight line in dB from the new
/// note's onset, at 25 ms per 60 dB (2.3-2.6 dB a ms measured), from the level it stands at, down to the release's end;
/// the same whether that note is held, released or held by the pedal, and whatever the element's release time.
pub const SINGLE_RETRIGGER_SECONDS_PER_60DB: f64 = 0.025;

/// Elements 2-8 play 15 steps of 0.375 dB below element 1 when their filter is thru (measured on sines: element 2, 2 with
/// element 1 off, and 8 all -5.63 dB, whatever the filter gain; with a filter elements 1 and 2 are alike;
/// docs/acceptance.md (i)).
pub const THRU_ELEMENT_DB: f64 = -5.625;

/// The filter envelope's release time at an index as a share of the pitch envelope's (1.5 x the decay table's time per
/// 60 dB): periodic in the index's place within its octave of 8 (docs/acceptance.md (d): releases at 48-104 from +4800
/// cents).
// shortcut: the odd places are interpolated, not measured
pub fn filter_release_factor(index: i32) -> f32 {
    [1.0, 0.994, 0.9875, 0.98, 0.973, 0.963, 0.9525, 0.976][index.max(0) as usize % 8]
}

// ---- the part's velocity ----

/// The part's velocity sensitivity depth and offset (raw 0-127, 64 neutral) move a note's velocity on the 0-2047 scale,
/// truncated and clamped (docs/acceptance.md (h): 18 depth / offset pairs at 11 velocities each, rms 0.057 dB, at most
/// 0.16 dB over 150 notes). Every use of the note's velocity sees it: element velocity limits, level, filter and envelope
/// velocity laws.
pub fn part_velocity(velocity: i32, depth: i32, offset: i32) -> i32 {
    (scale_2048(velocity) * scale_2048(depth) / 1024 + 2 * (scale_2048(offset) - 1024)).clamp(0, 2047)
}

/// A velocity on that scale back to 1-127: the highest step at or below it (measured: 1023 plays an element limited to
/// velocities 1-63).
pub fn velocity_from_2048(s: i32) -> i32 {
    (1..=127).rev().find(|&v| scale_2048(v) <= s).unwrap_or(1)
}

// ---- interpolation ----

/// The interpolation kernel's cutoff, as a share of the source's Nyquist, for a transposition (source frames per output
/// frame at 44.1 kHz). Above the root: the cutoff of this engine's 8-tap kernel whose response best fits the reference's
/// at each measured transposition (saw source loops, harmonics to the source's Nyquist; docs/acceptance.md (f)); linear
/// between; from 2.0 (12 semitones, also measured at 24) the narrowest, 0.05, where an 8-tap kernel is all window. At and
/// below the root the 1.0 kernel (measured through the pitch bend 1-12 semitones down: the reference's response is the
/// same at every step and the 1.0 kernel fits it).
pub fn kernel_cutoff(r: f64) -> f32 {
    const AT: [(f64, f64); 7] =
        [(1.0, 1.0), (1.059, 0.88), (1.122, 0.78), (1.335, 0.495), (1.498, 0.33), (1.888, 0.08), (2.0, 0.05)];
    if r <= 1.0 {
        return 1.0;
    }
    let Some(i) = AT.iter().position(|k| r <= k.0) else { return 0.05 };
    let (a, b) = (AT[i - 1], AT[i]);
    (a.1 + (b.1 - a.1) * (r - a.0) / (b.0 - a.0)) as f32
}

// ---- filter ----

/// Index steps added to the cutoff at a key: the offset at the key (linear between the break points, flat beyond)
/// x 3.125. Measured on white noise through type 0 at cutoff 512: rms 8.4 index steps over 28 notes (worst 22), the notes
/// past index 900 and the keys 12, 24 and 108 (the transposed noise too narrow to match) left out.
pub fn cutoff_scaling_steps(keys: [i32; 4], offsets: [i32; 4], key: i32) -> f32 {
    let mut offset = offsets[0] as f32;
    if key >= keys[3] {
        offset = offsets[3] as f32;
    } else {
        for i in 0..3 {
            if key >= keys[i] && key < keys[i + 1] {
                offset = offsets[i] as f32
                    + (offsets[i + 1] - offsets[i]) as f32 * (key - keys[i]) as f32 / (keys[i + 1] - keys[i]) as f32;
            }
        }
    }
    3.125 * offset
}

/// The resonance at a velocity (1-127): the element's less |s| x (127 - v) / 126 for a positive sensitivity s (+63 as
/// +64), |s| x (v - 1) / 126 for a negative one, rounded, within 0-127 (docs/acceptance.md (s): 12 settings at 7
/// velocities, rms 0.58 steps, at most 1.7).
pub fn resonance_at_velocity(resonance: i32, sensitivity: i32, v: i32) -> i32 {
    if sensitivity == 0 {
        return resonance;
    }
    let k = full(sensitivity).abs();
    let drop = k as f32 * (if sensitivity > 0 { 127 - v } else { v - 1 }) as f32 / 126.0;
    (resonance - round(drop)).clamp(0, 127)
}

fn round(x: f32) -> i32 {
    #[cfg(not(feature = "std"))]
    use oscairn_sample_playback::math::Real as _;
    x.round() as i32
}

/// Cents the high-pass cutoff moves at a key, about key 60: measured on white noise (type 4, the high-pass at 400, key
/// follow 0, 32, 96, 127 against 64 at five keys): rms 0.60 dB over 262 half-octave bands within 40 dB.
pub fn hpf_key_cents(key_follow: i32, key: i32) -> f32 {
    (key_follow - 64) as f32 * 3.125 * (key - 60) as f32
}

// ---- pitch ----

/// Cents a note at velocity v (1-127) moves: an octave at velocity 128 and sensitivity 64, +63 as +64 (10 sensitivities
/// at 7 velocities on a sine: rms 0.29 cents, at most 0.7).
pub fn pitch_velocity_cents(sensitivity: i32, v: i32) -> f32 {
    v as f32 * full(sensitivity) as f32 * (1200.0 / 8192.0)
}

/// Cents of a random pitch draw (24 random bits): a whole number of 18.75 cents, uniform within +-(depth - 1) / 4 of them
/// (40 notes at each of depths 16, 32, 64, 127: every pitch on the grid, the extremes at +-3, 7, 15, 31 steps).
pub fn random_pitch_cents(depth: i32, draw: u32) -> f32 {
    let k = (depth.max(1) - 1) / 4;
    18.75 * (((draw & 0xff_ffff) % (2 * k + 1) as u32) as i32 - k) as f32
}

/// Cents a key at a raw key follow sensitivity (96: 100, 64: 0). Measured at every raw value (a sine an octave below and
/// above centre 60): whole cents within 0.013, up and down alike within 0.022; the centre note keeps its pitch (also
/// checked at centres 48 and 72, within 1 cent at 3,840 cents).
pub fn pitch_key_follow_cents(raw: i32) -> f32 {
    #[rustfmt::skip]
    const CENTS: [i16; 128] = [
        -200, -199, -198, -197, -196, -195, -194, -193, -192, -191, -190, -185, -180, -175, -170, -165, -160, -155,
        -150, -145, -140, -135, -130, -125, -120, -115, -110, -105, -104, -103, -102, -101, -100, -99, -98, -97,
        -96, -95, -90, -85, -80, -75, -70, -65, -60, -55, -50, -45, -40, -35, -30, -25, -20, -15, -10, -9, -8, -7,
        -6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70,
        75, 80, 85, 90, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 110, 115, 120, 125, 130, 135, 140, 145,
        150, 155, 160, 165, 170, 175, 180, 185, 190, 192, 193, 194, 195, 196, 197, 198, 199, 200,
    ];
    f32::from(CENTS[raw.clamp(0, 127) as usize])
}

/// Part detune (-128..+127; +127 acts as +128): trunc(d x 50 / 128) cents.
pub fn detune_cents(raw: i32) -> f32 {
    ((if raw >= 127 { 128 } else { raw }) * 50 / 128) as f32
}

/// The element's fine tune scaled about key 60 by its key follow sensitivity (-64..+63; +63 acts as +64).
pub fn fine_key_follow_cents(fine: i32, sensitivity: i32, key: i32) -> f32 {
    let cents = fine * 100 / 64; // the fine tune in cents, truncated toward zero
    (cents * full(sensitivity) * (key - 60) / 4096) as f32
}

/// Micro tuning at a key: cents off equal temperament (0 for scale 0 and the user and library tables 13-212). Scales 1-5
/// (Pure Major, Pure Minor, Werckmeister, Kirnberger, Valloti & Young; within 1 cent) and 10-12 (Arabic 1-3) turn with
/// the root and keep key 69 at 0; 6-9 (quarter tone, two stretched ones, Indian) ignore it.
pub fn micro_tuning_cents(scale: i32, root: i32, key: i32) -> f32 {
    #[rustfmt::skip]
    const TUNING: [[f32; 12]; 5] = [
        [15.7, -13.1, 19.4, 31.4, 2.6, 13.8, -14.9, 17.4, -11.1, 0.0, 33.6, 4.5],
        [15.6, 49.0, 19.4, 31.5, 2.5, 13.5, 47.1, 17.3, 29.2, 0.0, 33.6, 4.3],
        [11.5, 1.5, 3.8, 5.8, 1.8, 9.8, -0.2, 7.9, 3.8, 0.0, 7.9, 3.8],
        [10.5, 0.5, 3.8, 4.6, -4.0, 8.3, -0.1, 6.7, 2.7, 0.0, 6.8, -2.1],
        [5.8, -0.2, 1.9, 3.9, -0.9, 7.5, -2.1, 4.9, 1.6, 0.0, 5.8, -4.0],
    ];
    #[rustfmt::skip]
    const INDIAN: [f32; 12] = [
        0.0, -99.7, -16.9, -116.6, -58.6, 33.8, -65.8, -14.5, -114.8, -28.7, -128.9, -25.8,
    ];
    let class = |k: i32| (k - root.clamp(0, 11)).rem_euclid(12);
    let kept = |cents: &dyn Fn(i32) -> f32| cents(class(key)) - cents(class(69));
    let flat = |classes: &'static [i32]| move |c: i32| if classes.contains(&c) { -50.0 } else { 0.0 };
    match scale {
        1..=5 => kept(&|c| TUNING[scale as usize - 1][c as usize]),
        6 => 50.0,
        7 => 50.0 * (72 - key) as f32,
        8 => 75.0 * (64 - key) as f32,
        9 => INDIAN[key.rem_euclid(12) as usize],
        10 => kept(&flat(&[6, 11])),
        11 => kept(&flat(&[4, 11])),
        12 => kept(&flat(&[6])),
        _ => 0.0,
    }
}

// ---- pan ----

/// The reference's random generator, one step: an 8-bit linear congruential generator, which from 0 visits 128 of the 256
/// bytes, odd and even in turn; each element voice steps it twice and takes the first as its pan draw.
pub const fn pan_draw_step(x: u8) -> u8 {
    x.wrapping_mul(179).wrapping_add(17)
}

/// Raw pan steps of a random pan draw, a byte of the reference's generator: the depth picks a distribution, and the byte
/// falls in its weights in the order 0, +1, -1, +2, -2, ...
pub fn random_pan_steps(depth: i32, draw: u8) -> i32 {
    if depth <= 0 {
        return 0;
    }
    let weight = &pan_draw::WEIGHT[usize::from(pan_draw::ROW[depth.min(127) as usize])];
    let mut left = i32::from(draw) - i32::from(weight[0]);
    if left < 0 {
        return 0;
    }
    for (k, &w) in (1..).zip(&weight[1..]) {
        left -= i32::from(w);
        if left < 0 {
            return k;
        }
        left -= i32::from(w);
        if left < 0 {
            return -k;
        }
    }
    0 // every distribution's weights sum to 256: not reached
}

/// Raw pan steps of a random pan shape other than the reference's (`pan_random_shape` 1-5): over the reference
/// distribution's reach at the depth, from two 16-bit uniform draws `a` and `b`.
pub fn shaped_pan_steps(depth: i32, shape: i32, a: u32, b: u32) -> i32 {
    if depth <= 0 {
        return 0;
    }
    let weight = &pan_draw::WEIGHT[usize::from(pan_draw::ROW[depth.min(127) as usize])];
    let w = weight.iter().rposition(|&x| x != 0).unwrap_or(0) as i32;
    let n = 2 * w + 1;
    // a magnitude 0..=w from 15 bits, its sign from the 16th
    let signed = |m: u32| {
        let k = ((m * (w as u32 + 1)) >> 15) as i32;
        if a & 0x8000 != 0 {
            -k
        } else {
            k
        }
    };
    let (lo, hi) = (a.min(b), a.max(b));
    match shape {
        1 => ((a * n as u32) >> 16) as i32 - w,
        2 => signed((a & 0x7fff).min(b & 0x7fff)),
        3 => signed((a & 0x7fff).max(b & 0x7fff)),
        4 => ((lo * n as u32) >> 16) as i32 - w,
        5 => ((hi * n as u32) >> 16) as i32 - w,
        _ => 0,
    }
}

/// Raw pan steps of the alternate pan depth (-64..63; +63 moves 64), on the parameter's side or the other
/// (docs/acceptance.md (v)).
pub fn alternate_pan_steps(depth: i32, other_side: bool) -> i32 {
    if other_side {
        -full(depth)
    } else {
        full(depth)
    }
}

/// Scaling pan depth (-64..+63; +63 acts as +64): raw pan steps from key 60, added before the clamp.
pub fn scaling_pan_steps(depth: i32, key: i32) -> i32 {
    full(depth) * (key - 60) / if key > 60 { 36 } else { 32 }
}

// ---- portamento ----
// Measured (docs/acceptance.md (w)), with the reference's time tables fitted to the takes. A gliding note starts at the
// pitch of the sound's last note and moves to its own in a straight line in cents, in steps of GLIDE_TICK seconds (one
// clock for the engine); the time picks a rate index, the index a rate.

pub const GLIDE_TICK: f64 = 440.0 / 44100.0;

/// The rate index of each time.
#[rustfmt::skip]
const GLIDE_INDEX: [u8; 128] = [
    122, 119, 118, 118, 118, 118, 117, 117, 117, 116, 116, 116, 115, 115, 114, 114, 114, 113, 113, 112, 112,
    112, 111, 111, 110, 110, 109, 109, 108, 108, 107, 107, 106, 106, 105, 104, 104, 103, 103, 102, 101, 101,
    100, 99, 99, 98, 97, 96, 96, 95, 94, 93, 92, 92, 91, 90, 89, 88, 87, 86, 85, 84, 83, 82, 81, 80, 78, 77, 76,
    75, 73, 72, 71, 69, 68, 66, 65, 64, 63, 61, 60, 58, 57, 55, 54, 52, 51, 49, 48, 47, 45, 44, 42, 41, 40, 39,
    37, 36, 35, 33, 32, 31, 30, 28, 27, 26, 25, 24, 22, 21, 20, 19, 17, 16, 15, 14, 13, 11, 10, 9, 8, 6, 5, 4,
    3, 2, 1, 0
];
/// Each index's rate (1.2775 units a cent a second).
#[rustfmt::skip]
const GLIDE_RATE: [i32; 128] = [
    15, 39, 53, 67, 80, 94, 108, 123, 138, 155, 171, 189, 207, 226, 246, 266, 287, 310, 333, 357, 382, 408, 434,
    462, 491, 521, 552, 583, 616, 650, 685, 722, 759, 797, 837, 877, 919, 962, 1006, 1052, 1098, 1146, 1195,
    1245, 1296, 1348, 1402, 1457, 1513, 1570, 1628, 1688, 1748, 1810, 1873, 1937, 2002, 2068, 2135, 2204, 2274,
    2343, 2415, 2487, 2560, 2714, 2797, 2883, 2974, 3069, 3169, 3274, 3384, 3500, 3621, 3750, 3885, 4027, 4177,
    4335, 4503, 4680, 4867, 5065, 5276, 5499, 5736, 5988, 6257, 6543, 6849, 7176, 7525, 7900, 8302, 8734, 9199,
    9701, 10244, 10831, 11469, 12162, 12917, 13743, 14647, 15642, 16738, 17951, 19298, 20800, 22482, 24375,
    26519, 28959, 31758, 34992, 38764, 43210, 48515, 54938, 62858, 72849, 85828, 103382, 128561, 168301, 244379,
    768000
];

/// The rate index of a time 1-127 (time 0 does not glide), and, in the time modes (1 time 1, 3 time 2), of a glide over
/// `cents`: the index whose rate is nearest the time's rate x cents / 1200 (so a glide takes about as long as an octave
/// does in the rate modes).
pub fn portamento_index(time: i32, time_mode: i32, cents: f64) -> i32 {
    let r = GLIDE_INDEX[time.clamp(0, 127) as usize];
    if time_mode != 1 && time_mode != 3 {
        return i32::from(r);
    }
    let want = f64::from(GLIDE_RATE[usize::from(r)]) * cents.abs() / 1200.0;
    let i = GLIDE_RATE.partition_point(|&rate| f64::from(rate) < want);
    match i {
        0 => 0,
        128 => 127,
        // the nearer (a tie: the faster)
        _ if want - f64::from(GLIDE_RATE[i - 1]) < f64::from(GLIDE_RATE[i]) - want => i as i32 - 1,
        _ => i as i32,
    }
}

pub fn portamento_cents_per_second(index: i32) -> f64 {
    f64::from(GLIDE_RATE[index.clamp(0, 127) as usize]) / 1.2775
}
