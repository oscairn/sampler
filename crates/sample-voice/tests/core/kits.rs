// SPDX-License-Identifier: AGPL-3.0-or-later
//! Drum kits: the format and playback.
use std::sync::Arc;

use oscairn_sample_voice::boxes::Dest;
use oscairn_sample_voice::coverage::{gaps, Place};
use oscairn_sample_voice::params::{Element, Param, Part};
use oscairn_sample_voice::playback::stream::streams;
use oscairn_sample_voice::playback::view::Loop;
use oscairn_sample_voice::playback::SampleView;
use oscairn_sample_voice::sound::{KeyBank, WaveformData};
use oscairn_sample_voice::{Compiled, Engine, SoundData, ELEMENT_LEVELS};

use crate::format::{accepted, refuses, text};
use crate::rig::{none, sine, sine_cents, Rig};

// Drum kits (sound format v1, docs/sound-format.md "Drum kits"): a kit is a version 1 sound with the part parameter
// drum_kit=1, its elements one per key (key_lo = key_hi = the key, 24-96, at most 73), each playing its regions or
// waveform as any element; the per-key parameters no element parameter expressed (receive_note_off, alternate_group, key_output); playback is not
// built, so compile() refuses it. The test finds the parameters by their text ids and uses the reference's 73 keys, so
// it also runs against an engine without the form (and fails there).
#[test]
fn drum_kit() {
    let kit = Part::find(b"drum_kit").unwrap();
    let [rno, ag, ko] =
        [b"receive_note_off".as_slice(), b"alternate_group", b"key_output"].map(|id| Param::find(id).unwrap());
    // 73 keys (C0..C6, 24-96), one element a key, each with its own level; the first carries the new parameters and
    // plays a region, the others a shared waveform
    let wave = format!("waveform {}\n", "a".repeat(64));
    let mut t = format!("oscairn-sampler-sound/1\npart drum_kit=1\nsample sample:{}\n{wave}", "b".repeat(64));
    for k in 24..=96 {
        t += &format!("element key_lo={k} key_hi={k} amp_level={}", 127 - k);
        t += if k == 24 { " receive_note_off=1 alternate_group=127 key_output=95" } else { " waveform=1" };
        t += "\n";
    }
    t += "region key=24-24 vel=1-127 root=24 element=0 sample=0\n";
    let a = text(&t).unwrap_or_else(|e| panic!("kit text: {e}"));
    assert!(
        a.elements.len() == 73
            && a.part.0[kit] == 1
            && a.elements[0].0[rno] == 1
            && a.elements[0].0[ag] == 127
            && a.elements[0].0[ko] == 95
    );
    assert!(
        a.elements[72][Param::KeyLo] == 96
            && a.elements[72][Param::KeyHi] == 96
            && a.elements[72][Param::AmpLevel] == 31
            && a.regions.len() == 1
    );
    // blob and text round trips
    let blob = a.to_blob();
    assert!(blob[4] == 1 && SoundData::from_blob(&blob).is_ok_and(|b| a == b));
    assert!(text(&a.to_text()).is_ok_and(|b| a == b));
    // every single-byte corruption and every truncation of the kit blob is refused
    assert_eq!(accepted(&blob), 0);
    // a sound that is not a kit is unchanged: 32 elements, drum_kit 0, read back equal
    let mut plain = format!("oscairn-sampler-sound/1\nwaveform {}\n", "a".repeat(64));
    for _ in 0..32 {
        plain += "element waveform=1\n";
    }
    let b = text(&plain).unwrap();
    assert!(b.elements.len() == 32 && b.part.0[kit] == 0);
    assert!(SoundData::from_blob(&b.to_blob()).is_ok_and(|x| b == x));
    // and so is one of 73 elements on 73 waveforms, through the blob and the text
    {
        let mut all = String::from("oscairn-sampler-sound/1\n");
        for k in 0..73 {
            all += &format!("waveform {:064x}\n", k + 1);
        }
        for k in 0..73 {
            all += &format!("element element_number={} waveform={}\n", if k == 72 { 128 } else { k + 1 }, k + 1);
        }
        let b = text(&all).unwrap();
        assert!(
            b.elements.len() == 73
                && b.waveforms.len() == 73
                && b.part.0[kit] == 0
                && b.elements[72][Param::ElementNumber] == 128
        );
        assert!(SoundData::from_blob(&b.to_blob()).is_ok_and(|x| b == x));
        assert!(text(&b.to_text()).is_ok_and(|x| b == x));
    }
    // the minimum kit (one key) and the new parameters at their maxima round trip
    let b = text(&format!(
        "oscairn-sampler-sound/1\npart drum_kit=1\n{wave}element key_lo=24 key_hi=24 waveform=1 receive_note_off=1 alternate_group=127 key_output=95\n"
    ))
    .unwrap();
    assert!(
        b.elements.len() == 1
            && b.part.0[kit] == 1
            && b.elements[0].0[rno] == 1
            && b.elements[0].0[ag] == 127
            && b.elements[0].0[ko] == 95
    );
    assert!(SoundData::from_blob(&b.to_blob()).is_ok_and(|x| b == x));
    assert!(text(&b.to_text()).is_ok_and(|x| b == x));
    // the refusals, each with the reason it names
    let kit_head = format!("oscairn-sampler-sound/1\npart drum_kit=1\n{wave}");
    let key = " waveform=1\n";
    refuses(&format!("oscairn-sampler-sound/1\npart drum_kit=2\n{wave}element key_lo=24 key_hi=24{key}"), "bad value");
    refuses(
        "oscairn-sampler-sound/0\npart drum_kit=1\nsample a.wav\nelement key_lo=24 key_hi=24\nregion key=24-24 vel=1-127 root=24 element=0 sample=0\n",
        "version 1",
    );
    refuses("oscairn-sampler-sound/1\npart drum_kit=1\n", "needs an element");
    refuses(&format!("{kit_head}element key_lo=24 key_hi=25{key}"), "not one key");
    refuses(&format!("{kit_head}element key_lo=23 key_hi=23{key}"), "outside");
    refuses(&format!("{kit_head}element key_lo=97 key_hi=97{key}"), "outside");
    refuses(
        &format!("{kit_head}element key_lo=24 key_hi=24{key}element key_lo=24 key_hi=24{key}"),
        "two elements on one key",
    );
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24\n"), "needs a region or an element with a waveform"); // a kit is checked as every sound
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24 waveform=2\n"), "does not list");
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24 receive_note_off=2{key}"), "bad value");
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24 alternate_group=128{key}"), "bad value");
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24 key_output=96{key}"), "bad value");
    refuses(&format!("{kit_head}element key_lo=24 key_hi=24 key_assign=2{key}"), "bad value");
    // 73 distinct waveforms are accepted in a drum kit; 74 waveforms are refused in any sound
    {
        let mut w73 = String::from("oscairn-sampler-sound/1\npart drum_kit=1\n");
        for k in 0..73 {
            w73 += &format!("waveform {:064x}\n", k + 1);
        }
        for k in 0..73 {
            w73 += &format!(
                "element key_lo={0} key_hi={0} waveform={1}{2}\n",
                24 + k,
                k + 1,
                if k == 0 { " key_assign=0" } else { "" }
            );
        }
        let k73 = text(&w73).unwrap();
        assert!(
            k73.waveforms.len() == 73
                && k73.elements.len() == 73
                && k73.elements[0][Param::KeyAssign] == 0
                && k73.elements[1][Param::KeyAssign] == 1
        );
        assert!(SoundData::from_blob(&k73.to_blob()).is_ok_and(|x| k73 == x));
        let mut w74 = String::from("oscairn-sampler-sound/1\n");
        for k in 0..74 {
            w74 += &format!("waveform {:064x}\n", k + 1);
        }
        w74 += "element waveform=1\n";
        refuses(&w74, "too many waveforms");
    }
    let mut many = wave.clone();
    for _ in 0..74 {
        many += "element waveform=1\n";
    }
    refuses(&format!("oscairn-sampler-sound/1\n{many}"), "too many elements");
    let mut kit74 = format!("oscairn-sampler-sound/1\npart drum_kit=1\n{wave}");
    for k in 24..24 + 74 {
        kit74 += &format!("element key_lo={k} key_hi={k}{key}");
    }
    refuses(&kit74, "too many elements");
    // compile() accepts a kit with a waveform once its regions are expanded (0 regions before expand compiles empty),
    // and a sound with more than 73 elements is still refused
    let over = SoundData { elements: vec![Element::default(); 74], ..SoundData::default() };
    let err = Compiled::new(&over, vec![]).err().unwrap();
    assert!(err.contains("74 elements"), "compile: {err}");
}

// Drum kit playback (issue #15, docs/sound-format.md "Drum kits"): a kit's keys are its elements, one per key, and a
// key plays its element's regions as any element's do (element selection does not apply). The regions here share the
// one sample the Rig hands them, so each region's own tune names its pitch and tells which region a key played. A key
// with no element plays nothing, a key past the 32nd (element index 72) plays, and a note-off enters the release.
#[test]
fn drum_kit_playback() {
    let head = format!("oscairn-sampler-sound/1\npart drum_kit=1\nsample sample:{}\n", "b".repeat(64));
    let steady = "ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 ampeg_release=64 receive_note_off=1 ";
    let element = |key: i32| format!("element key_lo={key} key_hi={key} {steady}\n");
    let region = |key: i32, index: i32, tune: i32, frames: usize| {
        format!("region key={key}-{key} vel=1-127 root={key} element={index} sample=0 tune={tune} loop=0-{frames}\n")
    };
    let keys = [24, 60, 96];
    let three_keys = |frames: usize| {
        let mut t = head.clone();
        for k in keys {
            t += &element(k);
        }
        for (k, key) in keys.into_iter().enumerate() {
            t += &region(key, k as i32, 1200 * k as i32, frames);
        }
        t
    };
    let full_kit = |frames: usize| {
        let mut t = head.clone();
        for k in 24..=96 {
            t += &element(k);
        }
        for k in 24..=96 {
            t += &region(k, k - 24, 0, frames);
        }
        t
    };
    let mut bad = Vec::new();
    for sr in [44100.0, 96000.0] {
        let frames = sr as usize;
        let (three, full) = (three_keys(frames), full_kit(frames));
        let want = [0.0, 1200.0, 2400.0];
        let peak = |o: &[f32]| o.iter().fold(0f64, |p, x| p.max(f64::from(x.abs())));
        for k in 0..3 {
            let mut r = Rig::text(&three, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            r.engine.set_gain(0, 1.0, 0.0);
            r.engine.note_on(0, 0, 0, keys[k], 1.0);
            let o = r.run((sr / 2.0) as usize);
            let got = sine_cents(&o, (sr / 10.0) as usize, (sr / 2.0) as usize, 441.0, sr);
            if (got - want[k]).abs() > 1.0 {
                bad.push(format!("kit key {} at {sr:.0} Hz: {got:.2} cents, want {:.0}", keys[k], want[k]));
            }
            // note-off enters the release: the output decays after it, not only note-on sounds (both channels: a
            // release that reached only one of them must fail here as well)
            r.engine.note_off(0);
            let tail = r.run((sr / 2.0) as usize);
            let both = |i: usize| f64::from(tail[2 * i].abs()).max(f64::from(tail[2 * i + 1].abs()));
            let near = (0..(sr / 20.0) as usize).fold(0f64, |m, i| m.max(both(i)));
            let far =
                ((sr / 2.0) as usize - (sr / 20.0) as usize..(sr / 2.0) as usize).fold(0f64, |m, i| m.max(both(i)));
            if !(far < 0.1 * near) {
                bad.push(format!("kit key {} at {sr:.0} Hz: release {near:.4} then {far:.4}", keys[k]));
            }
        }
        // a key with no element (61) plays nothing
        {
            let mut r = Rig::text(&three, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            r.engine.set_gain(0, 1.0, 0.0);
            r.engine.note_on(0, 0, 0, 61, 1.0);
            let o = r.run((sr / 4.0) as usize);
            assert!(peak(&o) == 0.0);
        }
        // a full 73-key kit (keys 24-96, one region each): key 96 is element index 72, key 24 element 0
        for key in [24, 96] {
            let mut r = Rig::text(&full, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            r.engine.set_gain(0, 1.0, 0.0);
            r.engine.note_on(0, 0, 0, key, 1.0);
            let o = r.run((sr / 4.0) as usize);
            let p = peak(&o);
            if !(p > 0.01) {
                bad.push(format!("full kit key {key} at {sr:.0} Hz: peak {p:.4}"));
            }
            let got = sine_cents(&o, (sr / 10.0) as usize, (sr / 4.0) as usize - 1, 441.0, sr);
            if got.abs() > 1.0 {
                bad.push(format!("full kit key {key} at {sr:.0} Hz: {got:.2} cents, want 0"));
            }
        }
        // the element level offset (the Element 1-32 Level parameters) does not reach a kit's keys past the 32nd:
        // element_offset is [MAX_SOUNDS][ELEMENT_LEVELS], so element 32 (the first past the end) and 72 (the
        // last) on sound 0 read sound 1's element 0 and sound 2's element 8 unless control()'s guard holds; a voice
        // reads the element offsets only with mods (offset_on), so both voices get the same sound offset and only b's
        // element offset differs
        for key in [56usize, 96] {
            let mut a = Rig::text(&full, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            let mut b = Rig::text(&full, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            for r in [&mut a, &mut b] {
                r.engine.set_gain(0, 1.0, 0.0);
                r.engine.set_offset(0, Dest::Level, 1.0);
            }
            b.engine.set_element_offset((key - 24) / ELEMENT_LEVELS, (key - 24) % ELEMENT_LEVELS, -1200.0);
            a.engine.note_on(0, 0, 0, key as i32, 1.0);
            b.engine.note_on(0, 0, 0, key as i32, 1.0);
            assert!(a.run((sr / 4.0) as usize) == b.run((sr / 4.0) as usize));
        }
    }
    none(&bad);
    // waveform-backed drum keys: expand() selects the key bank covering MIDI note 60 (C3) regardless of which key
    // (24..96) holds it, maps the region to [key, key] with root=key, and folds 60 - b.root into transpose alongside
    // coarse tune; compile() accepts the expanded kit and gaps() reports none of drum_kit, receive_note_off or
    // alternate_group (key_output remains reported when non-zero)
    {
        let wid = "a".repeat(64);
        let wtxt = format!(
            "oscairn-sampler-sound/1\npart drum_kit=1\nwaveform {wid}\n\
             element key_lo=24 key_hi=24 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 receive_note_off=1\n\
             element key_lo=60 key_hi=60 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n\
             element key_lo=96 key_hi=96 waveform=1 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 coarse=12 fine=32\n"
        );
        let d = text(&wtxt).unwrap();
        let bad_gap = gaps(&d).iter().any(|g| {
            g.place == Place::Part(Part::DrumKit as usize)
                || matches!(g.place, Place::Element(_, Param::ReceiveNoteOff | Param::AlternateGroup))
        });
        assert!(!bad_gap);
        // multi-bank waveform: low bank 0..58 (sample 0, root 48), mid bank 59..65 (sample 1, root 61), high bank 66..127 (sample 2, root 72)
        let refs: Vec<Vec<u8>> =
            ['1', '2', '3'].map(|c| format!("sample:{}", c.to_string().repeat(64)).into_bytes()).into();
        let bank = |keys, root, sample| KeyBank {
            keys,
            velocities: (1, 127),
            root,
            transpose: 0,
            looped: Some(Loop { start: 0, end: 44100 }),
            sample,
            tune: 0,
            level: 0,
            pan: 0,
            start: 0,
            end: 44100,
        };
        let wd = [WaveformData {
            banks: vec![bank((0, 58), 48, 0), bank((59, 65), 61, 1), bank((66, 127), 72, 2)],
            samples: refs.clone(),
        }];
        let ex = d.expand(&wd).unwrap();
        assert!(ex.regions.len() == 3);
        // key 24 and key 60 pick mid bank (root 61) -> transpose = 60 - 61 = -1
        let r = &ex.regions;
        assert!(
            r[0].keys == (24, 24)
                && r[0].root == 24
                && r[0].transpose == -1
                && ex.samples[usize::from(r[0].sample)] == refs[1]
        );
        assert!(
            r[1].keys == (60, 60)
                && r[1].root == 60
                && r[1].transpose == -1
                && ex.samples[usize::from(r[1].sample)] == refs[1]
        );
        // key 96 with coarse=12 shifts 60+12=72 -> picks high bank (root 72) -> transpose = 12 + (60 - 72) = 0, fine=32 -> +5000 (50 cents)
        assert!(
            r[2].keys == (96, 96)
                && r[2].root == 96
                && r[2].transpose == 0
                && r[2].tune == 5000
                && ex.samples[usize::from(r[2].sample)] == refs[2]
        );
        // compile & render the expanded kit at 48 kHz
        let sv = SampleView::whole(&sine(44100, 440.0, 44100.0, 16384.0), 1, 44100.0).unwrap();
        let c = Compiled::new(&ex, vec![sv; 3]).unwrap_or_else(|e| panic!("{e}"));
        let mut engine = Engine::new(streams(None).0);
        engine.prepare(48000.0);
        engine.install(0, Some(Arc::new(c)));
        engine.set_gain(0, 1.0, 0.0);
        let render_mono = |engine: &mut Engine, frames: usize| {
            let (mut l, mut r) = (vec![0f32; frames], vec![0f32; frames]);
            for off in (0..frames).step_by(128) {
                let n = 128.min(frames - off);
                engine.render(&mut l[off..off + n], &mut r[off..off + n], 0);
            }
            l.iter().zip(&r).flat_map(|(&a, &b)| [a, b]).collect::<Vec<f32>>()
        };
        engine.note_on(0, 0, 0, 24, 1.0);
        let o24 = render_mono(&mut engine, 24000);
        near!(sine_cents(&o24, 4800, 24000, 440.0, 48000.0), -100.0, 1.0);
        engine.kill(0);
        engine.note_on(0, 0, 0, 96, 1.0);
        let o96 = render_mono(&mut engine, 24000);
        near!(sine_cents(&o96, 4800, 24000, 440.0, 48000.0), 50.0, 1.0);
        engine.kill(0);
    }
    // receive_note_off (0 ignores note-off; 1 fades at 25 ms/60 dB), alternate_group choke, and per-key key_assign
    {
        let sr = 48000.0;
        let frames = sr as usize;
        let t = format!(
            "{head}element key_lo=36 key_hi=36 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 key_assign=0\n\
             element key_lo=38 key_hi=38 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 receive_note_off=1\n\
             element key_lo=42 key_hi=42 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n\
             element key_lo=46 key_hi=46 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=1\n\
             element key_lo=49 key_hi=49 ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127 alternate_group=2\n{}{}{}{}{}",
            region(36, 0, 0, frames),
            region(38, 1, 0, frames),
            region(42, 2, 1200, frames),
            region(46, 3, 0, frames),
            region(49, 4, 700, frames)
        );
        let peak_of = |o: &[f32], a: usize, b: usize| (a..b).fold(0f64, |p, i| p.max(f64::from(o[2 * i].abs())));
        let rig = || {
            let mut r = Rig::text(&t, sine(frames, 441.0, sr, 16384.0), sr as f32, sr);
            r.engine.set_gain(0, 1.0, 0.0);
            r
        };
        // receive_note_off=0 (key 36) ignores noteOff
        {
            let mut r = rig();
            r.engine.note_on(0, 0, 0, 36, 1.0);
            let before = r.run(4800);
            r.engine.note_off(0);
            let after = r.run(12000);
            assert!(r.engine.voice(0).sounding);
            assert!(peak_of(&after, 7200, 12000) > 0.9 * peak_of(&before, 2400, 4800));
        }
        // receive_note_off=1 (key 38) fades out rapidly on noteOff (25 ms/60 dB -> gone well within 100 ms)
        {
            let mut r = rig();
            r.engine.note_on(0, 0, 0, 38, 1.0);
            r.run(4800);
            r.engine.note_off(0);
            r.run(4800); // 100 ms
            assert!(!r.engine.voice(0).sounding);
        }
        // alternate_group=1: key 42 chokes key 46; group 2 (key 49) does not choke group 1
        {
            let mut r = rig();
            r.engine.note_on(0, 0, 0, 46, 1.0); // open HH, group 1
            r.run(4800);
            r.engine.note_on(1, 0, 0, 49, 1.0); // crash, group 2 -> must NOT choke slot 0
            r.run(4800);
            assert!(r.engine.voice(0).sounding && r.engine.voice(1).sounding);
            r.engine.note_on(2, 0, 0, 42, 1.0); // closed HH, group 1 -> MUST choke slot 0
            r.run(4800); // 100 ms
            assert!(!r.engine.voice(0).sounding && r.engine.voice(1).sounding && r.engine.voice(2).sounding);
        }
        // per-key key_assign: 0 (single, key 36) chokes earlier strike; 1 (multi, key 38) stacks
        {
            let mut r = rig();
            r.engine.note_on(0, 0, 0, 36, 1.0);
            r.run(4800);
            r.engine.note_on(1, 0, 0, 36, 1.0);
            r.run(4800);
            assert!(!r.engine.voice(0).sounding && r.engine.voice(1).sounding);
            r.engine.note_on(2, 0, 0, 38, 1.0);
            r.run(4800);
            r.engine.note_on(3, 0, 0, 38, 1.0);
            r.run(4800);
            assert!(r.engine.voice(2).sounding && r.engine.voice(3).sounding);
        }
    }
}
