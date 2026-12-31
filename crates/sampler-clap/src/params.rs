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

pub const POLYPHONY: usize = 2;
/// The first of the eight knobs, which start at the sound's stored values.
pub const KNOB1: usize = 3;
pub const BUS: usize = 25;
/// The part offsets: saved by key, only when not 0.
pub const PART_OFFSETS: std::ops::Range<usize> = 64..69;
/// The values a state lists by position. What comes after is saved by key or, the motion lanes, envelope followers
/// and foot switch, not at all: they are performance controls or signals the host makes, 0 when off or silent.
pub const LISTED: usize = PART_OFFSETS.start;
pub const SOUND_PARAMS: usize = 92;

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
        ];
        for (key, n) in published.into_iter().chain(later) {
            assert_eq!(id(key), Some(n), "{key}");
        }
        assert!(PARAMS.iter().enumerate().all(|(i, p)| index_of(p.id) == Some(i)));
        assert!([SHEDS_ID, MODEL_ID, 94, u32::MAX].iter().all(|&id| index_of(id).is_none()));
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
