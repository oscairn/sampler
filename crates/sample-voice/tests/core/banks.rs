// SPDX-License-Identifier: AGPL-3.0-or-later
//! Key banks of a waveform.
use std::sync::Arc;

use oscairn_sample_voice::playback::stream::streams;
use oscairn_sample_voice::playback::SampleView;
use oscairn_sample_voice::sound::{KeyBank, WaveformData};
use oscairn_sample_voice::{Compiled, Engine, SoundData};

use crate::rig::{constant, Rig};

// Key banks that overlap: a key two banks both reach belongs to the later bank, so a note starts one region and
// plays that bank alone (measured: the "Rd 73 Chill" KEYBOARD part, element 3, key 48, issue #19).
#[test]
fn overlapping_key_banks() {
    let bank = |keys, velocities| KeyBank {
        keys,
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
    let refs = vec![b"sample:1111111111111111111111111111111111111111111111111111111111111111".to_vec()];
    let wd = [WaveformData { banks: vec![bank((0, 48), (1, 127)), bank((48, 127), (1, 127))], samples: refs.clone() }];
    let v1 = format!("oscairn-sampler-sound/1\nwaveform {}\nelement waveform=1\n", "a".repeat(64));
    let a = SoundData::from_text(v1.as_bytes()).unwrap();
    let b = a.expand(&wd).unwrap();
    assert!(b.regions.len() == 2 && b.regions[0].keys == (0, 47) && b.regions[1].keys == (48, 127));
    {
        // with coarse tune the banks serve keys lo - c..hi - c, and so does the boundary
        let v1c = format!("oscairn-sampler-sound/1\nwaveform {}\nelement waveform=1 coarse=2\n", "a".repeat(64));
        let ac = SoundData::from_text(v1c.as_bytes()).unwrap();
        let bc = ac.expand(&wd).unwrap();
        assert!(bc.regions.len() == 2 && bc.regions[0].keys.1 == 45 && bc.regions[1].keys.0 == 46);
        // velocity layers of each range (canonical order puts the earlier range's second layer between): both earlier
        // layers end below the later range
        let wl = [WaveformData {
            banks: vec![
                bank((0, 48), (1, 64)),
                bank((0, 48), (65, 127)),
                bank((48, 127), (1, 64)),
                bank((48, 127), (65, 127)),
            ],
            samples: refs,
        }];
        let bl = a.expand(&wl).unwrap();
        assert!(bl.regions.len() == 4);
        for r in &bl.regions {
            assert!(if r.keys.0 == 0 { r.keys.1 == 47 } else { r.keys.0 == 48 && r.keys.1 == 127 });
        }
    }
    // the note at 48 starts the later bank's region only
    let sv = SampleView::whole(&constant(30000, 16384), 1, 44100.0).unwrap();
    let c = Compiled::new(&b, vec![sv; b.regions.len()]).unwrap();
    let mut engine = Engine::new(streams(None).0);
    engine.prepare(48000.0);
    engine.install(0, Some(Arc::new(c)));
    engine.set_gain(0, 1.0, 0.0);
    engine.note_on(0, 0, 0, 48, 20.0 / 127.0);
    assert!(engine.element_voices() == 1);
    let (mut l, mut r) = (vec![0f32; 4800], vec![0f32; 4800]);
    engine.render(&mut l, &mut r, 0);
    let sum: f64 = l.iter().zip(&r).map(|(&a, &b)| f64::from(a * a + b * b)).sum();
    let both = 10.0 * (sum / (2.0 * 4800.0) + 1e-30).log10();
    // the same note with the banks written out as they are (both reaching 48) starts two and is louder
    let v0 = "oscairn-sampler-sound/0\nsample s\nelement ampeg_decay1=127 ampeg_decay2=127\n\
              region key=0-48 vel=1-127 root=60 element=0 sample=0 loop=100-29000\n\
              region key=48-127 vel=1-127 root=60 element=0 sample=0 loop=100-29000\n";
    let mut r = Rig::text(v0, constant(30000, 16384), 44100.0, 44100.0);
    r.engine.note_on(0, 0, 0, 48, 20.0 / 127.0);
    let o = r.run(4410);
    let overlap: f64 = (0..4410).map(|i| f64::from(o[2 * i] * o[2 * i] + o[2 * i + 1] * o[2 * i + 1])).sum();
    let two = 10.0 * (overlap / (2.0 * 4410.0) + 1e-30).log10();
    assert!(both < two - 1.0); // one region, not two
}
