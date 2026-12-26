// SPDX-License-Identifier: AGPL-3.0-or-later
//! Envelope shapes, the quiet end of a release, sample-accurate starts and loops.
use oscairn_sample_voice::{laws, Interpolation};

use crate::rig::{constant, none, sine, unit, Rig};

// The attack: a straight line in amplitude from the initial level, reaching the attack level after
// attack_seconds(index) x attack_duration_factor seconds; the first sounding frame already one step up.
#[test]
fn attack_shape() {
    let mut r = Rig::new(
        "ampeg_attack=60 ampeg_decay1=127 ampeg_decay2=127",
        constant(48000, 16384),
        1,
        48000.0,
        Some("100-40000"),
    );
    r.engine.set_interpolation(Interpolation::Hermite);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let out = r.run(9600);
    let unit = 16384.0 * unit();
    let samples = f64::from(laws::attack_seconds(60)) * f64::from(laws::attack_duration_factor(0, 127)) * 48000.0;
    let mut worst = 0f64;
    for i in 0..9600 {
        let want = ((i + 1) as f64 / samples).min(1.0) * unit;
        worst = worst.max((f64::from(out[2 * i]) - want).abs());
    }
    near!(worst, 0.0, 2e-6);
    near!(out[2 * 9000], unit, 1e-6);
}

// A decay's slope, measured on the reference (docs/acceptance.md (aa)): one of eight steps an octave, never slower than
// 0.57 dB a second (so decay 1 over the 0.4 dB to level 124 is over in 0.7 s at time 120, not in 100), and a step
// faster for decay 2 to level 0. Read from the sounding level, in dB a second.
#[test]
fn decay_slopes() {
    // times and levels of decay 1 and 2, the seconds between which to read, the reference's slope there
    let cases = [
        ([88, 0, 127, 0], [0.5, 4.0], -14.18),
        ([88, 64, 127, 64], [0.5, 4.0], -1.90),
        ([104, 64, 127, 64], [0.5, 4.0], -0.569),
        ([120, 112, 127, 112], [0.5, 3.0], -0.569),
        ([127, 0, 127, 0], [0.5, 4.0], -0.569),
        ([0, 127, 88, 64], [0.5, 4.0], -1.90),
        ([0, 127, 86, 0], [0.5, 4.0], -18.23),
        ([0, 127, 88, 0], [0.5, 4.0], -15.19),
        ([0, 127, 112, 0], [0.5, 4.0], -1.898),
        ([0, 64, 88, 0], [0.5, 4.0], -13.17),
        ([0, 64, 112, 127], [0.5, 4.0], 0.571),
        ([120, 124, 115, 0], [0.1, 0.5], -0.569), // an electric piano's two decays
        ([120, 124, 115, 0], [1.5, 4.0], -1.518),
        ([120, 124, 110, 0], [1.5, 4.0], -2.28),
    ];
    for (decays @ [t1, l1, t2, l2], [from, to], want) in cases {
        let mut r = Rig::new(
            &format!(
                "ampeg_attack=0 ampeg_decay1={t1} ampeg_decay1_level={l1} ampeg_decay2={t2} ampeg_decay2_level={l2}"
            ),
            constant(48000, 16384),
            1,
            48000.0,
            Some("100-40000"),
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let out = r.run(4 * 48000 + 128);
        let db = |t: f64| 20.0 * f64::from(out[2 * (t * 48000.0) as usize]).log10();
        let slope = (db(to) - db(from)) / (to - from);
        assert!((slope / want - 1.0).abs() < 0.005, "{decays:?}: {slope} dB a second, not {want}");
    }
}

// The envelope level (dB) at which a released voice of output gain `gain` (with its source at full scale, at full
// envelope) ends: its output at -96 dBFS, or the release's own end, -96.45 dB, whichever comes first.
fn quiet_db(gain: f64) -> f64 {
    (-96.0 - 20.0 * gain.log10()).max(-96.45)
}

// A release: a straight line in dB at the table's time per 60 dB, falling to -96.45 dB below full
// scale (the reference's end, measured), whatever its start; the voice ends there, or once its output is below
// -96 dBFS (here the staging's 9.43 dB down: at -86.57 dB).
#[test]
fn release_shape() {
    let mut r = Rig::new(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=64",
        constant(48000, 16384),
        1,
        48000.0,
        Some("100-40000"),
    );
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let out = r.run(1280);
    r.engine.note_off(0);
    let rel = r.run(96000);
    let per_sample = -60.0 / (f64::from(laws::release_seconds_per_60db(64)) * 48000.0);
    let g0 = f64::from(out[2 * 1279]);
    for i in [0, 100, 1000, 10000, 20000, 30000] {
        near!(20.0 * (f64::from(rel[2 * i]) / g0).log10(), per_sample * (i + 1) as f64, 2e-3);
    }
    let end_db = quiet_db(unit() * 32768.0);
    let end = (end_db / per_sample) as usize; // the frame the release reaches it
    near!(20.0 * (f64::from(rel[2 * (end - 200)]) / g0).log10(), end_db + 200.0 * -per_sample, 0.05); // still sounding
    assert!(rel[2 * (end + 32)] == 0.0); // ended within two control steps
    assert!(!r.engine.voice(0).sounding);
}

// The quiet end: a released voice ends when its output gain is below -96 dBFS, its level boxes at their top. A long
// release (index 127) of a quiet element ends at the frame the release law and its gains predict, long before its
// envelope's full span; the bound holds with the box on the element level moved to its top just before; a held note
// at a quieter sustain and a note the pedal holds (a half damper element releasing under it) do not end by it.
#[test]
fn quiet_end() {
    let per60 = f64::from(laws::release_seconds_per_60db(127));
    let per_sample = -60.0 / (per60 * 48000.0);
    let element = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127 amp_level=40";
    let text = format!(
        "oscairn-sampler-sound/0\npart box1_src=1 box1_dst=60 box1_ratio=63\nsample s\nelement {element}\nregion key=0-127 root=60 element=0 sample=0 loop=100-40000\n"
    );
    // the element at level 40, the box able to take it to 127: the bound is the top's (the source at full scale)
    let end_db = quiet_db(unit() * 32768.0 * f64::from(laws::level_gain(127)));
    let end = (end_db / per_sample) as i64;
    let full = (-96.45 / per_sample) as i64;
    assert!(end < full * 9 / 10);
    for wheel in [false, true] {
        let mut r = Rig::text(&text, constant(48000, 16384), 48000.0, 48000.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(1280);
        r.engine.note_off(0);
        let up_at = (end - 4800) / 128 * 128;
        r.run(up_at as usize);
        if wheel {
            r.engine.set_mod_wheel(0, 1.0); // the element level to its top
        }
        let tail = r.run(9600);
        let (mut last, mut loud) = (-1i64, 0f64);
        for i in 0..9600 {
            let x = f64::from(tail[2 * i as usize]).abs();
            if x > 0.0 {
                last = up_at + i;
            }
            if up_at + i > end - 2400 {
                loud = loud.max(x * 2.0); // the source is at half scale
            }
        }
        near!(last, end, 40.0);
        assert!(!r.engine.voice(0).sounding);
        if wheel {
            assert!(loud < 10f64.powf(-96.0 / 20.0) * 1.01); // at its top it was still below -96 dBFS before the end
        }
    }
    // held at a sustain below -96 dBFS: plays on
    {
        let mut r = Rig::new(
            "ampeg_attack=0 ampeg_decay1=0 ampeg_decay1_level=8 ampeg_decay2=0 ampeg_decay2_level=8 amp_level=8",
            constant(48000, 16384),
            1,
            48000.0,
            Some("100-40000"),
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(96000);
        assert!(r.engine.voice(0).sounding);
    }
    // the key up under the pedal: a half damper element releases, and plays on past the quiet end
    {
        let mut r = Rig::new(
            &format!("half_damper=1 half_damper_time=127 {element}"),
            constant(48000, 16384),
            1,
            48000.0,
            Some("100-40000"),
        );
        r.engine.set_sustain(0, 1.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(1280);
        r.engine.key_up(0);
        r.run(end as usize + 9600);
        assert!(r.engine.voice(0).sounding);
    }
}

// A note starts on its exact frame, wherever the render calls are split; splitting a block does not
// change the sound (control steps stay on the block's grid).
#[test]
fn starts_and_splits() {
    let mut s = 1u32;
    let noise: Vec<i16> = (0..40000)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s as i32 >> 18) as i16
        })
        .collect();
    let el = "ampeg_attack=0 fil_type=0 fil_cutoff=600 fileg_depth=30 fileg_decay1=40";
    let mut a = Rig::new(el, noise.clone(), 1, 44100.0, Some("1000-39000"));
    let mut b = Rig::new(el, noise, 1, 44100.0, Some("1000-39000"));
    let (mut la, mut ra, mut lb, mut rb) = ([0f32; 128], [0f32; 128], [0f32; 128], [0f32; 128]);
    a.engine.render(&mut la[..37], &mut ra[..37], 0);
    a.engine.note_on(3, 0, 0, 64, 0.7);
    a.engine.render(&mut la[37..], &mut ra[37..], 37);
    b.engine.render(&mut lb[..20], &mut rb[..20], 0);
    b.engine.render(&mut lb[20..37], &mut rb[20..37], 20);
    b.engine.note_on(3, 0, 0, 64, 0.7);
    b.engine.render(&mut lb[37..87], &mut rb[37..87], 37);
    b.engine.render(&mut lb[87..], &mut rb[87..], 87);
    assert_eq!(la.iter().position(|&x| x != 0.0), Some(37));
    assert!(la == lb && ra == rb);
    let x = a.run(48000);
    let y = b.run_with(48000, 128, &[5, 16, 33, 100]);
    assert!(x == y);
}

// Looped playback: at the root, at the sample's own rate, with Hermite, every output frame is a sample
// frame (integer positions), across loop ends; a loop shorter than a step is stitched several times.
#[test]
fn loops() {
    let ramp: Vec<i16> = (0..200).map(|i| i * 100).collect();
    let mut r = Rig::new("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127", ramp, 1, 48000.0, Some("150-157"));
    r.engine.set_interpolation(Interpolation::Hermite);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let out = r.run(512);
    let bad = (0..512)
        .filter(|&i| {
            let frame = if i < 157 { i } else { 150 + (i - 150) % 7 };
            (f64::from(out[2 * i]) - frame as f64 * 100.0 * unit()).abs() > 1e-6
        })
        .count();
    assert_eq!(bad, 0);
}

// A one-shot region (no loop) whose sample (2000 frames) ends before the note and before its release: the voice ends at
// the sample's end, as a normal element and as a key-off element, in blocks of 128, 96, 64 and 32 frames.
#[test]
fn one_shot_ends() {
    let mut bad = Vec::new();
    for block in [128, 96, 64, 32] {
        for el in [
            "ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127",
            "ampeg_decay1=127 ampeg_decay2=127 ampeg_release=127 xa_control=2",
        ] {
            let mut r = Rig::with(el, sine(2000, 441.0, 44100.0, 16384.0), 1, 44100.0, None, 44100.0, "");
            r.engine.note_on(0, 0, 0, 60, 1.0);
            r.run_with(4410, block, &[]);
            r.engine.note_off(0);
            r.run_with(44100, block, &[]);
            if r.engine.voice_count() != 0 || r.engine.element_voices() != 0 {
                bad.push(format!("{el}, blocks of {block}: {} voices", r.engine.voice_count()));
            }
        }
    }
    none(&bad);
}

// A voice is never cut while it is heard: its filter and element EQ ring on past its envelope's end (here a short
// release's ramp to zero), so it ends with its output below -96 dBFS or at the end of a fade.
#[test]
fn no_cut_at_the_end() {
    for block in [128, 37] {
        let mut r = Rig::new(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=29 fil_type=4 fil_resonance=16 fil_hpf_cutoff=321 eq_freq1=95 eq_gain1=78",
            sine(44100, 261.63, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run_with(4800, block, &[]);
        r.engine.note_off(0);
        let rel = r.run_with(4800, block, &[]);
        assert!(!r.engine.voice(0).sounding);
        let last = (0..4800).rev().find(|&i| rel[2 * i] != 0.0).map_or(-1, |i| i as i64);
        assert!(last >= 32);
        // the level a control step earlier
        let before = (last - 32..last - 16).map(|i| f64::from(rel[2 * i as usize]).abs()).fold(0.0, f64::max);
        let end = f64::from(rel[2 * last as usize]).abs();
        assert!(
            end < 10f64.powf(-96.0 / 20.0) || end <= before / 8.0,
            "blocks of {block}: cut at {:.1} dBFS ({:.1} dBFS a step before)",
            20.0 * end.log10(),
            20.0 * before.log10()
        );
    }
    // a one-shot fading out past its sample's end reads nothing past its guard frames: in memory and streamed, transposed
    // up to 43 semitones, it ends and is not shed
    for key in [60, 84, 103] {
        for streamed in [false, true] {
            let mut r = Rig::with(
                "ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=600",
                sine(30000, 261.63, 44100.0, 16384.0),
                1,
                44100.0,
                None,
                48000.0,
                "",
            );
            if streamed {
                r.stream(4096, 0);
            }
            r.engine.note_on(0, 0, 0, key, 0.8);
            r.run_with(40000, 128, &[37, 90]);
            assert!(!r.engine.voice(0).sounding && r.engine.counters().stream_sheds() == 0);
        }
    }
}

// A held note whose envelope decays to level 0 is over: its voice frees itself, with a filter that rings and without.
#[test]
fn held_at_level_0_ends() {
    for filter in ["fil_type=18", "fil_type=0 fil_resonance=100"] {
        let el = format!(
            "ampeg_attack=0 ampeg_decay1=20 ampeg_decay2=20 ampeg_decay1_level=64 ampeg_decay2_level=0 {filter}"
        );
        let mut r = Rig::new(&el, constant(4800, 16384), 1, 48000.0, Some("100-4800"));
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(128);
        assert!(r.engine.element_voices() == 1);
        r.run(4 * 48000);
        assert!(r.engine.element_voices() == 0, "{filter}");
    }
}
