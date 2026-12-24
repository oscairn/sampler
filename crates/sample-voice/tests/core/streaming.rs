// SPDX-License-Identifier: AGPL-3.0-or-later
//! Streamed voices, and the counts of refused notes.
use oscairn_sample_voice::{MAX_LAYERS, MAX_VOICES, POOL_VOICES};

use crate::rig::{constant, Rig};

// Streamed voices play exactly as the same audio in memory: one-shots, transposed up two octaves and more,
// over blocks split by events; a voice whose stream comes too late is shed with a short fade, counted, and ends.
#[test]
fn streaming() {
    let mut r = 7u32;
    let tone: Vec<i16> = (0..30000)
        .map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            (9000.0 * (0.031 * f64::from(i)).sin() + f64::from((r as i32 >> 20) as f32)) as i16
        })
        .collect();
    for key in [60, 84, 103] {
        let el = "ampeg_decay1=127 ampeg_decay2=127";
        let mut a = Rig::new(el, tone.clone(), 1, 44100.0, None);
        let mut b = Rig::new(el, tone.clone(), 1, 44100.0, None);
        b.stream(4096, 0);
        a.engine.note_on(0, 0, 0, key, 0.8);
        b.engine.note_on(0, 0, 0, key, 0.8);
        let x = a.run_with(40000, 128, &[37, 90]);
        let y = b.run_with(40000, 128, &[37, 90]);
        assert!(x == y);
        assert!(!b.engine.voice(0).sounding && b.engine.counters().stream_sheds() == 0);
        // the one-shot ended
    }
    // late: 300 frames a block reach the stream, the voice at key 84 (3.7 frames an output frame) needs more
    let mut c = Rig::new("ampeg_decay1=127 ampeg_decay2=127", tone, 1, 44100.0, None);
    c.stream(4096, 300);
    c.engine.note_on(0, 0, 0, 84, 0.8);
    let z = c.run(4000);
    assert!(c.engine.counters().stream_sheds() == 1);
    assert!(!c.engine.voice(0).sounding);
    // no click: the last frames fall to zero within a fade
    let worst = (1..z.len() / 2).fold(0f32, |w, i| w.max((z[2 * i] - z[2 * i - 2]).abs()));
    assert!(worst < 0.05);
}

// The counts of refused notes and layers (Counters::skipped_notes): a note with no slot, a layer whose plan's
// pool is full, a region past a note's layer limit. The counter never moves on a sound that fits.
#[test]
fn skipped_notes() {
    let times = |line: &str, n: usize| line.repeat(n);
    let head = "oscairn-sampler-sound/0\nsample s\nelement ampeg_attack=0 ampeg_decay1=127 ampeg_decay2=127\n";
    let region = "region key=0-127 root=60 element=0 sample=0\n";
    // regions a note that overfill the pool: POOL_VOICES / MAX_VOICES layers a note fit exactly, one more
    // overfills it (POOL_VOICES is a multiple of MAX_VOICES)
    let fit = POOL_VOICES / MAX_VOICES;
    let over = fit + 1;
    let fits = format!("{head}{}", times(region, fit));
    let overfills = format!("{head}{}", times(region, over));
    for sr in [44100.0, 48000.0, 96000.0] {
        let mut r = Rig::text(&overfills, constant(sr as usize, 16384), 48000.0, sr);
        let skipped = |r: &Rig| r.engine.counters().skipped_notes();
        assert!(skipped(&r) == 0);
        for v in 0..MAX_VOICES {
            r.engine.note_on(v, 0, 0, 60, 1.0);
        }
        assert!(r.engine.element_voices() as usize == POOL_VOICES); // the pool is full
        assert!(skipped(&r) as usize == MAX_VOICES * over - POOL_VOICES); // and what did not fit is counted
        let n = skipped(&r);
        r.engine.note_on(MAX_VOICES, 0, 0, 60, 1.0); // no slot: a note refused
        assert!(skipped(&r) == n + 1);
        r.engine.note_off(0); // the note-off path changes nothing
        assert!(skipped(&r) == n + 1);
    }
    // fit regions a note: 64 notes of fit layers fill the pool exactly, nothing is refused
    let mut q = Rig::text(&fits, constant(48000, 16384), 48000.0, 48000.0);
    for v in 0..MAX_VOICES {
        q.engine.note_on(v, 0, 0, 60, 1.0);
    }
    assert!(q.engine.element_voices() as usize == POOL_VOICES);
    assert!(q.engine.counters().skipped_notes() == 0);
    // one region more than MAX_LAYERS over every key: a note starts MAX_LAYERS and the last is counted
    let many = format!("{head}{}", times(region, MAX_LAYERS + 1));
    let mut m = Rig::text(&many, constant(48000, 16384), 48000.0, 48000.0);
    m.engine.note_on(0, 0, 0, 60, 1.0);
    assert!(m.engine.element_voices() as usize == MAX_LAYERS);
    assert!(m.engine.counters().skipped_notes() == 1);
    // a region held back by its key-on delay takes one of the places: the last of the others is refused, and the held-back
    // one still starts when it is due
    let delayed = format!(
        "{head}element ampeg_decay1=127 ampeg_decay2=127 keyon_delay=40\nregion key=0-127 root=60 element=1 sample=0\n{}",
        times(region, MAX_LAYERS)
    );
    let mut d = Rig::text(&delayed, constant(96000, 16384), 48000.0, 48000.0);
    d.engine.note_on(0, 0, 0, 60, 1.0);
    assert!(d.engine.element_voices() as usize == MAX_LAYERS - 1);
    assert!(d.engine.counters().skipped_notes() == 1);
    d.run(72000); // 1.5 s; the delay is 1.43 s
    assert!(d.engine.element_voices() as usize == MAX_LAYERS);
}
