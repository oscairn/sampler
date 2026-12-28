// SPDX-License-Identifier: AGPL-3.0-or-later
//! Controller boxes: sources, destinations, curves.
use oscairn_sample_voice::boxes::{self, Curve};
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::Part;
use oscairn_sample_voice::{lfo, SoundData};

use crate::format::PAD;
use crate::rig::{none, rms_of, sine, sine_cents, Rig};

// The motion sequence lanes (18-21), envelope followers 1-16, A/D and master (22-39), and foot switch (5) as box
// sources (docs/acceptance.md (z)): a lane that is off, a silent follower, or an unpressed foot switch reads 0, so a
// unipolar box adds nothing and a bipolar one holds half its swing below; a driven value moves the box while a note
// holds. Every reference source (0-39) is built; only out-of-range numbers and host-owned destinations are reported.
#[test]
fn motion_lane_sources() {
    let mut bad = Vec::new();
    for src in (18..=21).chain([22, 25, 29, 37, 38, 39]) {
        for pol in [0, 1] {
            let t = format!(
                "oscairn-sampler-sound/0\npart box1_src={src} box1_dst=68 box1_ratio=63 box1_pol={pol}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
            );
            let mut r = Rig::text(&t, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let at0 = if pol == 1 { -49.0 } else { 0.0 };
            // -1: never driven
            for (x, cents) in [(-1.0f32, at0), (0.5, at0 + 49.0), (1.0, at0 + 98.0), (0.0, at0)] {
                if x >= 0.0 {
                    r.engine.set_control(0, src, x);
                }
                let got = sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0);
                if (got - cents).abs() > 0.6 {
                    bad.push(format!("source {src} polarity {pol} at {x:.1}: {got:.2} cents, not {cents:.0}"));
                }
            }
        }
    }
    // Foot switch (source 5): binary switch (off < 0.5 -> 0, on >= 0.5 -> 1024), matching Switch 1/2.
    for pol in [0, 1] {
        let t = format!(
            "oscairn-sampler-sound/0\npart box1_src=5 box1_dst=68 box1_ratio=63 box1_pol={pol}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
        );
        let mut r = Rig::text(&t, sine(44100, 441.0, 44100.0, 16384.0), 44100.0, 44100.0);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let at0 = if pol == 1 { -49.0 } else { 0.0 };
        for (x, cents) in [(-1.0f32, at0), (0.4, at0), (0.5, at0 + 98.0), (1.0, at0 + 98.0), (0.0, at0)] {
            if x >= 0.0 {
                r.engine.set_control(0, 5, x);
            }
            let got = sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0);
            if (got - cents).abs() > 0.6 {
                bad.push(format!("foot switch (5) polarity {pol} at {x:.1}: {got:.2} cents, not {cents:.0}"));
            }
        }
    }
    none(&bad);
    let why = |part: &str| -> String {
        let d = SoundData::from_text(
            format!("oscairn-sampler-sound/0\nsample s\npart {part}\nelement\nregion element=0 sample=0\n").as_bytes(),
        )
        .unwrap();
        let g = gaps(&d);
        assert!(g.len() <= 1);
        g.first().map_or(String::new(), |g| g.why.to_string())
    };
    let source = |src: i32| why(&format!("box1_src={src} box1_dst=68 box1_ratio=32"));
    for src in 0..=39 {
        assert!(source(src).is_empty(), "source {src} should be covered");
    }
    assert!(!source(40).is_empty());
    for dst in [1, 48, 50, 51, 55, 374, 377, 378, 379, 381, 392, 400] {
        assert!(why(&format!("box1_dst={dst} box1_ratio=32")).contains("the host's"));
    }
    for dst in [0, 23, 32, 55] {
        assert!(why(&format!("plfo_dst1={dst} plfo_depth1=32")).contains("the host's"));
    }
    for dst in [24, 31, 56, 63] {
        let w = why(&format!("plfo_dst1={dst} plfo_depth1=32"));
        assert!(!w.is_empty() && !w.contains("the host's"));
    }
    // no destination is both the engine's and the host's
    for dst in 0..=413 {
        assert!(boxes::Dest::of(dst).is_none() || !boxes::host_dest(dst));
    }
    for dst in 0..=127 {
        assert!(lfo::Dest::of(dst).is_none() || !lfo::host_dest(dst));
    }
}

fn rig(part: &str, el: &str) -> Rig {
    let tone = "region key=0-127 root=60 element=0 sample=0 loop=0-44100\n";
    Rig::text(
        &format!(
            "oscairn-sampler-sound/0\npart {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 {el}\n{tone}"
        ),
        sine(44100, 441.0, 44100.0, 16384.0),
        44100.0,
        44100.0,
    )
}

/// Notes on at 60 on every rig, then the same renders compared.
fn note_on(rigs: &mut [&mut Rig]) {
    for x in rigs {
        x.engine.note_on(0, 0, 0, 60, 1.0);
    }
}

// Controller boxes (measured: docs/acceptance.md (l)): the fine tune at the wheel's values, each box truncated
// toward zero before the sum, the sum within the span, the element's switch, the bend as a source; a box on the
// cutoff or the level plays as the static value it lands on.
#[test]
fn controller_boxes() {
    // part, element, wheel, cents
    #[rustfmt::skip]
    let cases = [
        ("box1_dst=68 box1_ratio=63", "", 1.0, 98.0), ("box1_dst=68 box1_ratio=63", "", 64.0 / 127.0, 49.0),
        ("box1_dst=68 box1_ratio=63", "", 56.0 / 127.0, 43.0), ("box1_dst=68 box1_ratio=64 box2_dst=68 box2_ratio=64", "", 16.0 / 127.0, 24.0),
        ("box1_dst=68 box1_ratio=64 box2_dst=68 box2_ratio=64", "", 1.0, 100.0), ("box1_dst=68 box1_ratio=32 box1_pol=1", "", 0.0, -25.0),
        ("box1_dst=67 box1_ratio=-32", "", 64.0 / 127.0, -600.0), ("box1_dst=68 box1_ratio=63", "box_sw1=0", 1.0, 0.0),
        ("box1_dst=68 box1_ratio=63 box1_p1=8", "", 64.0 / 127.0, 16.0),
        // a falling curve: the whole box at rest, nothing at the wheel's top
        ("box1_dst=68 box1_ratio=63 box1_curve=3 box1_p1=1", "", 0.0, 98.0), ("box1_dst=68 box1_ratio=63 box1_curve=3 box1_p1=1", "", 1.0, 0.0),
        // the same with parameter 2 at 2: the top at the wheel's middle
        ("box1_dst=68 box1_ratio=63 box1_curve=3 box1_p1=1 box1_p2=2", "", 0.0, 0.0),
        ("box1_dst=68 box1_ratio=63 box1_curve=3 box1_p1=1 box1_p2=2", "", 64.0 / 127.0, 98.0),
        // a row past the table's 255th; a parameter 2 not measured: the box is left out
        ("box1_dst=68 box1_ratio=63 box1_curve=19 box1_p1=3", "", 64.0 / 127.0, 49.0),
        ("box1_dst=68 box1_ratio=63 box1_curve=5 box1_p2=1", "", 1.0, 0.0),
    ];
    let mut bad = Vec::new();
    for (part, el, wheel, cents) in cases {
        let mut r = rig(part, el);
        r.engine.set_mod_wheel(0, wheel as f32);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        let got = sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0);
        if (got - cents).abs() > 0.6 {
            bad.push(format!("{part} {el} wheel {wheel:.3}: {got:.2} cents, the reference {cents:.0}"));
        }
    }
    none(&bad);
    {
        // the bend as a source (14-bit / 16) with its own bend range of 2 semitones: 12288 -> +100 + 73 (the reference 173.0)
        let mut r = rig("box1_src=0 box1_dst=68 box1_ratio=63", "");
        r.engine.set_pitch_bend(0, 0.5);
        r.engine.note_on(0, 0, 0, 60, 1.0);
        near!(sine_cents(&r.run(22050), 4410, 22050, 441.0, 44100.0), 173.0, 0.6);
    }
    // a cutoff box lands on the static index: base 300, ratio +32 at wheel 64 -> 300 + 2048 x 1024 / 8192
    {
        let mut a = rig("box1_dst=85 box1_ratio=32", "fil_type=0 fil_cutoff=300 fileg_depth=0");
        let mut b = rig("", "fil_type=0 fil_cutoff=556 fileg_depth=0");
        a.engine.set_mod_wheel(0, 64.0 / 127.0);
        note_on(&mut [&mut a, &mut b]);
        assert!(a.run(8192) == b.run(8192));
    }
    {
        // a level box: 100 - trunc(2048 x 128 / 8192) = 68
        let mut a = rig("box1_dst=60 box1_ratio=-16", "amp_level=100");
        let mut b = rig("", "amp_level=68");
        a.engine.set_mod_wheel(0, 1.0);
        note_on(&mut [&mut a, &mut b]);
        let (x, y) = (a.run(8192), b.run(8192));
        near!(20.0 * (rms_of(&x, 4096, 8192) / rms_of(&y, 4096, 8192)).log10(), 0.0, 1e-4);
    }
    {
        // the filter envelope's depth, read at note-on: 64 + trunc(4096 x 64 / 8192) = 96 (raw +32) at wheel 127, ratio +32; a
        // wheel moved while the note holds changes nothing
        let env = "fil_type=0 fil_cutoff=300 fil_keyfollow=64 fileg_hold_level=255 fileg_attack_level=255 fileg_decay1_level=255 fileg_decay2_level=255 ";
        let mut a = rig("box1_dst=79 box1_ratio=32", &format!("{env}fileg_depth=0"));
        let mut b = rig("", &format!("{env}fileg_depth=32"));
        a.engine.set_mod_wheel(0, 1.0);
        note_on(&mut [&mut a, &mut b]);
        assert!(a.run(8192) == b.run(8192));
        a.engine.set_mod_wheel(0, 0.0);
        assert!(a.run(8192) == b.run(8192));
    }
    {
        // filter cutoff scaling: offsets of +64 at every break point move cutoff 512 by 3.125 x 64 = 200 index steps; -64 to
        // +64 between break points 36 and 48 is 0 at key 42
        let mut a = rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64 fil_scaling_offset1=64 fil_scaling_offset2=64 fil_scaling_offset3=64 fil_scaling_offset4=64");
        let mut b = rig("", "fil_type=0 fil_cutoff=712 fil_keyfollow=64");
        let mut c =
            rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64 fil_scaling_offset1=-64 fil_scaling_offset2=64");
        let mut d = rig("", "fil_type=0 fil_cutoff=512 fil_keyfollow=64");
        note_on(&mut [&mut a, &mut b]);
        for x in [&mut c, &mut d] {
            x.engine.note_on(0, 0, 0, 42, 1.0);
        }
        assert!(a.run(8192) == b.run(8192));
        assert!(c.run(8192) == d.run(8192));
    }
    {
        // the amplitude envelope's attack (read at note-on) and release (read at the note-off) boxes, span 128: the wheel at 127
        // through ratio -16 takes attack 80 to 48, through +16 release 40 to 72
        let mut a = rig("box1_dst=75 box1_ratio=-16 box2_dst=78 box2_ratio=16", "ampeg_attack=80 ampeg_release=40");
        let mut b = rig("", "ampeg_attack=48 ampeg_release=72");
        a.engine.set_mod_wheel(0, 1.0);
        note_on(&mut [&mut a, &mut b]);
        assert!(a.run(22050) == b.run(22050));
        for x in [&mut a, &mut b] {
            x.engine.note_off(0);
        }
        assert!(a.run(22050) == b.run(22050));
    }
    {
        // the filter envelope's attack (destination 81) and decay 1 (82) boxes, span 128, read at note-on: the takes
        // (data/measurements/box-dest-81-82-2026-12-05) at base 32 read ratio +16 at wheel 64 as +16 steps, +32 at wheel 64
        // and +16 at wheel 127 as +32, the wheel at 0 as nothing; a static index is the same sound
        let env = "fil_type=0 fil_cutoff=200 fil_keyfollow=64 fileg_depth=32 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=0 fileg_decay2_level=0 ";
        // dst, ratio, wheel, steps
        #[rustfmt::skip]
        let cases = [
            (81, 16, 64.0 / 127.0, 16), (81, 32, 64.0 / 127.0, 32), (81, 16, 1.0, 32), (81, 16, 0.0, 0),
            (82, 16, 64.0 / 127.0, 16), (82, 32, 64.0 / 127.0, 32), (82, 16, 1.0, 32), (82, 16, 0.0, 0),
        ];
        for (dst, ratio, wheel, steps) in cases {
            let mut a = rig(
                &format!("box1_dst={dst} box1_ratio={ratio}"),
                &format!(
                    "{env}fileg_attack={} fileg_decay1={}",
                    if dst == 81 { "32" } else { "0" },
                    if dst == 82 { "32" } else { "0" }
                ),
            );
            let mut b = rig(
                "",
                &format!(
                    "{env}fileg_attack={} fileg_decay1={}",
                    if dst == 81 { (32 + steps).to_string() } else { "0".into() },
                    if dst == 82 { (32 + steps).to_string() } else { "0".into() }
                ),
            );
            a.engine.set_mod_wheel(0, wheel as f32);
            note_on(&mut [&mut a, &mut b]);
            assert!(a.run(44100) == b.run(44100));
        }
        // two boxes on 81 sum (16 + 16 at wheel 64 from base 32: index 64; the takes' esp4/b81x2_a32_w064), and past 127
        // the time plays as 127 (32 + 32 at wheel 127 from base 120; not measured: the byte plus the box
        // sum clamps; the time scaling clamps too, so this case holds without the clamp in cenv)
        let two = "box1_dst=81 box1_ratio=16 box2_src=1 box2_dst=81 box2_ratio=16";
        for (base, wheel, steady) in [(32, 64.0 / 127.0, 64), (120, 1.0, 127)] {
            let mut a = rig(two, &format!("{env}fileg_attack={base} fileg_decay1=0"));
            let mut b = rig("", &format!("{env}fileg_attack={steady} fileg_decay1=0"));
            a.engine.set_mod_wheel(0, wheel as f32);
            note_on(&mut [&mut a, &mut b]);
            assert!(a.run(44100) == b.run(44100));
        }
    }
    {
        // the amplitude envelope's decay 1 (destination 76) and decay 2 (77) boxes, span 128, read at note-on: a box at
        // ratio +16 at wheel 64 and +32 at wheel 64 or +16 at 127 plays as the static index 16 or 32 steps higher, the
        // wheel at 0 as the base; two boxes on one destination sum; a static index is the same sound
        let env = "ampeg_attack=0 ampeg_decay1=32 ampeg_decay2=32 ampeg_decay1_level=0 ampeg_decay2_level=0 ";
        // 77: decay 1 holds the level (127) so that decay 2's time alone shapes the fall (a decay 2 between equal levels is silent)
        let env77 = "ampeg_attack=0 ampeg_decay1=0 ampeg_decay2=32 ampeg_decay1_level=127 ampeg_decay2_level=0 ";
        #[rustfmt::skip]
        let cases = [
            (76, 16, 64.0 / 127.0, 16), (76, 32, 64.0 / 127.0, 32), (76, 16, 1.0, 32), (76, 16, 0.0, 0),
            (77, 16, 64.0 / 127.0, 16), (77, 32, 64.0 / 127.0, 32), (77, 16, 1.0, 32), (77, 16, 0.0, 0),
        ];
        for (dst, ratio, wheel, steps) in cases {
            let base = if dst == 76 { env } else { env77 };
            let mut a = rig(&format!("box1_dst={dst} box1_ratio={ratio}"), base);
            let mut b =
                rig("", &format!("{base}{}{}", if dst == 76 { "ampeg_decay1=" } else { "ampeg_decay2=" }, 32 + steps));
            a.engine.set_mod_wheel(0, wheel as f32);
            note_on(&mut [&mut a, &mut b]);
            assert!(a.run(44100) == b.run(44100));
        }
        // two boxes on 76 sum (16 + 16 at wheel 64 from base 32: index 64)
        {
            let two = "box1_dst=76 box1_ratio=16 box2_src=1 box2_dst=76 box2_ratio=16";
            let mut a = rig(two, &format!("{env}ampeg_decay1=32 ampeg_decay2=32"));
            let mut b = rig("", &format!("{env}ampeg_decay1=64 ampeg_decay2=32"));
            a.engine.set_mod_wheel(0, 64.0 / 127.0);
            note_on(&mut [&mut a, &mut b]);
            assert!(a.run(44100) == b.run(44100));
        }
    }
    {
        // the filter envelope's decay 2 (destination 83) box, span 128, read at note-on: the same cases as 81 and 82
        let env = "fil_type=0 fil_cutoff=200 fil_keyfollow=64 fileg_depth=32 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=255 fileg_decay2_level=0 fileg_attack=0 fileg_decay1=0 ";
        for (ratio, wheel, steps) in [(16, 64.0 / 127.0, 16), (32, 64.0 / 127.0, 32), (16, 1.0, 32), (16, 0.0, 0)] {
            let mut a = rig(&format!("box1_dst=83 box1_ratio={ratio}"), &format!("{env}fileg_decay2=32"));
            let mut b = rig("", &format!("{env}fileg_decay2={}", 32 + steps));
            a.engine.set_mod_wheel(0, wheel as f32);
            note_on(&mut [&mut a, &mut b]);
            assert!(a.run(44100) == b.run(44100));
        }
    }
    {
        // the filter envelope's release time (destination 84) box, span 128, read at the note-off: the wheel moved while
        // the note holds is the value the release uses (as 78), and the static index it lands on is the same sound
        let env = "fil_type=0 fil_cutoff=300 fil_keyfollow=64 fileg_depth=63 fileg_hold_level=0 fileg_attack_level=255 fileg_decay1_level=0 fileg_decay2_level=0 fileg_release_level=0 fileg_attack=64 fileg_hold=0 fileg_decay1=0 fileg_decay2=0 fileg_release=127 ";
        for (ratio, wheel, steps) in [(16, 64.0 / 127.0, 16), (32, 64.0 / 127.0, 32), (16, 1.0, 32), (16, 0.0, 0)] {
            let mut a = rig(&format!("box1_dst=84 box1_ratio={ratio}"), &format!("{env}fileg_release=64"));
            let mut b = rig("", &format!("{env}fileg_release={}", 64 + steps));
            note_on(&mut [&mut a, &mut b]);
            a.engine.set_mod_wheel(0, wheel as f32); // the wheel moves while the note holds, before the note-off
            for x in [&mut a, &mut b] {
                x.run(4410);
            }
            for x in [&mut a, &mut b] {
                x.engine.note_off(0);
            }
            assert!(a.run(44100) == b.run(44100));
        }
        // the wheel at 64 at the note-on and at 0 at the note-off leaves the base: the value at the note-off counts
        let mut a = rig("box1_dst=84 box1_ratio=16", &format!("{env}fileg_release=64"));
        let mut b = rig("", &format!("{env}fileg_release=64"));
        a.engine.set_mod_wheel(0, 64.0 / 127.0);
        note_on(&mut [&mut a, &mut b]);
        a.engine.set_mod_wheel(0, 0.0);
        for x in [&mut a, &mut b] {
            x.run(4410);
        }
        for x in [&mut a, &mut b] {
            x.engine.note_off(0);
        }
        assert!(a.run(44100) == b.run(44100));
    }
}

// Box source 2 (channel pressure; measured 2026-12-05, data/measurements/box-source-2-2026-12-05): pressure enters a
// box through the same map as the wheel (acceptance (l)) and moves it while the note holds. The fine tune at ratio +63
// reads the law's cents at the takes' values, and the sound is not reported by gaps().
#[test]
fn box_source_2_pressure() {
    let rig = |part: &str, sr: f64| {
        Rig::text(
            &format!(
                "oscairn-sampler-sound/0\npart {part}\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\nregion key=0-127 root=60 element=0 sample=0 loop=0-44100\n"
            ),
            sine(44100, 441.0, 44100.0, 16384.0),
            44100.0,
            sr,
        )
    };
    // the takes' values and the law's cents (acceptance (l): c = 8 v up to 64, then 512 + (v - 64) x 512 / 63; output
    // (c + o - 1024) x ratio / 8, o 1024 unipolar; the fine tune moves by trunc(output x 100 / 8192))
    let values = [0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88, 96, 104, 112, 120, 127];
    let cents = [0, 6, 12, 18, 24, 30, 36, 43, 49, 55, 61, 67, 74, 80, 86, 92, 98];
    let mut bad = Vec::new();
    for sr in [44100.0, 96000.0] {
        // the law is in cents: the same at another host rate
        for k in 0..17 {
            let mut r = rig("box1_src=2 box1_dst=68 box1_ratio=63", sr);
            r.engine.set_pressure(0, values[k] as f32 / 127.0);
            r.engine.note_on(0, 0, 0, 60, 1.0);
            let o = r.run(22050);
            let got = sine_cents(&o, 4410, 22050, 441.0, sr);
            if (got - f64::from(cents[k])).abs() > 0.6 {
                bad.push(format!("pressure {} at {sr:.0} Hz: {got:.2} cents, the law {}", values[k], cents[k]));
            }
        }
    }
    none(&bad);
    {
        // covered: gaps() reports nothing for a box on source 2
        let d = SoundData::from_text(
            b"oscairn-sampler-sound/0\npart box1_src=2 box1_dst=68 box1_ratio=63\nsample s\nelement\nregion element=0 sample=0\n",
        )
        .unwrap();
        assert!(gaps(&d).is_empty());
    }
}

/// The C++ curve id: -1 not measured, 0 linear, else the row's place from 1.
fn curve_id(bank: i32, kind: i32, p1: i32, p2: i32) -> i32 {
    match Curve::of(bank, kind, p1, p2) {
        None => -1,
        Some(Curve::Linear) => 0,
        Some(Curve::Measured(k)) => i32::from(k) + 1,
    }
}

/// A curve at a wheel value (the curve must be measured).
fn curve_at(id: i32, c: f32) -> f32 {
    if id <= 0 {
        c
    } else {
        Curve::Measured(id as u16 - 1).at(c)
    }
}

// The box curves (the measured table, at the wheel's 128 values): through the controllers' map each lands on its values
// at the wheel's values, straight between; against the published numbers (each curve's sum over the 128 values, and points the
// three engines' tests read alike); the linear curve as before; a curve not measured still reported, a measured one not.
#[test]
fn box_curves() {
    // type, p1, p2, sum
    #[rustfmt::skip]
    let published = [
        (0, 0, 0, 121352), (0, 1, 0, 109136), (0, 2, 0, 97497), (0, 3, 0, 88232), (0, 4, 0, 77913), (0, 6, 0, 52733), (0, 7, 0, 42455),
        (0, 8, 0, 33265), (0, 9, 0, 21722), (0, 10, 0, 9633), (1, 0, 0, 81977), (1, 2, 0, 76181), (1, 3, 0, 72668), (1, 4, 0, 69063),
        (1, 6, 0, 61567), (1, 7, 0, 57973), (2, 0, 2, 113591), (2, 0, 3, 105362), (2, 0, 4, 97134), (2, 1, 2, 107159),
        (2, 2, 0, 104448), (2, 2, 1, 103865), (2, 2, 2, 100738), (2, 2, 3, 92510), (2, 3, 1, 91064), (2, 4, 1, 78265),
        (2, 5, 1, 65464), (2, 5, 2, 65392), (2, 5, 4, 65249), (2, 6, 1, 52665), (2, 6, 2, 52593), (2, 6, 3, 52521), (2, 6, 4, 59133),
        (2, 7, 2, 39792), (2, 7, 3, 44619), (2, 8, 1, 27065), (2, 8, 2, 30082), (2, 8, 3, 38238), (2, 8, 4, 46392), (2, 9, 1, 15552),
        (2, 9, 2, 23708), (2, 9, 3, 31864), (2, 9, 4, 40019), (2, 10, 1, 9180), (2, 10, 2, 17335), (2, 10, 3, 25490),
        (2, 10, 4, 33646), (3, 1, 0, 11402), (3, 2, 0, 16845), (3, 4, 0, 29549), (3, 5, 0, 36793), (3, 6, 0, 35797),
        (3, 7, 0, 35075), (4, 0, 0, 76052), (4, 2, 0, 71571), (4, 6, 0, 75917), (4, 7, 0, 86689), (4, 8, 0, 97965), (4, 9, 0, 108838),
        (9, 0, 0, 66393), (10, 0, 0, 65116), (10, 12, 0, 65957), (11, 1, 0, 11264), (11, 8, 0, 10240), (14, 0, 0, 86186),
        (15, 0, 0, 67285), (16, 2, 0, 22980), (16, 3, 0, 24276), (16, 4, 0, 31361), (16, 6, 0, 39852), (16, 7, 0, 44721),
        (16, 8, 0, 50717), (16, 9, 0, 58706), (16, 10, 0, 62588), (17, 0, 0, 131072), (18, 4, 0, 83552), (18, 7, 0, 43916),
        (18, 8, 0, 27333), (19, 0, 0, 65024), (19, 1, 0, 65024), (19, 2, 0, 65152),
    ];
    let sum_of = |id: i32| (0..128).map(|v| curve_at(id, boxes::source(v)) as i64).sum::<i64>();
    let mut bad = Vec::new();
    for (ty, p1, p2, want) in published {
        let id = curve_id(0, ty, p1, p2);
        let sum = if id > 0 { sum_of(id) } else { 0 };
        if id <= 0 || sum != want {
            bad.push(format!("curve ({ty}, {p1}, {p2}): id {id}, sum {sum}"));
        }
    }
    none(&bad);
    assert!(curve_id(0, 0, 11, 0) < 0);
    let at = |ty, p1, p2, v| curve_at(curve_id(0, ty, p1, p2), boxes::source(v));
    assert!(at(0, 8, 0, 0) == 0.0 && at(0, 8, 0, 32) == 64.0 && at(0, 8, 0, 64) == 171.0 && at(0, 8, 0, 96) == 390.0);
    assert!(at(0, 1, 0, 8) == 433.0 && at(0, 1, 0, 64) == 939.0 && at(0, 1, 0, 120) == 1019.0);
    assert!(
        at(2, 6, 1, 56) == 0.0 && at(2, 6, 1, 64) == 128.0 && at(2, 6, 1, 72) == 384.0 && at(2, 6, 1, 127) == 1024.0
    );
    assert!(at(3, 1, 0, 8) == 657.0 && at(3, 1, 0, 32) == 1.0 && at(3, 1, 0, 127) == 0.0);
    assert!(at(10, 0, 0, 0) == 0.0 && at(10, 0, 0, 64) == 1024.0 && at(10, 0, 0, 120) == 103.0);
    assert!(
        at(18, 4, 0, 16) == 341.0
            && at(18, 4, 0, 31) == 341.0
            && at(18, 4, 0, 32) == 541.0
            && at(17, 0, 0, 100) == 1024.0
    );
    // measured later: a jagged one, a window, a triangle, a falling one to 0, one flattening at about half, a ramp
    assert!(
        at(16, 9, 0, 8) == 780.0 && at(16, 9, 0, 16) == 104.0 && at(16, 9, 0, 24) == 804.0 && at(16, 9, 0, 64) == 707.0
    );
    assert!(
        at(11, 1, 0, 10) == 0.0 && at(11, 1, 0, 11) == 1024.0 && at(11, 1, 0, 21) == 1024.0 && at(11, 1, 0, 22) == 0.0
    );
    assert!(
        at(14, 0, 0, 32) == 763.0 && at(14, 0, 0, 63) == 0.0 && at(14, 0, 0, 64) == 0.0 && at(14, 0, 0, 96) == 763.0
    );
    assert!(at(4, 0, 0, 64) == 601.0 && at(4, 0, 0, 126) == 8.0 && at(4, 0, 0, 127) == 0.0);
    assert!(at(15, 0, 0, 1) == 242.0 && at(15, 0, 0, 64) == 548.0 && at(15, 0, 0, 127) == 552.0);
    assert!(at(2, 3, 1, 0) == 0.0 && at(2, 3, 1, 32) == 304.0 && at(2, 3, 1, 48) == 812.0 && at(2, 3, 1, 64) == 1024.0);
    assert!(curve_id(0, 3, 1, 7) < 0); // parameter 2 shapes type 3
    let i = curve_id(0, 0, 8, 0); // halfway between the wheel's 64 and 65 (c 512 and 520)
    assert!(curve_at(i, 516.0) == (curve_at(i, 512.0) + curve_at(i, 520.0)) / 2.0);
    assert!(curve_id(0, 0, 5, 0) == 0 && Curve::Linear.at(516.5) == 516.5 && Curve::Linear.at(1024.0) == 1024.0); // linear
    let c50 = curve_id(0, 5, 0, 0);
    assert!(
        curve_at(c50, 0.0) == 512.0
            && curve_at(c50, boxes::source(32)) == 1024.0
            && curve_at(c50, boxes::source(96)) == 0.0
            && curve_at(c50, 1024.0) == 512.0
    );
    // 63 additional bank-0 curves used across the stock sample parts (issue #88)
    #[rustfmt::skip]
    let stock_added = [
        (1, 1, 0, 79181), (1, 5, 0, 65249), (1, 9, 0, 51501), (1, 10, 0, 48731), (2, 0, 0, 130048), (2, 0, 1, 121820),
        (2, 1, 0, 116736), (2, 1, 1, 115387), (2, 1, 3, 98931), (2, 1, 4, 90702), (2, 2, 4, 84280), (2, 3, 0, 91136),
        (2, 3, 2, 90992), (2, 3, 3, 86062), (2, 4, 0, 78848), (2, 4, 2, 78193), (2, 5, 0, 65536), (2, 5, 3, 65320),
        (2, 7, 0, 39936), (2, 7, 1, 39864), (2, 7, 4, 52774), (2, 8, 0, 27648), (2, 9, 0, 14336), (2, 10, 0, 2048),
        (3, 0, 0, 7772), (3, 3, 0, 22291), (3, 8, 0, 34739), (3, 9, 0, 34528), (3, 10, 0, 34432), (4, 10, 0, 119761),
        (5, 1, 0, 52052), (5, 3, 0, 48046), (5, 6, 0, 51790), (5, 7, 0, 59813), (6, 1, 0, 52529), (6, 10, 0, 78770),
        (8, 0, 0, 67802), (8, 4, 0, 66595), (11, 0, 0, 11264), (11, 2, 0, 10240), (11, 3, 0, 11264), (11, 4, 0, 11264),
        (11, 5, 0, 10240), (11, 6, 0, 11264), (11, 7, 0, 11264), (11, 9, 0, 11264), (12, 1, 0, 124011), (12, 2, 0, 118084),
        (12, 4, 0, 105837), (13, 0, 0, 67763), (13, 2, 0, 67694), (13, 3, 0, 67594), (13, 7, 0, 67445), (13, 8, 0, 67458),
        (13, 9, 0, 67358), (14, 1, 0, 85930), (15, 1, 0, 69994), (15, 4, 0, 70179), (16, 0, 0, 13181), (16, 5, 0, 33449),
        (18, 1, 0, 112254), (18, 5, 0, 69191), (19, 3, 0, 65237),
    ];
    let mut bad = Vec::new();
    for (ty, p1, p2, want) in stock_added {
        let id = curve_id(0, ty, p1, p2);
        let sum = if id > 0 { sum_of(id) } else { 0 };
        if id <= 0 || sum != want {
            bad.push(format!("curve ({ty}, {p1}, {p2}): id {id}, sum {sum}"));
        }
    }
    none(&bad);
    assert!(at(3, 8, 0, 0) == 1024.0 && at(3, 8, 0, 32) == 588.0 && at(3, 8, 0, 127) == 0.0);
    assert!(at(19, 3, 0, 0) == 0.0 && at(19, 3, 0, 64) == 512.0 && at(19, 3, 0, 127) == 1024.0);
    assert!(curve_id(0, 19, 3, 0) == 320); // past 255: a row's place does not fit a byte
    assert!(curve_id(0, 5, 2, 0) < 0 && curve_id(0, 2, 0, 5) < 0 && curve_id(1, 0, 8, 0) < 0); // not measured
    let mut d = SoundData::from_text(PAD.as_bytes()).unwrap();
    d.part[Part::Box1Dst] = 68;
    d.part[Part::Box1Ratio] = 63;
    d.part[Part::Box1Curve] = 3;
    d.part[Part::Box1P1] = 1;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Curve] = 5;
    d.part[Part::Box1P1] = 0;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Curve] = 5;
    d.part[Part::Box1P1] = 1;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Curve] = 19;
    d.part[Part::Box1P1] = 3;
    assert!(gaps(&d).is_empty());
    d.part[Part::Box1Curve] = 5;
    d.part[Part::Box1P1] = 2;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box1Curve as usize));
}

/// A measured curve's values at the wheel's 0, 32, 64, 96 and 127.
fn points(kind: i32, p1: i32, p2: i32) -> [f32; 5] {
    let id = curve_id(0, kind, p1, p2);
    assert!(id > 0, "({kind}, {p1}, {p2}) is measured");
    [0, 32, 64, 96, 127].map(|v| curve_at(id, boxes::source(v)))
}

// The curves that start at the top (type 4 with 2 at 617) come down to 0, not below it, some up again, and type 17 stays at
// the top: measured against a take without a box, at the wheel's 0, 32, 64, 96 and 127.
#[test]
fn falling_curves() {
    #[rustfmt::skip]
    let rows: [(i32, i32, i32, [i16; 5]); 19] = [
        (3, 1, 0, [1024, 1, 0, 0, 0]), (3, 2, 0, [1024, 43, 0, 0, 0]), (3, 4, 0, [1024, 377, 19, 0, 0]),
        (3, 5, 0, [1024, 540, 79, 3, 0]), (3, 6, 0, [1024, 549, 37, 1, 0]), (3, 7, 0, [1024, 567, 11, 0, 0]),
        (4, 0, 0, [1024, 918, 601, 296, 0]), (4, 2, 0, [617, 918, 601, 296, 0]),
        (10, 12, 0, [1024, 483, 0, 549, 1022]), (14, 0, 0, [1024, 763, 0, 763, 1024]),
        (16, 2, 0, [1024, 682, 707, 0, 0]), (16, 3, 0, [1024, 682, 707, 0, 0]), (16, 4, 0, [1024, 682, 707, 0, 0]),
        (16, 6, 0, [1024, 682, 707, 0, 0]), (16, 7, 0, [1024, 682, 707, 0, 0]), (16, 8, 0, [1024, 682, 707, 0, 0]),
        (16, 9, 0, [1024, 682, 707, 1024, 926]), (16, 10, 0, [1024, 682, 8, 1024, 926]),
        (17, 0, 0, [1024, 1024, 1024, 1024, 1024]),
    ];
    for (kind, p1, p2, want) in rows {
        assert_eq!(points(kind, p1, p2), want.map(f32::from), "({kind}, {p1}, {p2})");
    }
}

// Parameter 2 above 0 on the types that use it (type 2's older ones are in `box_curves`), at the same wheel values; types 0,
// 10, 16 and 17 read the same whatever it is; one not measured is reported, not played as parameter 2 at 0.
#[test]
fn parameter_2_curves() {
    #[rustfmt::skip]
    let rows: [(i32, i32, i32, [i16; 5]); 175] = [
        (1, 0, 1, [0, 61, 813, 982, 1024]), (1, 0, 2, [0, 49, 517, 977, 1024]), (1, 0, 3, [0, 43, 213, 965, 1024]),
        (1, 0, 4, [0, 40, 150, 925, 1024]), (1, 2, 1, [0, 125, 676, 929, 1024]), (1, 2, 2, [0, 107, 514, 920, 1024]),
        (1, 2, 3, [0, 97, 350, 903, 1024]), (1, 2, 4, [0, 92, 285, 858, 1024]), (1, 3, 2, [0, 151, 513, 877, 1024]),
        (1, 3, 4, [0, 135, 366, 824, 1024]), (1, 4, 1, [0, 212, 556, 834, 1024]), (1, 4, 2, [0, 201, 513, 828, 1024]),
        (1, 4, 4, [0, 189, 443, 796, 1024]), (1, 6, 1, [0, 296, 480, 706, 1024]), (1, 6, 2, [0, 311, 512, 717, 1024]),
        (1, 7, 2, [0, 362, 512, 667, 1024]), (1, 7, 4, [0, 410, 615, 743, 1024]), (1, 8, 2, [0, 405, 512, 622, 1024]),
        (1, 8, 4, [0, 487, 649, 734, 1024]), (1, 9, 3, [0, 497, 594, 654, 1024]),
        (1, 10, 1, [0, 385, 422, 491, 1024]), (1, 10, 2, [0, 463, 512, 562, 1024]),
        (2, 0, 1, [0, 1024, 1024, 1024, 1024]), (2, 1, 1, [0, 1024, 1024, 1024, 1024]),
        (2, 1, 3, [0, 528, 1024, 1024, 1024]), (2, 1, 4, [0, 416, 845, 1024, 1024]),
        (2, 2, 4, [0, 360, 723, 1024, 1024]), (2, 3, 2, [0, 408, 918, 1024, 1024]),
        (2, 3, 3, [0, 376, 755, 1024, 1024]), (2, 4, 2, [0, 208, 715, 1024, 1024]),
        (2, 5, 3, [0, 176, 512, 853, 1024]), (2, 7, 1, [0, 0, 0, 747, 1024]), (2, 7, 4, [0, 72, 392, 715, 1024]),
        (3, 1, 1, [1, 1024, 1, 0, 0]), (3, 1, 2, [0, 1, 1024, 1, 0]), (3, 1, 4, [0, 0, 0, 1, 1024]),
        (3, 2, 1, [43, 1024, 43, 0, 0]), (3, 2, 2, [0, 43, 1024, 39, 0]), (3, 2, 3, [0, 0, 43, 1023, 45]),
        (3, 2, 4, [0, 0, 0, 49, 1024]), (3, 3, 1, [173, 1024, 173, 1, 0]), (3, 3, 2, [0, 172, 1024, 163, 0]),
        (3, 4, 2, [0, 365, 1024, 353, 0]), (3, 4, 4, [0, 0, 19, 392, 1024]), (3, 5, 2, [0, 499, 1024, 488, 1]),
        (3, 5, 3, [0, 76, 538, 1024, 541]), (3, 5, 4, [0, 3, 80, 553, 1024]), (3, 6, 2, [0, 531, 1024, 515, 0]),
        (3, 6, 4, [0, 1, 38, 569, 1024]), (3, 7, 2, [0, 562, 1024, 537, 0]), (3, 7, 3, [0, 11, 566, 1024, 573]),
        (3, 7, 4, [0, 0, 12, 597, 1024]), (3, 8, 4, [0, 0, 3, 629, 1024]), (4, 0, 1, [1024, 1024, 755, 368, 0]),
        (4, 0, 2, [1024, 1024, 1024, 496, 0]), (4, 1, 2, [820, 926, 1024, 496, 0]),
        (4, 1, 4, [820, 885, 942, 1007, 0]), (4, 2, 2, [617, 820, 1024, 496, 0]), (4, 2, 3, [617, 772, 926, 755, 0]),
        (4, 3, 1, [408, 877, 755, 368, 0]), (4, 3, 3, [408, 642, 869, 755, 0]), (4, 5, 2, [0, 512, 1024, 496, 0]),
        (4, 5, 4, [0, 304, 617, 926, 0]), (4, 6, 2, [0, 512, 1024, 609, 208]), (4, 6, 4, [0, 304, 617, 926, 208]),
        (4, 7, 4, [0, 304, 617, 926, 408]), (4, 8, 1, [0, 780, 918, 763, 617]), (4, 8, 3, [0, 384, 772, 918, 617]),
        (4, 8, 4, [0, 304, 617, 926, 617]), (4, 9, 1, [0, 780, 975, 893, 820]), (4, 9, 2, [0, 512, 1024, 918, 820]),
        (4, 9, 3, [0, 384, 772, 967, 820]), (4, 10, 4, [0, 304, 617, 926, 1024]),
        (5, 0, 3, [512, 515, 518, 572, 512]), (5, 0, 4, [512, 1024, 504, 5, 512]),
        (5, 2, 2, [512, 187, 872, 572, 369]), (5, 8, 2, [512, 1020, 288, 1009, 518]),
        (5, 9, 2, [512, 761, 653, 455, 46]), (5, 10, 4, [512, 916, 739, 848, 612]),
        (6, 1, 4, [512, 690, 464, 16, 504]), (7, 2, 4, [0, 593, 280, 942, 536]), (7, 3, 4, [0, 601, 224, 967, 400]),
        (8, 0, 1, [0, 188, 541, 875, 1024]), (9, 0, 4, [1024, 758, 499, 242, 0]), (9, 1, 1, [0, 387, 761, 683, 144]),
        (11, 0, 4, [1024, 1024, 0, 0, 0]), (11, 3, 1, [0, 1024, 0, 0, 0]), (11, 4, 4, [0, 0, 1024, 0, 0]),
        (11, 8, 4, [0, 0, 0, 1024, 1024]), (11, 8, 5, [0, 0, 0, 1024, 1024]), (11, 11, 5, [0, 0, 0, 0, 1024]),
        (12, 1, 4, [0, 1024, 1024, 650, 0]), (13, 0, 4, [0, 280, 544, 796, 1024]),
        (13, 1, 2, [0, 232, 536, 845, 1024]), (13, 1, 3, [0, 280, 544, 804, 1024]),
        (13, 4, 2, [0, 136, 528, 934, 1024]), (13, 4, 4, [0, 416, 520, 642, 1015]),
        (13, 5, 1, [0, 272, 552, 780, 1024]), (14, 0, 3, [1024, 763, 0, 440, 400]),
        (14, 0, 4, [1024, 763, 0, 336, 192]), (14, 1, 4, [1024, 432, 328, 40, 24]),
        (14, 4, 2, [1024, 609, 56, 96, 0]), (15, 0, 1, [0, 509, 543, 550, 552]), (15, 0, 2, [0, 395, 508, 540, 549]),
        (15, 0, 3, [0, 273, 458, 531, 549]), (15, 0, 4, [0, 144, 395, 521, 549]), (15, 1, 2, [0, 511, 549, 552, 552]),
        (15, 1, 3, [0, 416, 538, 552, 552]), (15, 1, 4, [0, 248, 512, 551, 552]), (15, 3, 4, [0, 649, 568, 552, 552]),
        (15, 4, 1, [0, 632, 534, 537, 556]), (15, 5, 1, [0, 740, 471, 490, 596]), (15, 5, 4, [0, 928, 841, 686, 596]),
        (18, 0, 2, [0, 922, 992, 992, 992]), (18, 4, 1, [0, 451, 741, 922, 1024]),
        (18, 4, 2, [0, 451, 741, 922, 992]), (18, 7, 1, [0, 0, 341, 617, 1024]), (18, 7, 2, [0, 0, 200, 617, 992]),
        (18, 8, 1, [0, 0, 200, 451, 1024]), (19, 0, 1, [0, 256, 512, 784, 1024]),
        (19, 0, 2, [0, 256, 512, 776, 1024]), (19, 0, 3, [0, 256, 512, 773, 1024]),
        (19, 1, 1, [0, 256, 512, 768, 1024]), (19, 1, 3, [0, 256, 512, 768, 1024]),
        (19, 2, 1, [0, 258, 512, 786, 1024]), (19, 2, 4, [0, 256, 512, 772, 1024]),
        // 49 more that the stock sample parts use (issue #88)
        (1, 1, 1, [0, 90, 743, 960, 1024]), (1, 1, 2, [0, 74, 515, 952, 1024]), (1, 1, 4, [0, 62, 214, 891, 1024]),
        (1, 5, 1, [0, 256, 512, 772, 1024]), (1, 9, 2, [0, 438, 512, 589, 1024]), (1, 10, 4, [0, 603, 688, 724, 1024]),
        (3, 0, 2, [0, 0, 1024, 0, 0]), (3, 0, 4, [0, 0, 0, 0, 1024]), (3, 1, 3, [0, 0, 1, 1022, 1]),
        (3, 3, 3, [0, 1, 173, 1024, 175]), (3, 3, 4, [0, 0, 1, 185, 1024]), (3, 4, 3, [0, 19, 377, 1024, 380]),
        (3, 5, 1, [538, 1024, 538, 73, 0]), (3, 6, 1, [549, 1024, 549, 34, 0]), (3, 6, 3, [0, 36, 549, 1024, 553]),
        (3, 8, 1, [588, 1024, 588, 3, 0]), (3, 8, 2, [0, 587, 1024, 553, 0]), (3, 9, 3, [0, 0, 631, 1024, 644]),
        (3, 9, 4, [0, 0, 0, 694, 1024]), (3, 10, 4, [0, 0, 0, 933, 1024]), (4, 8, 2, [0, 512, 1024, 820, 617]),
        (4, 10, 2, [0, 512, 1024, 1024, 1024]), (5, 1, 4, [512, 812, 506, 91, 831]),
        (5, 3, 3, [512, 293, 415, 409, 245]), (5, 6, 1, [512, 274, 430, 56, 13]), (5, 6, 4, [512, 88, 277, 685, 19]),
        (5, 7, 3, [512, 524, 132, 843, 254]), (6, 10, 2, [512, 48, 488, 650, 512]), (8, 0, 2, [0, 0, 541, 1024, 1024]),
        (8, 4, 2, [0, 1024, 522, 25, 1024]), (9, 0, 1, [0, 353, 695, 1003, 0]), (9, 0, 2, [0, 526, 1022, 489, 0]),
        (9, 0, 3, [0, 1024, 671, 324, 0]), (11, 0, 2, [1024, 0, 0, 0, 0]), (11, 0, 5, [1024, 1024, 0, 0, 0]),
        (11, 5, 1, [0, 0, 1024, 0, 0]), (11, 6, 3, [0, 0, 1024, 1024, 0]), (11, 6, 5, [0, 0, 1024, 1024, 1024]),
        (11, 7, 1, [0, 0, 0, 0, 0]), (11, 7, 5, [0, 0, 0, 1024, 1024]), (11, 9, 2, [0, 0, 0, 1024, 1024]),
        (12, 1, 3, [0, 1024, 1024, 877, 0]), (12, 2, 2, [0, 1024, 1024, 1024, 0]), (12, 4, 1, [0, 690, 1024, 1024, 0]),
        (12, 4, 4, [0, 690, 1024, 650, 0]), (14, 1, 3, [1024, 432, 432, 168, 216]), (15, 4, 4, [0, 791, 646, 562, 552]),
        (18, 1, 1, [0, 839, 958, 1024, 1024]), (18, 5, 1, [0, 341, 617, 839, 1024]),
    ];
    for (kind, p1, p2, want) in rows {
        assert_eq!(points(kind, p1, p2), want.map(f32::from), "({kind}, {p1}, {p2})");
    }
    for (kind, p1) in [(0, 5), (0, 8), (10, 0), (10, 12), (16, 3), (16, 9), (17, 0)] {
        for p2 in 1..=4 {
            assert_eq!(curve_id(0, kind, p1, p2), curve_id(0, kind, p1, 0), "({kind}, {p1}, {p2})");
        }
    }
    assert!(curve_id(0, 5, 0, 0) > 0 && curve_id(0, 5, 0, 1) < 0);
    let mut d = SoundData::from_text(PAD.as_bytes()).unwrap();
    d.part[Part::Box1Dst] = 68;
    d.part[Part::Box1Ratio] = 63;
    d.part[Part::Box1Curve] = 5;
    d.part[Part::Box1P1] = 0;
    d.part[Part::Box1P2] = 1;
    let g = gaps(&d);
    assert!(g.len() == 1 && g[0].place == Place::Part(Part::Box1Curve as usize));
}
