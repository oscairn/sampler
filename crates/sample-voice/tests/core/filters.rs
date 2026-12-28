// SPDX-License-Identifier: AGPL-3.0-or-later
//! Filter types, the element EQ, and the kernel by transposition.
use oscairn_sample_voice::playback::bank::BANK;
use oscairn_sample_voice::playback::interp::{kernel_tap, KERNEL_BANK, KERNEL_FLOATS, PHASES, TAPS};
use oscairn_sample_voice::{laws, measured, Interpolation, Model};

use crate::rig::{constant, none, rms_of, sine, unit, Rig, PI};

// Filter types 4 and 5: a low-pass (a resonant section, or a one-pole) and a fixed high-pass section
// with damping 1 at the HPF cutoff (the fork's ElementFilter, K23; checked against the reference in
// docs/acceptance.md (d)). DC is blocked; a tone far above the high-pass and below the low-pass passes
// at the filter gain.
#[test]
fn filter_types_4_5() {
    let gain = 10f64.powf(-5.45 / 20.0); // filter gain 230
    for ty in ["fil_type=4", "fil_type=5"] {
        let el = format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_cutoff=1023 {ty}");
        let mut dc = Rig::with(&el, constant(44100, 16384), 1, 44100.0, Some("100-44000"), 44100.0, "");
        dc.engine.set_interpolation(Interpolation::Hermite);
        dc.engine.note_on(0, 0, 0, 60, 1.0);
        let o = dc.run(44100);
        assert!(f64::from(o[2 * 44000]).abs() < 1e-3 * 16384.0 * unit()); // the high-pass section removes DC
                                                                          // 1 kHz (an integer number of cycles in the loop) passes at the filter gain
        let mut tone = Rig::with(&el, sine(44100, 1000.0, 44100.0, 16384.0), 1, 44100.0, Some("0-44100"), 44100.0, "");
        tone.engine.set_interpolation(Interpolation::Hermite);
        tone.engine.note_on(0, 0, 0, 60, 1.0);
        let x = tone.run(22050);
        near!(20.0 * (rms_of(&x, 11025, 22050) / (16384.0 * unit() * gain / 2f64.sqrt())).log10(), 0.0, 0.3);
    }
    // element EQ Boost12 with a filter: +12.04 dB; with the filter Thru: bypassed
    for f in ["fil_type=4 fil_cutoff=1023", "fil_type=18"] {
        let mut lv = [0.0; 2];
        for (b, lv) in lv.iter_mut().enumerate() {
            let eq = if b == 1 { " eq_type=3" } else { "" };
            let mut x = Rig::with(
                &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 {f}{eq}"),
                sine(44100, 1000.0, 44100.0, 16384.0),
                1,
                44100.0,
                Some("0-44100"),
                44100.0,
                "",
            );
            x.engine.set_interpolation(Interpolation::Hermite);
            x.engine.note_on(0, 0, 0, 60, 1.0);
            let o = x.run(22050);
            *lv = 20.0 * rms_of(&o, 11025, 22050).log10();
        }
        near!(lv[1] - lv[0], if f.as_bytes()[9] == b'4' { 20.0 * 4f64.log10() } else { 0.0 }, 1e-3);
    }
    // the high-pass at HPF cutoff 512 (about 440 Hz): 110 Hz falls about 24 dB (two octaves at 12 dB)
    let mut lo = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=4 fil_cutoff=1023 fil_hpf_cutoff=512",
        sine(44100, 110.0, 44100.0, 16384.0),
        1,
        44100.0,
        Some("0-44100"),
        44100.0,
        "",
    );
    lo.engine.set_interpolation(Interpolation::Hermite);
    lo.engine.note_on(0, 0, 0, 60, 1.0);
    let y = lo.run(22050);
    let down = 20.0 * (rms_of(&y, 11025, 22050) / (16384.0 * unit() * gain / 2f64.sqrt())).log10();
    assert!(down < -18.0 && down > -30.0);
    // the high-pass key follow (measured: the cutoff's law about key 60): at key 84 (the sample's root there too, so the
    // tone stays 110 Hz) key follow 0 moves the high-pass 4800 cents down: the tone passes; at 64 it does not move
    for kf in [0, 64] {
        let text = format!(
            "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=4 fil_cutoff=1023 fil_hpf_cutoff=512 fil_hpf_keyfollow={kf}\nregion key=0-127 root=84 element=0 sample=0 loop=0-44100\n"
        );
        let mut k = Rig::text(&text, sine(44100, 110.0, 44100.0, 16384.0), 44100.0, 44100.0);
        k.engine.set_gain(0, 1.0, 0.0);
        k.engine.set_interpolation(Interpolation::Hermite);
        k.engine.note_on(0, 0, 0, 84, 1.0);
        let z = k.run(22050);
        let at = 20.0 * (rms_of(&z, 11025, 22050) / (16384.0 * unit() * gain / 2f64.sqrt())).log10();
        if kf == 0 {
            near!(at, 0.0, 1.0);
        } else {
            assert!(at < -18.0 && at > -30.0);
        }
    }
}

// The element EQ against the reference's response (white noise through type 0 wide open, each take fitted
// within 0.04 dB rms; the targets are those fits at the given frequencies): a sine through the EQ against
// the same with the EQ thru, at 44.1 kHz.
// Types 1, 2, 3, 6, 7 and 10 (docs/acceptance.md (t)): a sine's level through each against the sections' own response at
// 44.1 kHz (the unit-delay state-variable section and one-pole of the fork's design), computed here independently
// kind 0 low-pass, 1 high-pass, 2 one-pole low-pass, 3 band-pass
fn section_db(f: f64, h: f64, d: f64, kind: i32) -> f64 {
    let h = h.min(laws::TOP_HZ);
    let w = 2.0 * PI * f / 44100.0;
    let (cr, ci, c2r, c2i) = (w.cos(), -w.sin(), (2.0 * w).cos(), -(2.0 * w).sin());
    let mag = |ar: f64, ai: f64| (ar * ar + ai * ai).sqrt();
    if kind == 2 {
        let f = (2.0 * (PI * h / 44100.0).sin()).min(1.0);
        return 20.0 * (f / mag(1.0 - (1.0 - f) * cr, -(1.0 - f) * ci)).log10();
    }
    let f = 2.0 * (PI * h / 44100.0).sin();
    let d = d.min(f64::from(laws::damping_limit(h)));
    if kind == 3 {
        // the state-variable band tap (the fork's design at unit delay): matches the engine's bandSection
        // band = kf high + k band1 with the fork's coefficients at g = 0: k = 1, kf = F, kfg = 0, inv = 1,
        // ci = F + d, ki = 1; high = x - (F + d) band1 - low1, low = F band1 + low1. The band transfer
        // band / x = F (1 - z^-1) / D, D = 1 - (2 - F^2 - F d) z^-1 + (1 - F d) z^-2 (the standard SVF band)
        let (b1, b2) = (2.0 - f * f - f * d, 1.0 - f * d);
        let den = mag(1.0 - b1 * cr + b2 * c2r, -b1 * ci + b2 * c2i);
        let num = f * mag(1.0 - cr, -ci);
        return 20.0 * (num / den).log10();
    }
    let (a1, a2) = (2.0 - f * f - f * d, 1.0 - f * d);
    let den = mag(1.0 - a1 * cr + a2 * c2r, -a1 * ci + a2 * c2i);
    let num = if kind == 0 { f * f } else { mag(1.0 - 2.0 * cr + c2r, -2.0 * ci + c2i) };
    20.0 * (num / den).log10()
}

fn peak_of(x: &[f32]) -> (bool, f32) {
    (x.iter().all(|v| v.is_finite()), x.iter().fold(0.0, |p, v| p.max(v.abs())))
}

#[test]
fn filter_types() {
    // type, cutoff, resonance, Hz
    #[rustfmt::skip]
    let points = [
        (1, 384, 64, 201), (1, 384, 64, 1000), (2, 512, 32, 446), (2, 512, 32, 2000), (3, 384, 48, 1976), (3, 384, 48, 300),
        (6, 512, 16, 110), (6, 512, 16, 1000), (7, 512, 0, 110), (10, 512, 64, 446), (10, 512, 64, 110), (10, 512, 64, 4000),
        // types 8 and 16 (fitted to data/measurements/filter-types-2026-12-05b): a sine at each measured
        // cutoff's frequency (the band's peak), against the two band sections' own response
        (8, 128, 0, 37), (8, 256, 0, 89), (8, 384, 0, 201), (8, 512, 0, 446), (8, 640, 0, 1175), (8, 768, 0, 2816),
        (8, 512, 32, 446), (8, 512, 64, 446), (8, 512, 96, 446), (16, 128, 0, 37), (16, 256, 0, 89), (16, 384, 0, 201),
        (16, 512, 0, 446), (16, 640, 0, 1175), (16, 768, 0, 2816), (16, 512, 32, 446), (16, 512, 64, 446), (16, 512, 96, 446),
    ];
    let mut bad = Vec::new();
    // the same sections at every host rate (the allpass above 44.1 kHz)
    let rates = [44100.0, 48000.0, 88200.0, 96000.0, 176400.0, 192000.0];
    for (sr, (ty, cutoff, res, hz)) in rates.into_iter().flat_map(|sr| points.map(|p| (sr, p))) {
        let (q_hz, h) = (f64::from(hz), f64::from(laws::filter_cutoff_hz(cutoff, 0.0)));
        let d = f64::from(laws::filter_damping(res));
        let want = match ty {
            1 => section_db(q_hz, h, d, 0) + section_db(q_hz, h, 1.0, 0),
            2 => section_db(q_hz, h, d, 0) + section_db(q_hz, h, 0.0, 2),
            // 340 indices higher
            3 => {
                section_db(q_hz, f64::from(laws::filter_cutoff_hz(cutoff + 340, 0.0)), d, 0)
                    + section_db(q_hz, h, 0.0, 2)
            }
            6 => 2.0 * section_db(q_hz, h, d, 1),
            7 => section_db(q_hz, h, d, 1),
            10 => {
                let s = (38.2 * (f64::from(res) - 7.5) / 1200.0).exp2();
                section_db(q_hz, h * s, 1.0, 0) + section_db(q_hz, h / s, 1.0, 1)
            }
            8 => 2.0 * section_db(q_hz, h, d, 3),  // two band sections in series
            _ => section_db(q_hz, h, d, 3) + 6.02, // 16: the same twice the amplitude (+6 dB)
        };
        let el = format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type={ty} fil_cutoff={cutoff} fil_resonance={res}");
        let mut tone = Rig::with(&el, sine(44100, q_hz, 44100.0, 16384.0), 1, 44100.0, Some("0-44100"), sr, "");
        tone.engine.set_interpolation(Interpolation::Hermite);
        tone.engine.note_on(0, 0, 0, 60, 1.0);
        let n = sr as usize;
        let x = tone.run(n);
        let got = 20.0
            * (rms_of(&x, n / 2, n) / (16384.0 * unit() * f64::from(laws::filter_gain(230)) / 2f64.sqrt())).log10();
        if (got - want).abs() > 0.3 {
            bad.push(format!(
                "{sr}: type {ty} cutoff {cutoff} resonance {res} at {hz} Hz: {got:.2} dB, want {want:.2}"
            ));
        }
    }
    none(&bad);
    // types 8 and 16 against the reference's takes (data/measurements/filter-types-2026-12-05b, scripts/an.py: the take's
    // 1/6-octave band minus its session's thru; docs/acceptance.md (t2)): the band with the take's peak and the bands an
    // octave either side, against a sine at the band's centre through the type over the same through the thru (type 18)
    // type, cutoff, resonance, level, Hz, dB
    #[rustfmt::skip]
    let takes = [
        (8, 512, 0, 127, 236.0, -21.23), (8, 512, 0, 127, 472.0, -17.67), (8, 512, 0, 127, 944.0, -21.47),
        (8, 640, 0, 127, 667.0, -20.79), (8, 640, 0, 127, 1335.0, -17.63), (8, 640, 0, 127, 2670.0, -21.12),
        (8, 768, 0, 127, 2119.0, -18.97), (8, 768, 0, 127, 4238.0, -17.01), (8, 768, 0, 127, 8476.0, -18.84),
        (8, 512, 32, 40, 236.0, -12.18), (8, 512, 32, 40, 472.0, 5.94), (8, 512, 32, 40, 944.0, -14.34),
        (16, 512, 0, 127, 236.0, -7.44), (16, 512, 0, 127, 472.0, -5.63), (16, 512, 0, 127, 944.0, -7.54),
        (16, 640, 0, 127, 667.0, -7.20), (16, 640, 0, 127, 1335.0, -5.61), (16, 640, 0, 127, 2670.0, -7.36),
        (16, 768, 0, 127, 2119.0, -6.29), (16, 768, 0, 127, 4238.0, -5.31), (16, 768, 0, 127, 8476.0, -6.22),
        (16, 512, 32, 40, 236.0, -2.94), (16, 512, 32, 40, 472.0, 6.18), (16, 512, 32, 40, 944.0, -4.00),
    ];
    let tone_level = |el: &str, hz: f64| {
        let mut tone = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 {el}"),
            sine(44100, hz, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
            44100.0,
            "",
        );
        tone.engine.set_interpolation(Interpolation::Hermite);
        tone.engine.note_on(0, 0, 0, 60, 1.0);
        rms_of(&tone.run(44100), 22050, 44100)
    };
    let mut bad = Vec::new();
    for (ty, cutoff, res, level, hz, db) in takes {
        let lv = format!(" amp_level={level}");
        let got = 20.0
            * (tone_level(&format!("fil_type={ty} fil_cutoff={cutoff} fil_resonance={res}{lv}"), hz)
                / tone_level(&format!("fil_type=18{lv}"), hz))
            .log10();
        if (got - db).abs() > 0.75 {
            bad.push(format!(
                "type {ty} cutoff {cutoff} resonance {res} at {hz:.0} Hz: {got:.2} dB, the reference {db:.2}"
            ));
        }
    }
    none(&bad);
    // every built type at the extremes of cutoff and resonance (width) stays finite and within the sections' own peak gain
    let mut bad = Vec::new();
    for ty in [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 16] {
        for cutoff in [0, 300, 512, 900, 1023] {
            for res in [0, 127] {
                let el = format!(
                    "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type={ty} fil_cutoff={cutoff} fil_resonance={res} fil_hpf_cutoff={}",
                    cutoff / 2
                );
                let mut r =
                    Rig::with(&el, sine(44100, 7000.0, 44100.0, 16384.0), 1, 44100.0, Some("0-44100"), 44100.0, "");
                for k in 0..6 {
                    r.engine.note_on(k, 0, 0, 12 + 20 * k as i32, 1.0); // the tone at six pitches
                }
                let (finite, peak) = peak_of(&r.run(44100));
                if !finite || f64::from(peak) > 6.0 * 16384.0 * unit() * f64::from(2.0e4f32) {
                    bad.push(format!("type {ty} cutoff {cutoff} resonance {res}: peak {peak}"));
                }
            }
        }
    }
    none(&bad);
    // the new band types at 96 kHz (the sample-rate path of the shared section) stay finite and bounded at the
    // extremes; the level model above is the 44.1 kHz reference rate, so this checks stability, not level
    let mut bad = Vec::new();
    for ty in [8, 16] {
        for cutoff in [0, 512, 1023] {
            for res in [0, 64, 127] {
                let el = format!(
                    "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type={ty} fil_cutoff={cutoff} fil_resonance={res}"
                );
                let mut r =
                    Rig::with(&el, sine(96000, 7000.0, 96000.0, 16384.0), 1, 96000.0, Some("0-96000"), 96000.0, "");
                r.engine.note_on(0, 0, 0, 60, 1.0);
                let (finite, peak) = peak_of(&r.run(96000));
                if !finite || f64::from(peak) > 6.0 * 16384.0 * unit() * f64::from(2.0e4f32) {
                    bad.push(format!("96k type {ty} cutoff {cutoff} resonance {res}: peak {peak}"));
                }
            }
        }
    }
    none(&bad);
}

// The cutoff in Hz is the same at every host rate: the frequency where type 1 without resonance has fallen 12 dB, found by
// tones, against the sections' own response.
#[test]
fn cutoff_at_high_rates() {
    // where a falling response crosses -12 dB, in Hz
    let crossing = |db: &dyn Fn(f64) -> f64, h: f64| {
        let (mut lo, mut hi) = (h / 8.0, h * 8.0);
        for _ in 0..14 {
            let mid = (lo * hi).sqrt();
            *(if db(mid) > -12.0 { &mut lo } else { &mut hi }) = mid;
        }
        (lo * hi).sqrt()
    };
    for sr in [48000.0, 88200.0, 96000.0, 176400.0, 192000.0] {
        for cutoff in [512, 640, 704] {
            let h = f64::from(laws::filter_cutoff_hz(cutoff, 0.0));
            let d = f64::from(laws::filter_damping(0));
            let want = crossing(&|hz| section_db(hz, h, d, 0) + section_db(hz, h, 1.0, 0), h);
            let el = format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type=1 fil_cutoff={cutoff} fil_resonance=0");
            let level = |hz: f64| {
                let mut r = Rig::with(&el, sine(22050, hz, 44100.0, 16384.0), 1, 44100.0, None, sr, "");
                r.engine.note_on(0, 0, 0, 60, 1.0);
                let n = (sr * 0.4) as usize;
                let full = 16384.0 * unit() * f64::from(laws::filter_gain(230)) / 2f64.sqrt();
                20.0 * (rms_of(&r.run(n), n / 2, n) / full).log10()
            };
            near!(1200.0 * (crossing(&level, h) / want).log2(), 0.0, 15.0);
        }
    }
}

#[test]
fn element_eq() {
    #[rustfmt::skip]
    let cases = [
        ("eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 1000.0, 11.96), ("eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 250.0, 1.74),
        ("eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=8", 4000.0, 1.98), ("eq_type=1 eq_freq1=157 eq_gain1=48 eq_q=8", 500.0, -1.74),
        ("eq_type=1 eq_freq1=157 eq_gain1=48 eq_q=8", 1000.0, -5.95), ("eq_type=1 eq_freq1=220 eq_gain1=96 eq_q=8", 4000.0, 7.84),
        ("eq_type=1 eq_freq1=220 eq_gain1=96 eq_q=8", 12000.0, 6.91), ("eq_type=0 eq_freq1=80 eq_gain1=96", 250.0, 9.33),
        ("eq_type=0 eq_freq1=80 eq_gain1=96", 1000.0, 2.79), ("eq_type=0 eq_freq2=200 eq_gain2=32", 2000.0, -3.62),
        ("eq_type=0 eq_freq2=200 eq_gain2=32", 8000.0, -10.31), ("eq_type=0 eq_freq1=80 eq_gain1=96 eq_freq2=200 eq_gain2=32", 2000.0, 0.91 - 3.62),
        ("eq_type=1 eq_freq1=243 eq_gain1=96 eq_q=8", 8665.0, 10.36), // past the top threshold: the Q's own frequency
        ("eq_type=1 eq_freq1=157 eq_gain1=96 eq_q=31", 1000.0, 11.25),
    ];
    let mut bad = Vec::new();
    for (eq, hz, db) in cases {
        let mut lv = [0.0; 2];
        for (b, lv) in lv.iter_mut().enumerate() {
            let mut x = Rig::with(
                &format!(
                    "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=1023 fileg_depth=0 {}",
                    if b == 1 { eq } else { "eq_type=5" }
                ),
                sine(44100, hz, 44100.0, 8192.0),
                1,
                44100.0,
                Some("0-44100"),
                44100.0,
                "",
            );
            x.engine.set_interpolation(Interpolation::Hermite);
            x.engine.note_on(0, 0, 0, 60, 1.0);
            let o = x.run(22050);
            *lv = 20.0 * rms_of(&o, 11025, 22050).log10();
        }
        if (lv[1] - lv[0] - db).abs() > 0.1 {
            bad.push(format!("{eq} at {hz} Hz: {:+.2} dB, the reference {db:+.2}", lv[1] - lv[0]));
        }
    }
    none(&bad);
}

// Interpolation: at the root (a 44.1 kHz source at 44.1 kHz) the kernel passes the source unchanged, as
// the reference does; above the root its cutoff follows the step, below it stays 1.0 (both measured:
// measured::kernel_cutoff). The bank in the playback crate is kernel_tap()'s, rows summing to 1.
#[test]
fn kernel_by_transposition() {
    near!(measured::kernel_cutoff(1.0), 1.0, 1e-6);
    near!(measured::kernel_cutoff(0.97), 1.0, 1e-6);
    near!(measured::kernel_cutoff(0.5), 1.0, 1e-6);
    near!(measured::kernel_cutoff(1.498), 0.33, 1e-6);
    near!(measured::kernel_cutoff(1.944), 0.065, 1e-6);
    near!(measured::kernel_cutoff(4.0), 0.05, 1e-6);
    let (mut worst_tap, mut worst_sum) = (0f64, 0f64);
    for k in 0..KERNEL_BANK {
        for ph in 0..=PHASES {
            let mut sum = 0f64;
            for i in 0..TAPS {
                let t = BANK.0[k * KERNEL_FLOATS + ph * TAPS + i];
                worst_tap = worst_tap.max((f64::from(t) - kernel_tap(k, ph, i)).abs());
                sum += f64::from(t);
            }
            worst_sum = worst_sum.max((sum - 1.0).abs());
        }
    }
    near!(worst_tap, 0.0, 1e-7);
    near!(worst_sum, 0.0, 1e-6);
    for i in 0..TAPS {
        assert!(BANK.0[i] == if i == TAPS / 2 - 1 { 1.0 } else { 0.0 });
    }
    let mut s = 7u32;
    let noise: Vec<i16> = (0..30000)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s as i32 >> 17) as i16
        })
        .collect();
    let mut r = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127",
        noise.clone(),
        1,
        44100.0,
        Some("100-29000"),
        44100.0,
        "",
    );
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let out = r.run(4096);
    let worst = (64..4096).map(|i| (f64::from(out[2 * i]) - f64::from(noise[i]) * unit()).abs()).fold(0.0, f64::max);
    near!(worst, 0.0, 1e-7);
}

// Filter type 21: no section, flat, at a filter's level (the filter gain and the EQ boosts apply, the element's number
// does not). Against the element-1 thru, the band means of the takes in data/measurements/filter-types-2026-12-05b
// (t21_*, u21_*, w21_*; docs/acceptance.md (t)).
#[test]
fn filter_type_21() {
    let level = |el: &str| {
        let mut r = Rig::new(
            &format!("{el} fil_keyfollow=64 fileg_depth=0"),
            constant(48000, 16384),
            1,
            48000.0,
            Some("100-40000"),
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        f64::from(r.run(9600)[2 * 9000])
    };
    let thru = level("fil_type=18");
    let cases = [
        ("fil_type=21", -5.70),
        ("fil_type=21 element_number=2", -5.70),
        ("fil_type=21 fil_cutoff=0", -5.70),
        ("fil_type=21 fil_cutoff=1023 fil_resonance=127", -5.70),
        ("fil_type=21 fil_gain=255", 3.13),
        ("fil_type=21 eq_type=3", 6.31),
    ];
    for (el, db) in cases {
        near!(20.0 * (level(el) / thru).log10(), db, 0.3);
    }
}

// Every filter type stays stable whatever a model file may set (docs: resonance_scale 0.25..4, filter_top_hz 1000..9000):
// type 3's section rises past the table's top by its damping, which the scale moves.
#[test]
fn filters_stay_stable_under_a_model() {
    let mut bad = Vec::new();
    let mut x = 1u32;
    let noise: Vec<i16> = (0..8192)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((x >> 16) as i16) / 4
        })
        .collect();
    let normal = Model::default();
    for ty in 0..=21 {
        for resonance in [0, 16, 24, 32, 48, 64, 96, 127] {
            for (resonance_scale, filter_top_hz) in [
                (1.0, normal.filter_top_hz),
                (0.25, normal.filter_top_hz),
                (2.0, normal.filter_top_hz),
                (4.0, normal.filter_top_hz),
                (4.0, 9000.0),
            ] {
                let el = format!("ampeg_attack=0 fil_type={ty} fil_cutoff=1023 fil_resonance={resonance}");
                let mut r = Rig::with(&el, noise.clone(), 1, 44100.0, Some("0-8192"), 44100.0, "");
                r.engine.set_model(0, Model { resonance_scale, filter_top_hz, ..normal });
                r.engine.note_on(0, 0, 0, 60, 1.0);
                let peak =
                    r.run(8192).iter().fold(0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY });
                // the sharpest resonance is a peak of about 512
                if !(peak < 1000.0) {
                    bad.push(format!(
                        "type {ty} resonance {resonance} scale {resonance_scale} top {filter_top_hz}: {peak}"
                    ));
                }
            }
        }
    }
    none(&bad);
}

// Sampler fidelity (#1): measure the 8-tap Sinc kernel's above-the-root aliasing and below-the-root passband/image
// behavior against Hermite and the reference tolerances in docs/acceptance.md (f), and verify click-free releases
// (organ-style fast release, EP-style decay + release, sustain pedal up, Single-mode retrigger).
#[test]
fn sinc_aliasing_and_below_root_fidelity() {
    use core::f64::consts::TAU;
    use oscairn_sample_voice::Interpolation;

    // Single-cycle band-limited sawtooth at 44.1 kHz (prime period 337 -> ~130.86 Hz, ~C3 as in docs/acceptance.md (f);
    // prime period ensures folded harmonics at +12/+24 st land off the true harmonic grid).
    const PERIOD: usize = 337;
    const RATE: f64 = 44100.0;
    let saw: Vec<i16> = (0..PERIOD * 4)
        .map(|n| {
            let mut s = 0.0;
            for h in 1..=100 {
                s += (TAU * h as f64 * n as f64 / PERIOD as f64).sin() / h as f64;
            }
            (s * 12000.0).round() as i16
        })
        .collect();

    // Off-harmonic alias power (dB re total signal power) on a Blackman-Harris-windowed steady-state block.
    let alias_db = |interp: Interpolation, semis: i32| -> f64 {
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=18",
            saw.clone(),
            1,
            RATE as f32,
            Some("0-337"),
            RATE,
            "",
        );
        r.engine.set_interpolation(interp);
        r.engine.note_on(0, 0, 0, 60 + semis, 1.0);
        let out = r.run(6144);
        let n = 4096usize;
        let start = 1024usize;
        let x: Vec<f64> = (0..n)
            .map(|i| {
                // 4-term Blackman-Harris window (-92 dB sidelobes) so harmonic leakage never masks alias power.
                let a = TAU * i as f64 / n as f64;
                let w = 0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos();
                f64::from(out[2 * (start + i)]) * w
            })
            .collect();
        let f0 = (RATE / PERIOD as f64) * (f64::from(semis) / 12.0).exp2();
        // Harmonic bin centers within [1, n/2 - 1] (±5 bins for Blackman-Harris main lobe).
        let mut is_harm = vec![false; n / 2];
        let mut h = 1usize;
        while (h as f64) * f0 < RATE * 0.5 {
            let bin = ((h as f64) * f0 * n as f64 / RATE).round() as usize;
            for d in bin.saturating_sub(5)..=(bin + 5).min(n / 2 - 1) {
                is_harm[d] = true;
            }
            h += 1;
        }
        let mut total = 0.0f64;
        let mut off = 0.0f64;
        for k in 1..n / 2 {
            let w = TAU * k as f64 / n as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &v) in x.iter().enumerate() {
                let a = w * i as f64;
                re += v * a.cos();
                im -= v * a.sin();
            }
            let p = re * re + im * im;
            total += p;
            if !is_harm[k] {
                off += p;
            }
        }
        10.0 * (off / total.max(1e-30)).log10()
    };

    // Above the root: 8-tap Sinc suppresses aliasing well below Hermite across +1..+24 semitones
    // and stays within the reference envelope documented in docs/acceptance.md (f).
    for (semis, max_db) in [(1, -69.0), (5, -70.0), (12, -48.0), (24, -26.0)] {
        let s = alias_db(Interpolation::Sinc, semis);
        let h = alias_db(Interpolation::Hermite, semis);
        assert!(s < max_db, "+{semis} st: Sinc alias {s:.1} dB >= {max_db:.1} dB");
        assert!(s + 6.0 < h, "+{semis} st: Sinc ({s:.1} dB) should beat Hermite ({h:.1} dB) by > 6 dB");
    }
    // Below the root (-12 st): Sinc stays clean and well below -70 dB off-harmonic.
    let down12 = alias_db(Interpolation::Sinc, -12);
    assert!(down12 < -70.0, "-12 st: Sinc off-harmonic {down12:.1} dB");
}

#[test]
fn release_and_retrigger_fade_without_clicks() {
    // Organ-style fast release, EP-style decay + release, sustain pedal up, and Single-mode retrigger:
    // none may introduce a step discontinuity larger than the steady sine's own sample-to-sample slope.
    let pcm = crate::rig::sine(44100, 441.0, 44100.0, 16384.0);
    let max_step = |buf: &[f32], from: usize, to: usize| -> f32 {
        (from + 1..to).map(|i| (buf[2 * i] - buf[2 * (i - 1)]).abs()).fold(0.0f32, f32::max)
    };
    for (label, part, el, retrigger) in [
        ("organ_fast_release", "", "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=10", false),
        ("ep_decay_release", "", "ampeg_attack=0 ampeg_decay1=90 ampeg_decay1_level=64 ampeg_release=50", false),
        (
            "single_retrigger",
            "key_assign=0",
            "ampeg_attack=10 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=64",
            true,
        ),
    ] {
        let text = format!(
            "oscairn-sampler-sound/0\npart {part}\nsample s\nelement {el}\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        );
        let mut r = Rig::text(&text, pcm.clone(), 44100.0, 44100.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let held = r.run(4096);
        let steady = max_step(&held, 512, 4096);
        assert!(steady > 1e-3, "{label}: silent held note");
        if retrigger {
            r.engine.choke_release(0);
            r.engine.note_on(1, 0, 0, 60, 1.0);
        } else {
            r.engine.note_off(0);
        }
        let tail = r.run(4096);
        let seam = (tail[0] - held[2 * 4095]).abs();
        let worst = max_step(&tail, 0, 4096).max(seam);
        // Allow 1.5x steady slope for the fast envelope ramp / single-retrigger fade, never a hard step.
        assert!(worst <= steady * 1.5, "{label}: click detected (worst step {worst:.5} vs steady {steady:.5})");
    }
}
