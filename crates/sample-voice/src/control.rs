// SPDX-License-Identifier: AGPL-3.0-or-later
//! The control step: every [`SUB`] frames each voice's envelopes, controllers, LFOs and glide become its filter's cutoff,
//! its step and its gains.
use alloc::boxed::Box;
use alloc::sync::Arc;

use crate::boxes::{self, Dest, DESTS, LIVE_DESTS, SPAN};
use crate::compiled::{Compiled, Driver, LfoReset, PHASE};
use crate::envelope::Stage;
use crate::filter::{design_high, FilterRate};
use crate::model::Model;
use crate::params::{Element, Param};
use crate::plan::Filter;
use crate::pool::{Pool, Rows, Voice};
use crate::{laws, lfo, measured, ELEMENT_LEVELS, MAX_LAYERS, MAX_SOUNDS, SUB};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;
use oscairn_sample_playback::{interp::kernel_for, simd::W, Streams, MAX_STEP};

const _: () = assert!(SUB == oscairn_sample_playback::PIECE && SUB.is_multiple_of(W));

/// A MIDI channel's controllers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Channel {
    /// -1..1
    pub bend: f32,
    pub wheel: f32,
    /// The sustain pedal, 0..127.
    pub pedal: f32,
    pub pressure: f32,
    pub foot: f32,
    pub breath: f32,
}

impl Default for Channel {
    /// The reference's rest values (the foot controller's and the breath's inferred).
    fn default() -> Self {
        Self { bend: 0.0, wheel: 0.0, pedal: 0.0, pressure: 0.0, foot: 1.0, breath: 1.0 }
    }
}

/// A 0..1 controller on the boxes' scale.
fn controller(x: f32) -> f32 {
    boxes::source((x * 127.0).round() as i32)
}

/// The box sources of the sound's own the caller sets (the reference's numbers, 5, 6 and 8-39).
pub const CONTROLS: usize = 40;

/// Part-level offsets, -64..63.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PartOffset {
    /// 8 index steps a unit, live and at note-on.
    Cutoff,
    /// 2 index steps a unit, at note-on.
    Attack,
    /// The same, on both decays.
    Decay,
    /// 2 level steps a unit, live and at note-on.
    Sustain,
    /// 2 index steps a unit, at the note-off.
    Release,
}
pub(crate) const PART_OFFSETS: usize = 5;

/// What the caller moves of a sound.
pub(crate) struct Moves {
    pub gain: f32,
    /// The caller's pan, as gains.
    pub pan: [f32; 2],
    /// The box sources of the sound's own, 0..1.
    pub controls: [f32; CONTROLS],
    /// Outside steps on each box destination, toward zero.
    pub offsets: [i32; DESTS],
    pub element_levels: [i32; ELEMENT_LEVELS],
    pub part: [i32; PART_OFFSETS],
    /// Bit `e`: element `e` (0..32) is muted (`On` = 0).
    pub element_muted: u32,
    /// Per-element pan delta in raw steps (-127..127).
    pub element_pan: [i16; ELEMENT_LEVELS],
    /// Per-element coarse tune delta in semitones (-96..96).
    pub element_coarse: [i16; ELEMENT_LEVELS],
    /// Per-element fine tune delta in cents (-200..200).
    pub element_fine_cents: [i16; ELEMENT_LEVELS],
    /// Per-element cutoff delta in raw steps (-1023..1023).
    pub element_cutoff: [i16; ELEMENT_LEVELS],
    /// Per-element resonance delta in raw steps (-127..127).
    pub element_resonance: [i16; ELEMENT_LEVELS],
    /// Bit `e`: element `e` has an active key/velocity range override.
    pub element_range_mask: u32,
    /// `[key_lo, key_hi, vel_lo, vel_hi]` when `element_range_mask` bit `e` is set.
    pub element_ranges: [[u8; 4]; ELEMENT_LEVELS],
    /// An offset or element level/cutoff/resonance is not zero.
    pub any: bool,
    /// Any per-element pan/pitch/mute override is active.
    pub any_element_edit: bool,
}

impl Default for Moves {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: [1.0; 2],
            // knobs at the reference's default
            controls: core::array::from_fn(|k| if (8..16).contains(&k) { 512.0 / 1023.0 } else { 0.0 }),
            offsets: [0; DESTS],
            element_levels: [0; ELEMENT_LEVELS],
            part: [0; PART_OFFSETS],
            element_muted: 0,
            element_pan: [0; ELEMENT_LEVELS],
            element_coarse: [0; ELEMENT_LEVELS],
            element_fine_cents: [0; ELEMENT_LEVELS],
            element_cutoff: [0; ELEMENT_LEVELS],
            element_resonance: [0; ELEMENT_LEVELS],
            element_range_mask: 0,
            element_ranges: [[0, 127, 1, 127]; ELEMENT_LEVELS],
            any: false,
            any_element_edit: false,
        }
    }
}

impl Moves {
    #[inline]
    pub fn part(&self, k: PartOffset) -> i32 {
        self.part[k as usize]
    }

    /// Whether element `element` is enabled and covers `(key, velocity)` under any per-element overrides.
    #[inline]
    pub fn element_allows(&self, element: usize, key: i32, velocity: i32) -> bool {
        if element < ELEMENT_LEVELS {
            if (self.element_muted >> element) & 1 != 0 {
                return false;
            }
            if (self.element_range_mask >> element) & 1 != 0 {
                let [klo, khi, vlo, vhi] = self.element_ranges[element];
                if key < i32::from(klo)
                    || key > i32::from(khi)
                    || velocity < i32::from(vlo)
                    || velocity > i32::from(vhi)
                {
                    return false;
                }
            }
        }
        true
    }
}

/// A part LFO oscillator: the sound's, or a note's own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Oscillator {
    /// The host's beat clock at its start.
    pub beat: f64,
    /// While its speed moves: the phase in cycles, integrated to an engine clock (None: not yet).
    phase: f64,
    clock: Option<i64>,
    /// The random speed's multiplier now, and its generator.
    speed: f32,
    random: u32,
}

impl Oscillator {
    pub fn new(random: u32) -> Self {
        Self { beat: 0.0, phase: 0.0, clock: None, speed: 1.0, random }
    }
    pub fn start(&mut self, l: &crate::compiled::PartLfo, beat: f64) {
        self.beat = beat;
        self.phase = l.phase;
        self.clock = None;
        self.speed = if l.sync.is_none() { lfo::random_speed(l.random_speed, &mut self.random) } else { 1.0 };
    }
    /// The phase at the engine clock, at `hz` since the last look (`moving`: past the start's lag).
    fn integrate(
        &mut self,
        l: &crate::compiled::PartLfo,
        start: i64,
        clock: i64,
        rate: f64,
        hz: f32,
        moving: bool,
    ) -> f64 {
        match self.clock {
            Some(at) if at >= start => {
                if clock > at && moving && hz > 0.0 {
                    let cycle = self.phase.floor();
                    self.phase += (clock - at) as f64 / rate * f64::from(hz * self.speed);
                    if l.random_speed > 0 && self.phase.floor() != cycle {
                        self.speed = lfo::random_speed(l.random_speed, &mut self.random);
                    }
                }
            }
            _ => self.phase = l.phase,
        }
        self.clock = Some(clock);
        self.phase
    }
}

/// A few values in place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct List<T, const N: usize> {
    items: [T; N],
    len: u8,
}

impl<T: Copy + Default, const N: usize> Default for List<T, N> {
    fn default() -> Self {
        Self { items: [T::default(); N], len: 0 }
    }
}
impl<T: Copy, const N: usize> List<T, N> {
    pub fn push(&mut self, x: T) {
        self.items[usize::from(self.len)] = x;
        self.len += 1;
    }
    pub fn swap_remove(&mut self, k: usize) {
        self.items.copy_within(usize::from(self.len) - 1..usize::from(self.len), k);
        self.len -= 1;
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
}
impl<T, const N: usize> core::ops::Deref for List<T, N> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.items[..usize::from(self.len)]
    }
}

/// An element voice: its pool and its id there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Layer {
    pub pool: u8,
    pub id: u16,
}

/// A region held back by a key-on delay, until an engine clock.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pending {
    pub region: u16,
    pub at: i64,
}

/// A note: one of the caller's voice slots.
#[derive(Clone)]
pub(crate) struct Slot {
    pub on: bool,
    pub key_up: bool,
    /// The note has regions that sound from its end.
    pub key_off: bool,
    pub sound: u8,
    pub channel: u8,
    pub key: u8,
    /// In steps, and on the 0-2047 scale.
    pub velocity: i32,
    pub velocity_fine: i32,
    pub layers: List<Layer, MAX_LAYERS>,
    pub pending: List<Pending, MAX_LAYERS>,
    /// The note's alternate pan side (false: the parameter's sign).
    pub other_side: bool,
    /// Portamento: cents the note starts from its pitch, cents a glide tick moves them.
    pub glide: f32,
    pub glide_step: f32,
    /// A mono part's held key whose voice was cut: the slot stays on, silent, until the key is up.
    pub mono_held: bool,
    /// The note-on's number: the newest held key of a mono part starts again.
    pub serial: u64,
    /// The part LFO that starts with each note.
    pub lfo: Oscillator,
    /// Drum kit: the alternate (choke) group (0: none), whether the key receives note-off, and fading from a choke.
    pub group: u8,
    pub receives_off: bool,
    pub choked: bool,
    /// Per-key pressure, 0..1.
    pub pressure: f32,
    pub model: Model,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            on: false,
            key_up: false,
            key_off: false,
            sound: 0,
            channel: 0,
            key: 0,
            velocity: 0,
            velocity_fine: 0,
            layers: List::default(),
            pending: List::default(),
            other_side: false,
            glide: 0.0,
            glide_step: 0.0,
            mono_held: false,
            serial: 0,
            lfo: Oscillator::new(1),
            group: 0,
            receives_off: false,
            choked: false,
            pressure: 0.0,
            model: Model::default(),
        }
    }
}

impl Slot {
    /// A layer ended, or the last pending one is gone: the note with it when nothing is left.
    pub fn settle(&mut self) {
        if self.layers.is_empty() && self.pending.is_empty() && !self.mono_held {
            self.on = false;
        }
    }
    pub fn drop_layer(&mut self, layer: Layer) {
        if let Some(k) = self.layers.iter().position(|&l| l == layer) {
            self.layers.swap_remove(k);
        }
        self.settle();
    }
}

/// A sound slot.
pub(crate) struct Sound {
    pub compiled: Option<Arc<Compiled>>,
    pub model: Model,
    pub moves: Moves,
    /// Its output bus, and whether its elements may split off to their own.
    pub bus: u8,
    pub split: bool,
    /// The engine clock its part LFO last started at (None: with the next note).
    pub lfo_start: Option<i64>,
    pub lfo: Oscillator,
    /// Each element group's next cycle position (an element).
    pub cycle: [u8; 8],
    /// The random elements' generator.
    pub draw: u32,
    /// The alternate pan side of the next note, and of the next key-off elements.
    pub other_side: bool,
    pub other_off_side: bool,
    /// A mono part's sounding note.
    pub mono_note: Option<u8>,
    /// Portamento: the last note's key in cents.
    pub glide_from: Option<f32>,
}

impl Sound {
    pub fn new(k: usize) -> Self {
        Self {
            compiled: None,
            model: Model::default(),
            moves: Moves::default(),
            bus: 0,
            split: true,
            lfo_start: None,
            lfo: Oscillator::new(0x9e37_79b9 ^ k as u32),
            cycle: [0; 8],
            draw: 0x2545_f491,
            other_side: false,
            other_off_side: false,
            mono_note: None,
            glide_from: None,
        }
    }
    /// As before any note.
    pub fn forget_notes(&mut self) {
        let random = self.lfo.random;
        let fresh = Self::new(0);
        self.lfo_start = None;
        self.lfo = Oscillator::new(random);
        self.cycle = fresh.cycle;
        self.draw = fresh.draw;
        self.other_side = false;
        self.other_off_side = false;
        self.mono_note = None;
        self.glide_from = None;
    }
}

/// What moves a voice through the controller boxes: its sound, what the caller moved of it, its channel and its key's
/// pressure.
#[derive(Clone, Copy)]
pub(crate) struct Steering<'a> {
    pub sound: &'a Compiled,
    pub moves: &'a Moves,
    pub channel: &'a Channel,
    pub pressure: &'a f32,
}

impl Steering<'_> {
    /// A box's source now, 0..1024.
    fn source(&self, driver: Driver) -> f32 {
        let Driver::Source(source) = driver else { return controller(*self.pressure) };
        match source {
            0 => (8192.0 + self.channel.bend * 8192.0).min(16383.0) / 16.0, // the 14-bit bend / 16 (measured)
            1 => controller(self.channel.wheel),
            2 => controller(self.channel.pressure),
            3 => controller(self.channel.foot),
            7 => controller(self.channel.breath),
            5 | 6 | 8.. => boxes::control_source(usize::from(source), self.moves.controls[usize::from(source)]),
            _ => 1024.0, // foot controller 2 rests at the top (measured: CC 4 does not move it)
        }
    }

    /// Whether anything may move a destination.
    #[inline]
    pub fn moves(&self, dest: Dest) -> bool {
        self.sound.boxed(dest) || self.moves.any
    }

    /// A destination's raw steps: its boxes (with the element's switch for each) and the sound's offset, each toward
    /// zero, the sum within +-span.
    pub fn steps(&self, e: Option<&Element>, dest: Dest) -> i32 {
        let mut steps = self.moves.offsets[dest as usize];
        if self.sound.boxed(dest) {
            for b in self.sound.boxes.iter().filter(|b| b.dest == dest && e.is_none_or(|e| b.on(e))) {
                steps += b.steps(self.source(b.driver));
            }
        }
        let span = i32::from(SPAN[dest as usize]);
        steps.clamp(-span, span)
    }

    /// The live destinations' steps for element `k`.
    fn live(&self, e: &Element, k: usize) -> [i32; LIVE_DESTS] {
        let mut steps: [i32; LIVE_DESTS] = core::array::from_fn(|d| self.moves.offsets[d]);
        if k < ELEMENT_LEVELS {
            steps[Dest::Level as usize] += self.moves.element_levels[k];
            steps[Dest::Cutoff as usize] += i32::from(self.moves.element_cutoff[k]);
            steps[Dest::Resonance as usize] += i32::from(self.moves.element_resonance[k]);
        }
        for b in self.sound.boxes.iter().filter(|b| (b.dest as usize) < LIVE_DESTS && b.on(e)) {
            steps[b.dest as usize] += b.steps(self.source(b.driver));
        }
        core::array::from_fn(|d| steps[d].clamp(-i32::from(SPAN[d]), i32::from(SPAN[d])))
    }

    /// The box outputs on the element LFO's pitch and amplitude depths, the mod wheel's ratios in.
    fn element_lfo(&self, e: &Element, ratios: [f32; 2]) -> [f32; 2] {
        let mut o = [0.0; 2];
        if ratios != [0.0; 2] {
            let c = controller(self.channel.wheel) * 0.125;
            o = ratios.map(|r| c * r);
        }
        if self.moves(Dest::ElfoPitch) || self.moves(Dest::ElfoAmp) {
            for (o, dest) in o.iter_mut().zip([Dest::ElfoPitch, Dest::ElfoAmp]) {
                *o += self.moves.offsets[dest as usize] as f32;
                for b in self.sound.boxes.iter().filter(|b| b.dest == dest && b.on(e)) {
                    *o += b.output(self.source(b.driver));
                }
            }
        }
        o
    }
}

/// All the engine knows but its pools.
pub(crate) struct Context {
    pub rate: f64,
    pub filter_rate: FilterRate,
    /// Frames rendered since construction.
    pub clock: i64,
    /// The host's beat clock and its tempo in beats a minute.
    pub beat: f64,
    pub tempo: f64,
    pub sounds: [Sound; MAX_SOUNDS],
    pub channels: [Channel; 16],
    /// MAX_VOICES of them, on the heap: the engine is built on the stack.
    pub slots: Box<[Slot]>,
    pub streams: Streams,
}

/// What the part LFO adds at a control step, beside what it set itself.
#[derive(Default)]
struct LfoMoves {
    /// Cents.
    pitch: f32,
    /// Index steps.
    cutoff: f32,
    /// Raw steps on the element LFO's speed.
    element_speed: f32,
}

impl Voice {
    /// The cutoff index before its boxes: the element's and the part offset.
    fn base_cutoff(&self, moves: &Moves) -> i32 {
        (self.base[Dest::Cutoff as usize] + 8 * moves.part(PartOffset::Cutoff)).clamp(0, 1023)
    }
    /// The cutoff index with its boxes and `more` steps.
    pub fn cutoff(&self, moves: &Moves, more: f32) -> f32 {
        (self.base_cutoff(moves) as f32 + self.moved[Dest::Cutoff as usize] as f32 + more).clamp(0.0, 1023.0)
    }
    /// A live destination with its boxes and `more` steps, within 0..`hi`.
    pub fn at(&self, dest: Dest, more: f32, hi: f32) -> f32 {
        ((self.base[dest as usize] + self.moved[dest as usize]) as f32 + more).clamp(0.0, hi)
    }
    fn reached(&self, dest: lfo::Dest) -> bool {
        self.lfo_reach >> dest as u8 & 1 != 0
    }

    /// The filter's rows at a cutoff index and a resonance.
    pub fn set_filter(
        &mut self,
        r: &mut Rows,
        i: usize,
        filter: Filter,
        kind: i32,
        cutoff: f32,
        resonance: i32,
        m: &Model,
    ) {
        r.damping[i] = m.filter_damping(resonance);
        if filter.spread() {
            r.top[i] = m.top_cents(kind, resonance);
        }
        self.set_cutoff(r, i, filter, kind, cutoff, resonance, m);
    }
    /// Its cutoff alone.
    pub fn set_cutoff(
        &mut self,
        r: &mut Rows,
        i: usize,
        filter: Filter,
        kind: i32,
        cutoff: f32,
        resonance: i32,
        m: &Model,
    ) {
        r.cutoff[i] = m.cutoff_cents(cutoff) + self.key_cents;
        if filter.spread() {
            r.offset[i] = laws::filter_offset_cents(kind, cutoff, resonance);
        }
        self.filter_moves = true;
    }

    /// A 16-frame fade, then the end (a shed).
    pub fn fade_fast(&mut self, r: &mut Rows, i: usize, clock: i64, rate: f64, model: &Model) {
        self.advance_amp(clock - 1, rate, model);
        self.cut_off(r, i, SUB as u32, 1e-9);
    }
    /// A straight fade over `frames` from now on.
    pub fn cut_off(&mut self, r: &mut Rows, i: usize, frames: u32, least: f64) {
        self.amp.fade(frames, least);
        self.releasing = true;
        self.steady = false;
        self.cut = true;
        r.set_chain(i, &self.amp.chain());
    }
}

/// A half damper element's release under the pedal: its release index moves from its own (pedal up) to the half damper
/// time (pedal down), in proportion to the pedal (measured: docs/acceptance.md (g)).
pub(crate) fn pedal_index(v: &Voice, pedal: f32) -> i32 {
    let down = v.half_damper.unwrap_or(v.release_base);
    (v.release_base as f32 + (down - v.release_base) as f32 * pedal / 127.0).round() as i32
}

impl Context {
    pub fn advance(&mut self, frames: i64) {
        self.clock += frames;
        self.beat += frames as f64 * self.tempo / (60.0 * self.rate);
    }

    /// The sound and the controllers of a voice. A live voice's sound is installed ([`crate::Engine::install`]).
    pub fn steering(&self, v: &Voice) -> Option<Steering<'_>> {
        let s = &self.sounds[usize::from(v.sound)];
        Some(Steering {
            sound: s.compiled.as_deref()?,
            moves: &s.moves,
            channel: &self.channels[usize::from(v.channel)],
            pressure: &self.slots[usize::from(v.slot)].pressure,
        })
    }

    /// The quiet end of a release: a released voice ends once its output gain is below -96 dBFS (a departure from the
    /// envelope's full span, docs/design.md). The bound on its output with its source at full scale, over the envelope:
    /// the element's constant gain, its element level (at the top when a box or the part LFO moves it), the note's
    /// volume, the sound's level and the louder side of the pans (the top when the part LFO pans), the filter's resonant
    /// peak (each section at its damping, the resonance at the top when a box or the part LFO moves it) and the element
    /// EQ's two bands' boosts. Returns the envelope level at which that product is -96 dBFS.
    pub fn quiet_level(&self, filter: Filter, v: &Voice) -> f32 {
        let Some(st) = self.steering(v) else { return 1e30 };
        let e = &st.sound.elements[usize::from(v.element)];
        let boxed = |b: &crate::compiled::ControllerBox| b.driver != Driver::Key && b.on(e);
        let reach = |dest: Dest, by: lfo::Dest| {
            if v.reached(by) || st.sound.boxes.iter().any(|b| b.dest == dest && boxed(b)) {
                127
            } else {
                v.at(dest, 0.0, 127.0) as i32
            }
        };
        let level = laws::level_gain(reach(Dest::Level, lfo::Dest::Level));
        let mut g =
            f64::from(v.level_rest) * 32768.0 * f64::from(level) * f64::from(v.volume) * f64::from(st.moves.gain);
        if !v.reached(lfo::Dest::Pan) && !st.sound.boxed(Dest::Pan) {
            g *= f64::from((v.pan[0] * st.moves.pan[0]).max(v.pan[1] * st.moves.pan[1]));
        }
        if filter != Filter::Thru {
            let damping = laws::filter_damping(reach(Dest::Resonance, lfo::Dest::Resonance));
            let peak = (1.0 / f64::from(damping)).max(1.0);
            g *= peak * peak * if filter.dual() { 2.0 } else { 1.0 };
        }
        if v.eq {
            let boost = (e.get(Param::EqGain1) - 64).max(0) + (e.get(Param::EqGain2) - 64).max(0);
            g *= laws::gain_of(f64::from(boost) * 0.375);
        }
        if g > 0.0 {
            (laws::gain_of(-96.0) / g) as f32
        } else {
            1e30
        }
    }

    /// One element voice into its release at a release index (from where its envelope stands); the cents envelopes enter
    /// theirs the first time.
    pub fn release(&self, p: &mut Pool, i: usize, index: i32) {
        let v = &mut p.voices[i];
        let Some(st) = self.steering(v) else { return };
        let (e, model) = (&st.sound.elements[usize::from(v.element)], &self.slots[usize::from(v.slot)].model);
        v.advance_amp(self.clock - 1, self.rate, model);
        // the releases' boxes, read now (measured: the wheel's value at the note-off counts)
        if !matches!(v.amp.stage, Stage::Done | Stage::Fade) {
            v.amp.again = v.amp.stage == Stage::Release;
            v.amp.release_time = (index + st.steps(Some(e), Dest::AegRelease)).clamp(0, 127);
            v.amp.enter(Stage::Release, self.rate, model);
        }
        p.rows.set_chain(i, &v.amp.chain());
        if !v.releasing {
            for (c, dest) in [(&mut v.filter_envelope, Dest::FegRelease), (&mut v.pitch_envelope, Dest::PegRelease)] {
                c.times[4] = (i32::from(c.times[4]) + st.steps(Some(e), dest)).clamp(0, 127) as i16;
                c.release(self.clock - 1, self.rate);
            }
        }
        v.releasing = true;
        v.steady = false;
        v.quiet = self.quiet_level(p.plan.filter, v);
    }

    /// The part LFO at this control step, for a voice it reaches: the oscillator through the element's slots, in raw steps
    /// added to the moved parameters before their limits.
    #[inline(never)]
    fn part_lfo(&mut self, p: &mut Pool, i: usize, pan_moved: i32) -> LfoMoves {
        let v = &mut p.voices[i];
        let Sound { compiled: Some(sound), moves, lfo_start, lfo: shared, .. } = &mut self.sounds[usize::from(v.sound)]
        else {
            return LfoMoves::default();
        };
        let slot = &mut self.slots[usize::from(v.slot)];
        let st = Steering { sound, moves, channel: &self.channels[usize::from(v.channel)], pressure: &slot.pressure };
        let l = &sound.lfo;
        let e = &sound.elements[usize::from(v.element)];
        let (start, oscillator) = match l.reset {
            LfoReset::EachOn => (v.start, &mut slot.lfo),
            _ => (lfo_start.unwrap_or(-1), shared),
        };
        let t = ((self.clock - start) as f64 / self.rate - f64::from(slot.model.part_lfo_lag_seconds)).max(0.0);
        // the phase: the free rate from the start's seconds, or, tempo synced, from the beats since the start, so a tempo
        // change does not jump it
        let speed_moves = st.moves(Dest::LfoSpeed);
        let mut phase = if let Some(cycles) = l.sync {
            l.phase + (self.beat - oscillator.beat) * cycles
        } else if l.random_speed > 0 || speed_moves {
            let hz =
                if speed_moves { lfo::hz((l.raw_speed + st.steps(None, Dest::LfoSpeed)).clamp(0, 63)) } else { l.hz };
            oscillator.integrate(l, start, self.clock, self.rate, hz, t > 0.0)
        } else {
            l.phase + t * f64::from(l.hz)
        };
        if l.one_shot {
            // measured: the cycle counts from the start (a delay or fade in does not lengthen it); a saw up holds its top
            phase = phase.min(l.phase + 1.0 - 1e-9);
        }
        if l.reset == LfoReset::Off {
            phase += PHASE[e[Param::PlfoPhaseOffset] as usize];
        }
        let seed = (start as u32).wrapping_mul(2_654_435_761).wrapping_add(u32::from(v.sound));
        let w = l.envelope.at(t as f32) * l.wave.at(phase, seed);
        let mut x = [0.0; lfo::DESTS];
        for (s, ratio) in l.slots.iter().zip(v.lfo_ratios) {
            let Some(ratio) = ratio else { continue };
            let mut depth = s.depth;
            if s.moved {
                let dest = [Dest::LfoDepth1, Dest::LfoDepth2, Dest::LfoDepth3][usize::from(s.number)];
                depth = s.dest.depth((s.raw_depth + st.steps(Some(e), dest)).clamp(0, 127));
            }
            // the element's depth ratio (cutoff, level, resonance measured; pitch and pan unscaled)
            if !matches!(s.dest, lfo::Dest::Pitch | lfo::Dest::Pan) {
                depth *= ratio;
            }
            x[s.dest as usize] += depth * w;
        }
        let by = |dest: lfo::Dest| x[dest as usize];
        let filter = p.plan.filter;
        if filter != Filter::Thru && (v.reached(lfo::Dest::Cutoff) || v.reached(lfo::Dest::Resonance)) {
            let cutoff = v.cutoff(moves, by(lfo::Dest::Cutoff));
            let resonance = v.at(Dest::Resonance, by(lfo::Dest::Resonance), 127.0) as i32;
            v.set_filter(&mut p.rows, i, filter, e.get(Param::FilType), cutoff, resonance, &slot.model);
        }
        if v.reached(lfo::Dest::Level) {
            let level = v.at(Dest::Level, by(lfo::Dest::Level), 127.0) as i32;
            v.level = v.level_rest * laws::level_gain(level);
        }
        if v.reached(lfo::Dest::Pan) {
            let pan = ((v.pan_raw + pan_moved) as f32 + by(lfo::Dest::Pan)).clamp(1.0, 127.0);
            v.pan = slot.model.pan_gains(pan as i32);
        }
        LfoMoves {
            pitch: by(lfo::Dest::Pitch),
            cutoff: by(lfo::Dest::Cutoff),
            element_speed: by(lfo::Dest::ElementSpeed),
        }
    }

    /// One voice's control step (`grid`: at a control frame; else the first piece of a voice started between two): the
    /// envelopes to this frame, the filter's cutoff, the pitch and the gains. Whether its stream was late: it is shed.
    #[inline]
    pub fn control(&mut self, p: &mut Pool, i: usize, grid: bool) -> bool {
        let v = &p.voices[i];
        // sustaining, nothing moving: nothing to do
        if v.steady && !v.dirty && !v.fresh && !v.reader.late() {
            return false;
        }
        self.control_moving(p, i, grid)
    }

    fn control_moving(&mut self, p: &mut Pool, i: usize, grid: bool) -> bool {
        let filter = p.plan.filter;
        let (clock, rate) = (self.clock, self.rate);
        let slot = usize::from(p.voices[i].slot);
        // by reference: the slot is read only where a step needs its model
        let model = &self.slots[slot].model;
        let late = grid && p.voices[i].reader.late();
        if late {
            let v = &mut p.voices[i];
            v.reader.give_up();
            if v.amp.stage != Stage::Done {
                v.fade_fast(&mut p.rows, i, clock, rate, model);
            }
        }
        if grid {
            let v = &mut p.voices[i];
            v.advance_amp(clock - 1, rate, model);
            if v.pedal_release && !v.releasing && v.amp.stage == Stage::Sustain {
                let index = pedal_index(v, self.channels[usize::from(v.channel)].pedal);
                self.release(p, i, index);
            }
        }
        let v = &mut p.voices[i];
        v.dirty = false;
        let fresh = core::mem::take(&mut v.fresh);
        if grid {
            p.rows.set_chain(i, &v.amp.chain());
            v.filter_envelope.advance(clock, rate);
            v.pitch_envelope.advance(clock, rate);
        }
        // the cents envelopes at this frame (a voice started between control frames reads its hold level)
        let filter_cents = v.filter_envelope.cents as f32;
        let mut pitch = v.pitch_envelope.cents as f32;

        // The controller boxes, in raw steps or cents from the bases.
        let Some(st) = self.steering(v) else { return late };
        let e = &st.sound.elements[usize::from(v.element)];
        let (mut pan_moved, mut part_pitch, mut elfo) = (0, 0.0, [0.0; 2]);
        let mut elfo_filter = 0.0;
        // (a voice moved before its sound's offsets went back to zero is put back too: `mods` stays set)
        let filter_boxed = v.mods && st.moves(Dest::ElfoFilter);
        if v.mods {
            let moved = st.live(e, usize::from(v.element));
            if moved != v.moved || fresh {
                v.moved = moved;
                if filter != Filter::Thru {
                    let (cutoff, resonance) = (v.cutoff(st.moves, 0.0), v.at(Dest::Resonance, 0.0, 127.0) as i32);
                    v.set_filter(&mut p.rows, i, filter, e.get(Param::FilType), cutoff, resonance, model);
                    if filter.fixed_high() {
                        let hz = laws::filter_cutoff_hz(v.at(Dest::Hpf, 0.0, 1023.0) as i32, v.high_cents);
                        let section = design_high(hz, f64::from(model.filter_top_hz), &self.filter_rate);
                        p.rows.sections[1].set(i, &section);
                    }
                }
                v.level = v.level_rest * laws::level_gain(v.at(Dest::Level, 0.0, 127.0) as i32);
                if v.releasing {
                    v.quiet = self.quiet_level(filter, v);
                }
            }
            let elem = usize::from(v.element);
            let elem_pan = if elem < ELEMENT_LEVELS { i32::from(st.moves.element_pan[elem]) } else { 0 };
            if st.moves(Dest::Pan) || st.moves.any_element_edit || elem_pan != 0 {
                pan_moved = st.steps(Some(e), Dest::Pan) + elem_pan;
                if !v.reached(lfo::Dest::Pan) {
                    v.pan = model.pan_gains((v.pan_raw + pan_moved).clamp(1, 127));
                }
            }
            elfo = st.element_lfo(e, v.elfo_ratios);
            if filter_boxed {
                elfo_filter = st.steps(Some(e), Dest::ElfoFilter) as f32;
            }
            if st.moves(Dest::PartPitch) {
                part_pitch = st.steps(None, Dest::PartPitch) as f32;
            }
        }
        // ... and on the element LFO's speed
        let elfo_speed = (v.mods && st.moves(Dest::ElfoSpeed)).then(|| st.steps(Some(e), Dest::ElfoSpeed) as f32);
        let bend = st.channel.bend;
        let bend_cents = bend.abs() * st.sound.bend[usize::from(bend >= 0.0)] * 100.0;
        let sound_gain = [st.moves.gain * st.moves.pan[0], st.moves.gain * st.moves.pan[1]];

        let part = if v.lfo_reach != 0 { self.part_lfo(p, i, pan_moved) } else { LfoMoves::default() };
        let (v, model) = (&mut p.voices[i], &self.slots[slot].model);
        let moves = &self.sounds[usize::from(v.sound)].moves;
        let mut lfo_cents = part.pitch;
        let mut lfo_gain = 1.0;
        let [elfo_pitch, elfo_amp] = elfo.map(|o| o.min(8192.0));
        let elfo_on = elfo_pitch > 32.0 || elfo_amp > 0.0 || elfo_filter != 0.0;
        if elfo_on {
            // the element LFO (reference mode): a triangle from note-on, falling from zero
            let phase = if elfo_speed.is_some() || v.reached(lfo::Dest::ElementSpeed) {
                let hz = lfo::element_hz(model.element_lfo_hz, part.element_speed + elfo_speed.unwrap_or(0.0));
                if grid && !fresh && hz > 0.0 {
                    let next = v.elfo_phase + SUB as f32 * hz / rate as f32;
                    v.elfo_phase = next - next.floor();
                }
                v.elfo_phase
            } else {
                let cycles = (clock - v.start) as f64 * f64::from(model.element_lfo_hz) / rate;
                (cycles - cycles.floor()) as f32
            };
            let w = if phase < 0.25 {
                -4.0 * phase
            } else if phase < 0.75 {
                4.0 * phase - 2.0
            } else {
                4.0 - 4.0 * phase
            };
            if elfo_pitch > 32.0 {
                lfo_cents += 0.5 * lfo::element_pitch_cents(elfo_pitch) * w;
            }
            if elfo_amp > 0.0 {
                // measured: a negative net depth plays no modulation (and cancels positive boxes)
                let db = lfo::element_amp_db(elfo_amp);
                lfo_gain = 10f32.powf(-db * 2.0 * phase.min(1.0 - phase) / 20.0);
            }
            if elfo_filter != 0.0 && filter != Filter::Thru {
                let cutoff = v.cutoff(moves, part.cutoff + elfo_filter * w);
                p.rows.cutoff[i] = model.cutoff_cents(cutoff) + v.key_cents;
                v.filter_moves = true;
            }
        } else if filter_boxed
            && filter != Filter::Thru
            && !v.reached(lfo::Dest::Cutoff)
            && !v.reached(lfo::Dest::Resonance)
        {
            p.rows.cutoff[i] = model.cutoff_cents(v.cutoff(moves, 0.0)) + v.key_cents;
            v.filter_moves = true;
        }
        if filter != Filter::Thru && filter_cents != v.designed_cents {
            v.designed_cents = filter_cents;
            p.rows.envelope_cents[i] = filter_cents;
            v.filter_moves = true;
        }

        // the pitch: the envelope, the LFOs, the bend, the boxes and the glide
        let elem = usize::from(v.element);
        let moved = if v.mods { v.moved[Dest::Coarse as usize] + v.moved[Dest::Fine as usize] } else { 0 };
        let elem_pitch = if elem < ELEMENT_LEVELS && moves.any_element_edit {
            i32::from(moves.element_coarse[elem]) * 100 + i32::from(moves.element_fine_cents[elem])
        } else {
            0
        };
        pitch = pitch + lfo_cents + bend_cents + part_pitch + moved as f32 + elem_pitch as f32;
        if v.glide != 0.0 {
            // less a step at each tick of the engine's glide clock since the voice started
            let tick = f64::from(model.glide_tick_seconds) * rate;
            let ticks = (clock as f64 / tick).floor() - (v.start as f64 / tick).floor();
            let left = v.glide.abs() - v.glide_step * ticks as f32;
            if left > 0.0 {
                pitch += left.copysign(v.glide);
            } else {
                v.glide = 0.0;
            }
        }
        if pitch != v.set_pitch || fresh {
            v.set_pitch = pitch;
            let step = (v.base_step * (f64::from(pitch) / 1200.0).exp2()).min(MAX_STEP);
            // the kernel for this transposition (at 44.1 kHz)
            let kernel = kernel_for(measured::kernel_cutoff(step * rate / laws::REFERENCE_RATE));
            p.heads.set_step(i, step, kernel, fresh);
        } else {
            p.heads.hold(i);
        }

        let muted = elem < ELEMENT_LEVELS && (moves.element_muted >> elem) & 1 != 0;
        let gain = if muted { 0.0 } else { v.level * v.volume * lfo_gain * if v.inverted { -1.0 } else { 1.0 } };
        let mut still = true;
        for side in 0..2 {
            let to = gain * v.pan[side] * sound_gain[side];
            let (now, ramp) = (&mut p.rows.gain[side][i], &mut p.rows.gain_ramp[side][i]);
            if fresh {
                *now = to;
            }
            *ramp = (to - *now) * (1.0 / SUB as f32);
            still &= *ramp == 0.0;
        }
        // steady: the next control steps would change nothing until an event marks the voice dirty
        v.steady = grid
            && still
            && v.amp.stage == Stage::Sustain
            && !v.filter_envelope.moving()
            && !v.pitch_envelope.moving()
            && !elfo_on
            && v.lfo_reach == 0
            && p.heads.steady(i)
            && v.glide == 0.0;
        late
    }
}
