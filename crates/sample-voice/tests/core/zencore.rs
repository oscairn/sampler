// SPDX-License-Identifier: AGPL-3.0-or-later
//! Roland ZEN-Core Milestone 1C tests: per-element VA / SuperSAW / Noise oscillators,
//! paired-element Structures `(0<->1)` and `(2<->3)` (`Sync`/`PCM-Sync`, `Ring`, `Xmod`, `Booster`),
//! Roland TVF filter modes (`PKG`, `LPF2`, `LPF3`), 2nd Element LFO (`elfo2`), per-element 16-step LFO,
//! and data-driven `Model` knot tables.

use oscairn_sample_voice::playback::{stream::streams, SampleView};
use oscairn_sample_voice::{Compiled, Engine, KnotTable, Model, SoundData};

fn rms(xs: &[f32]) -> f32 {
    if xs.is_empty() {
        return 0.0;
    }
    (xs.iter().map(|&x| x * x).sum::<f32>() / xs.len() as f32).sqrt()
}

fn zero_crossings(xs: &[f32]) -> usize {
    xs.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
}

fn render_text(
    text: &str,
    pcm: &[i16],
    rate: f64,
    key: i32,
    vel: f32,
    frames: usize,
    model: Option<Model>,
) -> (Vec<f32>, Vec<f32>) {
    let mut engine = Engine::new(streams(None).0);
    engine.prepare(rate);
    let view = SampleView::whole(pcm, 1, rate as f32).unwrap();
    let d = SoundData::from_text(text.as_bytes()).unwrap();
    let views = vec![view; d.regions.len()];
    let c = std::sync::Arc::new(Compiled::new(&d, views).unwrap());
    engine.install(0, Some(c));
    if let Some(m) = model {
        engine.set_model(0, m);
    }
    engine.note_on(0, 0, 0, key, vel);
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    let mut at = 0;
    while at < frames {
        let n = 128.min(frames - at);
        engine.render(&mut left[at..at + n], &mut right[at..at + n], 0);
        at += n;
    }
    (left, right)
}

#[test]
fn zencore_va_oscillators() {
    let dummy = vec![0i16; 64];
    let rate = 48_000.0;
    let frames = 4800; // 100 ms -> 44 cycles at 440 Hz

    // Test every non-PCM oscillator mode (1..=7) produces finite, audible output.
    for osc_type in 1..=7 {
        let text = format!(
            "oscairn-sampler-sound/0\n\
             sample d.wav\n\
             element osc_type={osc_type} osc_pw=48 osc_detune=64 osc_mix=96 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n\
             region key=0-127 root=69 element=0 sample=0\n"
        );
        let (l, r) = render_text(&text, &dummy, rate, 69, 1.0, frames, None);
        assert!(l.iter().all(|x| x.is_finite()), "osc_type={osc_type} produced non-finite samples");
        assert!(r.iter().all(|x| x.is_finite()));
        let level = rms(&l);
        assert!(level > 0.02, "osc_type={osc_type} too quiet: rms={level}");

        // Pure VA Sine at MIDI 69 (A4 = 440 Hz) should have ~44 positive zero crossings in 0.1 s.
        if osc_type == 4 {
            let zc = zero_crossings(&l[480..]); // skip first 10 ms
            let expected = (440.0 * (frames - 480) as f64 / rate).round() as usize;
            assert!(zc.abs_diff(expected) <= 2, "VA Sine A4 zero crossings: got {zc}, expected ~{expected}");
        }
    }

    // PWM pulse width changes waveform shape.
    let pw_sq = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=2 osc_pw=64 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let pw_thin = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=2 osc_pw=16 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let (l_sq, _) = render_text(pw_sq, &dummy, rate, 69, 1.0, 2048, None);
    let (l_thin, _) = render_text(pw_thin, &dummy, rate, 69, 1.0, 2048, None);
    let diff: f32 = l_sq.iter().zip(&l_thin).map(|(a, b)| (a - b).abs()).sum::<f32>() / l_sq.len() as f32;
    assert!(diff > 0.05, "PWM duty change had too little effect: diff={diff}");

    // Pink noise should have lower high-frequency delta energy relative to RMS than white noise.
    let white_txt = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=6 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let pink_txt = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=7 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let (lw, _) = render_text(white_txt, &dummy, rate, 69, 1.0, 4800, None);
    let (lp, _) = render_text(pink_txt, &dummy, rate, 69, 1.0, 4800, None);
    let hf_ratio = |xs: &[f32]| {
        let diff_rms = (xs.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>() / xs.len() as f32).sqrt();
        diff_rms / rms(xs).max(1e-6)
    };
    assert!(
        hf_ratio(&lp) < hf_ratio(&lw) * 0.75,
        "Pink noise should be darker than white: pink={}, white={}",
        hf_ratio(&lp),
        hf_ratio(&lw)
    );
}

#[test]
fn zencore_pair_structures() {
    let rate = 48_000.0;
    let frames = 2400;
    // A 220 Hz sine PCM sample for PCM-Sync testing.
    let pcm: Vec<i16> =
        (0..4800).map(|i| ((2.0 * std::f64::consts::PI * 220.0 * i as f64 / rate).sin() * 28000.0) as i16).collect();

    // Baseline: carrier alone (pair01_structure=0), modulator silent.
    let base_txt = "oscairn-sampler-sound/0\n\
        sample s.wav\n\
        element osc_type=4 coarse=0 amp_level=0 ampeg_attack=0\n\
        element osc_type=1 coarse=7 amp_level=127 ampeg_attack=0\n\
        region key=0-127 root=69 element=0 sample=0\n\
        region key=0-127 root=69 element=1 sample=0\n";
    let (l_base, _) = render_text(base_txt, &pcm, rate, 60, 1.0, frames, None);

    // 1. Sync (VA->VA) and 2. Ring and 3. Xmod and 4. Booster on pair (0<->1)
    for (structure, label) in [(1, "Sync"), (2, "Ring"), (3, "Xmod"), (4, "Booster")] {
        let txt = format!(
            "oscairn-sampler-sound/0\n\
             part pair01_structure={structure} pair01_depth=110\n\
             sample s.wav\n\
             element osc_type=4 coarse=0 amp_level=127 ampeg_attack=0\n\
             element osc_type=1 coarse=7 amp_level=127 fil_type=23 fil_cutoff=700 ampeg_attack=0\n\
             region key=0-127 root=69 element=0 sample=0\n\
             region key=0-127 root=69 element=1 sample=0\n"
        );
        let (l, _) = render_text(&txt, &pcm, rate, 60, 1.0, frames, None);
        assert!(l.iter().all(|x| x.is_finite()), "{label} produced non-finite output");
        assert!(rms(&l) > 0.02, "{label} output too quiet: {}", rms(&l));
        let diff: f32 = l.iter().zip(&l_base).map(|(a, b)| (a - b).abs()).sum::<f32>() / frames as f32;
        assert!(diff > 0.01, "{label} did not audibly alter carrier output: diff={diff}");
    }

    // PCM-Sync: PCM modulator (element 0, osc_type=0) hard-syncs VA Saw carrier (element 1, osc_type=1).
    let pcm_sync_txt = "oscairn-sampler-sound/0\n\
        part pair01_structure=1 pair01_depth=127\n\
        sample s.wav\n\
        element osc_type=0 amp_level=0 ampeg_attack=0\n\
        element osc_type=1 coarse=12 amp_level=127 ampeg_attack=0\n\
        region key=0-127 root=60 element=0 sample=0 loop=0-4800\n\
        region key=0-127 root=60 element=1 sample=0\n";
    let (l_pcmsync, _) = render_text(pcm_sync_txt, &pcm, rate, 60, 1.0, frames, None);
    assert!(l_pcmsync.iter().all(|x| x.is_finite()));
    assert!(rms(&l_pcmsync) > 0.02, "PCM-Sync output too quiet");

    // Pair (2<->3) Ring modulation works independently.
    let pair23_txt = "oscairn-sampler-sound/0\n\
        part pair23_structure=2 pair23_depth=127\n\
        sample s.wav\n\
        element osc_type=4 amp_level=0 ampeg_attack=0\n\
        element osc_type=4 amp_level=0 ampeg_attack=0\n\
        element osc_type=4 coarse=0 amp_level=127 ampeg_attack=0\n\
        element osc_type=4 coarse=12 amp_level=127 ampeg_attack=0\n\
        region key=0-127 root=69 element=0 sample=0\n\
        region key=0-127 root=69 element=1 sample=0\n\
        region key=0-127 root=69 element=2 sample=0\n\
        region key=0-127 root=69 element=3 sample=0\n";
    let (l_23, _) = render_text(pair23_txt, &pcm, rate, 69, 1.0, frames, None);
    assert!(l_23.iter().all(|x| x.is_finite()));
    assert!(rms(&l_23) > 0.02, "Pair (2<->3) Ring output too quiet");
}

#[test]
fn zencore_filters() {
    let rate = 48_000.0;
    let frames = 4800;
    // White noise PCM sample so we can measure filter frequency response cleanly on standard SIMD Pools!
    let mut seed = 0x1234_5678u32;
    let noise: Vec<i16> = (0..frames)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as i16) / 2
        })
        .collect();

    // Thru baseline
    let thru_txt = "oscairn-sampler-sound/0\nsample n.wav\nelement fil_type=18 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let (l_thru, _) = render_text(thru_txt, &noise, rate, 60, 1.0, frames, None);
    let rms_thru = rms(&l_thru);

    // PKG (fil_type=22): resonant peaking filter boosts energy above thru when resonance is raised!
    let pkg_txt = "oscairn-sampler-sound/0\nsample n.wav\nelement fil_type=22 fil_cutoff=512 fil_resonance=96 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let (l_pkg, _) = render_text(pkg_txt, &noise, rate, 60, 1.0, frames, None);
    assert!(l_pkg.iter().all(|x| x.is_finite()));
    assert!(
        rms(&l_pkg) > rms_thru * 0.9,
        "PKG should pass full band + resonant peak: pkg={}, thru={}",
        rms(&l_pkg),
        rms_thru
    );

    // LPF2 (fil_type=23) and LPF3 (fil_type=24) at low cutoff attenuate broadband noise significantly.
    let lpf2_txt = "oscairn-sampler-sound/0\nsample n.wav\nelement fil_type=23 fil_cutoff=300 fil_resonance=80 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let lpf3_txt = "oscairn-sampler-sound/0\nsample n.wav\nelement fil_type=24 fil_cutoff=300 fil_resonance=80 ampeg_attack=0\nregion key=0-127 root=60 element=0 sample=0\n";
    let (l_lpf2, _) = render_text(lpf2_txt, &noise, rate, 60, 1.0, frames, None);
    let (l_lpf3, _) = render_text(lpf3_txt, &noise, rate, 60, 1.0, frames, None);
    assert!(l_lpf2.iter().all(|x| x.is_finite()) && l_lpf3.iter().all(|x| x.is_finite()));
    assert!(rms(&l_lpf2) > 0.005 && rms(&l_lpf2) < rms_thru * 0.8, "LPF2 should attenuate highs");
    assert!(rms(&l_lpf3) > 0.005, "LPF3 should produce resonant low-pass output");
    // LPF3 has tighter resonance Q than LPF2 at high resonance, so they must differ audibly.
    let diff: f32 = l_lpf2.iter().zip(&l_lpf3).map(|(a, b)| (a - b).abs()).sum::<f32>() / frames as f32;
    assert!(diff > 0.002, "LPF2 and LPF3 should differ at high resonance: diff={diff}");
}

#[test]
fn zencore_elfo2_and_step_lfo() {
    let dummy = vec![0i16; 64];
    let rate = 48_000.0;
    let frames = 9600; // 200 ms

    // Plain VA Sine vs VA Sine modulated by elfo2_pitch_depth
    let plain = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=4 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let with_lfo2 = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=4 elfo2_wave=0 elfo2_speed=52 elfo2_pitch_depth=40 elfo2_amp_depth=30 elfo2_pan_depth=40 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let (l_plain, _) = render_text(plain, &dummy, rate, 69, 1.0, frames, None);
    let (l_lfo2, r_lfo2) = render_text(with_lfo2, &dummy, rate, 69, 1.0, frames, None);
    assert!(l_lfo2.iter().all(|x| x.is_finite()) && r_lfo2.iter().all(|x| x.is_finite()));
    let diff_lfo2: f32 = l_plain.iter().zip(&l_lfo2).map(|(a, b)| (a - b).abs()).sum::<f32>() / frames as f32;
    assert!(diff_lfo2 > 0.05, "elfo2 modulation should audibly alter output: diff={diff_lfo2}");
    // Pan modulation should make L and R differ.
    let lr_diff: f32 = l_lfo2.iter().zip(&r_lfo2).map(|(a, b)| (a - b).abs()).sum::<f32>() / frames as f32;
    assert!(lr_diff > 0.01, "elfo2_pan_depth should pan L/R differently: lr_diff={lr_diff}");

    // Per-element 16-step LFO modulating pitch & amp
    let with_step = "oscairn-sampler-sound/0\nsample d.wav\n\
        element osc_type=1 estep_mode=1 estep_speed=60 estep_cycle=4 estep_slope=0 estep_pitch_depth=48 estep_amp_depth=32 \
        estep_step1=-64 estep_step2=63 estep_step3=-32 estep_step4=32 ampeg_attack=0\n\
        region key=0-127 root=69 element=0 sample=0\n";
    let (l_step, _) = render_text(with_step, &dummy, rate, 69, 1.0, frames, None);
    assert!(l_step.iter().all(|x| x.is_finite()));
    assert!(rms(&l_step) > 0.02, "per-element 16-step LFO output too quiet");
}

#[test]
fn zencore_model_knot_tables() {
    let mut m = Model::default();
    assert!(m.filter_cutoff_knots.is_empty());

    // Populate data-driven knot tables (as loaded from Roland ZEN-Core.osampler-model/model.json).
    m.filter_cutoff_knots = KnotTable::from_pairs(&[(0.0, 20.0), (512.0, 1000.0), (1023.0, 20000.0)]);
    m.filter_res_knots = KnotTable::from_pairs(&[(0.0, 2.0), (127.0, 0.1)]);
    m.env_time_knots = KnotTable::from_pairs(&[(0.0, 0.001), (64.0, 0.5), (127.0, 20.0)]);
    m.vel_curve_knots = KnotTable::from_pairs(&[(1.0, 0.1), (127.0, 1.0)]);
    m.pan_law_knots = KnotTable::from_pairs(&[(0.0, 1.0), (64.0, std::f32::consts::FRAC_1_SQRT_2), (127.0, 0.0)]);
    m.lfo_rate_knots = KnotTable::from_pairs(&[(0.0, 0.1), (64.0, 4.0), (127.0, 50.0)]);

    // Verify cutoff_cents at 512 -> 1000 Hz (~1421.3 cents from 440 Hz)
    let c512 = m.cutoff_cents(512.0);
    let expected_c512 = (1200.0 * (1000.0f64 / 440.0).log2()) as f32;
    assert!((c512 - expected_c512).abs() < 1.0, "c512={c512}, expected={expected_c512}");
    assert!((m.filter_damping(127) - 0.1).abs() < 1e-4);
    assert!((m.env_time_seconds(64).unwrap() - 0.5).abs() < 1e-4);
    assert!((m.vel_gain(1).unwrap() - 0.1).abs() < 1e-4);
    let pan_c = m.pan_gains(64);
    assert!(
        (pan_c[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02
            && (pan_c[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02
    );
    assert!((m.lfo_hz(64) - 4.0).abs() < 1e-4);

    // Render with the data-driven model vs default model and confirm audible difference.
    let dummy = vec![0i16; 64];
    let txt = "oscairn-sampler-sound/0\nsample d.wav\nelement osc_type=1 fil_type=23 fil_cutoff=512 fil_resonance=64 ampeg_attack=0\nregion key=0-127 root=69 element=0 sample=0\n";
    let (l_def, _) = render_text(txt, &dummy, 48_000.0, 60, 0.5, 1024, None);
    let (l_zen, _) = render_text(txt, &dummy, 48_000.0, 60, 0.5, 1024, Some(m));
    let diff: f32 = l_def.iter().zip(&l_zen).map(|(a, b)| (a - b).abs()).sum::<f32>() / 1024.0;
    assert!(diff > 0.005, "Data-driven model knot tables should shape audio: diff={diff}");
}

#[test]
fn zencore_choke_fades_and_choke_release_returns_nonzero() {
    let dummy = vec![0i16; 64];
    let txt = "oscairn-sampler-sound/0\nsample d.wav\n\
        element osc_type=4 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_decay2_level=127\n\
        region key=0-127 root=69 element=0 sample=0\n";
    let mut engine = Engine::new(streams(None).0);
    engine.prepare(48_000.0);
    let view = SampleView::whole(&dummy, 1, 48_000.0).unwrap();
    let d = SoundData::from_text(txt.as_bytes()).unwrap();
    let c = std::sync::Arc::new(Compiled::new(&d, vec![view]).unwrap());
    engine.install(0, Some(c));

    // choke() must fade out ZEN partials within the requested frame count.
    engine.note_on(0, 0, 0, 69, 1.0);
    let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    engine.render(&mut l, &mut r, 0);
    assert!(rms(&l) > 0.02);
    engine.choke(0, 144);
    let (mut l2, mut r2) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    engine.render(&mut l2, &mut r2, 0);
    assert!(l2.iter().all(|x| x.is_finite()));
    assert!(rms(&l2[160..]) < 1e-4, "choked ZEN partial should fade to silence, got rms={}", rms(&l2[160..]));

    // choke_release() must return > 0 frames and fade out the ZEN partial.
    engine.note_on(0, 0, 0, 69, 1.0);
    engine.render(&mut l, &mut r, 0);
    let fade_frames = engine.choke_release(0);
    assert!(fade_frames > 0, "choke_release on ZEN voice must return > 0 frames");
    let total = fade_frames as usize + 512;
    let (mut l3, mut r3) = (vec![0.0f32; total], vec![0.0f32; total]);
    engine.render(&mut l3, &mut r3, 0);
    assert!(l3.iter().all(|x| x.is_finite()));
    assert!(rms(&l3[total - 256..]) < 1e-4, "choke_release ZEN partial did not finish fading");
}

#[test]
fn zencore_route_moves_active_partial_to_new_bus() {
    use oscairn_sample_voice::{Buses, OUTPUTS};
    let dummy = vec![0i16; 64];
    let txt = "oscairn-sampler-sound/0\nsample d.wav\n\
        element osc_type=4 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n\
        region key=0-127 root=69 element=0 sample=0\n";
    let mut engine = Engine::new(streams(None).0);
    engine.prepare(48_000.0);
    let view = SampleView::whole(&dummy, 1, 48_000.0).unwrap();
    let d = SoundData::from_text(txt.as_bytes()).unwrap();
    let c = std::sync::Arc::new(Compiled::new(&d, vec![view]).unwrap());
    engine.install(0, Some(c));
    engine.note_on(0, 0, 0, 69, 1.0);

    // Reroute sound 0 from bus 0 to bus 1 while the ZEN partial is active.
    engine.route(0, 1, false);
    let (mut b0l, mut b0r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    let (mut b1l, mut b1r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    let mut of = [0u8; OUTPUTS];
    of[1] = 1;
    let mut buffers = [[b0l.as_mut_slice(), b0r.as_mut_slice()], [b1l.as_mut_slice(), b1r.as_mut_slice()]];
    engine.render_buses(&mut Buses { buffers: &mut buffers, of }, 0);
    assert_eq!(rms(&b0l), 0.0, "bus 0 should be silent after rerouting ZEN partial to bus 1");
    assert!(rms(&b1l) > 0.02, "bus 1 should carry the rerouted ZEN partial");
}

#[test]
fn engine_nan_inf_controllers_and_zero_sec_env_knots_stay_finite() {
    let dummy: Vec<i16> = (0..4096)
        .map(|i| ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin() * 20000.0) as i16)
        .collect();
    let txt = "oscairn-sampler-sound/0\nsample s.wav\n\
        element fil_type=0 fil_cutoff=512 fil_resonance=64 ampeg_attack=0 ampeg_decay1=0 ampeg_decay2=0\n\
        region key=0-127 root=69 element=0 sample=0 loop=0-4095\n";
    let m = Model { env_time_knots: KnotTable::from_pairs(&[(0.0, 0.0), (127.0, 10.0)]), ..Model::default() };

    let mut engine = Engine::new(streams(None).0);
    engine.prepare(48_000.0);
    let view = SampleView::whole(&dummy, 1, 48_000.0).unwrap();
    let d = SoundData::from_text(txt.as_bytes()).unwrap();
    let c = std::sync::Arc::new(Compiled::new(&d, vec![view]).unwrap());
    engine.install(0, Some(c));
    engine.set_model(0, m);

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        engine.set_gain(0, bad, bad);
        engine.set_sustain(0, bad);
        engine.set_pitch_bend(0, bad);
        engine.set_mod_wheel(0, bad);
        engine.set_pressure(0, bad);
        engine.set_foot(0, bad);
        engine.set_breath(0, bad);
    }
    engine.note_on(0, 0, 0, 69, 1.0);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        engine.set_volume(0, bad);
        engine.set_voice_pressure(0, bad);
    }
    let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    engine.render(&mut l, &mut r, 0);
    assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
    assert!(rms(&l) > 0.01, "engine should still produce finite audio after ignoring NaN/Inf controllers");
}

#[test]
fn engine_sample_rates_block_sizes_and_mismatched_buffers() {
    let dummy: Vec<i16> = (0..4096)
        .map(|i| ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin() * 20000.0) as i16)
        .collect();
    let txt = "oscairn-sampler-sound/0\nsample s.wav\n\
        element fil_type=0 fil_cutoff=512 fil_resonance=64 eq_type=0 eq_gain1=80 eq_gain2=48 ampeg_attack=0\n\
        region key=0-127 root=69 element=0 sample=0 loop=0-4095\n";
    let view = SampleView::whole(&dummy, 1, 48_000.0).unwrap();
    let d = SoundData::from_text(txt.as_bytes()).unwrap();
    let c = std::sync::Arc::new(Compiled::new(&d, vec![view]).unwrap());

    for rate in [44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0] {
        let mut engine = Engine::new(streams(None).0);
        engine.prepare(rate);
        engine.install(0, Some(c.clone()));
        engine.note_on(0, 0, 0, 69, 0.8);
        for block in [0usize, 1, 128, 4096] {
            let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
            engine.render(&mut l, &mut r, 0);
            assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()), "rate={rate}, block={block}");
        }
        // Mismatched L/R buffer lengths must not panic and must stay finite.
        let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 17]);
        engine.render(&mut l, &mut r, 0);
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        assert!(l[17..].iter().all(|&x| x == 0.0));
    }
}
