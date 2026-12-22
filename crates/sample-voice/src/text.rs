// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sound's text form (tests and hand-written sounds), one item per line, "name=value" tokens:
//! ```text
//!   oscairn-sampler-sound/0                               (or /1)
//!   part bend_up=12                                       (values that differ from the default)
//!   sample <reference>                                    (numbered in order from 0)
//!   waveform <64 hex digits>                              (version 1; numbered in order from 0)
//!   element ampeg_attack=30 fil_type=0 ...                (numbered in order from 0)
//!   region key=0-33 vel=1-127 root=30 tune=9.38 level=-7.12 pan=-100 element=0 sample=0 loop=544-93904
//! ```
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

use crate::params::{Def, Element, PARAMS, PARTS, PART_COUNT};
use crate::sound::{
    good_reference, parse_id, Region, SoundData, MAX_ELEMENTS, MAX_REGIONS, MAX_SAMPLES, MAX_WAVEFORMS,
};
use oscairn_sample_playback::view::Loop;

const MAX_TOKENS: usize = 2 * PART_COUNT + 8;

/// "-12.34" -> -1234: at most two decimals.
fn hundredths(s: &[u8]) -> Option<i64> {
    let (negative, digits) = match s {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, s),
    };
    let (whole, part) = match digits.iter().position(|&c| c == b'.') {
        Some(k) => (&digits[..k], &digits[k + 1..]),
        None => (digits, &[][..]),
    };
    if part.len() > 2 || whole.len() + part.len() == 0 {
        return None;
    }
    let mut v = 0i64;
    for &c in whole.iter().chain(part) {
        v = v * 10 + i64::from(c.is_ascii_digit().then(|| c - b'0')?);
        if v > 1 << 40 {
            return None;
        }
    }
    v *= [100, 10, 1][part.len()];
    Some(if negative { -v } else { v })
}

fn integer(s: &[u8]) -> Option<i64> {
    if s.contains(&b'.') {
        None
    } else {
        hundredths(s).map(|v| v / 100)
    }
}

/// "a-b", or "a" for a-a.
fn range(s: &[u8]) -> Option<(i64, i64)> {
    match s.iter().skip(1).position(|&c| c == b'-') {
        Some(k) => Some((integer(&s[..k + 1])?, integer(&s[k + 2..])?)),
        None => integer(s).map(|a| (a, a)),
    }
}

fn pair(s: &[u8]) -> Option<(&[u8], &[u8])> {
    let k = s.iter().position(|&c| c == b'=')?;
    Some((&s[..k], &s[k + 1..]))
}

/// What is wrong, and the token it is wrong with.
type Fault<'a> = (&'static str, &'a [u8]);

fn values<'a>(tokens: &[&'a [u8]], defs: &[Def], out: &mut [i16]) -> Result<(), Fault<'a>> {
    for &t in tokens {
        let (name, value) = pair(t).ok_or(("expected name=value, not", t))?;
        let id = defs.iter().position(|d| d.id.as_bytes() == name).ok_or(("unknown parameter", t))?;
        let within = |v: &i64| (i64::from(defs[id].lo)..=i64::from(defs[id].hi)).contains(v);
        out[id] = integer(value).filter(within).ok_or(("bad value in", t))? as i16;
    }
    Ok(())
}

fn region<'a>(kind: &'a [u8], tokens: &[&'a [u8]]) -> Result<Region, Fault<'a>> {
    let mut g = Region::default();
    let (mut element, mut sample) = (None, None);
    let whole = |v, lo, hi| integer(v).filter(|a| (lo..=hi).contains(a));
    let fixed = |v, lo, hi| hundredths(v).filter(|a| (lo..=hi).contains(a));
    let span = |v, lo| range(v).filter(|&(a, b)| lo <= a && a <= b && b <= 127).map(|(a, b)| (a as u8, b as u8));
    for &t in tokens {
        let (name, v) = pair(t).ok_or(("expected name=value, not", t))?;
        let read = match name {
            b"key" => span(v, 0).map(|k| g.keys = k),
            b"vel" => span(v, 1).map(|k| g.velocities = k),
            b"root" => whole(v, 0, 127).map(|a| g.root = a as u8),
            b"transpose" => whole(v, -127, 127).map(|a| g.transpose = a as i8),
            b"tune" => fixed(v, -1_200_000, 1_200_000).map(|a| g.tune = a as i32),
            b"level" => fixed(v, -14_400, 4_800).map(|a| g.level = a as i32),
            b"pan" => fixed(v, -10_000, 10_000).map(|a| g.pan = a as i16),
            b"element" => whole(v, 0, MAX_ELEMENTS as i64 - 1).map(|a| element = Some(a as u16)),
            b"sample" => whole(v, 0, MAX_SAMPLES as i64 - 1).map(|a| sample = Some(a as u16)),
            b"loop" => range(v)
                .filter(|&(a, b)| 0 <= a && a < b && b <= i64::from(u32::MAX))
                .map(|(a, b)| g.looped = Some(Loop { start: a as u32, end: b as u32 })),
            _ => None,
        };
        read.ok_or(("bad region token", t))?;
    }
    let missing = ("a region needs element= and sample=", kind);
    g.element = element.ok_or(missing)?;
    g.sample = sample.ok_or(missing)?;
    Ok(g)
}

/// One line's item into the sound.
fn item<'a>(d: &mut SoundData, v1: bool, line: &'a [u8], tokens: &[&'a [u8]]) -> Result<(), Fault<'a>> {
    let (kind, rest) = (tokens[0], &tokens[1..]);
    match kind {
        b"waveform" if v1 => {
            if d.waveforms.len() == MAX_WAVEFORMS {
                return Err(("too many waveforms at", kind));
            }
            let [id] = rest else { return Err(("expected 64 hex digits after", kind)) };
            if id.len() != 64 {
                return Err(("expected 64 hex digits after", kind));
            }
            d.waveforms.push(parse_id(id).ok_or(("bad waveform id", *id))?);
        }
        b"sample" => {
            if d.samples.len() == MAX_SAMPLES {
                return Err(("too many samples at", kind));
            }
            let first = rest.first().ok_or(("no reference after", kind))?;
            // the rest of the line (a path may hold spaces)
            let reference = &line[first.as_ptr() as usize - line.as_ptr() as usize..];
            if !good_reference(reference, v1) {
                return Err(("bad sample reference", reference));
            }
            d.samples.push(reference.to_vec());
        }
        b"part" => values(rest, &PARTS, &mut d.part.0)?,
        b"element" => {
            if d.elements.len() == MAX_ELEMENTS {
                return Err(("too many elements at", kind));
            }
            let mut e = Element::default();
            values(rest, &PARAMS, &mut e.0)?;
            d.elements.push(e);
        }
        b"region" => {
            if d.regions.len() == MAX_REGIONS {
                return Err(("too many regions at", kind));
            }
            d.regions.push(region(kind, rest)?);
        }
        _ => return Err(("unknown line", kind)),
    }
    Ok(())
}

impl SoundData {
    /// Reads and validates everything; the error says what is wrong, with its line.
    pub fn from_text(text: &[u8]) -> Result<Self, String> {
        let mut d = Self::default();
        let mut version = None;
        let mut number = 0;
        for line in text.split_inclusive(|&c| c == b'\n') {
            number += 1;
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let tokens: Vec<&[u8]> =
                line.split(|&c| c == b' ' || c == b'\t').filter(|t| !t.is_empty()).take(MAX_TOKENS + 1).collect();
            if tokens.len() > MAX_TOKENS {
                return Err(format!("line {number}: too many tokens"));
            }
            if tokens.first().is_none_or(|t| t[0] == b'#') {
                continue;
            }
            let read = match (version, tokens[0]) {
                (Some(v1), _) => item(&mut d, v1, line, &tokens),
                (None, b"oscairn-sampler-sound/0") if tokens.len() == 1 => {
                    version = Some(false);
                    Ok(())
                }
                (None, b"oscairn-sampler-sound/1") if tokens.len() == 1 => {
                    version = Some(true);
                    Ok(())
                }
                (None, kind) => Err(("expected 'oscairn-sampler-sound/0' or '/1', not", kind)),
            };
            read.map_err(|(what, token)| {
                format!("line {number}: {what} '{}'", String::from_utf8_lossy(&token[..token.len().min(200)]))
            })?;
        }
        let Some(v1) = version else { return Err("line 1: expected 'oscairn-sampler-sound/0'".into()) };
        if !v1 && d.is_kit() {
            return Err(format!("line {number}: a drum kit is a version 1 sound"));
        }
        if !v1 && (d.samples.is_empty() || d.elements.is_empty() || d.regions.is_empty()) {
            return Err(format!("line {number}: a sound needs a sample, an element and a region"));
        }
        if let Some(why) = d.fault() {
            return Err(format!("line {number}: {why}"));
        }
        for (i, r) in d.regions.iter().enumerate() {
            if let Some(why) = r.fault(d.elements.len(), d.samples.len()) {
                return Err(format!("line {number}: region {i}: bad {why}"));
            }
        }
        Ok(d)
    }

    pub fn to_text(&self) -> String {
        let mut o = String::from(if self.is_v1() { "oscairn-sampler-sound/1\n" } else { "oscairn-sampler-sound/0\n" });
        let set = |o: &mut String, kind: &str, values: &[i16], defs: &[Def]| {
            o.push_str(kind);
            for (v, d) in values.iter().zip(defs).filter(|(v, d)| **v != d.default) {
                let _ = write!(o, " {}={v}", d.id);
            }
            o.push('\n');
        };
        if self.part.0.iter().zip(&PARTS).any(|(v, d)| *v != d.default) {
            set(&mut o, "part", &self.part.0, &PARTS);
        }
        for s in &self.samples {
            let _ = writeln!(o, "sample {}", String::from_utf8_lossy(s));
        }
        for w in &self.waveforms {
            o.push_str("waveform ");
            for b in w {
                let _ = write!(o, "{b:02x}");
            }
            o.push('\n');
        }
        for e in &self.elements {
            set(&mut o, "element", &e.0, &PARAMS);
        }
        for r in &self.regions {
            let (keys, vel) = (r.keys, r.velocities);
            let _ = write!(o, "region key={}-{} vel={}-{} root={}", keys.0, keys.1, vel.0, vel.1, r.root);
            if r.transpose != 0 {
                let _ = write!(o, " transpose={}", r.transpose);
            }
            for (name, v) in [("tune", r.tune), ("level", r.level), ("pan", i32::from(r.pan))] {
                if v == 0 {
                    continue;
                }
                let (sign, a) = (if v < 0 { "-" } else { "" }, v.unsigned_abs());
                let _ = write!(o, " {name}={sign}{}", a / 100);
                let _ = match a % 100 {
                    0 => Ok(()),
                    c if c % 10 == 0 => write!(o, ".{}", c / 10),
                    c => write!(o, ".{c:02}"),
                };
            }
            let _ = write!(o, " element={} sample={}", r.element, r.sample);
            if let Some(l) = r.looped {
                let _ = write!(o, " loop={}-{}", l.start, l.end);
            }
            o.push('\n');
        }
        o
    }
}
