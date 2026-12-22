// SPDX-License-Identifier: AGPL-3.0-or-later
//! The test rig: a sound over generated audio, an engine, and a stand-in for the caller's I/O thread.
use std::sync::Arc;

use oscairn_sample_voice::playback::stream::{streams, IoState, StreamsIo, STREAMS};
use oscairn_sample_voice::playback::view::{GUARD_POST, GUARD_PRE};
use oscairn_sample_voice::playback::SampleView;
use oscairn_sample_voice::{Compiled, Engine, SoundData};

/// A number as a double, for `near!`.
pub trait Num {
    fn num(self) -> f64;
}
macro_rules! num {
    ($($t:ty),*) => {$(impl Num for $t { fn num(self) -> f64 { f64::from(self) } })*};
}
num!(f32, f64, i8, i16, i32, u8, u16, u32);
impl Num for i64 {
    fn num(self) -> f64 {
        self as f64
    }
}
impl Num for usize {
    fn num(self) -> f64 {
        self as f64
    }
}

#[track_caller]
pub fn near(got: f64, want: f64, tol: f64) {
    assert!((got - want).abs() <= tol, "got {got:.9}, want {want:.9} (+-{tol})");
}

/// `near!(a, b, tol)`: `a` within `tol` of `b`.
macro_rules! near {
    ($a:expr, $b:expr, $tol:expr) => {
        $crate::rig::near($crate::rig::Num::num($a), $crate::rig::Num::num($b), $crate::rig::Num::num($tol))
    };
}

pub fn constant(n: usize, v: i16) -> Vec<i16> {
    vec![v; n]
}

/// Full-scale level of a gain-1 voice at centre pan, per channel: the reference's staging (-9.43 dB).
pub fn unit() -> f64 {
    10f64.powf(-9.43 / 20.0) / 32768.0
}

/// The C++ tests' pi.
#[allow(clippy::approx_constant)] // the C++ literal, kept so the numbers match
pub const PI: f64 = 3.14159265358979;

pub fn sine(n: usize, hz: f64, rate: f64, amp: f64) -> Vec<i16> {
    (0..n).map(|i| (amp * (2.0 * PI * hz * i as f64 / rate).sin()).round() as i16).collect()
}

/// The failures a table of checks collected, all at once.
#[track_caller]
pub fn none(bad: &[String]) {
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

pub fn rms_of(out: &[f32], from: usize, to: usize) -> f64 {
    let sum: f64 = (from..to).map(|i| f64::from(out[2 * i]).powi(2)).sum();
    (sum / (to - from) as f64).sqrt()
}

/// What the stand-in I/O thread serves: one region's whole audio, its frames from 0, with the zero tail as the caller's.
struct Fill {
    pcm: Vec<i16>,
    frames: usize,
    head: usize,
    channels: usize,
    /// At most this many frames a call (0: as many as fit).
    late: usize,
}

pub struct Rig {
    pub frames: Vec<i16>,
    pub channels: u8,
    pub rate: f32,
    pub data: SoundData,
    pub sound: Arc<Compiled>,
    pub engine: Engine,
    io: StreamsIo,
    fill: Option<Arc<Fill>>,
    sent: Vec<usize>,
}

impl Rig {
    fn view(frames: &[i16], channels: u8, rate: f32) -> SampleView {
        let c = usize::from(channels);
        let mut d = vec![0; GUARD_PRE as usize * c];
        d.extend(frames);
        d.resize(d.len() + GUARD_POST as usize * c, 0);
        let n = (frames.len() / c) as u32;
        SampleView::new(Arc::new(d), n, n, channels, rate).unwrap()
    }

    fn compile(data: &SoundData, view: &SampleView) -> Arc<Compiled> {
        Arc::new(Compiled::new(data, vec![view.clone(); data.regions.len()]).unwrap_or_else(|e| panic!("compile: {e}")))
    }

    fn build(text: &str, frames: Vec<i16>, channels: u8, rate: f32, sr: f64, gain: bool) -> Self {
        let data = SoundData::from_text(text.as_bytes()).unwrap_or_else(|e| panic!("sound: {e}"));
        let (streams, io) = streams(None);
        let sound = Self::compile(&data, &Self::view(&frames, channels, rate));
        let mut rig = Self {
            frames,
            channels,
            rate,
            data,
            sound,
            engine: Engine::new(streams),
            io,
            fill: None,
            sent: vec![0; STREAMS],
        };
        rig.engine.prepare(sr);
        rig.engine.install(0, Some(rig.sound.clone()));
        if gain {
            rig.engine.set_gain(0, 1.0, 0.0);
        }
        rig
    }

    /// A sound over every key on a generated sample (interleaved frames at `rate`), root 60.
    pub fn new(element: &str, frames: Vec<i16>, channels: u8, rate: f32, looped: Option<&str>) -> Self {
        Self::with(element, frames, channels, rate, looped, 48000.0, "")
    }

    pub fn with(
        element: &str,
        frames: Vec<i16>,
        channels: u8,
        rate: f32,
        looped: Option<&str>,
        sr: f64,
        region: &str,
    ) -> Self {
        let looped = looped.map(|l| format!(" loop={l}")).unwrap_or_default();
        let text = format!(
            "oscairn-sampler-sound/0\nsample s\nelement {element}\nregion key=0-127 root=60 element=0 sample=0 {region}{looped}\n"
        );
        Self::build(&text, frames, channels, rate, sr, true)
    }

    /// A whole sound text over the one generated mono sample.
    pub fn text(text: &str, frames: Vec<i16>, rate: f32, sr: f64) -> Self {
        Self::build(text, frames, 1, rate, sr, false)
    }

    pub fn install(&mut self) {
        self.engine.install(0, Some(self.sound.clone()));
    }

    /// The region's frames from `head` on stream instead (the data past head made unusable, so a read of it shows);
    /// `late` frames are handed over at most each block (0: every frame at once), the stand-in I/O thread.
    pub fn stream(&mut self, head: usize, late: usize) {
        let c = usize::from(self.channels);
        let frames = self.frames.len() / c;
        let fill = Arc::new(Fill { pcm: self.frames.clone(), frames, head, channels: c, late });
        let mut d = vec![0; GUARD_PRE as usize * c];
        d.extend(&self.frames[..head * c]);
        d.resize(d.len() + GUARD_POST as usize * c, 12345);
        let view = SampleView::new(Arc::new(d), frames as u32, head as u32, self.channels, self.rate)
            .unwrap()
            .with_stream(fill.clone());
        self.fill = Some(fill);
        self.sound = Self::compile(&self.data, &view);
        self.install();
    }

    /// Hands every active stream its next frames.
    fn serve(&mut self) {
        let Some(fill) = self.fill.clone() else { return };
        for k in 0..STREAMS {
            match self.io.poll(k) {
                IoState::Free => continue,
                IoState::Started => self.sent[k] = 0,
                IoState::Active => {}
            }
            let total = fill.frames + GUARD_POST as usize - fill.head;
            let limit = if fill.late > 0 { fill.late } else { usize::MAX };
            let n = self.io.room(k).0.min(total - self.sent[k]).min(limit);
            let from = fill.head + self.sent[k];
            self.io.write(
                k,
                n,
                |f, ch| if from + f < fill.frames { fill.pcm[(from + f) * fill.channels + ch] } else { 0 },
            );
            self.sent[k] += n;
            if self.sent[k] == total {
                self.io.finish(k);
            }
        }
    }

    /// Renders n frames in blocks of 128.
    pub fn run(&mut self, n: usize) -> Vec<f32> {
        self.run_with(n, 128, &[])
    }

    /// Renders n frames in blocks of `block`, each split at the given frame offsets.
    pub fn run_with(&mut self, n: usize, block: usize, splits: &[usize]) -> Vec<f32> {
        let mut out = Vec::new();
        let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
        for _ in (0..n).step_by(block) {
            self.serve();
            l.fill(0.0);
            r.fill(0.0);
            let mut at = 0;
            for &s in splits {
                if s > at && s < block {
                    self.engine.render(&mut l[at..s], &mut r[at..s], at);
                    at = s;
                }
            }
            self.engine.render(&mut l[at..], &mut r[at..], at);
            out.extend(l.iter().zip(&r).flat_map(|(&a, &b)| [a, b]));
        }
        out
    }
}

/// Cents of a sine's period over [from, to) frames (zero crossings), against the rate's period.
pub fn sine_cents(o: &[f32], from: usize, to: usize, hz: f64, sr: f64) -> f64 {
    let crossings: Vec<usize> = (from + 1..to).filter(|&i| o[2 * (i - 1)] < 0.0 && o[2 * i] >= 0.0).collect();
    let (Some(&first), Some(&last)) = (crossings.first(), crossings.last()) else { return 0.0 };
    if crossings.len() < 2 {
        return 0.0;
    }
    1200.0 * ((sr * (crossings.len() - 1) as f64 / (last - first) as f64) / hz).log2()
}
