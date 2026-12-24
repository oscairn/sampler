// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes: triggers, releases, the pedal, rates and the floating-point environment.
use oscairn_sample_voice::{laws, measured};

use crate::rig::{constant, sine, unit, Rig};

// Key-off elements (element trigger mode 2) start when the note ends, at the note's key and velocity, and
// release 2.0 s after they start (the fork's K42).
#[test]
fn key_off_elements() {
    let mut r = Rig::text(
        "oscairn-sampler-sound/0\nsample s\n\
         element ampeg_attack=0 ampeg_release=0\n\
         element ampeg_attack=0 ampeg_release=40 xa_control=2\n\
         region key=0-127 root=60 element=0 sample=0 loop=100-29000\n\
         region key=0-127 root=60 element=1 sample=0 loop=100-29000\n",
        constant(30000, 16384),
        44100.0,
        44100.0,
    );
    r.engine.note_on(0, 0, 0, 60, 1.0);
    r.run(4410);
    assert!(r.engine.element_voices() == 1); // the key-off element waits for the release
    r.engine.note_off(0);
    let a = r.run(44100 * 2 - 640); // to just before 2.0 s after the key-off element's start
    assert!(r.engine.element_voices() == 1); // the first element has gone, the key-off one sounds
    near!(a[a.len() - 2], 16384.0 * unit(), 1e-6); // still at its level
    let b = r.run(44100);
    assert!(f64::from(b[2 * 2000]) < 0.5 * 16384.0 * unit()); // released 2.0 s after its start (release 40 is fast)
    assert!(r.engine.voice_count() == 0);
    // under the sustain pedal the key's release starts nothing: the key-off element sounds when the
    // pedal releases the note (measured: docs/acceptance.md (g))
    r.engine.set_sustain(0, 1.0);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    r.run(4410);
    r.engine.key_up(0);
    r.run(4410);
    assert!(r.engine.element_voices() == 1);
    r.engine.set_sustain(0, 0.0);
    r.engine.note_off(0);
    r.run(128);
    assert!(r.engine.element_voices() == 1 && r.engine.voice(0).sounding); // the first element released (fast), the key-off one sounds
}

// Half damper: under the sustain pedal a released half damper element releases at its half damper
// time; the pedal's value moves the release index between that and its own release index; with the
// pedal up it takes its own (measured: docs/acceptance.md (g)).
#[test]
fn half_damper() {
    let text = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_release=40 half_damper=1 half_damper_time=103\n\
                region key=0-127 root=60 element=0 sample=0 loop=100-29000\n";
    let mut r = Rig::text(text, constant(30000, 16384), 44100.0, 44100.0);
    // dB/s over n frames
    let slope = |r: &mut Rig, n: usize| {
        let x = r.run(n);
        20.0 * (f64::from(x[x.len() - 2]) / f64::from(x[2 * 128])).log10() / ((n - 129) as f64 / 44100.0)
    };
    // each from the full level: pedal, key up (else off), index, tolerance
    for (pedal, up, index, tol) in [(1.0, true, 103, 0.05), (64.0 / 127.0, true, 72, 0.3), (0.0, false, 40, 15.0)] {
        r.engine.set_sustain(0, pedal);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(4096);
        if up {
            r.engine.key_up(0);
        } else {
            r.engine.note_off(0);
        }
        near!(
            slope(&mut r, if index == 40 { 512 } else { 22050 }),
            -60.0 / f64::from(laws::release_seconds_per_60db(index)),
            tol
        );
        r.engine.kill(0);
    }
    // an envelope still in its decays plays on under the pedal; the half damper waits for the sustain
    {
        let decays = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=100 ampeg_decay1_level=64 ampeg_release=40 half_damper=1 half_damper_time=103\n\
                      region key=0-127 root=60 element=0 sample=0 loop=100-29000\n";
        let mut d = Rig::text(decays, constant(30000, 16384), 44100.0, 44100.0);
        let mut h = Rig::text(decays, constant(30000, 16384), 44100.0, 44100.0);
        for x in [&mut d, &mut h] {
            x.engine.set_sustain(0, 1.0);
            x.engine.note_on(0, 0, 0, 60, 1.0);
            x.run(4096);
        }
        d.engine.key_up(0); // h: the key stays down
        let (a, b) = (d.run(44100), h.run(44100));
        assert!(a == b);
    }
    // the pedal pressed only after the key went up: the release slows to the half damper time (measured)
    r.engine.set_sustain(0, 0.0);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    r.run(4096);
    r.engine.note_off(0);
    r.run(256);
    r.engine.set_sustain(0, 1.0);
    near!(slope(&mut r, 22050), -60.0 / f64::from(laws::release_seconds_per_60db(103)), 0.05);
    r.engine.kill(0);
    // the pedal let go: the release goes on at the element's own index
    r.engine.set_sustain(0, 1.0);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    r.run(4096);
    r.engine.key_up(0);
    r.run(4410);
    r.engine.set_sustain(0, 0.0);
    r.engine.note_off(0);
    r.run(44100);
    assert!(r.engine.voice_count() == 0);
}

// A release in the middle of a block starts on its frame, whatever the block size.
#[test]
fn release_mid_block() {
    let mut outs: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    for (b, out) in outs.iter_mut().enumerate() {
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=40 fil_type=0 fil_cutoff=700 fileg_depth=20",
            constant(30000, 16384),
            1,
            44100.0,
            Some("100-29000"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let block = if b == 1 { 96 } else { 128 };
        let (mut l, mut rr) = (vec![0f32; block], vec![0f32; block]);
        for done in (0..8192i64).step_by(block) {
            l.fill(0.0);
            rr.fill(0.0);
            let off = 4133 - done; // the note-off at frame 4133
            if off > 0 && off < block as i64 {
                let off = off as usize;
                r.engine.render(&mut l[..off], &mut rr[..off], 0);
                r.engine.note_off(0);
                r.engine.render(&mut l[off..], &mut rr[off..], off);
            } else {
                r.engine.render(&mut l, &mut rr, 0);
            }
            out.extend(&l);
        }
    }
    assert!(outs[0].len() >= 8192 && outs[1].len() >= 8192);
    let worst = (0..8192).map(|i| f64::from((outs[0][i] - outs[1][i]).abs())).fold(0.0, f64::max);
    near!(worst, 0.0, 1e-6);
    near!(outs[0][4132], outs[0][4000], 1e-5); // held to the frame before
    assert!(20.0 * (outs[0][4133 + 441] / outs[0][4132]).log10() < -10.0); // released from frame 4133
}

// Stereo samples keep their channels at the centre level per channel; the filter's gain applies; the
// covered rates give the same passband.
#[test]
fn stereo_and_rates() {
    let st: Vec<i16> = (0..30000).flat_map(|_| [8000, -4000]).collect();
    for sr in [44100.0, 48000.0, 96000.0] {
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=0 fil_cutoff=1023",
            st.clone(),
            2,
            40000.0,
            Some("100-29000"),
            sr,
            "",
        );
        r.engine.note_on(0, 0, 0, 72, 1.0);
        let out = r.run(9600);
        let (l, rr) = (f64::from(out[2 * 9000]), f64::from(out[2 * 9000 + 1]));
        assert!(l.is_finite() && rr.is_finite());
        let g = 10f64.powf(-9.43 / 20.0) * 10f64.powf(-5.45 / 20.0) / 32768.0;
        near!(l, 8000.0 * g, 2e-4);
        near!(rr, -4000.0 * g, 2e-4);
    }
}

#[cfg(all(unix, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod fenv {
    // FE_INVALID is 1 on both
    pub const FE_INVALID: i32 = 1;
    extern "C" {
        pub fn feclearexcept(excepts: i32) -> i32;
        pub fn fetestexcept(excepts: i32) -> i32;
    }
}

// No invalid operation (0/0, a NaN into an integer) on the control path: a decay to the level it starts
// at (the defaults: attack and decay levels 127) ends after one sample, as the fork's, and holds there.
#[cfg(all(unix, any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn equal_level_segments() {
    let mut r = Rig::new(
        "ampeg_attack=0 ampeg_decay1=40 ampeg_decay2=40 ampeg_release=40",
        constant(48000, 16384),
        1,
        48000.0,
        Some("100-40000"),
    );
    // SAFETY: the C library's floating-point environment calls, on this thread only
    unsafe { fenv::feclearexcept(0x3f) };
    r.engine.note_on(0, 0, 0, 60, 1.0);
    let out = r.run(4800);
    // SAFETY: as above
    let invalid = unsafe { fenv::fetestexcept(fenv::FE_INVALID) } != 0;
    // an optimised build may convert a float before it knows whether it needs the integer, which raises the flag too
    assert!(!(cfg!(debug_assertions) && invalid));
    near!(20.0 * (f64::from(out[2 * 4000]) / (16384.0 * unit())).log10(), 0.0, 0.01);
    // sustained at full level
}

// Elements 2-8 with the filter thru play 5.625 dB below element 1 (measured: docs/acceptance.md (i));
// with a filter, the element's number changes nothing.
#[test]
fn element_number() {
    for ty in [18, 0] {
        let mut lv = [0.0; 2];
        for number in [1, 2] {
            let el = format!("fil_type={ty} fil_cutoff=1023 fil_keyfollow=64 fileg_depth=0 element_number={number}");
            let mut r = Rig::new(&el, constant(48000, 16384), 1, 48000.0, Some("100-40000"));
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(9600);
            lv[number - 1] = f64::from(o[2 * 9000]);
        }
        near!(20.0 * (lv[1] / lv[0]).log10(), if ty == 18 { -5.625 } else { 0.0 }, 1e-4);
    }
    // a part of more than 8 elements: numbers up to 32 load, and a note starts all 20 regions (a sound written before
    // the limits grew loads unchanged: sound_format)
    let mut text = String::from("oscairn-sampler-sound/0\nsample s\n");
    for e in 0..20 {
        text += &format!("element ampeg_decay1=127 ampeg_decay2=127 element_number={}\n", e + 1);
    }
    for e in 0..20 {
        text += &format!("region key=0-127 root=60 loop=100-40000 sample=0 element={e}\n");
    }
    let mut r = Rig::text(&text, constant(48000, 4000), 48000.0, 48000.0);
    r.engine.note_on(0, 0, 0, 60, 1.0);
    r.run(256);
    assert!(r.engine.element_voices() == 20);
}

// Element selection (the fork's law): cycle per group in element order, random per group about evenly, the switch modes by
// the part's switches 1 and 2, legato never in a poly part. Each element at its own level tells which one played.
#[test]
fn element_selection() {
    const LEVELS: [i32; 4] = [127, 100, 70, 40];
    // (trigger mode, group) per element, levels 127, 100, 70, 40
    let sound = |els: &[(i32, i32)]| {
        let mut t = String::from("oscairn-sampler-sound/0\nsample s\n");
        for (e, (mode, group)) in els.iter().enumerate() {
            t += &format!(
                "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 amp_level={} xa_control={mode} element_group={group} element_number={}\n",
                LEVELS[e],
                e + 1
            );
        }
        for e in 0..els.len() {
            t += &format!("region key=0-127 root=60 element={e} sample=0 loop=0-4410\n");
        }
        t
    };
    // which elements a note plays: a bit per element, from the summed level (the levels' gains are far apart)
    let played = |r: &mut Rig, n: usize| {
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let o = r.run(256);
        let got = f64::from(o[400]) / (16384.0 * unit());
        let (mut best, mut err) = (-1i32, 1e9f64);
        for m in 0..1 << n {
            let mut sum = 0f64;
            for e in 0..n {
                if m >> e & 1 == 1 {
                    sum += f64::from(laws::level_gain(LEVELS[e]))
                        * if e > 0 { 10f64.powf(measured::THRU_ELEMENT_DB / 20.0) } else { 1.0 };
                }
            }
            if (sum - got).abs() < err {
                err = (sum - got).abs();
                best = m;
            }
        }
        best
    };
    {
        // three cycle elements in group 1 and a normal one in group 2
        let t = sound(&[(3, 1), (3, 1), (3, 1), (0, 2)]);
        let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        for k in 0..7 {
            assert!(played(&mut r, 4) == (8 | 1 << (k % 3)));
        }
    }
    {
        // switch modes: off / switch 1 / switch 2, and a legato element that never plays
        let t = sound(&[(5, 1), (6, 1), (7, 1), (1, 1)]);
        let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        assert!(played(&mut r, 4) == 1);
        r.engine.set_control(0, 16, 1.0);
        assert!(played(&mut r, 4) == 2);
        r.engine.set_control(0, 17, 1.0);
        assert!(played(&mut r, 4) == 6);
    }
    {
        // two random elements: one each note, about evenly
        let t = sound(&[(4, 1), (4, 1)]);
        let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        let mut count = [0; 4];
        for _ in 0..400 {
            count[played(&mut r, 2) as usize] += 1;
        }
        assert!(count[3] == 0 && count[1] > 160 && count[2] > 160 && count[0] + count[1] + count[2] == 400);
    }
    // elements past the 32nd, up to the 73rd, are chosen as the first ones are: `mode(e)` and `level(e)` for 73 elements
    let many = |mode: &dyn Fn(i32) -> i32, level: &dyn Fn(i32) -> i32| {
        let mut t = String::from("oscairn-sampler-sound/0\nsample s\n");
        for e in 0..73 {
            t += &format!(
                "element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fil_type=18 amp_level={} xa_control={} element_number={}\n",
                level(e),
                mode(e),
                e + 1
            );
        }
        for e in 0..73 {
            let keys = if mode(e) != 0 || level(e) != 0 { "0-127" } else { "0-0" };
            t += &format!("region key={keys} root=60 element={e} sample=0 loop=0-4410\n");
        }
        t
    };
    let heard = |r: &mut Rig| {
        r.engine.note_on(0, 0, 0, 60, 1.0);
        f64::from(r.run(256)[400]).abs()
    };
    {
        // a cycle of 73: only the 41st and the last are heard, on their own turns, and it starts over after the last
        let t = many(&|_| 3, &|e| if e == 40 || e == 72 { 127 } else { 0 });
        let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
        for k in 0..2 * 73 {
            let want = k % 73 == 40 || k % 73 == 72;
            let got = heard(&mut r) > 0.01;
            assert!(want == got, "cycle of 73, note {k}: {}", if got { "heard" } else { "silent" });
        }
    }
    {
        // plain elements past the 32nd play, with and without a switch element that selects them
        for sw in [0, 6] {
            let t = many(&|e| if e == 70 { sw } else { 0 }, &|e| if e == 70 { 127 } else { 0 });
            let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
            assert!((heard(&mut r) > 0.01) == (sw == 0));
            r.engine.set_control(0, 16, 1.0);
            assert!(heard(&mut r) > 0.01);
        }
    }
    {
        // one of 73 random elements a note, those past the 32nd among them: 41 of the 73 are heard
        let t = many(&|_| 4, &|e| if e >= 32 { 127 } else { 0 });
        let mut r = Rig::text(&t, constant(4410, 16384), 44100.0, 44100.0);
        let mut n = 0;
        let (mut lo, mut hi) = (1e9f64, 0f64);
        for _ in 0..400 {
            let x = heard(&mut r);
            if x > 0.01 {
                n += 1;
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        assert!(n > 180 && n < 270 && hi < 1.01 * lo); // 41 / 73 of 400 is 225; one element at a time, so one level
    }
}

// Mono mode (the part's `mono`; the fork's law, measured there: K54, xa1): a note cuts the sound's other notes'
// element voices (the 6 ms off time); the newest held key starts again when the sounding note ends; legato elements
// play on a note while another key is held (a held key started again counts itself), in a group with a plain element,
// whose plain elements give way. Element 0 is plain and hard left, element 1 legato and hard right: the side that
// sounds tells which one played.
#[test]
fn mono_mode() {
    let sound = |mono: bool| {
        format!(
            "oscairn-sampler-sound/0\n{}sample s\n\
             element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1\n\
             element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=127 xa_control=1\n\
             region key=0-127 root=60 element=0 sample=0 loop=0-4410\n\
             region key=0-127 root=60 element=1 sample=0 loop=0-4410\n",
            if mono { "part mono=1\n" } else { "" }
        )
    };
    let peak =
        |o: &[f32], ch: usize, from: usize| o[2 * from + ch..].iter().step_by(2).fold(0f32, |m, x| m.max(x.abs()));
    {
        // mono: the note alone plays the plain element; a second note while the first is held plays the legato one and
        // the plain one gives way; the held key starts again when the sounding note ends, as a legato note
        let mut r = Rig::text(&sound(true), constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let mut o = r.run(512);
        assert!(peak(&o, 0, 256) > 0.01 && peak(&o, 1, 256) == 0.0);
        r.engine.note_on(1, 0, 0, 62, 1.0);
        o = r.run(1024);
        assert!(peak(&o, 0, 512) == 0.0 && peak(&o, 1, 512) > 0.01); // the legato element plays, the plain one gives way
        assert!(r.engine.element_voices() == 1); // the first note's layer is cut
        assert!(r.engine.output(0).layers == 0 && r.engine.output(1).layers > 0); // the held key's slot is silent
        assert!(r.engine.voice(0).sounding); // but still held: the slot stays on for the restart
        r.engine.note_off(1);
        o = r.run(1024);
        assert!(r.engine.output(0).layers > 0); // the held key started again
        assert!(peak(&o, 0, 512) == 0.0 && peak(&o, 1, 512) > 0.01); // as a legato note
        r.engine.note_off(0); // the sounding note ends: the held key's slot stays on, silent
        r.run(24000);
        assert!(r.engine.voice_count() == 0 && r.engine.element_voices() == 0); // nothing is held, nothing sounds
    }
    {
        // the fork's law counts only the part's elements as a group's plain ones: a legato element in group 1 whose
        // only plain element is in group 2 never plays (the unused element slots are not plain elements)
        let t = "oscairn-sampler-sound/0\npart mono=1\nsample s\n\
                 element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1 element_group=2\n\
                 element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=127 xa_control=1\n\
                 region key=0-127 root=60 element=0 sample=0 loop=0-4410\n\
                 region key=0-127 root=60 element=1 sample=0 loop=0-4410\n";
        let mut r = Rig::text(t, constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(512);
        r.engine.note_on(1, 0, 0, 62, 1.0);
        let o = r.run(1024);
        assert!(peak(&o, 1, 512) == 0.0); // no legato element: its group has no plain element
        assert!(peak(&o, 0, 512) > 0.01); // group 2's plain element plays the new note
    }
    {
        // key-off elements are not selected at the note (the fork's law): a legato note still sounds them at its end
        let t = "oscairn-sampler-sound/0\npart mono=1\nsample s\n\
                 element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 amp_pan=1\n\
                 element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=60 amp_pan=127 xa_control=1\n\
                 element ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=0 xa_control=2\n\
                 region key=0-127 root=60 element=0 sample=0 loop=0-4410\n\
                 region key=0-127 root=60 element=1 sample=0 loop=0-4410\n\
                 region key=0-127 root=60 element=2 sample=0 loop=0-4410\n";
        let mut r = Rig::text(t, constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(512);
        r.engine.note_on(1, 0, 0, 62, 1.0); // legato
        r.run(1024);
        r.engine.note_off(0); // the held, silent key ends first
        r.run(24000);
        let before = r.engine.element_voices();
        r.engine.note_off(1); // the legato note ends: its key-off element starts
        r.run(16);
        assert!(r.engine.element_voices() == before + 1);
    }
    {
        // poly: legato never plays, both notes sound the plain element
        let mut r = Rig::text(&sound(false), constant(4410, 16384), 44100.0, 44100.0);
        r.engine.set_gain(0, 1.0, 0.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let mut o = r.run(512);
        assert!(peak(&o, 0, 256) > 0.01 && peak(&o, 1, 256) == 0.0);
        r.engine.note_on(1, 0, 0, 62, 1.0);
        o = r.run(512);
        assert!(peak(&o, 0, 256) > 0.01 && peak(&o, 1, 256) == 0.0);
        assert!(r.engine.element_voices() == 2);
        r.engine.note_off(0);
        r.engine.note_off(1);
        r.run(4410);
        assert!(r.engine.voice_count() == 0);
    }
}

// Key-on delay (the fork's K52 knots): the element starts that many frames after note-on, on its own frame whatever the
// blocks; a note that ends before the delay leaves no voice and ends its slot.
#[test]
fn key_on_delay() {
    let want = (laws::key_on_delay_seconds(40) * 44100.0).round() as usize; // 1.4259 s
    near!(laws::key_on_delay_seconds(40), 1.4259, 1e-9);
    near!(laws::key_on_delay_seconds(36), (1.0226 + 1.4259) / 2.0, 1e-9);
    for block in [128, 37] {
        let mut r = Rig::with(
            "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 keyon_delay=40",
            constant(4410, 16384),
            1,
            44100.0,
            Some("0-4410"),
            44100.0,
            "",
        );
        r.engine.note_on(0, 0, 0, 60, 1.0);
        assert!(r.engine.voice_count() == 1 && r.engine.element_voices() == 0);
        let o = r.run_with(70000, block, &[]);
        let first = (0..o.len() / 2).find(|&i| o[2 * i] != 0.0);
        assert!(first == Some(want));
    }
    let mut c =
        Rig::with("ampeg_attack=0 keyon_delay=40", constant(4410, 16384), 1, 44100.0, Some("0-4410"), 44100.0, "");
    c.engine.note_on(0, 0, 0, 60, 1.0);
    c.run(22050);
    c.engine.note_off(0); // before the delay: nothing starts, the slot ends
    assert!(c.engine.voice_count() == 0);
    let o = c.run(88200);
    let peak = o.iter().fold(0f64, |p, x| p.max(f64::from(x.abs())));
    assert!(peak == 0.0 && c.engine.element_voices() == 0);
    c.engine.note_on(1, 0, 0, 60, 1.0);
    c.engine.choke(1, 64); // a choke drops the held-back layer too
    assert!(c.engine.voice_count() == 0);
}

// The part's cutoff and resonance offsets (measured): 8 index steps and 2 resonance steps a unit on every element, within
// the limits.
#[test]
fn part_offsets() {
    // The compiled elements are not public, so the values the C++ read (cutoff 528 and resonance 24, cutoff 1023 and 0,
    // depth 16 and -64) are checked as the same sound written with them: the renders are equal, and differ from the
    // sound without the offsets.
    let mut s = 1u32;
    let noise: Vec<i16> = (0..4410)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s as i32 >> 18) as i16
        })
        .collect();
    let sound = |part: &str, e0: &str, e1: &str| {
        format!(
            "oscairn-sampler-sound/0\n{part}sample s\nelement {e0}\nelement {e1}\nregion element=0 sample=0\nregion element=1 sample=0\n"
        )
    };
    let play = |t: &str| {
        let mut r = Rig::text(t, noise.clone(), 44100.0, 44100.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        r.run(4410)
    };
    let offset = play(&sound(
        "part part_cutoff=16 part_resonance=-8 part_feg_depth=-8\n",
        "fil_type=0 fil_cutoff=400 fil_resonance=40 fileg_depth=32",
        "fil_type=0 fil_cutoff=1000 fil_resonance=10 fileg_depth=-60",
    ));
    let written = play(&sound(
        "",
        "fil_type=0 fil_cutoff=528 fil_resonance=24 fileg_depth=16",
        "fil_type=0 fil_cutoff=1023 fil_resonance=0 fileg_depth=-64",
    ));
    let plain = play(&sound(
        "",
        "fil_type=0 fil_cutoff=400 fil_resonance=40 fileg_depth=32",
        "fil_type=0 fil_cutoff=1000 fil_resonance=10 fileg_depth=-60",
    ));
    assert!(offset == written);
    assert!(offset != plain);
}

// A slot cut for a new note: what it would have played next fades over 16 frames, whatever its filter, also when another
// is cut while that fade runs.
#[test]
fn cut_fades() {
    let step = |o: &[f32]| (1..o.len() / 2).map(|i| (o[2 * i] - o[2 * i - 2]).abs()).fold(0.0, f32::max);
    for ty in 0..=20 {
        for sr in [44100.0, 48000.0, 192000.0] {
            let el = format!("ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 fileg_depth=0 fil_type={ty} fil_cutoff=512 fil_resonance=32 eq_type=3");
            let source = sine(44100, 330.0, 44100.0, 16384.0); // beside the notches
            let mut r = Rig::with(&el, source, 1, 44100.0, Some("0-44100"), sr, "");
            r.engine.note_on(0, 0, 0, 60, 1.0);
            r.engine.note_on(1, 0, 0, 60, 1.0);
            r.run(4096);
            let mut held = r.run_with(1024, 1, &[]);
            let peak = held.iter().fold(0.0, |m: f32, x| m.max(x.abs()));
            assert!(peak > 1e-3, "type {ty}");
            // on to a crest, where a cut without a fade steps the most
            while held[held.len() - 2] < 0.95 * peak {
                held.extend(r.run_with(1, 1, &[]));
            }
            let from = held.len() - 2;
            r.engine.cut(0);
            assert!(!r.engine.voice(0).sounding && r.engine.voice(1).sounding);
            held.extend(r.run_with(5, 1, &[]));
            r.engine.cut(1);
            held.extend(r.run_with(24, 1, &[]));
            // two fades of half the crest each, over the tone's own steps
            let most = step(&held[..from]) + peak / 16.0;
            assert!(step(&held[from..]) <= 1.1 * most, "type {ty} at {sr}: {} of {peak}", step(&held[from..]));
            assert!(held[from + 2 * (1 + 5 + 16)..].iter().all(|x| *x == 0.0), "type {ty}");
            assert!(r.engine.idle());
        }
    }
}
