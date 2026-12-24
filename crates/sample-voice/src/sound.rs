// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sound format v1 (v0 reads unchanged): the sound as parsed, its binary blob, and the expansion of waveforms into
//! regions (docs/sound-format.md is the normative text). The text form is in [`crate::text`].
//!
//! Blob (little-endian):
//! ```text
//!   0  "OSMP"   4  u16 version (0, or 1 with waveforms)   6  u16 flags (0)   8  u32 size of the whole blob
//!   12 u32 CRC-32 (IEEE) of bytes 16..size
//!   16 u16 samples, u16 elements, u16 regions, u16 part parameters
//!   24 part parameters: i16 each, in the list's order
//!      samples: u8 length, then the reference's bytes (a relative path, no NUL)
//!      elements: u16 count, then count x (u16 parameter index, i16 value), indices increasing, only values that differ
//!                from the default
//!      regions, 32 bytes each: u8 lokey hikey lovel hivel root, i8 transpose, u8 loop, u8 0,
//!                u16 element, u16 sample, i32 tune (1/100 cent), i32 level (1/100 dB),
//!                i16 pan (1/100), u16 0, u32 loop start, u32 loop end (exclusive)
//!      version 1: u16 W (0-73), then W waveform ids of 32 bytes
//! ```
use alloc::{collections::BTreeMap, format, string::String, string::ToString, vec::Vec};

use crate::params::{Element, Param, Part, PartValues, PARAMS, PARAM_COUNT, PARTS, PART_COUNT};
use oscairn_sample_playback::view::Loop;

pub const FORMAT_VERSION: u16 = 1;
pub const MAX_SAMPLES: usize = 4096;
/// A drum kit's keys (C0..C6), and any other sound's limit too.
pub const MAX_ELEMENTS: usize = 73;
pub const MAX_REGIONS: usize = 4096;
pub const MAX_WAVEFORMS: usize = MAX_ELEMENTS;
pub const MAX_REF_BYTES: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub keys: (u8, u8),
    pub velocities: (u8, u8),
    pub root: u8,
    /// Semitones.
    pub transpose: i8,
    pub element: u16,
    pub sample: u16,
    /// 1/100 cent.
    pub tune: i32,
    /// 1/100 dB: the region's own, a key bank's level.
    pub level: i32,
    /// -10000..10000: the region's own pan, 1/100 of -100..100.
    pub pan: i16,
    /// None: plays to the sample's end. Frames count from the region's start.
    pub looped: Option<Loop>,
    /// The sample's frames it plays, the end exclusive (0: the sample's end). Not in the blob: a waveform's key bank gives
    /// them ([`SoundData::expand`]).
    pub start: u32,
    pub end: u32,
}

impl Default for Region {
    fn default() -> Self {
        Self {
            keys: (0, 127),
            velocities: (1, 127),
            root: 60,
            transpose: 0,
            element: 0,
            sample: 0,
            tune: 0,
            level: 0,
            pan: 0,
            looped: None,
            start: 0,
            end: 0,
        }
    }
}

impl Region {
    #[inline]
    pub fn covers(&self, key: i32, velocity: i32) -> bool {
        let within = |(lo, hi): (u8, u8), x| i32::from(lo) <= x && x <= i32::from(hi);
        within(self.keys, key) && within(self.velocities, velocity)
    }

    /// What is wrong with it, in a sound of so many elements and samples.
    pub(crate) fn fault(&self, elements: usize, samples: usize) -> Option<&'static str> {
        let (keys, vel) = (self.keys, self.velocities);
        if keys.0 > keys.1 || keys.1 > 127 {
            Some("key range")
        } else if vel.0 < 1 || vel.0 > vel.1 || vel.1 > 127 {
            Some("velocity range")
        } else if self.root > 127 {
            Some("root")
        } else if usize::from(self.element) >= elements {
            Some("element")
        } else if usize::from(self.sample) >= samples {
            Some("sample")
        } else if !(-1_200_000..=1_200_000).contains(&self.tune) {
            Some("tune")
        } else if !(-14_400..=4_800).contains(&self.level) {
            Some("level")
        } else if !(-10_000..=10_000).contains(&self.pan) {
            Some("pan")
        } else if self.looped.is_some_and(|l| l.start >= l.end) {
            Some("loop")
        } else {
            None
        }
    }
}

/// A sound: a region table over element parameter sets, abstract sample references, and the waveforms its elements name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundData {
    pub part: PartValues,
    /// A relative path (v0) or `sample:<64 hex digits>`.
    pub samples: Vec<Vec<u8>>,
    pub elements: Vec<Element>,
    pub regions: Vec<Region>,
    /// The waveform ids its elements name (v1), from 1.
    pub waveforms: Vec<[u8; 32]>,
}

/// 64 lowercase hex digits as the 32 bytes of an id.
pub fn parse_id(s: &[u8]) -> Option<[u8; 32]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut id = [0; 32];
    if s.len() != 64 {
        return None;
    }
    for (x, pair) in id.iter_mut().zip(s.chunks_exact(2)) {
        *x = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(id)
}

/// A sample reference: a relative path of printable characters, no "..", no leading '/'; in version 1 "sample:<id>".
pub(crate) fn good_reference(s: &[u8], v1: bool) -> bool {
    if v1 {
        return s.strip_prefix(b"sample:").and_then(parse_id).is_some();
    }
    !s.is_empty()
        && s.len() <= MAX_REF_BYTES
        && s[0] != b'/'
        && !s.iter().any(|&c| c < 0x20 || c == 0x7f || c == b'\\')
        && !s.split(|&c| c == b'/').any(|part| part == b"..")
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |c, &b| CRC_TABLE[usize::from(c as u8 ^ b)] ^ (c >> 8))
}

/// CRC-32 (reflected, 0xedb88320) a byte at a time: a large sound's blob bit by bit was most of its parse (#30).
const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = (c >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c & 1));
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

struct Reader<'a> {
    left: &'a [u8],
    /// Reads past the end give zeros and say so here.
    short: bool,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        match self.left.split_first_chunk::<N>() {
            Some((b, rest)) => {
                self.left = rest;
                *b
            }
            None => {
                self.short = true;
                self.left = &[];
                [0; N]
            }
        }
    }
    fn u8(&mut self) -> u8 {
        self.bytes::<1>()[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.bytes())
    }
    fn i16(&mut self) -> i16 {
        self.u16() as i16
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.bytes())
    }
}

/// A waveform's key bank, in the file's canonical order.
#[derive(Clone, Copy, Debug)]
pub struct KeyBank {
    pub keys: (u8, u8),
    pub velocities: (u8, u8),
    pub root: u8,
    pub transpose: i8,
    /// Loop points from the sample's first frame, as start and end.
    pub looped: Option<Loop>,
    /// Which of the waveform's samples.
    pub sample: u16,
    pub tune: i32,
    pub level: i32,
    pub pan: i16,
    pub start: u32,
    pub end: u32,
}

/// A waveform as the caller read it: its key banks and its samples' references.
#[derive(Clone, Debug, Default)]
pub struct WaveformData {
    pub banks: Vec<KeyBank>,
    pub samples: Vec<Vec<u8>>,
}

impl SoundData {
    /// Version 1 has waveforms, or is a kit; version 0 sounds keep their bytes.
    pub(crate) fn is_v1(&self) -> bool {
        !self.waveforms.is_empty() || self.is_kit()
    }
    pub fn is_kit(&self) -> bool {
        self.part[Part::DrumKit] != 0
    }

    /// What both readers refuse beyond each value's range: an element naming a waveform the sound lacks, or naming one
    /// and having regions too, or with inverted limits; a sound with nothing to play; a kit's keys.
    pub(crate) fn fault(&self) -> Option<&'static str> {
        if self.elements.is_empty() {
            return Some("a sound needs an element");
        }
        if self.elements.len() > MAX_ELEMENTS {
            return Some("a sound has more than 73 elements");
        }
        if self.waveforms.len() > MAX_WAVEFORMS {
            return Some("a sound has more than 73 waveforms");
        }
        if self.is_kit() {
            let mut taken = [false; 128];
            for e in &self.elements {
                let key = e[Param::KeyLo];
                if key != e[Param::KeyHi] {
                    return Some("a drum kit element's key limits are not one key");
                }
                if !(24..=96).contains(&key) {
                    return Some("a drum kit key is outside the reference's C0..C6 (24-96)");
                }
                if core::mem::replace(&mut taken[key as usize], true) {
                    return Some("a drum kit has two elements on one key");
                }
            }
        }
        let mut plays = !self.regions.is_empty();
        for (i, e) in self.elements.iter().enumerate() {
            let waveform = e[Param::Waveform] as usize;
            if waveform == 0 {
                continue;
            }
            if waveform > self.waveforms.len() {
                return Some("an element names a waveform the sound does not list");
            }
            if self.regions.iter().any(|r| usize::from(r.element) == i) {
                return Some("an element has a waveform and regions");
            }
            if e[Param::KeyLo] > e[Param::KeyHi] || e[Param::VelLo] > e[Param::VelHi] {
                return Some("an element with a waveform has inverted key or velocity limits");
            }
            plays = true;
        }
        if plays {
            None
        } else {
            Some("a sound needs a region or an element with a waveform")
        }
    }

    pub fn to_blob(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        let u16s = |out: &mut Vec<u8>, values: &[u16]| values.iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend(b"OSMP");
        u16s(&mut out, &[u16::from(self.is_v1()), 0]);
        out.extend([0; 8]); // the size and the checksum, below
        let counts = [self.samples.len(), self.elements.len(), self.regions.len(), PART_COUNT];
        u16s(&mut out, &counts.map(|n| n as u16));
        self.part.0.iter().for_each(|v| out.extend(v.to_le_bytes()));
        for s in &self.samples {
            out.push(s.len() as u8);
            out.extend(s);
        }
        for e in &self.elements {
            let set = || e.0.iter().zip(&PARAMS).enumerate().filter(|(_, (v, d))| **v != d.default);
            u16s(&mut out, &[set().count() as u16]);
            set().for_each(|(i, (v, _))| u16s(&mut out, &[i as u16, *v as u16]));
        }
        for r in &self.regions {
            let l = r.looped.unwrap_or(Loop { start: 0, end: 0 });
            let transpose = r.transpose as u8;
            let looped = u8::from(r.looped.is_some());
            out.extend([r.keys.0, r.keys.1, r.velocities.0, r.velocities.1, r.root, transpose, looped, 0]);
            u16s(&mut out, &[r.element, r.sample]);
            out.extend(r.tune.to_le_bytes());
            out.extend(r.level.to_le_bytes());
            u16s(&mut out, &[r.pan as u16, 0]);
            out.extend(l.start.to_le_bytes());
            out.extend(l.end.to_le_bytes());
        }
        if self.is_v1() {
            u16s(&mut out, &[self.waveforms.len() as u16]);
            self.waveforms.iter().for_each(|w| out.extend(w));
        }
        let (size, sum) = (out.len() as u32, crc32(&out[16..]));
        out[8..12].copy_from_slice(&size.to_le_bytes());
        out[12..16].copy_from_slice(&sum.to_le_bytes());
        out
    }

    /// Reads and validates everything; the error says what is wrong.
    pub fn from_blob(blob: &[u8]) -> Result<Self, String> {
        if blob.len() < 24 || !blob.starts_with(b"OSMP") {
            return Err("not a sound blob".into());
        }
        let mut r = Reader { left: &blob[4..], short: false };
        let (version, flags, total, sum) = (r.u16(), r.u16(), r.u32(), r.u32());
        if version > FORMAT_VERSION {
            return Err(format!("sound format version {version}, this engine reads {FORMAT_VERSION}"));
        }
        if flags != 0 {
            return Err(format!("unknown flags {flags}"));
        }
        if total as usize != blob.len() {
            return Err(format!("blob size {}, header says {total}", blob.len()));
        }
        if crc32(&blob[16..]) != sum {
            return Err("checksum mismatch".into());
        }
        let [samples, elements, regions, parts] = [(); 4].map(|()| usize::from(r.u16()));
        if samples > MAX_SAMPLES || elements > MAX_ELEMENTS || regions > MAX_REGIONS {
            return Err("too many samples, elements or regions".into());
        }
        if version == 0 && (elements == 0 || regions == 0 || samples == 0) {
            return Err("a sound needs a sample, an element and a region".into());
        }
        if parts > PART_COUNT {
            return Err(format!("{parts} part parameters, this engine knows {PART_COUNT}"));
        }
        // a blob written before later part parameters were added has fewer: those keep their defaults
        let mut d = Self::default();
        for (i, def) in PARTS.iter().enumerate().take(parts) {
            let v = r.i16();
            if v < def.lo || v > def.hi {
                return Err(format!("part parameter {i} out of range"));
            }
            d.part.0[i] = v;
        }
        // a drum kit has no regions, which version 0 requires
        if version == 0 && d.is_kit() {
            return Err("a drum kit is a version 1 sound".into());
        }
        for i in 0..samples {
            let n = usize::from(r.u8());
            match r.left.split_at_checked(n) {
                Some((s, rest)) if !r.short && good_reference(s, version == 1) => {
                    d.samples.push(s.to_vec());
                    r.left = rest;
                }
                _ => return Err(format!("sample {i}: bad reference")),
            }
        }
        for i in 0..elements {
            let mut e = Element::default();
            let mut next = 0;
            for _ in 0..r.u16() {
                let (id, v) = (usize::from(r.u16()), r.i16());
                if r.short || id < next || id >= PARAM_COUNT {
                    return Err(format!("element {i}: bad parameter index"));
                }
                if v < PARAMS[id].lo || v > PARAMS[id].hi {
                    return Err(format!("element {i}: parameter {id} out of range"));
                }
                e.0[id] = v;
                next = id + 1;
            }
            d.elements.push(e);
        }
        for i in 0..regions {
            let [lo_key, hi_key, lo_vel, hi_vel, root, transpose, mode, zero] = r.bytes();
            let mut g = Region {
                keys: (lo_key, hi_key),
                velocities: (lo_vel, hi_vel),
                root,
                transpose: transpose as i8,
                element: r.u16(),
                sample: r.u16(),
                tune: r.u32() as i32,
                level: r.u32() as i32,
                pan: r.i16(),
                ..Region::default()
            };
            let zero2 = r.u16();
            let points = Loop { start: r.u32(), end: r.u32() };
            g.looped = (mode == 1).then_some(points);
            if r.short {
                return Err("truncated".into());
            }
            let why = if zero != 0 || zero2 != 0 {
                Some("reserved bytes")
            } else {
                g.fault(elements, samples).or(match mode {
                    0 if points != (Loop { start: 0, end: 0 }) => Some("loop points without a loop"),
                    0 | 1 => None,
                    _ => Some("loop mode"),
                })
            };
            if let Some(why) = why {
                return Err(format!("region {i}: bad {why}"));
            }
            d.regions.push(g);
        }
        if version == 1 {
            let n = usize::from(r.u16());
            if n > MAX_WAVEFORMS {
                return Err("too many waveforms".into());
            }
            d.waveforms.extend((0..n).map(|_| r.bytes::<32>()));
            if r.short {
                return Err("truncated".into());
            }
        }
        if !r.left.is_empty() {
            return Err(format!("{} trailing bytes", r.left.len()));
        }
        d.fault().map_or(Ok(d), |why| Err(why.to_string()))
    }

    /// The region table the sound plays (docs/sound-format.md, "Expansion"): this sound with a region for every key bank
    /// of each element's waveform (`waveforms[i]` for the sound's waveform i) appended, and the samples they use. An
    /// error when it exceeds a limit.
    pub fn expand(&self, waveforms: &[WaveformData]) -> Result<Self, String> {
        let mut d = self.clone();
        let mut known: BTreeMap<Vec<u8>, u16> = BTreeMap::new();
        for (i, s) in self.samples.iter().enumerate() {
            known.entry(s.clone()).or_insert(i as u16);
        }
        let kit = self.is_kit();
        for (i, e) in self.elements.iter().enumerate() {
            let Some(w) = (e.get(Param::Waveform) as usize).checked_sub(1) else { continue };
            let w = waveforms.get(w).ok_or("a waveform the sound names is missing")?;
            let coarse = e.get(Param::Coarse);
            let fine = e.get(Param::Fine) * 100 / 64 * 100; // whole cents toward zero, in 1/100 cent
                                                            // a drum key always sounds its waveform as if struck at key 60, whichever key (24..96) holds it, with the
                                                            // coarse and fine tune from there (measured: docs/coverage.md)
            let limits = if kit { (60, 60) } else { (e.get(Param::KeyLo), e.get(Param::KeyHi)) };
            // the waveform's ends: every bank there reaches key 0 (127)
            let lowest = w.banks.iter().map(|b| b.keys.0).min().unwrap_or(127);
            let highest = w.banks.iter().map(|b| b.keys.1).max().unwrap_or(0);
            for (k, b) in w.banks.iter().enumerate() {
                // The reference picks the sample by key plus coarse tune: the bank serves keys lo - c..hi - c. A key two
                // banks with different key ranges both reach at the same velocity belongs to the later bank (measured on
                // a factory sound whose waveform's banks 46-48 and 48-50 both reach key 48; issue #19). Banks with the
                // same key range (velocity layers, a left/right pair) and banks whose velocity ranges are disjoint keep
                // their keys.
                let mut hi = if b.keys.1 == highest { 127 } else { i32::from(b.keys.1) - coarse };
                hi = hi.min(127).min(limits.1);
                // (any later bank, not only the next: a velocity layer of this bank's range may come between)
                for later in &w.banks[k + 1..] {
                    if later.keys.0 <= b.keys.1
                        && later.velocities.0 <= b.velocities.1
                        && b.velocities.0 <= later.velocities.1
                        && later.keys != b.keys
                    {
                        hi = hi.min(i32::from(later.keys.0) - coarse - 1);
                    }
                }
                let lo = if b.keys.0 == lowest { 0 } else { i32::from(b.keys.0) - coarse };
                let lo = lo.max(0).max(limits.0);
                // the element's velocity limits, widened by its velocity cross fade (the engine fades across the band)
                let fade = e.get(Param::VelXfade);
                let vel_lo = i32::from(b.velocities.0).max((e.get(Param::VelLo) - fade).max(1));
                let vel_hi = i32::from(b.velocities.1).min((e.get(Param::VelHi) + fade).min(127));
                if lo > hi || vel_lo > vel_hi {
                    continue;
                }
                if d.regions.len() == MAX_REGIONS {
                    return Err(format!("the waveforms expand to more than {MAX_REGIONS} regions"));
                }
                let reference =
                    w.samples.get(usize::from(b.sample)).ok_or("a key bank names a sample its waveform lacks")?;
                let sample = match known.get(reference) {
                    Some(&s) => s,
                    None if d.samples.len() == MAX_SAMPLES || !good_reference(reference, false) => {
                        return Err(format!("the waveforms use more than {MAX_SAMPLES} samples"));
                    }
                    None => {
                        let s = d.samples.len() as u16;
                        d.samples.push(reference.clone());
                        known.insert(reference.clone(), s);
                        s
                    }
                };
                // a file passed samplepack's checks has start <= loop start < loop end <= end
                let looped = match b.looped {
                    _ if b.end != 0 && b.end <= b.start => None,
                    None => Some(None),
                    Some(l) if l.start < b.start || l.end < b.start || (b.end != 0 && l.end > b.end) => None,
                    Some(l) => Some(Some(Loop { start: l.start - b.start, end: l.end - b.start })),
                }
                .ok_or_else(|| format!("element {i}: a key bank's frames are out of order"))?;
                let key = e.get(Param::KeyLo) as u8;
                // the coarse tune joins the transpose: the same pitch as root - c, which may lie outside 0-127
                let transpose = i32::from(b.transpose) + coarse + if kit { 60 - i32::from(b.root) } else { 0 };
                let g = Region {
                    keys: if kit { (key, key) } else { (lo as u8, hi as u8) },
                    velocities: (vel_lo as u8, vel_hi as u8),
                    root: if kit { key } else { b.root },
                    transpose: transpose.clamp(-128, 127) as i8,
                    element: i as u16,
                    sample,
                    tune: b.tune.saturating_add(fine),
                    level: b.level,
                    pan: b.pan,
                    looped,
                    start: b.start,
                    end: b.end,
                };
                if !(-127..=127).contains(&transpose) || g.fault(d.elements.len(), d.samples.len()).is_some() {
                    return Err(format!("element {i}: a key bank's tuning is out of range"));
                }
                d.regions.push(g);
            }
        }
        Ok(d)
    }
}
