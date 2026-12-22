// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pan, level and velocity laws.
use oscairn_sample_voice::params::Param;
use oscairn_sample_voice::sound::{KeyBank, WaveformData};
use oscairn_sample_voice::{laws, measured, SoundData};

use crate::rig::{constant, unit, Rig};

// Pan: the key bank's pan and the element's add in raw steps (-100..100 as 1..127), then the balance
// law: the near side keeps the centre level, the far side falls as sin^2 on the 0.375 dB grid.
#[test]
fn pan_laws() {
    let cases = [
        ("pan=-100", 64, 1.0, 0.0), // a hard-left key bank: centre level on the left, nothing right
        ("pan=-100", 1, 1.0, 0.0),  // pushed further left: clamped
        ("pan=100", 1, 1.0, 1.0),   // hard right plus hard left: centre, both sides at the centre level
        ("pan=100", 32, 10f64.powf(-6.0 / 20.0), 1.0), // raw 95: the left side sin^2(pi/4), on the grid
        ("", 96, 10f64.powf(-6.375 / 20.0), 1.0), // raw 96, 31 steps from the edge: 17 grid steps
    ];
    for (region, element_pan, left, right) in cases {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan={element_pan}"),
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            region,
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let out = r.run(4800);
        near!(out[2 * 4000], 16384.0 * unit() * left, 1e-7);
        near!(out[2 * 4000 + 1], 16384.0 * unit() * right, 1e-7);
    }
}

// Level scaling by key and a non-default velocity curve with time shifts reach the voice.
#[test]
fn level_scaling_and_velocity() {
    let el = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_scaling_key1=48 amp_scaling_offset2=-20 amp_scaling_offset4=-40 amp_velsens=32 amp_velcurve=0";
    for key in [48, 66, 90] {
        for vel in [40, 100] {
            let mut r =
                Rig::with(el, constant(30000, 16384), 1, 44100.0, Some("100-29000"), 44100.0, &format!("root={key}"));
            r.engine.note_on(0, 0, 0, key, vel as f32 / 127.0);
            let o = r.run(4410);
            let ls =
                laws::LevelScaling { keys: [48, 48, 60, 72], offsets: [0, -20, 0, -40], key_follow: 0, level: 127 };
            let v = laws::Velocity { sensitivity: 32, offset: 0, curve: 0 };
            near!(
                o[2 * 4000],
                16384.0
                    * unit()
                    * f64::from(laws::level_scaling_gain(&ls, key))
                    * f64::from(v.gain(laws::scale_2048(vel))),
                1e-6
            );
        }
    }
    // the attack's time velocity shift: sensitivity +32 at velocity 100 moves the index by 25
    let mut a = Rig::with(
        "ampeg_attack=70 ampeg_decay1=127 ampeg_decay2=127 ampeg_veltime=32",
        constant(44100, 16384),
        1,
        44100.0,
        Some("100-44000"),
        44100.0,
        "",
    );
    a.engine.note_on(0, 0, 0, 60, 100.0 / 127.0);
    let o = a.run(44100);
    let sh = laws::time_shifts(
        &laws::TimeScaling { segments: 4, velocity: 32, key_follow: 0, center: 24, release_adjust: 64 },
        60,
        100,
    );
    let frames =
        f64::from(laws::attack_seconds(70 - sh.attack)) * f64::from(laws::attack_duration_factor(0, 127)) * 44100.0;
    near!(f64::from(o[2 * (frames / 2.0) as usize]) / (16384.0 * unit()), 0.5, 0.01);
}

// The part's velocity sensitivity (measured: docs/acceptance.md (h)): the note's velocity on the 0-2047
// scale, scale_2048(v) x scale_2048(depth) / 1024 + 2 (scale_2048(offset) - 1024), for the level and for the
// element velocity limits.
#[test]
fn part_velocity() {
    near!(measured::part_velocity(64, 64, 64), 1024, 0); // neutral: as played
    near!(measured::part_velocity(80, 32, 64), 642, 0); // depth 32 halves: 1284 / 2
    near!(measured::part_velocity(1, 64, 96), 1056, 0); // offset 96 adds 1039
    near!(measured::part_velocity(127, 0, 127), 2046, 0); // depth 0: the offset alone
    near!(measured::part_velocity(100, 64, 0), 0, 0); // clamped
    near!(measured::velocity_from_2048(1023), 63, 0); // the step at or below: 1023 is velocity 63 (measured)
    near!(measured::velocity_from_2048(1024), 64, 0);
    near!(measured::velocity_from_2048(2047), 127, 0);
    let text = "oscairn-sampler-sound/0\npart vel_offset=96\nsample s\n\
                element amp_velsens=32 amp_pan=1\nelement amp_velsens=32 amp_pan=127\n\
                region key=0-127 vel=1-63 root=60 element=0 sample=0 loop=100-29000\n\
                region key=0-127 vel=64-127 root=60 element=1 sample=0 loop=100-29000\n";
    let mut r = Rig::text(text, constant(30000, 16384), 44100.0, 44100.0);
    r.engine.note_on(0, 0, 0, 60, 1.0 / 127.0);
    let o = r.run(4410);
    // velocity 1 plays as 1056 (velocity 66): the upper region, on the right, at 40 log10(1056 / 2047) dB
    assert!(f64::from(o[2 * 4000]).abs() < 1e-9);
    let [_, pr] = laws::balance_gains(127);
    let want = 16384.0
        * unit()
        * f64::from(laws::Velocity { sensitivity: 32, offset: 0, curve: 3 }.gain(1056))
        * f64::from(pr);
    near!(o[2 * 4000 + 1], want, 1e-6);
    assert!(r.sound.key_sounds(60, 1));
}

// The element's velocity cross fade (K55): the element's velocity limits (vel_lo, vel_hi) widened by the fade for the
// selection (the expansion widens the regions; in v0 the converter writes them widened), and a straight line in
// amplitude from 0 at the widened edge to 1 at the limit, 1 inside. Two elements split at 64/65, panned apart, so each
// is measured on its own channel. The key banks' own velocity splits inside one element stay hard.
#[test]
fn velocity_cross_fade() {
    let text = "oscairn-sampler-sound/0\nsample s\n\
                element ampeg_decay1=127 ampeg_decay2=127 amp_pan=1 vel_hi=64 vel_xfade=10\n\
                element ampeg_decay1=127 ampeg_decay2=127 amp_pan=127 vel_lo=65 vel_xfade=10\n\
                region key=0-127 vel=1-74 root=60 element=0 sample=0 loop=100-29000\n\
                region key=0-127 vel=55-127 root=60 element=1 sample=0 loop=100-29000\n";
    let hard = "oscairn-sampler-sound/0\nsample s\n\
                element ampeg_decay1=127 ampeg_decay2=127 amp_pan=1\n\
                element ampeg_decay1=127 ampeg_decay2=127 amp_pan=127\n\
                region key=0-127 vel=1-64 root=60 element=0 sample=0 loop=100-29000\n\
                region key=0-127 vel=65-127 root=60 element=1 sample=0 loop=100-29000\n";
    let unit = 16384.0 * unit();
    let play = |snd: &str, vel: i32| {
        let mut r = Rig::text(snd, constant(30000, 16384), 44100.0, 44100.0);
        r.engine.note_on(0, 0, 0, 60, vel as f32 / 127.0);
        let o = r.run(4410);
        (f64::from(o[2 * 4000]), f64::from(o[2 * 4000 + 1]), r.engine.element_voices())
    };
    // inside its limits an element is at full level; across the widened band it fades in or out
    for vel in [1, 32, 54, 55, 64] {
        let p = play(text, vel);
        near!(p.0, unit, 1e-6);
        near!(p.1, if vel <= 55 { 0.0 } else { f64::from(vel - 55) / 10.0 * unit }, 1e-6);
    }
    for vel in [65, 70, 74, 75, 127] {
        let p = play(text, vel);
        near!(p.1, unit, 1e-6);
        near!(p.0, if vel >= 74 { 0.0 } else { f64::from(74 - vel) / 10.0 * unit }, 1e-6);
    }
    // without the fade the limits are hard: the lower element ends at 64, the upper starts at 65
    for vel in [64, 65] {
        let p = play(hard, vel);
        near!(p.0, if vel == 64 { unit } else { 0.0 }, 1e-6);
        near!(p.1, if vel == 65 { unit } else { 0.0 }, 1e-6);
    }
    // one element whose waveform splits at 63/64 (two key banks, the element's limits 1-127): the fade does not
    // reach across the split, so a note near it plays one region at full level
    let split = "oscairn-sampler-sound/0\nsample s\nelement ampeg_decay1=127 ampeg_decay2=127 amp_pan=1 vel_xfade=10\n\
                 region key=0-127 vel=1-63 root=60 element=0 sample=0 loop=100-29000\n\
                 region key=0-127 vel=64-127 root=60 element=0 sample=0 loop=100-29000\n";
    for vel in [58, 63, 64, 69] {
        let p = play(split, vel);
        assert!(p.2 == 1);
        near!(p.0, unit, 1e-6);
    }
    // the expansion widens the element's limits by the fade, and only those: a bank split inside stays where it is
    let bank = |velocities| KeyBank {
        keys: (0, 127),
        velocities,
        root: 60,
        transpose: 0,
        looped: None,
        sample: 0,
        tune: 0,
        level: 0,
        pan: 0,
        start: 0,
        end: 0,
    };
    let wd = [WaveformData {
        banks: vec![bank((1, 63)), bank((64, 127))],
        samples: vec![b"sample:1111111111111111111111111111111111111111111111111111111111111111".to_vec()],
    }];
    let v1 = format!(
        "oscairn-sampler-sound/1\nwaveform {}\nelement waveform=1 vel_lo=40 vel_hi=100 vel_xfade=10\n",
        "a".repeat(64)
    );
    let mut a = SoundData::from_text(v1.as_bytes()).unwrap();
    let b = a.expand(&wd).unwrap();
    assert!(
        b.regions.len() == 2
            && b.regions[0].velocities.0 == 30
            && b.regions[0].velocities.1 == 63
            && b.regions[1].velocities.0 == 64
            && b.regions[1].velocities.1 == 110
    );
    a.elements[0][Param::VelLo] = 5;
    a.elements[0][Param::VelHi] = 125; // clipped to 1-127
    let b = a.expand(&wd).unwrap();
    assert!(b.regions.len() == 2 && b.regions[0].velocities.0 == 1 && b.regions[1].velocities.1 == 127);
    a.elements[0][Param::VelXfade] = 0;
    a.elements[0][Param::VelLo] = 40;
    a.elements[0][Param::VelHi] = 100;
    let b = a.expand(&wd).unwrap();
    assert!(b.regions[0].velocities.0 == 40 && b.regions[1].velocities.1 == 100);
}
