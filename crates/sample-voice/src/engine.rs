// SPDX-License-Identifier: AGPL-3.0-or-later
//! The engine: element voices in pools of one plan each, four voices to a vector lane. A render walks the host's block in
//! pieces that never cross a control step (every [`SUB`] frames from the block's start). At a control step each voice's
//! envelopes advance in double precision to that frame; the per-sample loops then carry the amplitude from there, so a
//! segment's shape is exact and only the step into the next segment waits for the next control step. Events act between
//! pieces at their own frame.
use alloc::sync::Arc;
use alloc::vec;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::boxes::{Dest, SPAN};
use crate::compiled::Compiled;
use crate::control::{pedal_index, Channel, Context, Layer, PartOffset, Slot, Sound, CONTROLS};
use crate::denormals::Ftz;
use crate::envelope::Stage;
use crate::filter::FilterRate;
use crate::kernels::{self, Buses, Piece, Windows};
use crate::model::Model;
use crate::params::Param;
use crate::plan::{Filter, Interpolation, Plan, POOLS};
use crate::pool::{Pool, Pools, Voice};
use crate::zen::ZenPool;
use crate::{ELEMENT_LEVELS, MAX_SOUNDS, MAX_VOICES, OUTPUTS, SUB};
use oscairn_sample_playback::simd::Vf;
use oscairn_sample_playback::stream::POOL_BYTES;
use oscairn_sample_playback::Streams;

/// What the engine gave up, counted for any thread to read.
#[derive(Debug, Default)]
pub struct Counters {
    stream_sheds: AtomicU32,
    skipped_notes: AtomicU32,
}

impl Counters {
    /// Element voices given up for want of streamed audio: shed because their stream was late, or not started because
    /// every stream was taken.
    pub fn stream_sheds(&self) -> u32 {
        self.stream_sheds.load(Relaxed)
    }
    /// Notes and layers refused or ended because a limit is full: a note with no slot, a layer whose plan's pool is full,
    /// a region past a note's layer limit.
    pub fn skipped_notes(&self) -> u32 {
        self.skipped_notes.load(Relaxed)
    }
}

/// The tail of voices cut for new ones, a fade over one control step's frames.
#[derive(Default)]
struct Tail {
    buses: [[[f32; SUB]; 2]; OUTPUTS],
    left: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceState {
    pub sounding: bool,
    pub releasing: bool,
    pub level: f32,
}

/// A note at the output now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceOutput {
    /// Its loudest layer's gain, 1 for its sample at full scale (envelope, velocity, element and region level, volume,
    /// the sound's level; no pass over its samples).
    pub gain: f32,
    /// Its layers sounding.
    pub layers: u32,
}

pub struct Engine {
    pub(crate) pools: Pools,
    pub(crate) zen: ZenPool,
    pub(crate) cx: Context,
    interpolation: Interpolation,
    pub(crate) next_id: u16,
    /// The note-ons so far.
    pub(crate) serial: u64,
    /// Slots with layers held back by a key-on delay.
    pub(crate) pending_slots: u32,
    /// The random pitch draws' generator, and the random pans' (the reference's 8-bit one, from 0).
    pub(crate) random: u32,
    pub(crate) random_pan: u8,
    tail: Tail,
    windows: Windows,
    counters: Arc<Counters>,
}

const RANDOM_SEED: u32 = 0x9e37_79b9;

impl Engine {
    /// Allocates everything the engine will need. `streams`: the audio side of the streams its sounds may use.
    pub fn new(streams: Streams) -> Self {
        let mut e = Self {
            pools: Pools::default(),
            zen: ZenPool::default(),
            cx: Context {
                rate: 48000.0,
                filter_rate: FilterRate::new(48000.0),
                clock: 0,
                beat: 0.0,
                tempo: 120.0,
                sounds: core::array::from_fn(Sound::new),
                channels: [Channel::default(); 16],
                slots: vec![Slot::default(); MAX_VOICES].into(),
                streams,
            },
            interpolation: Interpolation::Sinc,
            next_id: 1,
            serial: 0,
            pending_slots: 0,
            random: RANDOM_SEED,
            random_pan: 0,
            tail: Tail::default(),
            windows: Windows::default(),
            counters: Arc::default(),
        };
        e.prepare(48000.0);
        e
    }

    pub fn counters(&self) -> Arc<Counters> {
        self.counters.clone()
    }
    pub(crate) fn count_skipped(&self) {
        self.counters.skipped_notes.fetch_add(1, Relaxed);
    }
    pub(crate) fn count_shed(&self) {
        self.counters.stream_sheds.fetch_add(1, Relaxed);
    }

    /// Sets the host's rate and ends every voice. Not on the audio thread while it renders.
    pub fn prepare(&mut self, rate: f64) {
        self.cx.rate = if rate.is_finite() && rate > 0.0 { rate } else { 48000.0 };
        self.cx.filter_rate = FilterRate::new(self.cx.rate);
        self.reset();
    }

    /// Puts a compiled sound in a slot and ends the voices still playing the slot's previous one, which it returns: the
    /// caller lets go of it where freeing memory is no harm.
    pub fn install(&mut self, sound: usize, compiled: Option<Arc<Compiled>>) -> Option<Arc<Compiled>> {
        if sound >= MAX_SOUNDS {
            return compiled;
        }
        for v in 0..MAX_VOICES {
            if self.cx.slots[v].on && usize::from(self.cx.slots[v].sound) == sound {
                self.kill(v);
            }
        }
        // voices whose slot moved on (a mono part's cut keys started again) fade without one
        for k in self.pools.active() {
            for i in (0..self.pools[k].voices.len()).rev() {
                if usize::from(self.pools[k].voices[i].sound) == sound {
                    self.pools.free(k, i, &mut self.cx.streams);
                }
            }
        }
        self.zen.kill_sound(sound);
        let s = &mut self.cx.sounds[sound];
        s.forget_notes();
        core::mem::replace(&mut s.compiled, compiled)
    }

    /// The sound installed in a slot.
    pub fn sound(&self, sound: usize) -> Option<&Compiled> {
        self.cx.sounds.get(sound)?.compiled.as_deref()
    }

    /// Whether a key and velocity (1..127, as played) start any non-muted region of `sound`, honoring per-element
    /// mute and key/velocity overrides.
    pub fn key_sounds(&self, sound: usize, key: i32, velocity: i32) -> bool {
        let Some(st) = self.cx.sounds.get(sound) else { return false };
        let Some(s) = st.compiled.as_deref() else { return false };
        let (_, velocity) = s.velocity_of(velocity);
        s.regions
            .iter()
            .any(|r| r.covers(key, velocity) && st.moves.element_allows(usize::from(r.element), key, velocity))
    }

    /// The caller's level (linear) and pan (-1..1) of a sound.
    pub fn set_gain(&mut self, sound: usize, gain: f32, pan: f32) {
        if !gain.is_finite() || !pan.is_finite() {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let pan = pan.clamp(-1.0, 1.0);
        s.moves.gain = gain.max(0.0);
        s.moves.pan = [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)];
        self.touch(true, |v| usize::from(v.sound) == sound);
    }

    /// The sound's model, for the notes that start from now on.
    pub fn set_model(&mut self, sound: usize, model: Model) {
        if let Some(s) = self.cx.sounds.get_mut(sound) {
            s.model = model;
        }
    }

    /// Default sinc; Hermite for comparisons.
    pub fn set_interpolation(&mut self, i: Interpolation) {
        self.interpolation = i;
    }

    /// Where a sound plays: output bus `bus`, and with `split` an element of a sound that splits its outputs plays on its
    /// connection's bus 1 or 2 instead (connection 0 on `bus`). Its voices move at once. Default: bus 0, split.
    pub fn route(&mut self, sound: usize, bus: usize, split: bool) {
        let Some(s) = self.cx.sounds.get_mut(sound).filter(|_| bus < OUTPUTS) else { return };
        if usize::from(s.bus) == bus && s.split == split {
            return;
        }
        s.bus = bus as u8;
        s.split = split;
        let cx = &self.cx;
        self.pools.each_voice(|v| {
            if usize::from(v.sound) == sound {
                v.bus = cx.bus_of(v);
            }
        });
        self.zen.reroute_sound(sound, &self.cx);
    }

    /// Marks voices for the next control step; `level`: their gain moved, and with it the quiet end of a release.
    fn touch(&mut self, level: bool, which: impl Fn(&Voice) -> bool) {
        for k in self.pools.active() {
            let p = &mut self.pools[k];
            for v in p.voices.iter_mut().filter(|v| which(v)) {
                v.dirty = true;
                if level && v.releasing {
                    v.quiet = self.cx.quiet_level(p.plan.filter, v);
                }
            }
        }
    }

    // ---- notes ----

    /// The first `count` layers of a slot still in their pools: pool and index.
    fn layer(&self, voice: usize, k: usize) -> Option<(usize, usize)> {
        let Layer { pool, id } = *self.cx.slots[voice].layers.get(k)?;
        let pool = usize::from(pool);
        self.pools[pool].find(id).map(|i| (pool, i))
    }

    /// The slot, if it plays.
    fn playing(&self, voice: usize) -> Option<&Slot> {
        self.cx.slots.get(voice).filter(|s| s.on)
    }

    /// The key is up while the sustain pedal holds the note.
    pub fn key_up(&mut self, voice: usize) {
        let Some(slot) = self.playing(voice).filter(|s| !s.key_up) else { return };
        let pedal = self.cx.channels[usize::from(slot.channel)].pedal;
        self.cx.slots[voice].key_up = true;
        for k in 0..self.cx.slots[voice].layers.len() {
            let Some((pool, i)) = self.layer(voice, k) else { continue };
            let p = &mut self.pools[pool];
            let v = &mut p.voices[i];
            if v.half_damper.is_none() || v.releasing {
                continue;
            }
            v.pedal_release = true;
            // the envelope's decays go on under the pedal; the half damper's release starts at the sustain (measured: a
            // piano, in its decay, plays on as held; a sustaining sine releases)
            v.advance_amp(self.cx.clock - 1, self.cx.rate, &self.cx.slots[voice].model);
            if v.amp.stage == Stage::Sustain {
                let index = pedal_index(v, pedal);
                self.cx.release(p, i, index);
            }
        }
        // a mono part's held key whose voice was cut: nothing is left to hold
        let slot = &mut self.cx.slots[voice];
        slot.mono_held = false;
        slot.settle();
    }

    /// The key is up and no pedal holds the note.
    pub fn note_off(&mut self, voice: usize) {
        let Some(slot) = self.playing(voice) else { return };
        let (sound, channel) = (usize::from(slot.sound), usize::from(slot.channel));
        let layers = slot.layers.len();
        if self.cx.sounds[sound].compiled.as_ref().is_some_and(|s| s.kit) {
            // drum keys ignore note-off unless their receive note off is on; then they fade on the measured 25 ms / 60 dB
            // line
            if slot.receives_off && !slot.choked {
                self.cx.slots[voice].choked = true;
                self.choke_release(voice);
            }
            let slot = &mut self.cx.slots[voice];
            slot.key_up = true;
            slot.mono_held &= !(slot.layers.is_empty() && slot.pending.is_empty());
            slot.settle();
            return;
        }
        self.start_key_off(voice); // key-off elements sound when the note ends, under the pedal at its release (measured)
        self.cx.slots[voice].key_up = true;
        self.drop_pending(voice);
        let shift = 2 * self.cx.sounds[sound].moves.part(PartOffset::Release);
        for k in 0..layers {
            let Some((pool, i)) = self.layer(voice, k) else { continue };
            let p = &mut self.pools[pool];
            let v = &mut p.voices[i];
            if v.release_at.is_some() || (v.releasing && !v.pedal_release) {
                continue;
            }
            v.pedal_release = false;
            let index = (v.release_base + shift).clamp(0, 127);
            self.cx.release(p, i, index); // everything up to the frame before this one; the release starts here
        }
        self.zen.release_slot(voice, &self.cx);
        let slot = &mut self.cx.slots[voice];
        slot.mono_held = false; // a held key whose voice was cut: the note ends here
        if !self.zen.has_slot(voice) {
            slot.settle();
        }
        // mono mode: the newest held key starts again when the sounding note ends
        if self.cx.sounds[sound].mono_note == Some(voice as u8) && self.cx.is_mono(sound, channel) {
            self.cx.sounds[sound].mono_note = None;
            self.restart_mono(sound, voice);
        }
    }

    /// A note's held-back layers no longer start (the note ended before its key-on delay).
    fn drop_pending(&mut self, voice: usize) {
        let has_zen = self.zen.has_slot(voice);
        let slot = &mut self.cx.slots[voice];
        if slot.pending.is_empty() {
            return;
        }
        slot.pending.clear();
        self.pending_slots -= 1;
        if !slot.key_off && !has_zen {
            slot.settle();
        }
    }

    /// A straight fade, then the slot is free.
    pub fn choke(&mut self, voice: usize, frames: u32) {
        if self.playing(voice).is_none() {
            return;
        }
        self.drop_pending(voice);
        for k in 0..self.cx.slots[voice].layers.len() {
            let Some((pool, i)) = self.layer(voice, k) else { continue };
            let p = &mut self.pools[pool];
            let v = &mut p.voices[i];
            v.advance_amp(self.cx.clock - 1, self.cx.rate, &self.cx.slots[voice].model);
            if v.amp.stage != Stage::Done {
                v.cut_off(&mut p.rows, i, frames, 0.0);
            }
        }
        self.zen.choke_slot(voice, frames, &self.cx);
    }

    /// A key assign Single re-struck key: the earlier note falls on a straight line in dB at the model's rate (measured:
    /// [`crate::measured::SINGLE_RETRIGGER_SECONDS_PER_60DB`]) from the level it stands at, whatever the element's release
    /// time, and the slot is free at the release's end. Returns the frames the fade takes.
    pub fn choke_release(&mut self, voice: usize) -> u32 {
        if self.playing(voice).is_none() {
            return 0;
        }
        self.drop_pending(voice);
        let mut frames = self.zen.choke_release_slot(voice, &self.cx);
        for k in 0..self.cx.slots[voice].layers.len() {
            let Some((pool, i)) = self.layer(voice, k) else { continue };
            let p = &mut self.pools[pool];
            let v = &mut p.voices[i];
            let (rate, model) = (self.cx.rate, &self.cx.slots[voice].model);
            v.advance_amp(self.cx.clock - 1, rate, model);
            if matches!(v.amp.stage, Stage::Done | Stage::Fade) {
                continue;
            }
            let per_60db = f64::from(model.single_retrigger_seconds_per_60db);
            v.amp.again = true;
            v.amp.fixed_release = Some(per_60db);
            v.amp.enter(Stage::Release, rate, model);
            v.releasing = true;
            v.steady = false;
            v.cut = true;
            p.rows.set_chain(i, &v.amp.chain());
            v.quiet = self.cx.quiet_level(p.plan.filter, v); // the envelope level its output is -96 dBFS at
            let end = if v.quiet > 0.0 { decibels(v.quiet) } else { f64::from(model.amp_floor_db) };
            frames = frames.max(((v.amp.db - end) * per_60db / 60.0 * rate).max(0.0) as u32 + 1);
        }
        frames
    }

    /// Ends the slot's note for a new one: its layers' last levels fade over 16 frames, and the slot is free at once.
    pub fn cut(&mut self, voice: usize) {
        for k in 0..self.playing(voice).map_or(0, |s| s.layers.len()) {
            if let Some((pool, i)) = self.layer(voice, k) {
                self.leave_tail(pool, i);
            }
        }
        self.kill(voice);
    }

    /// Ends the slot's note now.
    pub fn kill(&mut self, voice: usize) {
        if voice >= MAX_VOICES {
            return;
        }
        self.zen.kill_slot(voice);
        let slot = core::mem::take(&mut self.cx.slots[voice]);
        self.pending_slots -= u32::from(!slot.pending.is_empty());
        for l in slot.layers.iter() {
            let pool = usize::from(l.pool);
            if let Some(i) = self.pools[pool].find(l.id) {
                self.pools.free(pool, i, &mut self.cx.streams);
            }
        }
    }

    /// Ends the pool's quietest voice for a new one, released ones first; its last level fades over 16 frames, so evicting
    /// a sounding layer does not click.
    pub(crate) fn steal(&mut self, pool: usize) {
        let p = &self.pools[pool];
        let order = |i: usize| {
            let v = &p.voices[i];
            let tier = match v.amp.stage {
                Stage::Done => 0,
                Stage::Fade => 1,
                _ if v.releasing => 2,
                _ => 3,
            };
            (tier, v.loudness(p.rows.g[i]), v.start, v.id)
        };
        let least = (0..p.voices.len()).min_by(|&a, &b| {
            let (a, b) = (order(a), order(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then((a.2, a.3).cmp(&(b.2, b.3)))
        });
        let Some(i) = least else { return };
        self.leave_tail(pool, i);
        let v = &self.pools[pool].voices[i];
        self.cx.slots[usize::from(v.slot)].drop_layer(Layer { pool: pool as u8, id: v.id });
        self.pools.free(pool, i, &mut self.cx.streams);
        self.count_skipped();
    }

    /// Fades what a voice about to end would play next over 16 frames.
    fn leave_tail(&mut self, pool: usize, i: usize) {
        let p = &self.pools[pool];
        let v = &p.voices[i];
        if v.fresh {
            return;
        }
        // past its source's end the filter still rings
        let x = v.reader.peek(p.heads.position(i)).filter(|_| !v.reader.ended()).unwrap_or_default();
        let now = kernels::next_frame(p, i, x.map(|x| x * p.rows.g[i]));
        if now == [0.0; 2] {
            return;
        }
        // a tail part way through goes on from where it is
        let played = SUB - self.tail.left;
        self.tail.buses.iter_mut().flatten().for_each(|t| t.rotate_left(played));
        self.tail.left = SUB;
        for (tail, now) in self.tail.buses[usize::from(v.bus)].iter_mut().zip(now) {
            for (s, y) in tail.iter_mut().enumerate() {
                *y += now * (SUB - s - 1) as f32 / SUB as f32;
            }
        }
    }

    // ---- controllers ----

    /// The sustain pedal, 0..1: a half damper element in its release follows it, also when the pedal comes down only after
    /// the key went up (measured: docs/acceptance.md (g)).
    pub fn set_sustain(&mut self, channel: usize, x: f32) {
        if !x.is_finite() {
            return;
        }
        let Some(c) = self.cx.channels.get_mut(channel) else { return };
        c.pedal = 127.0 * x.clamp(0.0, 1.0);
        let pedal = c.pedal;
        for k in self.pools.active() {
            let p = &mut self.pools[k];
            for i in 0..p.voices.len() {
                let v = &p.voices[i];
                let follows = v.half_damper.is_some() && v.releasing && v.amp.stage == Stage::Release;
                if usize::from(v.channel) == channel && follows {
                    let index = pedal_index(v, pedal);
                    self.cx.release(p, i, index);
                }
            }
        }
    }

    /// The note's volume expression, linear.
    pub fn set_volume(&mut self, voice: usize, gain: f32) {
        if self.playing(voice).is_none() || !gain.is_finite() {
            return;
        }
        let gain = gain.max(0.0);
        self.zen.set_volume(voice, gain);
        for k in 0..self.cx.slots[voice].layers.len() {
            let Some((pool, i)) = self.layer(voice, k) else { continue };
            let p = &mut self.pools[pool];
            let v = &mut p.voices[i];
            v.volume = gain;
            v.dirty = true;
            if v.releasing {
                v.quiet = self.cx.quiet_level(p.plan.filter, v);
            }
        }
    }

    fn channel(&mut self, channel: usize, set: impl FnOnce(&mut Channel)) {
        if let Some(c) = self.cx.channels.get_mut(channel) {
            set(c);
            self.touch(false, |v| usize::from(v.channel) == channel);
        }
    }

    /// -1..1 of the sound's bend range.
    pub fn set_pitch_bend(&mut self, channel: usize, x: f32) {
        if x.is_finite() {
            self.channel(channel, |c| c.bend = x.clamp(-1.0, 1.0));
        }
    }
    /// 0..1
    pub fn set_mod_wheel(&mut self, channel: usize, x: f32) {
        if x.is_finite() {
            self.channel(channel, |c| c.wheel = x.clamp(0.0, 1.0));
        }
    }
    /// 0..1
    pub fn set_pressure(&mut self, channel: usize, x: f32) {
        if x.is_finite() {
            self.channel(channel, |c| c.pressure = x.clamp(0.0, 1.0));
        }
    }
    /// Foot controller 1 (CC 11), 0..1.
    pub fn set_foot(&mut self, channel: usize, x: f32) {
        if x.is_finite() {
            self.channel(channel, |c| c.foot = x.clamp(0.0, 1.0));
        }
    }
    /// CC 2, 0..1.
    pub fn set_breath(&mut self, channel: usize, x: f32) {
        if x.is_finite() {
            self.channel(channel, |c| c.breath = x.clamp(0.0, 1.0));
        }
    }

    /// Per-key pressure of one voice slot, 0..1 (0 at its note-on): it drives the key controller sets.
    pub fn set_voice_pressure(&mut self, voice: usize, x: f32) {
        if self.playing(voice).is_none() || !x.is_finite() {
            return;
        }
        self.cx.slots[voice].pressure = x.clamp(0.0, 1.0);
        self.touch(false, |v| usize::from(v.slot) == voice);
    }
    /// The same for every note on a key.
    pub fn set_key_pressure(&mut self, channel: usize, key: i32, x: f32) {
        for k in 0..MAX_VOICES {
            let s = &self.cx.slots[k];
            if s.on && usize::from(s.channel) == channel && i32::from(s.key) == key {
                self.set_voice_pressure(k, x);
            }
        }
    }

    /// A box source of the sound's own, 0..1, by the reference's number: 5 foot switch, 6 ribbon, 8-15 knobs 1-8,
    /// 16 and 17 switches 1 and 2, 18-21 motion sequence lanes 1-4, 22-37 envelope followers 1-16, 38 A/D envelope
    /// follower, 39 master envelope follower.
    pub fn set_control(&mut self, sound: usize, source: usize, x: f32) {
        let Some(s) = self.cx.sounds.get_mut(sound).filter(|_| source < CONTROLS && !x.is_nan()) else { return };
        s.moves.controls[source] = x.clamp(0.0, 1.0);
        self.touch(false, |v| usize::from(v.sound) == sound);
    }

    /// A box destination moved from outside the boxes in its raw steps (cents for the tunings): added to its boxes' steps
    /// toward zero, the sum within +-span.
    pub fn set_offset(&mut self, sound: usize, dest: Dest, steps: f32) {
        let Some(s) = self.cx.sounds.get_mut(sound).filter(|_| !steps.is_nan()) else { return };
        let span = f32::from(SPAN[dest as usize]);
        s.moves.offsets[dest as usize] = steps.clamp(-span, span) as i32;
        self.offsets_moved(sound);
    }

    /// One element's level, in the element level destination's raw steps, added to the sound's offset and the boxes before
    /// the clamp.
    pub fn set_element_offset(&mut self, sound: usize, element: usize, steps: f32) {
        let in_range = element < ELEMENT_LEVELS && !steps.is_nan();
        let Some(s) = self.cx.sounds.get_mut(sound).filter(|_| in_range) else { return };
        let span = f32::from(SPAN[Dest::Level as usize]);
        s.moves.element_levels[element] = steps.clamp(-span, span) as i32;
        self.offsets_moved(sound);
    }

    fn offsets_moved(&mut self, sound: usize) {
        let m = &mut self.cx.sounds[sound].moves;
        m.any = m.offsets.iter().chain(&m.element_levels).any(|&x| x != 0)
            || m.element_cutoff.iter().any(|&x| x != 0)
            || m.element_resonance.iter().any(|&x| x != 0);
        m.any_element_edit = m.element_muted != 0
            || m.element_pan.iter().any(|&x| x != 0)
            || m.element_coarse.iter().any(|&x| x != 0)
            || m.element_fine_cents.iter().any(|&x| x != 0);
        self.pools.each_voice(|v| {
            if usize::from(v.sound) == sound {
                v.dirty = true;
                v.mods = true;
            }
        });
    }

    /// Enables or mutes one element (0..32); immediately mutes/unmutes sounding voices and gates new notes.
    pub fn set_element_on(&mut self, sound: usize, element: usize, on: bool) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let bit = 1u32 << element;
        let next = if on { s.moves.element_muted & !bit } else { s.moves.element_muted | bit };
        if s.moves.element_muted == next {
            return;
        }
        s.moves.element_muted = next;
        self.offsets_moved(sound);
    }

    /// One element's pan (-64..63), applied as a live delta from the element's stored `amp_pan`.
    pub fn set_element_pan(&mut self, sound: usize, element: usize, pan: i32) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let base = s.compiled.as_deref().and_then(|c| c.elements.get(element)).map_or(64, |e| e.get(Param::AmpPan));
        let delta = ((pan.clamp(-64, 63) + 64) - base).clamp(-127, 127) as i16;
        if s.moves.element_pan[element] == delta {
            return;
        }
        s.moves.element_pan[element] = delta;
        self.offsets_moved(sound);
    }

    /// One element's coarse tune (-48..48 semitones), applied as a live delta from the element's stored `coarse`.
    pub fn set_element_coarse(&mut self, sound: usize, element: usize, coarse: i32) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let base = s.compiled.as_deref().and_then(|c| c.elements.get(element)).map_or(0, |e| e.get(Param::Coarse));
        let delta = (coarse.clamp(-48, 48) - base).clamp(-96, 96) as i16;
        if s.moves.element_coarse[element] == delta {
            return;
        }
        s.moves.element_coarse[element] = delta;
        self.offsets_moved(sound);
    }

    /// One element's fine tune (-64..63 raw steps), applied as a live cent delta from the element's stored `fine`.
    pub fn set_element_fine(&mut self, sound: usize, element: usize, fine: i32) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let base = s.compiled.as_deref().and_then(|c| c.elements.get(element)).map_or(0, |e| e.get(Param::Fine));
        let delta = ((fine.clamp(-64, 63) * 100 / 64) - (base * 100 / 64)).clamp(-200, 200) as i16;
        if s.moves.element_fine_cents[element] == delta {
            return;
        }
        s.moves.element_fine_cents[element] = delta;
        self.offsets_moved(sound);
    }

    /// One element's filter cutoff (0..1023), applied as a live delta from the element's stored `fil_cutoff`.
    pub fn set_element_cutoff(&mut self, sound: usize, element: usize, cutoff: i32) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let base =
            s.compiled.as_deref().and_then(|c| c.elements.get(element)).map_or(1023, |e| e.get(Param::FilCutoff));
        let delta = (cutoff.clamp(0, 1023) - base).clamp(-1023, 1023) as i16;
        if s.moves.element_cutoff[element] == delta {
            return;
        }
        s.moves.element_cutoff[element] = delta;
        self.offsets_moved(sound);
    }

    /// One element's filter resonance (0..127), applied as a live delta from the element's stored `fil_resonance`.
    pub fn set_element_resonance(&mut self, sound: usize, element: usize, resonance: i32) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let base =
            s.compiled.as_deref().and_then(|c| c.elements.get(element)).map_or(0, |e| e.get(Param::FilResonance));
        let delta = (resonance.clamp(0, 127) - base).clamp(-127, 127) as i16;
        if s.moves.element_resonance[element] == delta {
            return;
        }
        s.moves.element_resonance[element] = delta;
        self.offsets_moved(sound);
    }

    /// One element's key/velocity window override (`[key_lo, key_hi, vel_lo, vel_hi]`). When it matches the sound's
    /// default window (or full `0..127`, `1..127`), clears the override bit so untouched sounds stay on the fast path.
    pub fn set_element_range(&mut self, sound: usize, element: usize, klo: u8, khi: u8, vlo: u8, vhi: u8) {
        if element >= ELEMENT_LEVELS {
            return;
        }
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let range = [klo.min(127), khi.min(127), vlo.clamp(1, 127), vhi.clamp(1, 127)];
        s.moves.element_ranges[element] = range;
        let bit = 1u32 << element;
        if range == [0, 127, 1, 127] {
            s.moves.element_range_mask &= !bit;
        } else {
            s.moves.element_range_mask |= bit;
        }
    }

    /// A part-level offset, -64..63.
    pub fn set_part_offset(&mut self, sound: usize, which: PartOffset, value: i32) {
        let Some(s) = self.cx.sounds.get_mut(sound) else { return };
        let value = value.clamp(-64, 63);
        if core::mem::replace(&mut s.moves.part[which as usize], value) == value {
            return;
        }
        let cx = &self.cx;
        let s = &cx.sounds[sound];
        let Some(compiled) = &s.compiled else { return };
        for k in self.pools.active() {
            let p = &mut self.pools[k];
            for (i, v) in p.voices.iter_mut().enumerate().filter(|(_, v)| usize::from(v.sound) == sound) {
                let e = &compiled.elements[usize::from(v.element)];
                let model = &cx.slots[usize::from(v.slot)].model;
                match which {
                    PartOffset::Cutoff if p.plan.filter != Filter::Thru => {
                        let (cutoff, resonance) = (v.cutoff(&s.moves, 0.0), v.at(Dest::Resonance, 0.0, 127.0) as i32);
                        let kind = e.get(Param::FilType);
                        v.set_cutoff(&mut p.rows, i, p.plan.filter, kind, cutoff, resonance, model);
                        v.dirty = true;
                    }
                    PartOffset::Sustain => {
                        v.amp.levels[3] = (e.get(Param::AmpEgDecay2Level) + 2 * value).clamp(0, 127);
                        if v.amp.stage == Stage::Sustain {
                            v.amp.hold(v.amp.levels[3], model);
                            p.rows.set_chain(i, &v.amp.chain());
                            v.dirty = true;
                            v.steady = false;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// The host's tempo in beats a minute; a free-running host gives none (0), which keeps the last.
    pub fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && bpm <= 1000.0 {
            self.cx.tempo = bpm;
        }
    }

    /// Every voice off, controllers to rest, every generator from its start.
    pub fn reset(&mut self) {
        for k in self.pools.active() {
            while let Some(last) = self.pools[k].voices.len().checked_sub(1) {
                self.pools.free(k, last, &mut self.cx.streams);
            }
        }
        self.zen.reset();
        self.cx.slots.iter_mut().for_each(|s| *s = Slot::default());
        for (k, s) in self.cx.sounds.iter_mut().enumerate() {
            s.forget_notes();
            s.lfo = Sound::new(k).lfo;
        }
        self.cx.channels = [Channel::default(); 16];
        self.serial = 0;
        self.pending_slots = 0;
        self.random = RANDOM_SEED;
        self.random_pan = 0;
        self.tail = Tail::default();
    }

    // ---- rendering ----

    /// Adds every voice into `left` and `right`, whose frames start `from` frames into the host's block. Control steps
    /// (envelopes, filter coefficients) fall every [`SUB`] frames from the block's start, whatever the segments, so a block
    /// split by events renders as the unsplit one.
    #[inline]
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32], from: usize) {
        let frames = left.len().min(right.len());
        if !self.rest(frames) {
            self.render_voices(&mut Buses { buffers: &mut [[left, right]], of: [0; OUTPUTS] }, frames, from);
        }
    }

    /// The same with each voice into its bus's buffer ([`Engine::route`]).
    pub fn render_buses(&mut self, out: &mut Buses, from: usize) {
        let frames = out.buffers.iter().flatten().map(|b| b.len()).min().unwrap_or(0);
        if !self.rest(frames) {
            self.render_voices(out, frames, from);
        }
    }

    /// The rest cost: a silent engine does no more than this.
    #[inline]
    fn rest(&mut self, frames: usize) -> bool {
        let silent = self.silent();
        if silent {
            self.cx.advance(frames as i64);
        }
        silent
    }

    fn silent(&self) -> bool {
        self.pending_slots == 0 && self.pools.silent() && self.zen.silent() && self.tail.left == 0
    }

    #[inline(never)]
    fn render_voices(&mut self, out: &mut Buses, frames: usize, from: usize) {
        let _ftz = Ftz::new();
        // routed: the buses differ, and a pool has voices off bus 0's buffer (voices start only between calls, or below)
        let split = out.of.iter().any(|&b| b != out.of[0]);
        let mut routed = [false; POOLS];
        let scan = |pools: &Pools, of: &[u8; OUTPUTS], routed: &mut [bool; POOLS]| {
            for k in pools.active() {
                routed[k] |= pools[k].voices.iter().any(|v| of[usize::from(v.bus)] != of[0]);
            }
        };
        if split {
            scan(&self.pools, &out.of, &mut routed);
        }
        let mut done = 0;
        while done < frames {
            let phase = (from + done) % SUB;
            let grid = phase == 0;
            let mut n = (SUB - phase).min(frames - done);
            if self.pending_slots != 0 {
                // a held-back layer starts on its own frame: the piece ends there
                let next = self.start_pending();
                n = n.min((next - self.cx.clock).min(SUB as i64) as usize);
                if split {
                    scan(&self.pools, &out.of, &mut routed);
                }
            }
            let mut mix = [[Vf::zero(); SUB]; 2];
            for k in self.pools.active() {
                let p = &mut self.pools[k];
                for i in 0..p.voices.len() {
                    if (grid || p.voices[i].fresh) && self.cx.control(p, i, grid) {
                        self.counters.stream_sheds.fetch_add(1, Relaxed);
                    }
                }
                kernels::design_moved(p, &self.cx.filter_rate);
                let mut piece = Piece {
                    streams: &mut self.cx.streams,
                    windows: &mut self.windows,
                    frames: n,
                    at: done,
                    mix: &mut mix,
                    out,
                };
                kernels::play(p, self.interpolation, routed[k], &mut piece);
            }
            let main = &mut out.buffers[usize::from(out.of[0])];
            for (buffer, mix) in main.iter_mut().zip(&mix) {
                buffer[done..done + n].iter_mut().zip(mix).for_each(|(y, x)| *y += x.sum());
            }
            if !self.zen.silent() {
                let mut finished = self.zen.render_piece(&self.cx, out, done, n);
                while finished != 0 {
                    let v = finished.trailing_zeros() as usize;
                    finished &= finished - 1;
                    self.cx.slots[v].settle();
                }
            }
            self.play_tail(out, done, n);
            self.cx.advance(n as i64);
            done += n;
            self.reap();
        }
    }

    fn play_tail(&mut self, out: &mut Buses, at: usize, n: usize) {
        if self.tail.left == 0 {
            return;
        }
        let from = SUB - self.tail.left;
        let take = n.min(self.tail.left);
        for (bus, tail) in self.tail.buses.iter_mut().enumerate() {
            for (side, tail) in tail.iter_mut().enumerate() {
                let buffer = &mut out.buffers[usize::from(out.of[bus])][side][at..at + take];
                for (y, x) in buffer.iter_mut().zip(&mut tail[from..from + take]) {
                    *y += core::mem::take(x);
                }
            }
        }
        self.tail.left -= take;
    }

    /// Ends the voices that are over.
    fn reap(&mut self) {
        for k in self.pools.active() {
            for i in (0..self.pools[k].voices.len()).rev() {
                self.reap_voice(k, i);
            }
        }
    }

    #[inline]
    fn reap_voice(&mut self, k: usize, i: usize) {
        /// -96 dBFS, the source at full scale.
        const SILENCE: f32 = 1.5849e-5 / 32768.0;
        let cx = &mut self.cx;
        let p = &mut self.pools[k];
        let v = &mut p.voices[i];
        // from the voice's first line alone: every other voice sounds on
        if !v.releasing && !v.ends && !v.reader.ended() {
            return;
        }
        if !v.releasing && v.release_at.is_some_and(|at| cx.clock >= at) {
            v.release_at = None;
            let index = v.release_base;
            cx.release(p, i, index);
        }
        let v = &mut p.voices[i];
        let quiet = v.releasing && !v.pedal_release && v.amp.stage == Stage::Release && v.amp.gain < f64::from(v.quiet);
        let mut gone = v.reader.ended() || quiet;
        if !gone && matches!(v.amp.stage, Stage::Done | Stage::Fade) {
            v.advance_amp(cx.clock - 1, cx.rate, &cx.slots[usize::from(v.slot)].model);
            gone = v.amp.stage == Stage::Done;
        }
        if !gone {
            return;
        }
        // the filter and the element EQ ring on past the envelope: a voice still heard fades out first, 6 dB a piece (the
        // gains after the filter ramp to it at each control step), its source standing still
        let rings = (p.plan.filter != Filter::Thru || v.eq) && !v.cut;
        if rings && p.rows.gain[0][i].abs().max(p.rows.gain[1][i].abs()) > SILENCE {
            if v.amp.stage != Stage::Done {
                v.amp.enter(Stage::Done, cx.rate, &cx.slots[usize::from(v.slot)].model);
                p.rows.set_chain(i, &v.amp.chain());
            }
            v.level *= 0.5;
            v.level_rest *= 0.5;
            v.base_step = 0.0; // no reads past the guard frames after a one-shot's end
            p.heads.halt(i);
            v.dirty = true;
            v.steady = false;
            return;
        }
        let voice_slot = usize::from(v.slot);
        cx.slots[voice_slot].drop_layer(Layer { pool: k as u8, id: v.id });
        if self.zen.has_slot(voice_slot) {
            cx.slots[voice_slot].on = true;
        }
        self.pools.free(k, i, &mut cx.streams);
    }

    /// Sheds `n` voices now: the quietest element voices fade out over one control step's frames.
    pub fn shed(&mut self, n: u32) {
        for _ in 0..n {
            let mut least: Option<(f32, usize, usize)> = None;
            for k in self.pools.active() {
                let p = &self.pools[k];
                for (i, v) in p.voices.iter().enumerate() {
                    let g = v.loudness(p.rows.g[i]);
                    if !matches!(v.amp.stage, Stage::Fade | Stage::Done) && least.is_none_or(|(l, ..)| g < l) {
                        least = Some((g, k, i));
                    }
                }
            }
            let Some((_, k, i)) = least else { return };
            let Pool { voices, rows, .. } = &mut self.pools[k];
            let v = &mut voices[i];
            v.fade_fast(rows, i, self.cx.clock, self.cx.rate, &self.cx.slots[usize::from(v.slot)].model);
        }
    }

    /// A stream changed since the last call: the caller wakes its I/O thread, once a block.
    #[inline]
    pub fn take_stream_wake(&mut self) -> bool {
        self.cx.streams.take_wake()
    }

    /// Nothing sounds or waits to start: a render then does no more than [`Engine::advance`].
    pub fn idle(&self) -> bool {
        self.silent() && self.voice_count() == 0
    }
    /// The clock moves on without rendering (frames the host skipped while the instrument slept): part LFOs keep their
    /// phase.
    pub fn advance(&mut self, frames: usize) {
        self.cx.advance(frames as i64);
    }

    /// Bytes an engine holds beyond itself, the streams' pool included: all of it from [`Engine::new`] on.
    pub fn heap_bytes() -> usize {
        MAX_VOICES * size_of::<Slot>() + Pools::BYTES + ZenPool::BYTES + POOL_BYTES
    }

    // ---- what plays ----

    /// Slots sounding.
    pub fn voice_count(&self) -> u32 {
        self.cx.slots.iter().filter(|s| s.on).count() as u32
    }
    pub fn element_voices(&self) -> u32 {
        self.pools.iter().map(|p| p.voices.len() as u32).sum::<u32>() + self.zen.active_voices()
    }
    /// The plan with the most element voices now, and how many.
    pub fn fullest_pool(&self) -> (Plan, u32) {
        let most = self.pools.iter().rev().max_by_key(|p| p.voices.len());
        most.map_or((Plan::of_pool(0), 0), |p| (p.plan, p.voices.len() as u32))
    }

    /// The slot's layers: pool and index.
    fn layers(&self, voice: usize) -> impl Iterator<Item = (&Pool, usize)> {
        let layers = self.playing(voice).map_or(0, |s| s.layers.len());
        (0..layers).filter_map(move |k| self.layer(voice, k).map(|(p, i)| (&self.pools[p], i)))
    }

    pub fn voice(&self, voice: usize) -> VoiceState {
        let sounding = self.playing(voice).is_some();
        let mut state = VoiceState { sounding, releasing: sounding, level: 0.0 };
        for (p, i) in self.layers(voice) {
            state.releasing &= p.voices[i].releasing;
            state.level = state.level.max(p.rows.g[i].abs() * p.voices[i].volume);
        }
        if self.zen.has_slot(voice) {
            for zp in &self.zen.slots[voice].partials {
                if zp.active {
                    state.releasing &= zp.releasing;
                    state.level = state.level.max(zp.amp.gain.abs() as f32 * zp.volume);
                }
            }
        }
        state
    }

    pub fn output(&self, voice: usize) -> VoiceOutput {
        let mut o = VoiceOutput::default();
        for (p, i) in self.layers(voice) {
            let v = &p.voices[i];
            let sound = self.cx.sounds[usize::from(v.sound)].moves.gain;
            o.layers += 1;
            // level is per 16-bit sample value
            o.gain = o.gain.max(p.rows.g[i].abs() * v.level * 32768.0 * v.volume * sound);
        }
        if self.zen.has_slot(voice) {
            let sound = self.cx.sounds[usize::from(self.zen.slots[voice].sound)].moves.gain;
            for zp in &self.zen.slots[voice].partials {
                if zp.active {
                    o.layers += 1;
                    o.gain = o.gain.max(zp.amp.gain.abs() as f32 * zp.level * 32768.0 * zp.volume * sound);
                }
            }
        }
        o
    }
}

fn decibels(gain: f32) -> f64 {
    #[cfg(not(feature = "std"))]
    use oscairn_sample_playback::math::Real as _;
    20.0 * f64::from(gain).log10()
}

impl Context {
    /// The voice's output bus: its sound's, or the element's connection 1 or 2 when the sound splits its outputs.
    pub(crate) fn bus_of(&self, v: &Voice) -> u8 {
        self.bus_of_element(usize::from(v.sound), usize::from(v.element))
    }

    pub(crate) fn bus_of_element(&self, sound: usize, element: usize) -> u8 {
        let s = &self.sounds[sound];
        match &s.compiled {
            Some(c) if c.split_outputs && s.split => match c.elements[element][Param::ElementConnection] {
                k @ 1..=2 => k as u8,
                _ => s.bus,
            },
            _ => s.bus,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Engine;
    use oscairn_sample_playback::stream::streams;

    #[test]
    fn prepare_falls_back_on_non_finite_or_non_positive_rate() {
        let mut engine = Engine::new(streams(None).0);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -48000.0] {
            engine.prepare(bad);
            assert_eq!(engine.cx.rate, 48000.0, "rate={bad:?}");
        }
        engine.prepare(44100.0);
        assert_eq!(engine.cx.rate, 44100.0);
    }
}
