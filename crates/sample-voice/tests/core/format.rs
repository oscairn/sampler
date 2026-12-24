// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sound format.
use oscairn_sample_voice::params::{Param, PART_COUNT};
use oscairn_sample_voice::playback::view::Loop;
use oscairn_sample_voice::sound::{KeyBank, WaveformData};
use oscairn_sample_voice::SoundData;

pub const PAD: &str = "oscairn-sampler-sound/0\n\
    sample a/one.flac\n\
    sample b/two two.flac\n\
    element ampeg_attack=30 ampeg_decay2=127 ampeg_release=127 fil_type=0 fil_cutoff=244 fil_resonance=6 fileg_decay1=0 \
    fileg_decay2=59 fileg_release=86 fileg_attack_level=128 fileg_release_level=126 fileg_depth=52 fileg_veldepth=39\n\
    region key=0-33 vel=1-127 root=30 tune=9.38 pan=-100 element=0 sample=0 loop=544-93904\n\
    region key=101-127 vel=1-127 root=108 tune=1.56 level=-7.12 element=0 sample=1 loop=58-6112\n";

pub fn text(t: &str) -> Result<SoundData, String> {
    SoundData::from_text(t.as_bytes())
}

/// Every single-byte corruption and every truncation of the blob, accepted.
pub fn accepted(blob: &[u8]) -> usize {
    let flipped = (0..blob.len()).filter(|&i| {
        let mut y = blob.to_vec();
        y[i] ^= 0x41;
        SoundData::from_blob(&y).is_ok()
    });
    flipped.count() + (0..blob.len()).filter(|&n| SoundData::from_blob(&blob[..n]).is_ok()).count()
}

/// The text's error contains `want`.
#[track_caller]
pub fn refuses(t: &str, want: &str) {
    let err = text(t).err().unwrap_or_else(|| panic!("accepted: {t:?}"));
    assert!(err.contains(want), "error '{err}' lacks '{want}'");
}

// Version 1: waveform ids, elements that name one (no samples or regions needed), and their refusals; the expansion.
#[test]
fn sound_format_v1() {
    let w0 = "a".repeat(64);
    let w1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let id = format!("sample:{}", "5".repeat(64));
    let text_ = format!(
        "oscairn-sampler-sound/1\nsample {id}\nwaveform {w0}\nwaveform {w1}\nelement waveform=2 key_lo=10 key_hi=20 vel_lo=5 vel_hi=6 coarse=-48 fine=63\nelement\nregion key=0-127 vel=1-127 root=60 element=1 sample=0\n"
    );
    let mut a = text(&text_).unwrap();
    assert!(
        a.waveforms.len() == 2
            && a.waveforms[1][0] == 0x01
            && a.waveforms[1][31] == 0xef
            && a.elements[0][Param::Waveform] == 2
            && a.elements[0][Param::Coarse] == -48
    );
    let blob = a.to_blob();
    assert!(blob[4] == 1 && SoundData::from_blob(&blob).is_ok_and(|b| a == b));
    let want = format!(
        "oscairn-sampler-sound/1\nsample {id}\nwaveform {w0}\nwaveform {w1}\nelement waveform=2 key_lo=10 key_hi=20 vel_lo=5 vel_hi=6 coarse=-48 fine=63\nelement\nregion key=0-127 vel=1-127 root=60 element=1 sample=0\n"
    );
    assert_eq!(want, a.to_text());
    assert_eq!(accepted(&blob), 0);
    // every element on a waveform: no sample, no region
    let bare = format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement waveform=1\n");
    a = text(&bare).unwrap();
    assert!(a.samples.is_empty() && a.regions.is_empty());
    let blob = a.to_blob();
    assert!(SoundData::from_blob(&blob).is_ok_and(|b| a == b));
    let refused = [
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nsample x.flac\nelement waveform=1\n"), "line 3"), // a path in v1
        (
            format!(
                "oscairn-sampler-sound/1\nsample {id}\nwaveform {w0}\nelement waveform=1\nregion element=0 sample=0\n"
            ),
            "waveform and regions",
        ),
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement waveform=1 key_lo=61 key_hi=60\n"), "inverted"),
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement waveform=1 vel_lo=61 vel_hi=60\n"), "inverted"),
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement waveform=2\n"), "does not list"),
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement\n"), "needs a region"),
        (format!("oscairn-sampler-sound/1\nwaveform {}g\nelement waveform=1\n", &w0[1..]), "line 2"),
        (format!("oscairn-sampler-sound/0\nwaveform {w0}\nelement waveform=1\n"), "line 2"), // not in v0
        (format!("oscairn-sampler-sound/1\nwaveform {w0}\nelement waveform=1 coarse=49\n"), "line 3"),
    ];
    for (t, why) in &refused {
        refuses(t, why);
    }
    // the blob refuses the same: an element with a waveform and a region
    a = text(&text_).unwrap();
    a.regions[0].element = 0;
    let err = SoundData::from_blob(&a.to_blob()).err().unwrap();
    assert!(err.contains("waveform and regions"), "{err}");

    // expansion: banks at the waveform's ends reach key 0 and 127 (before the element's limits); coarse moves the key
    // map and joins the transpose; fine is added toward zero; empty ranges give nothing; direct samples stay first
    let bank = |keys, velocities, root, transpose, looped, sample, tune, level, pan, start, end| KeyBank {
        keys,
        velocities,
        root,
        transpose,
        looped,
        sample,
        tune,
        level,
        pan,
        start,
        end,
    };
    let kb = [
        bank((20, 40), (1, 127), 30, -2, None, 0, 500, -100, 10, 0, 0),
        bank((41, 60), (1, 63), 50, 0, Some(Loop { start: 100, end: 8000 }), 1, 0, 0, 0, 7, 9000),
        bank((41, 60), (64, 127), 50, 0, None, 0, 0, 0, 0, 0, 0),
    ];
    let refs =
        vec![b"sample:1111111111111111111111111111111111111111111111111111111111111111".to_vec(), id.into_bytes()];
    let wd = [
        WaveformData { banks: kb.to_vec(), samples: refs.clone() },
        WaveformData { banks: kb[..1].to_vec(), samples: refs.clone() },
    ];
    a = text(&text_).unwrap();
    for (p, v) in [(Param::KeyLo, 0), (Param::KeyHi, 127), (Param::VelLo, 1), (Param::VelHi, 50)] {
        a.elements[0][p] = v;
    }
    a.elements[0][Param::Coarse] = 5;
    a.elements[0][Param::Fine] = -1;
    a.elements[0][Param::Waveform] = 1;
    let b = a.expand(&wd).unwrap();
    assert!(b.regions.len() == 3 && b.samples.len() == 2 && b.samples[1] == refs[0]);
    let (r1, r2) = (&b.regions[1], &b.regions[2]);
    assert!(
        r1.element == 0
            && r1.keys.0 == 0
            && r1.keys.1 == 35
            && r1.root == 30
            && r1.transpose == 3
            && r1.tune == 500 - 100
            && r1.level == -100
            && r1.pan == 10
            && r1.sample == 1
    );
    assert!(
        r2.keys.0 == 36
            && r2.keys.1 == 127
            && r2.velocities.1 == 50
            && r2.looped == Some(Loop { start: 93, end: 7993 })
            && r2.start == 7
            && r2.end == 9000
            && r2.sample == 0
    );
    a.elements[0][Param::KeyHi] = 30;
    a.elements[0][Param::Fine] = 64 - 1; // 98.4375 cents: 98
    let b = a.expand(&wd).unwrap();
    assert!(b.regions.len() == 2 && b.regions[1].keys.1 == 30 && b.regions[1].tune == 500 + 9800);
    // more than 1,024 regions now expands (up to 4,096); more than 4,096 is refused
    let many: Vec<KeyBank> = (0..1025u32)
        .map(|i| {
            let v = (1 + i % 127) as u8;
            KeyBank { velocities: (v, v), ..kb[2] }
        })
        .collect();
    let big = [WaveformData { banks: many, samples: refs }];
    a.elements[0][Param::VelHi] = 127;
    a.elements[0][Param::KeyHi] = 127;
    a.regions.clear();
    a.elements[1][Param::Waveform] = 1; // both elements on it: 2,050 regions
    let expanded = a.expand(&big).unwrap();
    assert_eq!(expanded.regions.len(), 2050);
    // round-trip a sound with >1,024 regions and samples through blob and text
    let mut wide = SoundData::default();
    wide.elements.push(oscairn_sample_voice::params::Element::default());
    for i in 0..2048u16 {
        wide.samples.push(format!("s{i}.osp").into_bytes());
        wide.regions.push(oscairn_sample_voice::sound::Region { sample: i, ..Default::default() });
    }
    let wide_blob = wide.to_blob();
    assert_eq!(SoundData::from_blob(&wide_blob).unwrap(), wide);
    assert_eq!(SoundData::from_text(wide.to_text().as_bytes()).unwrap(), wide);
    // 5 elements on the 1,025-bank waveform: 5,125 > 4,096 regions -> refused
    for _ in 0..3 {
        let mut el = oscairn_sample_voice::params::Element::default();
        el[Param::Waveform] = 1;
        a.elements.push(el);
    }
    let err = a.expand(&big).err().unwrap();
    assert!(err.contains("4096"), "{err}");
}

#[test]
fn sound_format() {
    let a = text(PAD).unwrap();
    assert!(a.samples.len() == 2 && a.elements.len() == 1 && a.regions.len() == 2);
    assert!(
        a.regions[0].tune == 938
            && a.regions[0].pan == -10000
            && a.regions[1].level == -712
            && a.regions[0].looped.is_some_and(|l| l.end == 93904)
    );
    assert_eq!(a.samples[1], b"b/two two.flac");
    // text -> blob -> parsed -> text: the same, byte for byte
    let blob = a.to_blob();
    assert_eq!(SoundData::from_blob(&blob).unwrap(), a);
    let buf = a.to_text();
    let c = text(&buf).unwrap();
    assert_eq!(c, a);
    assert_eq!(buf, c.to_text());
    // every single-byte corruption and every truncation of the blob is refused (CRC, sizes, ranges)
    assert_eq!(accepted(&blob), 0);
    // the element EQ's gains take their whole range, -12 to +12 dB (raw 32-96)
    assert!(
        text("oscairn-sampler-sound/0\nsample s\nelement eq_gain1=32 eq_gain2=96\nregion element=0 sample=0\n").is_ok()
    );
    // a blob from before the last part parameters were added (two fewer): read, those at their defaults
    {
        let mut old = blob[..16].to_vec(); // magic, version, flags, total, crc, then the counts
        old.extend(&blob[16..22]);
        let parts = (PART_COUNT - 2) as u16;
        old.extend(parts.to_le_bytes());
        old.extend(&blob[24..24 + usize::from(parts) * 2]);
        old.extend(&blob[24 + PART_COUNT * 2..]);
        let total = old.len() as u32;
        old[8..12].copy_from_slice(&total.to_le_bytes());
        let mut crc = 0xffff_ffffu32;
        for &b in &old[16..] {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        old[12..16].copy_from_slice(&(!crc).to_le_bytes());
        let c = SoundData::from_blob(&old).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c, a);
    }
    // a later version is refused with a reason
    let mut v = blob.clone();
    v[4] = 2;
    assert!(SoundData::from_blob(&v).err().is_some_and(|e| e.contains("version")));
    // text errors name their line
    let bad = [
        ("oscairn-sampler-sound/0\nsample x\nelement nope=1\nregion element=0 sample=0\n", "line 3"),
        ("oscairn-sampler-sound/0\nsample x\nelement fil_cutoff=1024\nregion element=0 sample=0\n", "line 3"),
        ("oscairn-sampler-sound/0\nsample x\nelement\nregion element=1 sample=0\n", "bad element"),
        ("oscairn-sampler-sound/0\nsample ../x\nelement\nregion element=0 sample=0\n", "line 2"),
        ("oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 key=5-4\n", "line 4"),
        ("oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 tune=1.234\n", "line 4"),
        ("oscairn-sampler-sound/0\nsample x\nelement\nregion element=0 sample=0 loop=10-10\n", "line 4"),
        ("oscairn-sampler-sound/1\n", "line 1"),
        ("oscairn-sampler-sound/0\nsample x\nelement\n", "region"),
    ];
    for (t, why) in bad {
        refuses(t, why);
    }
}
