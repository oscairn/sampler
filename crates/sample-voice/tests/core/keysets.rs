// SPDX-License-Identifier: AGPL-3.0-or-later
//! The element pan switch, key controller sets and the pitch and filter envelope time destinations.
use oscairn_sample_voice::boxes::{Dest, SPAN};
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::Part;
use oscairn_sample_voice::SoundData;

use crate::rig::{constant, sine, Rig};

fn read(t: &str) -> SoundData {
    SoundData::from_text(t.as_bytes()).unwrap()
}

#[test]
fn element_pan_switch() {
    let d =
        read("oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement amp_pan=127\nregion element=0 sample=0\n");
    assert!(gaps(&d).is_empty());

    let measure_lr = |snd: &str, key: i32| {
        let mut r = Rig::text(snd, constant(48000, 16384), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, key, 1.0);
        let o = r.run(2048);
        (o[2 * 1024].abs(), o[2 * 1024 + 1].abs())
    };
    // Default (el_pan_sw=1): amp_pan=127 pans hard right
    let (on_l, on_r) = measure_lr(
        "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 amp_pan=127\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
        60,
    );
    assert!(on_r > 0.05 && on_l < 0.01 * on_r);
    // el_pan_sw=0: ignores amp_pan, pan_random, pan_alternate, pan_scaling -> centred
    let (off_l, off_r) = measure_lr(
        "oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement fil_type=18 ampeg_attack=0 amp_pan=127 pan_random=64 pan_alternate=63 pan_scaling=63\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
        84,
    );
    assert!(off_l > 0.05 && (off_l - off_r).abs() < 1e-4 * off_l);
    // el_pan_sw=0 still preserves key-bank (region) pan
    let (bank_l, bank_r) = measure_lr(
        "oscairn-sampler-sound/0\nsample s\npart el_pan_sw=0\nelement fil_type=18 ampeg_attack=0 amp_pan=127\nregion key=0-127 root=60 pan=-100 loop=0-48000 element=0 sample=0\n",
        60,
    );
    assert!(bank_l > 0.05 && bank_r < 0.01 * bank_l);
}

/// Hz of a 48 kHz sine from its rising zero crossings in frames [from, to).
fn measure_hz(o: &[f32], from: usize, to: usize) -> f64 {
    let crossings: Vec<usize> = (from..to).filter(|&f| o[2 * (f - 1)] <= 0.0 && o[2 * f] > 0.0).collect();
    match (crossings.first(), crossings.last()) {
        (Some(&first), Some(&last)) if crossings.len() > 2 => {
            48000.0 * (crossings.len() - 1) as f64 / (last - first) as f64
        }
        _ => 0.0,
    }
}

#[test]
fn key_controller_sets() {
    // 1. Coverage: all 11 key controller destinations (1-11) are covered; another engine's (12) and unmeasured curves are reported
    for dst in 1..=11 {
        let d = read(&format!("oscairn-sampler-sound/0\nsample s\npart key_box1_dst={dst} key_box1_ratio=32\nelement\nregion element=0 sample=0\n"));
        assert!(gaps(&d).is_empty());
    }
    let d = read("oscairn-sampler-sound/0\nsample s\npart key_box1_dst=12 key_box1_ratio=32\nelement\nregion element=0 sample=0\n");
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::KeyBox1Dst as usize));
    let d = read("oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=32 key_box1_bank=1\nelement\nregion element=0 sample=0\n");
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::KeyBox1Curve as usize));

    let cents = |o: &[f32]| 1200.0 * (measure_hz(o, 1024, 7168) / 440.0).log2();

    // 2. Part Pitch (dest 1, ratio +16): poly AT 0, 1, 32, 64, 96, 127 -> 0, +16, +512, +1024, +1544, +2048 cents;
    //    channel pressure (set_pressure) must not drive key controller sets
    {
        let snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=16\n\
                   element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let pa_vals = [0, 1, 32, 64, 96, 127];
        let expected = [0.0, 16.0, 512.0, 1024.0, 1544.0, 2048.0];
        let mut r = Rig::text(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(1024);
        for k in 0..6 {
            r.engine.set_key_pressure(0, 60, pa_vals[k] as f32 / 127.0);
            let o = r.run(8192);
            assert!((cents(&o) - expected[k]).abs() < 2.0);
        }
        // Reset poly AT to 0, raise channel pressure to 1.0 -> must stay at 0 cents
        r.engine.set_key_pressure(0, 60, 0.0);
        r.engine.set_pressure(0, 1.0);
        let o = r.run(8192);
        assert!(cents(&o).abs() < 2.0);
    }

    // 3. Bipolar polarity (dest 1, ratio +8, pol=1): -512, 0, +512 cents at 0, 64, 127
    {
        let snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=1 key_box1_ratio=8 key_box1_pol=1\n\
                   element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let pa_vals = [0, 64, 127];
        let expected = [-512.0, 0.0, 512.0];
        for k in 0..3 {
            r.engine.set_key_pressure(0, 60, pa_vals[k] as f32 / 127.0);
            let o = r.run(8192);
            assert!((cents(&o) - expected[k]).abs() < 2.0);
        }
    }

    // 4. Per-key isolation (notes 60 and 72) + per-element switch (key_box_sw1=0 suppresses element dest 2)
    {
        let snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=2 key_box1_ratio=-64\n\
                   element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(snd, constant(48000, 16384), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.engine.note_on(1, 0, 0, 72, 1.0);
        let o0 = r.run(1024);
        let both = o0[2 * 512].abs();
        // Mute only key 60 via poly AT -> level drops by half (key 72 untouched)
        r.engine.set_key_pressure(0, 60, 1.0);
        let o1 = r.run(1024);
        let one = o1[2 * 512].abs();
        assert!(both > 0.1 && (one / both - 0.5).abs() < 0.02);
        // Reset on note-on: re-trigger slot 0 on key 60 -> pressure resets to 0, both full again
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o2 = r.run(1024);
        assert!((o2[2 * 512].abs() / both - 1.0).abs() < 0.02);
    }
    {
        // key_box_sw1=0 suppresses per-element destination (dest 2 Element Level)
        let snd = "oscairn-sampler-sound/0\nsample s\npart key_box1_dst=2 key_box1_ratio=-64\n\
                   element fil_type=18 ampeg_attack=0 key_box_sw1=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(snd, constant(48000, 16384), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o0 = r.run(1024);
        r.engine.set_key_pressure(0, 60, 1.0);
        let o1 = r.run(1024);
        assert!(o0[2 * 512].abs() > 0.05 && (o1[2 * 512] - o0[2 * 512]).abs() < 1e-4);
    }

    // 5. Element Pan (dest 3), Element Fine Tune (dest 8), Element Cutoff (dest 9), stacking (key_box1 + key_box2 + box1)
    {
        let pan_snd = "oscairn-sampler-sound/0\nsample s\npart key_box2_dst=3 key_box2_ratio=63\n\
                       element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(pan_snd, constant(48000, 16384), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o0 = r.run(1024);
        assert!((o0[2 * 512] - o0[2 * 512 + 1]).abs() < 1e-4);
        r.engine.set_key_pressure(0, 60, 1.0);
        let o1 = r.run(1024);
        assert!(o1[2 * 512 + 1].abs() > 0.05 && o1[2 * 512].abs() < 0.01 * o1[2 * 512 + 1].abs());
    }
    {
        // Stacking: key_box1 (dest 8, +32 -> +50c) + key_box3 (dest 8, +32 -> +50c) = +100c at full pressure
        // (box1_dst=68 on mod wheel +16 adds +25c -> +125c clamped to +100c span)
        let fine_snd = "oscairn-sampler-sound/0\nsample s\n\
                        part key_box1_dst=8 key_box1_ratio=32 key_box3_dst=8 key_box3_ratio=32\n\
                        element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(fine_snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.engine.set_key_pressure(0, 60, 1.0);
        let o = r.run(8192);
        assert!((cents(&o) - 100.0).abs() < 2.0);
    }
    {
        // Element Cutoff (dest 9, ratio -64) attenuates a 4 kHz sine through LPF24 when pressed
        let cut_snd = "oscairn-sampler-sound/0\nsample s\npart key_box4_dst=9 key_box4_ratio=-64\n\
                       element fil_type=0 fil_cutoff=1023 fil_resonance=0 ampeg_attack=0\n\
                       region key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let mut r = Rig::text(cut_snd, sine(48000, 4000.0, 48000.0, 16384.0), 48000.0, 48000.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o0 = r.run(4096);
        let p0 = (2048..4096).fold(0f32, |p, f| p.max(o0[2 * f].abs()));
        r.engine.set_key_pressure(0, 60, 1.0);
        let o1 = r.run(4096);
        let p1 = (2048..4096).fold(0f32, |p, f| p.max(o1[2 * f].abs()));
        assert!(p0 > 0.05 && p1 < 0.05 * p0);
    }
}

#[test]
fn peg_feg_time_box_dests() {
    // 1. Mapping and spans for PEG time destinations (70-74) and FEG hold time (80)
    for (n, dest) in [
        (70, Dest::PegHold),
        (71, Dest::PegAttack),
        (72, Dest::PegDecay1),
        (73, Dest::PegDecay2),
        (74, Dest::PegRelease),
        (80, Dest::FegHold),
    ] {
        assert!(Dest::of(n) == Some(dest) && SPAN[dest as usize] == 128);
    }

    // 2. Coverage: 70-74 and 80 clear gaps(); host-owned VCM Rotary (377-392) and
    //    host-owned Part LFO insertion effect destinations (0, 32, 41) remain reported;
    //    all 6 synth-internal Part LFO destinations (64-69) clear gaps() on slots 1-3.
    for dst in [70, 71, 72, 73, 74, 80] {
        let d = read(&format!("oscairn-sampler-sound/0\nsample s\npart box1_dst={dst} box1_ratio=32\nelement\nregion element=0 sample=0\n"));
        assert!(gaps(&d).is_empty());
    }
    for dst in [377, 378, 379, 381, 392] {
        let d = read(&format!("oscairn-sampler-sound/0\nsample s\npart box1_dst={dst} box1_ratio=32\nelement\nregion element=0 sample=0\n"));
        let g = gaps(&d);
        assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box1Dst as usize));
    }
    for slot in 1..=3 {
        for dst in 64..=69 {
            let d = read(&format!(
                "oscairn-sampler-sound/0\nsample s\npart plfo_dst{slot}={dst} plfo_depth{slot}=32\nelement\nregion element=0 sample=0\n"
            ));
            assert!(gaps(&d).is_empty());
        }
        for dst in [0, 32, 41] {
            let d = read(&format!(
                "oscairn-sampler-sound/0\nsample s\npart plfo_dst{slot}={dst} plfo_depth{slot}=32\nelement\nregion element=0 sample=0\n"
            ));
            let g = gaps(&d);
            assert!(g.len() == 1 && g[0].place == Place::Part(Part::LfoDst1 as usize + 2 * (slot - 1)));
        }
    }

    let max_diff = |a: &[f32], b: &[f32]| a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()));

    // 3. Playback equivalence: each note-on PEG time box (70-73) at base 32, ratio +32, wheel 64 (+32 -> 64)
    //    matches static 64 sample-for-sample and differs from static 32.
    let tone = sine(48000, 440.0, 48000.0, 16384.0);
    let peg_cases = [
        (70, "pitcheg_hold", "pitcheg_attack=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=192 pitcheg_attack_level=128 pitcheg_decay1_level=128 pitcheg_decay2_level=128 pitcheg_release_level=128"),
        (71, "pitcheg_attack", "pitcheg_hold=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=128 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=192 pitcheg_release_level=192"),
        (72, "pitcheg_decay1", "pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay2=0 pitcheg_release=0 pitcheg_hold_level=128 pitcheg_attack_level=192 pitcheg_decay1_level=128 pitcheg_decay2_level=128 pitcheg_release_level=128"),
        (73, "pitcheg_decay2", "pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay1=0 pitcheg_release=0 pitcheg_hold_level=192 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=128 pitcheg_release_level=128"),
    ];
    let tail = "\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
    for (dst, param, rest) in peg_cases {
        let s32 = format!("oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 {param}=32 {rest}{tail}");
        let s64 = format!("oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 {param}=64 {rest}{tail}");
        let bx = format!(
            "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst={dst} box1_ratio=32\nelement fil_type=18 ampeg_attack=0 pitcheg_depth=32 {param}=32 {rest}{tail}"
        );
        let mut r32 = Rig::text(&s32, tone.clone(), 48000.0, 48000.0);
        let mut r64 = Rig::text(&s64, tone.clone(), 48000.0, 48000.0);
        let mut rbx = Rig::text(&bx, tone.clone(), 48000.0, 48000.0);
        rbx.engine.set_mod_wheel(0, 64.0 / 127.0);
        for r in [&mut r32, &mut r64, &mut rbx] {
            r.engine.note_on(0, 0, 0, 60, 1.0);
        }
        let (o32, o64, obx) = (r32.run(16384), r64.run(16384), rbx.run(16384));
        assert!(max_diff(&obx, &o64) < 1e-6);
        assert!(max_diff(&obx, &o32) > 0.05);
    }

    // 4. Destination 74 (PEG Release Time): read at note-off (wheel moved from 0 to 64 while note holds -> matches static 64)
    {
        let rest = "pitcheg_depth=32 pitcheg_hold=0 pitcheg_attack=0 pitcheg_decay1=0 pitcheg_decay2=0 pitcheg_hold_level=192 pitcheg_attack_level=192 pitcheg_decay1_level=192 pitcheg_decay2_level=192 pitcheg_release_level=128";
        let s32 = format!("oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=32 {rest}{tail}");
        let s64 = format!("oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=64 {rest}{tail}");
        let bx = format!(
            "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=74 box1_ratio=32\nelement fil_type=18 ampeg_attack=0 ampeg_release=105 pitcheg_release=32 {rest}{tail}"
        );
        let mut r32 = Rig::text(&s32, tone.clone(), 48000.0, 48000.0);
        let mut r64 = Rig::text(&s64, tone.clone(), 48000.0, 48000.0);
        let mut rbx = Rig::text(&bx, tone.clone(), 48000.0, 48000.0);
        rbx.engine.set_mod_wheel(0, 0.0); // wheel at 0 on note-on
        for r in [&mut r32, &mut r64, &mut rbx] {
            r.engine.note_on(0, 0, 0, 60, 1.0);
        }
        r32.run(2048);
        r64.run(2048);
        rbx.run(2048);
        rbx.engine.set_mod_wheel(0, 64.0 / 127.0); // raise wheel before note-off
        for r in [&mut r32, &mut r64, &mut rbx] {
            r.engine.note_off(0);
        }
        let (o32, o64, obx) = (r32.run(16384), r64.run(16384), rbx.run(16384));
        assert!(max_diff(&obx, &o64) < 1e-6);
        assert!(max_diff(&obx, &o32) > 0.05);
    }

    // 5. Destination 80 (FEG Hold Time): base 32, ratio +32, wheel 64 (+32 -> 64) matches static 64
    {
        let saw: Vec<i16> =
            (0..48000).map(|i| ((f64::from((i * 220) % 48000) / 24000.0 - 1.0) * 16384.0) as i16).collect();
        let rest = "fil_type=0 fil_cutoff=200 fil_resonance=0 fileg_depth=63 fileg_attack=0 fileg_decay1=0 fileg_decay2=0 fileg_release=0 fileg_hold_level=255 fileg_attack_level=0 fileg_decay1_level=0 fileg_decay2_level=0 fileg_release_level=0";
        let s32 = format!("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 fileg_hold=32 {rest}{tail}");
        let s64 = format!("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 fileg_hold=64 {rest}{tail}");
        let bx = format!("oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=80 box1_ratio=32\nelement ampeg_attack=0 fileg_hold=32 {rest}{tail}");
        let mut r32 = Rig::text(&s32, saw.clone(), 48000.0, 48000.0);
        let mut r64 = Rig::text(&s64, saw.clone(), 48000.0, 48000.0);
        let mut rbx = Rig::text(&bx, saw, 48000.0, 48000.0);
        rbx.engine.set_mod_wheel(0, 64.0 / 127.0);
        for r in [&mut r32, &mut r64, &mut rbx] {
            r.engine.note_on(0, 0, 0, 60, 1.0);
        }
        let (o32, o64, obx) = (r32.run(16384), r64.run(16384), rbx.run(16384));
        assert!(max_diff(&obx, &o64) < 1e-6);
        assert!(max_diff(&obx, &o32) > 0.01);
    }
}

/// The costliest note is every region one key and velocity (1, 7, .. 127) starts, summed (#30: counted region by
/// region, against the cell by cell count it replaced).
#[test]
fn note_cost_is_the_most_regions_one_note_starts() {
    use oscairn_sample_voice::playback::view::{GUARD_POST, GUARD_PRE};
    use oscairn_sample_voice::playback::SampleView;
    use oscairn_sample_voice::Compiled;
    use std::sync::Arc;
    let d = vec![0; (GUARD_PRE + 100 + GUARD_POST) as usize];
    let view = SampleView::new(Arc::new(d), 100, 100, 1, 48000.0).unwrap();
    let cost = |text: &str| {
        let s = read(text);
        Compiled::new(&s, vec![view.clone(); s.regions.len()]).unwrap().note_cost
    };
    let head = "oscairn-sampler-sound/0\nsample a.osp\nelement\n";
    let one = cost(&format!("{head}region key=0-127 root=60 element=0 sample=0\n"));
    assert!(one > 0.0);
    let mut seed = 12345u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for _ in 0..20 {
        let regions: Vec<[u32; 4]> = (0..60)
            .map(|_| {
                let (k, v) = (next(128), 1 + next(127));
                [k, k + next(128 - k), v, v + next(128 - v)]
            })
            .collect();
        let mut text = head.to_string();
        for [k0, k1, v0, v1] in &regions {
            text += &format!("region key={k0}-{k1} vel={v0}-{v1} root=60 element=0 sample=0\n");
        }
        let most = (0..128)
            .flat_map(|key| (1..128).step_by(6).map(move |vel| (key, vel)))
            .map(|(key, vel)| {
                regions.iter().filter(|r| (r[0]..=r[1]).contains(&key) && (r[2]..=r[3]).contains(&vel)).count()
            })
            .max()
            .unwrap();
        assert_eq!(cost(&text), most as f64 * one);
    }
}
