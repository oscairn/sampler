// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plugin through its CLAP entry, in a host of the test's own: no call the host makes on the audio thread allocates or
//! frees, with streams, steals, chokes, parameters, new sounds and discarded ones. (tests/ in the repository's root holds
//! the whole suite against the built plugin.)
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{from_ref, null, null_mut};
use std::sync::OnceLock;

use oscairn_clap_sys::clap_sys::{audio_buffer::*, events::*, factory::plugin_factory::*, host::*, plugin::*};
use oscairn_clap_sys::clap_sys::{process::*, version::CLAP_VERSION};
use oscairn_clap_sys::*;
use oscairn_sampler::ffi::{clap_entry, Streaming, PLUGIN_ID, STREAMING};

thread_local! {
    /// The heap calls of this thread since the count began; none while it is not counting.
    static CALLS: Cell<Option<u32>> = const { Cell::new(None) };
}
struct CountingAlloc;
fn count() {
    let _ = CALLS.try_with(|c| c.set(c.get().map(|n| n + 1)));
}
// SAFETY: the system's allocator
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count();
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn counted<R>(f: impl FnOnce() -> R) -> (R, u32) {
    CALLS.set(Some(0));
    let r = f();
    (r, CALLS.replace(None).unwrap_or(0))
}

unsafe extern "C" fn resolve(
    _: *const clap_host,
    _: *mut oscairn_asset_ref,
    path: *mut c_char,
    capacity: u32,
    _: *mut c_char,
    _: u32,
) -> bool {
    let pack = concat!(env!("CARGO_MANIFEST_DIR"), "/../sample-io/tests/sweep.osp\0").as_bytes();
    assert!(pack.len() <= capacity as usize);
    unsafe { path.copy_from_nonoverlapping(pack.as_ptr().cast(), pack.len()) };
    true
}
unsafe extern "C" fn host_extension(_: *const clap_host, id: *const c_char) -> *const c_void {
    static ASSETS: OnceLock<oscairn_host_assets> = OnceLock::new();
    if unsafe { CStr::from_ptr(id) } != ids::OSCAIRN_EXT_ASSETS {
        return null();
    }
    from_ref(ASSETS.get_or_init(|| oscairn_host_assets { resolve: Some(resolve), ..Default::default() })).cast()
}
unsafe extern "C" fn nothing(_: *const clap_host) {}

#[repr(C)]
union AnyEvent {
    header: clap_event_header,
    note: clap_event_note,
    value: clap_event_param_value,
    midi: clap_event_midi,
}
unsafe extern "C" fn events_size(l: *const clap_input_events) -> u32 {
    unsafe { (*(*l).ctx.cast::<Vec<AnyEvent>>()).len() as u32 }
}
unsafe extern "C" fn events_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    unsafe { from_ref(&(&*(*l).ctx.cast::<Vec<AnyEvent>>())[i as usize]).cast() }
}
unsafe extern "C" fn events_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
    true
}
fn header<T>(time: u32, type_: u16) -> clap_event_header {
    clap_event_header { size: size_of::<T>() as u32, time, space_id: CLAP_CORE_EVENT_SPACE_ID, type_, flags: 0 }
}
fn note(time: u32, type_: u16, key: i16) -> AnyEvent {
    let header = header::<clap_event_note>(time, type_);
    AnyEvent { note: clap_event_note { header, note_id: -1, port_index: 0, channel: 0, key, velocity: 0.8 } }
}
fn value(time: u32, param_id: u32, value: f64) -> AnyEvent {
    let header = header::<clap_event_param_value>(time, CLAP_EVENT_PARAM_VALUE);
    let cookie = null_mut();
    AnyEvent {
        value: clap_event_param_value {
            header,
            param_id,
            cookie,
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        },
    }
}
fn midi(time: u32, data: [u8; 3]) -> AnyEvent {
    AnyEvent { midi: clap_event_midi { header: header::<clap_event_midi>(time, CLAP_EVENT_MIDI), port_index: 0, data } }
}

#[test]
fn the_audio_thread_never_allocates() {
    let host = clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"test".as_ptr(),
        vendor: c"".as_ptr(),
        url: c"".as_ptr(),
        version: c"1".as_ptr(),
        get_extension: Some(host_extension),
        request_restart: Some(nothing),
        request_process: Some(nothing),
        request_callback: Some(nothing),
    };
    // SAFETY: a host's calls, in the order CLAP asks for (one thread plays both parts)
    unsafe {
        assert!(clap_entry.init.unwrap()(c"".as_ptr()));
        let factory: *const clap_plugin_factory =
            clap_entry.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast();
        let p: *const clap_plugin = (*factory).create_plugin.unwrap()(factory, &host, PLUGIN_ID.as_ptr());
        assert!((*p).init.unwrap()(p) && (*p).activate.unwrap()(p, 48000.0, 1, 512));
        let extension = |id: &CStr| {
            let table = (*p).get_extension.unwrap()(p, id.as_ptr());
            assert!(!table.is_null(), "{id:?}");
            table
        };
        let contexts = &*extension(ids::OSCAIRN_EXT_SOUND_CONTEXTS).cast::<oscairn_plugin_sound_contexts>();
        let budget = &*extension(ids::OSCAIRN_EXT_VOICE_BUDGET_DRAFT_2).cast::<oscairn_plugin_voice_budget>();
        let streaming = &*extension(STREAMING).cast::<Streaming>();

        let prepare = |region: &str| {
            let text = CString::new(format!(
                "oscairn-sampler-sound/0\nsample sweep.osp\nelement ampeg_decay1=127 ampeg_release=40\n\
                 region key=0-127 root=60 element=0 sample=0 {region}\n"
            ))
            .unwrap();
            let mut base = oscairn_asset_ref::default();
            base.library[0] = b'x' as c_char;
            let mut why = [0; 256];
            let id =
                contexts.prepare.unwrap()(p, c"s".as_ptr(), null(), 0, text.as_ptr(), &base, why.as_mut_ptr(), 256);
            assert_ne!(id, u32::MAX, "{:?}", CStr::from_ptr(why.as_ptr()));
            id
        };
        let mut playing = prepare("loop=100-29000");
        assert!(contexts.select.unwrap()(p, playing, -1));
        assert!((*p).start_processing.unwrap()(p));

        let mut old = Vec::new();
        let mut audio = [[0f32; 512]; 6];
        let (mut calls, mut peak) = (0, 0f32);
        for block in 0..630u32 {
            if block % 50 == 49 {
                // another sound takes over; the one before it goes once its notes have ended
                old.push(std::mem::replace(&mut playing, prepare(["", "loop=9000-12000"][block as usize / 50 % 2])));
                assert!(contexts.select.unwrap()(p, playing, -1));
            }
            old.retain(|&id| !contexts.discard.unwrap()(p, id));
            let key = |k: u32| 40 + ((block * 7 + k * 5) % 50) as i16;
            let mut events = vec![
                value(0, block % 60, f64::from(block % 9) - 4.0),
                value(0, 0, 1.0),
                note(3, CLAP_EVENT_NOTE_ON, key(0)),
                note(3, CLAP_EVENT_NOTE_ON, key(1)),
                midi(60, [0xb0, [1, 64, 2, 11][block as usize % 4], (block * 37 % 128) as u8]),
                midi(61, [0xe0, 0, (block % 128) as u8]),
                note(90, if block % 5 == 0 { CLAP_EVENT_NOTE_CHOKE } else { CLAP_EVENT_NOTE_OFF }, key(9)),
            ];
            if block % 50 == 20 {
                events.push(note(100, CLAP_EVENT_NOTE_CHOKE, -1)); // so that discarded sounds end
            }
            let input = clap_input_events {
                ctx: from_ref(&events).cast_mut().cast(),
                size: Some(events_size),
                get: Some(events_get),
            };
            let output = clap_output_events { ctx: null_mut(), try_push: Some(events_push) };
            let mut channels: Vec<*mut f32> = audio.iter_mut().map(|c| c.as_mut_ptr()).collect();
            let mut ports: Vec<clap_audio_buffer> = channels
                .chunks_mut(2)
                .map(|c| clap_audio_buffer {
                    data32: c.as_mut_ptr(),
                    data64: null_mut(),
                    channel_count: 2,
                    latency: 0,
                    constant_mask: 0,
                })
                .collect();
            let process = clap_process {
                steady_time: i64::from(block) * 128,
                frames_count: 128,
                transport: null(),
                audio_inputs: null(),
                audio_outputs: ports.as_mut_ptr(),
                audio_inputs_count: 0,
                audio_outputs_count: ports.len() as u32,
                in_events: &input,
                out_events: &output,
            };
            (streaming.settle)(p);
            let mut least = [oscairn_voice_budget_importance::default(); 8];
            let (status, n) = counted(|| {
                budget.set_limits.unwrap()(p, if block % 100 < 50 { 0 } else { 12 }, null(), 0);
                let status = (*p).process.unwrap()(p, &process);
                budget.importance.unwrap()(p, least.as_mut_ptr(), 8);
                budget.active_voices.unwrap()(p, null_mut());
                if block == 400 {
                    (*p).reset.unwrap()(p);
                }
                status
            });
            assert_ne!(status, CLAP_PROCESS_ERROR);
            calls += n;
            peak = audio.iter().flat_map(|c| &c[..128]).fold(peak, |m, x| m.max(x.abs()));
            (*p).on_main_thread.unwrap()(p);
        }
        assert!(old.is_empty());
        assert_eq!(calls, 0);
        assert!((0.01..100.0).contains(&peak), "{peak}");
        assert!((streaming.bytes_read)(p) > 0);
        (*p).stop_processing.unwrap()(p);
        (*p).deactivate.unwrap()(p);
        (*p).destroy.unwrap()(p);
    }
    // and the counter counts
    assert!(counted(|| drop(std::hint::black_box(vec![0u8; 100]))).1 >= 2);
}
