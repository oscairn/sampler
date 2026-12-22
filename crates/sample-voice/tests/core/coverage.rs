// SPDX-License-Identifier: AGPL-3.0-or-later
//! The coverage report.
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::{Param, Part, PARAMS, PARTS};
use oscairn_sample_voice::SoundData;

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
    // Controller box destinations 52, 53, 54, 56, 57, 58, 59, 61, 63, 66 are covered; so is source 18 (a motion sequence lane);
    // source 22 (an envelope follower) stays reported
    for dst in [52, 53, 54, 56, 57, 58, 59, 61, 63, 66] {
        d.part[Part::Box1Src] = 1;
        d.part[Part::Box1Dst] = dst;
        d.part[Part::Box1Ratio] = 32;
        assert!(gaps(&d).is_empty());
    }
    d.part[Part::Box1Src] = 18;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Src] = 22;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box1Src as usize));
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
