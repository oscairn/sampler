// SPDX-License-Identifier: AGPL-3.0-or-later
//! The element EQ, measured on white noise through filter type 0 wide open (docs/acceptance.md (k)).

use crate::laws::gain_of;
#[cfg(not(feature = "std"))]
use oscairn_sample_playback::math::Real as _;

/// A second-order section, a0 = 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b: [f64; 3],
    pub a: [f64; 2],
}

/// The element EQ's raw parameters.
#[derive(Clone, Copy, Debug, Default)]
pub struct Eq {
    pub kind: i32,
    pub q: i32,
    pub freq: [i32; 2],
    pub gain: [i32; 2],
}

/// Straight in the logarithm between points (x, y).
fn log_between(a: (f64, f64), b: (f64, f64), x: f64) -> f64 {
    let t = (x - a.0) / (b.0 - a.0);
    (a.1.ln() + t * (b.1.ln() - a.1.ln())).exp()
}

/// The frequency table every band reads (Hz at a raw value, its low 8 bits). Fitted per take, every one within 0.05 dB
/// rms of its model: the peak's frequency and both shelves' read one table (the peak and the high shelf agree within
/// 0.02 % at every raw value both were measured at); 300 plays as 44, 511 as 255.
pub fn hz(raw: i32) -> f64 {
    #[rustfmt::skip]
    const AT: [(f64, f64); 52] = [
        (0., 14.1), (30., 31.3), (44., 47.6), (46., 49.9), (54., 62.2), (62., 79.4), (70., 96.4), (78., 117.7),
        (83., 139.2), (86., 151.9), (91., 173.3), (94., 186.1), (99., 207.4), (100., 211.8), (102., 221.9),
        (107., 264.7), (110., 290.2), (115., 332.9), (118., 358.4), (123., 401.3), (126., 426.7), (131., 502.0),
        (134., 553.1), (139., 638.7), (142., 689.7), (147., 775.4), (150., 826.3), (155., 949.7), (157., 1018.6),
        (158., 1051.8), (163., 1223.7), (166., 1325.6), (171., 1498.1), (174., 1599.7), (179., 1793.5), (182., 1998.1),
        (187., 2345.5), (195., 2901.1), (200., 3245.0), (203., 3461.1), (211., 4527.3), (219., 5695.1), (220., 5849.9),
        (227., 6906.2), (231., 7765.5), (235., 9078.8), (239., 10521.0), (241., 11258.0), (243., 12106.0),
        (247., 13940.0), (251., 16268.0), (255., 19794.6),
    ];
    let x = f64::from(raw & 255);
    let i = AT.partition_point(|p| p.0 < x).max(1);
    log_between(AT[i - 1], AT[i], x)
}

/// The peak's Q at a raw Q: raw 0, 8, 20, 31 at 212 Hz, 1 kHz and 5.8 kHz: 0.701, 1.400, 3.945, 10.22 (the law 0.7, 1.4,
/// 3.96, 10.27).
pub fn peak_q(raw: i32) -> f64 {
    0.7 * (f64::from(raw) / 8.0).exp2()
}

/// The peak (measured: every take of 36 within 0.05 dB rms): the poles of a state-variable section at
/// f = 2 sin(pi F / rate), damping d = 1 / Q, so a1 = f^2 + f d - 2, a2 = 1 - f d; the zeros make the response 1 at DC and
/// at the Nyquist frequency with the gain G at the centre. A boost has b = (1 + f d (G - 1) / 2, a1, 1 - f d (G + 1) / 2)
/// over a = (1, a1, 1 - f d); a cut is the boost of 1 / G inverted (the same in dB).
fn peak(eq: &Eq, gain: f64, coef: impl Fn(f64) -> f64) -> ([f64; 3], [f64; 3]) {
    // Near the top of the range the reference replaces the frequency by a lower one that depends on Q (measured at Q raw
    // 0, 4, 8, 12, 16, 20, 25, 31, frequency raw 187-255 every 4: past a threshold the peak sits at that Q's own
    // frequency, every raw value alike); between the measured Q values both log-linear in Q (inferred). Q, the
    // threshold (the brackets' geometric middle), the frequency:
    const TOP: [(f64, f64, f64); 8] = [
        (0., 3955., 3735.6),
        (4., 7318., 6516.1),
        (8., 9773., 8665.2),
        (12., 11281., 10342.0),
        (16., 12990., 11649.7),
        (20., 15061., 12663.3),
        (25., 17948., 13615.0),
        (31., 17941., 14380.5),
    ];
    let q = f64::from(eq.q.clamp(0, 31));
    let k = TOP.partition_point(|p| p.0 < q).max(1);
    let (lo, hi) = (TOP[k - 1], TOP[k]);
    let mut at = hz(eq.freq[0]);
    if at > log_between((lo.0, lo.1), (hi.0, hi.1), q) {
        at = log_between((lo.0, lo.2), (hi.0, hi.2), q);
    }
    let mut f = coef(at);
    let d = 1.0 / peak_q(eq.q);
    // stability at any rate (the section needs f^2 + 2 f d < 4); the measured settings reach 3.96
    if f * f + 2.0 * f * d > 3.98 {
        f = (d * d + 3.98).sqrt() - d;
    }
    let a1 = f * f + f * d - 2.0;
    let g = if gain >= 1.0 { gain } else { 1.0 / gain };
    let zeros = [1.0 + f * d * (g - 1.0) / 2.0, a1, 1.0 - f * d * (g + 1.0) / 2.0];
    let poles = [1.0, a1, 1.0 - f * d];
    if gain >= 1.0 {
        (zeros, poles)
    } else {
        (poles, zeros)
    }
}

/// First-order shelves through the bilinear transform at K = 1.006 x 2 sin(pi F / rate) (measured: the shelves' corners
/// read the peak's table through that factor at every raw value, 0.6 %); the boost's pole and the cut's zero sit at the
/// corner.
fn shelves(eq: &Eq, gain: [f64; 2], coef: impl Fn(f64) -> f64) -> ([f64; 3], [f64; 3]) {
    let low = |k: f64, g: f64| {
        if g >= 1.0 {
            [1.0 + k * g, k * g - 1.0, 1.0 + k, k - 1.0]
        } else {
            [1.0 + k, k - 1.0, 1.0 + k / g, k / g - 1.0]
        }
    };
    let high = |k: f64, g: f64| {
        if g >= 1.0 {
            [g + k, k - g, 1.0 + k, k - 1.0]
        } else {
            [1.0 + k, k - 1.0, 1.0 / g + k, k - 1.0 / g]
        }
    };
    let lo = low(1.006 * coef(hz(eq.freq[0])), gain[0]);
    // the high shelf's frequency stays within raw 131-241
    let hi = high(1.006 * coef(hz(eq.freq[1].clamp(131, 241))), gain[1]);
    let product = |a: [f64; 2], b: [f64; 2]| [a[0] * b[0], a[0] * b[1] + a[1] * b[0], a[1] * b[1]];
    (product([lo[0], lo[1]], [hi[0], hi[1]]), product([lo[2], lo[3]], [hi[2], hi[3]]))
}

impl Eq {
    /// The EQ for one voice as one section at the host's rate. Type 0 (2-band): a first-order low shelf (frequency 1,
    /// gain 1) times a first-order high shelf (frequency 2, gain 2); type 1 (P.EQ): a peak at frequency 1, gain 1, Q.
    /// Gains (raw - 64) x 0.375 dB. None when it leaves the sound unchanged (types 2-4, the boosts, are flat gains the
    /// voice's level carries; 5 thru; 0 dB).
    pub fn section(&self, rate: f64) -> Option<Biquad> {
        if rate <= 0.0 {
            return None;
        }
        // a band's coefficient: 2 sin(pi F / rate) (at the host's rate the same Hz; kept below 2)
        let coef = |hz: f64| 2.0 * (core::f64::consts::PI * hz.min(0.49 * rate) / rate).sin();
        let gain = self.gain.map(|g| gain_of(f64::from(g - 64) * 0.375));
        let (b, a) = match self.kind {
            0 if self.gain != [64, 64] => shelves(self, gain, coef),
            1 if self.gain[0] != 64 => peak(self, gain[0], coef),
            _ => return None,
        };
        Some(Biquad { b: b.map(|x| x / a[0]), a: [a[1] / a[0], a[2] / a[0]] })
    }
}
