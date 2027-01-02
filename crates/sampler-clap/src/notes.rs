// SPDX-License-Identifier: AGPL-3.0-or-later
//! The audio thread's part of an instance: a block, its events, and the notes. A note is a slot of the engine's; the
//! host is told when it ends (NOTE_END), however it does. Nothing here locks, waits, allocates or frees.
use std::sync::atomic::Ordering::*;

use oscairn_clap_sys::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_clap_sys::clap_sys::events::*;
use oscairn_clap_sys::clap_sys::host::clap_host;
use oscairn_clap_sys::clap_sys::process::*;
use oscairn_clap_sys::{oscairn_voice_budget_importance, oscairn_voice_budget_note};
use oscairn_sample_io::Streamer;
use oscairn_sample_voice::{Buses, Engine, Model, OUTPUTS};

use crate::budget::{victim, Candidate, Candidates, Importance, Limits};
use crate::ffi::{self, Event, NoteEvent, Out, Ports};
use crate::host::Host;
use crate::params::{self, Target, BUS, MODEL_ID, PARAMS, POLYPHONY, SHEDS_ID, SOUND_PARAMS};
use crate::plugin::{Queued, Shared, Staged};
use crate::swap::Receiver;
use crate::{CONTEXTS, CONTEXT_BUSES, PORTS, VOICES};

struct Note {
    id: i32,
    channel: i16,
    key: i16,
    /// Its sound's slot.
    slot: usize,
    /// Its key is down.
    held: bool,
    /// Its key is up and the sustain pedal holds it.
    pedaled: bool,
    /// The engine was told of that.
    key_up_sent: bool,
    /// It fades out and ends in so many frames.
    fade: Option<u32>,
    serial: u64,
    /// The host's steady time at its note-on, if it gives one.
    started: Option<i64>,
}

/// What a note-off, a choke or an expression addresses; -1 is any.
#[derive(Clone, Copy)]
struct Address {
    id: i32,
    channel: i16,
    key: i16,
}

impl Address {
    fn names(&self, n: &Note) -> bool {
        (self.id < 0 || self.id == n.id)
            && (self.key < 0 || self.key == n.key)
            && (self.channel < 0 || self.channel == n.channel)
    }
}

struct Installed {
    sounds: Receiver<Staged>,
    models: Receiver<Model>,
    values: [f32; SOUND_PARAMS],
    /// The host's modulation: it stays with the context when its sound changes.
    modulation: [f32; SOUND_PARAMS],
    /// Its notes were told to fade by [`Queued::ChokeRetiring`]: they ring out apart from newer ones.
    choked: bool,
}

pub struct Audio {
    engine: Engine,
    streamer: Streamer,
    host: Host,
    installed: Vec<Installed>,
    /// The slot each channel plays.
    pub selected: [u8; 16],
    sustain: [bool; 16],
    notes: [Option<Note>; VOICES],
    serial: u64,
    /// Notes a snapshot load ended: their NOTE_END is due with the next block.
    owed: Vec<Address>,
    rate: f64,
    /// Of a fade: 3 ms.
    fade_frames: u32,
    limits: Limits,
    importance: Importance,
    /// The device's caps from the environment, for the instance and for a sound; 0 is none.
    caps: [u32; 2],
    /// Four channels, for the next block, that take what retiring sounds play: two for those left to ring, two for
    /// those choked.
    pub ring: Option<[*mut f32; 4]>,
    /// Stereo shared context output buffers (1-based: `0..count` map to buses `1..=count`) for the next block alone.
    pub context_outputs: (*const clap_audio_buffer, u32),
    /// This block's events for the host.
    out: Option<Out>,
    /// The frame of the event being handled; after the block, its length.
    now: u32,
    /// The host's time at the block's start, if it gives one.
    steady: Option<i64>,
    /// The host's time the engine's clock has reached.
    clock: Option<i64>,
    /// The last block returned SLEEP.
    slept: bool,
    /// This block reached the engine.
    rendered: bool,
    sheds_sent: u32,
}

/// The tighter of two limits; 0 is none.
fn tighter(a: u32, b: u32) -> u32 {
    if a == 0 || (b != 0 && b < a) {
        b
    } else {
        a
    }
}

impl Audio {
    pub fn new(engine: Engine, streamer: Streamer, caps: [u32; 2], host: *const clap_host) -> Self {
        Self {
            engine,
            streamer,
            host: Host::new(host),
            installed: Vec::with_capacity(CONTEXTS),
            selected: [0; 16],
            sustain: [false; 16],
            notes: [const { None }; VOICES],
            serial: 0,
            owed: Vec::with_capacity(VOICES),
            rate: 48000.0,
            fade_frames: 144,
            limits: Limits::default(),
            importance: Importance::default(),
            caps,
            ring: None,
            context_outputs: (std::ptr::null(), 0),
            out: None,
            now: 0,
            steady: None,
            clock: None,
            slept: false,
            rendered: false,
            sheds_sent: 0,
        }
    }
    /// The next context's receivers.
    pub fn connect(&mut self, sounds: Receiver<Staged>, models: Receiver<Model>) {
        let values = params::defaults();
        self.installed.push(Installed { sounds, models, values, modulation: [0.0; SOUND_PARAMS], choked: false });
    }

    /// Not while the host renders.
    pub fn prepare(&mut self, rate: f64) {
        self.rate = if rate.is_finite() && rate > 0.0 { rate } else { 48000.0 };
        self.fade_frames = ((self.rate * 0.003).round() as u32).max(1);
        self.engine.prepare(self.rate);
        (self.slept, self.clock) = (false, None);
    }

    /// Takes the sounds and models the main thread sent since the last call.
    pub fn sync(&mut self) {
        for k in 0..self.installed.len() {
            let i = &mut self.installed[k];
            if i.sounds.pending() {
                // the old sound goes back with the cell it came in
                i.sounds.current().compiled = self.engine.install(k, None);
                let staged = i.sounds.take();
                i.values = staged.values;
                self.engine.install(k, staged.compiled.take());
                (0..SOUND_PARAMS).for_each(|p| self.apply(k, p));
            }
            let i = &mut self.installed[k];
            if i.models.pending() {
                self.engine.set_model(k, *i.models.take());
            }
        }
    }

    /// Gives the engine a sound's parameter.
    fn apply(&mut self, k: usize, index: usize) {
        let (engine, i) = (&mut self.engine, &self.installed[k]);
        let x = i.values[index];
        match PARAMS[index].target {
            Target::Level | Target::Pan => engine.set_gain(k, i.values[0], i.values[1]),
            Target::Source(n) => engine.set_control(k, n, x),
            Target::Offset(dest) => engine.set_offset(k, dest, x + i.modulation[index]),
            Target::Element(n) => engine.set_element_offset(k, n, x),
            Target::Part(which) => engine.set_part_offset(k, which, x.round() as i32),
            Target::ElementOn(n) => engine.set_element_on(k, n, x >= 0.5),
            Target::ElementPan(n) => engine.set_element_pan(k, n, x.round() as i32),
            Target::ElementCoarse(n) => engine.set_element_coarse(k, n, x.round() as i32),
            Target::ElementFine(n) => engine.set_element_fine(k, n, x.round() as i32),
            Target::ElementCutoff(n) => engine.set_element_cutoff(k, n, x.round() as i32),
            Target::ElementResonance(n) => engine.set_element_resonance(k, n, x.round() as i32),
            Target::ElementKeyLow(n)
            | Target::ElementKeyHigh(n)
            | Target::ElementVelLow(n)
            | Target::ElementVelHigh(n) => {
                let klo = i.values[params::ELEMENT_KEY_LOW + n].round().clamp(0.0, 127.0) as u8;
                let khi = i.values[params::ELEMENT_KEY_HIGH + n].round().clamp(0.0, 127.0) as u8;
                let vlo = i.values[params::ELEMENT_VEL_LOW + n].round().clamp(1.0, 127.0) as u8;
                let vhi = i.values[params::ELEMENT_VEL_HIGH + n].round().clamp(1.0, 127.0) as u8;
                engine.set_element_range(k, n, klo, khi, vlo, vhi);
            }
            Target::Polyphony | Target::Bus => {} // read where they are used
        }
    }

    // ---- selections ----

    pub fn apply_selections(&mut self, shared: &Shared) {
        while let Some(entry) = shared.pop() {
            let (to, channel) = match entry {
                Queued::ChokeRetiring => {
                    for v in 0..VOICES {
                        let slot = self.notes[v].as_ref().map(|n| n.slot).filter(|&k| !shared.slots[k].selected());
                        if let Some(k) = slot {
                            self.installed[k].choked = true;
                            self.fade(v);
                        }
                    }
                    continue;
                }
                Queued::Select { slot, channel } => (slot, channel),
            };
            let next = &shared.slots[to];
            for (ch, selected) in self.selected.iter_mut().enumerate() {
                if (channel >= 0 && channel as usize != ch) || usize::from(*selected) == to {
                    continue;
                }
                let old = &shared.slots[usize::from(std::mem::replace(selected, to as u8))];
                next.users.fetch_add(1, Relaxed);
                next.channels.fetch_or(1 << ch, Relaxed);
                old.channels.fetch_and(!(1 << ch), Relaxed);
                old.users.fetch_sub(1, Release);
            }
            if channel < 0 {
                self.show(shared, to);
            }
            next.users.fetch_sub(1, Release); // the queued selection's
        }
    }

    /// The parameters show this sound's values from now on; the host is told of those that differ.
    fn show(&self, shared: &Shared, k: usize) {
        shared.shown_slot.store(k, Relaxed);
        let slot = &shared.slots[k];
        for ((p, shown), x) in PARAMS.iter().zip(&shared.shown).zip(slot.values()) {
            if shown.get() != x {
                shown.set(x);
                self.tell(p.id, f64::from(x));
            }
        }
        let model = slot.model.load(Relaxed);
        if shared.shown_model.swap(model, Relaxed) != model {
            self.tell(MODEL_ID, model as f64);
        }
    }
    fn tell(&self, id: u32, x: f64) {
        if let Some(out) = &self.out {
            out.param_value(0, id, x);
        }
    }

    // ---- a note's end ----

    fn note_end(&self, time: u32, port: i16, a: Address) {
        if let Some(out) = &self.out {
            out.note_end(time, port, a.id, a.channel, a.key);
        }
    }

    /// The note in this slot is over, however it came to that.
    fn finish(&mut self, shared: &Shared, v: usize, time: u32) {
        let Some(n) = self.notes[v].take() else { return };
        self.engine.kill(v);
        self.note_end(time, 0, Address { id: n.id, channel: n.channel, key: n.key });
        let slot = &shared.slots[n.slot];
        if slot.voices.fetch_sub(1, Relaxed) == 1 {
            self.installed[n.slot].choked = false;
        }
        slot.users.fetch_sub(1, Release); // last: the main thread may let go of the context now
    }

    /// Every note ends at once and every controller rests; the host is told with the next block.
    pub fn end_notes(&mut self, shared: &Shared) {
        self.owed.extend(self.notes.iter().flatten().map(|n| Address { id: n.id, channel: n.channel, key: n.key }));
        self.stop(shared);
    }
    /// The same, and the host is told nothing: it asked for a reset.
    pub fn silence(&mut self, shared: &Shared) {
        self.owed.clear();
        self.stop(shared);
        self.wake_streams();
    }
    fn stop(&mut self, shared: &Shared) {
        self.sync();
        (0..VOICES).for_each(|v| self.finish(shared, v, 0));
        self.engine.reset();
        self.sustain = [false; 16];
    }

    fn wake_streams(&mut self) {
        if self.engine.take_stream_wake() {
            self.streamer.wake();
        }
    }

    // ---- giving notes up ----

    /// Fades a note out and ends it.
    fn fade(&mut self, v: usize) {
        let Some(n) = &mut self.notes[v] else { return };
        n.held = false;
        if n.fade.is_none() {
            n.fade = Some(self.fade_frames);
            self.engine.choke(v, self.fade_frames);
        }
    }

    fn candidate(&self, shared: &Shared, v: usize) -> Option<Candidate> {
        let n = self.notes[v].as_ref()?;
        let slot = &shared.slots[n.slot];
        let output = self.engine.output(v);
        let age = self.steady.zip(n.started).map(|(steady, started)| steady + i64::from(self.now) - started);
        Some(Candidate {
            context: slot.id.load(Relaxed),
            selected: slot.selected(),
            held: n.held,
            pedaled: n.pedaled,
            ending: n.fade.is_some(),
            loudness: f64::from(output.gain),
            serial: n.serial,
            age_ms: age.map_or(-1.0, |frames| frames as f64 * 1000.0 / self.rate),
            weight: output.layers as f32,
        })
    }
    fn candidates(&self, shared: &Shared) -> Candidates {
        std::array::from_fn(|v| self.candidate(shared, v))
    }

    /// Fades notes out until at most `limit` (0: any number) sound, in the sound of slot `only` or in all. A note about to
    /// start counts and stays: `incoming` is its voice slot and context.
    fn keep_within(&mut self, shared: &Shared, limit: u32, only: Option<usize>, incoming: Option<(usize, u32)>) {
        let counts = |n: &&Note| n.fade.is_none() && only.is_none_or(|k| n.slot == k);
        let sounding = self.notes.iter().flatten().filter(counts).count() as u32;
        if limit == 0 || sounding <= limit {
            return;
        }
        let mut notes = self.candidates(shared);
        if let Some((v, _)) = incoming {
            notes[v] = None;
        }
        let only = only.map(|k| shared.slots[k].id.load(Relaxed));
        for _ in limit..sounding {
            // those the host was told of go first, in the order it was told
            let listed = self.importance.next(&notes, &self.limits, only);
            let next = listed.or_else(|| victim(&notes, &self.limits, incoming.map(|(_, id)| id), only));
            let Some(v) = next else { return };
            self.fade(v);
            if let Some(n) = &mut notes[v] {
                n.ending = true;
            }
        }
    }

    /// The most notes of a slot's sound: the tightest of the host's limit, the device's and the sound's own.
    fn sound_limit(&self, shared: &Shared, k: usize) -> u32 {
        let slot = &shared.slots[k];
        let host = self.limits.of(slot.id.load(Relaxed), slot.selected()).limit;
        tighter(tighter(host, self.caps[1]), slot.values[POLYPHONY].get().round() as u32)
    }
    fn instance_limit(&self) -> u32 {
        tighter(self.limits.limit, self.caps[0])
    }

    pub fn limits(&mut self) -> &mut Limits {
        &mut self.limits
    }
    pub fn voice_count(&self) -> u32 {
        self.engine.voice_count()
    }
    /// Lists the least important notes, as the block left them.
    pub fn list_importance(&mut self, shared: &Shared, out: &mut [oscairn_voice_budget_importance]) -> u32 {
        let notes = self.candidates(shared);
        self.importance.list(&notes, &self.limits);
        self.importance.write(out)
    }
    /// The notes sounding, those the host cannot tell apart as one entry.
    pub fn list_notes(&self, out: &mut [oscairn_voice_budget_note]) -> u32 {
        let mut count = 0;
        for (v, n) in self.notes.iter().enumerate().filter_map(|(v, n)| Some((v, n.as_ref()?))) {
            let loudness = self.engine.voice(v).level;
            let same = |o: &&mut oscairn_voice_budget_note| (o.note_id, o.channel, o.key) == (n.id, n.channel, n.key);
            if let Some(o) = out[..count].iter_mut().find(same) {
                o.voices += 1;
                o.loudness = o.loudness.max(loudness);
            } else if let Some(o) = out.get_mut(count) {
                let (note_id, channel, key) = (n.id, n.channel, n.key);
                *o = oscairn_voice_budget_note { note_id, port_index: 0, channel, key, voices: 1, loudness };
                count += 1;
            }
        }
        count as u32
    }

    // ---- notes ----

    fn note_on(&mut self, shared: &Shared, a: Address, velocity: f64) {
        self.sync();
        let k = usize::from(self.selected[a.channel as usize]);
        let vel = if velocity.is_finite() { velocity.clamp(0.0, 1.0) } else { 0.0 };
        let played = ((vel * 127.0).round() as i32).clamp(1, 127);
        let sound = self.engine.key_sounds(k, i32::from(a.key), played).then(|| self.engine.sound(k)).flatten();
        let Some(stacks) = sound.map(|s| s.stacks_keys()) else { return self.note_end(self.now, 0, a) };
        let v = self.free_voice(shared, shared.slots[k].id.load(Relaxed));
        if !stacks {
            // key assign single: the sound's notes on this key fade as the reference's do
            for old in 0..VOICES {
                let same = |n: &&mut Note| n.slot == k && n.key == a.key && n.fade.is_none();
                if let Some(n) = self.notes[old].as_mut().filter(same) {
                    n.held = false;
                    n.fade = Some(self.engine.choke_release(old).max(1));
                }
            }
        }
        let slot = &shared.slots[k];
        slot.users.fetch_add(1, Relaxed);
        slot.voices.fetch_add(1, Relaxed);
        self.serial += 1;
        self.notes[v] = Some(Note {
            id: a.id,
            channel: a.channel,
            key: a.key,
            slot: k,
            held: true,
            pedaled: false,
            key_up_sent: false,
            fade: None,
            serial: self.serial,
            started: self.steady.map(|s| s + i64::from(self.now)),
        });
        let incoming = Some((v, slot.id.load(Relaxed)));
        self.keep_within(shared, self.sound_limit(shared, k), Some(k), incoming);
        self.keep_within(shared, self.instance_limit(), None, incoming);
        self.engine.note_on(v, k, a.channel as usize, i32::from(a.key), vel as f32);
    }

    /// A free slot; when there is none one is cut, its last level fading over 16 frames: the note furthest into its fade,
    /// else the least important.
    fn free_voice(&mut self, shared: &Shared, incoming: u32) -> usize {
        if let Some(v) = self.notes.iter().position(|n| n.is_none()) {
            return v;
        }
        let playing = || self.notes.iter().enumerate().filter_map(|(v, n)| Some((v, n.as_ref()?)));
        let fading = playing().filter_map(|(v, n)| Some((n.fade?, v))).min().map(|(_, v)| v);
        let v = fading.or_else(|| {
            let mut notes = self.candidates(shared);
            for (v, n) in notes.iter_mut().enumerate().filter_map(|(v, n)| Some((v, n.as_mut()?))) {
                n.loudness = f64::from(self.engine.voice(v).level);
            }
            victim(&notes, &Limits::default(), Some(incoming), None)
        });
        let v = v.or_else(|| playing().min_by_key(|(_, n)| n.serial).map(|(v, _)| v)).unwrap_or(0);
        self.engine.cut(v);
        self.finish(shared, v, self.now);
        v
    }

    fn release(&mut self, v: usize) {
        if let Some(n) = &mut self.notes[v] {
            n.pedaled = false;
            self.engine.note_off(v);
        }
    }

    /// The key of a note goes up: the note ends, or the pedal holds it.
    fn key_up(&mut self, v: usize) {
        let Some(n) = &mut self.notes[v] else { return };
        n.held = false;
        n.pedaled = self.sustain[n.channel as usize];
        if !n.pedaled {
            self.release(v);
        }
    }

    fn note_off(&mut self, a: Address) {
        for v in 0..VOICES {
            let Some(n) = self.notes[v].as_mut().filter(|n| a.names(n)) else { continue };
            if a.key < 0 {
                // a note-off for every key releases what the pedal holds too
                n.held = false;
                self.release(v);
            } else if n.held {
                self.key_up(v);
            }
        }
    }
    fn note_choke(&mut self, a: Address) {
        for v in 0..VOICES {
            if self.notes[v].as_ref().is_some_and(|n| a.names(n)) {
                self.fade(v);
            }
        }
    }
    /// MIDI has no note ids: a note-off ends the key's oldest note still held.
    fn midi_note_off(&mut self, a: Address) {
        let held = self.notes.iter().enumerate().filter_map(|(v, n)| Some((v, n.as_ref()?)));
        let oldest = held.filter(|(_, n)| n.held && a.names(n)).min_by_key(|(_, n)| n.serial).map(|(v, _)| v);
        if let Some(v) = oldest {
            self.key_up(v);
        }
    }

    /// Tells the engine of each key that went up under the pedal: half damper releases start then.
    fn send_key_ups(&mut self) {
        for (v, n) in self.notes.iter_mut().enumerate() {
            let Some(n) = n else { continue };
            if !n.held && !n.key_up_sent && self.sustain[n.channel as usize] {
                n.key_up_sent = true;
                self.engine.key_up(v);
            }
        }
    }

    // ---- events ----

    fn handle(&mut self, shared: &Shared, event: Event) {
        match event {
            Event::Value { id, channel, value } => self.set_value(shared, id, channel, value),
            Event::Modulation { id, channel, amount } => self.modulate(id, channel, amount),
            Event::NoteOn(n) => {
                let a = Address { id: n.id, channel: n.channel, key: n.key };
                match n.port == 0 && (0..16).contains(&n.channel) && (0..128).contains(&n.key) {
                    true => self.note_on(shared, a, n.velocity),
                    false => self.note_end(self.now, n.port, a), // the host holds a slot for it until it ends
                }
            }
            Event::NoteOff(NoteEvent { port, id, channel, key, .. }) if port <= 0 => {
                self.note_off(Address { id, channel, key });
                self.send_key_ups();
            }
            Event::NoteChoke(NoteEvent { port, id, channel, key, .. }) if port <= 0 => {
                self.note_choke(Address { id, channel, key });
                self.send_key_ups();
            }
            Event::NoteOff(_) | Event::NoteChoke(_) => {}
            Event::Pressure { id, channel, key, value } => {
                if (0..16).contains(&channel) {
                    self.engine.set_pressure(channel as usize, value as f32);
                }
                if id >= 0 || key >= 0 {
                    self.each_matching(Address { id, channel, key }, |e, v| e.set_voice_pressure(v, value as f32));
                }
            }
            Event::Volume { id, channel, key, value } => {
                let gain = value.clamp(0.0, 4.0) as f32;
                self.each_matching(Address { id, channel, key }, |e, v| e.set_volume(v, gain));
            }
            Event::Midi(data) => {
                self.midi(shared, data);
                self.send_key_ups();
            }
        }
    }

    fn each_matching(&mut self, a: Address, mut f: impl FnMut(&mut Engine, usize)) {
        for (v, _) in self.notes.iter().enumerate().filter(|(_, n)| n.as_ref().is_some_and(|n| a.names(n))) {
            f(&mut self.engine, v);
        }
    }

    fn midi(&mut self, shared: &Shared, [status, d1, d2]: [u8; 3]) {
        let (channel, key) = (i16::from(status & 15), i16::from(d1));
        let (ch, a) = (channel as usize, Address { id: -1, channel, key });
        let d2 = d2 & 127;
        let unit = |x: u8| f32::from(x & 127) / 127.0;
        match (status & 0xf0, d1) {
            (0x90, 0..=127) if d2 > 0 => self.note_on(shared, a, f64::from(d2) / 127.0),
            (0x80 | 0x90, _) => self.midi_note_off(a),
            (0xa0, _) => self.engine.set_key_pressure(ch, i32::from(d1 & 127), unit(d2)),
            (0xb0, 1) => self.engine.set_mod_wheel(ch, unit(d2)),
            (0xb0, 2) => self.engine.set_breath(ch, unit(d2)),
            (0xb0, 11) => self.engine.set_foot(ch, unit(d2)),
            (0xb0, 64) => self.pedal(ch, d2),
            (0xb0, 120) => self.note_choke(Address { key: -1, ..a }),
            (0xb0, 123) => self.note_off(Address { key: -1, ..a }),
            (0xd0, _) => self.engine.set_pressure(ch, unit(d1)),
            (0xe0, _) => {
                let bend = (i32::from(d2 & 127) << 7 | i32::from(d1 & 127)) - 8192;
                self.engine.set_pitch_bend(ch, bend as f32 / if bend > 0 { 8191.0 } else { 8192.0 });
                // up is exactly 1
            }
            _ => {}
        }
    }

    fn pedal(&mut self, ch: usize, x: u8) {
        let x = x & 127;
        self.sustain[ch] = x >= 64;
        if x < 64 {
            for v in 0..VOICES {
                if self.notes[v].as_ref().is_some_and(|n| n.channel as usize == ch && !n.held) {
                    self.release(v);
                }
            }
        }
        self.engine.set_sustain(ch, f32::from(x) / 127.0);
    }

    /// `f` for each sound a parameter event means: those its channel plays (-1: every channel's), each once.
    fn each_target(&mut self, channel: i16, mut f: impl FnMut(&mut Self, usize)) {
        let mut seen = 0u32;
        for ch in (0..16).filter(|&ch| !(0..16).contains(&channel) || channel as usize == ch) {
            let k = usize::from(self.selected[ch]);
            if seen & 1 << k == 0 {
                seen |= 1 << k;
                f(self, k);
            }
        }
    }
    fn set_value(&mut self, shared: &Shared, id: u32, channel: i16, x: f64) {
        let Some(index) = params::index_of(id) else { return };
        let x = PARAMS[index].clamp(x);
        self.sync(); // a sound sent before this event does not undo it
        self.each_target(channel, |s, k| {
            shared.slots[k].values[index].set(x);
            s.installed[k].values[index] = x;
            s.apply(k, index);
            if k == usize::from(s.selected[0]) {
                shared.shown[index].set(x);
            }
        });
    }
    fn modulate(&mut self, id: u32, channel: i16, amount: f64) {
        let Some(index) = params::index_of(id).filter(|&i| PARAMS[i].modulates()) else { return };
        self.sync();
        self.each_target(channel, |s, k| {
            s.installed[k].modulation[index] = amount as f32;
            s.apply(k, index);
        });
    }

    // ---- a block ----

    /// Parameter changes outside a block.
    pub fn flush(&mut self, shared: &Shared, events: &clap_input_events, out: Option<Out>) {
        for e in ffi::events(events) {
            if let Some((_, event @ (Event::Value { .. } | Event::Modulation { .. }))) = ffi::event(e) {
                self.handle(shared, event);
            }
        }
        self.out = out;
        self.send_sheds(shared, 0);
        self.out = None;
    }

    /// The count of late streams, to the host when it moved.
    fn send_sheds(&mut self, shared: &Shared, time: u32) {
        let sheds = shared.counters.stream_sheds();
        if sheds != self.sheds_sent
            && self.out.as_ref().is_some_and(|o| o.param_value(time, SHEDS_ID, f64::from(sheds)))
        {
            self.sheds_sent = sheds;
        }
    }

    /// With no events a block would change nothing: nothing sounds, and nothing is left to do or to say.
    fn asleep(&self, shared: &Shared) -> bool {
        self.notes.iter().all(|n| n.is_none())
            && self.engine.idle()
            && self.owed.is_empty()
            && usize::from(self.selected[0]) == shared.shown_slot.load(Relaxed)
            && !shared.queued()
            && !shared.drops_pending.load(Acquire)
    }

    pub fn process(&mut self, shared: &Shared, pr: &clap_process) -> clap_process_status {
        if let Some(tempo) = ffi::tempo(pr) {
            self.engine.set_tempo(tempo);
        }
        self.steady = (pr.steady_time >= 0).then_some(pr.steady_time);
        // the frames skipped asleep move the clock on: LFOs run through them
        if let (Some(now), Some(reached)) = (self.steady, self.clock) {
            if self.slept && now > reached {
                self.engine.advance((now - reached) as usize);
            }
        }
        self.clock = self.clock.and(self.steady);
        self.rendered = false;
        let ring = self.ring.take();
        let context_outputs = std::mem::replace(&mut self.context_outputs, (std::ptr::null(), 0));
        (self.out, self.now) = (Out::new(pr), 0);
        let status = self.block(shared, pr, ring, context_outputs);
        (self.out, self.now) = (None, pr.frames_count);
        self.wake_streams();
        if self.rendered {
            self.clock = self.steady.map(|t| t.saturating_add(i64::from(pr.frames_count)));
        }
        self.slept = status == CLAP_PROCESS_SLEEP;
        if shared.drops_pending.load(Relaxed) {
            self.host.request_callback();
        }
        status
    }

    fn block(
        &mut self,
        shared: &Shared,
        pr: &clap_process,
        ring: Option<[*mut f32; 4]>,
        context_outputs: (*const clap_audio_buffer, u32),
    ) -> clap_process_status {
        self.apply_selections(shared);
        for k in 0..self.owed.len() {
            self.note_end(0, 0, self.owed[k]);
        }
        self.owed.clear();
        let first = usize::from(self.selected[0]);
        if first != shared.shown_slot.load(Relaxed) {
            self.show(shared, first); // channel 0 was given another sound
        }
        for k in 0..CONTEXTS {
            if shared.slots[k].users.load(Acquire) != 0 {
                self.keep_within(shared, self.sound_limit(shared, k), Some(k), None);
            }
        }
        self.keep_within(shared, self.instance_limit(), None, None);

        // SAFETY: the host's block and context output buffers live through this process() call
        let ports = unsafe { Ports::new(pr, shared.ports.load(Relaxed), context_outputs) };
        let events = ffi::events_in(pr);
        if events.is_none_or(|e| ffi::count(e) == 0) && self.asleep(shared) {
            ffi::clear(pr);
            // SAFETY: as above
            unsafe { ffi::clear_context_outputs(context_outputs, pr.frames_count) };
            return CLAP_PROCESS_SLEEP;
        }
        let mut done = 0;
        for e in events.into_iter().flat_map(ffi::events) {
            let Some((time, event)) = ffi::event(e) else { continue };
            let at = time.min(pr.frames_count);
            if at > done {
                self.render(shared, ports.as_ref(), ring, done, at);
                done = at;
            }
            self.now = at;
            self.handle(shared, event);
        }
        self.render(shared, ports.as_ref(), ring, done, pr.frames_count);
        if self.asleep(shared) {
            CLAP_PROCESS_SLEEP
        } else {
            CLAP_PROCESS_CONTINUE
        }
    }

    /// Renders the block's frames `from..to` and ends the notes that end in them.
    fn render(&mut self, shared: &Shared, ports: Option<&Ports>, ring: Option<[*mut f32; 4]>, from: u32, to: u32) {
        let last = to.saturating_sub(1);
        if let Some(ports) = ports {
            self.sync();
            self.route(shared, ring.is_some());
            self.rendered = true;
            ports.with_buffers(ring, from as usize..to as usize, |buffers, of: [u8; OUTPUTS]| {
                self.engine.render_buses(&mut Buses { buffers, of }, from as usize)
            });
            self.send_sheds(shared, self.now);
            for v in 0..VOICES {
                if self.notes[v].is_some() && !self.engine.voice(v).sounding {
                    self.finish(shared, v, last);
                }
            }
        }
        for v in 0..VOICES {
            let Some(left) = self.notes[v].as_mut().and_then(|n| n.fade.as_mut()) else { continue };
            *left = left.saturating_sub(to - from);
            if *left == 0 {
                self.finish(shared, v, last);
            }
        }
    }

    /// Each sound in use to its bus. Output Bus 0 plays on Main (and while one sound alone is on the channels, a sound
    /// that splits its outputs sends its elements to CLAP ports 1 and 2, To Insert A and B). Output Bus n (1..=8) plays
    /// on shared context bus n (engine output `PORTS + n - 1`), falling back to Main when the host did not provide
    /// `context_outputs`. A sound no channel selects any more plays its main port's part into the ring-out buffer, if
    /// the host gave one.
    fn route(&mut self, shared: &Shared, has_ring: bool) {
        let alone = self.selected.iter().all(|k| *k == self.selected[0]);
        for (k, slot) in shared.slots.iter().enumerate().filter(|(_, s)| s.users.load(Acquire) != 0) {
            let bus = (slot.values[BUS].get().round() as usize).min(CONTEXT_BUSES);
            let rings = bus == 0 && has_ring && !slot.selected();
            let output = if rings {
                PORTS + CONTEXT_BUSES + usize::from(self.installed[k].choked)
            } else if bus > 0 {
                PORTS + bus - 1
            } else {
                0
            };
            self.engine.route(k, output, alone && bus == 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::plugin::Plugin;
    use std::ptr::null;

    #[test]
    fn prepare_rejects_non_finite_rates_and_state_rollback_preserves_values() {
        let p = Plugin::new(null()).expect("plugin");
        // SAFETY: single-threaded unit test acting as main thread
        let m = unsafe { p.main() };
        p.activate(m, f64::INFINITY, 128);
        p.with_audio(|a, _| {
            assert_eq!(a.rate, 48000.0);
            assert!(a.fade_frames >= 1 && a.fade_frames <= 1024);
        });
        p.activate(m, f64::NAN, 0);
        p.with_audio(|a, _| {
            assert_eq!(a.rate, 48000.0);
        });

        // Malformed state / snapshot loads must return false and preserve existing parameters.
        let before_state = p.save_state(m);
        let before_snap = p.save_snapshot(m);
        for bad in ["", "not-a-state\n", "oscairn-sampler-state 6\nNaN\n", "oscairn-sampler-contexts/6\n1 \"x\" bad\n"]
        {
            assert!(!p.load_state(m, bad));
            assert!(!p.load_snapshot(m, bad));
        }
        assert_eq!(p.save_state(m), before_state);
        assert_eq!(p.save_snapshot(m), before_snap);
    }

    #[test]
    fn midi_high_bit_masked_on_pedal_and_note_on() {
        let p = Plugin::new(null()).expect("plugin");
        p.with_audio(|a, shared| {
            a.midi(shared, [0xb0, 64, 0x80]); // high bit set, low 7 bits = 0 => pedal off
            assert!(!a.sustain[0]);
            a.midi(shared, [0xb0, 64, 0xff]); // low 7 bits = 127 => pedal on
            assert!(a.sustain[0]);
            a.midi(shared, [0xb0, 64, 0x00]);
            assert!(!a.sustain[0]);
        });
    }
}
