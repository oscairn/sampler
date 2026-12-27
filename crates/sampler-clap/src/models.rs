// SPDX-License-Identifier: AGPL-3.0-or-later
//! The engine models installed as library items (docs/models.md, docs/model.schema.json): a folder
//! `<Name>.osampler-model` with a `model.json`. The file is untrusted: its format, version, fields, types and ranges are
//! all checked before the engine sees it. A setting it leaves out keeps Oscairn's own.
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use oscairn_sample_voice::{KnotTable, Model};
use serde_json::{Map, Value};

pub const FORMAT: &str = "org.oscairn.sampler.model";
pub const VERSION: u32 = 1;
/// The picker that chooses one (oscairn.item-choice).
pub const PICKER: &str = "model";
const FOLDER_SUFFIX: &str = ".osampler-model";
const FILE: &str = "model.json";
const MAX_FILE_BYTES: u64 = 1 << 20;
/// Models an instance knows, the built-in one included.
pub const MOST: usize = 64;

pub const BUILT_IN_NAME: &str = "Oscairn";
/// The ids of the built-in model, by age.
const BUILT_IN: [&str; 6] =
    ["org.oscairn.sampler.oscairn", "oscairn", "org.oscairn.sampler.neutral", "neutral", "0", ""];

#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// Empty for the built-in model.
    pub id: String,
    pub name: String,
    /// The item's, when the host gave it.
    pub sha256: String,
    pub model: Model,
}

impl Entry {
    fn built_in() -> Self {
        Self { name: BUILT_IN_NAME.into(), ..Self::default() }
    }
}

pub fn is_built_in(id: &str) -> bool {
    BUILT_IN.contains(&id)
}
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}
pub fn valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// The settings that are numbers, with their ranges.
type Setting = (&'static str, f64, f64, fn(&mut Model) -> &mut f32);
const SETTINGS: [Setting; 14] = [
    ("output_gain_db", -24.0, 24.0, |m| &mut m.output_gain_db),
    ("thru_element_db", -24.0, 0.0, |m| &mut m.thru_element_db),
    ("amp_floor_db", -120.0, -40.0, |m| &mut m.amp_floor_db),
    ("release_end_db", -120.0, -40.0, |m| &mut m.release_end_db),
    ("single_retrigger_seconds_per_60db", 0.001, 1.0, |m| &mut m.single_retrigger_seconds_per_60db),
    ("attack_scale", 0.1, 10.0, |m| &mut m.attack_scale),
    ("decay_scale", 0.1, 10.0, |m| &mut m.decay_scale),
    ("release_scale", 0.1, 10.0, |m| &mut m.release_scale),
    ("filter_top_hz", 1000.0, 9000.0, |m| &mut m.filter_top_hz),
    ("cutoff_offset_cents", -2400.0, 2400.0, |m| &mut m.cutoff_offset_cents),
    ("resonance_scale", 0.25, 4.0, |m| &mut m.resonance_scale),
    ("elfo_hz", 0.1, 50.0, |m| &mut m.element_lfo_hz),
    ("part_lfo_lag_seconds", 0.0, 0.5, |m| &mut m.part_lfo_lag_seconds),
    ("glide_tick_seconds", 0.001, 0.1, |m| &mut m.glide_tick_seconds),
];

type TableSetting = (&'static str, f64, f64, f64, f64, fn(&mut Model) -> &mut KnotTable);
const TABLES: [TableSetting; 6] = [
    ("filter_cutoff_knots", 0.0, 1023.0, 5.0, 24000.0, |m| &mut m.filter_cutoff_knots),
    ("filter_res_knots", 0.0, 127.0, 0.02, 4.0, |m| &mut m.filter_res_knots),
    ("env_time_knots", 0.0, 127.0, 0.0, 120.0, |m| &mut m.env_time_knots),
    ("vel_curve_knots", 1.0, 127.0, 0.0, 2.0, |m| &mut m.vel_curve_knots),
    ("pan_law_knots", 0.0, 127.0, 0.0, 2.0, |m| &mut m.pan_law_knots),
    ("lfo_rate_knots", 0.0, 127.0, 0.0, 100.0, |m| &mut m.lfo_rate_knots),
];

fn parse_knots(key: &str, v: &Value, x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> Result<KnotTable, String> {
    let arr = v.as_array().ok_or_else(|| format!("`{key}` is not an array"))?;
    if !(2..=oscairn_sample_voice::model::MAX_KNOTS).contains(&arr.len()) {
        return Err(format!("`{key}` must have 2 to {} knots", oscairn_sample_voice::model::MAX_KNOTS));
    }
    let mut pairs = [(0.0f32, 0.0f32); oscairn_sample_voice::model::MAX_KNOTS];
    let mut prev_x = f64::NEG_INFINITY;
    for (i, item) in arr.iter().enumerate() {
        let pair = item.as_array().filter(|p| p.len() == 2).ok_or_else(|| format!("`{key}[{i}]` must be [x, y]"))?;
        let x = pair[0].as_f64().ok_or_else(|| format!("`{key}[{i}][0]` is not a finite number"))?;
        let y = pair[1].as_f64().ok_or_else(|| format!("`{key}[{i}][1]` is not a finite number"))?;
        if !(x_min..=x_max).contains(&x) {
            return Err(format!("`{key}[{i}][0]` is {x}: {x_min} to {x_max}"));
        }
        if !(y_min..=y_max).contains(&y) {
            return Err(format!("`{key}[{i}][1]` is {y}: {y_min} to {y_max}"));
        }
        if x <= prev_x {
            return Err(format!("`{key}` x values must be strictly increasing"));
        }
        prev_x = x;
        pairs[i] = (x as f32, y as f32);
    }
    Ok(KnotTable::from_pairs(&pairs[..arr.len()]))
}

fn known(fields: &Map<String, Value>, place: &str, allowed: impl Fn(&str) -> bool) -> Result<(), String> {
    fields.keys().find(|k| !allowed(k)).map_or(Ok(()), |k| Err(format!("unknown field `{place}{k}`")))
}

fn text<'a>(info: &'a Map<String, Value>, key: &str, most: usize) -> Result<&'a str, String> {
    let s = info.get(key).ok_or_else(|| format!("no `info.{key}`"))?;
    let s = s.as_str().ok_or_else(|| format!("`info.{key}` is not a string"))?;
    if s.is_empty() || s.len() > most {
        return Err(format!("`info.{key}` must be 1 to {most} bytes"));
    }
    Ok(s)
}

fn parse(json: &[u8]) -> Result<Entry, String> {
    let root: Value = serde_json::from_slice(json).map_err(|e| format!("not valid JSON: {e}"))?;
    let root = root.as_object().ok_or("not a JSON object")?;
    let others = ["format", "version", "info", "polarity"];
    known(root, "", |k| others.contains(&k) || SETTINGS.iter().any(|s| s.0 == k) || TABLES.iter().any(|t| t.0 == k))?;
    match root.get("format") {
        None => return Err(format!("no `format`: a sampler model says \"format\": \"{FORMAT}\"")),
        Some(f) if f != FORMAT => return Err(format!("`format` is not \"{FORMAT}\": not a sampler model")),
        _ => {}
    }
    let version = root.get("version").ok_or("no `version`")?;
    if version.as_u64() != Some(u64::from(VERSION)) {
        return Err(format!("unsupported `version`: this sampler reads version {VERSION}"));
    }
    let info = root.get("info").and_then(Value::as_object).ok_or("missing or invalid `info` object")?;
    let strings = ["description", "color", "revision", "parent", "hash"];
    known(info, "info.", |k| ["id", "name", "tags", "origin"].contains(&k) || strings.contains(&k))?;
    let id = text(info, "id", 64)?;
    if !valid_id(id) {
        return Err(format!("`info.id` \"{id}\" has a character other than A-Z, a-z, 0-9, '.', '-' and '_'"));
    }
    let name = text(info, "name", 256)?;
    if name.bytes().any(|c| c.is_ascii_control()) {
        return Err("`info.name` has a control character".into());
    }
    if let Some(k) = strings.iter().find(|k| info.get(**k).is_some_and(|v| !v.is_string())) {
        return Err(format!("`info.{k}` is not a string"));
    }
    match info.get("tags") {
        None => {}
        Some(Value::Array(tags)) if tags.iter().all(Value::is_string) => {}
        Some(Value::Array(_)) => return Err("`info.tags` entry is not a string".into()),
        Some(_) => return Err("`info.tags` is not an array".into()),
    }
    if info.get("origin").is_some_and(|v| !v.is_null() && !v.is_object()) {
        return Err("`info.origin` must be null or an object".into());
    }
    let mut model = Model::default();
    match root.get("polarity").map(Value::as_str) {
        None | Some(Some("normal")) => {}
        Some(Some("inverted")) => model.inverted = true,
        Some(_) => return Err("`polarity` must be \"normal\" or \"inverted\"".into()),
    }
    for (key, min, max, setting) in SETTINGS {
        let Some(v) = root.get(key) else { continue };
        let v = v.as_f64().ok_or_else(|| format!("`{key}` is not a finite number"))?;
        if !(min..=max).contains(&v) {
            return Err(format!("`{key}` is {v}: {min} to {max}"));
        }
        *setting(&mut model) = v as f32;
    }
    for (key, x_min, x_max, y_min, y_max, setting) in TABLES {
        let Some(v) = root.get(key) else { continue };
        *setting(&mut model) = parse_knots(key, v, x_min, x_max, y_min, y_max)?;
    }
    Ok(Entry { id: id.into(), name: name.into(), sha256: String::new(), model })
}

/// The model in a file; an error names the file.
pub fn read(path: &Path) -> Result<Entry, String> {
    let shown = path.display();
    let mut json = Vec::new();
    let file = File::open(path).map_err(|_| format!("{shown}: cannot open file"))?;
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut json).map_err(|_| format!("{shown}: cannot read file"))?;
    if json.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{shown}: larger than {MAX_FILE_BYTES} bytes"));
    }
    parse(&json).map_err(|why| format!("{shown}: {why}"))
}

/// The model in a library item's file, when it is the item the host says.
pub fn read_item(path: &Path, id: &str, sha256: &str) -> Result<Entry, String> {
    let m = read(path)?;
    if m.id != id {
        return Err(format!("{}: its id is {}, expected {id}", path.display(), m.id));
    }
    Ok(Entry { sha256: sha256.into(), ..m })
}

/// The models an instance knows: the built-in one first.
pub struct Models(Vec<Entry>);

impl Default for Models {
    fn default() -> Self {
        Self(vec![Entry::built_in()])
    }
}

impl Models {
    /// Those of a host's library items, `(id, sha256, path)` each, sorted by id. Adds to `refused` why a file was refused.
    pub fn from_items(items: impl Iterator<Item = (String, String, PathBuf)>, refused: &mut Vec<String>) -> Self {
        let mut found: Vec<Entry> = Vec::new();
        for (id, sha256, path) in items.filter(|(id, ..)| !is_built_in(id)) {
            if found.len() + 1 == MOST {
                break;
            }
            match read_item(&path, &id, &sha256) {
                Err(why) => refused.push(why),
                Ok(m) if found.iter().any(|f| (&f.id, &f.sha256) == (&m.id, &m.sha256)) => {}
                Ok(m) => found.push(m),
            }
        }
        Self::sorted(found)
    }

    /// Those in a folder of items: for a host without library items. Of two with one id the first folder's is kept.
    pub fn from_folder(folder: &Path, refused: &mut Vec<String>) -> Self {
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|item| {
                item.file_name().to_string_lossy().strip_suffix(FOLDER_SUFFIX).is_some_and(|n| !n.is_empty())
            })
            .map(|item| item.path().join(FILE))
            .filter(|file| file.is_file())
            .collect();
        files.sort();
        let mut found: Vec<Entry> = Vec::new();
        for file in files {
            let shown = file.display();
            if found.len() + 1 == MOST {
                refused.push(format!("{shown}: more than {MOST} models; this one and any after it are left out"));
                break;
            }
            match read(&file) {
                Err(why) => refused.push(why),
                Ok(m) if is_built_in(&m.id) || found.iter().any(|f| f.id == m.id) => {
                    refused.push(format!("{shown}: id {} is already another model's; the first one is kept", m.id));
                }
                Ok(m) => found.push(m),
            }
        }
        Self::sorted(found)
    }

    fn sorted(mut found: Vec<Entry>) -> Self {
        found.sort_by(|a, b| (&a.id, &a.sha256).cmp(&(&b.id, &b.sha256)));
        found.insert(0, Entry::built_in());
        Self(found)
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }
    pub fn get(&self, index: usize) -> Option<&Entry> {
        self.0.get(index)
    }

    /// By id: the one with the hash too when there is one.
    pub fn find(&self, id: &str, sha256: &str) -> Option<usize> {
        if is_built_in(id) {
            return Some(0);
        }
        let exact = self.0.iter().position(|m| m.id == id && !sha256.is_empty() && m.sha256 == sha256);
        exact.or_else(|| self.0.iter().position(|m| m.id == id))
    }

    /// By number.
    pub fn numbered(&self, x: f64) -> Option<usize> {
        (x >= 0.0 && x.fract() == 0.0 && x < self.0.len() as f64).then_some(x as usize)
    }

    /// By what a user may type: a name, an id or a number.
    pub fn named(&self, text: &str) -> Option<usize> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let is = |name: &str| name.eq_ignore_ascii_case(text);
        if is(BUILT_IN_NAME) || is("Neutral") || BUILT_IN.contains(&text) {
            return Some(0);
        }
        let known = self.0.iter().position(|m| is(&m.name) || m.id == text);
        known.or_else(|| self.numbered(crate::params::number(text)?))
    }

    /// Keeps a model read again or newly chosen; its number, 0 when there is no room for another.
    pub fn keep(&mut self, m: &Entry) -> usize {
        match self.find(&m.id, &m.sha256) {
            Some(k) if k > 0 => {
                self.0[k] = m.clone();
                k
            }
            _ if self.0.len() < MOST => {
                self.0.push(m.clone());
                self.0.len() - 1
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(extra: &str) -> String {
        format!(r#"{{"format":"{FORMAT}","version":1,"info":{{"id":"a.b","name":"A"}}{extra}}}"#)
    }

    #[test]
    fn a_model_file_is_checked() {
        let m = parse(with(r#","attack_scale":2,"polarity":"inverted""#).as_bytes()).unwrap();
        assert_eq!(m.model, Model { attack_scale: 2.0, inverted: true, ..Model::default() });
        for (json, why) in [
            (with(r#","attack":2"#), "unknown field `attack`"),
            (with(r#","attack_scale":"2""#), "`attack_scale` is not a finite number"),
            (with(r#","attack_scale":11"#), "`attack_scale` is 11: 0.1 to 10"),
            (with(r#","polarity":1"#), "`polarity` must be \"normal\" or \"inverted\""),
            (with("").replace("\"A\"", "\"\""), "`info.name` must be 1 to 256 bytes"),
            (
                with("").replace("a.b", "a b"),
                "`info.id` \"a b\" has a character other than A-Z, a-z, 0-9, '.', '-' and '_'",
            ),
            (with("").replace(":1,", ":1.0,"), "unsupported `version`: this sampler reads version 1"),
            (
                with("").replace("sampler.model", "x"),
                "`format` is not \"org.oscairn.sampler.model\": not a sampler model",
            ),
            (with(r#","filter_cutoff_knots":[[0,20]]"#), "`filter_cutoff_knots` must have 2 to 16 knots"),
            (
                with(r#","filter_cutoff_knots":[[500,1000],[500,2000]]"#),
                "`filter_cutoff_knots` x values must be strictly increasing",
            ),
        ] {
            assert_eq!(parse(json.as_bytes()).unwrap_err(), why);
        }
    }

    #[test]
    fn roland_zencore_model_file_loads_with_tables() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../Models-Roland/Roland ZEN-Core.osampler-model/model.json"
        ));
        let entry = read(path).expect("Roland ZEN-Core model.json should parse cleanly");
        assert_eq!(entry.id, "org.oscairn.sampler.roland-zencore");
        assert_eq!(entry.name, "Roland ZEN-Core");
        assert!(!entry.model.filter_cutoff_knots.is_empty());
        assert!(!entry.model.filter_res_knots.is_empty());
        assert!(!entry.model.env_time_knots.is_empty());
        assert!(!entry.model.vel_curve_knots.is_empty());
        assert!(!entry.model.pan_law_knots.is_empty());
        assert!(!entry.model.lfo_rate_knots.is_empty());
    }
}
