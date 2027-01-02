// SPDX-License-Identifier: AGPL-3.0-or-later
//! Per-element ZEN-Core voice extensions: VA / SuperSAW / Noise oscillators, paired-element
//! Structures `(0<->1)` and `(2<->3)` (`Sync`/`PCM-Sync`, `Ring`, `Xmod`, `Booster`),
//! 2nd Element LFO (`elfo2`), and per-element 16-step LFO (`estep`).
//!
//! Pre-allocated once in `Engine::new()` with zero audio-thread heap allocations.
//! Completely bypassed (`active_mask == 0`) for standard PCM sounds so Yamaha AWM2
//! and standard sampled sounds incur zero CPU or cache-line overhead.

use alloc::boxed::Box;
use core::f32::consts::TAU;

use crate::compiled::Compiled;
use crate::control::Context;
use crate::envelope::{AmpEnvelope, CentsEnvelope, Stage};
use crate::filter::{design, design_high, design_pole, FilterRate, Section};
use crate::kernels::Buses;
use crate::model::Model;
use crate::osc::{OscState, OscType};
use crate::params::{Element, Param, Part};
use crate::plan::Filter;
use crate::{lfo, MAX_VOICES, SUB};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;
use oscairn_sample_playback::simd::Vf;
use oscairn_sample_playback::SampleView;

/// Paired-element Structure routing for element pairs `(0<->1)` and `(2<->3)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PairStructure {
    #[default]
    Off = 0,
    /// Hard sync: modulator phase wrap (or PCM positive zero crossing) resets carrier phase.
    Sync = 1,
    /// Ring modulation: `car * (1 - mix) + (mod * car) * mix`.
    Ring = 2,
    /// Audio-rate cross-modulation (phase/frequency modulation of carrier by modulator).
    Xmod = 3,
    /// Serial overdrive: modulator output is driven and soft-clipped into carrier's TVF.
    Booster = 4,
}

impl PairStructure {
    #[inline]
    pub const fn of(raw: i32) -> Self {
        match raw {
            1 => Self::Sync,
            2 => Self::Ring,
            3 => Self::Xmod,
            4 => Self::Booster,
            _ => Self::Off,
        }
    }
}

/// Number of ZEN-Core partials per note slot (elements 0..4).
pub const ZEN_PARTIALS: usize = 4;

/// Evaluates an LFO waveform (0=Sine, 1=Tri, 2=SawUp, 3=SawDown, 4=Square, 5=Trapezoid, 6=S&H, 7=Random, 8=Step16).
pub fn eval_lfo_wave(kind: i32, phase: f64, seed: u32, steps: &[i8; 16], cycle: u8, slope: u8) -> f32 {
    let whole = phase.floor();
    let p = (phase - whole) as f32;
    let hash = |n: i64| -> f32 {
        let mut h = (n as u32).wrapping_mul(0x9e37_79b1) ^ seed;
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
        h ^= h >> 15;
        (h >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
    };
    let tri = || {
        if p < 0.25 {
            4.0 * p
        } else if p < 0.75 {
            2.0 - 4.0 * p
        } else {
            4.0 * p - 4.0
        }
    };
    match kind {
        0 => (p * TAU).sin(),
        1 => tri(),
        2 => 2.0 * p - 1.0,
        3 => 1.0 - 2.0 * p,
        4 => {
            if p < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        5 => (2.0 * tri()).clamp(-1.0, 1.0),
        6 => hash(whole as i64),
        7 => {
            let a = hash(whole as i64);
            let b = hash(whole as i64 + 1);
            a + (b - a) * p
        }
        _ => eval_step_lfo(phase, steps, cycle, slope),
    }
}

/// Evaluates a 16-step LFO at `phase` (cycles from note-on), returning a bipolar value in `[-1, 1]`.
pub fn eval_step_lfo(phase: f64, steps: &[i8; 16], cycle: u8, slope: u8) -> f32 {
    let p = (phase - phase.floor()) as f32;
    let n = usize::from(cycle).clamp(1, 16);
    let x = p * n as f32;
    let k = (x as usize).min(n - 1);
    let at = |idx: usize| -> f32 {
        let s = steps[idx];
        if s >= 63 {
            1.0
        } else {
            f32::from(s) / 64.0
        }
    };
    let (a, b) = (at(k), at((k + 1) % n));
    let ramp = match slope {
        1 => b > a,
        2 => b < a,
        3 => true,
        _ => false,
    };
    if ramp {
        a + (b - a) * (x - k as f32)
    } else {
        a
    }
}

/// Scalar SVF section step (identical math to `filter::Section<Vf>::step`).
#[inline(always)]
fn scalar_step(s: &Section<f32>, x: f32, st: &mut [f32; 4]) -> (f32, f32, f32) {
    let [low1, low2, band1, band2] = *st;
    let high = s.inv * x - s.ci * band1 - s.ki * low1;
    let band = s.kf * high + s.k * band1;
    let low = s.kfg * band + s.kf * band1 + s.k * low1;
    *st = [
        s.c1m * low + (low2 - s.c1 * low1),
        s.c2m * low - s.c2 * low1,
        s.c1m * band + (band2 - s.c1 * band1),
        s.c2m * band - s.c2 * band1,
    ];
    (low, band, high)
}

#[inline(always)]
fn scalar_pole(s: &Section<f32>, x: f32, st: &mut [f32; 4]) -> f32 {
    let low = s.k * st[0] + s.kf * x;
    st[0] = s.c1m * low + (st[1] - s.c1 * st[0]);
    st[1] = s.c2m * low - s.c2 * st[0];
    low
}

#[inline(always)]
fn extract_lane0(s: &Section<Vf>) -> Section<f32> {
    Section {
        inv: s.inv.to_array()[0],
        ci: s.ci.to_array()[0],
        ki: s.ki.to_array()[0],
        kf: s.kf.to_array()[0],
        k: s.k.to_array()[0],
        kfg: s.kfg.to_array()[0],
        c1: s.c1.to_array()[0],
        c2: s.c2.to_array()[0],
        c1m: s.c1m.to_array()[0],
        c2m: s.c2m.to_array()[0],
    }
}

#[inline(always)]
fn zero_scalar_section() -> Section<f32> {
    Section { inv: 0.0, ci: 0.0, ki: 0.0, kf: 0.0, k: 0.0, kfg: 0.0, c1: 0.0, c2: 0.0, c1m: 0.0, c2m: 0.0 }
}

/// Scalar filter chain supporting every [`Filter`] topology including `Peaking`, `Lpf2`, `Lpf3`.
#[inline(always)]
fn filter_sample(
    filter: Filter,
    q: &Section<f32>,
    h: &Section<f32>,
    x: f32,
    a: &mut [f32; 4],
    b: &mut [f32; 4],
) -> f32 {
    match filter {
        Filter::Thru => x,
        Filter::LowPass2 | Filter::LowLow => {
            let (l1, _, _) = scalar_step(q, x, a);
            scalar_step(h, l1, b).0
        }
        Filter::LowHigh | Filter::Band => {
            let (l1, _, _) = scalar_step(q, x, a);
            scalar_step(h, l1, b).2
        }
        Filter::PoleHigh => {
            let l1 = scalar_pole(q, x, a);
            scalar_step(h, l1, b).2
        }
        Filter::LowPole => {
            let (l1, _, _) = scalar_step(q, x, a);
            scalar_pole(h, l1, b)
        }
        Filter::HighHigh => {
            let (_, _, h1) = scalar_step(q, x, a);
            scalar_step(h, h1, b).2
        }
        Filter::High => scalar_step(q, x, a).2,
        Filter::Band2 => {
            let (_, b1, _) = scalar_step(q, x, a);
            scalar_step(h, b1, b).1
        }
        Filter::DualBand => scalar_step(q, x, a).1 + scalar_step(h, x, b).1,
        Filter::Band1 => scalar_step(q, x, a).1,
        Filter::Notch2 | Filter::DualNotch => {
            let (l1, _, h1) = scalar_step(q, x, a);
            let (l2, _, h2) = scalar_step(h, l1 + h1, b);
            l2 + h2
        }
        Filter::Notch1 => {
            let (l1, _, h1) = scalar_step(q, x, a);
            l1 + h1
        }
        Filter::DualLow => scalar_step(q, x, a).0 + scalar_step(h, x, b).0,
        Filter::DualHigh => scalar_step(q, x, a).2 + scalar_step(h, x, b).2,
        Filter::LowBand => scalar_step(q, x, a).0 + scalar_step(h, x, b).1,
        Filter::Peaking => {
            let (_, band, _) = scalar_step(q, x, a);
            x + band
        }
        Filter::Lpf2 => scalar_step(q, x, a).0,
        Filter::Lpf3 => {
            let y = scalar_step(q, x, a).0;
            y / (1.0 + 0.15 * y.abs())
        }
    }
}

/// Soft-clipping overdrive used by `PairStructure::Booster`.
#[inline(always)]
fn soft_clip(x: f32) -> f32 {
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

/// Reads one PCM sample from an in-memory [`SampleView`] with linear interpolation and loop handling.
#[inline]
fn read_pcm_linear(view: &SampleView, pos: f64, channel: usize) -> Option<f32> {
    let frames = view.frames() as usize;
    if frames == 0 {
        return None;
    }
    let idx = pos as usize;
    if idx >= frames {
        return None;
    }
    let frac = (pos - idx as f64) as f32;
    let next = if idx + 1 < frames {
        idx + 1
    } else if let Some(l) = view.looped() {
        (l.start as usize).min(frames - 1)
    } else {
        idx
    };
    let s0 = view.sample_f32(channel, idx)?;
    let s1 = view.sample_f32(channel, next).unwrap_or(s0);
    Some(s0 + (s1 - s0) * frac)
}

/// One active ZEN-Core partial voice (VA/SuperSAW/Noise or paired PCM/LFO2/StepLFO).
#[derive(Clone, Debug)]
pub(crate) struct ZenPartial {
    pub active: bool,
    pub releasing: bool,
    pub element: u8,
    pub region: u16,
    pub bus: u8,
    pub inverted: bool,
    pub osc_type: OscType,
    pub osc: OscState,
    pub base_freq_hz: f32,
    pub pcm_pos: f64,
    pub pcm_base_step: f64,
    pub pcm_step: f64,
    pub pcm_ended: bool,
    pub pcm_prev: f32,
    pub amp: AmpEnvelope,
    pub filter_env: CentsEnvelope,
    pub pitch_env: CentsEnvelope,
    pub level: f32,
    pub volume: f32,
    pub pan_raw: i32,
    pub pan: [f32; 2],
    pub gain: [f32; 2],
    pub filter: Filter,
    pub base_cutoff: f32,
    pub key_cents: f32,
    pub top_cents: f32,
    pub offset_cents: f32,
    pub resonance: i32,
    pub sec0: Section<f32>,
    pub sec1: Section<f32>,
    pub fstate0: [f32; 4],
    pub fstate1: [f32; 4],
    pub start_clock: i64,
    pub start_beat: f64,
    pub lfo_seed: u32,
    pub release_base: i32,
}

impl Default for ZenPartial {
    fn default() -> Self {
        Self {
            active: false,
            releasing: false,
            element: 0,
            region: 0,
            bus: 0,
            inverted: false,
            osc_type: OscType::Pcm,
            osc: OscState::default(),
            base_freq_hz: 440.0,
            pcm_pos: 0.0,
            pcm_base_step: 1.0,
            pcm_step: 1.0,
            pcm_ended: false,
            pcm_prev: 0.0,
            amp: AmpEnvelope::new([0, 64, 64], 50, [0, 127, 127, 127], 0, 48000.0, &Model::default()),
            filter_env: CentsEnvelope::new([0; 5], [0.0; 5], true, 0, 48000.0),
            pitch_env: CentsEnvelope::new([0; 5], [0.0; 5], false, 0, 48000.0),
            level: 0.0,
            volume: 1.0,
            pan_raw: 64,
            pan: [1.0; 2],
            gain: [0.0; 2],
            filter: Filter::Thru,
            base_cutoff: 1023.0,
            key_cents: 0.0,
            top_cents: 4860.0,
            offset_cents: 0.0,
            resonance: 0,
            sec0: zero_scalar_section(),
            sec1: zero_scalar_section(),
            fstate0: [0.0; 4],
            fstate1: [0.0; 4],
            start_clock: 0,
            start_beat: 0.0,
            lfo_seed: 1,
            release_base: 50,
        }
    }
}

impl ZenPartial {
    fn design_filter(&mut self, cutoff_idx: f32, env_cents: f32, resonance: i32, model: &Model, rate: &FilterRate) {
        if self.filter == Filter::Thru {
            return;
        }
        let cents = model.cutoff_cents(cutoff_idx) + self.key_cents + env_cents;
        let top = self.top_cents;
        let at = Vf::splat(cents.min(top));
        let damp = model.filter_damping(resonance);
        let first = match self.filter {
            Filter::PoleHigh => design_pole(at, rate),
            Filter::LowPole => design(Vf::splat((cents + self.offset_cents).min(top)), Some(Vf::splat(damp)), rate),
            Filter::Band => design(Vf::splat((cents + self.offset_cents).min(top)), None, rate),
            Filter::Lpf2 => design(at, Some(Vf::splat(damp.max(0.55))), rate),
            Filter::Lpf3 => design(at, Some(Vf::splat((damp * 0.75).max(0.08))), rate),
            _ => design(at, Some(Vf::splat(damp)), rate),
        };
        self.sec0 = extract_lane0(&first);
        let second = match self.filter {
            Filter::LowLow => Some(design(at, None, rate)),
            Filter::LowPole => Some(design_pole(at, rate)),
            Filter::Band => Some(design(Vf::splat((cents - self.offset_cents).min(top)), None, rate)),
            f if f.dual() => Some(design(Vf::splat((cents + self.offset_cents).min(top)), Some(Vf::splat(damp)), rate)),
            _ => None,
        };
        if let Some(s2) = second {
            self.sec1 = extract_lane0(&s2);
        } else if !self.filter.fixed_high() {
            self.sec1 = self.sec0;
        }
    }

    pub fn set_fixed_high(&mut self, hpf_hz: f32, top_hz: f64, rate: &FilterRate) {
        if self.filter.fixed_high() {
            self.sec1 = design_high(hpf_hz, top_hz, rate);
        }
    }
}

/// Per-note slot holding up to 4 ZEN-Core partials and their pair structures `(0<->1)` and `(2<->3)`.
#[derive(Clone, Default)]
pub(crate) struct ZenSlot {
    pub active: bool,
    pub sound: u8,
    pub channel: u8,
    pub pair_structure: [PairStructure; 2],
    pub pair_depth: [i32; 2],
    pub partials: [ZenPartial; ZEN_PARTIALS],
}

/// Pre-allocated pool of ZEN-Core note slots (zero heap allocations after `Engine::new()`).
pub(crate) struct ZenPool {
    pub slots: Box<[ZenSlot; MAX_VOICES]>,
    /// Bit `v` is set iff `slots[v].active` is true.
    pub active_mask: u64,
}

impl Default for ZenPool {
    fn default() -> Self {
        let slots: Box<[ZenSlot; MAX_VOICES]> = alloc::vec![ZenSlot::default(); MAX_VOICES]
            .into_boxed_slice()
            .try_into()
            .ok()
            .expect("MAX_VOICES matches slice length");
        Self { slots, active_mask: 0 }
    }
}

impl ZenPool {
    /// Bytes held on the heap by `ZenPool`.
    pub const BYTES: usize = MAX_VOICES * size_of::<ZenSlot>();

    #[inline(always)]
    pub fn silent(&self) -> bool {
        self.active_mask == 0
    }

    #[inline(always)]
    pub fn has_slot(&self, voice: usize) -> bool {
        voice < MAX_VOICES && (self.active_mask >> voice) & 1 != 0
    }

    pub fn active_voices(&self) -> u32 {
        let mut count = 0u32;
        let mut mask = self.active_mask;
        while mask != 0 {
            let v = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            for p in &self.slots[v].partials {
                if p.active {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn kill_slot(&mut self, voice: usize) {
        if voice >= MAX_VOICES || (self.active_mask >> voice) & 1 == 0 {
            return;
        }
        let s = &mut self.slots[voice];
        for p in &mut s.partials {
            p.active = false;
        }
        s.active = false;
        self.active_mask &= !(1u64 << voice);
    }

    pub fn kill_sound(&mut self, sound: usize) {
        let mut mask = self.active_mask;
        while mask != 0 {
            let v = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if usize::from(self.slots[v].sound) == sound {
                self.kill_slot(v);
            }
        }
    }

    pub fn reset(&mut self) {
        let mut mask = self.active_mask;
        while mask != 0 {
            let v = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            self.kill_slot(v);
        }
    }

    pub fn release_slot(&mut self, voice: usize, cx: &Context) {
        if voice >= MAX_VOICES || (self.active_mask >> voice) & 1 == 0 {
            return;
        }
        let model = &cx.slots[voice].model;
        let s = &mut self.slots[voice];
        for p in &mut s.partials {
            if !p.active || p.releasing {
                continue;
            }
            p.amp.advance(cx.clock - 1, cx.rate, model);
            if !matches!(p.amp.stage, Stage::Done | Stage::Fade) {
                p.amp.again = p.amp.stage == Stage::Release;
                p.amp.release_time = p.release_base;
                p.amp.enter(Stage::Release, cx.rate, model);
            }
            p.filter_env.release(cx.clock - 1, cx.rate);
            p.pitch_env.release(cx.clock - 1, cx.rate);
            p.releasing = true;
        }
    }

    pub fn set_volume(&mut self, voice: usize, volume: f32) {
        if voice >= MAX_VOICES || (self.active_mask >> voice) & 1 == 0 {
            return;
        }
        for p in &mut self.slots[voice].partials {
            if p.active {
                p.volume = volume;
            }
        }
    }

    pub fn choke_slot(&mut self, voice: usize, frames: u32, cx: &Context) {
        if voice >= MAX_VOICES || (self.active_mask >> voice) & 1 == 0 {
            return;
        }
        let model = &cx.slots[voice].model;
        for p in &mut self.slots[voice].partials {
            if !p.active {
                continue;
            }
            p.amp.advance(cx.clock - 1, cx.rate, model);
            if p.amp.stage != Stage::Done {
                p.amp.fade(frames, 0.0);
                p.releasing = true;
            }
        }
    }

    pub fn choke_release_slot(&mut self, voice: usize, cx: &Context) -> u32 {
        if voice >= MAX_VOICES || (self.active_mask >> voice) & 1 == 0 {
            return 0;
        }
        let model = &cx.slots[voice].model;
        let mut frames = 0u32;
        for p in &mut self.slots[voice].partials {
            if !p.active {
                continue;
            }
            p.amp.advance(cx.clock - 1, cx.rate, model);
            if matches!(p.amp.stage, Stage::Done | Stage::Fade) {
                continue;
            }
            let per_60db = f64::from(model.single_retrigger_seconds_per_60db);
            p.amp.again = true;
            p.amp.fixed_release = Some(per_60db);
            p.amp.enter(Stage::Release, cx.rate, model);
            p.releasing = true;
            let end = f64::from(model.amp_floor_db);
            frames = frames.max(((p.amp.db - end) * per_60db / 60.0 * cx.rate).max(0.0) as u32 + 1);
        }
        frames
    }

    pub fn reroute_sound(&mut self, sound: usize, cx: &Context) {
        let mut mask = self.active_mask;
        while mask != 0 {
            let v = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let s = &mut self.slots[v];
            if usize::from(s.sound) == sound {
                for p in &mut s.partials {
                    if p.active {
                        p.bus = cx.bus_of_element(sound, usize::from(p.element));
                    }
                }
            }
        }
    }

    /// Renders one `n`-frame piece (at most [`SUB`]) of all active ZEN-Core slots into `out`.
    /// Uses fixed `[f32; SUB]` stack buffers — zero heap allocations.
    /// Returns a bitmask of voice slots whose last ZEN partial finished in this piece.
    #[inline(never)]
    pub fn render_piece(&mut self, cx: &Context, out: &mut Buses, at: usize, n: usize) -> u64 {
        let mut finished_mask = 0u64;
        let mut mask = self.active_mask;
        while mask != 0 {
            let voice = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let s = &mut self.slots[voice];
            let Some(sound) = cx.sounds[usize::from(s.sound)].compiled.as_deref() else {
                self.kill_slot(voice);
                continue;
            };
            let moves = &cx.sounds[usize::from(s.sound)].moves;
            let channel = &cx.channels[usize::from(s.channel)];
            let model = &cx.slots[voice].model;
            let rate = cx.rate as f32;
            let bend_cents = channel.bend.abs() * sound.bend[usize::from(channel.bend >= 0.0)] * 100.0;
            let sound_gain = [moves.gain * moves.pan[0], moves.gain * moves.pan[1]];

            // Process element pairs (0<->1) and (2<->3).
            for pair in 0..2 {
                let m_idx = pair * 2;
                let c_idx = pair * 2 + 1;
                let structure = s.pair_structure[pair];
                let depth = s.pair_depth[pair];
                let m_active = s.partials[m_idx].active;
                let c_active = s.partials[c_idx].active;
                if !m_active && !c_active {
                    continue;
                }

                // Fixed stack buffers (zero heap allocation!)
                let mut mod_buf = [0.0f32; SUB];
                let mut sync_buf = [false; SUB];
                let mut car_buf = [0.0f32; SUB];

                // 1. Render modulator partial `m_idx` if active.
                if m_active {
                    let p = &mut s.partials[m_idx];
                    let el = &sound.elements[usize::from(p.element)];
                    let ctrl = step_control(p, el, sound, moves, cx, model, bend_cents);
                    render_source(
                        p,
                        el,
                        sound,
                        rate,
                        n,
                        ctrl.freq_hz,
                        None,
                        None,
                        0.0,
                        &mut mod_buf,
                        Some(&mut sync_buf),
                    );

                    // Modulator sounds directly unless routed exclusively into carrier (Ring / Xmod / Booster)
                    // when carrier is also active.
                    let direct_out = matches!(structure, PairStructure::Off | PairStructure::Sync) || !c_active;
                    if direct_out {
                        let bus = usize::from(out.of[usize::from(p.bus)]);
                        let mut amp_g = p.amp.chain();
                        let sign = if p.inverted { -1.0 } else { 1.0 };
                        let norm_level = p.level * 32768.0;
                        let target_g = [
                            norm_level * p.volume * ctrl.lfo_gain * sign * p.pan[0] * sound_gain[0],
                            norm_level * p.volume * ctrl.lfo_gain * sign * p.pan[1] * sound_gain[1],
                        ];
                        let ramp =
                            [(target_g[0] - p.gain[0]) / n.max(1) as f32, (target_g[1] - p.gain[1]) / n.max(1) as f32];
                        let mut g = p.gain;
                        for k in 0..n {
                            amp_g.g = (amp_g.g * amp_g.m + amp_g.a).clamp(amp_g.lo, amp_g.hi);
                            let x = mod_buf[k] * amp_g.g;
                            let y = filter_sample(p.filter, &p.sec0, &p.sec1, x, &mut p.fstate0, &mut p.fstate1);
                            g[0] += ramp[0];
                            g[1] += ramp[1];
                            out.buffers[bus][0][at + k] += y * g[0];
                            out.buffers[bus][1][at + k] += y * g[1];
                        }
                        p.gain = g;
                    } else {
                        // Scale modulator buffer by its own amp envelope so Ring/Xmod/Booster responds dynamically.
                        let mut amp_g = p.amp.chain();
                        let level_scale = (p.level * 32768.0).clamp(0.0, 2.0);
                        for k in 0..n {
                            amp_g.g = (amp_g.g * amp_g.m + amp_g.a).clamp(amp_g.lo, amp_g.hi);
                            mod_buf[k] *= amp_g.g * level_scale;
                        }
                    }
                }

                // 2. Render carrier partial `c_idx` if active, applying paired Structure from `m_idx`.
                if c_active {
                    let p = &mut s.partials[c_idx];
                    let el = &sound.elements[usize::from(p.element)];
                    let ctrl = step_control(p, el, sound, moves, cx, model, bend_cents);

                    let sync_in = (m_active && structure == PairStructure::Sync).then_some(&sync_buf);
                    let xmod_in = (m_active && structure == PairStructure::Xmod).then_some(&mod_buf);
                    let xmod_depth = (depth.clamp(0, 127) as f32 / 127.0) * 3.0;

                    render_source(
                        p,
                        el,
                        sound,
                        rate,
                        n,
                        ctrl.freq_hz,
                        sync_in,
                        xmod_in,
                        xmod_depth,
                        &mut car_buf,
                        None,
                    );

                    if m_active {
                        match structure {
                            PairStructure::Ring => {
                                let mix = depth.clamp(0, 127) as f32 / 127.0;
                                for k in 0..n {
                                    let ring = mod_buf[k] * car_buf[k];
                                    car_buf[k] = car_buf[k] * (1.0 - mix) + ring * mix;
                                }
                            }
                            PairStructure::Booster => {
                                // Serial overdrive: +0..+24 dB drive into soft-clipping saturator -> carrier TVF.
                                let db = (depth.clamp(0, 127) as f32 / 127.0) * 24.0;
                                let drive = 10.0f32.powf(db / 20.0);
                                for k in 0..n {
                                    car_buf[k] = soft_clip((car_buf[k] + mod_buf[k]) * drive);
                                }
                            }
                            PairStructure::Off | PairStructure::Sync | PairStructure::Xmod => {}
                        }
                    }

                    let bus = usize::from(out.of[usize::from(p.bus)]);
                    let mut amp_g = p.amp.chain();
                    let sign = if p.inverted { -1.0 } else { 1.0 };
                    let norm_level = p.level * 32768.0;
                    let target_g = [
                        norm_level * p.volume * ctrl.lfo_gain * sign * p.pan[0] * sound_gain[0],
                        norm_level * p.volume * ctrl.lfo_gain * sign * p.pan[1] * sound_gain[1],
                    ];
                    let ramp =
                        [(target_g[0] - p.gain[0]) / n.max(1) as f32, (target_g[1] - p.gain[1]) / n.max(1) as f32];
                    let mut g = p.gain;
                    for k in 0..n {
                        amp_g.g = (amp_g.g * amp_g.m + amp_g.a).clamp(amp_g.lo, amp_g.hi);
                        let x = car_buf[k] * amp_g.g;
                        let y = filter_sample(p.filter, &p.sec0, &p.sec1, x, &mut p.fstate0, &mut p.fstate1);
                        g[0] += ramp[0];
                        g[1] += ramp[1];
                        out.buffers[bus][0][at + k] += y * g[0];
                        out.buffers[bus][1][at + k] += y * g[1];
                    }
                    p.gain = g;
                }
            }

            // Reap finished partials.
            let mut any_left = false;
            for p in &mut s.partials {
                if !p.active {
                    continue;
                }
                if p.amp.stage == Stage::Done || (p.osc_type.is_pcm() && p.pcm_ended) {
                    p.active = false;
                } else {
                    any_left = true;
                }
            }
            if !any_left {
                s.active = false;
                self.active_mask &= !(1u64 << voice);
                finished_mask |= 1u64 << voice;
            }
        }
        finished_mask
    }
}

struct ControlOut {
    freq_hz: f32,
    lfo_gain: f32,
}

/// Evaluates envelopes, Element LFO 2, and Per-Element 16-Step LFO for one `ZenPartial`.
fn step_control(
    p: &mut ZenPartial,
    el: &Element,
    _sound: &Compiled,
    moves: &crate::control::Moves,
    cx: &Context,
    model: &Model,
    bend_cents: f32,
) -> ControlOut {
    p.amp.advance(cx.clock - 1, cx.rate, model);
    p.filter_env.advance(cx.clock, cx.rate);
    p.pitch_env.advance(cx.clock, cx.rate);

    let t = ((cx.clock - p.start_clock) as f64 / cx.rate).max(0.0);
    let beats = (cx.beat - p.start_beat).max(0.0);

    let elem = usize::from(p.element);
    let (elem_pitch, elem_cut, elem_res, elem_pan, elem_muted) = if elem < crate::ELEMENT_LEVELS {
        (
            (i32::from(moves.element_coarse[elem]) * 100 + i32::from(moves.element_fine_cents[elem])) as f32,
            f32::from(moves.element_cutoff[elem]),
            i32::from(moves.element_resonance[elem]),
            f32::from(moves.element_pan[elem]),
            (moves.element_muted >> elem) & 1 != 0,
        )
    } else {
        (0.0, 0.0, 0, 0.0, false)
    };

    let mut pitch_cents = p.pitch_env.cents as f32 + bend_cents + elem_pitch;
    let mut cutoff_mod = elem_cut;
    let mut amp_mod = 0.0f32;
    let mut pan_mod = elem_pan;

    // 2nd Element LFO (`elfo2_*`)
    let l2_p = el.get(Param::Elfo2PitchDepth);
    let l2_f = el.get(Param::Elfo2FilterDepth);
    let l2_a = el.get(Param::Elfo2AmpDepth);
    let l2_pan = el.get(Param::Elfo2PanDepth);
    if (l2_p | l2_f | l2_a | l2_pan) != 0 {
        let delay = lfo::seconds(el.get(Param::Elfo2Delay)) as f64;
        let fade = lfo::seconds(el.get(Param::Elfo2Fade)) as f64;
        let env = if t < delay {
            0.0
        } else if fade > 0.0 && t < delay + fade {
            ((t - delay) / fade) as f32
        } else {
            1.0
        };
        let speed = el.get(Param::Elfo2Speed);
        let phase = if el[Param::Elfo2TempoSync] != 0 {
            beats / f64::from(lfo::note_beats(speed))
        } else {
            t * f64::from(model.lfo_hz(speed))
        };
        let steps = el.run::<16>(Param::EstepStep1).map(|v| v as i8);
        let w = env
            * eval_lfo_wave(
                el.get(Param::Elfo2Wave),
                phase,
                p.lfo_seed,
                &steps,
                el[Param::EstepCycle] as u8,
                el[Param::EstepSlope] as u8,
            );
        pitch_cents += l2_p as f32 * 10.0 * w; // up to +-640 cents
        cutoff_mod += l2_f as f32 * 8.0 * w; // up to +-512 cutoff index steps
        amp_mod += l2_a as f32 * (0.8 / 64.0) * w;
        pan_mod += l2_pan as f32 * w;
    }

    // Per-Element 16-Step LFO (`estep_*`)
    if el[Param::EstepMode] != 0 {
        let sp = el.get(Param::EstepPitchDepth);
        let sf = el.get(Param::EstepFilterDepth);
        let sa = el.get(Param::EstepAmpDepth);
        if (sp | sf | sa) != 0 {
            let speed = el.get(Param::EstepSpeed);
            let phase = if el[Param::EstepTempoSync] != 0 {
                beats / f64::from(lfo::note_beats(speed))
            } else {
                t * f64::from(model.lfo_hz(speed))
            };
            let steps = el.run::<16>(Param::EstepStep1).map(|v| v as i8);
            let w = eval_step_lfo(phase, &steps, el[Param::EstepCycle] as u8, el[Param::EstepSlope] as u8);
            pitch_cents += sp as f32 * 10.0 * w;
            cutoff_mod += sf as f32 * 8.0 * w;
            amp_mod += sa as f32 * (0.8 / 64.0) * w;
        }
    }

    if pan_mod != 0.0 || moves.any_element_edit {
        p.pan = model.pan_gains((p.pan_raw as f32 + pan_mod).round().clamp(1.0, 127.0) as i32);
    }

    let cutoff_idx = (p.base_cutoff + cutoff_mod).clamp(0.0, 1023.0);
    let res = (p.resonance + elem_res).clamp(0, 127);
    p.design_filter(cutoff_idx, p.filter_env.cents as f32, res, model, &cx.filter_rate);

    let pitch_ratio = (f64::from(pitch_cents) / 1200.0).exp2();
    p.pcm_step = p.pcm_base_step * pitch_ratio;
    let freq_hz = (f64::from(p.base_freq_hz) * pitch_ratio) as f32;
    let lfo_gain = if elem_muted { 0.0 } else { (1.0 + amp_mod).clamp(0.0, 2.0) };
    ControlOut { freq_hz, lfo_gain }
}

/// Renders either VA/SuperSAW/Noise or PCM source into `out` in normalized `[-1, 1]` scale.
#[allow(clippy::too_many_arguments)]
fn render_source(
    p: &mut ZenPartial,
    el: &Element,
    sound: &Compiled,
    rate: f32,
    n: usize,
    freq_hz: f32,
    sync_in: Option<&[bool; SUB]>,
    xmod_in: Option<&[f32; SUB]>,
    xmod_depth: f32,
    out: &mut [f32; SUB],
    mut sync_out: Option<&mut [bool; SUB]>,
) {
    if !p.osc_type.is_pcm() {
        p.osc.render_chunk(
            p.osc_type,
            freq_hz,
            rate,
            el.get(Param::OscPw),
            el.get(Param::OscDetune),
            el.get(Param::OscMix),
            n,
            sync_in,
            xmod_in,
            xmod_depth,
            out,
            sync_out,
        );
    } else {
        if let Some(so) = sync_out.as_deref_mut() {
            so[..n].fill(false);
        }
        let Some((view, _)) = sound.audio.get(usize::from(p.region)) else {
            out[..n].fill(0.0);
            p.pcm_ended = true;
            return;
        };
        let looped = view.looped();
        let frames = view.frames();
        for s in 0..n {
            if sync_in.is_some_and(|si| si[s]) {
                p.pcm_pos = 0.0;
            }
            if let Some(val) = read_pcm_linear(view, p.pcm_pos, 0) {
                // Positive-going zero crossing triggers PCM-Sync.
                if let Some(so) = sync_out.as_deref_mut() {
                    if p.pcm_prev <= 0.0 && val > 0.0 {
                        so[s] = true;
                    }
                }
                p.pcm_prev = val;
                out[s] = val;
                let mod_val = xmod_in.map_or(0.0, |xm| xm[s] * xmod_depth);
                p.pcm_pos += (p.pcm_step * (1.0 + f64::from(mod_val))).max(0.0);
                if let Some(l) = looped {
                    if p.pcm_pos >= f64::from(l.end) {
                        let span = f64::from(l.end - l.start).max(1.0);
                        p.pcm_pos = f64::from(l.start) + (p.pcm_pos - f64::from(l.end)) % span;
                    }
                } else if p.pcm_pos >= frames as f64 {
                    p.pcm_ended = true;
                }
            } else {
                out[s] = 0.0;
                p.pcm_ended = true;
            }
        }
    }
}

/// Checks whether an element in `Compiled` uses any ZEN-Core extension (VA/SuperSAW/Noise, Pair Structure, LFO2, StepLFO).
pub fn element_uses_zen(e_idx: usize, el: &Element, part: &crate::params::PartValues) -> bool {
    if el[Param::OscType] != 0 {
        return true;
    }
    if e_idx < 2 && part[Part::Pair01Structure] != 0 {
        return true;
    }
    if (2..4).contains(&e_idx) && part[Part::Pair23Structure] != 0 {
        return true;
    }
    if (el.get(Param::Elfo2PitchDepth)
        | el.get(Param::Elfo2FilterDepth)
        | el.get(Param::Elfo2AmpDepth)
        | el.get(Param::Elfo2PanDepth))
        != 0
    {
        return true;
    }
    el[Param::EstepMode] != 0
}
