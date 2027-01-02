// SPDX-License-Identifier: AGPL-3.0-or-later
//! The C side: the entry, the factory, the plugin's callbacks and each extension's table, each a thin call into
//! [`crate::plugin`]; and the host's events, buffers and streams, read and written.
use std::ffi::{c_char, c_void, CStr};
use std::ops::Range;
use std::sync::atomic::Ordering::*;
use std::sync::PoisonError;

use oscairn_clap_sys::clap_sys::audio_buffer::clap_audio_buffer;
use oscairn_clap_sys::clap_sys::{
    entry::clap_plugin_entry,
    events::*,
    ext::{audio_ports::*, audio_ports_activation::*, log::*, note_ports::*, params::*, render::*, state::*},
    factory::plugin_factory::*,
    host::clap_host,
    id::{clap_id, CLAP_INVALID_ID},
    plugin::{clap_plugin, clap_plugin_descriptor},
    plugin_features::*,
    process::*,
    stream::{clap_istream, clap_ostream},
    version::clap_version,
};
use oscairn_clap_sys::*;
use oscairn_sample_io::hooks;
use oscairn_sample_voice::OUTPUTS;

use crate::host::{given_path, reference, PLUGIN_PATH};
use crate::models;
use crate::params::{self, Param, Target, COUNT, MODEL_ID, PARAMS, SHEDS_ID};
use crate::plugin::{Main, Plugin};
use crate::sound::dependencies;
use crate::state::{Base, MAX_BYTES};
use crate::{CONTEXTS, CONTEXT_BUSES, PORTS};

const _: () = assert!(PORTS + CONTEXT_BUSES + 2 == OUTPUTS);

pub const PLUGIN_ID: &CStr = c"org.oscairn.sampler";
pub const PLUGIN_NAME: &CStr = c"Oscairn Sampler";
/// The CLAP version the plugin is written against.
const CLAP_VERSION: clap_version = clap_version { major: 1, minor: 2, revision: 10 };
/// This plugin's own extension ([`Streaming`]).
pub const STREAMING: &CStr = c"org.oscairn.sampler.streaming/draft-1";
/// Host widget-data feed extension (`oscairn/core/clap-ext/include/oscairn-clap/widget-data.h`).
pub const WIDGET_DATA: &CStr = c"oscairn.widget-data/draft-1";
const ELEMENTS_FEED_ID: clap_id = 1;
const ELEMENTS_FEED_LEN: u32 = 4 + 32 * 12;
const VERSION: &CStr = match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
    Ok(v) => v,
    Err(_) => c"0",
};

struct Features([*const c_char; 4]);
// SAFETY: pointers to static strings
unsafe impl Sync for Features {}
static FEATURES: Features = Features([
    CLAP_PLUGIN_FEATURE_INSTRUMENT.as_ptr(),
    CLAP_PLUGIN_FEATURE_SAMPLER.as_ptr(),
    CLAP_PLUGIN_FEATURE_STEREO.as_ptr(),
    std::ptr::null(),
]);

static DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: PLUGIN_ID.as_ptr(),
    name: PLUGIN_NAME.as_ptr(),
    vendor: c"Oscairn".as_ptr(),
    url: c"https://github.com/oscairn/sampler".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: VERSION.as_ptr(),
    description: c"Sample-playback instrument".as_ptr(),
    features: FEATURES.0.as_ptr(),
};

/// The instance behind a plugin pointer, with the struct the host holds first.
#[repr(C)]
struct Instance {
    clap: clap_plugin,
    plugin: Plugin,
}

/// # Safety
/// `p` is a plugin this factory made and not yet destroyed.
unsafe fn this<'a>(p: *const clap_plugin) -> &'a Plugin {
    unsafe { &(*p.cast::<Instance>()).plugin }
}

/// The instance with the main thread's data.
///
/// # Safety
/// As [`this`], on the main thread, once in a callback.
unsafe fn on_main<'a>(p: *const clap_plugin) -> (&'a Plugin, &'a mut Main) {
    unsafe { (this(p), this(p).main()) }
}

// ---- text ----

/// Copies text into a fixed field, cut at a character's boundary when it is too long.
pub fn copy(text: &str, to: &mut [c_char]) {
    let Some(room) = to.len().checked_sub(1) else { return };
    let n = text.floor_char_boundary(room);
    for (to, byte) in to.iter_mut().zip(text.bytes().take(n).chain([0])) {
        *to = byte as c_char;
    }
}

/// The text of a fixed field; none when it has no end or is not UTF-8.
pub fn fixed_text(field: &[c_char]) -> Option<String> {
    let end = field.iter().position(|c| *c == 0)?;
    String::from_utf8(field[..end].iter().map(|c| *c as u8).collect()).ok()
}

/// A string argument, if it is UTF-8.
///
/// # Safety
/// `s` is null or a NUL-terminated string.
unsafe fn text<'a>(s: *const c_char) -> Option<&'a str> {
    (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) }.to_str().ok()).flatten()
}

/// The host's array.
///
/// # Safety
/// `at` is null or has `count` elements.
unsafe fn list<'a, T>(at: *const T, count: u32) -> &'a [T] {
    if at.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(at, count as usize) }
    }
}
/// # Safety
/// As [`list`], and nothing else uses it.
unsafe fn list_mut<'a, T>(at: *mut T, count: u32) -> &'a mut [T] {
    if at.is_null() {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(at, count as usize) }
    }
}

/// Where the host wants to read why a call failed.
struct Message(*mut c_char, u32);

impl Message {
    fn refuse<T>(&self, why: &str, result: T) -> T {
        // SAFETY: the host's buffer of that size, or null
        copy(why, unsafe { list_mut(self.0, self.1) });
        result
    }
}

// ---- a block's events and buffers ----

pub struct NoteEvent {
    pub port: i16,
    pub id: i32,
    pub channel: i16,
    pub key: i16,
    pub velocity: f64,
}

/// The events the plugin acts on. Their numbers are finite, but a velocity.
pub enum Event {
    Value {
        id: u32,
        channel: i16,
        value: f64,
    },
    /// Of a sound, not of a note.
    Modulation {
        id: u32,
        channel: i16,
        amount: f64,
    },
    NoteOn(NoteEvent),
    NoteOff(NoteEvent),
    NoteChoke(NoteEvent),
    Pressure {
        id: i32,
        channel: i16,
        key: i16,
        value: f64,
    },
    Volume {
        id: i32,
        channel: i16,
        key: i16,
        value: f64,
    },
    Midi([u8; 3]),
}

pub fn events_in(pr: &clap_process) -> Option<&clap_input_events> {
    // SAFETY: the host's list, valid through the call
    unsafe { pr.in_events.as_ref() }
}

pub fn count(e: &clap_input_events) -> u32 {
    // SAFETY: as in `events_in`
    e.size.map_or(0, |f| unsafe { f(e) })
}

pub fn events(e: &clap_input_events) -> impl Iterator<Item = &clap_event_header> {
    // SAFETY: as in `events_in`
    (0..count(e)).filter_map(|i| e.get.and_then(|f| unsafe { f(e, i).as_ref() }))
}

/// An event and its frame.
pub fn event(h: &clap_event_header) -> Option<(u32, Event)> {
    fn read<T>(h: &clap_event_header) -> Option<&T> {
        // SAFETY: an event of the core space is what its type says, as long as its size says
        (h.size as usize >= size_of::<T>()).then(|| unsafe { &*std::ptr::from_ref(h).cast::<T>() })
    }
    if h.space_id != CLAP_CORE_EVENT_SPACE_ID {
        return None;
    }
    let event = match h.type_ {
        CLAP_EVENT_PARAM_VALUE => {
            let e: &clap_event_param_value = read(h)?;
            e.value.is_finite().then_some(Event::Value { id: e.param_id, channel: e.channel, value: e.value })
        }
        CLAP_EVENT_PARAM_MOD => {
            let e: &clap_event_param_mod = read(h)?;
            let for_sound = e.note_id < 0 && e.key < 0 && e.amount.is_finite();
            for_sound.then_some(Event::Modulation { id: e.param_id, channel: e.channel, amount: e.amount })
        }
        CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF | CLAP_EVENT_NOTE_CHOKE => {
            let e: &clap_event_note = read(h)?;
            let (port, id, channel, key) = (e.port_index, e.note_id, e.channel, e.key);
            let note = NoteEvent { port, id, channel, key, velocity: e.velocity };
            Some(match h.type_ {
                CLAP_EVENT_NOTE_ON => Event::NoteOn(note),
                CLAP_EVENT_NOTE_OFF => Event::NoteOff(note),
                _ => Event::NoteChoke(note),
            })
        }
        CLAP_EVENT_NOTE_EXPRESSION => {
            let e: &clap_event_note_expression = read(h)?;
            let (id, channel, key, value) = (e.note_id, e.channel, e.key, e.value);
            match e.expression_id {
                _ if e.port_index > 0 || !value.is_finite() => None,
                CLAP_NOTE_EXPRESSION_PRESSURE => Some(Event::Pressure { id, channel, key, value }),
                CLAP_NOTE_EXPRESSION_VOLUME => Some(Event::Volume { id, channel, key, value }),
                _ => None,
            }
        }
        CLAP_EVENT_MIDI => {
            let e: &clap_event_midi = read(h)?;
            (e.port_index == 0).then_some(Event::Midi(e.data))
        }
        _ => None,
    };
    event.map(|e| (h.time, e))
}

/// The host's tempo for the block, if it gives one.
pub fn tempo(pr: &clap_process) -> Option<f64> {
    // SAFETY: the host's, valid through the call
    let t = unsafe { pr.transport.as_ref() }?;
    (t.flags & CLAP_TRANSPORT_HAS_TEMPO != 0).then_some(t.tempo)
}

/// The host's queue for the plugin's events.
pub struct Out(*const clap_output_events);

impl Out {
    pub fn new(pr: &clap_process) -> Option<Self> {
        Self::of(pr.out_events)
    }
    fn of(events: *const clap_output_events) -> Option<Self> {
        (!events.is_null()).then_some(Self(events))
    }
    fn push(&self, h: *const clap_event_header) -> bool {
        // SAFETY: kept only through the call it came with; `h` heads a whole event
        unsafe { (*self.0).try_push.is_some_and(|f| f(self.0, h)) }
    }
    fn header<T>(time: u32, type_: u16) -> clap_event_header {
        clap_event_header { size: size_of::<T>() as u32, time, space_id: CLAP_CORE_EVENT_SPACE_ID, type_, flags: 0 }
    }
    pub fn note_end(&self, time: u32, port_index: i16, note_id: i32, channel: i16, key: i16) {
        let header = Self::header::<clap_event_note>(time, CLAP_EVENT_NOTE_END);
        let e = clap_event_note { header, note_id, port_index, channel, key, velocity: 0.0 };
        self.push(std::ptr::from_ref(&e).cast());
    }
    /// Whether the host took it.
    pub fn param_value(&self, time: u32, param_id: u32, value: f64) -> bool {
        let e = clap_event_param_value {
            header: Self::header::<clap_event_param_value>(time, CLAP_EVENT_PARAM_VALUE),
            param_id,
            cookie: std::ptr::null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        };
        self.push(std::ptr::from_ref(&e).cast())
    }
}

/// The host's buffers for a block; nothing on 64-bit ones.
fn outputs(pr: &clap_process) -> &[clap_audio_buffer] {
    // SAFETY: the host's, valid through the call
    unsafe { list(pr.audio_outputs, pr.audio_outputs_count) }
}

/// Silence on every channel of the CLAP output ports.
pub fn clear(pr: &clap_process) {
    for b in outputs(pr) {
        // SAFETY: a channel holds the block's frames
        for &c in unsafe { list(b.data32, b.channel_count) }.iter().filter(|c| !c.is_null()) {
            unsafe { std::slice::from_raw_parts_mut(c, pr.frames_count as usize) }.fill(0.0);
        }
    }
}

/// Silence on every stereo shared context output bus the host gave for this block.
///
/// # Safety
/// `context_outputs` is `(null, 0)` or points to `count` valid `clap_audio_buffer` entries for `frames_count` frames.
pub unsafe fn clear_context_outputs(context_outputs: (*const clap_audio_buffer, u32), frames_count: u32) {
    let buffers = unsafe { list(context_outputs.0, context_outputs.1.min(CONTEXT_BUSES as u32)) };
    for b in buffers {
        if let Some([l, r]) = pair(unsafe { list(b.data32, b.channel_count) }) {
            unsafe { std::slice::from_raw_parts_mut(l, frames_count as usize) }.fill(0.0);
            unsafe { std::slice::from_raw_parts_mut(r, frames_count as usize) }.fill(0.0);
        }
    }
}

/// The block's output ports and shared context output buses: Main, To Insert A/B when activated, and any stereo
/// context output buses provided via `oscairn.sound-snapshots/draft-5`.
pub struct Ports {
    pairs: [Option<[*mut f32; 2]>; PORTS],
    buses: [Option<[*mut f32; 2]>; CONTEXT_BUSES],
}

impl Ports {
    /// `None` without a main port to play on.
    ///
    /// # Safety
    /// The host's block and context output buffers; not used after it.
    pub unsafe fn new(
        pr: &clap_process,
        active: u16,
        context_outputs: (*const clap_audio_buffer, u32),
    ) -> Option<Self> {
        let mut pairs = [None; PORTS];
        for (k, (to, b)) in pairs.iter_mut().zip(outputs(pr)).enumerate() {
            if active & 1 << k != 0 {
                *to = pair(unsafe { list(b.data32, b.channel_count) });
            }
        }
        let mut buses = [None; CONTEXT_BUSES];
        let ctx_bufs = unsafe { list(context_outputs.0, context_outputs.1.min(CONTEXT_BUSES as u32)) };
        for (to, b) in buses.iter_mut().zip(ctx_bufs) {
            *to = pair(unsafe { list(b.data32, b.channel_count) });
        }
        pairs[0].map(|_| Self { pairs, buses })
    }

    /// Clears the ports' and context buses' `frames` and calls `f` with them, distinct buffers, and the buffer of each
    /// of the engine's outputs: a port or context bus the host did not give plays on the main one, as `ring`'s two
    /// pairs do without it.
    pub fn with_buffers(
        &self,
        ring: Option<[*mut f32; 4]>,
        frames: Range<usize>,
        f: impl FnOnce(&mut [[&mut [f32]; 2]], [u8; OUTPUTS]),
    ) {
        let mut used = [[std::ptr::null_mut(); 2]; OUTPUTS];
        let mut buffers: [[&mut [f32]; 2]; OUTPUTS] = std::array::from_fn(|_| [&mut [] as &mut [f32], &mut []]);
        let mut of = [0; OUTPUTS];
        let mut count = 0;
        let rings = ring.map(|[a, b, c, d]| [[a, b], [c, d]]);
        let ringing = [0, 1].map(|k| rings.map(|r| r[k]).filter(|[l, r]| l != r));
        for (output, pair) in self.pairs.iter().chain(&self.buses).chain(&ringing).enumerate() {
            let Some(pair) = *pair else { continue };
            if let Some(k) = used[..count].iter().position(|u| *u == pair) {
                of[output] = k as u8;
                continue;
            }
            if used[..count].iter().flatten().any(|u| pair.contains(u)) {
                continue; // it shares one channel with another pair
            }
            // SAFETY: the channel holds the block's frames, and no other buffer here is the same
            let buffer = |c: *mut f32| unsafe { std::slice::from_raw_parts_mut(c.add(frames.start), frames.len()) };
            buffers[count] = pair.map(buffer);
            if output < PORTS + CONTEXT_BUSES {
                buffers[count].iter_mut().for_each(|b| b.fill(0.0));
            }
            (used[count], of[output]) = (pair, count as u8);
            count += 1;
        }
        f(&mut buffers[..count], of)
    }
}

/// The first two channels, when they are two.
fn pair(channels: &[*mut f32]) -> Option<[*mut f32; 2]> {
    let pair = [*channels.first()?, *channels.get(1)?];
    (!pair[0].is_null() && !pair[1].is_null() && pair[0] != pair[1]).then_some(pair)
}

// ---- streams ----

fn write_all(s: *const clap_ostream, text: &str) -> bool {
    // SAFETY: the host's stream
    let Some(f) = unsafe { s.as_ref() }.and_then(|s| s.write) else { return false };
    let mut rest = text.as_bytes();
    while !rest.is_empty() {
        let n = unsafe { f(s, rest.as_ptr().cast(), rest.len() as u64) };
        match usize::try_from(n) {
            Ok(n) if (1..=rest.len()).contains(&n) => rest = &rest[n..],
            _ => return false,
        }
    }
    true
}

fn read_all(s: *const clap_istream) -> Option<String> {
    // SAFETY: the host's stream
    let f = unsafe { s.as_ref() }?.read?;
    let (mut data, mut buffer) = (Vec::new(), [0u8; 4096]);
    loop {
        let n = unsafe { f(s, buffer.as_mut_ptr().cast(), buffer.len() as u64) };
        let part = buffer.get(..usize::try_from(n).ok()?)?;
        if part.is_empty() {
            return String::from_utf8(data).ok();
        }
        if data.len() + part.len() > MAX_BYTES {
            return None;
        }
        data.extend_from_slice(part);
    }
}

// ---- the plugin ----

unsafe extern "C" fn init(p: *const clap_plugin) -> bool {
    let (_, m) = unsafe { on_main(p) };
    m.host.connect();
    m.models = m.host.models();
    true
}
unsafe extern "C" fn destroy(p: *const clap_plugin) {
    drop(unsafe { Box::from_raw(p.cast_mut().cast::<Instance>()) });
}
unsafe extern "C" fn activate(p: *const clap_plugin, rate: f64, _: u32, max: u32) -> bool {
    let (s, m) = unsafe { on_main(p) };
    s.activate(m, rate, max);
    true
}
unsafe extern "C" fn deactivate(_: *const clap_plugin) {}
unsafe extern "C" fn start_processing(_: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn stop_processing(_: *const clap_plugin) {}
unsafe extern "C" fn reset(p: *const clap_plugin) {
    unsafe { this(p) }.reset();
}
unsafe extern "C" fn process(p: *const clap_plugin, pr: *const clap_process) -> clap_process_status {
    let (s, Some(pr)) = (unsafe { this(p) }, unsafe { pr.as_ref() }) else { return CLAP_PROCESS_ERROR };
    if outputs(pr).first().is_none_or(|main| main.channel_count < 2) {
        s.with_audio(|a, _| {
            a.ring = None;
            a.context_outputs = (std::ptr::null(), 0);
        });
        return CLAP_PROCESS_ERROR;
    }
    s.with_audio(|a, shared| a.process(shared, pr)).unwrap_or_else(|| {
        clear(pr);
        CLAP_PROCESS_CONTINUE
    })
}
unsafe extern "C" fn on_main_thread(p: *const clap_plugin) {
    let (s, m) = unsafe { on_main(p) };
    s.on_main_thread(m);
}

unsafe extern "C" fn get_extension(_: *const clap_plugin, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    let is = |ids: &[&CStr]| ids.contains(&id);
    fn table<T>(t: &'static T) -> *const c_void {
        std::ptr::from_ref(t).cast()
    }
    match () {
        _ if is(&[CLAP_EXT_AUDIO_PORTS]) => table(&AUDIO_PORTS),
        _ if is(&[CLAP_EXT_AUDIO_PORTS_ACTIVATION, CLAP_EXT_AUDIO_PORTS_ACTIVATION_COMPAT]) => table(&ACTIVATION),
        _ if is(&[CLAP_EXT_RENDER]) => table(&RENDER),
        _ if is(&[CLAP_EXT_NOTE_PORTS]) => table(&NOTE_PORTS),
        _ if is(&[CLAP_EXT_PARAMS]) => table(&PARAMETERS),
        _ if is(&[CLAP_EXT_STATE]) => table(&STATE),
        _ if is(&[ids::OSCAIRN_EXT_SOUND_CONTEXTS]) => table(&SOUND_CONTEXTS.0),
        _ if is(&[ids::OSCAIRN_EXT_SOUND_SNAPSHOTS, ids::OSCAIRN_EXT_SOUND_SNAPSHOTS_DRAFT_4]) => {
            table(&SOUND_SNAPSHOTS)
        }
        _ if is(&[ids::OSCAIRN_EXT_VOICE_BUDGET_DRAFT_2, ids::OSCAIRN_EXT_VOICE_BUDGET]) => table(&VOICE_BUDGET),
        _ if is(&[ids::OSCAIRN_EXT_MEMORY]) => table(&MEMORY),
        _ if is(&[ids::OSCAIRN_EXT_UI, ids::OSCAIRN_EXT_UI_DRAFT_5, ids::OSCAIRN_EXT_UI_DRAFT_4]) => table(&UI),
        _ if is(&[ids::OSCAIRN_EXT_ASSET_DEPENDENCIES, ids::OSCAIRN_EXT_ASSET_DEPENDENCIES_DRAFT_1]) => {
            table(&DEPENDENCIES)
        }
        _ if is(&[ids::OSCAIRN_EXT_ITEM_CHOICE]) => table(&ITEM_CHOICE),
        _ if is(&[WIDGET_DATA]) => table(&WIDGET_DATA_TABLE),
        _ if is(&[STREAMING]) => table(&STREAMING_TABLE),
        _ => std::ptr::null(),
    }
}

// ---- ports ----

unsafe extern "C" fn audio_ports_count(_: *const clap_plugin, input: bool) -> u32 {
    if input {
        0
    } else {
        PORTS as u32
    }
}
/// Musical output ports: Main, To Insert A, and To Insert B. Shared context buses 1-8 use
/// `oscairn.sound-snapshots/draft-5` (`context_outputs`) rather than CLAP audio output ports.
unsafe extern "C" fn audio_ports_get(
    _: *const clap_plugin,
    i: u32,
    input: bool,
    info: *mut clap_audio_port_info,
) -> bool {
    let Some(info) = unsafe { info.as_mut() }.filter(|_| !input && (i as usize) < PORTS) else { return false };
    let name = match i {
        0 => "Main",
        1 => "To Insert A",
        2 => "To Insert B",
        _ => return false,
    };
    info.id = i;
    copy(name, &mut info.name);
    info.flags = if i == 0 { CLAP_AUDIO_PORT_IS_MAIN } else { 0 };
    info.channel_count = 2;
    info.port_type = CLAP_PORT_STEREO.as_ptr();
    info.in_place_pair = CLAP_INVALID_ID;
    true
}
static AUDIO_PORTS: clap_plugin_audio_ports =
    clap_plugin_audio_ports { count: Some(audio_ports_count), get: Some(audio_ports_get) };

unsafe extern "C" fn can_activate_while_processing(_: *const clap_plugin) -> bool {
    true
}
/// A port takes its sounds only while it is active: until then they play on the main one, and it costs nothing.
unsafe extern "C" fn set_active(p: *const clap_plugin, input: bool, i: u32, on: bool, _: u32) -> bool {
    if input || i as usize >= PORTS {
        return false;
    }
    let ports = unsafe { &this(p).shared.ports };
    if on {
        ports.fetch_or(1 << i, Relaxed);
    } else if i > 0 {
        ports.fetch_and(!(1 << i), Relaxed);
    }
    true
}
static ACTIVATION: clap_plugin_audio_ports_activation = clap_plugin_audio_ports_activation {
    can_activate_while_processing: Some(can_activate_while_processing),
    set_active: Some(set_active),
};

unsafe extern "C" fn note_ports_count(_: *const clap_plugin, input: bool) -> u32 {
    u32::from(input)
}
unsafe extern "C" fn note_ports_get(
    _: *const clap_plugin,
    i: u32,
    input: bool,
    info: *mut clap_note_port_info,
) -> bool {
    let Some(info) = unsafe { info.as_mut() }.filter(|_| input && i == 0) else { return false };
    info.id = 0;
    info.supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI;
    info.preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    copy("Notes", &mut info.name);
    true
}
static NOTE_PORTS: clap_plugin_note_ports =
    clap_plugin_note_ports { count: Some(note_ports_count), get: Some(note_ports_get) };

/// Offline, a voice waits for its stream instead of being given up.
unsafe extern "C" fn has_hard_realtime(_: *const clap_plugin) -> bool {
    false
}
unsafe extern "C" fn render_set(p: *const clap_plugin, mode: clap_plugin_render_mode) -> bool {
    let known = [CLAP_RENDER_REALTIME, CLAP_RENDER_OFFLINE].contains(&mode);
    if known {
        unsafe { this(p) }.offline.set(mode == CLAP_RENDER_OFFLINE);
    }
    known
}
static RENDER: clap_plugin_render =
    clap_plugin_render { has_hard_realtime_requirement: Some(has_hard_realtime), set: Some(render_set) };

// ---- parameters ----

/// A sound's parameter.
fn param(id: clap_id) -> Option<&'static Param> {
    params::index_of(id).map(|i| &PARAMS[i])
}

unsafe extern "C" fn params_count(_: *const clap_plugin) -> u32 {
    COUNT as u32
}
unsafe extern "C" fn params_info(p: *const clap_plugin, i: u32, info: *mut clap_param_info) -> bool {
    let Some(info) = (unsafe { info.as_mut() }) else { return false };
    // every id is its own index
    let (name, flags, min, max, default) = match i {
        SHEDS_ID => {
            ("Late Stream Sheds", CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_STEPPED, 0.0, f64::from(u32::MAX), 0.0)
        }
        MODEL_ID => {
            let last = unsafe { on_main(p) }.1.models.count() - 1;
            ("Model", CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_READONLY, 0.0, last as f64, 0.0)
        }
        _ => {
            let Some(p) = param(i) else { return false };
            let stepped = if p.stepped { CLAP_PARAM_IS_STEPPED } else { 0 };
            let modulates = if p.modulates() { CLAP_PARAM_IS_MODULATABLE } else { 0 };
            (p.name, CLAP_PARAM_IS_AUTOMATABLE | stepped | modulates, p.min, p.max, p.default)
        }
    };
    (info.id, info.flags, info.cookie) = (i, flags, std::ptr::null_mut());
    copy(name, &mut info.name);
    copy("", &mut info.module);
    (info.min_value, info.max_value, info.default_value) = (min, max, default);
    true
}
unsafe extern "C" fn params_value(p: *const clap_plugin, id: clap_id, value: *mut f64) -> bool {
    set(value, unsafe { this(p) }.value(id))
}
/// Writes a result the host asked for, if there is one.
fn set<T>(to: *mut T, value: Option<T>) -> bool {
    // SAFETY: the host's variable, or null
    match (unsafe { to.as_mut() }, value) {
        (Some(to), Some(x)) => {
            *to = x;
            true
        }
        _ => false,
    }
}
unsafe extern "C" fn params_to_text(p: *const clap_plugin, id: clap_id, x: f64, out: *mut c_char, n: u32) -> bool {
    let text = match id {
        SHEDS_ID => format!("{x:.0}"),
        MODEL_ID if x.is_finite() && x.round() >= 0.0 => match unsafe { on_main(p) }.1.models.get(x.round() as usize) {
            Some(m) => m.name.clone(),
            None => return false,
        },
        _ => match param(id) {
            Some(p) => format!("{x:.*}", p.decimals()),
            None => return false,
        },
    };
    // SAFETY: the host's buffer
    let out = unsafe { list_mut(out, n) };
    copy(&text, out);
    !out.is_empty()
}
unsafe extern "C" fn params_from_text(p: *const clap_plugin, id: clap_id, t: *const c_char, x: *mut f64) -> bool {
    let Some(text) = (unsafe { text(t) }) else { return false };
    let value = match id {
        MODEL_ID => unsafe { on_main(p) }.1.models.named(text).map(|k| k as f64),
        _ if id == SHEDS_ID || param(id).is_some() => params::leading_number(text),
        _ => None,
    };
    set(x, value)
}
unsafe extern "C" fn params_flush(
    p: *const clap_plugin,
    events: *const clap_input_events,
    out: *const clap_output_events,
) {
    if let Some(events) = unsafe { events.as_ref() } {
        // never while a block is processed
        unsafe { this(p) }.with_audio(|a, shared| a.flush(shared, events, Out::of(out)));
    }
}
static PARAMETERS: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_info),
    get_value: Some(params_value),
    value_to_text: Some(params_to_text),
    text_to_value: Some(params_from_text),
    flush: Some(params_flush),
};

/// Roles for the role banks; groups for the knobs (1), the ribbon and the switches (2), the tunings and the high-pass
/// cutoff (3), the element LFO's depths (4), the element levels (5), the part offsets (6), the motion lanes (7) and the
/// envelope followers (8).
/// The decays without a role are those whose role another one has.
fn hint(target: Target) -> oscairn_param_hint {
    use oscairn_role::*;
    use oscairn_sample_voice::boxes::Dest;
    let (role, group, priority) = match target {
        Target::Level => (OSCAIRN_ROLE_LEVEL, 0, 1),
        Target::Pan => (OSCAIRN_ROLE_PAN, 0, 0),
        Target::Polyphony => (0, 0, 0),
        Target::Source(8..=15) => (0, 1, 0),
        Target::Source(5 | 6 | 16 | 17) => (0, 2, 0),
        Target::Source(18..=21) => (0, 7, 0),
        Target::Source(_) => (0, 8, 0),
        Target::Bus => (OSCAIRN_ROLE_OUTPUT_BUS, 0, 0),
        Target::Element(_)
        | Target::ElementOn(_)
        | Target::ElementPan(_)
        | Target::ElementCoarse(_)
        | Target::ElementFine(_)
        | Target::ElementCutoff(_)
        | Target::ElementResonance(_)
        | Target::ElementKeyLow(_)
        | Target::ElementKeyHigh(_)
        | Target::ElementVelLow(_)
        | Target::ElementVelHigh(_) => (0, 5, 0),
        Target::Part(_) => (0, 6, 0),
        Target::Offset(dest) => match dest {
            Dest::Cutoff => (OSCAIRN_ROLE_CUTOFF, 0, 2),
            Dest::Resonance => (OSCAIRN_ROLE_RESONANCE, 0, 3),
            Dest::Level => (OSCAIRN_ROLE_LEVEL_1, 0, 0),
            Dest::FegDepth => (OSCAIRN_ROLE_FILTER_ENVELOPE, 0, 4),
            Dest::FegAttack => (OSCAIRN_ROLE_FILTER_ATTACK, 0, 4),
            Dest::FegDecay1 => (OSCAIRN_ROLE_FILTER_DECAY, 0, 4),
            Dest::FegRelease => (OSCAIRN_ROLE_FILTER_RELEASE, 0, 4),
            Dest::AegDecay1 | Dest::AegDecay2 | Dest::FegDecay2 => (0, 0, 4),
            Dest::AegAttack => (OSCAIRN_ROLE_ATTACK, 0, 5),
            Dest::AegRelease => (OSCAIRN_ROLE_RELEASE, 0, 6),
            Dest::Coarse | Dest::Fine | Dest::Hpf => (0, 3, 0),
            Dest::ElfoPitch | Dest::ElfoAmp => (0, 4, 0),
            _ => (0, 0, 0),
        },
    };
    let widget = match target {
        Target::Source(5 | 16 | 17) | Target::ElementOn(_) => oscairn_widget::OSCAIRN_WIDGET_SWITCH,
        _ => 0,
    };
    oscairn_param_hint { role, group, priority, widget, range_high: CLAP_INVALID_ID, ..Default::default() }
}
unsafe extern "C" fn ui_hint(_: *const clap_plugin, id: clap_id, out: *mut oscairn_param_hint) -> bool {
    let own = || oscairn_param_hint { range_high: CLAP_INVALID_ID, ..Default::default() };
    let instance = [SHEDS_ID, MODEL_ID].contains(&id).then(own);
    set(out, param(id).map(|p| hint(p.target)).or(instance))
}
static UI: oscairn_plugin_ui = oscairn_plugin_ui {
    param_hint: Some(ui_hint),
    algorithm: None,
    seconds: None,
    tab_count: None,
    tab: None,
    param_tab: None,
    value_icon: None,
};

// ---- states ----

unsafe extern "C" fn state_save(p: *const clap_plugin, to: *const clap_ostream) -> bool {
    let (s, m) = unsafe { on_main(p) };
    write_all(to, &s.save_state(m))
}
unsafe extern "C" fn state_load(p: *const clap_plugin, from: *const clap_istream) -> bool {
    let (s, m) = unsafe { on_main(p) };
    read_all(from).is_some_and(|text| s.load_state(m, &text))
}
static STATE: clap_plugin_state = clap_plugin_state { save: Some(state_save), load: Some(state_load) };

unsafe extern "C" fn snapshot_save(p: *const clap_plugin, to: *const clap_ostream) -> bool {
    let (s, m) = unsafe { on_main(p) };
    write_all(to, &s.save_snapshot(m))
}
unsafe extern "C" fn snapshot_load(p: *const clap_plugin, from: *const clap_istream) -> bool {
    let (s, m) = unsafe { on_main(p) };
    read_all(from).is_some_and(|text| s.load_snapshot(m, &text))
}
static SNAPSHOT: clap_plugin_state = clap_plugin_state { save: Some(snapshot_save), load: Some(snapshot_load) };

// ---- sound contexts and snapshots ----

unsafe extern "C" fn contexts_capacity(_: *const clap_plugin) -> u32 {
    CONTEXTS as u32
}
unsafe extern "C" fn contexts_get(p: *const clap_plugin, k: u32, out: *mut oscairn_sound_context_info) -> bool {
    let (s, m) = unsafe { on_main(p) };
    let info = s.context(m, k as usize).map(|(slot, name)| {
        let mut info = oscairn_sound_context_info {
            id: slot.id.load(Relaxed),
            selected_channels: slot.channels.load(Relaxed),
            active_voices: slot.voices.load(Relaxed),
            idle: slot.users.load(Acquire) == 0,
            ..Default::default()
        };
        copy(name, &mut info.name);
        info
    });
    set(out, info)
}

/// A sound's name: at most 63 bytes.
///
/// # Safety
/// As [`text`].
unsafe fn sound_name<'a>(name: *const c_char) -> Option<&'a str> {
    unsafe { text(name) }.filter(|n| n.len() < 64)
}
unsafe extern "C" fn contexts_prepare(
    p: *const clap_plugin,
    name: *const c_char,
    values: *const oscairn_sound_parameter,
    count: u32,
    patch: *const c_char,
    base: *const oscairn_asset_ref,
    message: *mut c_char,
    capacity: u32,
) -> u32 {
    let message = Message(message, capacity);
    let Some(name) = (unsafe { sound_name(name) }) else {
        return message.refuse("invalid sound name", CLAP_INVALID_ID);
    };
    let base = unsafe { base.as_ref() }.map_or_else(
        || Some(Base::default()),
        |b| Some(Base { library: fixed_text(&b.library)?, path: fixed_text(&b.path)? }),
    );
    let Some(base) = base else { return message.refuse("line 1: invalid base asset reference", CLAP_INVALID_ID) };
    let patch = match unsafe { text(patch) } {
        None if !patch.is_null() => return message.refuse("line 1: not UTF-8", CLAP_INVALID_ID),
        text => text.map(|t| (t, base)),
    };
    if values.is_null() && count > 0 {
        return message.refuse("invalid parameter", CLAP_INVALID_ID);
    }
    let values: Vec<_> = unsafe { list(values, count) }.iter().map(|v| (v.id, v.value)).collect();
    let (s, m) = unsafe { on_main(p) };
    s.prepare(m, name, patch, &values).unwrap_or_else(|why| message.refuse(&why, CLAP_INVALID_ID))
}
unsafe extern "C" fn contexts_select(p: *const clap_plugin, id: u32, channel: i16) -> bool {
    let (s, m) = unsafe { on_main(p) };
    s.select(m, id, channel)
}
unsafe extern "C" fn contexts_discard(p: *const clap_plugin, id: u32) -> bool {
    let (s, m) = unsafe { on_main(p) };
    s.discard(m, id)
}
struct Contexts(oscairn_plugin_sound_contexts);
// SAFETY: functions and a pointer to a static table
unsafe impl Sync for Contexts {}
static SOUND_CONTEXTS: Contexts = Contexts(oscairn_plugin_sound_contexts {
    capacity: Some(contexts_capacity),
    get: Some(contexts_get),
    prepare: Some(contexts_prepare),
    select: Some(contexts_select),
    discard: Some(contexts_discard),
    state: &SNAPSHOT,
    prepare_preset: None,
});

unsafe extern "C" fn snapshots_prepare(
    p: *const clap_plugin,
    snapshot: *const clap_istream,
    selected: *mut u32,
    message: *mut c_char,
    capacity: u32,
) -> bool {
    let message = Message(message, capacity);
    if selected.is_null() {
        return message.refuse("invalid arguments", false);
    }
    let (s, m) = unsafe { on_main(p) };
    let made = read_all(snapshot).ok_or("invalid snapshot".into()).and_then(|text| s.prepare_snapshot(m, &text));
    match made {
        Ok(ids) => {
            // SAFETY: the host gives 16
            unsafe { list_mut(selected, 16) }.copy_from_slice(&ids);
            true
        }
        Err(why) => message.refuse(&why, false),
    }
}
/// The buffer retiring sounds ring out into, for the next block.
unsafe extern "C" fn snapshots_ring_out(p: *const clap_plugin, buffer: *const clap_audio_buffer) {
    let channels = unsafe { buffer.as_ref().map_or(&[][..], |b| list(b.data32, b.channel_count)) };
    let ring = channels.first_chunk::<4>().filter(|c| c.iter().all(|c| !c.is_null())).copied();
    unsafe { this(p) }.with_audio(|a, _| a.ring = ring);
}
unsafe extern "C" fn snapshots_choke_retiring(p: *const clap_plugin) -> bool {
    unsafe { this(p) }.choke_retiring()
}
unsafe extern "C" fn snapshots_save_sound(p: *const clap_plugin, id: u32, to: *const clap_ostream) -> bool {
    let (s, m) = unsafe { on_main(p) };
    s.save_sound(m, id).is_some_and(|text| write_all(to, &text))
}
unsafe extern "C" fn snapshots_values(
    p: *const clap_plugin,
    id: u32,
    out: *mut oscairn_sound_parameter,
    capacity: u32,
) -> u32 {
    let (s, m) = unsafe { on_main(p) };
    let Some(values) = s.sound_values(m, id) else { return 0 };
    for (o, (id, value)) in unsafe { list_mut(out, capacity) }.iter_mut().zip(values) {
        *o = oscairn_sound_parameter { id, value };
    }
    PARAMS.len() as u32 + 1
}
unsafe extern "C" fn snapshots_context_bus_count(_: *const clap_plugin) -> u32 {
    CONTEXT_BUSES as u32
}
/// Stereo shared context output buffers (1-based: buffers[n - 1] is bus n) for the next process() call alone, or none.
unsafe extern "C" fn snapshots_context_outputs(p: *const clap_plugin, buffers: *const clap_audio_buffer, count: u32) {
    let count = if buffers.is_null() { 0 } else { count.min(CONTEXT_BUSES as u32) };
    let ptr = if count == 0 { std::ptr::null() } else { buffers };
    unsafe { this(p) }.with_audio(|a, _| a.context_outputs = (ptr, count));
}
static SOUND_SNAPSHOTS: oscairn_plugin_sound_snapshots = oscairn_plugin_sound_snapshots {
    prepare: Some(snapshots_prepare),
    ring_out: Some(snapshots_ring_out),
    choke_retiring: Some(snapshots_choke_retiring),
    save_sound: Some(snapshots_save_sound),
    sound_values: Some(snapshots_values),
    context_bus_count: Some(snapshots_context_bus_count),
    context_outputs: Some(snapshots_context_outputs),
};

// ---- voice budget ----

unsafe extern "C" fn budget_honors_volume(_: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn budget_set_limits(
    p: *const clap_plugin,
    limit: u32,
    contexts: *const oscairn_voice_budget_context,
    count: u32,
) {
    let contexts = unsafe { list(contexts, count) };
    unsafe { this(p) }.with_audio(|a, _| a.limits().set(limit, contexts));
}
unsafe extern "C" fn budget_active_voices(p: *const clap_plugin, cost: *mut f64) -> u32 {
    let s = unsafe { this(p) };
    set(cost, Some(s.shared.note_cost()));
    s.with_audio(|a, _| a.voice_count()).unwrap_or(0)
}
unsafe extern "C" fn budget_notes(p: *const clap_plugin, out: *mut oscairn_voice_budget_note, capacity: u32) -> u32 {
    let out = unsafe { list_mut(out, capacity) };
    unsafe { this(p) }.with_audio(|a, _| a.list_notes(out)).unwrap_or(0)
}
unsafe extern "C" fn budget_importance(
    p: *const clap_plugin,
    out: *mut oscairn_voice_budget_importance,
    capacity: u32,
) -> u32 {
    let out = unsafe { list_mut(out, capacity) };
    unsafe { this(p) }.with_audio(|a, shared| a.list_importance(shared, out)).unwrap_or(0)
}
/// Both drafts': the second's is the first's and one more function.
static VOICE_BUDGET: oscairn_plugin_voice_budget = oscairn_plugin_voice_budget {
    honors_volume: Some(budget_honors_volume),
    set_limits: Some(budget_set_limits),
    active_voices: Some(budget_active_voices),
    notes: Some(budget_notes),
    importance: Some(budget_importance),
};

// ---- memory, dependencies, models ----

unsafe extern "C" fn memory_estimate(p: *const clap_plugin, _: f64, _: u32, out: *mut oscairn_memory) -> bool {
    unsafe { memory_current(p, out) }
}
unsafe extern "C" fn memory_current(p: *const clap_plugin, out: *mut oscairn_memory) -> bool {
    let (s, m) = unsafe { on_main(p) };
    let [shared_bytes, context_bytes, asset_bytes] = s.memory(m);
    set(out, Some(oscairn_memory { shared_bytes, context_bytes, asset_bytes }))
}
static MEMORY: oscairn_plugin_memory =
    oscairn_plugin_memory { estimate: Some(memory_estimate), current: Some(memory_current) };

unsafe extern "C" fn dependencies_count(p: *const clap_plugin) -> u32 {
    dependencies(unsafe { on_main(p) }.1.sounds()).len() as u32
}
unsafe extern "C" fn dependencies_get(p: *const clap_plugin, i: u32, out: *mut oscairn_asset_ref) -> bool {
    let all = dependencies(unsafe { on_main(p) }.1.sounds());
    // an id is the item's hash
    let one = all.get(i as usize).map(|d| {
        let id = if d.library.is_empty() { d.path.split_once(':').map_or("", |(_, id)| id) } else { "" };
        reference(&d.library, &d.path, id)
    });
    set(out, one)
}
static DEPENDENCIES: oscairn_plugin_asset_dependencies =
    oscairn_plugin_asset_dependencies { count: Some(dependencies_count), get: Some(dependencies_get), optional: None };

/// The model of the shown sound, chosen among the library's items (RFC 0052).
unsafe extern "C" fn item_set(
    p: *const clap_plugin,
    picker: *const c_char,
    kind: *const c_char,
    item: *const oscairn_item,
    message: *mut c_char,
    capacity: u32,
) -> bool {
    let message = Message(message, capacity);
    if p.is_null() {
        return message.refuse("null plugin", false);
    }
    let (s, m) = unsafe { on_main(p) };
    match unsafe { chosen_item(picker, kind, item.as_ref()) } {
        Ok(item) => {
            s.choose_model(m, item.as_ref());
            true
        }
        Err(why) => {
            if let Refused::Model(why) = &why {
                m.host.log(CLAP_LOG_ERROR, &format!("model refused: {why}"));
            }
            let (Refused::Call(why) | Refused::Model(why)) = why;
            message.refuse(&why, false)
        }
    }
}
enum Refused {
    Call(String),
    /// The file is no model this version plays: also the user's to know.
    Model(String),
}
/// The model an item is; `None` for no item.
///
/// # Safety
/// The strings are null or NUL-terminated.
unsafe fn chosen_item(
    picker: *const c_char,
    kind: *const c_char,
    item: Option<&oscairn_item>,
) -> Result<Option<models::Entry>, Refused> {
    let call = |why: String| Err(Refused::Call(why));
    let shown = |s: *const c_char| (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) }.to_string_lossy());
    match shown(picker) {
        None => return call("missing picker id".into()),
        Some(p) if p != models::PICKER => return call(format!("unknown picker '{p}'")),
        _ => {}
    }
    match shown(kind) {
        None => return call("missing item type".into()),
        Some(t) if t != models::FORMAT => return call(format!("unsupported item type '{t}'")),
        _ => {}
    }
    let Some(item) = item else { return Ok(None) };
    if item.type_[0] != 0 && fixed_text(&item.type_).as_deref() != Some(models::FORMAT) {
        return call(format!("item type does not match {}", models::FORMAT));
    }
    if item.version > models::VERSION {
        let (theirs, ours) = (item.version, models::VERSION);
        return call(format!("unsupported model version {theirs}: this sampler reads version {ours}"));
    }
    let Some(id) = fixed_text(&item.id).filter(|id| !id.is_empty() && !models::is_built_in(id)) else {
        return call("invalid model item id".into());
    };
    let Some(sha256) = fixed_text(&item.sha256).filter(|s| s.is_empty() || models::valid_sha256(s)) else {
        return call("invalid model item sha256".into());
    };
    let Some(path) = crate::host::fixed_path(&item.path).filter(|p| !p.as_os_str().is_empty()) else {
        return call("empty model item path".into());
    };
    models::read_item(&path, &id, &sha256).map(Some).map_err(Refused::Model)
}
unsafe extern "C" fn item_get(
    p: *const clap_plugin,
    picker: *const c_char,
    id: *mut c_char,
    sha256: *mut c_char,
) -> bool {
    if p.is_null() || id.is_null() || sha256.is_null() || unsafe { text(picker) } != Some(models::PICKER) {
        return false;
    }
    let (s, m) = unsafe { on_main(p) };
    let Some(model) = s.chosen_model(m) else { return false };
    // SAFETY: the host gives 65 each
    copy(model.0, unsafe { list_mut(id, 65) });
    copy(model.1, unsafe { list_mut(sha256, 65) });
    true
}
static ITEM_CHOICE: oscairn_plugin_item_choice =
    oscairn_plugin_item_choice { set_item: Some(item_set), get_item: Some(item_get) };

// ---- widget data feeds (`oscairn.widget-data/draft-1`) ----

#[repr(C)]
struct OscairnFeedInfo {
    id: clap_id,
    name: [c_char; 64],
    max_length: u32,
    follows: u32,
}

#[repr(C)]
struct OscairnPluginWidgetData {
    feed_count: Option<unsafe extern "C" fn(*const clap_plugin) -> u32>,
    feed: Option<unsafe extern "C" fn(*const clap_plugin, u32, *mut OscairnFeedInfo) -> bool>,
    feed_read: Option<unsafe extern "C" fn(*const clap_plugin, clap_id, *mut f32, u32) -> u32>,
}

unsafe extern "C" fn widget_feed_count(_: *const clap_plugin) -> u32 {
    1
}
unsafe extern "C" fn widget_feed(_: *const clap_plugin, index: u32, info: *mut OscairnFeedInfo) -> bool {
    if index != 0 || info.is_null() {
        return false;
    }
    let out = unsafe { &mut *info };
    out.id = ELEMENTS_FEED_ID;
    out.name = [0; 64];
    copy("elements", &mut out.name);
    out.max_length = ELEMENTS_FEED_LEN;
    out.follows = 0; // OSCAIRN_FEED_FOLLOWS_PARAMETERS
    true
}
unsafe extern "C" fn widget_feed_read(p: *const clap_plugin, feed_id: clap_id, out: *mut f32, capacity: u32) -> u32 {
    if p.is_null() || out.is_null() || feed_id != ELEMENTS_FEED_ID {
        return 0;
    }
    let (s, m) = unsafe { on_main(p) };
    // SAFETY: host provides `capacity` floats at `out`.
    let buf = unsafe { list_mut(out, capacity) };
    s.widget_elements(m, buf) as u32
}
static WIDGET_DATA_TABLE: OscairnPluginWidgetData = OscairnPluginWidgetData {
    feed_count: Some(widget_feed_count),
    feed: Some(widget_feed),
    feed_read: Some(widget_feed_read),
};

// ---- this plugin's own extension ----

/// The count of late streams, and what the tests need of the I/O thread: to stall it, wait for it, slow it and fail its
/// reads, and to count its idle passes, the bytes it read and the calls that woke it.
#[repr(C)]
pub struct Streaming {
    pub sheds: unsafe extern "C" fn(*const clap_plugin) -> u64,
    pub stall: unsafe extern "C" fn(*const clap_plugin, bool),
    pub settle: unsafe extern "C" fn(*const clap_plugin),
    pub fail_reads: unsafe extern "C" fn(*const clap_plugin, bool),
    pub idle_passes: unsafe extern "C" fn(*const clap_plugin) -> u64,
    pub bytes_read: unsafe extern "C" fn(*const clap_plugin) -> u64,
    pub wakes: unsafe extern "C" fn(*const clap_plugin) -> u64,
    pub throttle: unsafe extern "C" fn(*const clap_plugin, u32),
}
unsafe extern "C" fn streaming_sheds(p: *const clap_plugin) -> u64 {
    unsafe { this(p) }.shared.counters.stream_sheds().into()
}
unsafe extern "C" fn streaming_stall(_: *const clap_plugin, on: bool) {
    hooks::stall(on);
}
unsafe extern "C" fn streaming_settle(_: *const clap_plugin) {
    hooks::settle();
}
unsafe extern "C" fn streaming_fail_reads(_: *const clap_plugin, on: bool) {
    hooks::fail_reads(on);
}
unsafe extern "C" fn streaming_idle_passes(_: *const clap_plugin) -> u64 {
    hooks::idle_passes()
}
unsafe extern "C" fn streaming_bytes_read(_: *const clap_plugin) -> u64 {
    hooks::bytes_read()
}
unsafe extern "C" fn streaming_wakes(_: *const clap_plugin) -> u64 {
    hooks::wakes()
}
unsafe extern "C" fn streaming_throttle(_: *const clap_plugin, microseconds: u32) {
    hooks::throttle(microseconds);
}
static STREAMING_TABLE: Streaming = Streaming {
    sheds: streaming_sheds,
    stall: streaming_stall,
    settle: streaming_settle,
    fail_reads: streaming_fail_reads,
    idle_passes: streaming_idle_passes,
    bytes_read: streaming_bytes_read,
    wakes: streaming_wakes,
    throttle: streaming_throttle,
};

// ---- factory and entry ----

unsafe extern "C" fn factory_count(_: *const clap_plugin_factory) -> u32 {
    1
}
unsafe extern "C" fn factory_descriptor(_: *const clap_plugin_factory, i: u32) -> *const clap_plugin_descriptor {
    if i == 0 {
        &DESCRIPTOR
    } else {
        std::ptr::null()
    }
}
unsafe extern "C" fn factory_create(
    _: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    if id.is_null() || unsafe { CStr::from_ptr(id) } != PLUGIN_ID {
        return std::ptr::null();
    }
    let Some(plugin) = Plugin::new(host) else { return std::ptr::null() };
    let clap = clap_plugin {
        desc: &DESCRIPTOR,
        plugin_data: std::ptr::null_mut(),
        init: Some(init),
        destroy: Some(destroy),
        activate: Some(activate),
        deactivate: Some(deactivate),
        start_processing: Some(start_processing),
        stop_processing: Some(stop_processing),
        reset: Some(reset),
        process: Some(process),
        get_extension: Some(get_extension),
        on_main_thread: Some(on_main_thread),
    };
    Box::into_raw(Box::new(Instance { clap, plugin })).cast_const().cast()
}
static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_descriptor),
    create_plugin: Some(factory_create),
};

unsafe extern "C" fn entry_init(path: *const c_char) -> bool {
    if !path.is_null() {
        // SAFETY: the host's string
        let path = unsafe { given_path(path) };
        *PLUGIN_PATH.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
    }
    true
}
unsafe extern "C" fn entry_deinit() {}
unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
    if !id.is_null() && unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        std::ptr::from_ref(&FACTORY).cast()
    } else {
        std::ptr::null()
    }
}

#[allow(non_upper_case_globals)]
#[no_mangle]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_factory),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_ports_and_draft5_sound_snapshots() {
        // Only Main, To Insert A, and To Insert B are exposed as CLAP audio output ports.
        unsafe {
            assert_eq!(audio_ports_count(std::ptr::null(), true), 0);
            assert_eq!(audio_ports_count(std::ptr::null(), false), 3);
            let mut info: clap_audio_port_info = std::mem::zeroed();
            for (i, expected) in [(0, "Main"), (1, "To Insert A"), (2, "To Insert B")] {
                assert!(audio_ports_get(std::ptr::null(), i, false, &mut info));
                assert_eq!(info.id, i);
                assert_eq!(info.channel_count, 2);
                assert_eq!(info.flags & CLAP_AUDIO_PORT_IS_MAIN != 0, i == 0);
                assert_eq!(fixed_text(&info.name).as_deref(), Some(expected));
            }
            assert!(!audio_ports_get(std::ptr::null(), 3, false, &mut info));

            // Both draft-5 and draft-4 queries return the compatible sound-snapshots table.
            let d5 = get_extension(std::ptr::null(), ids::OSCAIRN_EXT_SOUND_SNAPSHOTS.as_ptr());
            let d4 = get_extension(std::ptr::null(), ids::OSCAIRN_EXT_SOUND_SNAPSHOTS_DRAFT_4.as_ptr());
            assert!(!d5.is_null());
            assert_eq!(d5, d4);
            let snap = &*d5.cast::<oscairn_plugin_sound_snapshots>();
            assert_eq!((snap.context_bus_count.expect("context_bus_count"))(std::ptr::null()), 8);
            assert!(snap.context_outputs.is_some());
        }
    }

    #[test]
    fn ports_context_outputs_routing_and_fallback() {
        let mut main_l = [1.0f32; 8];
        let mut main_r = [1.0f32; 8];
        let mut main_ch = [main_l.as_mut_ptr(), main_r.as_mut_ptr()];
        let mut main_buf = clap_audio_buffer {
            data32: main_ch.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let pr = clap_process {
            steady_time: 0,
            frames_count: 8,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut main_buf,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: std::ptr::null(),
            out_events: std::ptr::null(),
        };

        // Without context_outputs (null, 0), every context bus falls back to Main (index 0).
        let ports = unsafe { Ports::new(&pr, 1, (std::ptr::null(), 0)) }.expect("main port");
        ports.with_buffers(None, 0..8, |buffers, of| {
            assert_eq!(buffers.len(), 1);
            assert_eq!(of, [0; OUTPUTS]);
        });

        // With 3 context_outputs, buses 1..=3 get distinct buffers and buses 4..=8 fall back to Main.
        let mut b_l = [[2.0f32; 8]; 3];
        let mut b_r = [[2.0f32; 8]; 3];
        let mut b_ch: [[*mut f32; 2]; 3] = std::array::from_fn(|i| [b_l[i].as_mut_ptr(), b_r[i].as_mut_ptr()]);
        let ctx_bufs: [clap_audio_buffer; 3] = std::array::from_fn(|i| clap_audio_buffer {
            data32: b_ch[i].as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        });
        let ports = unsafe { Ports::new(&pr, 1, (ctx_bufs.as_ptr(), 3)) }.expect("main port");
        ports.with_buffers(None, 0..8, |buffers, of| {
            assert_eq!(buffers.len(), 4);
            assert_eq!(of[0], 0);
            assert_eq!(of[1], 0); // InsA not provided
            assert_eq!(of[2], 0); // InsB not provided
            assert_eq!(of[3], 1); // Bus 1 -> buffers[1]
            assert_eq!(of[4], 2); // Bus 2 -> buffers[2]
            assert_eq!(of[5], 3); // Bus 3 -> buffers[3]
            for bus in 6..PORTS + CONTEXT_BUSES {
                assert_eq!(of[bus], 0); // Buses 4..=8 fall back to Main
            }
            // Context buffers were zeroed cleanly.
            for buf in buffers.iter() {
                assert!(buf[0].iter().all(|&x| x == 0.0));
                assert!(buf[1].iter().all(|&x| x == 0.0));
            }
        });
    }
}
