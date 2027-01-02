// SPDX-License-Identifier: AGPL-3.0-or-later
//! The text of states, snapshots and patches (docs/state.md): a sound's values by position, its base (a library and a
//! folder), its blob in base64 (`-`: no sound), then what differs from its default by key. Reading here checks the form;
//! the sounds are built from it in [`crate::sound`].
use std::fmt::Write as _;

use oscairn_sample_voice::SoundData;

use crate::models;
use crate::params::{self, ELEMENT_EDITS, LISTED, PARAMS, PART_OFFSETS, SOUND_PARAMS};
use crate::CONTEXTS;

/// The largest state read: eight sounds' blobs in base64.
pub const MAX_BYTES: usize = 1 << 22;

const STATE: &str = "oscairn-sampler-state 6";
const SNAPSHOT: &str = "oscairn-sampler-contexts/6";
const BLOB: &str = "oscairn-sampler-blob/0";

/// The values listed by each earlier state version: before the envelope times, the filter envelope's destinations, the
/// element levels, the bus, and the knobs. The later ones start at their defaults.
const EARLIER_STATES: [(&str, usize); 5] = [
    ("oscairn-sampler-state 5", LISTED - 4),
    ("oscairn-sampler-state 4", LISTED - 6),
    ("oscairn-sampler-state 3", params::BUS + 1),
    ("oscairn-sampler-state 2", params::BUS),
    ("oscairn-sampler-state 1", params::KNOB1),
];
const EARLIER_SNAPSHOTS: [(&str, usize); 3] = [
    ("oscairn-sampler-contexts/5", LISTED - 4),
    ("oscairn-sampler-contexts/4", LISTED - 6),
    ("oscairn-sampler-contexts/3", params::BUS + 1),
];

/// A sound's place in a state: where its samples come from, and its blob.
#[derive(Clone, Default)]
pub struct Base {
    pub library: String,
    pub path: String,
}

/// A patch as text holds it.
pub struct PatchText {
    pub values: [f32; SOUND_PARAMS],
    /// Which of the values the text gave. A knob it did not give starts at the sound's stored value.
    pub given: [bool; SOUND_PARAMS],
    pub base: Base,
    pub blob: Option<Vec<u8>>,
    /// The model's id and hash; empty: the built-in one.
    pub model: (String, String),
}

impl Default for PatchText {
    fn default() -> Self {
        Self {
            values: params::defaults(),
            given: [false; SOUND_PARAMS],
            base: Base::default(),
            blob: None,
            model: Default::default(),
        }
    }
}

impl PatchText {
    /// Gives a value; false when it is out of range.
    pub fn give(&mut self, index: usize, value: f64) -> bool {
        let ok = PARAMS[index].valid(value);
        if ok {
            self.values[index] = PARAMS[index].clamp(value);
            self.given[index] = true;
        }
        ok
    }
}

/// A snapshot: the instance's sounds with their names, and each channel's.
pub struct Snapshot {
    pub sounds: [Option<(String, PatchText)>; CONTEXTS],
    pub selected: [u8; 16],
}

// ---- base64 ----

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for b in bytes.chunks(3) {
        let v = b.iter().fold(0, |v, &b| v << 8 | u32::from(b)) << (8 * (3 - b.len()));
        for k in 0..4 {
            let digit = DIGITS[(v >> (18 - 6 * k) & 63) as usize];
            out.push(if k <= b.len() { char::from(digit) } else { '=' });
        }
    }
    out
}

pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let digits = text.strip_suffix("==").or(text.strip_suffix('=')).unwrap_or(text);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for d in digits.as_bytes().chunks(4) {
        let mut v = 0;
        for k in 0..4 {
            v = v << 6 | u32::from(d.get(k).map_or(Some(0), |&c| value(c))?);
        }
        out.extend_from_slice(&v.to_be_bytes()[1..d.len()]);
    }
    Some(out)
}

// ---- writing ----

/// A number in at most `digits` significant ones, without trailing zeros, as C's `%g` writes it (the states' form).
fn general(x: f64, digits: usize) -> String {
    let scientific = format!("{x:.*e}", digits - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let e: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if e < -4 || e >= digits as i32 {
        let sign = if e < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa), e.abs())
    } else {
        trim(&format!("{x:.*}", (digits as i32 - 1 - e) as usize))
    }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What a patch's line is written from.
pub struct PatchRef<'a> {
    pub values: [f32; SOUND_PARAMS],
    pub sound: Option<(&'a Base, &'a [u8])>,
    /// The model's id and hash, both empty for the built-in one.
    pub model: (&'a str, &'a str),
    /// The loaded sound's base per-element values (`ELEMENT_EDITS`); values matching these are omitted.
    pub element_defaults: Option<&'a [f32]>,
}

impl PatchRef<'_> {
    fn write(&self, out: &mut String, digits: usize) {
        for v in &self.values[..LISTED] {
            *out += " ";
            *out += &general(f64::from(*v), digits);
        }
        match self.sound {
            None => *out += " \"\" \"\" -",
            Some((base, blob)) => {
                for s in [quoted(&base.library), quoted(&base.path), base64(blob)] {
                    *out += " ";
                    *out += &s;
                }
            }
        }
        let (id, sha256) = self.model;
        for (key, value) in [("model", id), ("model_sha256", sha256)] {
            if !id.is_empty() && !value.is_empty() {
                let _ = write!(out, " {key}={value}"); // to a string: cannot fail
            }
        }
        for i in PART_OFFSETS.filter(|&i| self.values[i] != 0.0) {
            let _ = write!(out, " {}={}", PARAMS[i].key, self.values[i].round() as i32);
        }
        for i in ELEMENT_EDITS {
            let base = self.element_defaults.map_or(PARAMS[i].default as f32, |d| d[i - ELEMENT_EDITS.start]);
            if (self.values[i] - base).abs() > 0.5 {
                let _ = write!(out, " {}={}", PARAMS[i].key, self.values[i].round() as i32);
            }
        }
    }
}

pub fn write_state(p: &PatchRef) -> String {
    let mut out = format!("{STATE}\n");
    p.write(&mut out, 9);
    out + "\n"
}

pub fn write_snapshot(sounds: &[Option<(&str, PatchRef)>; CONTEXTS], selected: &[u8; 16]) -> String {
    let mut out = format!("{SNAPSHOT}\n");
    for s in sounds {
        match s {
            Some((name, patch)) => {
                let _ = write!(out, "1 {}", quoted(name));
                patch.write(&mut out, 17);
            }
            None => out += "0",
        }
        out += "\n";
    }
    for s in selected {
        let _ = write!(out, "{s} ");
    }
    out + "\n"
}

// ---- reading ----

/// The rest of a text, read word by word.
struct Words<'a>(&'a str);

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let s = self.0.trim_start();
        let (word, rest) = s.split_at(s.find(char::is_whitespace).unwrap_or(s.len()));
        self.0 = rest;
        (!word.is_empty()).then_some(word)
    }
    /// The next word of this line.
    fn on_line(&mut self) -> Option<&'a str> {
        self.0 = self.0.trim_start_matches([' ', '\t']);
        if self.0.starts_with(['\n', '\r']) {
            None
        } else {
            self.next()
        }
    }
    fn number(&mut self) -> Option<f64> {
        params::number(self.next()?)
    }
    /// A string in quotes, with `\` before a quote or another `\` in it; or a plain word.
    fn quoted(&mut self) -> Option<String> {
        let Some(s) = self.0.trim_start().strip_prefix('"') else { return self.next().map(str::to_string) };
        let mut out = String::new();
        let mut chars = s.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => {
                    self.0 = &s[at + 1..];
                    return Some(out);
                }
                '\\' => out.push(chars.next()?.1),
                c => out.push(c),
            }
        }
        None
    }
    fn finished(&self) -> bool {
        self.0.trim_start().is_empty()
    }

    /// A patch whose text lists `count` values.
    fn patch(&mut self, count: usize) -> Option<PatchText> {
        let mut p = PatchText::default();
        for i in 0..count {
            p.give(i, self.number()?).then_some(())?;
        }
        p.base = Base { library: self.quoted()?, path: self.quoted()? };
        let blob = self.next()?;
        while let Some(word) = self.on_line() {
            let (key, value) = word.split_once('=')?;
            match key {
                "model" => {
                    (models::is_built_in(value) || models::valid_id(value)).then_some(())?;
                    p.model.0 = value.into();
                }
                "model_sha256" => {
                    models::valid_sha256(value).then_some(())?;
                    p.model.1 = value.into();
                }
                key => {
                    let i = PART_OFFSETS.chain(ELEMENT_EDITS).find(|&i| PARAMS[i].key == key)?;
                    p.give(i, params::number(value)?).then_some(())?;
                }
            }
        }
        if blob != "-" {
            // what an asset reference holds
            (p.base.library.len() < 64 && p.base.path.len() < 1024).then_some(())?;
            let mut bytes = unbase64(blob)?;
            if !bytes.starts_with(b"OSMP") {
                bytes = SoundData::from_text(&bytes).ok()?.to_blob(); // a hand-written state may hold the text form
            }
            p.blob = Some(bytes);
        }
        Some(p)
    }
}

/// A whole state of the default sound.
pub fn read_state(text: &str) -> Option<PatchText> {
    let (header, rest) = text.split_once('\n')?;
    let count = if header == STATE { LISTED } else { EARLIER_STATES.iter().find(|(h, _)| *h == header)?.1 };
    let mut words = Words(rest);
    let p = words.patch(count)?;
    words.finished().then_some(p)
}

/// A whole snapshot; the default sound is always there.
pub fn read_snapshot(text: &str) -> Option<Snapshot> {
    let mut words = Words(text);
    let header = words.next()?;
    let count = if header == SNAPSHOT { LISTED } else { EARLIER_SNAPSHOTS.iter().find(|(h, _)| *h == header)?.1 };
    let mut s = Snapshot { sounds: Default::default(), selected: [0; 16] };
    for sound in &mut s.sounds {
        match words.next()? {
            "0" => {}
            "1" => {
                let name = words.quoted().filter(|n| n.len() <= 63 && !n.contains('\0'))?;
                *sound = Some((name, words.patch(count)?));
            }
            _ => return None,
        }
    }
    for x in &mut s.selected {
        *x = words.next()?.parse().ok()?;
        s.sounds.get(usize::from(*x))?.as_ref()?;
    }
    (s.sounds[0].is_some() && words.finished()).then_some(s)
}

/// The text of a sound to prepare, line by line: optional `shell` lines of values by key, then the sound, in its text
/// form or as a blob in base64. `model` finds a model by the text naming it and returns its id and hash. An error names
/// its line.
pub fn read_patch_text(
    text: &str,
    base: Base,
    model: &dyn Fn(&str) -> Option<(String, String)>,
) -> Result<PatchText, String> {
    let mut p = PatchText { base, ..PatchText::default() };
    let mut sound = String::new();
    for (n, line) in (1..).zip(text.lines()) {
        let mut words = line.split_whitespace();
        if words.next() != Some("shell") {
            sound += line;
            sound += "\n";
            continue;
        }
        for word in words {
            let refuse = |why| Err(format!("line {n}: {why} '{word}'"));
            let Some((key, value)) = word.split_once('=') else { return refuse("unknown or malformed") };
            if key == "model" {
                let Some(found) = model(value) else { return refuse("unknown model in") };
                p.model = found;
                continue;
            }
            let Some(i) = PARAMS.iter().position(|p| p.key == key) else { return refuse("unknown or malformed") };
            if !params::number(value).is_some_and(|x| p.give(i, x)) {
                return refuse("bad value in");
            }
        }
    }
    let mut words = sound.split_whitespace();
    p.blob = match words.next() {
        None => None, // no sound: plays nothing
        Some(BLOB) => Some(unbase64(words.next().unwrap_or("")).ok_or("line 1: bad base64")?),
        Some(_) => Some(SoundData::from_text(sound.as_bytes())?.to_blob()),
    };
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_the_c_library_writes_them() {
        for (x, digits, text) in [
            (0.0, 9, "0"),
            (1.0, 9, "1"),
            (-1024.0, 17, "-1024"),
            (f64::from(0.1f32), 9, "0.100000001"),
            (f64::from(0.1f32), 17, "0.10000000149011612"),
            (f64::from(512.0f32 / 1023.0), 9, "0.500488758"),
            (0.000012345, 9, "1.2345e-05"),
            (0.00012345, 9, "0.00012345"),
            (1e10, 9, "1e+10"),
            (99.9999999999, 9, "100"),
        ] {
            assert_eq!(general(x, digits), text);
        }
    }

    #[test]
    fn base64_both_ways() {
        for (bytes, text) in
            [(&b""[..], ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v"), (b"\xff\xfe\xfd\xfc", "//79/A==")]
        {
            assert_eq!(base64(bytes), text);
            assert_eq!(unbase64(text).as_deref(), Some(bytes));
        }
        assert!(["Zg", "Zg=", "Z===", "Z=g=", "Zg==Zg==", "Zm 9"].iter().all(|t| unbase64(t).is_none()));
    }

    #[test]
    fn a_state_reads_back() {
        let mut values = params::defaults();
        (values[0], values[params::KNOB1], values[PART_OFFSETS.start]) = (0.3, 0.7, -12.0);
        let p = PatchRef { values, sound: None, model: ("a.b", ""), element_defaults: None };
        let text = write_state(&p);
        let back = read_state(&text).unwrap();
        assert_eq!((back.values, back.model.0.as_str(), back.blob), (values, "a.b", None));
        assert!(read_state(&text.replace("a.b", "a/b")).is_none());
        assert!(read_state(&(text + "x")).is_none());
        let mut sounds = [const { None }; CONTEXTS];
        sounds[0] = Some(("A \"name\" \\", p));
        let s = read_snapshot(&write_snapshot(&sounds, &[0; 16])).unwrap();
        assert_eq!(s.sounds[0].as_ref().unwrap().0, "A \"name\" \\");
        assert!(read_snapshot(&write_snapshot(&sounds, &[1; 16])).is_none());
    }
}
