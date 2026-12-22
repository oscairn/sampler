// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a sound asks for that the engine does not reproduce by a measured law: reported, never approximated in silence
//! (docs/coverage.md, which a test holds to this report).
use alloc::vec::Vec;

use crate::boxes::{self, Curve};
use crate::lfo;
use crate::params::{Param, Part, BOXES, KEY_BOXES};
use crate::plan::Filter;
use crate::sound::SoundData;
use crate::MAX_LAYERS;

/// What a gap is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Regions,
    /// A part parameter, by index.
    Part(usize),
    /// An element's parameter.
    Element(usize, Param),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    pub place: Place,
    pub why: &'static str,
}

/// The most regions a note may start.
fn most_layers(d: &SoundData) -> usize {
    let mut most = 0;
    for key in 0..128 {
        for velocity in 1..128 {
            most = most.max(d.regions.iter().filter(|r| r.covers(key, velocity)).count());
        }
        if most > MAX_LAYERS {
            break;
        }
    }
    most
}

/// Every value of the sound the engine does not reproduce.
pub fn gaps(d: &SoundData) -> Vec<Gap> {
    let mut out = Vec::new();
    let mut add = |place, why| out.push(Gap { place, why });
    if most_layers(d) > MAX_LAYERS {
        add(Place::Regions, "a note starts more regions than a note may (the rest do not sound)");
    }
    // The controller boxes' destinations, sources and curves measured; the foot switch and the envelope followers are
    // not built, and a host-owned destination is the host's to move.
    let mut slot_moves = [false; 3]; // a box on a part LFO slot's depth makes it move
    for k in 0..BOXES {
        let b = d.part.controller_box(k);
        let source = b.source.unwrap_or(0);
        if b.dest == 0 || b.ratio == 0 {
            continue;
        }
        if let 57..=59 = b.dest {
            slot_moves[b.dest as usize - 57] = true;
        }
        if boxes::Dest::of(b.dest).is_none() {
            add(
                Place::Part(b.at + 1),
                if boxes::host_dest(b.dest) {
                    "a controller box on an effect, send, volume, arpeggio or motion sequence parameter (the host's, not \
                     the engine's)"
                } else {
                    "a controller box destination this engine does not move"
                },
            );
        } else if !boxes::source_built(source) {
            add(
                Place::Part(b.at),
                if (22..=39).contains(&source) {
                    "a controller box source only the host can make (an envelope follower)"
                } else {
                    "a controller box source not built (the foot switch, or a number the reference has no source for)"
                },
            );
        } else if Curve::of(b.bank, b.curve, b.params[0], b.params[1]).is_none() {
            add(Place::Part(b.at + 5), "a controller box curve not measured");
        }
    }
    for k in 0..KEY_BOXES {
        let b = d.part.key_box(k);
        if b.dest == 0 || b.ratio == 0 {
            continue;
        }
        if boxes::key_dest(b.dest).is_none() {
            add(Place::Part(b.at), "a key controller set destination this engine does not move");
        } else if Curve::of(b.bank, b.curve, b.params[0], b.params[1]).is_none() {
            add(Place::Part(b.at + 4), "a key controller set curve not measured");
        }
    }
    if d.part[Part::TuningScale] > 12 {
        add(Place::Part(Part::TuningScale as usize), "user and library micro tuning tables are not built");
    }
    for (k, moves) in slot_moves.into_iter().enumerate() {
        let dest = d.part.after(Part::LfoDst1, 2 * k);
        if (d.part.after(Part::LfoDepth1, 2 * k) == 0 && !moves) || lfo::Dest::of(dest).is_some() {
            continue;
        }
        add(
            Place::Part(Part::LfoDst1 as usize + 2 * k),
            if lfo::host_dest(dest) {
                "a part LFO slot on an insertion effect's parameter (the host's, not the engine's)"
            } else {
                "a part LFO destination this engine does not move"
            },
        );
    }
    for (i, e) in d.elements.iter().enumerate() {
        if e[Param::KeyOutput] != 0 {
            add(Place::Element(i, Param::KeyOutput), "a drum key's output select is not built");
        }
        if Filter::of(e.get(Param::FilType)).is_none() {
            add(Place::Element(i, Param::FilType), "an unsupported filter type");
        }
        if e[Param::ElfoMode] == 1 {
            add(Place::Element(i, Param::ElfoMode), "the element LFO's own settings (settings mode) are not built");
        }
    }
    out
}
