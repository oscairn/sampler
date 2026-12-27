// SPDX-License-Identifier: AGPL-3.0-or-later
//! A sound bound to its regions' audio, ready for the audio thread. The laws that depend on the note (key, velocity) are
//! applied at note-on.
use alloc::{format, string::String, vec::Vec};

use crate::boxes::{self, Curve, Dest};
use crate::params::{Element, Param, Part, BOXES, KEY_BOXES};
use crate::plan::{Filter, Interpolation, Plan};
use crate::sound::{Region, SoundData, MAX_ELEMENTS};
use crate::{laws, lfo, measured};
use oscairn_sample_playback::{view::ViewError, SampleView};

/// What drives a controller box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Driver {
    /// A source by the reference's number.
    Source(u8),
    /// The key's own pressure (the key controller sets).
    Key,
}

/// A controller box, or a key controller set, on a destination the engine moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ControllerBox {
    /// Its number in the part: the element's switch for it.
    pub number: u8,
    pub driver: Driver,
    pub dest: Dest,
    pub curve: Curve,
    /// Raw +127 as +128.
    pub ratio: f32,
    /// 1024 unipolar, 512 bipolar.
    pub offset: f32,
}

impl ControllerBox {
    /// The box's output at a source value (0..1024), within +-8192.
    #[inline]
    pub fn output(&self, source: f32) -> f32 {
        ((self.curve.at(source) + self.offset - 1024.0) * self.ratio * 0.125).clamp(-8192.0, 8192.0)
    }
    /// That in its destination's raw steps, toward zero.
    #[inline]
    pub fn steps(&self, source: f32) -> i32 {
        (self.output(source) * f32::from(boxes::SPAN[self.dest as usize]) / 8192.0) as i32
    }
    #[inline]
    pub fn on(&self, e: &Element) -> bool {
        match self.driver {
            Driver::Source(_) => e.box_on(usize::from(self.number)),
            Driver::Key => e.key_box_on(usize::from(self.number)),
        }
    }
}

/// A slot of the part LFO with a depth on a built destination.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LfoSlot {
    /// 0-2.
    pub number: u8,
    pub dest: lfo::Dest,
    /// The amplitude in the destination's unit.
    pub depth: f32,
    pub raw_depth: i32,
    /// A box moves the depth.
    pub moved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LfoReset {
    /// One oscillator from the sound's first note on.
    Off,
    /// Every note its own, from its start.
    EachOn,
    /// One oscillator, started again at a note while no other key of the sound is down.
    FirstOn,
}

/// The part LFO: one oscillator for the sound, its slots on the destinations the engine moves.
#[derive(Clone, Debug)]
pub(crate) struct PartLfo {
    pub slots: Vec<LfoSlot>,
    pub raw_speed: i32,
    pub wave: lfo::Wave,
    pub reset: LfoReset,
    /// 0..127, free-running only.
    pub random_speed: i32,
    /// Cycles a second: the free rate.
    pub hz: f32,
    /// The start phase in cycles.
    pub phase: f64,
    /// Cycles a beat while tempo synced.
    pub sync: Option<f64>,
    pub envelope: lfo::Envelope,
    /// Loop off: one cycle from the start phase, then the wave's value at that cycle's end.
    pub one_shot: bool,
}

/// Portamento's time mode, 0 off.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Portamento {
    pub time: i32,
    /// 0 rate 1, 1 time 1, 2 rate 2, 3 time 2.
    pub mode: i32,
    /// Else fingered: only while another key of the sound is down.
    pub full_time: bool,
}

pub struct Compiled {
    pub(crate) regions: Vec<Region>,
    /// Each region's audio and plan.
    pub(crate) audio: Vec<(SampleView, Plan)>,
    pub(crate) elements: Vec<Element>,
    /// Semitones at full bend, down and up.
    pub(crate) bend: [f32; 2],
    pub(crate) detune_cents: f32,
    /// Micro tuning scale and root.
    pub(crate) tuning: [i32; 2],
    /// The part's velocity sensitivity depth and offset (raw).
    pub(crate) velocity: [i32; 2],
    /// Elements to their output buses (else all on the sound's).
    pub(crate) split_outputs: bool,
    /// Key assign multi: notes on one key stack (else a note ends the earlier ones).
    pub(crate) multi: bool,
    /// One note at a time; the newest held key starts again when it ends.
    pub(crate) mono: bool,
    pub(crate) portamento: Portamento,
    /// Estimated instructions a block of the costliest note (all its layers).
    pub note_cost: f64,
    pub(crate) boxes: Vec<ControllerBox>,
    /// Bit d: a box is on destination d.
    boxed: u64,
    /// Else elements pan centred.
    pub(crate) element_pan: bool,
    pub(crate) lfo: PartLfo,
    /// An element plays by cycle, at random or by the switches.
    pub(crate) select: bool,
    /// A drum kit: its elements are keys, one per key; element selection does not apply.
    pub(crate) kit: bool,
    /// Bit `e`: element `e` uses ZEN-Core extensions (VA/SuperSAW/Noise, Pair Structure, LFO2, StepLFO).
    pub(crate) zen_elements: u128,
    /// Paired-element Structures for `(0<->1)` and `(2<->3)`.
    pub(crate) pair_structure: [crate::zen::PairStructure; 2],
    /// Paired-element Structure depths (0..127) for `(0<->1)` and `(2<->3)`.
    pub(crate) pair_depth: [i32; 2],
}

/// The part's phase list: the LFO's start phase and the elements' phase offset.
pub(crate) const PHASE: [f64; 6] = [0.0, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75];

impl PartLfo {
    fn of(d: &SoundData, moved: [bool; 3]) -> Self {
        let p = &d.part;
        let slots = (0..3).filter_map(|k| {
            let raw_depth = p.after(Part::LfoDepth1, 2 * k);
            let dest = lfo::Dest::of(p.after(Part::LfoDst1, 2 * k)).filter(|_| raw_depth != 0 || moved[k])?;
            Some(LfoSlot { number: k as u8, dest, depth: dest.depth(raw_depth), raw_depth, moved: moved[k] })
        });
        let sync = p[Part::LfoTempoSync] != 0;
        let raw_speed = p.get(Part::LfoSpeed);
        let hold = p.get(Part::LfoHold);
        Self {
            slots: slots.collect(),
            raw_speed,
            wave: lfo::Wave {
                kind: p[Part::LfoWave] as u8,
                step: p.run::<16>(Part::LfoUserStep1).map(|s| s as i8),
                cycle: [2, 3, 4, 6, 8, 12, 16][p[Part::LfoUserCycle] as usize],
                slope: p[Part::LfoUserSlope] as u8,
            },
            reset: match p[Part::LfoKeyOnReset] {
                0 => LfoReset::Off,
                1 => LfoReset::EachOn,
                _ => LfoReset::FirstOn,
            },
            random_speed: p.get(Part::LfoRandomSpeed),
            hz: if sync { 0.0 } else { lfo::hz(raw_speed) },
            phase: PHASE[p[Part::LfoPhase] as usize],
            sync: sync.then(|| f64::from(1.0 / lfo::note_beats(p.get(Part::LfoTempoSpeed)))),
            envelope: lfo::Envelope {
                delay: lfo::seconds(p.get(Part::LfoDelay)),
                fade_in: lfo::seconds(p.get(Part::LfoFadeIn)),
                hold: if hold >= 127 { -1.0 } else { lfo::seconds(hold) },
                fade_out: lfo::seconds(p.get(Part::LfoFadeOut)),
            },
            one_shot: p[Part::LfoLoop] == 0,
        }
    }
}

fn controller_boxes(d: &SoundData) -> Vec<ControllerBox> {
    let ready = |number: usize, driver, dest: Option<Dest>, b: crate::params::RawBox| {
        let curve = Curve::of(b.bank, b.curve, b.params[0], b.params[1])?;
        (b.ratio != 0).then_some(ControllerBox {
            number: number as u8,
            driver,
            dest: dest?,
            curve,
            ratio: if b.ratio == 127 { 128.0 } else { b.ratio as f32 },
            offset: if b.bipolar { 512.0 } else { 1024.0 },
        })
    };
    let boxes = (0..BOXES).filter_map(|k| {
        let b = d.part.controller_box(k);
        let source = b.source.filter(|&s| boxes::source_built(s))?;
        ready(k, Driver::Source(source as u8), Dest::of(b.dest), b)
    });
    let sets = (0..KEY_BOXES).filter_map(|k| {
        let b = d.part.key_box(k);
        ready(k, Driver::Key, boxes::key_dest(b.dest), b)
    });
    boxes.chain(sets).collect()
}

impl Compiled {
    /// Binds a parsed (and expanded) sound to its regions' audio, `views[i]` for region i. What the engine does not cover
    /// is left out (and reported by [`crate::coverage::gaps`]). An error when a region's loop lies outside its audio, or
    /// frames it plays are neither in memory nor streamed.
    pub fn new(d: &SoundData, views: Vec<SampleView>) -> Result<Self, String> {
        if d.elements.len() > MAX_ELEMENTS {
            return Err(format!("a sound with {} elements: at most {MAX_ELEMENTS} play", d.elements.len()));
        }
        if views.len() != d.regions.len() {
            return Err(format!("audio for {} regions, the sound has {}", views.len(), d.regions.len()));
        }
        let p = &d.part;
        let mut elements = d.elements.clone();
        for e in &mut elements {
            // the part's offsets move each element's value before anything else does (docs/acceptance.md (r))
            let mut shift = |param, by: i32, lo, hi| e[param] = (e.get(param) + by).clamp(lo, hi) as i16;
            shift(Param::FilCutoff, 8 * p.get(Part::CutoffOffset), 0, 1023);
            shift(Param::FilResonance, 2 * p.get(Part::ResonanceOffset), 0, 127);
            shift(Param::FilEgDepth, 2 * p.get(Part::FegDepthOffset), -64, 63);
        }
        let mut audio = Vec::with_capacity(views.len());
        for (i, (r, view)) in d.regions.iter().zip(views).enumerate() {
            let frames = view.frames();
            let view = match r.looped {
                Some(l) if view.looped() != Some(l) => view.with_loop(l, None),
                _ => Ok(view),
            };
            let view = view.and_then(|v| v.check().map(|()| v)).map_err(|e| match e {
                ViewError::Loop => format!("region {i}: the loop lies outside its sample of {frames} frames"),
                ViewError::Missing(at) => format!("region {i}: frames from {at} on are neither loaded nor streamed"),
                e => format!("region {i}: sample {}: {e}", r.sample),
            })?;
            let kind = d.elements[usize::from(r.element)].get(Param::FilType);
            let plan = Plan { channels: view.channels(), filter: Filter::of(kind).unwrap_or(Filter::Thru) };
            audio.push((view, plan));
        }
        // the costliest note: every region it starts
        // keys 0..127 by velocities 1, 7, .. 127; each region adds to the cells it covers (not every cell scanning every
        // region: that was most of a large sound's compile, #30)
        let mut cells = [[0f64; 22]; 128];
        for (r, (_, plan)) in d.regions.iter().zip(&audio) {
            let cost = plan.voice_cost(Interpolation::Sinc);
            let (keys, vel) = (r.keys, r.velocities);
            let velocities = usize::from(vel.0.max(1) + 4) / 6..=usize::from(vel.1.min(127).saturating_sub(1)) / 6;
            for row in cells.iter_mut().take(usize::from(keys.1) + 1).skip(usize::from(keys.0)) {
                row.iter_mut().take(velocities.end() + 1).skip(*velocities.start()).for_each(|c| *c += cost);
            }
        }
        let note_cost = cells.iter().flatten().fold(0f64, |m, &c| m.max(c));
        let boxes = controller_boxes(d);
        let boxed = boxes.iter().fold(0, |m, b| m | 1 << b.dest as u32);
        let on = |dest: Dest| boxes.iter().any(|b| b.dest == dest);
        let depths = [Dest::LfoDepth1, Dest::LfoDepth2, Dest::LfoDepth3].map(on);
        let mut zen_elements = 0u128;
        for (i, el) in elements.iter().enumerate() {
            if i < crate::zen::ZEN_PARTIALS && crate::zen::element_uses_zen(i, el, p) {
                zen_elements |= 1u128 << i;
            }
        }
        let pair_structure = [
            crate::zen::PairStructure::of(p.get(Part::Pair01Structure)),
            crate::zen::PairStructure::of(p.get(Part::Pair23Structure)),
        ];
        let pair_depth = [p.get(Part::Pair01Depth), p.get(Part::Pair23Depth)];
        Ok(Self {
            regions: d.regions.clone(),
            audio,
            select: elements.iter().any(|e| e[Param::TriggerMode] == 1 || e[Param::TriggerMode] >= 3),
            elements,
            bend: [p.get(Part::BendDown) as f32, p.get(Part::BendUp) as f32],
            detune_cents: measured::detune_cents(p.get(Part::Detune)),
            tuning: [p.get(Part::TuningScale), p.get(Part::TuningRoot)],
            velocity: [p.get(Part::VelDepth), p.get(Part::VelOffset)],
            split_outputs: p[Part::SplitOutputs] != 0,
            multi: p[Part::KeyAssign] != 0,
            mono: p[Part::Mono] != 0,
            portamento: Portamento {
                time: p.get(Part::Portamento),
                mode: p.get(Part::PortamentoTimeMode),
                full_time: p[Part::PortamentoMode] != 0,
            },
            note_cost,
            boxes,
            boxed,
            element_pan: p[Part::ElementPanSw] != 0,
            lfo: PartLfo::of(d, depths),
            kit: d.is_kit(),
            zen_elements,
            pair_structure,
            pair_depth,
        })
    }

    #[inline]
    pub(crate) fn boxed(&self, dest: Dest) -> bool {
        self.boxed >> dest as u32 & 1 != 0
    }

    /// A played velocity (1..127) as every law and velocity limit sees it: on the 0-2047 scale, and back in steps.
    pub(crate) fn velocity_of(&self, played: i32) -> (i32, i32) {
        let fine = measured::part_velocity(played, self.velocity[0], self.velocity[1]);
        (fine, measured::velocity_from_2048(fine))
    }

    /// Whether a key and velocity (1..127, as played) start any region.
    pub fn key_sounds(&self, key: i32, velocity: i32) -> bool {
        let (_, velocity) = self.velocity_of(velocity);
        self.regions.iter().any(|r| r.covers(key, velocity))
    }

    /// Whether a note leaves the sound's earlier ones on its key alone: key assign multi, or a drum kit, whose keys the
    /// engine assigns one by one.
    pub fn stacks_keys(&self) -> bool {
        self.multi || self.kit
    }

    /// The regions' audio, in the sound's order.
    pub fn views(&self) -> impl Iterator<Item = &SampleView> {
        self.audio.iter().map(|(view, _)| view)
    }
}

/// The element's velocity cross fade (K55): a straight line in amplitude from 0 at the widened edge to 1 at the
/// element's limit (not the key banks' velocity splits inside the waveform, which stay hard).
pub(crate) fn cross_fade_gain(e: &Element, velocity: i32) -> f32 {
    let (lo, hi, fade) = (e.get(Param::VelLo), e.get(Param::VelHi), e.get(Param::VelXfade));
    let past = (lo - velocity).max(velocity - hi);
    if fade <= 0 || past <= 0 {
        1.0
    } else {
        (fade - past).max(0) as f32 / fade as f32
    }
}

/// Output staging: a full-scale 16-bit sample at element level 127, part volume 127, pan centre plays at -9.43 dB per
/// channel on the reference (mono and stereo samples alike; docs/acceptance.md (c)).
pub(crate) fn staging() -> f32 {
    laws::gain_of(-9.43) as f32
}
