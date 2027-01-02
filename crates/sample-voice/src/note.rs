// SPDX-License-Identifier: AGPL-3.0-or-later
//! Note-ons: which regions a note starts, and what a layer starts as.
use crate::boxes::Dest;
use crate::compiled::{cross_fade_gain, staging, Compiled, LfoReset};
use crate::control::{Channel, Context, Layer, PartOffset, Pending, Slot, Steering};
use crate::engine::Engine;
use crate::envelope::{AmpEnvelope, CentsEnvelope};
use crate::eq::Eq;
use crate::filter::design_high;
use crate::laws::{self, TimeScaling};
use crate::params::{Element, Param};
use crate::plan::Filter;
use crate::pool::Voice;
use crate::sound::MAX_ELEMENTS;
use crate::{lfo, measured, MAX_LAYERS, MAX_SOUNDS, MAX_VOICES};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;
use oscairn_sample_playback::{Reader, MAX_STEP};

/// The linear congruential generator of the random draws.
fn next_random(x: &mut u32) -> u32 {
    *x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *x
}

fn index(x: i32) -> i32 {
    x.clamp(0, 127)
}

/// A set of elements.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Elements(u128);

const _: () = assert!(MAX_ELEMENTS <= 128);

impl Elements {
    const ALL: Self = Self(u128::MAX);
    fn add(&mut self, e: usize) {
        self.0 |= 1 << e;
    }
    fn has(self, e: usize) -> bool {
        self.0 >> e & 1 != 0
    }
    fn iter(self) -> impl Iterator<Item = usize> {
        (0..MAX_ELEMENTS).filter(move |&e| self.has(e))
    }
}

/// An element's trigger mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger {
    Normal,
    Legato,
    KeyOff,
    Cycle,
    Random,
    /// By the part's switches: both off, 1 on, 2 on.
    Switch(u8),
}

fn trigger(e: &Element) -> Trigger {
    match e[Param::TriggerMode] {
        1 => Trigger::Legato,
        2 => Trigger::KeyOff,
        3 => Trigger::Cycle,
        4 => Trigger::Random,
        k @ 5..=7 => Trigger::Switch(k as u8 - 5),
        _ => Trigger::Normal,
    }
}

impl Context {
    /// Whether a part plays one note at a time now. The reference encodes 0 mono, 1 poly; box 53 adds raw steps to that
    /// mode (measured: negative to mono, positive to poly).
    pub(crate) fn is_mono(&self, sound: usize, channel: usize) -> bool {
        self.sounds[sound]
            .compiled
            .as_deref()
            .is_some_and(|s| i32::from(!s.mono) + self.steps_at(s, sound, channel, None, Dest::MonoPoly) <= 0)
    }

    /// A destination read when a note starts.
    fn steps_at(&self, s: &Compiled, sound: usize, channel: usize, e: Option<&Element>, dest: Dest) -> i32 {
        let channel: &Channel = &self.channels[channel];
        Steering { sound: s, moves: &self.sounds[sound].moves, channel, pressure: &0.0 }.steps(e, dest)
    }

    /// Which elements a note starts, by each element's trigger mode and group (the fork's law, measured there: K51, xa1):
    /// normal elements always, and switch elements by the part's switches 1 and 2 at the note (on from half way); cycle,
    /// per group the next element in order that covers the note, from where the group left off (a note no cycle element
    /// of the group covers starts it over); random, per group one 8-bit draw r taking the (r n / 255)th of the n covering
    /// elements (the draw of 255 takes the part's first element if it is one of them, else none). Legato elements play
    /// only in a mono part, on a note while another key is held (a held key started again counts itself), in a group with
    /// a plain element (normal, cycle, random or a switch element whose switch is on, whatever its limits); the group's
    /// plain elements give way to them, cycle and random play on. `legato`: another key of the sound is held.
    fn select(&mut self, s: &Compiled, sound: usize, key: i32, velocity: i32, legato: bool) -> Elements {
        let state = &mut self.sounds[sound];
        let [first, second] = [16, 17].map(|k| state.moves.controls[k] >= 0.5);
        let switched_on = |t| match t {
            Trigger::Switch(k) => [!first && !second, first, second][usize::from(k)],
            _ => true,
        };
        let group = |e: usize| s.elements[e][Param::ElementGroup] as usize - 1;
        let mode = |e: usize| trigger(&s.elements[e]);
        // present: the part's elements (the unused element slots are none)
        let (mut present, mut covering) = (Elements::default(), Elements::default());
        for r in &s.regions {
            let elem = usize::from(r.element);
            present.add(elem);
            if r.covers(key, velocity) && state.moves.element_allows(elem, key, velocity) {
                covering.add(elem);
            }
        }
        let (mut plain, mut has_legato) = ([false; 8], [false; 8]);
        for e in present.iter() {
            plain[group(e)] |= !matches!(mode(e), Trigger::Legato | Trigger::KeyOff) && switched_on(mode(e));
        }
        let mut plays = Elements::default();
        for g in 0..8 {
            let of = |t| {
                let mut set = Elements::default();
                covering.iter().filter(|&e| group(e) == g && mode(e) == t).for_each(|e| set.add(e));
                set
            };
            has_legato[g] = of(Trigger::Legato) != Elements::default();
            let cycle = of(Trigger::Cycle);
            let from = usize::from(state.cycle[g]);
            state.cycle[g] = match cycle.iter().find(|&e| e >= from).or(cycle.iter().next()) {
                Some(e) => {
                    plays.add(e);
                    ((e + 1) % MAX_ELEMENTS) as u8
                }
                None => 0,
            };
            let random = of(Trigger::Random);
            let n = random.iter().count() as u32;
            if n > 0 {
                let k = (next_random(&mut state.draw) >> 24) * n / 255;
                match random.iter().nth(k as usize) {
                    Some(e) => plays.add(e),
                    None if random.has(0) && s.elements[0][Param::ElementNumber] == 1 => plays.add(0),
                    None => {}
                }
            }
        }
        let legato = s.mono && legato;
        for e in covering.iter() {
            let on = match mode(e) {
                Trigger::Legato => legato && plain[group(e)],
                Trigger::KeyOff => true, // it starts at the note's end, legato or not
                Trigger::Cycle | Trigger::Random => false,
                t => switched_on(t) && !(legato && has_legato[group(e)]),
            };
            if on {
                plays.add(e);
            }
        }
        plays
    }

    /// Frames a region is held back by its element's key-on delay: a note length at the host's tempo, or a time.
    fn key_on_delay(&self, s: &Compiled, sound: usize, channel: usize, e: &Element) -> i64 {
        let note = e.get(Param::KeyOnDelayNote);
        let seconds = if note != 0 {
            f64::from(lfo::note_beats(note)) * (60.0 / self.tempo)
        } else {
            let time = e.get(Param::KeyOnDelay) + self.steps_at(s, sound, channel, Some(e), Dest::KeyOnDelay);
            laws::key_on_delay_seconds(index(time))
        };
        (seconds * self.rate).round() as i64
    }
}

/// The parameters of a pitch or filter envelope, one after another in the element from its hold time.
struct CentsParams {
    hold: Param,
    depth: Param,
    depth_box: Dest,
    /// Boxes on the hold, attack, decay 1 and decay 2 times.
    time_boxes: [Dest; 4],
    /// Segments, velocity, key follow, center.
    scaling: Param,
    velocity_depth: Param,
    velocity_curve: Param,
    /// The envelope's full step over the pitch envelope's.
    scale: f64,
    filter: bool,
}

const PITCH: CentsParams = CentsParams {
    hold: Param::PitchEgHold,
    depth: Param::PitchEgDepth,
    depth_box: Dest::PegDepth,
    time_boxes: [Dest::PegHold, Dest::PegAttack, Dest::PegDecay1, Dest::PegDecay2],
    scaling: Param::PitchEgVelTimeSegments,
    velocity_depth: Param::PitchEgVelDepth,
    velocity_curve: Param::PitchEgVelDepthCurve,
    scale: 1.0,
    filter: false,
};
const FILTER: CentsParams = CentsParams {
    hold: Param::FilEgHold,
    depth: Param::FilEgDepth,
    depth_box: Dest::FegDepth,
    time_boxes: [Dest::FegHold, Dest::FegAttack, Dest::FegDecay1, Dest::FegDecay2],
    scaling: Param::FilEgVelTimeSegments,
    velocity_depth: Param::FilEgVelDepth,
    velocity_curve: Param::FilEgVelDepthCurve,
    scale: 2.0,
    filter: true,
};

impl CentsParams {
    fn start(&self, e: &Element, st: &Steering, key: i32, velocity: i32, clock: i64, rate: f64) -> CentsEnvelope {
        let mut t: [i32; 5] = e.run(self.hold);
        for (t, &dest) in t.iter_mut().zip(&self.time_boxes) {
            *t = index(*t + st.steps(Some(e), dest));
        }
        let [segments, by_velocity, key_follow, center] = e.run(self.scaling);
        if by_velocity != 0 || key_follow != 0 {
            // shortcut (the fork's): the release gets the whole key shift
            let scaling = TimeScaling { segments, velocity: by_velocity, key_follow, center, release_adjust: 127 };
            let by = laws::time_shifts(&scaling, key, velocity);
            for (t, by) in t[1..].iter_mut().zip([by.attack, by.decay, by.decay, by.release]) {
                *t = index(*t - by);
            }
        }
        let depth = (e.get(self.depth) + st.steps(Some(e), self.depth_box)).clamp(-64, 63);
        let share =
            laws::filter_depth_velocity_factor(e.get(self.velocity_depth), e.get(self.velocity_curve), velocity);
        let levels = core::array::from_fn(|k| {
            let cents = laws::pitch_level_cents(e.after(self.hold, 5 + k), depth);
            (f64::from(cents) * self.scale * f64::from(share)) as f32
        });
        CentsEnvelope::new(t, levels, self.filter, clock, rate)
    }
}

fn amp_envelope(e: &Element, st: &Steering, slot: &Slot, key: i32, clock: i64, rate: f64) -> AmpEnvelope {
    let [segments, velocity, key_follow, center, release_adjust] = e.run(Param::AmpEgVelTimeSegments);
    let by =
        laws::time_shifts(&TimeScaling { segments, velocity, key_follow, center, release_adjust }, key, slot.velocity);
    let part = |k| 2 * st.moves.part(k);
    let steps = |dest| st.steps(Some(e), dest);
    let attack = index(e.get(Param::AmpEgAttack) + part(PartOffset::Attack));
    // the decays' boxes are added to the element's times, and the sum clamps before the time scaling
    let decay = |p, dest| index(index(index(e.get(p) + part(PartOffset::Decay)) + steps(dest)) - by.decay);
    let times = [
        index(attack + steps(Dest::AegAttack) - by.attack),
        decay(Param::AmpEgDecay1, Dest::AegDecay1),
        decay(Param::AmpEgDecay2, Dest::AegDecay2),
    ];
    let levels = [
        e.get(Param::AmpEgInitialLevel),
        e.get(Param::AmpEgAttackLevel),
        e.get(Param::AmpEgDecay1Level),
        index(e.get(Param::AmpEgDecay2Level) + part(PartOffset::Sustain)),
    ];
    AmpEnvelope::new(times, index(e.get(Param::AmpEgRelease) - by.release), levels, clock, rate, &slot.model)
}

/// The layer's constant gain but its element's level: velocity, level scaling, the region's level, staging.
fn constant_gain(e: &Element, region_level: i32, filtered: bool, slot: &Slot, key: i32) -> f32 {
    let [sensitivity, offset, curve] = e.run(Param::AmpVelSens);
    let mut g = if let Some(vg) = slot.model.vel_gain(slot.velocity) {
        vg
    } else {
        laws::Velocity { sensitivity, offset, curve }.gain(slot.velocity_fine)
    };
    let offsets = e.run::<4>(Param::AmpScalingOffset1);
    let key_follow = e.get(Param::AmpKeyFollow);
    if key_follow != 0 || offsets != [0; 4] {
        let keys = e.run(Param::AmpScalingKey1);
        g *= laws::level_scaling_gain(
            &laws::LevelScaling { keys, offsets, key_follow, level: e.get(Param::AmpLevel) },
            key,
        );
    }
    g *= 10f32.powf(region_level as f32 / 100.0 * 0.05);
    g *= staging() / 32768.0; // 16-bit sample values to full scale
    g *= cross_fade_gain(e, slot.velocity);
    let model = &slot.model;
    if model.output_gain_db != 0.0 {
        g *= 10f32.powf(model.output_gain_db / 20.0);
    }
    if filtered {
        g *= laws::filter_gain(e.get(Param::FilGain));
        // element EQ Boost6/12/18: a flat +6.02/+12.04/+18.06 dB; bypassed with the filter thru (measured)
        if let k @ 2..=4 = e.get(Param::EqType) {
            g *= (1 << (k - 1)) as f32;
        }
    } else if e[Param::ElementNumber] >= 2 {
        g *= laws::gain_of(f64::from(model.thru_element_db)) as f32;
    }
    g
}

impl Engine {
    /// A note on a voice slot: `velocity` 0..1. The slot's earlier note ends at once.
    pub fn note_on(&mut self, voice: usize, sound: usize, channel: usize, key: i32, velocity: f32) {
        if voice >= MAX_VOICES {
            self.count_skipped(); // no slot: the note is refused
            return;
        }
        if sound >= MAX_SOUNDS {
            return;
        }
        self.kill(voice);
        let Some(s) = &self.cx.sounds[sound].compiled else { return };
        let played = ((velocity * 127.0).round() as i32).clamp(1, 127);
        // the part's velocity sensitivity: what every law and the velocity limits see (measured)
        let (fine, steps) = s.velocity_of(played);
        self.start_note(voice, sound, channel & 15, key.clamp(0, 127), steps, fine, false);
    }

    /// A note-on once the velocity laws are read (also a mono part's restart): the slot, the part LFO's reset, the mono
    /// cut, the element selection and the regions.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_note(
        &mut self,
        voice: usize,
        sound: usize,
        channel: usize,
        key: i32,
        velocity: i32,
        velocity_fine: i32,
        restart: bool,
    ) {
        let Some(s) = self.cx.sounds[sound].compiled.clone() else { return };
        self.serial += 1;
        let cx = &mut self.cx;
        let mut slot = Slot {
            sound: sound as u8,
            channel: channel as u8,
            key: key as u8,
            velocity,
            velocity_fine,
            serial: self.serial,
            model: cx.sounds[sound].model, // latched for this note's lifetime
            ..Slot::default()
        };
        let others_held = (cx.slots.iter().enumerate())
            .any(|(k, o)| k != voice && o.on && usize::from(o.sound) == sound && !o.key_up);
        // the part LFO (measured): reset off, one oscillator from the sound's first note on; first on, one oscillator
        // started again at a note while no other key of the sound is down; each on, every note its own from its start
        if !s.lfo.slots.is_empty() {
            let state = &mut cx.sounds[sound];
            match s.lfo.reset {
                LfoReset::EachOn => {
                    let seed = (cx.clock as u32).wrapping_mul(2_654_435_761)
                        ^ (voice as u32 + 1).wrapping_mul(2_246_822_519)
                        ^ sound as u32;
                    slot.lfo = crate::control::Oscillator::new(seed);
                    slot.lfo.start(&s.lfo, cx.beat);
                }
                reset if state.lfo_start.is_none() || (reset == LfoReset::FirstOn && !others_held) => {
                    state.lfo_start = Some(cx.clock);
                    state.lfo.start(&s.lfo, cx.beat);
                }
                _ => {}
            }
        }
        cx.slots[voice] = slot;
        if cx.is_mono(sound, channel) {
            // the note cuts the sound's other notes' element voices (the 6 ms off time; the fork's law, measured there:
            // K54, xa1), and the newest held key starts again when the sounding note ends
            let cut = (0.006 * cx.rate + 0.5) as u32;
            for k in 0..MAX_VOICES {
                let o = &self.cx.slots[k];
                if k == voice || !o.on || usize::from(o.sound) != sound {
                    continue;
                }
                self.choke(k, cut);
                // a key still held: the slot stays on, silent, for the restart (a key already up is releasing: it ends)
                let o = &mut self.cx.slots[k];
                if !o.key_up {
                    o.mono_held = true;
                    o.on = true;
                }
            }
            self.cx.sounds[sound].mono_note = Some(voice as u8);
        }
        let cx = &mut self.cx;
        // portamento (measured, docs/acceptance.md (w)): from the sound's last note's key, full-time or (fingered) while
        // another key of the sound is down; rate 2 and time 2 start at most an octave away; time 0 does not glide
        let time = index(s.portamento.time + cx.steps_at(&s, sound, channel, None, Dest::PortaTime));
        let cents = 100.0 * key as f32;
        let from = cx.sounds[sound].glide_from.replace(cents);
        if let Some(from) = from.filter(|_| time != 0 && (s.portamento.full_time || others_held || restart)) {
            let mode = s.portamento.mode;
            let reach = if mode >= 2 { 1200.0 } else { f32::INFINITY };
            let slot = &mut cx.slots[voice];
            slot.glide = (from - cents).clamp(-reach, reach);
            let rate = measured::portamento_index(time, mode, f64::from(slot.glide));
            let tick = f64::from(slot.model.glide_tick_seconds);
            slot.glide_step = (measured::portamento_cents_per_second(rate) * tick) as f32;
        }
        // a legato note (a mono part's note while another key is held, and a held key started again) counts itself; a
        // kit's keys are one per key: every region its key and velocity reach plays
        let plays = if s.select && !s.kit {
            cx.select(&s, sound, key, velocity, others_held || restart)
        } else {
            Elements::ALL
        };
        // alternate pan (measured, docs/acceptance.md (v)): the sound's side for this note, the parameter's sign the first
        // note after the sound is installed or reset, flipped at every note-on (a note-off does not flip it)
        let other_side = &mut cx.sounds[sound].other_side;
        cx.slots[voice].other_side = *other_side;
        *other_side = !*other_side;
        if s.kit {
            self.choke_group(voice, sound, &s, key, velocity);
        }
        for (i, r) in s.regions.iter().enumerate() {
            let elem = usize::from(r.element);
            if !r.covers(key, velocity)
                || !plays.has(elem)
                || !self.cx.sounds[sound].moves.element_allows(elem, key, velocity)
            {
                continue;
            }
            let cx = &mut self.cx;
            let slot = &mut cx.slots[voice];
            if slot.layers.len() + slot.pending.len() >= MAX_LAYERS {
                self.count_skipped();
                continue;
            }
            let e = &s.elements[usize::from(r.element)];
            if trigger(e) == Trigger::KeyOff {
                slot.key_off = true; // sounds from the key's release
                continue;
            }
            let delay = cx.key_on_delay(&s, sound, channel, e);
            let slot = &mut cx.slots[voice];
            if delay <= 0 {
                let side = slot.other_side;
                self.start_layer(voice, &s, i, side);
            } else {
                slot.pending.push(Pending { region: i as u16, at: cx.clock + delay });
            }
        }
        let has_zen = self.zen.has_slot(voice);
        let slot = &mut self.cx.slots[voice];
        self.pending_slots += u32::from(!slot.pending.is_empty());
        slot.on = !slot.layers.is_empty() || slot.key_off || !slot.pending.is_empty() || has_zen;
    }

    /// Drum kit: alternate groups (1..127) and per-key single assign fade earlier notes on the same sound along the
    /// measured 25 ms / 60 dB line ([`Engine::choke_release`]).
    fn choke_group(&mut self, voice: usize, sound: usize, s: &Compiled, key: i32, velocity: i32) {
        let Some(r) = s.regions.iter().find(|r| r.covers(key, velocity)) else { return };
        let e = &s.elements[usize::from(r.element)];
        let group = e[Param::AlternateGroup] as u8;
        let single = e[Param::KeyAssign] == 0 || !s.multi;
        let slot = &mut self.cx.slots[voice];
        slot.group = group;
        slot.receives_off = e[Param::ReceiveNoteOff] != 0;
        for k in 0..MAX_VOICES {
            let o = &mut self.cx.slots[k];
            if k == voice || !o.on || o.choked || usize::from(o.sound) != sound {
                continue;
            }
            if (group != 0 && o.group == group) || (single && i32::from(o.key) == key) {
                o.choked = true;
                self.choke_release(k);
            }
        }
    }

    /// Key-off elements: the note's regions in element trigger mode "key off" start when the note ends (the key's
    /// release, or the sustain pedal's when it holds the note: measured, docs/acceptance.md (g)), at the note's key and
    /// velocity, and release 2.0 s after they start (the fork's K42, measured there).
    pub(crate) fn start_key_off(&mut self, voice: usize) {
        let slot = &mut self.cx.slots[voice];
        if !core::mem::take(&mut slot.key_off) {
            return;
        }
        slot.glide_step = 0.0; // at the note's own pitch (shortcut: not measured with portamento)
        let (key, velocity, sound) = (i32::from(slot.key), slot.velocity, usize::from(slot.sound));
        let state = &mut self.cx.sounds[sound];
        let Some(s) = state.compiled.clone() else { return };
        // alternate pan: the key-off elements take the sound's own key-off side, flipped at each note's key-off start
        let side = state.other_off_side;
        state.other_off_side = !side;
        for (i, r) in s.regions.iter().enumerate() {
            if self.cx.slots[voice].layers.len() >= MAX_LAYERS {
                break;
            }
            if !r.covers(key, velocity)
                || !self.cx.sounds[sound].moves.element_allows(usize::from(r.element), key, velocity)
                || trigger(&s.elements[usize::from(r.element)]) != Trigger::KeyOff
            {
                continue;
            }
            if let Some((k, v)) = self.start_layer(voice, &s, i, side) {
                let v = &mut self.pools[k].voices[v];
                v.ends = true;
                v.release_at = Some(self.cx.clock + (2.0 * self.cx.rate).round() as i64);
            }
        }
    }

    /// Starts the held-back layers due now; the clock the next one is due at.
    pub(crate) fn start_pending(&mut self) -> i64 {
        let mut next = i64::MAX;
        for voice in 0..MAX_VOICES {
            if self.cx.slots[voice].pending.is_empty() {
                continue;
            }
            let mut k = 0;
            while let Some(&Pending { region, at }) = self.cx.slots[voice].pending.get(k) {
                if at > self.cx.clock {
                    next = next.min(at);
                    k += 1;
                    continue;
                }
                let slot = &mut self.cx.slots[voice];
                slot.pending.swap_remove(k);
                let (side, sound) = (slot.other_side, usize::from(slot.sound));
                if let Some(s) = self.cx.sounds[sound].compiled.clone() {
                    self.start_layer(voice, &s, usize::from(region), side);
                }
            }
            let has_zen = self.zen.has_slot(voice);
            let slot = &mut self.cx.slots[voice];
            if slot.pending.is_empty() {
                self.pending_slots -= 1;
                if !slot.key_off && !has_zen {
                    slot.settle();
                }
            }
        }
        next
    }

    /// Mono mode: the newest held key of the sound starts again (the fork's law, measured there: xa1), as a legato note.
    /// The ended note is not a candidate.
    pub(crate) fn restart_mono(&mut self, sound: usize, ended: usize) {
        let held =
            |(k, o): &(usize, &Slot)| *k != ended && o.on && !o.key_up && usize::from(o.sound) == sound && o.mono_held;
        let newest = self.cx.slots.iter().enumerate().filter(held).max_by_key(|(_, o)| o.serial);
        let Some((k, o)) = newest else { return };
        let (channel, key, velocity, fine) = (usize::from(o.channel), i32::from(o.key), o.velocity, o.velocity_fine);
        self.start_note(k, sound, channel, key, velocity, fine, true);
    }

    /// Starts region `region` of the slot's note; its pool and index there. None when every stream is taken.
    fn start_layer(&mut self, voice: usize, s: &Compiled, region: usize, other_side: bool) -> Option<(usize, usize)> {
        let r = &s.regions[region];
        let elem_idx = usize::from(r.element);
        if elem_idx < crate::zen::ZEN_PARTIALS && (s.zen_elements >> elem_idx) & 1 != 0 {
            self.start_zen_partial(voice, s, region, other_side);
            return None;
        }
        let (view, plan) = &s.audio[region];
        let pool = plan.pool();
        if self.pools[pool].full() {
            self.steal(pool);
        }
        let cx = &mut self.cx;
        // SAFETY: the view is in the sound's installed `Compiled`, which `install` lets go only after it ended every voice
        // of the sound
        let Some(reader) = (unsafe { Reader::start(view, &mut cx.streams) }) else {
            self.count_shed(); // every stream taken
            return None;
        };
        let slot = &cx.slots[voice];
        let sound = usize::from(slot.sound);
        let state = &cx.sounds[sound];
        let model = &slot.model;
        let e = &s.elements[usize::from(r.element)];
        let st = Steering {
            sound: s,
            moves: &state.moves,
            channel: &cx.channels[usize::from(slot.channel)],
            pressure: &0.0,
        };
        let (key, velocity) = (i32::from(slot.key), slot.velocity);

        // pitch: key follow (the centre note at its pitch, every key from it at the measured cents a key), the region's
        // tune and transpose, velocity, the part's detune and tuning, the random draw
        let (follow, center) = (e.get(Param::PitchKeyFollow), e.get(Param::PitchKeyFollowCenter));
        let root = i32::from(r.root);
        let by_key = if follow == 96 {
            100.0 * (key - root) as f32
        } else {
            100.0 * (center - root) as f32 + measured::pitch_key_follow_cents(follow) * (key - center) as f32
        };
        let mut cents = by_key
            + r.tune as f32 / 100.0
            + 100.0 * f32::from(r.transpose)
            + measured::pitch_velocity_cents(e.get(Param::PitchVelSens), velocity)
            + s.detune_cents
            + measured::fine_key_follow_cents(e.get(Param::Fine), e.get(Param::FineKeyFollow), key);
        if !s.kit {
            cents += measured::micro_tuning_cents(s.tuning[0], s.tuning[1], key);
        }
        if e[Param::PitchRandom] != 0 {
            cents += measured::random_pitch_cents(e.get(Param::PitchRandom), next_random(&mut self.random) >> 8);
        }
        let step = 2f32.powf(cents / 1200.0) * (f64::from(view.rate()) / cx.rate) as f32;

        // filter type 21: no section, a flat response at a filter's level: the filter gain and the EQ boosts apply, the
        // element's number does not (measured: docs/acceptance.md (t))
        let kind = e.get(Param::FilType);
        let filtered = plan.filter != Filter::Thru || kind == 21;
        let level_rest = constant_gain(e, r.level, filtered, slot, key);

        // pan: the key bank's pan (the region's, -100..100 as raw 1..127) and the element's added in raw steps, then the
        // element's balance law, mono and stereo alike (docs/acceptance.md (c)); in the same sum the random pan
        // (docs/acceptance.md (u)), the reference's 8-bit generator stepped twice for every element voice (its depth 0 or
        // not), the first step the draw: its few states are why the reference leans left at high depths; the alternate
        // pan's side; and the pan over the keys
        let draw = measured::pan_draw_step(self.random_pan);
        self.random_pan = measured::pan_draw_step(draw);
        let element_pan = if s.element_pan {
            e.get(Param::AmpPan)
                + match e.get(Param::PanRandomShape) {
                    0 => measured::random_pan_steps(e.get(Param::PanRandom), draw),
                    // the engine's generator only when a shape draws, so the pitch draws of a sound without one are unchanged
                    _ if e.get(Param::PanRandom) <= 0 => 0,
                    shape => measured::shaped_pan_steps(
                        e.get(Param::PanRandom),
                        shape,
                        next_random(&mut self.random) >> 16,
                        next_random(&mut self.random) >> 16,
                    ),
                }
                + measured::alternate_pan_steps(e.get(Param::PanAlternate), other_side)
                + measured::scaling_pan_steps(e.get(Param::PanScaling), key)
        } else {
            64
        };
        let bank_pan = (f32::from(r.pan) / 10000.0 * 63.0).round() as i32;
        let pan_raw = (element_pan + bank_pan).clamp(1, 127);

        // the part LFO's slots here
        let (mut lfo_ratios, mut lfo_reach) = ([None; 3], 0);
        for (ratio, l) in lfo_ratios.iter_mut().zip(&s.lfo.slots) {
            let k = usize::from(l.number);
            if e.after(Param::PlfoBoxSw1, k) != 0 {
                *ratio = Some(e.after(Param::PlfoRatio1, k) as f32 / 127.0);
                lfo_reach |= 1 << l.dest as u8;
            }
        }

        // the filter: cutoff with key follow and velocity (the boxes move the base index)
        let cutoff = e.get(Param::FilCutoff);
        let base_cutoff = (cutoff + 8 * state.moves.part(PartOffset::Cutoff)).clamp(0, 1023) as f32;
        let scaling =
            measured::cutoff_scaling_steps(e.run(Param::FilScalingKey1), e.run(Param::FilScalingOffset1), key);
        let scaled = (base_cutoff + scaling).clamp(0.0, 1023.0);
        let key_cents = (e.get(Param::FilKeyFollow) - 64) as f32 * 3.125 * (key - 60) as f32
            + laws::cutoff_velocity_cents(cutoff, e.get(Param::FilVelSens), velocity)
            + model.cutoff_offset_cents;
        let resonance =
            measured::resonance_at_velocity(e.get(Param::FilResonance), e.get(Param::FilResVelSens), velocity);
        let high_cents = measured::hpf_key_cents(e.get(Param::FilHpfKeyFollow), key);
        // the element EQ (with a filter or filter type 21; type 18 thru bypasses it, measured)
        let [freq1, gain1, freq2, gain2] = e.run(Param::EqFreq1);
        let eq = Eq { kind: e.get(Param::EqType), q: e.get(Param::EqQ), freq: [freq1, freq2], gain: [gain1, gain2] };
        let eq = eq.section(cx.rate).filter(|_| filtered);

        let elfo_ratios = if e[Param::ElfoMode] == 0 {
            [Param::ElfoPitchRatio, Param::ElfoAmpRatio].map(|p| full_ratio(e.get(p)))
        } else {
            [0.0; 2]
        };
        let amp = amp_envelope(e, &st, slot, key, cx.clock, cx.rate);
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        let mut v = Voice {
            id,
            slot: voice as u8,
            sound: slot.sound,
            channel: slot.channel,
            bus: 0,
            element: r.element as u8,
            releasing: false,
            fresh: true,
            filter_moves: false,
            eq: eq.is_some(),
            steady: false,
            dirty: true,
            inverted: model.inverted,
            cut: false,
            mods: !s.boxes.is_empty() || elfo_ratios != [0.0; 2] || state.moves.any || state.moves.any_element_edit,
            pedal_release: false,
            half_damper: (e[Param::HalfDamper] != 0).then(|| e.get(Param::HalfDamperTime)),
            lfo_ratios,
            lfo_reach,
            reader,
            release_base: amp.release_time,
            amp,
            pitch_envelope: PITCH.start(e, &st, key, velocity, cx.clock, cx.rate),
            filter_envelope: FILTER.start(e, &st, key, velocity, cx.clock, cx.rate),
            base_step: f64::from(step).min(MAX_STEP),
            // (shortcut: a layer held back by a key-on delay starts the glide whole, from where the note began)
            glide: if slot.glide_step > 0.0 { slot.glide } else { 0.0 },
            glide_step: slot.glide_step,
            level: level_rest * laws::level_gain(e.get(Param::AmpLevel)),
            level_rest,
            volume: 1.0,
            pan_raw,
            pan: model.pan_gains(pan_raw),
            elfo_ratios,
            elfo_phase: 0.0,
            ends: false,
            release_at: None,
            start: cx.clock,
            designed_cents: 1e30,
            set_pitch: 0.0,
            key_cents,
            high_cents,
            quiet: 0.0,
            base: [cutoff, resonance, e.get(Param::AmpLevel), 0, 0, e.get(Param::FilHpfCutoff)],
            moved: [0; 6],
        };
        v.bus = cx.bus_of(&v);
        let p = &mut self.pools[pool];
        let i = p.voices.len();
        let rows = &mut *p.rows;
        rows.top[i] = model.top_cents(kind, resonance);
        v.set_filter(rows, i, plan.filter, kind, scaled, resonance, model);
        // the boxes move the base index, the scaling stays: cents over it
        v.key_cents += model.cutoff_cents(scaled) - model.cutoff_cents(base_cutoff);
        if plan.filter.dual() {
            rows.offset[i] = 75.0 * full_ratio(e.get(Param::FilDistance));
        }
        if plan.filter.fixed_high() {
            let hz = laws::filter_cutoff_hz(e.get(Param::FilHpfCutoff), high_cents);
            rows.sections[1].set(i, &design_high(hz, f64::from(model.filter_top_hz), &cx.filter_rate));
        }
        if let Some(eq) = eq {
            for (row, x) in rows.eq.iter_mut().zip(eq.b.into_iter().chain(eq.a)) {
                row[i] = x as f32;
            }
        }
        rows.set_chain(i, &v.amp.chain());
        let slot = &mut cx.slots[voice];
        slot.layers.push(Layer { pool: pool as u8, id });
        slot.on = true;
        self.pools.add(pool, v);
        Some((pool, i))
    }

    /// Starts a ZEN-Core extension partial (VA/SuperSAW/Noise, Pair Structure, LFO2, or StepLFO) in `self.zen`.
    fn start_zen_partial(&mut self, voice: usize, s: &Compiled, region: usize, other_side: bool) {
        let r = &s.regions[region];
        let elem_idx = usize::from(r.element);
        let (view, plan) = &s.audio[region];
        let cx = &mut self.cx;
        let slot = &cx.slots[voice];
        let sound = usize::from(slot.sound);
        let state = &cx.sounds[sound];
        let model = &slot.model;
        let e = &s.elements[elem_idx];
        let st = Steering {
            sound: s,
            moves: &state.moves,
            channel: &cx.channels[usize::from(slot.channel)],
            pressure: &0.0,
        };
        let (key, velocity) = (i32::from(slot.key), slot.velocity);
        let osc_type = crate::osc::OscType::of(e.get(Param::OscType));

        // Pitch calculation: PCM uses region root; VA/SuperSAW/Noise uses MIDI note frequency (A4=69 -> 440 Hz).
        let (follow, center) = (e.get(Param::PitchKeyFollow), e.get(Param::PitchKeyFollowCenter));
        let root = i32::from(r.root);
        let by_key_pcm = if follow == 96 {
            100.0 * (key - root) as f32
        } else {
            100.0 * (center - root) as f32 + measured::pitch_key_follow_cents(follow) * (key - center) as f32
        };
        let mut extra_cents = r.tune as f32 / 100.0
            + 100.0 * f32::from(r.transpose)
            + measured::pitch_velocity_cents(e.get(Param::PitchVelSens), velocity)
            + s.detune_cents
            + measured::fine_key_follow_cents(e.get(Param::Fine), e.get(Param::FineKeyFollow), key);
        if !s.kit {
            extra_cents += measured::micro_tuning_cents(s.tuning[0], s.tuning[1], key);
        }
        if e[Param::PitchRandom] != 0 {
            extra_cents += measured::random_pitch_cents(e.get(Param::PitchRandom), next_random(&mut self.random) >> 8);
        }
        let pcm_step = 2f64.powf(f64::from(by_key_pcm + extra_cents) / 1200.0) * (f64::from(view.rate()) / cx.rate);
        let va_key_cents = if follow == 96 {
            100.0 * (key - 69) as f32
        } else {
            100.0 * (center - 69) as f32 + measured::pitch_key_follow_cents(follow) * (key - center) as f32
        };
        let va_cents = va_key_cents + extra_cents + 100.0 * e.get(Param::Coarse) as f32 + e.get(Param::Fine) as f32;
        let base_freq_hz = (440.0 * 2f64.powf(f64::from(va_cents) / 1200.0)) as f32;

        let kind = e.get(Param::FilType);
        let filtered = plan.filter != Filter::Thru || kind == 21;
        let level_rest = constant_gain(e, r.level, filtered, slot, key);

        let draw = measured::pan_draw_step(self.random_pan);
        self.random_pan = measured::pan_draw_step(draw);
        let element_pan = if s.element_pan {
            e.get(Param::AmpPan)
                + measured::random_pan_steps(e.get(Param::PanRandom), draw)
                + measured::alternate_pan_steps(e.get(Param::PanAlternate), other_side)
                + measured::scaling_pan_steps(e.get(Param::PanScaling), key)
        } else {
            64
        };
        let bank_pan = (f32::from(r.pan) / 10000.0 * 63.0).round() as i32;
        let pan_raw = (element_pan + bank_pan).clamp(1, 127);

        let cutoff = e.get(Param::FilCutoff);
        let base_cutoff = (cutoff + 8 * state.moves.part(PartOffset::Cutoff)).clamp(0, 1023) as f32;
        let scaling =
            measured::cutoff_scaling_steps(e.run(Param::FilScalingKey1), e.run(Param::FilScalingOffset1), key);
        let scaled = (base_cutoff + scaling).clamp(0.0, 1023.0);
        let key_cents = (e.get(Param::FilKeyFollow) - 64) as f32 * 3.125 * (key - 60) as f32
            + laws::cutoff_velocity_cents(cutoff, e.get(Param::FilVelSens), velocity)
            + model.cutoff_offset_cents
            + (model.cutoff_cents(scaled) - model.cutoff_cents(base_cutoff));
        let resonance =
            measured::resonance_at_velocity(e.get(Param::FilResonance), e.get(Param::FilResVelSens), velocity);
        let high_cents = measured::hpf_key_cents(e.get(Param::FilHpfKeyFollow), key);

        let amp = amp_envelope(e, &st, slot, key, cx.clock, cx.rate);
        let seed = next_random(&mut self.random);
        let bus = if s.split_outputs && state.split {
            match e[Param::ElementConnection] {
                k @ 1..=2 => k as u8,
                _ => state.bus,
            }
        } else {
            state.bus
        };

        let zslot = &mut self.zen.slots[voice];
        zslot.active = true;
        zslot.sound = slot.sound;
        zslot.channel = slot.channel;
        zslot.pair_structure = s.pair_structure;
        zslot.pair_depth = s.pair_depth;

        let p = &mut zslot.partials[elem_idx];
        *p = crate::zen::ZenPartial {
            active: true,
            releasing: false,
            element: elem_idx as u8,
            region: region as u16,
            bus,
            inverted: model.inverted,
            osc_type,
            osc: crate::osc::OscState::new(seed),
            base_freq_hz,
            pcm_pos: 0.0,
            pcm_base_step: pcm_step.min(MAX_STEP),
            pcm_step: pcm_step.min(MAX_STEP),
            pcm_ended: false,
            pcm_prev: 0.0,
            release_base: amp.release_time,
            amp,
            filter_env: FILTER.start(e, &st, key, velocity, cx.clock, cx.rate),
            pitch_env: PITCH.start(e, &st, key, velocity, cx.clock, cx.rate),
            level: level_rest * laws::level_gain(e.get(Param::AmpLevel)),
            volume: 1.0,
            pan_raw,
            pan: model.pan_gains(pan_raw),
            gain: [0.0; 2],
            filter: plan.filter,
            base_cutoff,
            key_cents,
            top_cents: model.top_cents(kind, resonance),
            offset_cents: if plan.filter.dual() {
                75.0 * full_ratio(e.get(Param::FilDistance))
            } else if plan.filter.spread() {
                laws::filter_offset_cents(kind, scaled, resonance)
            } else {
                0.0
            },
            resonance,
            start_clock: cx.clock,
            start_beat: cx.beat,
            lfo_seed: seed,
            ..crate::zen::ZenPartial::default()
        };
        if plan.filter.fixed_high() {
            let hz = laws::filter_cutoff_hz(e.get(Param::FilHpfCutoff), high_cents);
            p.set_fixed_high(hz, f64::from(model.filter_top_hz), &cx.filter_rate);
        }
        // Initialize output gain cleanly for the first piece (avoid click from 0->gain if instant attack).
        let norm_level = p.level * 32768.0 * if p.inverted { -1.0 } else { 1.0 };
        let sound_gain = [state.moves.gain * state.moves.pan[0], state.moves.gain * state.moves.pan[1]];
        p.gain = [norm_level * p.pan[0] * sound_gain[0], norm_level * p.pan[1] * sound_gain[1]];

        self.zen.active_mask |= 1u64 << voice;
        cx.slots[voice].on = true;
    }
}

/// A box ratio: raw +127 counts as +128.
fn full_ratio(raw: i32) -> f32 {
    if raw == 127 {
        128.0
    } else {
        raw as f32
    }
}
