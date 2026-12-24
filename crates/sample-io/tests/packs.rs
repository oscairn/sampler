// SPDX-License-Identifier: AGPL-3.0-or-later
//! Against sweep.osp, a pack of one generated sample: 30,000 frames, mono, 44.1 kHz (see [`pcm`]).
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oscairn_sample_io::loader::Trace;
use oscairn_sample_io::pack::Decoder;
use oscairn_sample_io::{Found, Pack, Samples, Streamer};
use oscairn_sample_voice::{Compiled, Engine, SoundData};
use samplepack::hash::Crc32c;
use samplepack::pack::{trailer_len, write_pack_header, write_trailer, IndexEntry, MAX_PACK, PAGE};

const FRAMES: usize = 30_000;

fn sweep() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sweep.osp")
}

/// What the pack was made from; rounding the sines may differ by a step between maths libraries.
fn pcm(i: usize) -> i16 {
    let i = i as f64;
    (9000.0 * (i * i / 60000.0).sin() + 2000.0 * (i / 7.0).sin()) as i16
}

#[test]
fn a_record_reads_from_any_frame() {
    let record = Found::only(&sweep()).unwrap().check().unwrap();
    assert_eq!((record.info().frames, record.info().channels, record.info().rate), (FRAMES as u32, 1, 44100));
    let mut decoder = Decoder::new();
    for (from, count) in [(0, FRAMES), (1, 10), (4095, 2), (12_345, 9_000), (FRAMES - 1, 1)] {
        let mut out = vec![0; count];
        record.read(from as u32, &mut out, &mut decoder).unwrap();
        assert!(out.iter().enumerate().all(|(k, x)| x.abs_diff(pcm(from + k)) <= 1), "{from} {count}");
    }
}

#[test]
fn a_sample_is_found_by_id_at_its_offset() {
    let pack = Pack::open(&sweep()).unwrap();
    assert!(Arc::ptr_eq(&pack, &Pack::open(&sweep()).unwrap()));
    let (id, _) = pack.samples().next().unwrap();
    assert!(Found::at(&sweep(), 4096, &id, 0, 0).is_ok());
    assert!(Found::at(&sweep(), 8192, &id, 0, 0).is_err());
    assert!(Found::at(&sweep(), 4096, &[0; 32], 0, 0).is_err());
    assert!(Pack::open(Path::new("none.osp")).unwrap_err().contains("cannot open"));
    assert!(Pack::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap_err().contains("not a valid"));
}

fn sound(region: &str) -> SoundData {
    let text = format!(
        "oscairn-sampler-sound/0\nsample sweep.osp\nelement ampeg_decay1=127 ampeg_decay2=127\n\
         region key=0-127 root=60 element=0 sample=0 {region}\n"
    );
    SoundData::from_text(text.as_bytes()).unwrap()
}

fn load(d: &SoundData, whole: bool) -> Result<Arc<Samples>, String> {
    Samples::load(d, &|_| Found::only(&sweep()), whole, &mut Trace::default())
}

/// Streamed audio is the audio decoded whole: a one-shot to past its end, a loop kept in memory, and one that streams.
#[test]
fn streams_play_what_the_whole_sample_does() {
    let (streamer, streams) = Streamer::new().unwrap();
    streams.offline_switch().set(true); // the engine waits for the I/O thread
    let mut engine = Engine::new(streams);
    for region in ["", "loop=9000-12000", "loop=100-29000"] {
        let d = sound(region);
        let mut play = |whole| {
            let samples = load(&d, whole).unwrap();
            assert_eq!(samples.views()[0].streams(), !whole);
            engine.install(0, Some(Arc::new(Compiled::new(&d, samples.views().to_vec()).unwrap())));
            engine.set_gain(0, 1.0, 0.0);
            engine.reset();
            engine.note_on(0, 0, 0, 67, 1.0);
            let (mut left, mut right) = (vec![0.0; 40_000], vec![0.0; 40_000]);
            for (l, r) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
                engine.render(l, r, 0);
                if engine.take_stream_wake() {
                    streamer.wake();
                }
            }
            left
        };
        let (whole, streamed) = (play(true), play(false));
        assert!(whole.iter().any(|x| x.abs() > 0.01));
        assert!(whole == streamed, "{region}");
    }
    assert_eq!(engine.counters().stream_sheds(), 0);
}

#[test]
fn sounds_share_their_audio_and_faults_are_named() {
    let d = sound("loop=9000-12000");
    let parts = |s: &Samples| {
        let mut parts = Vec::new();
        s.each_part(&mut |address, bytes| parts.push((address, bytes)));
        parts
    };
    let (a, b) = (load(&d, false).unwrap(), load(&d, false).unwrap());
    assert!(!parts(&a).is_empty() && parts(&a) == parts(&b));
    let far = sound("loop=9000-30001");
    assert!(load(&far, false)
        .and_then(|s| Compiled::new(&far, s.views().to_vec()).map(|_| ()).map_err(|e| e.to_string()))
        .is_err());
    let missing = Samples::load(&d, &|_| Err("gone".into()), false, &mut Trace::default());
    assert!(missing.err().is_some_and(|e| e.contains("sweep.osp") && e.contains("gone")));
}

/// A pack whose record passes every header check and states 2^32 - 1 mono frames in blocks of 4,096 (which do not
/// stream), one byte each: none decodes.
fn huge_pack() -> Vec<u8> {
    const BLOCKS: u32 = 1 << 20;
    let checked = 128 + 4 * (BLOCKS as usize + 1); // the fixed header, then the frame table
    let head = checked.next_multiple_of(PAGE);
    let length = head + BLOCKS as usize;
    let mut record = vec![0; length];
    let mut put = |at: usize, v: &[u8]| record[at..at + v.len()].copy_from_slice(v);
    put(0, b"OSPR");
    put(4, &1u16.to_le_bytes());
    put(8, &(length as u64).to_le_bytes());
    put(16, &(checked as u32).to_le_bytes());
    put(24, &(head as u32).to_le_bytes());
    put(80, &48_000u32.to_le_bytes());
    put(84, &[1, 16]); // channels, bits
    for (at, v) in [(88, u32::MAX), (96, 4096), (100, BLOCKS), (104, BLOCKS), (108, 1), (112, 1)] {
        put(at, &v.to_le_bytes());
    }
    (0..=BLOCKS).for_each(|i| put(128 + 4 * i as usize, &i.to_le_bytes()));
    let mut crc = Crc32c::new(); // its own field is still 0
    crc.update(&record[..20]);
    crc.update(&[0; 4]);
    crc.update(&record[24..checked]);
    record[20..24].copy_from_slice(&crc.finish().to_le_bytes());

    let mut pack = vec![0; PAGE];
    write_pack_header(&mut pack).unwrap();
    let entry = IndexEntry { id: [0; 32], offset: PAGE as u64, length: length as u64, preload: head as u64 };
    pack.extend(record);
    let mut trailer = vec![0; trailer_len(1).unwrap()];
    write_trailer(&[entry], pack.len() as u64, &mut trailer).unwrap();
    pack.extend(trailer);
    pack
}

#[test]
fn a_region_too_long_for_memory_is_refused() {
    let path = std::env::temp_dir().join(format!("oscairn-huge-{}.osp", std::process::id()));
    std::fs::write(&path, huge_pack()).unwrap();
    let load = |end| {
        let mut d = sound("");
        d.regions[0].end = end;
        Samples::load(&d, &|_| Found::only(&path), false, &mut Trace::default()).map(|s| s.views().len())
    };
    // 0 is the sample's end, whose guards take the count past 2^32; then the first count over the limit with them
    let over = (MAX_PACK / 2) as u32 - 32 - 1024 + 1;
    let results = [0, u32::MAX - 1056, over, 1000].map(load);
    std::fs::remove_file(&path).unwrap();
    for refused in &results[..3] {
        assert!(refused.as_ref().is_err_and(|e| e.contains("too long to keep in memory")), "{refused:?}");
    }
    assert_eq!(results[3], Ok(1)); // a short part of the same sample loads
}
