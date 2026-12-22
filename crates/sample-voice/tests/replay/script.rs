// SPDX-License-Identifier: AGPL-3.0-or-later
//! Plays a script of engine calls (a line each) over generated samples, and returns what came out.
use std::sync::Arc;

use oscairn_sample_voice::boxes::Dest;
use oscairn_sample_voice::playback::stream::{streams, IoState, StreamsIo, RING_FRAMES, STREAMS};
use oscairn_sample_voice::playback::view::{Loop, GUARD_POST, GUARD_PRE, OVERREAD};
use oscairn_sample_voice::playback::SampleView;
use oscairn_sample_voice::{Buses, Compiled, Engine, Interpolation, Model, PartOffset, SoundData, OUTPUTS};

const BLOCK: usize = 128;
/// Of the frames rendered, every so many are returned.
const STEP: usize = 8;

/// A generated sample: guards, then low-passed noise in whole numbers.
struct Pcm {
    data: Arc<Vec<i16>>,
    channels: usize,
    frames: usize,
    rate: f32,
    /// Frames in memory, the rest streamed (0: all of them).
    head: usize,
}

impl Pcm {
    fn new(channels: usize, frames: usize, rate: f32, seed: u32, head: usize) -> Self {
        let mut data = vec![0i16; (GUARD_PRE as usize + frames + GUARD_POST as usize) * channels + OVERREAD as usize];
        let (mut x, mut y) = (seed, 0i32);
        for v in &mut data[GUARD_PRE as usize * channels..][..frames * channels] {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            y += ((x as i32 >> 16) - y) >> 2;
            *v = y as i16;
        }
        Self { data: Arc::new(data), channels, frames, rate, head }
    }
    fn view(&self, looped: Option<Loop>) -> SampleView {
        let head = if self.head == 0 { self.frames } else { self.head };
        let view = SampleView::new(self.data.clone(), self.frames as u32, head as u32, self.channels as u8, self.rate)
            .unwrap();
        if self.head == 0 {
            return view;
        }
        let (data, channels) = (self.data.clone(), self.channels);
        view.with_stream(Arc::new(Rest { data, channels, frames: self.frames as i64, head: head as i64, looped }))
    }
}

/// A region's streamed frames.
struct Rest {
    data: Arc<Vec<i16>>,
    channels: usize,
    frames: i64,
    head: i64,
    looped: Option<Loop>,
}

/// Fills every ring as far as it goes.
fn serve(io: &mut StreamsIo, at: &mut [i64; STREAMS]) {
    for (k, at) in at.iter_mut().enumerate() {
        match io.poll(k) {
            IoState::Free => continue,
            IoState::Started => *at = 0,
            IoState::Active => {}
        }
        let rest: Arc<Rest> = {
            let r: &Rest = io.source(k).unwrap();
            Arc::new(Rest { data: r.data.clone(), ..*r })
        };
        let mut n = io.room(k).0.min(RING_FRAMES) as i64;
        if rest.looped.is_none() {
            n = n.min(rest.frames + i64::from(GUARD_POST) - rest.head - *at).max(0);
        }
        let from = rest.head + *at;
        io.write(k, n as usize, |f, channel| {
            let mut r = from + f as i64;
            if let Some(l) = rest.looped.filter(|l| r >= i64::from(l.end)) {
                r = i64::from(l.start) + (r - i64::from(l.start)) % i64::from(l.end - l.start);
            }
            if r < rest.frames {
                rest.data[(GUARD_PRE as usize + r as usize) * rest.channels + channel]
            } else {
                0
            }
        });
        *at += n;
    }
}

fn dest(k: usize) -> Dest {
    (0..=413).filter_map(Dest::of).find(|&d| d as usize == k).unwrap()
}

/// The words of a line after the first.
struct Words<'a>(std::str::SplitWhitespace<'a>);
impl Words<'_> {
    fn next<T: std::str::FromStr>(&mut self) -> T {
        self.0.next().and_then(|w| w.parse().ok()).expect("a word")
    }
}

/// For each block: its frames left, then right (every [`STEP`]th; the buses summed, bus b at 1 + b/10), then the notes sounding, the element
/// voices, the notes' summed gain, and their layers (100 more for a releasing note). At the end, the engine's counters.
pub fn play(script: &str) -> Vec<f32> {
    let (audio, mut io) = streams(None);
    let mut e = Engine::new(audio);
    let mut served = [0i64; STREAMS];
    let (mut pcm, mut sounds, mut models) = (Vec::<Pcm>::new(), Vec::new(), [Model::default(); 8]);
    let mut out = Vec::new();
    let mut buses = vec![[[0f32; BLOCK]; 2]; OUTPUTS];
    let mut of: [u8; OUTPUTS] = [0; OUTPUTS];
    let mut lines = script.lines();
    while let Some(line) = lines.next() {
        let mut w = Words(line.split_whitespace());
        match w.next::<String>().as_str() {
            "rate" => e.prepare(w.next()),
            "interp" => {
                let herm = w.next::<String>() == "herm";
                e.set_interpolation(if herm { Interpolation::Hermite } else { Interpolation::Sinc });
            }
            "pcm" => pcm.push(Pcm::new(w.next(), w.next(), w.next(), w.next(), w.next())),
            "sound" => {
                let text: String = lines.by_ref().take_while(|l| *l != "end").flat_map(|l| [l, "\n"]).collect();
                let d = SoundData::from_text(text.as_bytes()).unwrap();
                let views = d.regions.iter().map(|r| pcm[usize::from(r.sample)].view(r.looped)).collect();
                sounds.push(Arc::new(Compiled::new(&d, views).unwrap()));
            }
            "install" => {
                let slot = w.next();
                drop(e.install(slot, Some(sounds[w.next::<usize>()].clone())));
            }
            "gain" => e.set_gain(w.next(), w.next(), w.next()),
            "route" => e.route(w.next(), w.next(), w.next::<u8>() != 0),
            "model" => {
                let slot: usize = w.next();
                let (field, x) = (w.next::<String>(), w.next::<f32>());
                let m = &mut models[slot];
                match field.as_str() {
                    "gain_db" => m.output_gain_db = x,
                    "inverted" => m.inverted = x != 0.0,
                    "thru" => m.thru_element_db = x,
                    "floor" => m.amp_floor_db = x,
                    "rel_end" => m.release_end_db = x,
                    "attack" => m.attack_scale = x,
                    "decay" => m.decay_scale = x,
                    "release" => m.release_scale = x,
                    "top" => m.filter_top_hz = x,
                    "cutoff" => m.cutoff_offset_cents = x,
                    "res" => m.resonance_scale = x,
                    "elfo" => m.element_lfo_hz = x,
                    "lag" => m.part_lfo_lag_seconds = x,
                    "glide" => m.glide_tick_seconds = x,
                    "single" => m.single_retrigger_seconds_per_60db = x,
                    f => panic!("model field {f}"),
                }
                e.set_model(slot, *m);
            }
            "buses" => {
                let shared = w.next::<String>() == "shared";
                of = std::array::from_fn(|b| if shared { 0 } else { b as u8 });
            }
            "on" => e.note_on(w.next(), w.next(), w.next(), w.next(), w.next()),
            "off" => e.note_off(w.next()),
            "up" => e.key_up(w.next()),
            "kill" => e.kill(w.next()),
            "choke" => e.choke(w.next(), w.next()),
            "chokerel" => out.push(e.choke_release(w.next()) as f32),
            "sustain" => e.set_sustain(w.next(), w.next()),
            "bend" => e.set_pitch_bend(w.next(), w.next()),
            "wheel" => e.set_mod_wheel(w.next(), w.next()),
            "source" => {
                let channel = w.next();
                match w.next::<u8>() {
                    2 => e.set_pressure(channel, w.next()),
                    3 => e.set_foot(channel, w.next()),
                    _ => e.set_breath(channel, w.next()),
                }
            }
            "keypress" => e.set_key_pressure(w.next(), w.next(), w.next()),
            "voicepress" => e.set_voice_pressure(w.next(), w.next()),
            "control" => e.set_control(w.next(), w.next(), w.next()),
            "offset" => e.set_offset(w.next(), dest(w.next()), w.next()),
            "eoff" => e.set_element_offset(w.next(), w.next(), w.next()),
            "poff" => {
                use PartOffset::*;
                e.set_part_offset(w.next(), [Cutoff, Attack, Decay, Sustain, Release][w.next::<usize>()], w.next());
            }
            "tempo" => e.set_tempo(w.next()),
            "volume" => e.set_volume(w.next(), w.next()),
            "shed" => e.shed(w.next()),
            "reset" => e.reset(),
            "seg" => {
                let (n, from): (usize, usize) = (w.next(), w.next());
                let mut buffers: Vec<[&mut [f32]; 2]> =
                    buses.iter_mut().map(|b| b.each_mut().map(|c| &mut c[from..from + n])).collect();
                e.render_buses(&mut Buses { buffers: &mut buffers, of }, from);
            }
            "block" => {
                for side in 0..2 {
                    out.extend((0..BLOCK).step_by(STEP).map(|i| {
                        let sum =
                            |(b, bus): (usize, &[[f32; BLOCK]; 2])| f64::from(bus[side][i]) * (1.0 + 0.1 * b as f64);
                        buses.iter().enumerate().map(sum).sum::<f64>() as f32
                    }));
                }
                buses.fill([[0.0; BLOCK]; 2]);
                out.extend([e.voice_count() as f32, e.element_voices() as f32]);
                let notes = (0..64).map(|v| (e.output(v), e.voice(v).releasing));
                let (gain, layers) = notes.fold((0.0, 0), |(gain, layers), (o, releasing)| {
                    (gain + o.gain, layers + o.layers + if releasing { 100 } else { 0 })
                });
                out.extend([gain, layers as f32]);
                serve(&mut io, &mut served);
            }
            op => panic!("no operation {op}"),
        }
    }
    let counters = e.counters();
    out.extend([counters.skipped_notes() as f32, counters.stream_sheds() as f32]);
    out
}
