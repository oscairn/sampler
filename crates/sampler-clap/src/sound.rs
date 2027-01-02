// SPDX-License-Identifier: AGPL-3.0-or-later
//! A sound ready to play: its blob read, its waveforms expanded, its samples loaded from packs, and compiled for the
//! engine. Immutable once built; the main thread builds and frees it.
use std::collections::BTreeSet;
use std::sync::Arc;

use oscairn_sample_io::loader::{hex, read_waveforms, Lap, Trace};
use oscairn_sample_io::{Region as IoRegion, Samples};
use oscairn_sample_voice::params::{Param, Part};
use oscairn_sample_voice::sound::{KeyBank, WaveformData};
use oscairn_sample_voice::{Compiled, Model, SoundData};

use crate::host::Host;
use crate::models::Entry;
use crate::params::{
    ELEMENT_COARSE, ELEMENT_CUTOFF, ELEMENT_EDITS, ELEMENT_EDIT_COUNT, ELEMENT_FINE, ELEMENT_KEY_HIGH, ELEMENT_KEY_LOW,
    ELEMENT_ON, ELEMENT_PAN, ELEMENT_RESONANCE, ELEMENT_VEL_HIGH, ELEMENT_VEL_LOW, KNOB1, SOUND_PARAMS,
};
use crate::state::{Base, PatchText};

pub struct Sound {
    /// As the state keeps it (sound format v1).
    pub blob: Vec<u8>,
    /// What a sample path is relative to: `<library>/<path>/<reference>`.
    pub base: Base,
    pub data: SoundData,
    pub samples: Arc<Samples>,
    pub compiled: Arc<Compiled>,
    /// Initial values of the 320 per-element edit parameters (`ELEMENT_EDITS`), derived from `data`.
    pub element_defaults: [f32; ELEMENT_EDIT_COUNT],
}

impl Sound {
    pub fn build(blob: Vec<u8>, base: Base, host: &Host, whole: bool, trace: &mut Trace) -> Result<Arc<Self>, String> {
        let mut lap = Lap::start();
        let data = SoundData::from_blob(&blob)?;
        trace.add("parse", lap.ms());
        host.resolves()?;
        let expanded = match data.waveforms.is_empty() {
            true => None,
            false => Some(expand_waveforms(&data, &|reference| host.waveform(reference), trace)?),
        };
        trace.add("expand", lap.ms());
        let play = expanded.as_ref().unwrap_or(&data);
        let io_regions: Vec<IoRegion> = play
            .regions
            .iter()
            .map(|r| IoRegion { sample: usize::from(r.sample), start: r.start, end: r.end, looped: r.looped })
            .collect();
        let samples =
            Samples::load(&play.samples, &io_regions, &|reference| host.sample(reference, &base), whole, trace)?;
        lap.ms();
        let compiled = Arc::new(Compiled::new(play, samples.views().to_vec())?);
        trace.add("compile", lap.ms());
        let element_defaults = compute_element_defaults(&data);
        Ok(Arc::new(Self { blob, base, data, samples, compiled, element_defaults }))
    }

    /// The knob values it stores.
    fn knobs(&self) -> [f32; 8] {
        self.data.part.run::<8>(Part::Knob1).map(|raw| raw as f32 / 1023.0)
    }
}

fn compute_element_defaults(data: &SoundData) -> [f32; ELEMENT_EDIT_COUNT] {
    let mut out = [0.0f32; ELEMENT_EDIT_COUNT];
    let off = ELEMENT_EDITS.start;
    for e in 0..32 {
        if let Some(el) = data.elements.get(e) {
            let (mut klo, mut khi) = (el[Param::KeyLo] as i32, el[Param::KeyHi] as i32);
            let (mut vlo, mut vhi) = (el[Param::VelLo] as i32, el[Param::VelHi] as i32);
            let mut has_region = false;
            for r in &data.regions {
                if usize::from(r.element) == e {
                    let (rk0, rk1) = (i32::from(r.keys.0), i32::from(r.keys.1));
                    let (rv0, rv1) = (i32::from(r.velocities.0), i32::from(r.velocities.1));
                    if !has_region {
                        (klo, khi, vlo, vhi) = (rk0, rk1, rv0, rv1);
                        has_region = true;
                    } else {
                        klo = klo.min(rk0);
                        khi = khi.max(rk1);
                        vlo = vlo.min(rv0);
                        vhi = vhi.max(rv1);
                    }
                }
            }
            out[ELEMENT_ON - off + e] = 1.0;
            out[ELEMENT_PAN - off + e] = (el[Param::AmpPan] as i32 - 64).clamp(-64, 63) as f32;
            out[ELEMENT_COARSE - off + e] = (el[Param::Coarse] as i32).clamp(-48, 48) as f32;
            out[ELEMENT_FINE - off + e] = (el[Param::Fine] as i32).clamp(-64, 63) as f32;
            out[ELEMENT_CUTOFF - off + e] = (el[Param::FilCutoff] as i32).clamp(0, 1023) as f32;
            out[ELEMENT_RESONANCE - off + e] = (el[Param::FilResonance] as i32).clamp(0, 127) as f32;
            out[ELEMENT_KEY_LOW - off + e] = klo.clamp(0, 127) as f32;
            out[ELEMENT_KEY_HIGH - off + e] = khi.clamp(0, 127) as f32;
            out[ELEMENT_VEL_LOW - off + e] = vlo.clamp(1, 127) as f32;
            out[ELEMENT_VEL_HIGH - off + e] = vhi.clamp(1, 127) as f32;
        } else {
            out[ELEMENT_ON - off + e] = 1.0;
            out[ELEMENT_PAN - off + e] = 0.0;
            out[ELEMENT_COARSE - off + e] = 0.0;
            out[ELEMENT_FINE - off + e] = 0.0;
            out[ELEMENT_CUTOFF - off + e] = 1023.0;
            out[ELEMENT_RESONANCE - off + e] = 0.0;
            out[ELEMENT_KEY_LOW - off + e] = 0.0;
            out[ELEMENT_KEY_HIGH - off + e] = 127.0;
            out[ELEMENT_VEL_LOW - off + e] = 1.0;
            out[ELEMENT_VEL_HIGH - off + e] = 127.0;
        }
    }
    out
}

fn expand_waveforms(
    d: &SoundData,
    resolve: &dyn Fn(&str) -> Result<std::path::PathBuf, String>,
    trace: &mut Trace,
) -> Result<SoundData, String> {
    let mut lap = Lap::start();
    let files = read_waveforms(&d.waveforms, resolve, trace)?;
    lap.ms();
    let waveforms: Vec<WaveformData> = files
        .into_iter()
        .map(|w| WaveformData {
            banks: w
                .banks
                .into_iter()
                .map(|b| KeyBank {
                    keys: b.keys,
                    velocities: b.velocities,
                    root: b.root,
                    transpose: b.transpose,
                    looped: b.looped,
                    sample: b.sample,
                    tune: b.tune,
                    level: b.level,
                    pan: b.pan,
                    start: b.start,
                    end: b.end,
                })
                .collect(),
            samples: w.samples,
        })
        .collect();
    let expanded = d.expand(&waveforms);
    trace.add("wf_match", lap.ms());
    expanded
}

/// The library files the sounds are made of, each once: waveforms and samples by id, or a path in a library.
pub fn dependencies<'a>(sounds: impl Iterator<Item = &'a Sound>) -> Vec<Base> {
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    for s in sounds {
        let waveforms = s.data.waveforms.iter().map(|id| (String::new(), format!("waveform:{}", hex(id))));
        let samples = s.data.samples.iter().map(|reference| {
            let reference = String::from_utf8_lossy(reference);
            if reference.starts_with("sample:") {
                (String::new(), reference.into_owned())
            } else {
                (s.base.library.clone(), in_folder(&s.base.path, &reference))
            }
        });
        for (library, path) in waveforms.chain(samples) {
            if seen.insert((library.clone(), path.clone())) {
                all.push(Base { library, path });
            }
        }
    }
    all
}

pub fn in_folder(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

/// The model a sound plays with.
#[derive(Clone, Default)]
pub struct Chosen {
    /// Its number among the instance's models.
    pub index: usize,
    /// Both empty for the built-in one.
    pub id: String,
    pub sha256: String,
    pub model: Model,
}

impl Chosen {
    /// `sha256`: the hash to keep when the model has none.
    pub fn new(index: usize, m: &Entry, sha256: &str) -> Self {
        let sha256 = if m.sha256.is_empty() && index > 0 { sha256 } else { &m.sha256 };
        Self { index, id: m.id.clone(), sha256: sha256.into(), model: m.model }
    }
}

/// One sound with its values, as prepared or loaded.
#[derive(Clone)]
pub struct Patch {
    pub values: [f32; SOUND_PARAMS],
    pub model: Chosen,
    /// `None` plays nothing.
    pub sound: Option<Arc<Sound>>,
}

impl Patch {
    /// The knobs and per-element parameters the text did not give start at the sound's stored values.
    pub fn new(text: &PatchText, model: Chosen, sound: Option<Arc<Sound>>) -> Self {
        let mut values = text.values;
        if let Some(s) = &sound {
            for (k, x) in s.knobs().into_iter().enumerate().filter(|(k, _)| !text.given[KNOB1 + k]) {
                values[KNOB1 + k] = x;
            }
            for (j, &x) in s.element_defaults.iter().enumerate() {
                let idx = ELEMENT_EDITS.start + j;
                if !text.given[idx] {
                    values[idx] = x;
                }
            }
        }
        Self { values, model, sound }
    }
}
