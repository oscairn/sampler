// SPDX-License-Identifier: AGPL-3.0-or-later
//! The per-sample loops, compiled once per plan, interpolator and routing: a pool's voices, four at a time, from their
//! tap windows through the envelope, the filter and the element EQ into the mix.

use crate::filter::{design, design_pole, FilterRate, Section, State};
use crate::plan::{Filter, Interpolation, FILTERS};
use crate::pool::{Lane, Pool, Rows};
use crate::{OUTPUTS, SUB};
use core::array::from_fn;
use oscairn_sample_playback::simd::{Vf, W};
use oscairn_sample_playback::{Hermite, Interpolator, Sinc, Streams, Window};

/// Accumulators, left and right: four voices a value, summed at the piece's end.
pub(crate) type Mix = [[Vf; SUB]; 2];

/// The host's output buffers, and which of them each of the engine's output buses plays into.
pub struct Buses<'a, 'b> {
    /// Distinct stereo pairs.
    pub buffers: &'a mut [[&'b mut [f32]; 2]],
    /// Each bus's buffer.
    pub of: [u8; OUTPUTS],
}

/// What a pool's voices are fed from.
#[derive(Default)]
pub(crate) struct Windows([Window; W]);

/// Everything a kernel needs but its pool.
pub(crate) struct Piece<'p, 'a, 'b> {
    pub streams: &'p mut Streams,
    pub windows: &'p mut Windows,
    /// Its frames, at most `SUB`, and its first in the buffers.
    pub frames: usize,
    pub at: usize,
    pub mix: &'p mut Mix,
    pub out: &'p mut Buses<'a, 'b>,
}

type Kernel = fn(&mut Pool, &mut Piece);

struct Eq {
    b: [Vf; 3],
    a: [Vf; 2],
}

impl Eq {
    /// Transposed direct form II.
    #[inline(always)]
    fn step(&self, x: Vf, s: &mut [Vf; 2]) -> Vf {
        let y = self.b[0].mul_add(x, s[0]);
        s[0] = self.b[1].mul_add(x, s[1]) - self.a[0] * y;
        s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// One frame of one channel through a plan's sections (`F`: the [`Filter`]). Types 8 and 16 as fitted
/// (docs/acceptance.md (t2)): type 8 is two identical band sections in series at the cutoff, type 16 two in parallel.
#[inline(always)]
fn chain<const F: u8>(q: &Section<Vf>, h: &Section<Vf>, x: Vf, a: &mut State, b: &mut State) -> Vf {
    let notch = |s: &Section<Vf>, x, state: &mut State| {
        let t = s.step(x, state);
        t.low + t.high
    };
    match Filter::ALL[F as usize] {
        Filter::Thru => x,
        Filter::LowPass2 | Filter::LowLow => h.step(q.step(x, a).low, b).low,
        Filter::LowHigh | Filter::Band => h.step(q.step(x, a).low, b).high,
        Filter::PoleHigh => h.step(q.pole(x, a), b).high,
        Filter::LowPole => h.pole(q.step(x, a).low, b),
        Filter::HighHigh => h.step(q.step(x, a).high, b).high,
        Filter::High => q.step(x, a).high,
        Filter::Band2 => h.step(q.step(x, a).band, b).band,
        Filter::DualBand => q.step(x, a).band + h.step(x, b).band,
        Filter::Band1 => q.step(x, a).band,
        Filter::Notch2 | Filter::DualNotch => notch(h, notch(q, x, a), b),
        Filter::Notch1 => notch(q, x, a),
        Filter::DualLow => q.step(x, a).low + h.step(x, b).low,
        Filter::DualHigh => q.step(x, a).high + h.step(x, b).high,
        Filter::LowBand => q.step(x, a).low + h.step(x, b).band,
        Filter::Peaking => {
            // Peaking resonant filter: passband unity + resonant bell peak from SVF bandpass tap.
            let t = q.step(x, a);
            x + t.band
        }
        Filter::Lpf2 => q.step(x, a).low,
        Filter::Lpf3 => {
            // 12 dB/oct ladder-style resonant LPF with subtle soft saturation (16-bit sample scale).
            let y = q.step(x, a).low;
            let abs_y = y.max(Vf::zero() - y);
            y / (Vf::splat(1.0) + Vf::splat(0.15 / 32768.0) * abs_y)
        }
    }
}

/// Whether the second section has its own coefficients (else it is the first again).
const fn own_second(f: Filter) -> bool {
    use Filter::*;
    !matches!(f, Thru | LowPass2 | HighHigh | High | Band2 | Band1 | Notch2 | Notch1 | Peaking | Lpf2 | Lpf3)
}

/// A lane's frames through its filter, its EQ (`E`) and its gains into the mix; a mono voice to both sides.
#[inline(always)]
fn shape<const C: usize, const F: u8, const E: bool>(
    r: &mut Rows,
    l: Lane,
    n: usize,
    frames: &[[Vf; SUB]; C],
    mix: &mut Mix,
) {
    let filter = Filter::ALL[F as usize];
    let filtered = !matches!(filter, Filter::Thru);
    let q = if filtered { r.sections[0].load(l) } else { zero_section() };
    let h = if own_second(filter) { r.sections[1].load(l) } else { q };
    let eq = if E {
        Eq { b: from_fn(|k| r.eq[k].load(l)), a: from_fn(|k| r.eq[3 + k].load(l)) }
    } else {
        Eq { b: [Vf::zero(); 3], a: [Vf::zero(); 2] }
    };
    for c in 0..C {
        let zero = [Vf::zero(); 4];
        let mut a = if filtered { from_fn(|k| r.state[0][c][k].load(l)) } else { zero };
        let mut b = if filtered { from_fn(|k| r.state[1][c][k].load(l)) } else { zero };
        let mut e = if E { from_fn(|k| r.eq_state[c][k].load(l)) } else { [Vf::zero(); 2] };
        let mut gain: [Vf; 2] = from_fn(|side| r.gain[side].load(l));
        let ramp: [Vf; 2] = from_fn(|side| r.gain_ramp[side].load(l));
        for s in 0..n.min(SUB) {
            let mut y = chain::<F>(&q, &h, frames[c][s], &mut a, &mut b);
            if E {
                y = eq.step(y, &mut e);
            }
            for side in 0..2 {
                if C == 1 || side == c {
                    gain[side] += ramp[side];
                    mix[side][s] = y.mul_add(gain[side], mix[side][s]);
                }
            }
        }
        for side in 0..2 {
            if C == 1 || side == c {
                r.gain[side].store(l, gain[side]);
            }
        }
        if filtered {
            for k in 0..4 {
                r.state[0][c][k].store(l, a[k]);
                r.state[1][c][k].store(l, b[k]);
            }
        }
        if E {
            r.eq_state[c][0].store(l, e[0]);
            r.eq_state[c][1].store(l, e[1]);
        }
    }
}

/// What voice `i` would play next, left and right, for the source frame `x` (its envelope in): through the filter and the
/// EQ as they stand, and the gains.
pub(crate) fn next_frame(p: &Pool, i: usize, x: [f32; 2]) -> [f32; 2] {
    macro_rules! each { ($($f:literal)*) => { [$(next::<$f>),*] }; }
    type Next = fn(&Rows, usize, usize, f32) -> f32;
    static NEXT: [Next; FILTERS] = each!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20);
    let next = NEXT[p.plan.filter as usize];
    from_fn(|side| next(&p.rows, i, side.min(usize::from(p.plan.channels) - 1), x[side]) * p.rows.gain[side][i])
}

fn next<const F: u8>(r: &Rows, i: usize, c: usize, x: f32) -> f32 {
    let l = Lane::with(i);
    let q = r.sections[0].load(l);
    let h = if own_second(Filter::ALL[F as usize]) { r.sections[1].load(l) } else { q };
    let [mut a, mut b] = from_fn(|section| from_fn(|k| r.state[section][c][k].load(l)));
    let y = chain::<F>(&q, &h, Vf::splat(x), &mut a, &mut b).to_array()[i - l.first()];
    r.eq[0][i] * y + r.eq_state[c][0][i]
}

#[inline(always)]
fn zero_section() -> Section<Vf> {
    let z = Vf::zero();
    Section { inv: z, ci: z, ki: z, kf: z, k: z, kfg: z, c1: z, c2: z, c1m: z, c2m: z }
}

/// One piece of a pool's voices. Routed (`R`), a lane mixes on its own and each of its voices is added into its bus's
/// buffer from there.
fn run<I: Interpolator, const C: usize, const F: u8, const R: bool>(p: &mut Pool, piece: &mut Piece) {
    let n = piece.frames;
    let mut frames = [[Vf::zero(); SUB]; C];
    for l in Lane::of(p.voices.len()) {
        let o = l.first();
        let end = (o + W).min(p.voices.len());
        let voices = &mut p.voices[o..end];
        let bases = from_fn(|j| match voices.get_mut(j) {
            Some(v) => p.heads.feed::<I, C>(o + j, &mut v.reader, piece.streams, n, &mut piece.windows.0[j]),
            None => p.heads.idle::<C>(o + j),
        });
        let r = &mut *p.rows;
        let mut g = r.g.load(l);
        let (m, a, lo, hi) = (r.m.load(l), r.a.load(l), r.lo.load(l), r.hi.load(l));
        let envelope = || {
            g = g.mul_add(m, a).max(lo).min(hi);
            g
        };
        // SAFETY: the bases were fed for these frames just now, and a lane lies in the pool
        unsafe { p.heads.fetch::<I, C>(o, n, &bases, envelope, &mut frames) };
        r.g.store(l, g);
        let mut own = [[Vf::zero(); SUB]; 2];
        let mix = if R { &mut own } else { &mut *piece.mix };
        // the element EQ only in lanes that use it
        if voices.iter().any(|v| v.eq) {
            shape::<C, F, true>(r, l, n, &frames, mix);
        } else {
            shape::<C, F, false>(r, l, n, &frames, mix);
        }
        if R {
            for side in 0..2 {
                let x: [[f32; W]; SUB] = own[side].map(Vf::to_array);
                for (j, v) in voices.iter().enumerate() {
                    let bus = usize::from(piece.out.of[usize::from(v.bus)]);
                    let out = &mut piece.out.buffers[bus][side][piece.at..][..n];
                    out.iter_mut().zip(&x).for_each(|(y, x)| *y += x[j]);
                }
            }
        }
    }
}

macro_rules! filters {
    ($i:ty, $c:literal, $r:literal) => {
        filters!($i, $c, $r; 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20)
    };
    ($i:ty, $c:literal, $r:literal; $($f:literal)*) => { [$(run::<$i, $c, $f, $r>),*] };
}

/// [routed][stereo][sinc][filter]
static KERNELS: [[[[Kernel; FILTERS]; 2]; 2]; 2] = [
    [[filters!(Hermite, 1, false), filters!(Sinc, 1, false)], [filters!(Hermite, 2, false), filters!(Sinc, 2, false)]],
    [[filters!(Hermite, 1, true), filters!(Sinc, 1, true)], [filters!(Hermite, 2, true), filters!(Sinc, 2, true)]],
];

/// Plays a piece of the pool's voices.
#[inline]
pub(crate) fn play(p: &mut Pool, interpolation: Interpolation, routed: bool, piece: &mut Piece) {
    let sinc = usize::from(interpolation == Interpolation::Sinc);
    KERNELS[usize::from(routed)][usize::from(p.plan.channels == 2)][sinc][p.plan.filter as usize](p, piece);
}

/// The coefficients of the lanes whose cutoff moved.
pub(crate) fn design_moved(p: &mut Pool, rate: &FilterRate) {
    let filter = p.plan.filter;
    if filter == Filter::Thru {
        return;
    }
    for (l, voices) in Lane::of(p.voices.len()).zip(p.voices.chunks_mut(W)) {
        let mut moved = false;
        for v in voices {
            moved |= core::mem::take(&mut v.filter_moves);
        }
        if moved {
            design_lane(filter, &mut p.rows, l, rate);
        }
    }
}

fn design_lane(filter: Filter, r: &mut Rows, l: Lane, rate: &FilterRate) {
    let cents = r.cutoff.load(l) + r.envelope_cents.load(l);
    let top = r.top.load(l);
    let offset = r.offset.load(l);
    let damping = Some(r.damping.load(l));
    let at = cents.min(top);
    let first = match filter {
        Filter::PoleHigh => design_pole(at, rate),
        Filter::LowPole => design((cents + offset).min(top), damping, rate),
        Filter::Band => design((cents + offset).min(top), None, rate),
        // LPF2: smooth 12 dB/oct analog LPF (gentler damping floor)
        Filter::Lpf2 => design(at, Some(r.damping.load(l).max(Vf::splat(0.55))), rate),
        // LPF3: ladder-style 12 dB/oct resonant LPF (tighter Q)
        Filter::Lpf3 => design(at, Some((r.damping.load(l) * Vf::splat(0.75)).max(Vf::splat(0.08))), rate),
        _ => design(at, damping, rate),
    };
    r.sections[0].store(l, &first);
    let second = match filter {
        Filter::LowLow => design(at, None, rate),
        Filter::LowPole => design_pole(at, rate),
        Filter::Band => design((cents - offset).min(top), None, rate),
        f if f.dual() => design((cents + offset).min(top), damping, rate),
        _ => return,
    };
    r.sections[1].store(l, &second);
}
