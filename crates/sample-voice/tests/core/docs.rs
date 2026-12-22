// SPDX-License-Identifier: AGPL-3.0-or-later
//! The documents that a test holds to the code.
use oscairn_sample_voice::params::{PARAMS, PARTS};

struct Row {
    index: i64,
    id: String,
    lo: i64,
    hi: i64,
    def: i64,
}

// docs/sound-parameters.md agrees with the parameter tables: every PARAMS and PARTS entry
// has a row in the right table at the right position with the same index, id, lo, hi and default; each
// table has exactly PARAM_COUNT / PART_COUNT rows and no other row. The meaning column is not checked.
#[test]
fn sound_parameters_doc() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/sound-parameters.md")).unwrap();
    let (mut element_rows, mut part_rows): (Vec<Row>, Vec<Row>) = (Vec::new(), Vec::new());
    let mut table: Option<bool> = None; // Some(part)
    for line in doc.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            table = match h {
                "Element parameters" => Some(false),
                "Part parameters" => Some(true),
                _ => None,
            };
            continue;
        }
        let Some(part) = table else { continue };
        if !line.starts_with("| ") {
            continue;
        }
        // cells: | index | id | range | default | meaning | (cells[0] is empty, the line starts with '|')
        let cells: Vec<&str> = line.split('|').collect();
        if cells.len() < 6 {
            continue;
        }
        let idx = cells[1].trim_matches([' ', '\t']);
        if idx == "index" || idx.chars().all(|c| c == '-') {
            continue; // the header row, the separator row
        }
        let Ok(index) = idx.parse::<i64>() else { continue }; // not a number: not a row
        let id = cells[2].replace('`', "").trim_matches([' ', '\t']).to_string();
        let range = cells[3].trim_matches([' ', '\t']);
        let Some((lo, hi)) = range.split_once("..") else { continue };
        let (Ok(lo), Ok(hi)) = (lo.parse::<i64>(), hi.parse::<i64>()) else { continue };
        let Ok(def) = cells[4].trim_matches([' ', '\t']).parse::<i64>() else { continue };
        (if part { &mut part_rows } else { &mut element_rows }).push(Row { index, id, lo, hi, def });
    }
    let mut bad = Vec::new();
    for part in [false, true] {
        let rows = if part { &part_rows } else { &element_rows };
        let defs = if part { PARTS.as_slice() } else { PARAMS.as_slice() };
        if rows.len() != defs.len() {
            bad.push(format!(
                "docs/sound-parameters.md: the {} table has {} rows, want {}",
                if part { "part" } else { "element" },
                rows.len(),
                defs.len()
            ));
        }
        for (i, (r, def)) in rows.iter().zip(defs).enumerate() {
            if r.index != i as i64
                || r.id != def.id
                || r.lo != i64::from(def.lo)
                || r.hi != i64::from(def.hi)
                || r.def != i64::from(def.default)
            {
                bad.push(format!(
                    "docs/sound-parameters.md: {} row {i} is | {} | {} | {}..{} | {} |, want | {i} | {} | {}..{} | {} |",
                    if part { "part" } else { "element" },
                    r.index,
                    r.id,
                    r.lo,
                    r.hi,
                    r.def,
                    def.id,
                    def.lo,
                    def.hi,
                    def.default
                ));
            }
        }
    }
    crate::rig::none(&bad);
}
