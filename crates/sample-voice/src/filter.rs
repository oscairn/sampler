// SPDX-License-Identifier: AGPL-3.0-or-later AND BSD-2-Clause
//
// The design, the sections, the one-pole and the sample-rate handling are derived from the sample-engine fork of sfizz
// (its ElementFilter, re-implemented here) and are also under its licence:
//   This code is part of the sfizz library and is licensed under a BSD 2-clause
//   license. You should have receive a LICENSE.md file along with the code.
//   If not, contact the sfizz maintainers at https://github.com/sfztools/sfizz

//! The reference's state-variable sections at any host rate: designed as at 44.1 kHz, each unit delay replaced by an
//! allpass that lasts as long at this rate.

use crate::laws::{damping_limit, DAMPING_KNOTS, DAMPING_KNOT_CENTS, REFERENCE_RATE};
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;
use oscairn_sample_playback::simd::Vf;

const RADIANS: f32 = (2.0 * core::f64::consts::PI / REFERENCE_RATE) as f32;

/// The reference-rate delay at the host's rate: the allpass alone (rates between 44.1 and 132.3 kHz that are no whole
/// multiple), or a unit delay (44.1 kHz).
// shortcut: other rates play the plain 44.1 kHz sections
#[derive(Clone, Copy, Debug)]
pub(crate) struct FilterRate {
    allpass: bool,
    pin: [f32; 3],
    per_ratio: f32,
}

impl FilterRate {
    pub fn new(rate: f64) -> Self {
        let r = rate / REFERENCE_RATE;
        let whole = r.round();
        let allpass = (1.0..3.0).contains(&r) && (r - whole).abs() > 1e-9;
        let theta = 2.0 * core::f64::consts::PI * 18000.0 / REFERENCE_RATE;
        let phi = theta / r;
        let alpha = (theta - 2.0 * phi) / 2.0;
        let pin = [(phi + alpha).sin(), (2.0 * phi + alpha).sin(), -alpha.sin()].map(|x| x as f32);
        Self { allpass, pin, per_ratio: (1.0 / r) as f32 }
    }
}

/// A section's coefficients, for one voice or a lane of them. A one-pole uses `k` and `kf` and the allpass's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Section<T> {
    pub inv: T,
    pub ci: T,
    pub ki: T,
    pub kf: T,
    pub k: T,
    pub kfg: T,
    pub c1: T,
    pub c2: T,
    pub c1m: T,
    pub c2m: T,
}

/// The low, band and high outputs of a section's step.
pub(crate) struct Taps {
    pub low: Vf,
    pub band: Vf,
    pub high: Vf,
}

/// A section's delays: low 1 and 2, band 1 and 2.
pub(crate) type State = [Vf; 4];

impl Section<Vf> {
    #[inline(always)]
    pub fn step(&self, x: Vf, s: &mut State) -> Taps {
        let [low1, low2, band1, band2] = *s;
        let high = self.inv * x - self.ci * band1 - self.ki * low1;
        let band = self.kf.mul_add(high, self.k * band1);
        let low = self.kfg.mul_add(band, self.kf.mul_add(band1, self.k * low1));
        *s = [
            self.c1m.mul_add(low, low2 - self.c1 * low1),
            self.c2m * low - self.c2 * low1,
            self.c1m.mul_add(band, band2 - self.c1 * band1),
            self.c2m * band - self.c2 * band1,
        ];
        Taps { low, band, high }
    }

    /// The one-pole low-pass: y = (f x + (1 - f) y') inv, y' the reference-rate delay of y.
    #[inline(always)]
    pub fn pole(&self, x: Vf, s: &mut State) -> Vf {
        let low = self.k.mul_add(s[0], self.kf * x);
        (s[0], s[1]) = (self.c1m.mul_add(low, s[1] - self.c1 * s[0]), self.c2m * low - self.c2 * s[0]);
        low
    }
}

/// The angle of a cutoff in cents from 440 Hz, and half the section's frequency coefficient: sin(pi hz / 44100).
#[inline(always)]
fn angle(cents: Vf) -> (Vf, Vf) {
    let hz = (cents * Vf::splat(1.0 / 1200.0)).exp2() * Vf::splat(440.0);
    let th = hz * Vf::splat(RADIANS);
    (th, (th * Vf::splat(0.5)).sin())
}

/// The allpass's coefficients c1 and c2 at a cutoff.
#[inline(always)]
fn delay(th: Vf, a0: Vf, rate: &FilterRate) -> (Vf, Vf) {
    if !rate.allpass {
        return (Vf::zero(), Vf::zero()); // a unit delay
    }
    let pin = rate.pin.map(Vf::splat);
    let half = th * Vf::splat(0.5);
    let ph = th * Vf::splat(rate.per_ratio);
    let (a1, b) = ((half + ph).sin(), (ph - half).sin());
    let inv = Vf::splat(1.0) / (a0 * pin[1] - a1 * pin[0]);
    ((b * pin[1] - a1 * pin[2]) * inv, (a0 * pin[2] - b * pin[0]) * inv)
}

/// The allpass's input gains: c1 (1 - c2) and 1 - c2^2, or 1 and 0 for the unit delay.
#[inline(always)]
fn delay_gains(c1: Vf, c2: Vf, rate: &FilterRate) -> (Vf, Vf) {
    let one = Vf::splat(1.0);
    if rate.allpass {
        (c1 * (one - c2), one - c2 * c2)
    } else {
        (one, Vf::zero())
    }
}

/// The damping limit ([`damping_limit`]): 2, falling by 0.0104 a cutoff index past index 816, the index linear in cents
/// between the measured knots.
#[inline(always)]
fn limit(cents: Vf) -> Vf {
    if !cents.any_above(DAMPING_KNOT_CENTS[0]) {
        return Vf::splat(2.0);
    }
    let one = Vf::splat(1.0);
    let mut steps = Vf::zero();
    for k in 0..DAMPING_KNOTS - 1 {
        let c0 = DAMPING_KNOT_CENTS[k];
        let per_cent = 1.0 / (DAMPING_KNOT_CENTS[k + 1] - c0);
        steps += ((cents - Vf::splat(c0)) * Vf::splat(per_cent)).max(Vf::zero()).min(one);
    }
    one.max(Vf::splat(2.0) - steps * Vf::splat(8.0 * 0.0104))
}

/// A section at a cutoff in cents from 440 Hz, its damping the resonance's within the limit there, or 1 (None).
#[inline(always)]
pub(crate) fn design(cents: Vf, damping: Option<Vf>, rate: &FilterRate) -> Section<Vf> {
    let one = Vf::splat(1.0);
    let (th, a0) = angle(cents);
    let f = a0 + a0; // 2 sin(pi hz / 44100)
    let d = damping.map_or(one, |d| d.min(limit(cents)));
    let (c1, c2) = delay(th, a0, rate);
    let g = c2;
    let k = one / (one - g);
    let cs = k.mul_add(f, (k * k * f).mul_add(g, (d * g).mul_add(k, d)));
    let inv = one / (k * k * f * f).mul_add(g, (d * g * k).mul_add(f, one));
    let (c1m, c2m) = delay_gains(c1, c2, rate);
    Section { inv, ci: cs * inv, ki: k * inv, kf: k * f, k, kfg: k * f * g, c1, c2, c1m, c2m }
}

/// The one-pole low-pass at a cutoff.
#[inline(always)]
pub(crate) fn design_pole(cents: Vf, rate: &FilterRate) -> Section<Vf> {
    let one = Vf::splat(1.0);
    let (th, a0) = angle(cents);
    let f = one.min(a0 + a0);
    let (c1, c2) = delay(th, a0, rate);
    let inv = one / (one - (one - f) * c2);
    let (c1m, c2m) = delay_gains(c1, c2, rate);
    let zero = Vf::zero();
    Section { inv: zero, ci: zero, ki: zero, kf: f * inv, k: (one - f) * inv, kfg: zero, c1, c2, c1m, c2m }
}

/// The fixed high-pass section of types 4 and 5 for one voice: the design at damping 1, at most `top_hz`.
pub(crate) fn design_high(hz: f32, top_hz: f64, rate: &FilterRate) -> Section<f32> {
    let hz = f64::from(hz).min(top_hz);
    let th = (hz * 2.0 * core::f64::consts::PI / REFERENCE_RATE) as f32;
    let a0 = (th * 0.5).sin();
    let f = a0 + a0;
    let d = damping_limit(hz).min(1.0);
    let (mut c1, mut c2, mut c1m, mut c2m) = (0.0, 0.0, 1.0, 0.0);
    if rate.allpass {
        let pin = rate.pin;
        let ph = th * rate.per_ratio;
        let (a1, b) = ((th * 0.5 + ph).sin(), (ph - th * 0.5).sin());
        let inv = 1.0 / (a0 * pin[1] - a1 * pin[0]);
        c1 = (b * pin[1] - a1 * pin[2]) * inv;
        c2 = (a0 * pin[2] - b * pin[0]) * inv;
        c1m = c1 * (1.0 - c2);
        c2m = 1.0 - c2 * c2;
    }
    let g = c2;
    let k = 1.0 / (1.0 - g);
    let cs = k * f + k * k * f * g + d * g * k + d;
    let inv = 1.0 / (1.0 + k * k * f * f * g + d * g * k * f);
    Section { inv, ci: cs * inv, ki: k * inv, kf: k * f, k, kfg: k * f * g, c1, c2, c1m, c2m }
}
