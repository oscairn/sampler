// SPDX-License-Identifier: AGPL-3.0-or-later
//! Controller boxes 17-32 and the destinations added later, the small gaps of issue 90.
use oscairn_sample_voice::boxes::{Dest, SPAN};
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::Part;
use oscairn_sample_voice::{laws, measured, SoundData};

use crate::rig::{constant, sine, sine_cents, Rig};

// Controller boxes 17-32 (appended parameters + switches), box destinations 62 (key-on delay) and 69 (PEG depth),
// and part LFO phase offset with reset off.
#[test]
fn sweep_mod_and_boxes() {
    assert!(Dest::of(62) == Some(Dest::KeyOnDelay) && SPAN[Dest::KeyOnDelay as usize] == 128);
    assert!(Dest::of(69) == Some(Dest::PegDepth) && SPAN[Dest::PegDepth as usize] == 64);

    // 1. Boxes 17-32: box17 and box32 are parsed, covered, affect sound, and respect box_sw17 / box_sw32.
    {
        let rms = |part: &str, el: &str, wheel: f32| {
            let txt = format!(
                "oscairn-sampler-sound/0\nsample s\npart {part}\nelement {el}\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n"
            );
            let mut r = Rig::text(&txt, constant(48000, 16384), 48000.0, 48000.0);
            r.engine.set_mod_wheel(0, wheel);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(512);
            let s: f64 = o.iter().step_by(2).map(|&x| f64::from(x) * f64::from(x)).sum();
            (s / 512.0).sqrt()
        };
        let el = "fil_type=18 amp_level=100 ampeg_attack=0";
        let base = rms("", el, 1.0);
        let boosted17 = rms("box17_src=1 box17_dst=60 box17_ratio=32", el, 1.0);
        let muted17 = rms("box17_src=1 box17_dst=60 box17_ratio=32", &format!("{el} box_sw17=0"), 1.0);
        let boosted32 = rms("box32_src=1 box32_dst=60 box32_ratio=32", el, 1.0);
        let muted32 = rms("box32_src=1 box32_dst=60 box32_ratio=32", &format!("{el} box_sw32=0"), 1.0);
        assert!(boosted17 > base * 1.5 && (muted17 - base).abs() < 1e-6);
        assert!(boosted32 > base * 1.5 && (muted32 - base).abs() < 1e-6);
        let mut d = SoundData::from_text(
            b"oscairn-sampler-sound/0\nsample s\npart box20_src=1 box20_dst=377 box20_ratio=16\nelement\nregion element=0 sample=0\n",
        )
        .unwrap();
        let g = gaps(&d);
        assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box20Dst as usize));
        d = SoundData::from_text(
            b"oscairn-sampler-sound/0\nsample s\npart box20_src=1 box20_dst=62 box20_ratio=16\nelement\nregion element=0 sample=0\n",
        )
        .unwrap();
        assert!(gaps(&d).is_empty());
    }

    // 2. Box dest 62 (element key-on delay time): positive box delays onset; wheel 0 leaves immediate onset.
    {
        let first_non_zero = |wheel: f32| {
            let txt = "oscairn-sampler-sound/0\nsample s\n\
                       part box1_src=1 box1_dst=62 box1_ratio=4\n\
                       element fil_type=18 ampeg_attack=0\n\
                       region key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
            let mut r = Rig::text(txt, constant(48000, 16384), 48000.0, 48000.0);
            r.engine.set_mod_wheel(0, wheel);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(16000);
            (0..o.len() / 2).find(|&i| o[2 * i].abs() > 1e-5).map_or(-1, |i| i as i32)
        };
        let (t0, t1) = (first_non_zero(0.0), first_non_zero(1.0));
        assert!((0..16).contains(&t0) && t1 > t0 + 100);
    }

    // 3. Box dest 69 (element PEG depth): matches static pitcheg_depth=32 when box adds +32.
    {
        let hold_cents = |wheel: f32| {
            let txt = "oscairn-sampler-sound/0\nsample s\n\
                       part box1_src=1 box1_dst=69 box1_ratio=32\n\
                       element fil_type=18 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitcheg_depth=0 pitcheg_hold=16 pitcheg_hold_level=160 pitcheg_attack=20\n\
                       region key=0-127 root=60 loop=0-44100 element=0 sample=0\n";
            let mut r = Rig::text(txt, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
            r.engine.set_mod_wheel(0, wheel);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(2048);
            sine_cents(&o, 50, 1000, 441.0, 44100.0)
        };
        near!(hold_cents(0.0), 0.0, 1.0);
        near!(hold_cents(1.0), laws::pitch_level_cents(160, 32), 3.0);
    }

    // 4. Part LFO phase offset (plfo_phase_offset) with reset off: not reported, and +180 deg inverts square LFO phase.
    {
        let txt = "oscairn-sampler-sound/0\nsample s\n\
                   part plfo_keyon_reset=0 plfo_wave=6 plfo_speed=32 plfo_dst1=64 plfo_depth1=64\n\
                   element plfo_phase_offset=0\n\
                   element plfo_phase_offset=3\n\
                   region element=0 sample=0\n\
                   region element=1 sample=0\n";
        let d = SoundData::from_text(txt.as_bytes()).unwrap();
        assert!(gaps(&d).is_empty());
        let sum_window = |offset: i32| {
            let s = format!(
                "oscairn-sampler-sound/0\nsample s\n\
                 part plfo_keyon_reset=0 plfo_wave=6 plfo_speed=16 plfo_dst1=64 plfo_depth1=127\n\
                 element fil_type=18 amp_level=100 ampeg_attack=0 plfo_phase_offset={offset}\n\
                 region key=0-127 root=60 loop=0-48000 element=0 sample=0\n"
            );
            let mut r = Rig::text(&s, constant(48000, 16384), 48000.0, 48000.0);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(2048);
            (2048..o.len()).step_by(2).map(|i| f64::from(o[i]) * f64::from(o[i])).sum::<f64>()
        };
        let (e0, e3) = (sum_window(0), sum_window(3));
        assert!(e0 > e3 * 2.0 || e3 > e0 * 2.0);
    }
}

// Issue #90: key-on delay of a note length at tempo, negative element LFO amplitude ratio,
// micro tuning preset scales 1-12, and pitch bend range -48..+24 (upper and lower).
#[test]
fn issue90_small_gaps() {
    let read = |t: &str| SoundData::from_text(t.as_bytes()).unwrap();

    // 1. Key-on delay of a note length at tempo (keyon_delay_note 5-21)
    {
        for nl in [5, 8, 11, 14, 17, 21] {
            let d = read(&format!(
                "oscairn-sampler-sound/0\nsample s\nelement keyon_delay_note={nl}\nregion element=0 sample=0\n"
            ));
            assert!(gaps(&d).is_empty());
        }
        let onset_of = |note_len: i32, bpm: f64, release_early: bool| {
            let txt = format!(
                "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 keyon_delay_note={note_len}\n\
                 region key=0-127 root=60 loop=0-48000 element=0 sample=0\n"
            );
            let mut r = Rig::text(&txt, constant(48000, 16384), 48000.0, 48000.0);
            r.engine.set_tempo(bpm);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            if release_early {
                r.run(1000);
                r.engine.note_off(0);
            }
            let o = r.run(10000);
            (0..o.len() / 2).find(|&f| o[2 * f].abs() > 1e-4).map_or(-1, |f| f as i32)
        };
        // 16th note (5) = 0.25 beats: 6000 frames at 120 BPM / 48 kHz, 3000 frames at 240 BPM / 48 kHz
        assert!((onset_of(5, 120.0, false) - 6000).abs() <= 2);
        assert!((onset_of(5, 240.0, false) - 3000).abs() <= 2);
        // Releasing before the delay expires cancels the pending layer
        assert!(onset_of(5, 120.0, true) == -1);
    }

    // 2. Negative element LFO amplitude ratio (elfo_amp_ratio < 0 and box dst 65 ratio < 0)
    {
        let d = read("oscairn-sampler-sound/0\nsample s\nelement elfo_amp_ratio=-32\nregion element=0 sample=0\n");
        assert!(gaps(&d).is_empty());
        let d = read("oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=65 box1_ratio=-32\nelement\nregion element=0 sample=0\n");
        assert!(gaps(&d).is_empty());

        let swing_ratio = |snd: &str, knob1: f32, wheel: f32| {
            let mut r = Rig::text(snd, constant(48000, 16384), 48000.0, 48000.0);
            r.engine.set_control(0, 8, knob1);
            r.engine.set_mod_wheel(0, wheel);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(24000); // 0.5 s (> 2 cycles at 4.848 Hz)
            let (mut hi, mut lo) = (0f32, 1e9f32);
            for f in 2000..o.len() / 2 {
                let a = o[2 * f].abs();
                hi = hi.max(a);
                lo = lo.min(a);
            }
            if lo > 1e-6 {
                hi / lo
            } else {
                1e9
            }
        };
        // Standalone negative elfo_amp_ratio gives no amplitude modulation
        let neg_elfo = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0 elfo_amp_ratio=-32\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        assert!(swing_ratio(neg_elfo, 0.5, 1.0) < 1.02);
        // Negative box on dst 65 cancels positive box on dst 65 linearly
        let cancel_box = "oscairn-sampler-sound/0\nsample s\n\
                          part knob1=1023 box1_src=8 box1_dst=65 box1_ratio=32 box2_src=1 box2_dst=65 box2_ratio=-32\n\
                          element fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        assert!(swing_ratio(cancel_box, 1.0, 0.0) > 3.0);
        assert!(swing_ratio(cancel_box, 1.0, 1.0) < 1.02);
    }

    // 3. Micro tuning preset scales 1-12 (user/library tables 13-212 reported)
    {
        for sc in 0..=12 {
            let d = read(&format!("oscairn-sampler-sound/0\nsample s\npart tuning_scale={sc} tuning_root=4\nelement\nregion element=0 sample=0\n"));
            assert!(gaps(&d).is_empty());
        }
        let d = read("oscairn-sampler-sound/0\nsample s\npart tuning_scale=13\nelement\nregion element=0 sample=0\n");
        let g = gaps(&d);
        assert!(g.len() == 1 && g[0].place == Place::Part(Part::TuningScale as usize));

        let micro = measured::micro_tuning_cents;
        assert!((micro(1, 0, 60) - 15.7).abs() < 0.05);
        assert!(micro(1, 0, 69).abs() < 0.01);
        assert!((micro(1, 4, 60) - (-24.9)).abs() < 0.05);
        assert!((micro(6, 5, 66) - 50.0).abs() < 0.01);
        assert!((micro(7, 0, 60) - 600.0).abs() < 0.01);
        assert!((micro(8, 7, 84) - (-1500.0)).abs() < 0.01);
        assert!((micro(9, 4, 61) - (-99.7)).abs() < 0.05);
        assert!((micro(10, 3, 60) - 50.0).abs() < 0.01);
        assert!(micro(10, 3, 69).abs() < 0.01);
        assert!((micro(12, 9, 63) - (-50.0)).abs() < 0.01);
        assert!(micro(13, 0, 62).abs() < 0.01);

        let measure_hz = |snd: &str, bend: f32| {
            let mut r = Rig::text(snd, sine(48000, 440.0, 48000.0, 16384.0), 48000.0, 48000.0);
            r.engine.set_pitch_bend(0, bend);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(12000);
            let crossings: Vec<usize> = (1000..11000).filter(|&f| o[2 * (f - 1)] <= 0.0 && o[2 * f] > 0.0).collect();
            match (crossings.first(), crossings.last()) {
                (Some(&first), Some(&last)) if crossings.len() > 2 => {
                    48000.0 * (crossings.len() - 1) as f64 / (last - first) as f64
                }
                _ => 0.0,
            }
        };
        let base_hz = measure_hz(
            "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
            0.0,
        );
        // Scale 7 (1/4 tone) at key 60 shifts +600 cents (sqrt(2) * baseHz)
        let qtone_hz = measure_hz(
            "oscairn-sampler-sound/0\nsample s\npart tuning_scale=7\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n",
            0.0,
        );
        assert!((1200.0 * (qtone_hz / base_hz).log2() - 600.0).abs() < 2.0);
        // Drum kit ignores micro tuning
        let kit_snd = format!(
            "oscairn-sampler-sound/1\nsample sample:{}\npart drum_kit=1 tuning_scale=7\nelement key_lo=60 key_hi=60 fil_type=18 ampeg_attack=0\nregion key=60-60 root=60 loop=0-48000 element=0 sample=0\n",
            "b".repeat(64)
        );
        let kit_hz = measure_hz(&kit_snd, 0.0);
        assert!((1200.0 * (kit_hz / base_hz).log2()).abs() < 2.0);

        // 4. Pitch bend range -48..+24 (positive bend_down bends up; negative bend_up bends down)
        let d = read(
            "oscairn-sampler-sound/0\nsample s\npart bend_up=-12 bend_down=12\nelement\nregion element=0 sample=0\n",
        );
        assert!(gaps(&d).is_empty());
        let inv_bend = "oscairn-sampler-sound/0\nsample s\npart bend_up=-12 bend_down=12\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
        let down_hz = measure_hz(inv_bend, -1.0);
        let up_hz = measure_hz(inv_bend, 1.0);
        assert!((1200.0 * (down_hz / base_hz).log2() - 1200.0).abs() < 2.0);
        assert!((1200.0 * (up_hz / base_hz).log2() - (-1200.0)).abs() < 2.0);
    }
}
