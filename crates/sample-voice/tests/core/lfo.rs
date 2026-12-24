// SPDX-License-Identifier: AGPL-3.0-or-later
//! The element LFO, pitch key follow and the pitch envelope.
use oscairn_sample_voice::{laws, lfo};

use crate::rig::{constant, none, sine, sine_cents, unit, Rig};

// The element LFO in reference mode through the mod wheel: a 4.848 Hz triangle, pitch depth
// element_pitch_cents and amplitude depth element_amp_db peak to peak at the box output c x ratio / 8.
#[test]
fn element_lfo() {
    let mut a = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 elfo_amp_ratio=32",
        constant(44100, 16384),
        1,
        44100.0,
        Some("100-44000"),
        44100.0,
        "",
    );
    a.engine.set_mod_wheel(0, 1.0);
    a.engine.note_on(0, 0, 0, 60, 1.0);
    let o = a.run(44100);
    let (mut lo, mut hi) = (1e9f64, 0f64);
    for i in 4410..44100 {
        lo = lo.min(f64::from(o[2 * i]));
        hi = hi.max(f64::from(o[2 * i]));
    }
    near!(20.0 * (hi / lo).log10(), lfo::element_amp_db(4096.0), 0.2);
    let mut p = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 elfo_pitch_ratio=40",
        sine(44100, 441.0, 44100.0, 16384.0),
        1,
        44100.0,
        Some("0-44100"),
        44100.0,
        "",
    );
    p.engine.set_mod_wheel(0, 1.0);
    p.engine.note_on(0, 0, 0, 60, 1.0);
    let q = p.run(44100);
    let cents = |o: &[f32]| {
        let c: Vec<f64> =
            (0..40).map(|w| sine_cents(o, 4410 + w * 882, 4410 + w * 882 + 441, 441.0, 44100.0)).collect();
        (c.iter().copied().fold(1e9, f64::min), c.iter().copied().fold(-1e9, f64::max))
    };
    let (clo, chi) = cents(&q);
    near!(chi - clo, lfo::element_pitch_cents(5120.0), 0.15 * f64::from(lfo::element_pitch_cents(5120.0))); // 10 ms windows sample the triangle's peaks
                                                                                                            // the same law from a knob box on the element LFO's pitch depth (knob 768, ratio +32: o 3072, 35.97 cents), and nothing at a negative ratio
    for ratio in [32, -32] {
        let text = format!(
            "oscairn-sampler-sound/0\npart knob1=768 box1_src=8 box1_dst=64 box1_ratio={ratio}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        );
        let mut k = Rig::text(&text, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
        k.engine.set_gain(0, 1.0, 0.0);
        k.engine.set_control(0, 8, 768.0 / 1023.0); // the shell starts knob 1 at the sound's value
        k.engine.note_on(0, 0, 0, 60, 1.0);
        let z = k.run(44100);
        let (lo2, hi2) = cents(&z);
        if ratio > 0 {
            near!(hi2 - lo2, 35.97, 0.15 * 35.97);
        } else {
            near!(hi2 - lo2, 0.0, 0.05);
        }
    }
}

// Pitch key follow (measured at every raw value): raw 80 is 40 cents a key, 112 is 160, about the centre note.
#[test]
fn pitch_key_follow() {
    // key follow, centre, key, cents
    let cases = [
        (80, 60, 72, 480.0),
        (80, 60, 48, -480.0),
        (112, 72, 60, 1200.0 - 1920.0),
        (64, 60, 84, 0.0),
        (96, 60, 61, 100.0),
    ];
    let mut bad = Vec::new();
    for (kf, center, key, cents) in cases {
        let mut r = Rig::with(
            &format!(
                "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_keyfollow={kf} pitch_keyfollow_center={center}"
            ),
            sine(44100, 441.0, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, key, 1.0);
        let got = sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0);
        if (got - cents).abs() > 0.6 {
            bad.push(format!("key follow {kf} centre {center} key {key}: {got:.2} cents, want {cents:.0}"));
        }
    }
    none(&bad);
}

// A moving pitch envelope: the hold level's pitch at the start, the attack level's after the attack.
#[test]
fn moving_pitch_envelope() {
    let mut r = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitcheg_depth=32 pitcheg_hold=16 pitcheg_hold_level=160 pitcheg_attack=20",
        sine(44100, 441.0, 44100.0, 16384.0),
        1,
        44100.0,
        Some("0-44100"),
        44100.0,
        "",
    );
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let o = r.run(44100);
    near!(sine_cents(&o, 50, 1000, 441.0, 44100.0), laws::pitch_level_cents(160, 32), 3.0); // +600 cents held
    near!(sine_cents(&o, 30000, 44000, 441.0, 44100.0), 0.0, 1.0); // back at the attack level
}

// The part LFO (measured): a square on the pitch at depth 64 swings +-112 cents at speed 40's rate, starting at its note
// after LAG; on the level at depth 32 its low half plays 32 level steps down; on the pan at depth 16 the far side
// as the balance law at 34 steps; an element's switch for the slot keeps it out; each-on notes run their own oscillators,
// first-on ones share one.
#[test]
fn part_lfo() {
    let text = |part: &str, el: &str| {
        format!(
            "oscairn-sampler-sound/0\npart {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 {el}\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        )
    };
    let hz = f64::from(lfo::hz(40));
    let per = 44100.0 / hz; // frames a cycle (about 26,800)
    near!(hz, 1.6459, 0.003); // measured 1.6459
    let lag = (lfo::LAG * 44100.0) as usize;
    let tone = || sine(44100, 441.0, 44100.0, 16384.0);
    let cents = |o: &[f32], from: usize, to: usize| sine_cents(o, from, to, 441.0, 44100.0);
    let play = |t: &str, frames: Vec<i16>| {
        let mut r = Rig::text(t, frames, 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(44100)
    };
    {
        let o = play(&text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64", ""), tone());
        near!(cents(&o, lag + (0.1 * per) as usize, lag + (0.4 * per) as usize), 112.0, 0.5);
        near!(cents(&o, lag + (0.6 * per) as usize, lag + (0.9 * per) as usize), -112.0, 0.5);
    }
    {
        // the element's switch for slot 1 off: no motion
        let o = play(&text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64", "plfo_box_sw1=0"), tone());
        near!(cents(&o, (0.6 * per) as usize, (0.9 * per) as usize), 0.0, 0.2);
    }
    {
        // level and pan
        let o = play(
            &text("plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=32 plfo_dst2=68 plfo_depth2=16", ""),
            constant(44100, 16384),
        );
        let (hi, lo) = ((0.25 * per) as usize, (0.75 * per) as usize);
        let [far34, _] = laws::balance_gains(64 + 34);
        near!(f64::from(o[2 * hi]) / (16384.0 * unit()), far34, 1e-3); // left, the pan to the right; level up at its top (127)
        near!(f64::from(o[2 * hi + 1]) / (16384.0 * unit()), 1.0, 1e-3);
        near!(f64::from(o[2 * lo + 1]) / (16384.0 * unit()), f64::from(laws::level_gain(95) * far34), 1e-3);
        // right, the pan to the left, 32 steps down
    }
    {
        // the element's depth ratio 0 takes a level slot out: bit-identical to depth 0
        let out: Vec<Vec<f32>> = [0, 1]
            .map(|k| {
                let t = if k == 1 {
                    text("plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=0", "")
                } else {
                    text("plfo_wave=6 plfo_speed=40 plfo_dst1=64 plfo_depth1=127", "plfo_ratio1=0")
                };
                play(&t, constant(44100, 16384))
            })
            .into();
        assert!(out[0] == out[1]);
    }
    {
        // the envelope: nothing during a delay of 64 (0.45 s); with a hold of 48 (0.20 s) and no fade out, nothing after it
        for env in ["plfo_delay=64", "plfo_hold=48 plfo_fade_out=0"] {
            let o = play(&text(&format!("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 {env}"), ""), tone());
            let delay = env.starts_with("plfo_d");
            near!(lfo::seconds(64), 0.452, 0.002);
            let (from, to) = if delay { (0.06, 0.24) } else { (0.62, 0.80) };
            near!(cents(&o, (from * 44100.0) as usize, (to * 44100.0) as usize), 0.0, 0.2);
            if delay {
                near!(cents(&o, (0.47 * 44100.0) as usize, (0.60 * 44100.0) as usize), -112.0, 0.5);
                // past it: from the start's phase
            }
        }
    }
    {
        // the element's depth ratio: 0 keeps a cutoff slot still, a pitch slot plays on
        let t = text(
            "plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 plfo_dst2=66 plfo_depth2=64",
            "fil_type=0 fil_cutoff=512 plfo_ratio1=0 plfo_ratio2=0",
        );
        let o = play(&t, tone());
        near!(cents(&o, lag + (0.6 * per) as usize, lag + (0.9 * per) as usize), -112.0, 0.5);
        let (mut lo, mut hi) = (1e9f64, 0f64); // the 441 Hz tone's level through cutoff 512 stays put across the cycle
        for k in 0..8 {
            let a = 4410 + k * 3000;
            let s2: f64 = (a..a + 1000).map(|i| f64::from(o[2 * i]) * f64::from(o[2 * i])).sum();
            lo = lo.min(s2);
            hi = hi.max(s2);
        }
        near!(10.0 * (hi / lo).log10(), 0.0, 0.3);
    }
    {
        // a box on slot 1's depth (destination 57): the wheel at 32 through ratio +127 makes depth 64 of depth 0
        let t = text("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=0 box1_src=1 box1_dst=57 box1_ratio=127", "");
        let mut r = Rig::text(&t, tone(), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.set_mod_wheel(0, 32.0 / 127.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(44100);
        near!(cents(&o, lag + (0.6 * per) as usize, lag + (0.9 * per) as usize), -112.0, 0.5);
    }
    for reset in [1, 2] {
        // a second note half a cycle later: its own phase (each on) or the first note's (first on)
        let t = text(&format!("plfo_wave=6 plfo_speed=40 plfo_dst1=65 plfo_depth1=64 plfo_keyon_reset={reset}"), "");
        let mut r = Rig::text(&t, tone(), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run((per / 2.0) as usize / 128 * 128);
        if reset == 1 {
            r.engine.kill(0); // (first on: the first note still held, both play the one oscillator)
        }
        r.engine.note_on(1, 0, 0, 60, 1.0);
        let o = r.run(22050);
        let c = cents(&o, lag + 1000, lag + 4000);
        if reset == 1 {
            near!(c, 112.0, 0.5);
        } else {
            near!(c, -112.0, 0.5);
        }
    }
}

/// The part LFO's cycles a beat at a tempo-sync note length.
fn tempo_rate(raw: i32) -> f32 {
    1.0 / lfo::note_beats(raw)
}

// The part LFO's tempo sync: one cycle a note length of the reference's list (16th ... 4thX64 at 5-24); a quarter-note
// slot (11) swings once a second at 60 bpm and three times at 180; the free speed is not read while sync is on.
#[test]
fn part_lfo_tempo_sync() {
    near!(tempo_rate(5), 4.0, 1e-6); // 16th
    near!(tempo_rate(6), 3.0, 1e-6); // 8th triplet
    near!(tempo_rate(7), 1.0 / 0.375, 1e-5); // dotted 16th
    near!(tempo_rate(11), 1.0, 1e-6); // quarter
    near!(tempo_rate(13), 1.0 / 1.5, 1e-6); // dotted quarter
    near!(tempo_rate(16), 1.0 / 3.0, 1e-6); // dotted half
    near!(tempo_rate(17), 0.25, 1e-6); // 4thX4
    near!(tempo_rate(24), 1.0 / 64.0, 1e-7); // 4thX64
    near!(tempo_rate(0), 4.0, 1e-6); // below the list: the 16th
    let text = |part: &str| {
        format!(
            "oscairn-sampler-sound/0\npart {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        )
    };
    let high = |o: &[f32], from, to| sine_cents(o, from, to, 441.0, 44100.0) > 0.0;
    for bpm in [60.0, 180.0] {
        // the square's sign changes twice a cycle
        let t = text("plfo_wave=6 plfo_tempo_sync=1 plfo_tempo_speed=11 plfo_dst1=65 plfo_depth1=64");
        let mut r = Rig::text(&t, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
        r.engine.set_tempo(bpm);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(44100);
        let mut changes = 0;
        let mut was = high(&o, 0, 1024);
        for at in (1024..44100 - 1024).step_by(1024) {
            let now = high(&o, at, at + 1024);
            changes += i32::from(now != was);
            was = now;
        }
        near!(changes, 2.0 * bpm / 60.0, 1.0);
    }
    {
        // the free speed is not read while sync is on: the same sound at speed 0 and at 63 is bit-identical
        let out: Vec<Vec<f32>> = ["0", "63"]
            .map(|speed| {
                let t = text(&format!(
                    "plfo_wave=6 plfo_tempo_sync=1 plfo_tempo_speed=11 plfo_speed={speed} plfo_dst1=65 plfo_depth1=64"
                ));
                let mut r = Rig::text(&t, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
                r.engine.set_tempo(90.0);
                r.engine.note_on(0, 0, 0, 60, 1.0);
                r.run(44100)
            })
            .into();
        assert!(out[0] == out[1]);
    }
}

// The part LFO with its loop off: one cycle from the start phase, then the wave's value at that cycle's end. A square
// holds its second half (-112 cents) where the looping one is back at its first (+112); a triangle starting at 120 degrees
// holds the value it started at; a saw up holds its top.
#[test]
fn part_lfo_one_shot() {
    let hz = f64::from(lfo::hz(40));
    let per = 44100.0 / hz;
    let lag = (lfo::LAG * 44100.0) as usize;
    let cents = |part: &str, from: f64, to: f64| {
        let t = format!(
            "oscairn-sampler-sound/0\npart plfo_speed=40 plfo_dst1=65 plfo_depth1=64 {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        );
        let mut r = Rig::text(&t, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(44100);
        sine_cents(&o, lag + (from * per) as usize, lag + (to * per) as usize, 441.0, 44100.0)
    };
    near!(cents("plfo_wave=6", 1.1, 1.4), 112.0, 0.5); // looping: the first half again
    near!(cents("plfo_wave=6 plfo_loop=0", 0.1, 0.4), 112.0, 0.5); // the one cycle plays as the loop's
    near!(cents("plfo_wave=6 plfo_loop=0", 1.1, 1.4), -112.0, 0.5);
    near!(cents("plfo_wave=2 plfo_loop=0", 1.1, 1.4), 112.0, 0.5); // saw up (0..1): its top, the full swing
    near!(cents("plfo_wave=0 plfo_phase=2 plfo_loop=0", 1.1, 1.4), 112.0 * 2.0 / 3.0, 0.5);
    // the triangle at 1/3 cycle
}
