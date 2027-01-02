// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parameters, a set for each sound (docs/parameters.md), and the two read-only ones of the instance.
//!
//! Ids are stable: new ones go last. They follow the list's order, with a gap for each of the instance's own.
use oscairn_sample_voice::boxes::Dest;
use oscairn_sample_voice::PartOffset;

use crate::{CONTEXT_BUSES, VOICES};

/// The element voices given up because their audio came too late: the instance's.
pub const SHEDS_ID: u32 = 26;
/// The number of the shown sound's model: the instance's, hidden. The model is chosen as a library item.
pub const MODEL_ID: u32 = 65;
/// Every parameter the host sees.
pub const COUNT: usize = SOUND_PARAMS + 2;

/// What a parameter moves.
#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    /// Linear, 1 the sound's own level.
    Level,
    Pan,
    /// The most voices the sound keeps.
    Polyphony,
    /// A source of the part's controller boxes, by the engine's number, 0..1.
    Source(usize),
    /// An offset on a box destination, in its raw steps, added to its boxes. The host can modulate it.
    Offset(Dest),
    /// The output port the sound plays on.
    Bus,
    /// An element's level, added to the offset on all of them.
    Element(usize),
    /// A part offset of the sound format, in its units.
    Part(PartOffset),
    /// Per-element on/off switch (0 = muted, 1 = active).
    ElementOn(usize),
    /// Per-element pan (-64..63, initialized from element `amp_pan - 64`).
    ElementPan(usize),
    /// Per-element coarse tune (-48..48 semitones, initialized from element `coarse`).
    ElementCoarse(usize),
    /// Per-element fine tune (-64..63 raw steps, initialized from element `fine`).
    ElementFine(usize),
    /// Per-element filter cutoff (0..1023, initialized from element `fil_cutoff`).
    ElementCutoff(usize),
    /// Per-element filter resonance (0..127, initialized from element `fil_resonance`).
    ElementResonance(usize),
    /// Per-element key range low (0..127).
    ElementKeyLow(usize),
    /// Per-element key range high (0..127).
    ElementKeyHigh(usize),
    /// Per-element velocity range low (1..127).
    ElementVelLow(usize),
    /// Per-element velocity range high (1..127).
    ElementVelHigh(usize),
}

pub struct Param {
    pub id: u32,
    pub name: &'static str,
    /// In patch text and states.
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub stepped: bool,
    pub target: Target,
}

impl Param {
    /// A value a state or a patch may hold.
    pub fn valid(&self, x: f64) -> bool {
        (self.min..=self.max).contains(&x)
    }
    /// The value kept for one the host sent (finite).
    pub fn clamp(&self, x: f64) -> f32 {
        let x = x.clamp(self.min, self.max);
        (if self.stepped { x.round() } else { x }) as f32
    }
    /// The decimals its values show: none for whole or raw steps, three for the 0..1 and -1..1 ones.
    pub fn decimals(&self) -> usize {
        if self.stepped || self.max - self.min > 2.0 {
            0
        } else {
            3
        }
    }
    pub fn modulates(&self) -> bool {
        matches!(self.target, Target::Offset(_))
    }
}

const fn row(
    name: &'static str,
    key: &'static str,
    min: f64,
    max: f64,
    default: f64,
    stepped: bool,
    target: Target,
) -> Param {
    Param { id: 0, name, key, min, max, default, stepped, target }
}
const fn source(name: &'static str, key: &'static str, default: f64, stepped: bool, number: usize) -> Param {
    row(name, key, 0.0, 1.0, default, stepped, Target::Source(number))
}
const fn offset(name: &'static str, key: &'static str, span: f64, dest: Dest) -> Param {
    row(name, key, -span, span, 0.0, false, Target::Offset(dest))
}
const fn part(name: &'static str, key: &'static str, which: PartOffset) -> Param {
    row(name, key, -64.0, 63.0, 0.0, true, Target::Part(which))
}

/// The reference's default knob value.
pub const KNOB_DEFAULT: f64 = 512.0 / 1023.0;

macro_rules! knob {
    ($n:literal) => {
        source(concat!("Knob ", $n), concat!("knob", $n), KNOB_DEFAULT, false, 7 + $n)
    };
}
macro_rules! element {
    ($n:literal) => {
        row(
            concat!("Element ", $n, " Level"),
            concat!("element", $n, "_level"),
            -128.0,
            128.0,
            0.0,
            false,
            Target::Element($n - 1),
        )
    };
}
macro_rules! element_edit {
    ($n:literal, $label:literal, $suffix:literal, $min:expr, $max:expr, $def:expr, $variant:ident) => {
        row(
            concat!("Element ", $n, " ", $label),
            concat!("element", $n, "_", $suffix),
            $min,
            $max,
            $def,
            true,
            Target::$variant($n - 1),
        )
    };
}
macro_rules! element_on {
    ($n:literal) => {
        element_edit!($n, "On", "on", 0.0, 1.0, 1.0, ElementOn)
    };
}
macro_rules! element_pan {
    ($n:literal) => {
        element_edit!($n, "Pan", "pan", -64.0, 63.0, 0.0, ElementPan)
    };
}
macro_rules! element_coarse {
    ($n:literal) => {
        element_edit!($n, "Coarse Tune", "coarse", -48.0, 48.0, 0.0, ElementCoarse)
    };
}
macro_rules! element_fine {
    ($n:literal) => {
        element_edit!($n, "Fine Tune", "fine", -64.0, 63.0, 0.0, ElementFine)
    };
}
macro_rules! element_cutoff {
    ($n:literal) => {
        element_edit!($n, "Cutoff", "cutoff", 0.0, 1023.0, 1023.0, ElementCutoff)
    };
}
macro_rules! element_resonance {
    ($n:literal) => {
        element_edit!($n, "Resonance", "resonance", 0.0, 127.0, 0.0, ElementResonance)
    };
}
macro_rules! element_key_low {
    ($n:literal) => {
        element_edit!($n, "Key Low", "key_low", 0.0, 127.0, 0.0, ElementKeyLow)
    };
}
macro_rules! element_key_high {
    ($n:literal) => {
        element_edit!($n, "Key High", "key_high", 0.0, 127.0, 127.0, ElementKeyHigh)
    };
}
macro_rules! element_vel_low {
    ($n:literal) => {
        element_edit!($n, "Vel Low", "vel_low", 1.0, 127.0, 1.0, ElementVelLow)
    };
}
macro_rules! element_vel_high {
    ($n:literal) => {
        element_edit!($n, "Vel High", "vel_high", 1.0, 127.0, 127.0, ElementVelHigh)
    };
}

pub const POLYPHONY: usize = 2;
/// The first of the eight knobs, which start at the sound's stored values.
pub const KNOB1: usize = 3;
pub const BUS: usize = 25;
/// The first of the 32 per-element level parameters (`element1_level`..`element32_level`, IDs 27..58).
pub const ELEMENT_LEVEL: usize = 26;
/// The part offsets: saved by key, only when not 0.
pub const PART_OFFSETS: std::ops::Range<usize> = 64..69;
/// The values a state lists by position. What comes after is saved by key or, the motion lanes, envelope followers
/// and foot switch, not at all: they are performance controls or signals the host makes, 0 when off or silent.
pub const LISTED: usize = PART_OFFSETS.start;
/// Start indices of the 10 per-element edit parameter blocks (each 32 elements, initialized from the loaded sound).
pub const ELEMENT_ON: usize = 92;
pub const ELEMENT_PAN: usize = 124;
pub const ELEMENT_COARSE: usize = 156;
pub const ELEMENT_FINE: usize = 188;
pub const ELEMENT_CUTOFF: usize = 220;
pub const ELEMENT_RESONANCE: usize = 252;
pub const ELEMENT_KEY_LOW: usize = 284;
pub const ELEMENT_KEY_HIGH: usize = 316;
pub const ELEMENT_VEL_LOW: usize = 348;
pub const ELEMENT_VEL_HIGH: usize = 380;
/// Range of all 320 per-element edit parameters (saved by key only when they differ from the sound's stored values).
pub const ELEMENT_EDITS: std::ops::Range<usize> = ELEMENT_ON..SOUND_PARAMS;
pub const ELEMENT_EDIT_COUNT: usize = 320;
pub const SOUND_PARAMS: usize = 92 + ELEMENT_EDIT_COUNT;

/// A sound's parameters, in the order of the engine's work and the state's list.
pub static PARAMS: [Param; SOUND_PARAMS] = numbered([
    row("Level", "level", 0.0, 1.0, 1.0, false, Target::Level),
    row("Pan", "pan", -1.0, 1.0, 0.0, false, Target::Pan),
    row("Polyphony Limit", "polyphony", 1.0, VOICES as f64, VOICES as f64, true, Target::Polyphony),
    knob!(1),
    knob!(2),
    knob!(3),
    knob!(4),
    knob!(5),
    knob!(6),
    knob!(7),
    knob!(8),
    source("Ribbon", "ribbon", 0.0, false, 6),
    source("Switch 1", "switch1", 0.0, true, 16),
    source("Switch 2", "switch2", 0.0, true, 17),
    offset("Cutoff", "cutoff", 1024.0, Dest::Cutoff),
    offset("Resonance", "resonance", 128.0, Dest::Resonance),
    offset("Element Level", "element_level", 128.0, Dest::Level),
    offset("Coarse Tune", "coarse", 2400.0, Dest::Coarse),
    offset("Fine Tune", "fine", 100.0, Dest::Fine),
    offset("High-Pass Cutoff", "hpf_cutoff", 1024.0, Dest::Hpf),
    offset("Filter EG Depth", "feg_depth", 64.0, Dest::FegDepth),
    offset("Element LFO Pitch Depth", "elfo_pitch_mod", 8192.0, Dest::ElfoPitch),
    offset("Element LFO Amp Depth", "elfo_amp_mod", 8192.0, Dest::ElfoAmp),
    offset("AEG Attack", "attack", 128.0, Dest::AegAttack),
    offset("AEG Release", "release", 128.0, Dest::AegRelease),
    row("Output Bus", "bus", 0.0, CONTEXT_BUSES as f64, 0.0, true, Target::Bus),
    element!(1),
    element!(2),
    element!(3),
    element!(4),
    element!(5),
    element!(6),
    element!(7),
    element!(8),
    element!(9),
    element!(10),
    element!(11),
    element!(12),
    element!(13),
    element!(14),
    element!(15),
    element!(16),
    element!(17),
    element!(18),
    element!(19),
    element!(20),
    element!(21),
    element!(22),
    element!(23),
    element!(24),
    element!(25),
    element!(26),
    element!(27),
    element!(28),
    element!(29),
    element!(30),
    element!(31),
    element!(32),
    offset("FEG Attack", "feg_attack", 128.0, Dest::FegAttack),
    offset("FEG Decay 1", "feg_decay1", 128.0, Dest::FegDecay1),
    offset("AEG Decay 1", "aeg_decay1", 128.0, Dest::AegDecay1),
    offset("AEG Decay 2", "aeg_decay2", 128.0, Dest::AegDecay2),
    offset("FEG Decay 2", "feg_decay2", 128.0, Dest::FegDecay2),
    offset("FEG Release", "feg_release", 128.0, Dest::FegRelease),
    part("Part Cutoff", "part_cutoff", PartOffset::Cutoff),
    part("Part AEG Attack", "part_aeg_attack", PartOffset::Attack),
    part("Part AEG Decay", "part_aeg_decay", PartOffset::Decay),
    part("Part AEG Sustain", "part_aeg_sustain", PartOffset::Sustain),
    part("Part AEG Release", "part_aeg_release", PartOffset::Release),
    source("Motion Lane 1", "motion1", 0.0, false, 18),
    source("Motion Lane 2", "motion2", 0.0, false, 19),
    source("Motion Lane 3", "motion3", 0.0, false, 20),
    source("Motion Lane 4", "motion4", 0.0, false, 21),
    source("Envelope Follower 1", "follower1", 0.0, false, 22),
    source("Envelope Follower 2", "follower2", 0.0, false, 23),
    source("Envelope Follower 3", "follower3", 0.0, false, 24),
    source("Envelope Follower 4", "follower4", 0.0, false, 25),
    source("Envelope Follower 5", "follower5", 0.0, false, 26),
    source("Envelope Follower 6", "follower6", 0.0, false, 27),
    source("Envelope Follower 7", "follower7", 0.0, false, 28),
    source("Envelope Follower 8", "follower8", 0.0, false, 29),
    source("Envelope Follower 9", "follower9", 0.0, false, 30),
    source("Envelope Follower 10", "follower10", 0.0, false, 31),
    source("Envelope Follower 11", "follower11", 0.0, false, 32),
    source("Envelope Follower 12", "follower12", 0.0, false, 33),
    source("Envelope Follower 13", "follower13", 0.0, false, 34),
    source("Envelope Follower 14", "follower14", 0.0, false, 35),
    source("Envelope Follower 15", "follower15", 0.0, false, 36),
    source("Envelope Follower 16", "follower16", 0.0, false, 37),
    source("Foot Switch", "foot_switch", 0.0, true, 5),
    source("A/D Envelope Follower", "ad_follower", 0.0, false, 38),
    source("Master Envelope Follower", "master_follower", 0.0, false, 39),
    element_on!(1),
    element_on!(2),
    element_on!(3),
    element_on!(4),
    element_on!(5),
    element_on!(6),
    element_on!(7),
    element_on!(8),
    element_on!(9),
    element_on!(10),
    element_on!(11),
    element_on!(12),
    element_on!(13),
    element_on!(14),
    element_on!(15),
    element_on!(16),
    element_on!(17),
    element_on!(18),
    element_on!(19),
    element_on!(20),
    element_on!(21),
    element_on!(22),
    element_on!(23),
    element_on!(24),
    element_on!(25),
    element_on!(26),
    element_on!(27),
    element_on!(28),
    element_on!(29),
    element_on!(30),
    element_on!(31),
    element_on!(32),
    element_pan!(1),
    element_pan!(2),
    element_pan!(3),
    element_pan!(4),
    element_pan!(5),
    element_pan!(6),
    element_pan!(7),
    element_pan!(8),
    element_pan!(9),
    element_pan!(10),
    element_pan!(11),
    element_pan!(12),
    element_pan!(13),
    element_pan!(14),
    element_pan!(15),
    element_pan!(16),
    element_pan!(17),
    element_pan!(18),
    element_pan!(19),
    element_pan!(20),
    element_pan!(21),
    element_pan!(22),
    element_pan!(23),
    element_pan!(24),
    element_pan!(25),
    element_pan!(26),
    element_pan!(27),
    element_pan!(28),
    element_pan!(29),
    element_pan!(30),
    element_pan!(31),
    element_pan!(32),
    element_coarse!(1),
    element_coarse!(2),
    element_coarse!(3),
    element_coarse!(4),
    element_coarse!(5),
    element_coarse!(6),
    element_coarse!(7),
    element_coarse!(8),
    element_coarse!(9),
    element_coarse!(10),
    element_coarse!(11),
    element_coarse!(12),
    element_coarse!(13),
    element_coarse!(14),
    element_coarse!(15),
    element_coarse!(16),
    element_coarse!(17),
    element_coarse!(18),
    element_coarse!(19),
    element_coarse!(20),
    element_coarse!(21),
    element_coarse!(22),
    element_coarse!(23),
    element_coarse!(24),
    element_coarse!(25),
    element_coarse!(26),
    element_coarse!(27),
    element_coarse!(28),
    element_coarse!(29),
    element_coarse!(30),
    element_coarse!(31),
    element_coarse!(32),
    element_fine!(1),
    element_fine!(2),
    element_fine!(3),
    element_fine!(4),
    element_fine!(5),
    element_fine!(6),
    element_fine!(7),
    element_fine!(8),
    element_fine!(9),
    element_fine!(10),
    element_fine!(11),
    element_fine!(12),
    element_fine!(13),
    element_fine!(14),
    element_fine!(15),
    element_fine!(16),
    element_fine!(17),
    element_fine!(18),
    element_fine!(19),
    element_fine!(20),
    element_fine!(21),
    element_fine!(22),
    element_fine!(23),
    element_fine!(24),
    element_fine!(25),
    element_fine!(26),
    element_fine!(27),
    element_fine!(28),
    element_fine!(29),
    element_fine!(30),
    element_fine!(31),
    element_fine!(32),
    element_cutoff!(1),
    element_cutoff!(2),
    element_cutoff!(3),
    element_cutoff!(4),
    element_cutoff!(5),
    element_cutoff!(6),
    element_cutoff!(7),
    element_cutoff!(8),
    element_cutoff!(9),
    element_cutoff!(10),
    element_cutoff!(11),
    element_cutoff!(12),
    element_cutoff!(13),
    element_cutoff!(14),
    element_cutoff!(15),
    element_cutoff!(16),
    element_cutoff!(17),
    element_cutoff!(18),
    element_cutoff!(19),
    element_cutoff!(20),
    element_cutoff!(21),
    element_cutoff!(22),
    element_cutoff!(23),
    element_cutoff!(24),
    element_cutoff!(25),
    element_cutoff!(26),
    element_cutoff!(27),
    element_cutoff!(28),
    element_cutoff!(29),
    element_cutoff!(30),
    element_cutoff!(31),
    element_cutoff!(32),
    element_resonance!(1),
    element_resonance!(2),
    element_resonance!(3),
    element_resonance!(4),
    element_resonance!(5),
    element_resonance!(6),
    element_resonance!(7),
    element_resonance!(8),
    element_resonance!(9),
    element_resonance!(10),
    element_resonance!(11),
    element_resonance!(12),
    element_resonance!(13),
    element_resonance!(14),
    element_resonance!(15),
    element_resonance!(16),
    element_resonance!(17),
    element_resonance!(18),
    element_resonance!(19),
    element_resonance!(20),
    element_resonance!(21),
    element_resonance!(22),
    element_resonance!(23),
    element_resonance!(24),
    element_resonance!(25),
    element_resonance!(26),
    element_resonance!(27),
    element_resonance!(28),
    element_resonance!(29),
    element_resonance!(30),
    element_resonance!(31),
    element_resonance!(32),
    element_key_low!(1),
    element_key_low!(2),
    element_key_low!(3),
    element_key_low!(4),
    element_key_low!(5),
    element_key_low!(6),
    element_key_low!(7),
    element_key_low!(8),
    element_key_low!(9),
    element_key_low!(10),
    element_key_low!(11),
    element_key_low!(12),
    element_key_low!(13),
    element_key_low!(14),
    element_key_low!(15),
    element_key_low!(16),
    element_key_low!(17),
    element_key_low!(18),
    element_key_low!(19),
    element_key_low!(20),
    element_key_low!(21),
    element_key_low!(22),
    element_key_low!(23),
    element_key_low!(24),
    element_key_low!(25),
    element_key_low!(26),
    element_key_low!(27),
    element_key_low!(28),
    element_key_low!(29),
    element_key_low!(30),
    element_key_low!(31),
    element_key_low!(32),
    element_key_high!(1),
    element_key_high!(2),
    element_key_high!(3),
    element_key_high!(4),
    element_key_high!(5),
    element_key_high!(6),
    element_key_high!(7),
    element_key_high!(8),
    element_key_high!(9),
    element_key_high!(10),
    element_key_high!(11),
    element_key_high!(12),
    element_key_high!(13),
    element_key_high!(14),
    element_key_high!(15),
    element_key_high!(16),
    element_key_high!(17),
    element_key_high!(18),
    element_key_high!(19),
    element_key_high!(20),
    element_key_high!(21),
    element_key_high!(22),
    element_key_high!(23),
    element_key_high!(24),
    element_key_high!(25),
    element_key_high!(26),
    element_key_high!(27),
    element_key_high!(28),
    element_key_high!(29),
    element_key_high!(30),
    element_key_high!(31),
    element_key_high!(32),
    element_vel_low!(1),
    element_vel_low!(2),
    element_vel_low!(3),
    element_vel_low!(4),
    element_vel_low!(5),
    element_vel_low!(6),
    element_vel_low!(7),
    element_vel_low!(8),
    element_vel_low!(9),
    element_vel_low!(10),
    element_vel_low!(11),
    element_vel_low!(12),
    element_vel_low!(13),
    element_vel_low!(14),
    element_vel_low!(15),
    element_vel_low!(16),
    element_vel_low!(17),
    element_vel_low!(18),
    element_vel_low!(19),
    element_vel_low!(20),
    element_vel_low!(21),
    element_vel_low!(22),
    element_vel_low!(23),
    element_vel_low!(24),
    element_vel_low!(25),
    element_vel_low!(26),
    element_vel_low!(27),
    element_vel_low!(28),
    element_vel_low!(29),
    element_vel_low!(30),
    element_vel_low!(31),
    element_vel_low!(32),
    element_vel_high!(1),
    element_vel_high!(2),
    element_vel_high!(3),
    element_vel_high!(4),
    element_vel_high!(5),
    element_vel_high!(6),
    element_vel_high!(7),
    element_vel_high!(8),
    element_vel_high!(9),
    element_vel_high!(10),
    element_vel_high!(11),
    element_vel_high!(12),
    element_vel_high!(13),
    element_vel_high!(14),
    element_vel_high!(15),
    element_vel_high!(16),
    element_vel_high!(17),
    element_vel_high!(18),
    element_vel_high!(19),
    element_vel_high!(20),
    element_vel_high!(21),
    element_vel_high!(22),
    element_vel_high!(23),
    element_vel_high!(24),
    element_vel_high!(25),
    element_vel_high!(26),
    element_vel_high!(27),
    element_vel_high!(28),
    element_vel_high!(29),
    element_vel_high!(30),
    element_vel_high!(31),
    element_vel_high!(32),
]);

const fn numbered(mut list: [Param; SOUND_PARAMS]) -> [Param; SOUND_PARAMS] {
    let (mut i, mut id) = (0, 0);
    while i < SOUND_PARAMS {
        if id == SHEDS_ID || id == MODEL_ID {
            id += 1;
        }
        list[i].id = id;
        i += 1;
        id += 1;
    }
    list
}

/// The index of a sound's parameter.
pub fn index_of(id: u32) -> Option<usize> {
    if id == SHEDS_ID || id == MODEL_ID {
        return None;
    }
    let at = id as usize - usize::from(id > SHEDS_ID) - usize::from(id > MODEL_ID);
    (at < SOUND_PARAMS).then_some(at)
}

/// The defaults of a patch.
pub fn defaults() -> [f32; SOUND_PARAMS] {
    std::array::from_fn(|i| PARAMS[i].default as f32)
}

/// A number as the C++ streams took it in: nothing may follow it, leading blanks may precede it.
pub fn number(text: &str) -> Option<f64> {
    text.trim_start().parse().ok().filter(|x: &f64| x.is_finite())
}

/// The number a text starts with; what follows it (a unit) is ignored.
pub fn leading_number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let end = text.find(|c: char| !(c.is_ascii_digit() || "+-.eE".contains(c))).unwrap_or(text.len());
    (1..=end).rev().find_map(|n| number(&text[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_published_ones() {
        let id = |key: &str| PARAMS.iter().find(|p| p.key == key).map(|p| p.id);
        let published = [("level", 0), ("knob1", 3), ("cutoff", 14), ("bus", 25), ("element1_level", 27)];
        let later = [
            ("element32_level", 58),
            ("feg_attack", 59),
            ("feg_release", 64),
            ("part_cutoff", 66),
            ("motion4", 74),
            ("follower1", 75),
            ("follower16", 90),
            ("foot_switch", 91),
            ("ad_follower", 92),
            ("master_follower", 93),
            ("element1_on", 94),
            ("element32_on", 125),
            ("element1_pan", 126),
            ("element32_pan", 157),
            ("element1_coarse", 158),
            ("element32_coarse", 189),
            ("element1_fine", 190),
            ("element32_fine", 221),
            ("element1_cutoff", 222),
            ("element32_cutoff", 253),
            ("element1_resonance", 254),
            ("element32_resonance", 285),
            ("element1_key_low", 286),
            ("element32_key_low", 317),
            ("element1_key_high", 318),
            ("element32_key_high", 349),
            ("element1_vel_low", 350),
            ("element32_vel_low", 381),
            ("element1_vel_high", 382),
            ("element32_vel_high", 413),
        ];
        for (key, n) in published.into_iter().chain(later) {
            assert_eq!(id(key), Some(n), "{key}");
        }
        assert!(PARAMS.iter().enumerate().all(|(i, p)| index_of(p.id) == Some(i)));
        assert!([SHEDS_ID, MODEL_ID, 414, u32::MAX].iter().all(|&id| index_of(id).is_none()));
        assert_eq!((PARAMS[BUS].key, PARAMS[26].key), ("bus", "element1_level"));
        assert!(PARAMS
            .iter()
            .enumerate()
            .all(|(i, p)| PART_OFFSETS.contains(&i) == matches!(p.target, Target::Part(_))));
    }

    #[test]
    fn numbers_in_text() {
        assert_eq!(leading_number(" -3.5e1 dB"), Some(-35.0));
        assert_eq!(leading_number("12e"), Some(12.0));
        assert_eq!([leading_number("dB"), leading_number(""), number("1 x"), number("inf")], [None; 4]);
    }
}
