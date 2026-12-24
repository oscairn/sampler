// SPDX-License-Identifier: AGPL-3.0-or-later
//! Velocity and random laws on the pitch and the resonance, single retrigger, pan draws and portamento.
use oscairn_sample_voice::coverage::gaps;
use oscairn_sample_voice::{laws, measured, SoundData};

use crate::rig::{constant, none, sine, sine_cents, unit, Rig};

// Resonance velocity sensitivity (measured): the law's values, and the voice's damping at a soft note.
#[test]
fn resonance_velocity() {
    let at = measured::resonance_at_velocity;
    assert!(at(64, 63, 127) == 64 && at(64, 63, 64) == 32 && at(64, 63, 1) == 0);
    assert!(at(127, -64, 64) == 95 && at(64, -16, 127) == 48 && at(40, 0, 1) == 40);
    // a step through type 0 at resonance 100: the softest note with sensitivity +63 rings as resonance 36
    let ring = |el: &str, vel: f32| {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=500 fil_keyfollow=64 fileg_depth=0 {el}"),
            constant(4410, 16384),
            1,
            44100.0,
            None,
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, vel);
        let o = r.run(4096);
        o.iter().step_by(2).fold(0f64, |p, &x| p.max(f64::from(x)))
    };
    near!(ring("fil_resonance=100 fil_res_velsens=63", 1.0 / 127.0), ring("fil_resonance=36", 1.0 / 127.0), 1e-6);
    assert!(ring("fil_resonance=100 fil_res_velsens=63", 1.0) > 1.2 * ring("fil_resonance=0", 1.0));
}

// Pitch velocity sensitivity (measured): +63 at velocity 64 is 600 cents up, -32 at 127 595.3 down.
#[test]
fn pitch_velocity() {
    let cases = [
        (63, 64.0 / 127.0, 600.0),
        (-32, 1.0, -127.0 * 32.0 * 1200.0 / 8192.0),
        (16, 100.0 / 127.0, 100.0 * 16.0 * 1200.0 / 8192.0),
    ];
    for (s, vel, cents) in cases {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_velsens={s}"),
            sine(44100, 441.0, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, vel as f32);
        near!(sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0), cents, 0.6);
    }
}

// Random pitch depth (measured): depth 16 draws whole steps of 18.75 cents within +-3, each about as often.
#[test]
fn random_pitch() {
    let mut r = Rig::with(
        "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pitch_random=16",
        sine(44100, 441.0, 44100.0, 16384.0),
        1,
        44100.0,
        Some("0-44100"),
        44100.0,
        "",
    );
    let (mut count, mut off) = ([0; 7], 0);
    for _ in 0..140 {
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let c = sine_cents(&r.run(8192), 1000, 8192, 441.0, 44100.0);
        let k = c / 18.75;
        if (k - k.round()).abs() > 0.05 || k.abs() > 3.05 {
            off += 1;
        } else {
            count[(k.round() as i32 + 3) as usize] += 1;
        }
    }
    assert!(off == 0);
    for c in count {
        assert!(c >= 8);
    }
}

// Key assign Single's re-struck key: the shell calls Engine::choke_release on the sound's earlier note on the key. The
// old note falls on a straight line in dB at 25 ms per 60 dB (2.4 dB a ms) from the level it stands at, whatever the
// element's release time and whether it is held, released or held by the pedal (measured:
// data/measurements/single-retrigger-2026-12-04/README.md). The engine has no key assign, so the test starts both notes
// and calls the method the shell calls for the earlier one.
#[test]
fn single_retrigger() {
    let hold = 4800; // the old note's steady level; released, 1000 frames into its release
    let mut bad = Vec::new();
    for sr in [44100.0, 48000.0, 96000.0] {
        for mode in 0..3 {
            // 0 held, 1 released, 2 held by the pedal
            // release 0 is this engine's instant release (the fork's law), so nothing is left to fade; 50 and 127 are
            // the released cases (the reference's r0/r127 takes differ from its release 96 not at all)
            let releases: &[i32] = if mode == 1 { &[50, 127] } else { &[50] };
            for &release in releases {
                let mut r = Rig::with(
                    &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release={release}"),
                    constant(44100, 16384),
                    1,
                    44100.0,
                    None,
                    sr,
                    "",
                );
                r.engine.note_on(0, 0, 0, 60, 1.0);
                r.run_with(hold, 16, &[]);
                if mode == 1 {
                    r.engine.note_off(0);
                    r.run_with(1000, 16, &[]);
                }
                if mode == 2 {
                    r.engine.set_sustain(0, 1.0);
                    r.engine.key_up(0);
                    r.run_with(1000, 16, &[]);
                }
                let level = r.engine.voice(0).level;
                let at0 = if level > 0.0 { 20.0 * f64::from(level).log10() } else { 0.0 };
                r.engine.note_on(1, 0, 0, 60, 1.0); // the new note on the key
                r.engine.choke_release(0); // what the shell does to the earlier note
                let mut done = 0usize;
                for target in [(0.010 * sr) as usize, (0.020 * sr) as usize] {
                    while done + 16 <= target {
                        r.run_with(16, 16, &[]); // control steps, so the level is exact
                        done += 16;
                    }
                    let level = f64::from(r.engine.voice(0).level);
                    let db = if level > 0.0 { 20.0 * level.log10() - at0 } else { -1e9 };
                    let want = -60.0 * done as f64 / (measured::SINGLE_RETRIGGER_SECONDS_PER_60DB * sr);
                    if !((db - want).abs() <= 2.0) {
                        bad.push(format!(
                            "sr {sr:.0} mode {mode} release {release}: {:.3} s old note {db:.2} dB, want {want:.2}",
                            done as f64 / sr
                        ));
                    }
                    // a note-off or the pedal coming up during the fade does not bring the note's own release back
                    if mode == 0 {
                        r.engine.note_off(0);
                    }
                    if mode == 2 {
                        r.engine.set_sustain(0, 0.0);
                        r.engine.note_off(0);
                    }
                }
                r.run_with((0.040 * sr) as usize, 16, &[]); // past the line's end (96 dB at 25 ms per 60 dB): only the new note sounds
                assert!(r.engine.element_voices() == 1);
            }
        }
    }
    none(&bad);
}

// Random pan shape (#44, not a reference parameter): each shape stays within the reference distribution's reach at the
// depth, with its own lean; shape 0 is the reference's law, bit for bit.
#[test]
fn random_pan_shape() {
    for (depth, reach) in [(1, 1), (16, 11), (64, 37), (127, 63)] {
        let mut hist = [[0u32; 127]; 6];
        for i in 0..256u32 {
            for j in 0..256u32 {
                let (a, b) = (i * 256 + (j * 97) % 256, j * 256 + (i * 89) % 256);
                for (shape, h) in hist.iter_mut().enumerate().skip(1) {
                    let o = measured::shaped_pan_steps(depth, shape as i32, a, b);
                    assert!(o.abs() <= reach, "shape {shape} depth {depth}: {o}");
                    h[(o + 63) as usize] += 1;
                }
            }
        }
        let mean = |h: &[u32; 127]| (0..127).map(|k| f64::from(h[k]) * (k as f64 - 63.0)).sum::<f64>() / 65536.0;
        let at = |h: &[u32; 127], k: i32| h[(k + 63) as usize];
        // both ends reached
        for h in &hist[1..] {
            assert!(at(h, -reach) + at(h, reach) > 0);
        }
        let r = reach as f64;
        assert!(mean(&hist[1]).abs() < 0.02 * r && mean(&hist[2]).abs() < 0.02 * r && mean(&hist[3]).abs() < 0.02 * r);
        if reach > 1 {
            // even: flat; centre: the middle over the edges; edge: the edges over the middle
            let (lo, hi) =
                (-reach..=reach).map(|k| at(&hist[1], k)).fold((u32::MAX, 0), |(l, h), c| (l.min(c), h.max(c)));
            assert!(f64::from(hi) < 1.1 * f64::from(lo));
            assert!(at(&hist[2], 0) > 4 * at(&hist[2], reach) && at(&hist[3], reach) > 4 * at(&hist[3], 1));
        }
        // bias left and right: mirrored leans of a third of the reach
        assert!(mean(&hist[4]) < -0.3 * r && mean(&hist[5]) > 0.3 * r);
        assert!((mean(&hist[4]) + mean(&hist[5])).abs() < 0.02 * r);
    }
    assert!((1..=5).all(|shape| measured::shaped_pan_steps(0, shape, 1234, 50000) == 0));
    // through the engine at depth 127, centred: a pan_random_shape=0 sound renders as one without it; over 64 notes the
    // reference leans left, even balances, the biases lean their way
    let sides = |shape: &str| {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 pan_random=127 {shape}"),
            sine(44100, 441.0, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
            44100.0,
            "",
        );
        let (mut out, mut left, mut right) = (Vec::new(), 0, 0);
        for _ in 0..64 {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(256);
            let l: f64 = o.iter().step_by(2).map(|&x| f64::from(x).powi(2)).sum();
            let rr: f64 = o.iter().skip(1).step_by(2).map(|&x| f64::from(x).powi(2)).sum();
            left += i32::from(l > rr * 1.01);
            right += i32::from(rr > l * 1.01);
            r.engine.note_off(0);
            out.extend(o);
            out.extend(r.run(64));
        }
        (out, left, right)
    };
    let reference = sides("");
    assert!(sides("pan_random_shape=0").0 == reference.0);
    assert!(reference.1 > 3 * reference.2);
    let even = sides("pan_random_shape=1");
    assert!((even.1 - even.2).abs() < 16, "{} {}", even.1, even.2);
    let (left, right) = (sides("pan_random_shape=4"), sides("pan_random_shape=5"));
    assert!(left.1 > 2 * left.2 && right.2 > 2 * right.1, "{} {} {} {}", left.1, left.2, right.1, right.2);
}

// Random pan depth (the reference's law, docs/acceptance.md (u)): whole raw pan steps from the depth's distribution, the
// draw a byte of the reference's 8-bit generator (two steps an element voice, the first the draw), added to the element's
// pan and the key bank's before the balance law.
#[test]
fn random_pan() {
    // the distributions: over the 256 bytes symmetric, every depth from 1 up spreading, the widest +-63
    for depth in [1, 2, 16, 64, 127] {
        let mut count = [0; 129];
        for b in 0..=255u8 {
            count[(64 + measured::random_pan_steps(depth, b)) as usize] += 1;
        }
        for k in 1..=64 {
            assert!(count[64 + k] == count[64 - k]);
        }
        let mut w = 64;
        while count[64 + w] == 0 {
            w -= 1;
        }
        assert!(
            w == if depth == 1 || depth == 2 {
                1
            } else if depth == 16 {
                11
            } else if depth == 64 {
                37
            } else {
                63
            }
        );
        if depth == 1 {
            assert!(count[64] == 196); // 60 of 256 draws move one step
        }
    }
    assert!(measured::random_pan_steps(0, 200) == 0);
    // the generator: from 0 it visits 128 states; the first draws 17, 173, 169; and its first 64 element voices at depth
    // 127 go 51 left and 12 right (the reference leans left for this reason; measured 63 % with its LFOs drawing too)
    {
        let mut x = 0u8;
        let mut seen = [false; 256];
        let mut states = 0;
        for _ in 0..256 {
            states += i32::from(!seen[x as usize]);
            seen[x as usize] = true;
            x = measured::pan_draw_step(x);
        }
        assert!(states == 128);
        x = 0;
        let (mut draws, mut left, mut right) = ([0; 3], 0, 0);
        for i in 0..64 {
            x = measured::pan_draw_step(x);
            let b = x;
            x = measured::pan_draw_step(x);
            if i < 3 {
                draws[i] = b;
            }
            let o = measured::random_pan_steps(127, b);
            left += i32::from(o < 0);
            right += i32::from(o > 0);
        }
        assert!(draws == [17, 173, 169]);
        assert!(left == 51 && right == 12);
    }
    // through the engine at element pan 20, where a raw step is a level step (the balance law's grid is 0.375 dB, so
    // steps at the centre would be inaudible): depth 0 every note at the element's pan, depth 16 over the generator's
    // 64-voice cycle from 10 to 29 (draws -10..+9)
    let pan_ratio = |pan: i32| {
        let far = |distance: i32| {
            let s = (std::f64::consts::FRAC_PI_2 * f64::from(distance) / 64.0).sin();
            if s <= 0.0 {
                0.0
            } else {
                10f64.powf(-0.375 * (-40.0 * s.log10() / 0.375).round() / 20.0)
            }
        };
        match pan {
            ..64 => 1.0 / far(pan - 1),
            64 => 1.0,
            _ => far(127 - pan),
        }
    };
    let pan_of = |q: f64| {
        let (mut best, mut bd) = (64, 1e9f64);
        for p in 1..=127 {
            let d = (q.ln() - pan_ratio(p).ln()).abs();
            if d < bd - 1e-9 {
                bd = d;
                best = p;
            }
        }
        best
    };
    for depth in [0, 16] {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 pan_random={depth} amp_pan=20"),
            sine(44100, 441.0, 44100.0, 16384.0),
            1,
            44100.0,
            Some("0-44100"),
            44100.0,
            "",
        );
        let (mut lo, mut hi) = (127, 0);
        for _ in 0..256 {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(256);
            let (mut l, mut rr) = (0f64, 0f64);
            for j in 0..256 {
                l += f64::from(o[2 * j]) * f64::from(o[2 * j]);
                rr += f64::from(o[2 * j + 1]) * f64::from(o[2 * j + 1]);
            }
            r.engine.note_off(0);
            r.run(64);
            let p = pan_of((l / rr).sqrt());
            lo = lo.min(p);
            hi = hi.max(p);
        }
        if depth != 0 {
            assert!(lo == 10 && hi == 29);
        } else {
            assert!(lo == 20 && hi == 20);
        }
    }
}

// Alternate pan depth (measured on the reference, docs/acceptance.md (v)): the sound's side flips at every note-on (a
// note-off does not flip it), the parameter's sign the first note after the sound is installed or reset, in raw pan steps
// added to the element pan and the key bank pan before the one clamp and the balance law; +63 moves 64 steps; the
// key-off elements take the sound's own key-off side, flipped at each note's key-off start.
#[test]
fn alternate_pan() {
    let gains = laws::balance_gains;
    let at = |r: &[f32], g: [f32; 2]| {
        near!(r[2 * 4000], 16384.0 * unit() * f64::from(g[0]), 1e-7);
        near!(r[2 * 4000 + 1], 16384.0 * unit() * f64::from(g[1]), 1e-7);
    };
    // 16 steps right, then left, then right; and the mirror with -16 (left first)
    for depth in [16, -16] {
        let mut r = Rig::with(
            &format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate={depth}"),
            constant(30000, 16384),
            1,
            44100.0,
            None,
            44100.0,
            "",
        );
        for note in 0..3 {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(4800);
            at(&o, gains(64 + if note % 2 == 1 { -depth } else { depth }));
        }
    }
    // the default (0) leaves the sound as it was, bit for bit
    let [plain, alt]: [Vec<f32>; 2] = [0, 1].map(|k| {
        let el =
            format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127{}", if k == 1 { " pan_alternate=0" } else { "" });
        let mut r = Rig::with(&el, constant(30000, 16384), 1, 44100.0, None, 44100.0, "");
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(4800)
    });
    assert!(plain == alt);
    {
        // the sound's direction is shared: element 0 +-16 and element 1 -+32 take their own sign on the same note
        let text = "oscairn-sampler-sound/0\nsample s\n\
                    element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16\n\
                    element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=-32\n\
                    region key=0-127 root=60 element=0 sample=0 loop=100-29000\n\
                    region key=0-127 root=60 element=1 sample=0 loop=100-29000\n";
        let mut r = Rig::text(text, constant(30000, 16384), 44100.0, 44100.0);
        for note in 0..3 {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(4800);
            let (a, b) = if note % 2 == 1 { (gains(48), gains(96)) } else { (gains(80), gains(32)) };
            at(&o, [a[0] + b[0], a[1] + b[1]]);
        }
    }
    {
        // a held-back layer keeps the side its note took (the direction is read at the note, not at the start)
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16 keyon_delay=4",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(4800);
        at(&o, gains(80));
    }
    {
        // a note-off between note-ons does not flip the side: right, then left with the first note's off between
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 pan_alternate=16",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        for note in 0..3 {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(4800);
            at(&o, gains(if note % 2 == 1 { 48 } else { 80 }));
            r.engine.note_off(0);
            r.run(4800);
        }
    }
    {
        // +63 moves 64 steps: element pan 32 to 96, then 32 - 64 clamped to 1 (measured A_p32_dp63)
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan=32 pan_alternate=63",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        for pan in [96, 1] {
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(4800);
            at(&o, gains(pan));
        }
    }
    {
        // key-off elements: their own side, not their note's (measured D_p64_dp32_keyoff_nested): notes A then B, B's
        // key-off sound first takes the parameter's side (right), A's then the other (left), though A's note was right
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 pan_alternate=16 xa_control=2",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.engine.note_on(1, 0, 0, 62, 1.0);
        r.engine.note_off(1);
        let mut o = r.run(4800);
        let (b, a) = (gains(80), gains(48));
        at(&o, b);
        r.engine.note_off(0);
        o = r.run(4800);
        at(&o, [a[0] + b[0], a[1] + b[1]]);
    }
    {
        // the element pan and the alternate steps add before the clamp: hard right stays silent on the left
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_pan=127 pan_alternate=16",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(4800);
        at(&o, gains(127));
    }
    {
        // the coverage report: the depth is played, so no value of it is reported
        let d = SoundData::from_text(
            b"oscairn-sampler-sound/0\nsample s\nelement pan_alternate=16\nregion element=0 sample=0\n",
        )
        .unwrap();
        assert!(gaps(&d).is_empty());
    }
}

// Portamento (measured, docs/acceptance.md (w)): the rate index of a time and time mode, the rate of an index, and the glide
// through the engine: from the last note's key in a straight line in cents, a step each tick of the glide clock; time 0 none;
// fingered only while another key is down; rate 2 starts at most an octave away; time 1 takes an octave's time.
#[test]
fn portamento() {
    let index = measured::portamento_index;
    assert!(index(2, 0, 1200.0) == 118 && index(5, 0, 1200.0) == 118 && index(64, 0, 2400.0) == 81);
    assert!(index(64, 1, 1200.0) == 81 && index(64, 1, 2400.0) == 96 && index(16, 1, -2400.0) == 120);
    assert!(index(100, 1, 200.0) == 7 && index(100, 3, 1200.0) == 32);
    // measured (cents a second): time 64 3664, time 127 12.13, time 1 42988
    near!(measured::portamento_cents_per_second(81), 3664.5, 3664.5 * 0.002);
    near!(measured::portamento_cents_per_second(0), 12.13, 12.13 * 0.04);
    near!(measured::portamento_cents_per_second(119), 42988.0, 42988.0 * 0.002);
    // a 441 Hz sine at root 60; the pitch (cents from key 60) over a window of the output, from its rising zero crossings
    let cents = |o: &[f32], a: f64, b: f64| {
        let (mut first, mut last, mut n) = (-1.0, -1.0, 0);
        let mut i = (a * 44100.0) as usize + 1;
        while i < (b * 44100.0) as usize && i < o.len() / 2 {
            if o[2 * i - 2] < 0.0 && o[2 * i] >= 0.0 {
                let t = i as f64 - 1.0 + f64::from(o[2 * i - 2] / (o[2 * i - 2] - o[2 * i]));
                if first < 0.0 {
                    first = t;
                }
                last = t;
                n += 1;
            }
            i += 1;
        }
        if n < 2 {
            -9999.0
        } else {
            1200.0 * (44100.0 * f64::from(n - 1) / (last - first) / 441.0).log2()
        }
    };
    // two notes 0.2 s apart (the first released at the second unless `legato`); the second note's output
    let play = |part: &str, second: i32, legato: bool| {
        let text = format!(
            "oscairn-sampler-sound/0\npart {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        );
        let mut r = Rig::text(&text, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(8820);
        if !legato {
            r.engine.note_off(0);
        }
        r.engine.note_on(1, 0, 0, second, 1.0);
        r.run(44100)
    };
    {
        // time 64, an octave up: 36.56 cents a tick (9.977 ms) from 1200 below; there by 0.33 s
        let o = play("portamento=64", 72, false);
        for t in [0.05, 0.1, 0.15, 0.2, 0.25] {
            near!(cents(&o, t - 0.005, t + 0.005), 3664.5 * t, 45.0);
        }
        near!(cents(&o, 0.4, 0.5), 1200.0, 1.0);
    }
    {
        // the same down two octaves: twice as long
        let o = play("portamento=64", 36, false);
        near!(cents(&o, 0.45, 0.47), -2400.0 + 2400.0 - 3664.5 * 0.46, 45.0);
        near!(cents(&o, 0.8, 0.9), -2400.0, 1.0);
    }
    near!(cents(&play("portamento=0", 72, false), 0.01, 0.05), 1200.0, 1.0); // time 0: none
    near!(cents(&play("portamento=64 portamento_mode=0", 72, false), 0.01, 0.05), 1200.0, 1.0); // fingered, re-struck: none
    near!(cents(&play("mono=1 portamento=64 portamento_mode=0", 72, true), 0.095, 0.105), 366.0, 45.0); // fingered, legato (mono): glides
    near!(cents(&play("portamento=64 portamento_time_mode=2", 84, false), 0.095, 0.105), 1566.0, 45.0); // rate 2: from an octave below
    near!(cents(&play("portamento=64 portamento_time_mode=1", 84, false), 0.095, 0.105), 720.0, 75.0); // time 1: index 96, about twice as fast
    near!(cents(&play("portamento=64 portamento_time_mode=1", 84, false), 0.4, 0.5), 2400.0, 1.0);
}
