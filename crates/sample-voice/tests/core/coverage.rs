// SPDX-License-Identifier: AGPL-3.0-or-later
//! The coverage report.
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::{Param, Part, PARAMS, PARTS};
use oscairn_sample_voice::{SoundData, MAX_LAYERS};

use crate::format::PAD;

#[test]
fn coverage() {
    let mut d = SoundData::from_text(PAD.as_bytes()).unwrap();
    assert!(gaps(&d).is_empty()); // the pads use only what the core covers
    d.elements[0][Param::FilType] = 12; // two notch sections: now covered
    d.elements[0][Param::ElfoMode] = 1;
    d.regions[1].looped = None; // a one-shot region: covered
    d.elements[0][Param::TriggerMode] = 2; // key off: covered
    d.elements[0][Param::EqType] = 2; // Boost6: a flat +6.02 dB
    d.elements[0][Param::HalfDamper] = 1;
    d.elements[0][Param::ElementConnection] = 2; // to insertion B: the thru level (measured), covered
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Element(0, Param::ElfoMode));
    d.elements[0][Param::TriggerMode] = 1; // legato: covered in a poly part (it never plays) and in a mono one
    d.elements[0][Param::EqType] = 0;
    d.elements[0][Param::EqGain2] = 70; // a 2-band EQ with gain: covered
    assert_eq!(gaps(&d).len(), 1);
    d.part[Part::Mono] = 1;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Element(0, Param::ElfoMode)); // mono mode is covered
    for ft in 0..=21 {
        // all filter types 0-21 covered (including dual Distance)
        d.elements[0][Param::FilType] = ft;
        d.elements[0][Param::FilDistance] = 32;
        let g = gaps(&d);
        assert!(g.len() == 1 && g[0].place == Place::Element(0, Param::ElfoMode));
    }
    d.elements[0][Param::ElfoMode] = 0;
    // Part LFO synth-internal destinations 64-69 and depth ratios are covered; host-owned insertion FX (e.g. 0) stay reported
    for dst in 64..=69 {
        d.part[Part::LfoDst1] = dst;
        d.part[Part::LfoDepth1] = 32;
        d.elements[0][Param::PlfoRatio1] = 64;
        assert!(gaps(&d).is_empty());
    }
    d.part[Part::LfoDst1] = 0;
    d.part[Part::LfoDepth1] = 32;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::LfoDst1 as usize));
    d.part[Part::LfoDst1] = 65;
    d.part[Part::LfoDst2] = 65;
    d.part[Part::LfoDst3] = 65;
    d.part[Part::LfoDepth1] = 0;
    // Controller box destinations 52, 53, 54, 56, 57, 58, 59, 61, 63, 66 are covered; so are sources 18-21 (motion
    // sequence lanes) and 22-37 (envelope followers 1-16); source 38 (A/D envelope follower) stays reported
    for dst in [52, 53, 54, 56, 57, 58, 59, 61, 63, 66] {
        d.part[Part::Box1Src] = 1;
        d.part[Part::Box1Dst] = dst;
        d.part[Part::Box1Ratio] = 32;
        assert!(gaps(&d).is_empty());
    }
    d.part[Part::Box1Src] = 18;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Src] = 22;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Src] = 37;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Src] = 38;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box1Src as usize));
}

// Part LFO destinations 0-69, on every slot, and controller box destinations 1-87 and 377-400 are each played or reported as
// the host's; the numbers skipped in those ranges are the reference's reserved ones.
#[test]
fn destinations_are_played_or_the_hosts() {
    let base = SoundData::from_text(PAD.as_bytes()).unwrap();
    let check = |d: &SoundData, at: usize, host: bool, what: &str| {
        let g = gaps(d);
        if host {
            assert!(g.len() == 1 && g[0].place == Place::Part(at) && g[0].why.contains("the host's"), "{what}: {g:?}");
        } else {
            assert!(g.is_empty(), "{what}: {g:?}");
        }
    };
    for slot in 0..3 {
        let at = Part::LfoDst1 as usize + 2 * slot;
        for dst in (0..=23).chain(32..=55).chain(64..=69) {
            let mut d = base.clone();
            d.part.0[at] = dst;
            d.part.0[Part::LfoDepth1 as usize + 2 * slot] = 32;
            check(&d, at, dst < 64, &format!("part LFO slot {} on {dst}", slot + 1));
        }
    }
    let mut base = base;
    for slot in 0..3 {
        base.part.0[Part::LfoDst1 as usize + 2 * slot] = 65; // a box on a slot's depth (57-59) makes the slot move
    }
    for dst in (1..=48).chain(50..=87).chain(377..=400) {
        let mut d = base.clone();
        d.part[Part::Box1Src] = 1;
        d.part[Part::Box1Dst] = dst;
        d.part[Part::Box1Ratio] = 32;
        let host = matches!(dst, 1..=51 | 55 | 377..=400);
        check(&d, Part::Box1Dst as usize, host, &format!("box on {dst}"));
    }
}

// The layer limit counts what a note can start: of a group's cycle elements one plays a note, and one of its random
// elements, so only the other elements' regions add up.
#[test]
fn layer_limit_counts_what_a_note_starts() {
    let sound = |n: usize, element: &str| {
        let mut t = String::from("oscairn-sampler-sound/0\nsample s\n");
        for e in 0..n {
            t += &format!("element {element}\nregion key=0-127 root=60 element={e} sample=0\n");
        }
        SoundData::from_text(t.as_bytes()).unwrap()
    };
    let over = |d: &SoundData| gaps(d).iter().any(|g| g.place == Place::Regions);
    assert!(!over(&sound(MAX_LAYERS, "")));
    assert!(over(&sound(MAX_LAYERS + 1, "")));
    assert!(!over(&sound(MAX_LAYERS + 1, "xa_control=3"))); // a cycle: one a note
    assert!(!over(&sound(MAX_LAYERS + 1, "xa_control=4"))); // random: one a note

    // one element more than the limit; turns: the (element, mode, group) of those that take turns
    let with = |turns: &[(usize, i16, i16)]| {
        let mut d = sound(MAX_LAYERS + 1, "");
        for &(e, mode, group) in turns {
            d.elements[e][Param::TriggerMode] = mode;
            d.elements[e][Param::ElementGroup] = group;
        }
        over(&d)
    };
    assert!(with(&[(0, 4, 1)])); // the others fill the limit, and the random one
    assert!(!with(&[(0, 4, 1), (1, 4, 1)])); // two random elements of a group: one of them
    assert!(with(&[(0, 4, 1), (1, 4, 2)])); // of two groups: both
    assert!(with(&[(0, 4, 1), (1, 3, 1)])); // a cycle element beside a random one: both
}

// docs/coverage.md agrees with gaps(): every parameter id is named in a row of the element or
// part table; the ids of a row whose "implemented" column starts with "yes" are never reported, at any
// value, with the filter thru, type 0 or type 4; those of a row starting with "no" are reported at
// every value but the default in one of those settings. (Rows starting otherwise are partial.)
#[test]
fn coverage_table() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/coverage.md")).unwrap();
    struct Row {
        part: bool,
        status: char, // y, n, p
        ids: Vec<String>,
    }
    let mut rows = Vec::new();
    let mut table = "";
    for line in doc.lines() {
        if let Some(t) = line.strip_prefix("## ") {
            table = t;
            continue;
        }
        if !matches!(table, "Element" | "Part") || !line.starts_with("| ") || line.starts_with("| parameter") {
            continue;
        }
        // the implemented column: the third cell of the element table, the second of the part table
        let mut cells = line.split('|').skip(if table == "Element" { 3 } else { 2 });
        let Some(cell) = cells.next() else { continue };
        let cell = cell.trim_start_matches(' ');
        let status = if cell.starts_with("yes") {
            'y'
        } else if cell.starts_with("no") {
            'n'
        } else {
            'p'
        };
        let ids = cell.split('`').skip(1).step_by(2).map(|id| id.split('=').next().unwrap().to_string()).collect();
        rows.push(Row { part: table == "Part", status, ids });
    }
    let names = |pat: &str, id: &str| pat.strip_suffix('*').map_or(pat == id, |p| id.starts_with(p));
    let d = SoundData::from_text(b"oscairn-sampler-sound/0\nsample s\nelement\nregion element=0 sample=0\n").unwrap();
    for part in [false, true] {
        let defs = if part { PARTS.as_slice() } else { PARAMS.as_slice() };
        for (i, def) in defs.iter().enumerate() {
            let mut status = None;
            for r in rows.iter().filter(|r| r.part == part) {
                if r.ids.iter().any(|id| names(id, def.id)) {
                    status = Some(if status.is_none_or(|s| s == r.status) { r.status } else { 'p' });
                }
            }
            let status = status.unwrap_or_else(|| panic!("docs/coverage.md names no row for `{}`", def.id));
            if status == 'p' {
                continue;
            }
            for v in def.lo..=def.hi {
                if v == def.default {
                    continue;
                }
                let mut reported = false;
                for ty in [18, 0, 4] {
                    let mut x = d.clone();
                    x.elements[0][Param::FilType] = ty;
                    if part {
                        x.part.0[i] = v;
                    } else {
                        x.elements[0].0[i] = v;
                    }
                    reported |= !gaps(&x).is_empty();
                }
                assert!(
                    reported == (status == 'n'),
                    "docs/coverage.md says {} for `{}`, gaps() {} value {v}",
                    if status == 'y' { "yes" } else { "no" },
                    def.id,
                    if reported { "reports" } else { "accepts" }
                );
            }
        }
    }
}
