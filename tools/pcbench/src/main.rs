// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bench, cost, render and coverage driver for the sample engine, in 128-frame blocks.
//!
//! ```text
//! pcbench render SOUND STORE RATE SECONDS OUT.f32 INTERP EVENT...
//!     stereo interleaved float32. EVENT, on its exact frame: on@t:key:velocity(1-127), off@t:key,
//!     cc@t:64:value (the sustain pedal), cc@t:1:value (the mod wheel). INTERP: sinc | herm.
//!     SOUND: a sound text file (format v0 or v1). STORE: a folder, searched with its subfolders: "sample:<id>" is the
//!     record of that id in any .osp pack there, "waveform:<id>" the file <id>.owf, a path the one-sample pack
//!     STORE/path. Every region is decoded whole.
//! pcbench coverage SOUND [STORE]
//!     what the sound uses that the engine does not cover (one with waveforms needs STORE), a line each:
//!     "not covered: element E ID=VALUE: why", "not covered: part ID=VALUE: why". Exits 1 if any.
//! pcbench dense STORE SOUNDS EVENTS
//!     every sound of a list (a path a line) under one event list (a render event a line): the peak element voices, in
//!     all and of one plan, the peak streams, and the notes and layers refused. No I/O thread runs.
//! pcbench rawq INTERP SEMITONES IN.s16 OUT.f32
//!     a mono 16-bit 44.1 kHz file played (no filter, flat envelope) SEMITONES from its root at 48 kHz, mono float32
//! pcbench cg CASE PLAN INTERP WARM MEASURED TSV
//!     WARM seconds, then MEASURED seconds of blocks, one callgrind dump a block (tools/cost/cg.sh; aarch64).
//!     PC_SOUNDS=N: the sound in N slots, slot k on output bus k + 1, notes taken in turn.
//! pcbench time      thread CPU and wall time a block for every case, also 1 and 2 notes in each of 5 and 8 sounds
//! pcbench check     random notes: no sample that is not finite, subnormal or beyond 8
//! pcbench kernels   writes crates/sample-playback/src/bank.rs from its formula
//! pcbench sizes     the engine's fixed sizes
//! ```
//! CASE: rest | held N | shed N (N held voices shed in one block) | release N (N held voices released, their filter
//! envelopes moving the cutoff every control step). PLAN: mono | stereo (the pads' element: filter type 0, the pads'
//! envelopes) | mono-thru | stereo-thru | mono-tN | stereo-tN (filter type N); each with -eq (the element EQ's peak) or
//! -stream (a 4,096-frame head in memory, the rest from stream rings filled between blocks). 48 kHz, built-in samples.
use std::collections::BTreeMap;
use std::error::Error;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{fence, AtomicBool, Ordering::*};
use std::sync::Arc;

use oscairn_sample_io::loader::{read_waveforms, sample_id, Trace};
use oscairn_sample_io::{Found, Pack, Region as IoRegion, Samples};
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::{PARAMS, PARTS};
use oscairn_sample_voice::playback::stream::{streams, IoState, StreamsIo, POOL_BYTES, STREAMS};
use oscairn_sample_voice::playback::view::{Loop, GUARD_PRE};
use oscairn_sample_voice::playback::{interp, SampleView};
use oscairn_sample_voice::*;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const B: usize = 128;
const RATE: f64 = 48000.0;

/// The pads' element (a 17-region pad): the values that differ from the defaults.
const PAD_ELEMENT: &str = "element ampeg_attack=30 ampeg_decay2=127 ampeg_release=127 fil_type=0 fil_cutoff=244 \
                           fil_resonance=6 fileg_decay1=0 fileg_decay2=59 fileg_release=86 fileg_attack_level=128 \
                           fileg_release_level=126 fileg_depth=52 fileg_veldepth=39";

#[derive(Clone, Copy)]
enum Do {
    On { key: i32, velocity: i32 },
    Off { key: i32 },
    Pedal(i32),
    Wheel(i32),
}

#[derive(Clone, Copy)]
struct Event {
    frame: usize,
    what: Do,
}

/// `on@0.5:60:100` and its like.
fn event(text: &str, rate: f64) -> Result<Event> {
    let read = || {
        let (kind, rest) = text.split_once('@')?;
        let mut parts = rest.split(':');
        let time: f64 = parts.next()?.parse().ok()?;
        let numbers: Vec<i32> = parts.map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let what = match (kind, &numbers[..]) {
            ("on", &[key, velocity]) => Do::On { key, velocity },
            ("off", &[key]) => Do::Off { key },
            ("cc", &[64, value]) => Do::Pedal(value),
            ("cc", &[1, value]) => Do::Wheel(value),
            _ => return None,
        };
        Some(Event { frame: (time * rate).round() as usize, what })
    };
    read().ok_or_else(|| format!("bad event {text}").into())
}

/// The events of block `b`, their frames from its start. `at`: the next event.
fn events_of(all: &[Event], at: &mut usize, b: usize) -> Vec<Event> {
    let rest = &all[*at..];
    let n = rest.iter().take_while(|e| e.frame < (b + 1) * B).count();
    *at += n;
    rest[..n].iter().map(|e| Event { frame: e.frame - b * B, ..*e }).collect()
}

/// The engine with voice slots taken in order, as the plugin would.
struct Bench {
    engine: Engine,
    io: StreamsIo,
    /// The key a slot's note is held on, or waits for the pedal on.
    keys: [Option<i32>; MAX_VOICES],
    pedaled: [bool; MAX_VOICES],
    pedal: bool,
    /// The sound is in this many slots.
    sounds: usize,
    started: usize,
    left: [f32; B],
    right: [f32; B],
    buses: Vec<[[f32; B]; 2]>,
}

impl Bench {
    fn new(rate: f64, interpolation: Interpolation) -> Self {
        let (streams, io) = streams(None);
        let mut engine = Engine::new(streams);
        engine.prepare(rate);
        engine.set_interpolation(interpolation);
        Self {
            engine,
            io,
            keys: [None; MAX_VOICES],
            pedaled: [false; MAX_VOICES],
            pedal: false,
            sounds: 1,
            started: 0,
            left: [0.0; B],
            right: [0.0; B],
            buses: Vec::new(),
        }
    }

    /// `views`: a region's each.
    fn load(&mut self, data: &SoundData, views: Vec<SampleView>) -> Result<()> {
        let compiled = Arc::new(Compiled::new(data, views)?);
        for k in 0..self.sounds {
            self.engine.install(k, Some(compiled.clone()));
            self.engine.set_gain(k, 1.0, 0.0);
            if self.sounds > 1 {
                self.engine.route(k, k + 1, true);
            }
        }
        if self.sounds > 1 {
            self.buses = vec![[[0.0; B]; 2]; OUTPUTS];
        }
        Ok(())
    }

    fn apply(&mut self, what: Do) {
        match what {
            Do::Wheel(x) => self.engine.set_mod_wheel(0, x as f32 / 127.0),
            Do::Pedal(x) => {
                self.pedal = x >= 64;
                self.engine.set_sustain(0, x as f32 / 127.0);
                for v in (0..MAX_VOICES).filter(|_| !self.pedal) {
                    if std::mem::take(&mut self.pedaled[v]) {
                        self.engine.note_off(v);
                        self.keys[v] = None;
                    }
                }
            }
            Do::On { key, velocity } => {
                let free = (0..MAX_VOICES).find(|&v| !self.engine.voice(v).sounding);
                // with no slot the engine counts it as refused
                let (v, sound) = (free.unwrap_or(MAX_VOICES), self.started % self.sounds);
                self.engine.note_on(v, sound, 0, key, velocity as f32 / 127.0);
                if free.is_some() {
                    self.keys[v] = Some(key);
                    self.started += 1;
                }
            }
            Do::Off { key } => {
                let held = (0..MAX_VOICES).find(|&v| {
                    let s = self.engine.voice(v);
                    self.keys[v] == Some(key) && !self.pedaled[v] && s.sounding && !s.releasing
                });
                match held {
                    Some(v) if self.pedal => {
                        self.engine.key_up(v);
                        self.pedaled[v] = true;
                    }
                    Some(v) => {
                        self.engine.note_off(v);
                        self.keys[v] = None;
                    }
                    None => {}
                }
            }
        }
    }

    /// One block into `left` and `right`, with several sounds through a bus each.
    fn block(&mut self, events: &[Event]) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.buses.as_flattened_mut().iter_mut().for_each(|b| b.fill(0.0));
        let mut at = 0;
        for e in events {
            self.render(at..e.frame);
            at = e.frame;
            self.apply(e.what);
        }
        self.render(at..B);
        for [l, r] in &self.buses {
            self.left.iter_mut().zip(l).for_each(|(o, x)| *o += x);
            self.right.iter_mut().zip(r).for_each(|(o, x)| *o += x);
        }
    }
    fn render(&mut self, frames: std::ops::Range<usize>) {
        let from = frames.start;
        if frames.is_empty() {
        } else if self.buses.is_empty() {
            self.engine.render(&mut self.left[frames.clone()], &mut self.right[frames], from);
        } else {
            let mut pairs = self.buses.iter_mut().map(|[l, r]| [&mut l[frames.clone()], &mut r[frames.clone()]]);
            let mut buffers: [[&mut [f32]; 2]; OUTPUTS] = std::array::from_fn(|_| pairs.next().unwrap());
            let of = std::array::from_fn(|k| k as u8);
            self.engine.render_buses(&mut Buses { buffers: &mut buffers, of }, from);
        }
    }

    fn samples(&self) -> impl Iterator<Item = f32> + '_ {
        self.left.iter().zip(&self.right).flat_map(|(l, r)| [*l, *r])
    }
}

// ---- sounds from a store ----

/// A store folder: its samples and its waveform files, by id.
struct Store {
    root: PathBuf,
    samples: BTreeMap<[u8; 32], Found>,
    waveforms: BTreeMap<String, PathBuf>,
}

impl Store {
    fn new(root: &Path) -> Result<Self> {
        let mut s = Self { root: root.into(), samples: BTreeMap::new(), waveforms: BTreeMap::new() };
        let mut folders = vec![root.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))? {
                let path = entry?.path();
                match path.extension().and_then(|e| e.to_str()) {
                    _ if path.is_dir() => folders.push(path),
                    Some("owf") => {
                        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        s.waveforms.insert(id, path);
                    }
                    // a file that is no pack is skipped
                    Some("osp") => s.samples.extend(Pack::open(&path).iter().flat_map(|p| p.samples())),
                    _ => {}
                }
            }
        }
        Ok(s)
    }

    fn sample(&self, reference: &str) -> std::result::Result<Found, String> {
        match sample_id(reference.as_bytes()) {
            Some(id) => self.samples.get(&id).cloned().ok_or("no pack in the store holds it".into()),
            None => Found::only(&self.root.join(reference)),
        }
    }
    fn waveform(&self, reference: &str) -> std::result::Result<PathBuf, String> {
        let id = reference.trim_start_matches("waveform:");
        self.waveforms.get(id).cloned().ok_or("not in the store".into())
    }

    /// The sound's regions' audio.
    fn load(&self, d: &SoundData, whole: bool) -> Result<Arc<Samples>> {
        let io_regions: Vec<IoRegion> = d
            .regions
            .iter()
            .map(|r| IoRegion { sample: usize::from(r.sample), start: r.start, end: r.end, looped: r.looped })
            .collect();
        Ok(Samples::load(&d.samples, &io_regions, &|r| self.sample(r), whole, &mut Trace::default())?)
    }
}

/// The sound a file holds, its waveforms expanded from the store.
fn sound(path: &str, store: Option<&Store>) -> Result<SoundData> {
    let text = std::fs::read(path).map_err(|e| format!("cannot open {path}: {e}"))?;
    let d = SoundData::from_text(&text).map_err(|e| format!("sound: {e}"))?;
    if d.waveforms.is_empty() {
        return Ok(d);
    }
    let store = store.ok_or("the sound plays waveforms: give the store")?;
    let files = read_waveforms(&d.waveforms, &|r| store.waveform(r), &mut Trace::default())?;
    let waveforms: Vec<sound::WaveformData> = files
        .into_iter()
        .map(|w| sound::WaveformData {
            banks: w
                .banks
                .into_iter()
                .map(|b| sound::KeyBank {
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
    Ok(d.expand(&waveforms)?)
}

fn interpolation(name: &str) -> Interpolation {
    if name == "herm" {
        Interpolation::Hermite
    } else {
        Interpolation::Sinc
    }
}

fn write_floats(path: &str, samples: &[f32]) -> Result<()> {
    let bytes: Vec<u8> = samples.iter().flat_map(|x| x.to_le_bytes()).collect();
    Ok(std::fs::write(path, bytes)?)
}

fn render(args: &[&str]) -> Result<()> {
    let [path, store, rate, seconds, out, interp, events @ ..] = args else { return usage() };
    let (rate, seconds): (f64, f64) = (rate.parse()?, seconds.parse()?);
    let store = Store::new(Path::new(store))?;
    let d = sound(path, Some(&store))?;
    let samples = store.load(&d, true)?;
    let mut b = Bench::new(rate, interpolation(interp));
    b.load(&d, samples.views().to_vec())?;
    let mut events = events.iter().map(|e| event(e, rate)).collect::<Result<Vec<_>>>()?;
    events.sort_by_key(|e| e.frame);
    let (mut audio, mut at) = (Vec::new(), 0);
    for k in 0..(seconds * rate) as usize / B + 1 {
        b.block(&events_of(&events, &mut at, k));
        audio.extend(b.samples());
    }
    write_floats(out, &audio)
}

fn coverage(args: &[&str]) -> Result<()> {
    let [path, store @ ..] = args else { return usage() };
    let store = store.first().map(|s| Store::new(Path::new(s))).transpose()?;
    let d = sound(path, store.as_ref())?;
    let gaps = gaps(&d);
    for g in &gaps {
        let why = g.why;
        match g.place {
            Place::Regions => println!("not covered: region 0: {why}"),
            Place::Part(k) => println!("not covered: part {}={}: {why}", PARTS[k].id, d.part.0[k]),
            Place::Element(e, p) => {
                let k = p as usize;
                println!("not covered: element {e} {}={}: {why}", PARAMS[k].id, d.elements[e].0[k]);
            }
        }
    }
    println!("{} value(s) not covered", gaps.len());
    std::process::exit(i32::from(!gaps.is_empty()))
}

fn dense(args: &[&str]) -> Result<()> {
    let [store, sounds, events] = args else { return usage() };
    let store = Store::new(Path::new(store))?;
    let lines = |path: &str| -> Result<Vec<String>> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot open {path}: {e}"))?;
        Ok(text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
    };
    let mut events = lines(events)?.iter().map(|l| event(l, RATE)).collect::<Result<Vec<_>>>()?;
    events.sort_by_key(|e| e.frame);
    let blocks = (events.last().map_or(0, |e| e.frame) + 24000) / B; // and half a second
    for path in lines(sounds)? {
        let d = sound(&path, Some(&store))?;
        // not whole: the regions stream, so the streams are counted
        let samples = store.load(&d, false)?;
        let mut b = Bench::new(RATE, Interpolation::Sinc);
        b.load(&d, samples.views().to_vec())?;
        let (mut at, mut voices, mut of_plan, mut streaming) = (0, 0, 0, 0);
        for k in 0..blocks {
            b.block(&events_of(&events, &mut at, k));
            voices = voices.max(b.engine.element_voices());
            of_plan = of_plan.max(b.engine.fullest_pool().1);
            streaming = streaming.max((0..STREAMS).filter(|&k| !matches!(b.io.poll(k), IoState::Free)).count());
        }
        let c = b.engine.counters();
        println!(
            "{path} peak element voices {voices}, peak one plan {of_plan}, peak streams {streaming}, skipped notes {}, \
             stream sheds {}",
            c.skipped_notes(),
            c.stream_sheds()
        );
    }
    Ok(())
}

fn rawq(args: &[&str]) -> Result<()> {
    let [interp, semitones, input, out] = args else { return usage() };
    let semitones: f64 = semitones.parse()?;
    let pcm: Vec<i16> = std::fs::read(input)?.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    // the semitones as the region's tuning, from its root
    let text = "oscairn-sampler-sound/0\nsample noise\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n\
                region key=0-127 root=60 element=0 sample=0\n";
    let mut d = SoundData::from_text(text.as_bytes())?;
    d.regions[0].tune = (semitones * 10000.0).round() as i32;
    let mut b = Bench::new(RATE, interpolation(interp));
    b.load(&d, vec![SampleView::whole(&pcm, 1, 44100.0)?])?;
    let ratio = (semitones / 12.0).exp2() * 44100.0 / RATE;
    let frames = (4.0 * RATE).min((pcm.len() as f64 - 4096.0) / ratio);
    let mut audio = Vec::new();
    for k in 0..frames as usize / B {
        let on = [Event { frame: 0, what: Do::On { key: 60, velocity: 127 } }];
        b.block(if k == 0 { &on } else { &[] });
        audio.extend_from_slice(&b.left);
    }
    write_floats(out, &audio)
}

// ---- the cost cases ----

/// The built-in sample, 60,000 looped frames of band-limited noise: mono at 44.1 kHz, stereo at 40 kHz.
fn builtin(channels: u8) -> SampleView {
    let mut random = 12345u32;
    let (mut a, mut b, mut c) = (0f32, 0f32, 0f32);
    let mut pcm = Vec::new();
    for _ in 0..60000 {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let x = (random as i32 >> 8) as f32 / 8_388_608.0;
        a += 0.3 * (x - a);
        b += 0.3 * (a - b);
        c += 0.2 * (x - c);
        pcm.push((b * 20000.0) as i16);
        if channels == 2 {
            pcm.push((c * 20000.0) as i16);
        }
    }
    SampleView::whole(&pcm, channels, if channels == 2 { 40000.0 } else { 44100.0 }).expect("a whole sample")
}

const HEAD: u32 = 4096;
const LOOP: Loop = Loop { start: 1000, end: 59000 };

/// The I/O thread of a streamed plan, run between blocks: every ring in use filled as far as it goes, the loop wrapped.
fn serve(io: &mut StreamsIo, written: &mut [u64; STREAMS]) {
    for k in 0..STREAMS {
        match io.poll(k) {
            IoState::Free => continue,
            IoState::Started => written[k] = 0,
            IoState::Active => {}
        }
        let Some(pcm) = io.source::<(Arc<Vec<i16>>, usize)>(k).cloned() else { continue };
        let (room, from) = (io.room(k).0, u64::from(HEAD) + written[k]);
        let (start, length) = (u64::from(LOOP.start), u64::from(LOOP.end - LOOP.start));
        io.write(k, room, |f, channel| {
            let frame = from + f as u64;
            let frame = if frame < start + length { frame } else { start + (frame - start) % length };
            pcm.0[(GUARD_PRE as usize + frame as usize) * pcm.1 + channel]
        });
        written[k] += room as u64;
    }
}

/// The plan's sound, one region over every key. Whether it streams.
fn load_case(b: &mut Bench, plan: &str) -> Result<bool> {
    let channels = if plan.starts_with("stereo") { 2 } else { 1 };
    let mut element = PAD_ELEMENT.to_owned();
    if plan.contains("thru") {
        element += " fil_type=18";
    }
    if let Some((_, rest)) = plan.split_once("-t") {
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !number.is_empty() {
            element += &format!(" fil_type={number}");
        }
    }
    if plan.contains("eq") {
        element += " eq_type=1 eq_freq1=157 eq_gain1=88 eq_q=8";
    }
    let text = format!(
        "oscairn-sampler-sound/0\nsample builtin\n{element}\nregion key=0-127 root=60 element=0 sample=0 loop={}-{}\n",
        LOOP.start, LOOP.end
    );
    let mut view = builtin(channels);
    let streams = plan.contains("stream");
    if streams {
        let pcm = view.buffers().next().expect("its frames").clone();
        view = SampleView::new(pcm.clone(), view.frames(), HEAD, channels, view.rate())?
            .with_loop(LOOP, None)?
            .with_stream(Arc::new((pcm, usize::from(channels))));
    }
    b.load(&SoundData::from_text(text.as_bytes())?, vec![view])?;
    Ok(streams)
}

fn held(n: usize) -> Vec<Event> {
    (0..n).map(|k| Event { frame: 0, what: Do::On { key: 48 + k as i32 % 25, velocity: 100 } }).collect()
}

/// A block, with the wake the plugin's audio thread gives its I/O thread after a block that changed a ring.
fn cost_block(b: &mut Bench, events: &[Event]) {
    static SLEEPING: AtomicBool = AtomicBool::new(false);
    b.block(events);
    if b.engine.take_stream_wake() {
        fence(SeqCst);
        if SLEEPING.load(Relaxed) {
            SLEEPING.swap(false, Relaxed);
        }
    }
}

/// Callgrind's client requests, by the instructions valgrind.h defines for them: they do nothing outside valgrind.
#[derive(Clone, Copy)]
enum Callgrind {
    DumpStats = 0x4354_0000, // "CT"
    ZeroStats,
}
fn callgrind(request: Callgrind) {
    let args = [request as u64, 0, 0, 0, 0, 0];
    #[cfg(target_arch = "aarch64")]
    // SAFETY: rotations that add up to whole turns and a move to itself; valgrind reads `args` and answers in x3
    unsafe {
        std::arch::asm!(
            "ror x12, x12, #3", "ror x12, x12, #13", "ror x12, x12, #51", "ror x12, x12, #61", "orr x10, x10, x10",
            inout("x3") 0u64 => _, in("x4") args.as_ptr(),
        );
    }
    #[cfg(not(target_arch = "aarch64"))]
    let _ = args;
}

fn cg(args: &[&str]) -> Result<()> {
    let (case, n, rest) = match args {
        ["rest", rest @ ..] => ("rest", 0, rest),
        [case @ ("held" | "shed" | "release"), n, rest @ ..] => (*case, n.parse()?, rest),
        _ => return usage(),
    };
    let [plan, interp, warm, measured, tsv] = rest else { return usage() };
    let blocks = |seconds: &str| -> Result<usize> { Ok((seconds.parse::<f64>()? * RATE) as usize / B) };
    let (warm, measured) = (blocks(warm)?, blocks(measured)?);
    let mut tsv = std::fs::File::create(tsv)?;
    let mut b = Bench::new(RATE, interpolation(interp));
    b.sounds = std::env::var("PC_SOUNDS").map_or(Ok(1), |n| n.parse::<usize>())?.clamp(1, MAX_SOUNDS);
    let streams = load_case(&mut b, plan)?;
    let events = held(n);
    let (mut at, mut written, mut hash) = (0, [0; STREAMS], 1_469_598_103_934_665_603u64);
    for k in 0..warm + measured {
        let now = events_of(&events, &mut at, k);
        if streams {
            serve(&mut b.io, &mut written);
        }
        match case {
            "shed" if k == warm => b.engine.shed(n as u32),
            "release" if k == warm => {
                for v in 0..MAX_VOICES {
                    if b.engine.voice(v).sounding {
                        b.engine.note_off(v);
                    }
                }
            }
            _ => {}
        }
        if k < warm {
            b.block(&now);
            b.engine.take_stream_wake();
        } else {
            callgrind(Callgrind::ZeroStats);
            cost_block(&mut b, &now);
            callgrind(Callgrind::DumpStats);
            writeln!(tsv, "{}\t{}", k - warm, b.engine.element_voices())?;
        }
        for x in b.samples() {
            hash = (hash ^ u64::from(x.to_bits())).wrapping_mul(0x100_0000_01b3);
        }
    }
    println!("impl {} hash {hash:016x}", std::env::consts::ARCH);
    Ok(())
}

/// Seconds: this thread's CPU time (the wall clock's where there is none), and the wall clock's.
struct Clock(std::time::Instant);

impl Clock {
    fn cpu(&self) -> f64 {
        #[cfg(unix)]
        {
            // SAFETY: the call fills the struct it is given
            let t = unsafe {
                let mut t: libc::timespec = std::mem::zeroed();
                libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t);
                t
            };
            t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
        }
        #[cfg(not(unix))]
        self.wall()
    }
    fn wall(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

fn stats(what: &str, mut seconds: Vec<f64>) {
    seconds.sort_by(f64::total_cmp);
    let us = |x: f64| x * 1e6;
    let (n, at) = (seconds.len(), |part: f64| us(seconds[(seconds.len() as f64 * part) as usize]));
    println!(
        "  {what:<4} mean {:7.2} median {:7.2} p99 {:7.2} max {:8.2} us",
        us(seconds.iter().sum::<f64>() / n as f64),
        at(0.5),
        at(0.99),
        us(seconds[n - 1])
    );
}

/// `n` notes held in each of `sounds` sounds.
fn time_case(plan: &str, interp: &str, n: usize, sounds: usize) -> Result<()> {
    let clock = Clock(std::time::Instant::now());
    let mut b = Bench::new(RATE, interpolation(interp));
    b.sounds = sounds;
    load_case(&mut b, plan)?;
    let events = held(n * sounds);
    let (mut at, mut sink) = (0, 0.0);
    let (mut wall, mut cpu) = (Vec::new(), Vec::new());
    for k in 0..6 * RATE as usize / B {
        let now = events_of(&events, &mut at, k);
        let (c0, w0) = (clock.cpu(), clock.wall());
        b.block(&now);
        let (w1, c1) = (clock.wall(), clock.cpu());
        sink += b.left[k % B];
        if k >= 2 * RATE as usize / B {
            wall.push(w1 - w0);
            cpu.push(c1 - c0);
        }
    }
    let of = if sounds > 1 { format!(" in each of {sounds} sounds") } else { String::new() };
    println!("case {plan} {interp} held {n}{of}: element voices {} (sink {sink})", b.engine.element_voices());
    stats("wall", wall);
    stats("cpu", cpu);
    Ok(())
}

fn time() -> Result<()> {
    println!("build {}", std::env::consts::ARCH);
    for (plan, interp) in [("mono", "sinc"), ("mono", "herm"), ("stereo", "sinc"), ("stereo", "herm")] {
        for n in [0, 1, 2, 4, 8, 16, 32, 64] {
            time_case(plan, interp, n, 1)?;
        }
        for (sounds, n) in [(5, 1), (5, 2), (8, 1), (8, 2)] {
            time_case(plan, interp, n, sounds)?;
        }
    }
    Ok(())
}

fn check() -> Result<()> {
    let mut seed = 1u32;
    let mut random = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for plan in ["mono", "stereo"] {
        let mut b = Bench::new(44100.0, Interpolation::Sinc);
        load_case(&mut b, plan)?;
        for k in 0..44100 * 20 / B {
            let mut events = Vec::new();
            for on in [true, false] {
                if random(4) == 0 {
                    let (frame, key) = (random(B as u32) as usize, 24 + random(80) as i32);
                    let what = if on { Do::On { key, velocity: 1 + random(127) as i32 } } else { Do::Off { key } };
                    events.push(Event { frame, what });
                }
            }
            events.sort_by_key(|e| e.frame);
            b.block(&events);
            if let Some(x) = b.samples().find(|x| !x.is_finite() || x.is_subnormal() || x.abs() > 8.0) {
                return Err(format!("bad sample {x} at block {k} ({plan})").into());
            }
        }
    }
    println!("check ok");
    Ok(())
}

fn kernels() -> Result<()> {
    print!(
        "// SPDX-License-Identifier: AGPL-3.0-or-later\n\
         //! Written by `pcbench kernels` from [`crate::interp::kernel_tap`]: the interpolation bank, eight taps a row, 65 rows\n\
         //! a kernel (padded to whole cache lines), one kernel per cutoff 1.00, 0.95, ..., 0.05.\n\
         #![allow(clippy::excessive_precision)]\n\n\
         use crate::interp::{{KERNEL_BANK, KERNEL_FLOATS}};\n\n\
         /// Aligned to a first-level cache's way, so the rows a voice touches fall in the same sets in every build (a page on\n\
         /// Windows, whose linker aligns no section further).\n\
         #[repr(C)]\n\
         #[cfg_attr(windows, repr(align(4096)))]\n\
         #[cfg_attr(not(windows), repr(align(8192)))]\n\
         pub struct Bank(pub [f32; KERNEL_BANK * KERNEL_FLOATS]);\n\n\
         #[rustfmt::skip]\n\
         pub static BANK: Bank = Bank([\n"
    );
    for k in 0..interp::KERNEL_BANK {
        println!("    // cutoff {:.2}", interp::kernel_cut(k));
        for phase in 0..interp::KERNEL_FLOATS / interp::TAPS {
            let tap = |t| if phase <= interp::PHASES { interp::kernel_tap(k, phase, t) as f32 } else { 0.0 };
            // two digits of exponent and its sign, as C prints them
            let row: Vec<String> = (0..interp::TAPS)
                .map(|t| {
                    let text = format!("{:.8e}", tap(t));
                    let (digits, exponent) = text.split_once('e').expect("an exponent");
                    let e: i32 = exponent.parse().expect("a number");
                    format!("{digits}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
                })
                .collect();
            println!("    {},", row.join(", "));
        }
    }
    println!("]);");
    Ok(())
}

fn sizes() -> Result<()> {
    println!(
        "note slots {MAX_VOICES}, element voices a plan {POOL_VOICES}, streams {STREAMS}, layers a note {MAX_LAYERS}, \
         plans {}",
        2 * plan::FILTERS
    );
    let (engine, all) = (size_of::<Engine>(), Engine::heap_bytes());
    println!("engine {engine} bytes, slots and pools {} bytes, streams {POOL_BYTES} bytes", all - POOL_BYTES);
    Ok(())
}

fn usage<T>() -> Result<T> {
    Err("usage: see the head of tools/pcbench/src/main.rs".into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["render", ref a @ ..] => render(a),
        ["coverage", ref a @ ..] => coverage(a),
        ["dense", ref a @ ..] => dense(a),
        ["rawq", ref a @ ..] => rawq(a),
        ["cg", ref a @ ..] => cg(a),
        ["time"] => time(),
        ["check"] => check(),
        ["kernels"] => kernels(),
        ["sizes"] => sizes(),
        _ => usage(),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(2);
    }
}
