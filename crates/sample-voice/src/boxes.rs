// SPDX-License-Identifier: AGPL-3.0-or-later
//! The controller boxes, measured on the reference (docs/acceptance.md (l), (m)). A box's output is
//! (curve(c) + o - 1024) x ratio / 8 within +-8192, c the source on 0..1024, o 1024 unipolar or 512 bipolar, ratio raw
//! +127 counting as +128. A destination moves by the sum over its boxes of trunc(output x span / 8192) (each box
//! truncated toward zero), within +-span.

use crate::curves::CURVES;
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

/// A controller value (0-127) on the boxes' scale: 8 v up to 64, then 512 + (v - 64) x 512 / 63 in whole steps, truncated
/// (measured through the fine tune at 17 wheel values and the coarse tune at 6, every one within 0.1 cent; and on the
/// part LFO's depth at wheel 80, 96 and 112).
pub fn source(v: i32) -> f32 {
    let v = v.clamp(0, 127);
    if v <= 64 {
        8.0 * v as f32
    } else {
        (512 + (v - 64) * 512 / 63) as f32
    }
}

/// The part's own sources, by the reference's numbers, that are not a channel's.
pub const RIBBON: usize = 6;

/// The part's own sources at x (0..1, the caller's parameters): the ribbon (6) as its controller, at round(127 x); knobs
/// 1-8 (8-15) at the raw knob value round(1023 x), whose top plays as 1024; switches 1 and 2 (16, 17) off or on; the
/// motion sequence lanes 1-4 (18-21) and envelope followers 1-16 (22-37) on the knobs' scale, 0 when off or silent
/// (docs/acceptance.md (z)).
pub fn control_source(source_: usize, x: f32) -> f32 {
    match source_ {
        RIBBON => source((x * 127.0).round() as i32),
        16 | 17 if x >= 0.5 => 1024.0,
        16 | 17 => 0.0,
        _ => {
            let k = (x * 1023.0).round();
            if k >= 1023.0 {
                1024.0
            } else {
                k
            }
        }
    }
}

/// The sources a box may read: 0-4 and 6-37 (the foot switch, 5, and the A/D and master envelope followers, 38-39, are
/// not built).
pub const fn source_built(source: i32) -> bool {
    matches!(source, 0..=4 | 6..=37)
}

/// A box's curve: linear, or one of the measured ones (bank 0), straight between the wheel's 128 values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Linear,
    Measured(u16),
}

impl Curve {
    /// None for a curve not measured. Parameter 2 shapes every type but 0, 10, 16 and 17, which read the same whatever it is
    /// (measured).
    pub fn of(bank: i32, kind: i32, p1: i32, p2: i32) -> Option<Self> {
        if bank != 0 {
            return None;
        }
        if kind == 0 && p1 == 5 {
            return Some(Self::Linear);
        }
        let p2 = if matches!(kind, 0 | 10 | 16 | 17) { 0 } else { p2 };
        CURVES
            .binary_search_by_key(&(kind, p1, p2), |c| (c.kind.into(), c.p1.into(), c.p2.into()))
            .ok()
            .map(|k| Self::Measured(k as u16))
    }

    /// The curve's value at c (0..1024).
    pub fn at(self, c: f32) -> f32 {
        let Self::Measured(k) = self else { return c };
        let y = &CURVES[usize::from(k)].y;
        // the wheel value at or below c (source's inverse), then straight to the next
        let v = if c <= 512.0 { c * 0.125 } else { 64.0 + (c - 512.0) * (63.0 / 512.0) };
        let mut v = (v as i32).clamp(0, 126);
        if v < 126 && c >= source(v + 1) {
            v += 1;
        }
        let x = source(v);
        let u = ((c - x) / (source(v + 1) - x)).clamp(0.0, 1.0);
        let (a, b) = (y[v as usize], y[v as usize + 1]);
        f32::from(a) + f32::from(b - a) * u
    }
}

macro_rules! dests {
    ($($name:ident $reference:literal $span:literal),* $(,)?) => {
        /// The destinations the core moves. The first [`LIVE_DESTS`] and those marked live below move a sounding voice at
        /// every control step; the others are read when the note starts, or at its release.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Dest { $($name),* }

        pub const DESTS: usize = [$($reference),*].len();
        /// The raw steps of a full box in each destination's unit (index steps, or cents for the tunings).
        pub static SPAN: [i16; DESTS] = [$($span),*];

        impl Dest {
            /// By the reference's destination number; None: not built.
            pub fn of(reference: i32) -> Option<Self> {
                Some(match reference { $($reference => Self::$name,)* _ => return None })
            }
        }
    };
}

// Name, the reference's number, span. Measured against static settings unless noted:
// - Cutoff: the wheel at 127 through ratio +8 and at 64 through one and three +1 boxes land on the static index 448;
//   Level: 16 boxes at four element levels, rms 0.32 dB; Coarse and Fine: whole cents, within 0.1 cent; Hpf: one take
//   within 2 steps, inferred from the cutoff's.
// - FegDepth: raw depth steps, the wheel at 64 and 127 through a ratio +32 box sound as the static depths +16 and +32
//   within 0.01 dB in every octave band; a held note does not follow the box: read at note-on.
// - ElfoPitch, ElfoAmp: the box output itself, summed with the mod wheel's element LFO ratios, into the element LFO's
//   depth laws (lfo.rs).
// - AegAttack, AegRelease: one note a take, slopes and times equal to the static index's at 12 of 14 settings (the other
//   two analysis failures on the fastest releases); the release read at the note-off, the attack at note-on (inferred).
// - LfoDepth1-3: raw depth steps, live (slot 1: 45 wheel steps within 0.1 depth step of the law).
// - FegAttack, FegDecay1: at base 32 each box moves both times by its number of steps; the slots' sum clamps to
//   -128..127 and is added to the element's time. The envelopes' other times are read likewise, each sum with the
//   element's value clamped to 0..127, at note-on, the releases at the note-off.
// - PortaTime, MonoPoly (0 mono, 1 poly): note-on. PartPitch: 1 cent a unit, live. LfoSpeed: raw speed 0..63, live. Pan,
//   ElfoSpeed, ElfoFilter: live. KeyOnDelay and PegDepth: note-on, not measured directly.
dests! {
    Cutoff 85 1024, Resonance 86 128, Level 60 128, Coarse 67 2400, Fine 68 100, Hpf 87 1024, FegDepth 79 64,
    ElfoPitch 64 8192, ElfoAmp 65 8192, AegAttack 75 128, AegRelease 78 128, LfoDepth1 57 128, FegAttack 81 128,
    FegDecay1 82 128, AegDecay1 76 128, AegDecay2 77 128, FegDecay2 83 128, FegRelease 84 128, PortaTime 52 128,
    MonoPoly 53 128, PartPitch 54 8192, LfoSpeed 56 64, LfoDepth2 58 128, LfoDepth3 59 128, Pan 61 128, ElfoSpeed 63 128,
    ElfoFilter 66 128, KeyOnDelay 62 128, PegDepth 69 64, PegHold 70 128, PegAttack 71 128, PegDecay1 72 128,
    PegDecay2 73 128, PegRelease 74 128, FegHold 80 128,
}

pub const LIVE_DESTS: usize = 6;

/// Destinations outside the engine: the insertion effects' parameters (1-48), the sends (50, 51), the part's volume (55),
/// the arpeggio and the motion sequence (356-374) and the rotary effect's parameters (377-400).
pub const fn host_dest(reference: i32) -> bool {
    matches!(reference, 1..=51 | 55 | 356..=400)
}

/// A key controller set's destination (1-11); None: not built.
pub fn key_dest(reference: i32) -> Option<Dest> {
    Some(match reference {
        1 => Dest::PartPitch,
        2 => Dest::Level,
        3 => Dest::Pan,
        4 => Dest::ElfoSpeed,
        5 => Dest::ElfoPitch,
        6 => Dest::ElfoAmp,
        7 => Dest::ElfoFilter,
        8 => Dest::Fine,
        9 => Dest::Cutoff,
        10 => Dest::Resonance,
        11 => Dest::Hpf,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is in order without a repeat (it is searched by halves), and each row is the one its own parameters find.
    #[test]
    fn curve_table_is_sound() {
        assert!(CURVES.windows(2).all(|w| (w[0].kind, w[0].p1, w[0].p2) < (w[1].kind, w[1].p1, w[1].p2)));
        for (i, c) in CURVES.iter().enumerate() {
            let at = (c.kind, c.p1, c.p2);
            assert!(c.y.iter().all(|y| (0..=1024).contains(y)), "{at:?}");
            let found = Curve::of(0, c.kind.into(), c.p1.into(), c.p2.into());
            assert_eq!(found, Some(Curve::Measured(i as u16)), "{at:?}");
        }
    }
}
