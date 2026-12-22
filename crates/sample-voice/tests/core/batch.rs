// SPDX-License-Identifier: AGPL-3.0-or-later
//! Laws and modulation destinations added in batches: scalar laws, filter types 11-20 and the part LFO's destinations.
use std::f64::consts::PI;

use oscairn_sample_voice::boxes::{Dest, SPAN};
use oscairn_sample_voice::coverage::gaps;
use oscairn_sample_voice::{lfo, measured, PartOffset, SoundData, POOL_VOICES};

use crate::rig::{constant, sine, Rig};

// Batch 1 laws (#69, #6, #16, #58, #18): filter type 21 + EQ, scaling pan, detune, fine key follow,
// part LFO random speed & pan ratio, part offset parameters, full-pool voice stealing, key-off level.
#[test]
fn batch1_laws() {
    // 1. Measured scalar laws
    assert!(measured::detune_cents(0) == 0.0);
    assert!(measured::detune_cents(-128) == -50.0);
    assert!(measured::detune_cents(127) == 50.0);
    assert!(measured::detune_cents(126) == 49.0);
    assert!(measured::detune_cents(64) == 25.0);
    assert!(measured::detune_cents(50) == 19.0);
    assert!(measured::detune_cents(32) == 12.0);
    assert!(measured::detune_cents(10) == 3.0);
    assert!(measured::scaling_pan_steps(0, 24) == 0);
    assert!(measured::scaling_pan_steps(63, 60) == 0);
    assert!(measured::scaling_pan_steps(63, 48) == -24);
    assert!(measured::scaling_pan_steps(-64, 48) == 24);
    assert!(measured::scaling_pan_steps(32, 96) == 32);
    assert!(measured::fine_key_follow_cents(0, 63, 96) == 0.0);
    assert!(measured::fine_key_follow_cents(63, 0, 96) == 0.0);
    assert!(measured::fine_key_follow_cents(63, 63, 72) == 18.0);
    assert!(measured::fine_key_follow_cents(63, 63, 96) == 55.0);
    assert!(measured::fine_key_follow_cents(63, -64, 96) == -55.0);

    // 2. Filter type 21 + element EQ (gaps clean, and EQ actually shapes audio)
    let t21_flat = "oscairn-sampler-sound/0\nsample s\nelement fil_type=21 eq_type=1 eq_q=16 eq_freq1=140 eq_gain1=64\nregion key=0-127 root=60 element=0 sample=0\n";
    let t21_boost = "oscairn-sampler-sound/0\nsample s\nelement fil_type=21 eq_type=1 eq_q=16 eq_freq1=140 eq_gain1=96\nregion key=0-127 root=60 element=0 sample=0\n";
    let mut d = SoundData::from_text(t21_boost.as_bytes()).unwrap();
    assert!(gaps(&d).is_empty());
    let mut rf = Rig::text(t21_flat, sine(4800, 1000.0, 48000.0, 8192.0), 48000.0, 48000.0);
    let mut rb = Rig::text(t21_boost, sine(4800, 1000.0, 48000.0, 8192.0), 48000.0, 48000.0);
    rf.engine.note_on(0, 0, 0, 72, 1.0);
    rb.engine.note_on(0, 0, 0, 72, 1.0);
    let (of, ob) = (rf.run(2400), rb.run(2400));
    let (mut ef, mut eb) = (0f64, 0f64);
    for i in 400..2400 {
        ef += f64::from(of[i] * of[i]);
        eb += f64::from(ob[i] * ob[i]);
    }
    assert!(eb > ef * 1.1);

    // 3. Part LFO random speed + pan ratio (gaps clean, finite output)
    let plfo_rnd = "oscairn-sampler-sound/0\nsample s\npart plfo_wave=6 plfo_speed=48 plfo_dst1=68 plfo_depth1=64 plfo_random_speed=64\n\
                    element fil_type=18 plfo_ratio1=32\nregion key=0-127 root=60 element=0 sample=0\n";
    d = SoundData::from_text(plfo_rnd.as_bytes()).unwrap();
    assert!(gaps(&d).is_empty());
    let mut rl = Rig::text(plfo_rnd, sine(48000, 440.0, 48000.0, 8192.0), 48000.0, 48000.0);
    rl.engine.note_on(0, 0, 0, 60, 1.0);
    for x in rl.run(8192) {
        assert!(x.is_finite());
    }

    // 4. Part offsets (live cutoff and AEG sustain)
    let filt_snd = "oscairn-sampler-sound/0\nsample s\nelement fil_type=0 fil_cutoff=400 fileg_depth=0 ampeg_attack=0 ampeg_decay1=0 ampeg_decay1_level=80 ampeg_decay2=0 ampeg_decay2_level=80\n\
                    region key=0-127 root=60 element=0 sample=0\n";
    let mut ra = Rig::text(filt_snd, sine(16384, 2000.0, 48000.0, 8192.0), 48000.0, 48000.0);
    let mut rc = Rig::text(filt_snd, sine(16384, 2000.0, 48000.0, 8192.0), 48000.0, 48000.0);
    ra.engine.note_on(0, 0, 0, 60, 1.0);
    rc.engine.note_on(0, 0, 0, 60, 1.0);
    ra.run(512);
    rc.run(512);
    rc.engine.set_part_offset(0, PartOffset::Cutoff, 40);
    let (oa, oc) = (ra.run(1024), rc.run(1024));
    let (mut ea, mut ec) = (0f64, 0f64);
    for i in 256..1024 {
        ea += f64::from(oa[i] * oa[i]);
        ec += f64::from(oc[i] * oc[i]);
    }
    assert!(ec > ea * 2.0);
    rc.engine.set_part_offset(0, PartOffset::Sustain, -20);
    let os = rc.run(1024);
    let es: f64 = (256..1024).map(|i| f64::from(os[i] * os[i])).sum();
    assert!(es < ec * 0.5);

    // 5. Full-pool voice stealing (#58): steals releasing layer before active, newest note sounds
    let mut pool_snd = String::from("oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=100\n");
    let per_note = POOL_VOICES / 32; // 4 layers per note -> 32 notes fill 128
    for _ in 0..per_note {
        pool_snd += "region key=0-127 root=60 element=0 sample=0\n";
    }
    let mut rp = Rig::text(&pool_snd, constant(48000, 16384), 48000.0, 48000.0);
    for v in 0..32 {
        rp.engine.note_on(v, 0, 0, 60, 1.0);
    }
    rp.run(128);
    assert!(rp.engine.element_voices() as usize == POOL_VOICES);
    rp.engine.note_off(5); // mark slot 5 releasing
    rp.run(128);
    rp.engine.note_on(32, 0, 0, 72, 1.0); // must steal slot 5's releasing layers, keeping slot 32 alive
    assert!(rp.engine.element_voices() as usize == POOL_VOICES);
    assert!(rp.engine.counters().skipped_notes() as usize == per_note);
    assert!(rp.engine.voice(32).sounding);
    assert!(!rp.engine.voice(5).sounding);
    assert!(rp.engine.voice(0).sounding); // active slot 0 was NOT stolen
    for x in rp.run(256) {
        assert!(x.is_finite());
    }

    // 6. Key-off element level (#18): matches normal element level at same amp_level
    let ko_norm = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 amp_level=100 element_number=1\nregion key=0-127 root=60 element=0 sample=0\n";
    let ko_trig = "oscairn-sampler-sound/0\nsample s\nelement fil_type=18 amp_level=100 element_number=1 xa_control=2\nregion key=0-127 root=60 element=0 sample=0\n";
    let mut rkn = Rig::text(ko_norm, constant(48000, 16384), 48000.0, 48000.0);
    let mut rkt = Rig::text(ko_trig, constant(48000, 16384), 48000.0, 48000.0);
    rkn.engine.note_on(0, 0, 0, 60, 1.0);
    let okn = rkn.run(1024);
    rkt.engine.note_on(0, 0, 0, 60, 1.0);
    rkt.run(256);
    rkt.engine.note_off(0);
    let okt = rkt.run(1024);
    assert!((okn[512] - okt[512]).abs() < 1e-4);
}

#[test]
fn batch2_filters() {
    let tone_rms = |ty: i32, cutoff: i32, res: i32, dist: i32, hz: f64, sr: f64| {
        let n = (sr * 0.25) as usize;
        let s: Vec<i16> = (0..n).map(|i| (16000.0 * (2.0 * PI * hz * i as f64 / sr).sin()).round() as i16).collect();
        let txt = format!(
            "oscairn-sampler-sound/0\nsample s\nelement fil_type={ty} fil_cutoff={cutoff} fil_resonance={res} fil_distance={dist} fil_keyfollow=64 fileg_depth=0 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n"
        );
        let mut r = Rig::text(&txt, s, sr as f32, sr);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(n);
        let a = n / 2;
        let mut sum = 0f64;
        for &x in &o[a..n] {
            assert!(x.is_finite());
            sum += f64::from(x) * f64::from(x);
        }
        (sum / (n - a) as f64).sqrt()
    };
    let rms = |ty, cutoff, res, dist, hz| tone_rms(ty, cutoff, res, dist, hz, 44100.0);
    // Type 9 is exact bypass thru (matches type 18)
    assert!((rms(9, 256, 64, 0, 440.0) - rms(18, 256, 64, 0, 440.0)).abs() < 1e-6);
    // Type 11 (single BPF) is half the amplitude of type 16 (dual BPF) at distance 0
    let b1 = rms(11, 512, 0, 0, 445.9);
    let b2 = rms(16, 512, 0, 0, 445.9);
    assert!(b1 > 0.0 && (b2 / b1 - 2.0).abs() < 0.02);
    // Type 12 (BEF12) cuts deeper than type 13 (BEF6) on the skirt (334 Hz), and both null at cutoff (445.9 Hz)
    let n1 = rms(13, 512, 0, 0, 445.9);
    let n2 = rms(12, 512, 0, 0, 445.9);
    let n_pass = rms(13, 512, 0, 0, 4000.0);
    assert!(n1 < n_pass * 0.01 && n2 < n_pass * 0.01);
    assert!(rms(12, 512, 0, 0, 334.0) < rms(13, 512, 0, 0, 334.0) * 0.6);
    // Type 16 with distance +32 (+2400 cents -> ~1784 Hz) boosts 1784 Hz relative to distance 0
    assert!(rms(16, 512, 32, 32, 1784.0) > rms(16, 512, 32, 0, 1784.0) * 1.8);
    // Type 14 (DualLPF) at distance +32 boosts 1784 Hz; type 15 (DualHPF) at distance -32 boosts 111 Hz
    assert!(rms(14, 512, 32, 32, 1784.0) > rms(14, 512, 32, 0, 1784.0) * 3.0);
    assert!(rms(15, 512, 32, -32, 111.0) > rms(15, 512, 32, 0, 111.0) * 3.0);
    // Type 17 (DualBEF) at distance 0 matches type 12; at distance +32 notches 1784 Hz too
    assert!((rms(17, 512, 0, 0, 445.9) - n2).abs() < 1e-5);
    assert!(rms(17, 512, 32, 32, 1784.0) < rms(17, 512, 32, 0, 1784.0) * 0.2);
    // Types 19 and 20 (LPF12+BPF6) match each other and pass DC/low + shifted band
    assert!((rms(19, 512, 0, 0, 445.9) - rms(20, 512, 0, 0, 445.9)).abs() < 1e-6);
    assert!(rms(19, 512, 32, 32, 1784.0) > rms(19, 512, 32, 0, 1784.0) * 2.0);
    // 96 kHz stability across all newly added types
    for ft in [11, 12, 13, 14, 15, 16, 17, 19, 20] {
        let v = tone_rms(ft, 512, 64, 16, 445.9, 96000.0);
        assert!(v.is_finite() && v < 64.0);
    }
}

#[test]
fn batch2_mod() {
    // 1. Law values
    assert!(lfo::Dest::of(67) == Some(lfo::Dest::Resonance));
    assert!(lfo::Dest::of(69) == Some(lfo::Dest::ElementSpeed));
    assert!(lfo::Dest::of(0).is_none()); // host-owned insertion FX
    assert!((lfo::Dest::Resonance.depth(32) - 16.0).abs() < 1e-5);
    assert!((lfo::Dest::ElementSpeed.depth(64) - 64.0).abs() < 1e-5);
    assert!(lfo::element_hz(4.848, -64.0) == 0.0);
    assert!((lfo::element_hz(4.848, 0.0) - 4.848).abs() < 1e-5);
    assert!(lfo::element_hz(4.848, 63.0) > 20.0);
    assert!(Dest::of(54) == Some(Dest::PartPitch) && SPAN[Dest::PartPitch as usize] == 8192);
    assert!(Dest::of(56) == Some(Dest::LfoSpeed) && SPAN[Dest::LfoSpeed as usize] == 64);
    assert!(Dest::of(61) == Some(Dest::Pan) && SPAN[Dest::Pan as usize] == 128);
    assert!(Dest::of(63) == Some(Dest::ElfoSpeed) && SPAN[Dest::ElfoSpeed as usize] == 128);
    assert!(Dest::of(66) == Some(Dest::ElfoFilter) && SPAN[Dest::ElfoFilter as usize] == 128);

    // 2. Box 61 (Element Pan) moves stereo balance live
    let pan_snd = "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=61 box1_ratio=127\nelement fil_type=18 amp_pan=64 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let mut rpan = Rig::text(pan_snd, constant(48000, 16384), 48000.0, 48000.0);
    rpan.engine.note_on(0, 0, 0, 60, 1.0);
    rpan.engine.set_mod_wheel(0, 1.0);
    let (mut l, mut r) = (vec![0f32; 512], vec![0f32; 512]);
    rpan.engine.render(&mut l, &mut r, 0);
    assert!(r[400] > 0.05 && l[400] < r[400] * 0.01);

    // 3. Box 53 (Mono/Poly) switches poly -> mono on negative ratio
    let mp_snd = "oscairn-sampler-sound/0\nsample s\npart mono=0 box1_src=1 box1_dst=53 box1_ratio=-64\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let mut rmp = Rig::text(mp_snd, constant(48000, 16384), 48000.0, 48000.0);
    rmp.engine.set_mod_wheel(0, 1.0);
    rmp.engine.note_on(0, 0, 0, 60, 1.0);
    rmp.run(256);
    rmp.engine.note_on(1, 0, 0, 67, 1.0);
    rmp.run(1024);
    assert!(rmp.engine.voice(0).level < 1e-4 && rmp.engine.voice(1).sounding);

    // 4. Box 54 (Part Pitch) shifts pitch by ~2016 cents at ratio +63, wheel 32/127
    let tone: Vec<i16> =
        (0..48000).map(|i| (16000.0 * (2.0 * PI * 261.6256 * f64::from(i) / 48000.0).sin()).round() as i16).collect();
    let pp_snd = "oscairn-sampler-sound/0\nsample s\npart box1_src=1 box1_dst=54 box1_ratio=63\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 loop=0-48000 element=0 sample=0\n";
    let mut rpp = Rig::text(pp_snd, tone, 48000.0, 48000.0);
    rpp.engine.set_mod_wheel(0, 32.0 / 127.0);
    rpp.engine.note_on(0, 0, 0, 60, 1.0);
    let opp = rpp.run(8192);
    let zc = (2000..6800).step_by(2).filter(|&i| opp[i] <= 0.0 && opp[i + 2] > 0.0).count();
    let hz = zc as f64 * 20.0; // 2400 stereo frames = 0.05s window
    let cents = 1200.0 * (hz / 261.6256).log2();
    assert!((cents - 2016.0).abs() < 35.0);

    // 5. Part LFO destination 67 (Resonance) with depth ratio 0 is inert vs ratio 127
    let plfo_res_swing = |ratio: i32| {
        let txt = format!(
            "oscairn-sampler-sound/0\nsample s\npart plfo_wave=6 plfo_speed=40 plfo_dst1=67 plfo_depth1=32\nelement fil_type=0 fil_cutoff=512 fil_resonance=32 fil_keyfollow=64 fileg_depth=0 plfo_ratio1={ratio} amp_level=60 ampeg_attack=0\nregion key=0-127 root=69 loop=0-44100 element=0 sample=0\n"
        );
        let s440: Vec<i16> =
            (0..44100).map(|i| (16000.0 * (2.0 * PI * 440.0 * f64::from(i) / 44100.0).sin()).round() as i16).collect();
        let mut r = Rig::text(&txt, s440, 44100.0, 44100.0);
        r.engine.note_on(0, 0, 0, 69, 1.0);
        let o = r.run(44100);
        let (mut lo, mut hi) = (1e9f64, 0f64);
        for i in (8000..44100 - 2000).step_by(2000) {
            let e: f64 = (0..2000).map(|k| f64::from(o[i + k]) * f64::from(o[i + k])).sum();
            let e = (e / 2000.0).sqrt();
            lo = lo.min(e);
            hi = hi.max(e);
        }
        hi / lo.max(1e-9)
    };
    assert!(plfo_res_swing(0) < 1.05);
    assert!(plfo_res_swing(127) > 6.0);
    assert!(plfo_res_swing(64) > 2.0 && plfo_res_swing(64) < plfo_res_swing(127) * 0.7);
}
