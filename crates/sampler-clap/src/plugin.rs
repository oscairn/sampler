// SPDX-License-Identifier: AGPL-3.0-or-later
//! An instance. Its data is of three kinds, by who may touch it: [`Shared`] is atomics, for any thread; [`Main`] is the
//! main thread's; [`Audio`] is the audio thread's, which the main thread takes only inside [`Plugin::exclusive`] (an
//! activation, a snapshot: the host renders nothing then, and if it did, the block would be silent). A sound or a model
//! reaches the audio thread through a [`crate::swap`], and everything it replaces comes back the same way: the audio
//! thread never locks, waits, allocates or frees.
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::Arc;

use oscairn_clap_sys::clap_sys::host::clap_host;
use oscairn_clap_sys::clap_sys::id::CLAP_INVALID_ID;
use oscairn_sample_io::loader::{Lap, Trace};
use oscairn_sample_io::{default_ring_budget, pack::Decoder, Streamer};
use oscairn_sample_voice::engine::Counters;
use oscairn_sample_voice::playback::stream::OfflineSwitch;
use oscairn_sample_voice::{Compiled, Engine, Interpolation, Model};

use crate::host::Host;
use crate::models::{Entry, Models};
use crate::notes::Audio;
use crate::params::{self, BUS, MODEL_ID, PARAMS, SHEDS_ID, SOUND_PARAMS};
use crate::sound::{Chosen, Patch, Sound};
use crate::state::{self, Base, PatchRef, PatchText, Snapshot};
use crate::swap::{swap, Sender};
use crate::{CONTEXTS, VOICES};

/// Nanoseconds an instruction takes on the device (Cortex-A53), measured for this engine: 0.94 to 0.99 with 64 voices
/// (docs/cost.md).
const NANOS_PER_INSTRUCTION: f64 = 1.0;
/// Bytes left for the allocator and paths in the estimate of a context's memory.
const CONTEXT_ALLOWANCE: usize = 64 * 1024;

/// Selections waiting for the next block.
const QUEUE: usize = 32;
/// The queued request to fade out the retiring sounds.
const CHOKE: u32 = u32::MAX;

/// A float any thread reads.
#[derive(Default)]
pub struct Cell(AtomicU32);

impl Cell {
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    pub fn set(&self, x: f32) {
        self.0.store(x.to_bits(), Relaxed);
    }
}

fn cells(values: &[f32; SOUND_PARAMS]) -> [Cell; SOUND_PARAMS] {
    values.map(|x| Cell(AtomicU32::new(x.to_bits())))
}

/// A sound context.
pub struct Slot {
    pub id: AtomicU32,
    /// What keeps it: a channel that selects it, a queued selection, a note, each one.
    pub users: AtomicU32,
    /// The channels that select it, a bit each.
    pub channels: AtomicU32,
    pub voices: AtomicU32,
    /// Its parameters: the audio thread's to change while a channel selects it, else the main thread's.
    pub values: [Cell; SOUND_PARAMS],
    pub model: AtomicUsize,
    /// Estimated instructions of its costliest note in 128 frames, a float's bits.
    note_cost: AtomicU64,
}

impl Slot {
    fn new(k: usize) -> Self {
        let first = k == 0;
        Self {
            id: AtomicU32::new(0),
            users: AtomicU32::new(if first { 16 } else { 0 }),
            channels: AtomicU32::new(if first { 0xffff } else { 0 }),
            voices: AtomicU32::new(0),
            values: cells(&params::defaults()),
            model: AtomicUsize::new(0),
            note_cost: AtomicU64::new(0),
        }
    }
    pub fn selected(&self) -> bool {
        self.channels.load(Relaxed) != 0
    }
    pub fn values(&self) -> [f32; SOUND_PARAMS] {
        std::array::from_fn(|i| self.values[i].get())
    }
}

/// Any thread's.
pub struct Shared {
    pub slots: [Slot; CONTEXTS],
    queue: [AtomicU32; QUEUE],
    head: AtomicU32,
    tail: AtomicU32,
    /// What the host sees as the parameters' values: those of the sound on channel 0.
    pub shown: [Cell; SOUND_PARAMS],
    pub shown_model: AtomicUsize,
    pub shown_slot: AtomicUsize,
    /// The output ports the host activated, a bit each. The main one always plays.
    pub ports: AtomicU16,
    pub counters: Arc<Counters>,
    /// The main thread still has to take back a discarded sound the engine held.
    pub drops_pending: AtomicBool,
    pub max_frames: AtomicU32,
}

/// An entry of the queue: a slot to select on a channel (-1: all), or a request to fade the retiring sounds.
pub enum Queued {
    Select { slot: usize, channel: i16 },
    ChokeRetiring,
}

impl Shared {
    fn push(&self, entry: u32, pin: Option<&Slot>) -> bool {
        let head = self.head.load(Relaxed);
        if head.wrapping_sub(self.tail.load(Acquire)) as usize >= QUEUE {
            return false;
        }
        if let Some(slot) = pin {
            slot.users.fetch_add(1, Release); // the audio thread reads the id once it sees the pin
        }
        self.queue[head as usize % QUEUE].store(entry, Relaxed);
        self.head.store(head.wrapping_add(1), Release);
        true
    }
    /// Audio thread: the next entry.
    pub fn pop(&self) -> Option<Queued> {
        let tail = self.tail.load(Relaxed);
        if tail == self.head.load(Acquire) {
            return None;
        }
        let entry = self.queue[tail as usize % QUEUE].load(Relaxed);
        self.tail.store(tail.wrapping_add(1), Release);
        Some(match entry {
            CHOKE => Queued::ChokeRetiring,
            _ => Queued::Select { slot: (entry >> 16) as usize, channel: entry as u16 as i16 },
        })
    }
    pub fn queued(&self) -> bool {
        self.head.load(Acquire) != self.tail.load(Relaxed)
    }

    /// One note's estimated microseconds a block: the costliest of the sounds in use, from their plans, before any note
    /// has sounded.
    pub fn note_cost(&self) -> f64 {
        let used = self.slots.iter().filter(|s| s.users.load(Relaxed) != 0);
        let instructions = used.map(|s| f64::from_bits(s.note_cost.load(Relaxed))).fold(0.0, f64::max);
        instructions * NANOS_PER_INSTRUCTION * 1e-3 * f64::from(self.max_frames.load(Relaxed)) / 128.0
    }
}

/// A sound on its way to the audio thread, with the values it starts at.
pub struct Staged {
    pub compiled: Option<Arc<Compiled>>,
    pub values: [f32; SOUND_PARAMS],
}

impl Staged {
    pub fn nothing() -> Self {
        Self { compiled: None, values: params::defaults() }
    }
}

/// A context as the main thread knows it.
struct Context {
    prepared: bool,
    name: String,
    sound: Option<Arc<Sound>>,
    model: Chosen,
    to_engine: Sender<Staged>,
    model_to_engine: Sender<Model>,
    /// Discarded, and the engine may still hold its sound.
    dropping: bool,
}

/// The main thread's.
pub struct Main {
    contexts: [Context; CONTEXTS],
    /// Ids are never used again.
    next_id: u32,
    pub models: Models,
    pub host: Host,
    /// Every region decoded into memory, for comparisons.
    decode_whole: bool,
}

/// `OSCAIRN_SAMPLER_...`: a whole number from 1 to the pool's size, as C's strtol reads one (spaces and a sign may come
/// first), and nothing after it; else 0, no cap.
fn cap(name: &str) -> u32 {
    let number = std::env::var(name).ok().and_then(|v| v.trim_ascii_start().parse().ok());
    number.filter(|n| (1..=VOICES as u32).contains(n)).unwrap_or(0)
}

pub struct Plugin {
    pub shared: Shared,
    main: UnsafeCell<Main>,
    audio: UnsafeCell<Audio>,
    /// The main thread has the audio thread's data; the audio thread is in it. At most one of the two goes on.
    exclusive: AtomicBool,
    in_audio: AtomicBool,
    pub offline: OfflineSwitch,
}

// SAFETY: the cells are reached as the module's comment says
unsafe impl Sync for Plugin {}
// SAFETY: as above; the host's pointers may be used from any thread for what is asked of them there
unsafe impl Send for Plugin {}

impl Plugin {
    /// An instance; none when the I/O thread cannot start.
    pub fn new(host: *const clap_host) -> Option<Self> {
        let (streamer, streams) = Streamer::with_capacity(default_ring_budget(128, 256)).ok()?;
        let offline = streams.offline_switch();
        let mut engine = Engine::new(streams);
        if std::env::var_os("OSCAIRN_SAMPLER_INTERPOLATION").is_some_and(|v| v == "hermite") {
            engine.set_interpolation(Interpolation::Hermite);
        }
        let caps = [cap("OSCAIRN_SAMPLER_MAX_VOICES"), cap("OSCAIRN_SAMPLER_MAX_VOICES_PER_SOUND")];
        let shared = Shared {
            slots: std::array::from_fn(Slot::new),
            queue: Default::default(),
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            shown: cells(&params::defaults()),
            shown_model: AtomicUsize::new(0),
            shown_slot: AtomicUsize::new(0),
            ports: AtomicU16::new(1),
            counters: engine.counters(),
            drops_pending: AtomicBool::new(false),
            max_frames: AtomicU32::new(128),
        };
        let mut audio = Audio::new(engine, streamer, caps, host);
        let contexts = std::array::from_fn(|k| {
            let (to_engine, sounds) = swap(Staged::nothing);
            let (model_to_engine, models) = swap(Model::default);
            audio.connect(sounds, models);
            Context {
                prepared: k == 0,
                name: if k == 0 { "Default".into() } else { String::new() },
                sound: None,
                model: Chosen::default(),
                to_engine,
                model_to_engine,
                dropping: false,
            }
        });
        let main = Main {
            contexts,
            next_id: 1,
            models: Models::default(),
            host: Host::new(host),
            decode_whole: std::env::var_os("OSCAIRN_SAMPLER_DECODE_WHOLE").is_some_and(|v| v == "1"),
        };
        Some(Self {
            shared,
            main: UnsafeCell::new(main),
            audio: UnsafeCell::new(audio),
            exclusive: AtomicBool::new(false),
            in_audio: AtomicBool::new(false),
            offline,
        })
    }

    /// The main thread's data.
    ///
    /// # Safety
    /// On the main thread, one reference at a time.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn main(&self) -> &mut Main {
        unsafe { &mut *self.main.get() }
    }

    /// Runs `f` on the audio thread's data, unless the main thread has it.
    pub fn with_audio<R>(&self, f: impl FnOnce(&mut Audio, &Shared) -> R) -> Option<R> {
        self.in_audio.store(true, SeqCst);
        // SAFETY: `exclusive` is raised before `in_audio` is read, and the other way round here: one of the two sees the
        // other; and the host makes these calls one at a time
        let r = (!self.exclusive.load(SeqCst)).then(|| f(unsafe { &mut *self.audio.get() }, &self.shared));
        self.in_audio.store(false, SeqCst);
        r
    }

    /// Main thread: `f` on the audio thread's data.
    fn exclusive<R>(&self, f: impl FnOnce(&mut Audio, &Shared) -> R) -> R {
        self.exclusive.store(true, SeqCst);
        while self.in_audio.load(SeqCst) {
            std::thread::yield_now();
        }
        // SAFETY: as in `with_audio`
        let r = f(unsafe { &mut *self.audio.get() }, &self.shared);
        self.exclusive.store(false, SeqCst);
        r
    }

    // ---- the main thread's calls; `m` is its data ----

    pub fn activate(&self, m: &mut Main, rate: f64, max_frames: u32) {
        self.shared.max_frames.store(if max_frames == 0 { 128 } else { max_frames }, Relaxed);
        self.exclusive(|a, _| {
            a.prepare(rate);
            // sounds on their way arrive now, with what they replaced on its way back
            a.sync();
        });
        m.collect(&self.shared);
    }

    /// CLAP's reset, on the audio thread: every note ends at once, and nothing is said about them afterwards.
    pub fn reset(&self) {
        self.with_audio(|a, shared| a.silence(shared));
    }

    fn slot_of(&self, m: &Main, id: u32) -> Option<usize> {
        (0..CONTEXTS).find(|&k| m.contexts[k].prepared && self.shared.slots[k].id.load(Relaxed) == id)
    }

    /// Selects a context on a channel (-1: all) from the next block on. False when the queue is full.
    pub fn select(&self, m: &Main, id: u32, channel: i16) -> bool {
        let Some(k) = self.slot_of(m, id).filter(|_| (-1..16).contains(&channel)) else { return false };
        self.shared.push((k as u32) << 16 | u32::from(channel as u16), Some(&self.shared.slots[k]))
    }
    pub fn choke_retiring(&self) -> bool {
        self.shared.push(CHOKE, None)
    }

    pub fn discard(&self, m: &mut Main, id: u32) -> bool {
        let Some(k) = self.slot_of(m, id).filter(|&k| k > 0) else { return false };
        let done = self.shared.slots[k].users.load(Acquire) == 0;
        if done {
            m.empty(&self.shared, k);
        }
        done
    }

    /// A new context with this patch; its id.
    pub fn publish(&self, m: &mut Main, name: &str, patch: &Patch) -> Result<u32, String> {
        let k = (1..CONTEXTS).find(|&k| !m.contexts[k].prepared && m.next_id != CLAP_INVALID_ID);
        let k = k.ok_or("no free sound context")?;
        m.put(&self.shared, k, patch);
        self.shared.slots[k].id.store(m.next_id, Relaxed);
        m.next_id += 1;
        (m.contexts[k].prepared, m.contexts[k].name) = (true, name.into());
        Ok(m.next_id - 1)
    }

    /// A context's id, name and whether nothing uses it.
    pub fn context<'a>(&self, m: &'a Main, k: usize) -> Option<(&Slot, &'a str)> {
        let c = m.contexts.get(k).filter(|c| c.prepared)?;
        Some((&self.shared.slots[k], &c.name))
    }

    /// Prepares a sound from patch text and values by id.
    pub fn prepare(
        &self,
        m: &mut Main,
        name: &str,
        text: Option<(&str, Base)>,
        values: &[(u32, f64)],
    ) -> Result<u32, String> {
        let (mut trace, mut lap, mut whole) = (Trace::default(), Lap::start(), Lap::start());
        let mut p = match text {
            Some((text, base)) => state::read_patch_text(text, base, &|model| m.model_in_text(model))?,
            None => PatchText::default(),
        };
        trace.add("parse", lap.ms());
        // the sound is built before the values are looked at: its own faults are reported first
        let sound = p.blob.take().map(|blob| m.build(blob, p.base.clone(), &mut trace)).transpose();
        let sound = sound.map_err(|e| if e.starts_with("line") { e } else { format!("line 1: {e}") })?;
        for &(id, x) in values {
            let known = match id {
                MODEL_ID => m.models.get(x.round() as usize).filter(|_| x >= 0.0).map(|e| {
                    p.model = (e.id.clone(), e.sha256.clone());
                }),
                _ => params::index_of(id).filter(|&i| p.give(i, x)).map(|_| ()),
            };
            known.ok_or("invalid parameter")?;
        }
        let model = m.chosen(&p.model);
        let has_sound = sound.is_some();
        lap.ms();
        let id = self.publish(m, name, &Patch::new(&p, model, sound))?;
        if has_sound {
            trace.add("hand", lap.ms());
            trace.add("total", whole.ms());
            trace.print();
        }
        Ok(id)
    }

    /// The default sound as a state.
    pub fn save_state(&self, m: &Main) -> String {
        state::write_state(&m.patch(&self.shared, 0))
    }

    /// Loads the default sound, and selects it on every channel from the next block on.
    pub fn load_state(&self, m: &mut Main, text: &str) -> bool {
        let patch = state::read_state(text).and_then(|p| m.load(p).ok());
        let Some(patch) = patch else { return false };
        m.put(&self.shared, 0, &patch);
        if self.shared.slots[0].channels.load(Relaxed) & 1 != 0 {
            self.shared.show(&patch);
        }
        self.select(m, 0, -1);
        m.host.request_process();
        true
    }

    /// Every sound and selection as a snapshot. The host renders nothing meanwhile, as for every snapshot call but
    /// [`Plugin::prepare_snapshot`].
    pub fn save_snapshot(&self, m: &Main) -> String {
        let selected = self.exclusive(|a, shared| {
            a.apply_selections(shared);
            a.selected
        });
        let sounds = std::array::from_fn(|k| {
            let c = &m.contexts[k];
            c.prepared.then(|| (c.name.as_str(), m.patch(&self.shared, k)))
        });
        state::write_snapshot(&sounds, &selected)
    }

    /// One sound as a snapshot of its own: its default sound, on every channel and the main port.
    pub fn save_sound(&self, m: &Main, id: u32) -> Option<String> {
        self.exclusive(|a, shared| a.apply_selections(shared));
        let k = self.slot_of(m, id)?;
        let mut patch = m.patch(&self.shared, k);
        patch.values[BUS] = 0.0;
        let mut sounds = [const { None }; CONTEXTS];
        sounds[0] = Some((m.contexts[k].name.as_str(), patch));
        Some(state::write_snapshot(&sounds, &[0; 16]))
    }

    /// The snapshot's patches, each built.
    #[allow(clippy::type_complexity)] // the two parts of a snapshot, read once
    fn read_snapshot(&self, m: &Main, text: &str) -> Option<([Option<(String, Patch)>; CONTEXTS], [u8; 16])> {
        let Snapshot { sounds, selected } = state::read_snapshot(text)?;
        let mut patches = [const { None }; CONTEXTS];
        for (to, sound) in patches.iter_mut().zip(sounds) {
            if let Some((name, p)) = sound {
                *to = Some((name, m.load(p).ok()?));
            }
        }
        Some((patches, selected))
    }

    /// Replaces everything by a snapshot; every note ends (its NOTE_END comes with the next block). Changes nothing when
    /// it does not read.
    pub fn load_snapshot(&self, m: &mut Main, text: &str) -> bool {
        let Some((patches, selected)) = self.read_snapshot(m, text) else { return false };
        let ids = patches.iter().skip(1).flatten().count() as u32;
        if ids > CLAP_INVALID_ID - m.next_id {
            return false;
        }
        self.exclusive(|a, shared| {
            a.apply_selections(shared);
            a.end_notes(shared);
            a.selected = selected;
            for (k, patch) in patches.iter().enumerate() {
                let slot = &shared.slots[k];
                let channels =
                    (0..16).filter(|&ch| usize::from(selected[ch]) == k).fold(0u32, |bits, ch| bits | 1 << ch);
                match patch {
                    Some((name, patch)) => {
                        m.put(shared, k, patch);
                        (m.contexts[k].prepared, m.contexts[k].name) = (true, name.clone());
                        slot.id.store(if k == 0 { 0 } else { m.next_id }, Relaxed);
                        m.next_id += u32::from(k > 0);
                    }
                    None if m.contexts[k].prepared => m.empty(shared, k),
                    None => {}
                }
                slot.channels.store(channels, Relaxed);
                slot.voices.store(0, Relaxed);
                slot.users.store(channels.count_ones(), Release);
            }
            if let Some((_, patch)) = &patches[usize::from(selected[0])] {
                shared.show(patch);
            }
            shared.shown_slot.store(usize::from(selected[0]), Relaxed);
        });
        m.host.request_process(); // the NOTE_ENDs owed
        true
    }

    /// Prepares every sound of a snapshot as a new context beside the playing ones, all or none; each channel's id.
    pub fn prepare_snapshot(&self, m: &mut Main, text: &str) -> Result<[u32; 16], String> {
        let (patches, selected) = self.read_snapshot(m, text).ok_or("invalid snapshot")?;
        let needed = patches.iter().flatten().count();
        let free = m.contexts[1..].iter().filter(|c| !c.prepared).count();
        if free < needed || needed as u32 > CLAP_INVALID_ID - m.next_id {
            return Err("no free sound contexts for the snapshot".into());
        }
        let mut ids = [0; CONTEXTS];
        for (id, (name, patch)) in ids.iter_mut().zip(&patches).filter_map(|(id, p)| Some((id, p.as_ref()?))) {
            *id = self.publish(m, name, patch)?;
        }
        Ok(selected.map(|k| ids[usize::from(k)]))
    }

    /// The values of a sound no channel selects, by parameter id.
    pub fn sound_values(&self, m: &Main, id: u32) -> Option<impl Iterator<Item = (u32, f64)> + '_> {
        let slot = &self.shared.slots[self.slot_of(m, id)?];
        let model = (MODEL_ID, slot.model.load(Relaxed) as f64);
        let values = PARAMS.iter().zip(&slot.values).map(|(p, v)| (p.id, f64::from(v.get())));
        (slot.channels.load(Acquire) == 0).then(|| values.chain([model]))
    }

    /// Main thread, when the audio thread asked for it: lets go of the discarded sounds it no longer has.
    pub fn on_main_thread(&self, m: &mut Main) {
        m.collect(&self.shared);
    }

    /// Chooses the shown sound's model; `None`: the built-in one. Notes sounding keep theirs.
    pub fn choose_model(&self, m: &mut Main, item: Option<&Entry>) {
        let index = item.map_or(0, |e| m.models.keep(e));
        let model = item.map_or_else(Chosen::default, |e| Chosen::new(index, e, ""));
        let k = self.shared.shown_slot.load(Relaxed);
        self.shared.slots[k].model.store(index, Relaxed);
        self.shared.shown_model.store(index, Relaxed);
        m.contexts[k].model_to_engine.send(model.model);
        m.contexts[k].model = model;
        m.host.mark_dirty();
    }
    /// The shown sound's model: its id and hash, none for the built-in one.
    pub fn chosen_model<'a>(&self, m: &'a Main) -> Option<(&'a str, &'a str)> {
        let c = &m.contexts[self.shared.shown_slot.load(Relaxed)].model;
        (!c.id.is_empty()).then_some((&c.id, &c.sha256))
    }

    pub fn value(&self, id: u32) -> Option<f64> {
        match id {
            SHEDS_ID => Some(f64::from(self.shared.counters.stream_sheds())),
            MODEL_ID => Some(self.shared.shown_model.load(Relaxed) as f64),
            _ => params::index_of(id).map(|i| f64::from(self.shared.shown[i].get())),
        }
    }

    /// Bytes: the instance's own, the most a context takes before its sound is known, and the audio and pack tables of
    /// the sounds prepared (another instance that shares them counts them too).
    pub fn memory(&self, m: &Main) -> [u64; 3] {
        let own = size_of::<Self>() + Engine::heap_bytes() + size_of::<Decoder>();
        [own as u64, most_context_bytes() as u64, m.asset_bytes()]
    }

    /// Snapshot of the shown sound's elements for the `elements` widget-data feed:
    /// 4 header floats (`active_count`, `total_elements`, `model_kind`, `has_sound`), followed by
    /// 32 element records of 12 floats each:
    /// `[active, key_lo, key_hi, vel_lo, vel_hi, amp_level, pan, coarse, fine, cutoff, resonance, wave_idx]`.
    pub fn widget_elements(&self, m: &Main, out: &mut [f32]) -> usize {
        use oscairn_sample_voice::params::Param;
        const HEADER: usize = 4;
        const SLOTS: usize = 32;
        const STRIDE: usize = 12;
        const TOTAL: usize = HEADER + SLOTS * STRIDE;

        let n = out.len().min(TOTAL);
        out[..n].fill(0.0);
        if n < HEADER {
            return n;
        }
        let slot = self.shared.shown_slot.load(Relaxed).min(CONTEXTS - 1);
        let ctx = &m.contexts[slot];
        let is_zencore = ctx.model.id.contains("zencore") || ctx.model.id.contains("zen-core");
        out[2] = if is_zencore { 1.0 } else { 0.0 };

        let Some(sound) = ctx.sound.as_deref() else {
            return n;
        };
        let total = sound.data.elements.len();
        let vals = &self.shared.slots[slot].values;
        let active = (0..total.min(SLOTS)).filter(|&e| vals[params::ELEMENT_ON + e].get() >= 0.5).count();
        out[0] = active as f32;
        out[1] = total as f32;
        out[3] = 1.0;

        for (e, el) in sound.data.elements.iter().take(SLOTS).enumerate() {
            let base = HEADER + e * STRIDE;
            if base + STRIDE > n {
                break;
            }
            let on = vals[params::ELEMENT_ON + e].get() >= 0.5;
            let klo = vals[params::ELEMENT_KEY_LOW + e].get().round().clamp(0.0, 127.0);
            let khi = vals[params::ELEMENT_KEY_HIGH + e].get().round().clamp(klo, 127.0);
            let vlo = vals[params::ELEMENT_VEL_LOW + e].get().round().clamp(1.0, 127.0);
            let vhi = vals[params::ELEMENT_VEL_HIGH + e].get().round().clamp(vlo, 127.0);
            let lvl = (f32::from(el[Param::AmpLevel]) + vals[params::ELEMENT_LEVEL + e].get()).clamp(0.0, 127.0);
            let pan = (vals[params::ELEMENT_PAN + e].get() + 64.0).clamp(0.0, 127.0);
            let crs = vals[params::ELEMENT_COARSE + e].get().round().clamp(-48.0, 48.0);
            let fin = vals[params::ELEMENT_FINE + e].get().round().clamp(-64.0, 63.0);
            let cut = vals[params::ELEMENT_CUTOFF + e].get().round().clamp(0.0, 1023.0);
            let res = vals[params::ELEMENT_RESONANCE + e].get().round().clamp(0.0, 127.0);
            out[base] = if on { 1.0 } else { 0.0 };
            out[base + 1] = klo;
            out[base + 2] = khi;
            out[base + 3] = vlo;
            out[base + 4] = vhi;
            out[base + 5] = lvl;
            out[base + 6] = pan;
            out[base + 7] = crs;
            out[base + 8] = fin;
            out[base + 9] = cut;
            out[base + 10] = res;
            out[base + 11] = el[Param::Waveform] as f32;
        }
        n
    }
}

fn most_context_bytes() -> usize {
    use oscairn_sample_io::{streamer::Frames, Record, Samples};
    use oscairn_sample_voice::params::{Element, PARAM_COUNT, PART_COUNT};
    use oscairn_sample_voice::playback::SampleView;
    use oscairn_sample_voice::sound::{Region, MAX_ELEMENTS, MAX_REF_BYTES, MAX_REGIONS, MAX_SAMPLES, MAX_WAVEFORMS};
    use oscairn_sample_voice::{Plan, SoundData};
    // the blob with every value written (docs/sound-format.md)
    let blob = 24
        + 2 * PART_COUNT
        + MAX_SAMPLES * (1 + MAX_REF_BYTES)
        + MAX_ELEMENTS * (2 + 4 * PARAM_COUNT)
        + 32 * MAX_REGIONS
        + 2
        + 32 * MAX_WAVEFORMS;
    let data = size_of::<SoundData>()
        + MAX_ELEMENTS * size_of::<Element>()
        + MAX_REGIONS * size_of::<Region>()
        + MAX_SAMPLES * (size_of::<Vec<u8>>() + MAX_REF_BYTES)
        + 32 * MAX_WAVEFORMS;
    let compiled = size_of::<Compiled>()
        + MAX_ELEMENTS * size_of::<Element>()
        + MAX_REGIONS * (size_of::<Region>() + size_of::<(SampleView, Plan)>());
    let buffer = 2 * size_of::<usize>() + size_of::<Vec<i16>>(); // shared, beside its frames
    let samples = size_of::<Samples>()
        + MAX_SAMPLES * size_of::<Record>()
        + MAX_REGIONS * (size_of::<SampleView>() + size_of::<Frames>() + 2 * buffer);
    size_of::<Sound>() + blob + 2 * data + compiled + samples + CONTEXT_ALLOWANCE
}

impl Shared {
    fn show(&self, p: &Patch) {
        for (cell, x) in self.shown.iter().zip(p.values) {
            cell.set(x);
        }
        self.shown_model.store(p.model.index, Relaxed);
    }
}

impl Main {
    fn build(&self, blob: Vec<u8>, base: Base, trace: &mut Trace) -> Result<Arc<Sound>, String> {
        Sound::build(blob, base, &self.host, self.decode_whole, trace)
    }

    /// The patch a state's text describes.
    fn load(&self, mut p: PatchText) -> Result<Patch, String> {
        let (mut trace, mut whole) = (Trace::default(), Lap::start());
        let sound = p.blob.take().map(|blob| self.build(blob, p.base.clone(), &mut trace)).transpose()?;
        if sound.is_some() {
            trace.add("total", whole.ms());
            trace.print();
        }
        Ok(Patch::new(&p, self.chosen(&p.model), sound))
    }

    /// An installed model by id and hash; the built-in one, with a word to the host, when it is not installed.
    fn chosen(&self, (id, sha256): &(String, String)) -> Chosen {
        let found = self.models.find(id, sha256).and_then(|k| Some(Chosen::new(k, self.models.get(k)?, sha256)));
        found.unwrap_or_else(|| {
            let message = format!("model \"{id}\" is not installed; falling back to Oscairn");
            self.host.log(oscairn_clap_sys::clap_sys::ext::log::CLAP_LOG_WARNING, &message);
            Chosen::default()
        })
    }
    fn model_in_text(&self, text: &str) -> Option<(String, String)> {
        let by_number = || self.models.numbered(params::number(text)?);
        let m = self.models.get(self.models.find(text, "").or_else(by_number)?)?;
        Some((m.id.clone(), m.sha256.clone()))
    }

    /// A context's patch for a state, with the values it has now.
    fn patch(&self, shared: &Shared, k: usize) -> PatchRef<'_> {
        let c = &self.contexts[k];
        PatchRef {
            values: shared.slots[k].values(),
            sound: c.sound.as_ref().map(|s| (&s.base, &s.blob[..])),
            model: (&c.model.id, &c.model.sha256),
            element_defaults: c.sound.as_ref().map(|s| &s.element_defaults[..]),
        }
    }

    /// Gives a context its patch and sends it to the audio thread.
    fn put(&mut self, shared: &Shared, k: usize, p: &Patch) {
        let (c, slot) = (&mut self.contexts[k], &shared.slots[k]);
        for (cell, x) in slot.values.iter().zip(p.values) {
            cell.set(x);
        }
        slot.model.store(p.model.index, Relaxed);
        let cost = p.sound.as_ref().map_or(0.0, |s| s.compiled.note_cost);
        slot.note_cost.store(cost.to_bits(), Relaxed);
        c.dropping = false;
        (c.sound, c.model) = (p.sound.clone(), p.model.clone());
        c.to_engine.send(Staged { compiled: p.sound.as_ref().map(|s| s.compiled.clone()), values: p.values });
        c.model_to_engine.send(p.model.model);
    }

    /// Lets go of a context's sound. The engine may still hold it: it gets nothing in its place, and what it gives back
    /// is freed when it did ([`Main::collect`]).
    fn empty(&mut self, shared: &Shared, k: usize) {
        self.put(shared, k, &Patch { values: params::defaults(), model: Chosen::default(), sound: None });
        (self.contexts[k].prepared, self.contexts[k].dropping) = (false, true);
        shared.drops_pending.store(true, Release);
        self.host.request_process(); // that block takes the empty sound and asks for the main thread
    }

    /// Frees the sounds the engine has given back.
    fn collect(&mut self, shared: &Shared) {
        for c in self.contexts.iter_mut().filter(|c| c.dropping) {
            c.dropping = !c.to_engine.clear(Staged::nothing);
        }
        shared.drops_pending.store(self.contexts.iter().any(|c| c.dropping), Release);
    }

    pub fn sounds(&self) -> impl Iterator<Item = &Sound> {
        self.contexts.iter().filter(|c| c.prepared).filter_map(|c| c.sound.as_deref())
    }

    fn asset_bytes(&self) -> u64 {
        let mut seen = std::collections::BTreeSet::new();
        let mut bytes = 0;
        for s in self.sounds() {
            s.samples.each_part(&mut |address, size| {
                if seen.insert(address) {
                    bytes += size as u64;
                }
            });
        }
        bytes
    }
}
