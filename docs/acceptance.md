# Acceptance: the probe sounds against the fork and the reference

Engine names below (`laws::pitchKeyFollowCents`) are the C++ engine's, which these takes were compared with; the Rust
engine's functions carry the same names in snake case in `crates/sample-voice/src` where they still exist, and its
replay test holds it to the C++ engine's output.

Probe sound A: a 17-region pad with mono and stereo sources (two pad parts of one multi-part setup on
the reference that convert to the same patch), as the converter wrote it for the sample-engine fork
(analog-0.4.12-sampler-0.8.4 output). The patch (17 regions: 16 mono, hard-panned in pairs, and one stereo region over keys 101-127 at
-7.12 dB; sources at 44.1, 40 and 20 kHz; loops of 6k-94k frames; filter type 0, cutoff 244,
resonance 6, the filter envelope at depth +52 with depth velocity sensitivity +39; amplitude attack
30, release 127; velocity sensitivity 0), so one sound text serves both: the patch's SFZ mapped one to
one onto sound format v0. Samples, recordings and renders stay on the measuring machine; nothing of them is in
this repository, and recordings are named here by run and take identifiers only.

## (a) Against the fork's element voice

Run at b9e55b2 (milestone 1). From round 2 the engine follows the reference where the two differ
(staging, pan: (c)), so its levels no longer equal the fork's; the table stands for the voice
machinery it checked.

The same CLAP note events (48 kHz, 128-frame blocks) rendered by the fork's plugin (an Oscairn Sampler
0.8.5 macOS build; its release time at index 127 is origin/Oscairn's 105.7 s, as the equal release
slopes show; loading the setup's own node state) and by this plugin (the
sound prepared through `oscairn.sound-contexts` from its text form, samples through
`oscairn.assets`), with Hermite (the fork's interpolation; `OSCAIRN_SAMPLER_INTERPOLATION=hermite`) for
the null test and separately with the engine's 20-tap kernel. Sequences: single notes at keys 30, 50,
60, 76, 95, 110 (one per region pair, 110 the stereo region), velocity 100, 3 s held; key 60 at
velocities 30 and 127; a four-note chord started off the block grid and released in turn.

Measures: level, RMS over the held part (1-3 s), engine against fork; attack, onset to -1 dB of the
held level (1 ms resolution); release slope, a line fitted to the level 0.2-3 s after the note-off;
octave bands 62.5 Hz-16 kHz of the held part (Welch), the largest difference over the bands within
50 dB of the loudest; the null: the residual after the best fractional time alignment per 100 ms
window, median over 0.15-0.65 s (early) and 2-3 s (late), the worse channel. The fork's read
position is computed in float per block and drifts by up to a frame a few seconds into a note
(stock sfizz's arithmetic; it also stalls each voice's position one frame at its second block), so
the late null is limited by the fork itself: the last column is the fork against itself rendered in
96-frame blocks. The engine renders bit-identically at 96 and 128 frames (and split anywhere).

| sequence | level herm / sinc (dB) | attack fork / herm / sinc (ms) | release slope fork / herm / sinc (dB/s) | bands herm / sinc (dB) | null early / late (dB) | fork 128 vs 96 early / late (dB) |
|---|---|---|---|---|---|---|
| key 30 | +0.000 / +0.000 | 6.0 / 6.0 / 6.0 | -0.380 / -0.380 / -0.380 | 0.01 / 0.08 | -80.4 / -64.5 | -86.5 / -70.5 |
| key 50 | +0.000 / +0.001 | 6.0 / 6.0 / 6.0 | -0.829 / -0.829 / -0.829 | 0.01 / 0.07 | -68.3 / -53.0 | -70.9 / -55.6 |
| key 60 | -0.000 / +0.005 | 6.0 / 6.0 / 6.0 | -1.443 / -1.443 / -1.443 | 0.00 / 0.53 | -71.0 / -53.9 | -86.4 / -79.8 |
| key 76 | -0.000 / +0.045 | 7.0 / 7.0 / 7.0 | -2.698 / -2.699 / -2.701 | 0.05 / 0.67 | -41.4 / -25.0 | -53.0 / -36.2 |
| key 95 | +0.000 / +0.090 | 5.0 / 5.0 / 5.0 | -7.778 / -7.781 / -7.836 | 0.03 / 4.58 | -47.9 / -31.9 | -47.3 / -30.7 |
| key 110 (stereo) | -0.000 / +0.277 | 5.0 / 5.0 / 5.0 | -13.661 / -13.662 / -13.701 | 0.00 / 60.17 | -61.6 / -49.9 | -65.7 / -53.5 |
| key 60, velocity 30 | -0.000 / +0.000 | 6.0 / 6.0 / 6.0 | -3.223 / -3.223 / -3.223 | 0.00 / 0.00 | -81.0 / -64.7 | -93.5 / -89.5 |
| key 60, velocity 127 | -0.000 / +0.023 | 6.0 / 6.0 / 6.0 | -1.286 / -1.286 / -1.293 | 0.00 / 0.49 | -62.1 / -44.6 | -81.5 / -70.8 |
| chord | +0.000 / +0.002 | 158.7 / 158.7 / 158.7 | -1.427 / -1.427 / -1.427 | 0.00 / 0.19 | -61.1 / -44.3 | -60.3 / -43.0 |

The 20-tap kernel's band differences of 4.58 dB (key 95) and 60 dB (key 110) are in the 16 kHz
octave, above the source's band (the 20 kHz source played at key 110 has nothing above 11.2 kHz):
the fork's Hermite images, which the kernel removes. Below the 16 kHz octave every band within 40 dB
of the loudest is within 0.92 dB of the fork; the bands further down hold Hermite's aliases at about
-105 to -115 dB, where the kernel leaves up to 9 dB less.

| check | tolerance | result |
|---|---|---|
| level, Hermite | ±0.05 dB | pass (all within 0.001 dB) |
| level, 20-tap kernel | ±0.3 dB | pass (largest +0.277 dB, the stereo 20 kHz source) |
| attack | ±1 ms | pass (equal at the analysis's 1 ms) |
| release slope, Hermite / 20-tap | ±1 % | pass (largest 0.04 % / 0.75 %) |
| octave bands, Hermite | ±0.2 dB | pass (largest 0.05 dB) |
| octave bands up to the 8 kHz octave within 40 dB of the loudest, 20-tap | ±1 dB | pass (largest 0.92 dB) |
| null, early window, Hermite | -40 dB or lower | pass (worst -41.4 dB, key 76) |
| null, late window | reported, not gated (limited by the fork's own block dependence) | - |

0.9.0, the 8-tap kernel (docs/design.md): the same sequences rendered by `pcbench render` (every region decoded
whole: the plugin's renders through a host stream and are not repeatable run to run), the kernel against Hermite
in the same build (Hermite, the fork's interpolation, is unchanged and equal in both builds; its level is the
fork's within 0.001 dB above), 0.8.0's 20-tap kernel / 0.9.0's 8-tap kernel:

| sequence | level re Hermite (dB) | release slope Hermite / 20-tap / 8-tap (dB/s) | bands to the 8 kHz octave, largest difference (dB) | 16 kHz octave re Hermite (dB) |
|---|---|---|---|---|
| key 30 | +0.000 / +0.000 | -0.404 / -0.404 / -0.404 | 0.01 / 0.01 | -8.1 / -1.8 |
| key 50 | +0.000 / +0.000 | -0.913 / -0.913 / -0.913 | 0.00 / 0.00 | -5.5 / -4.3 |
| key 60 | +0.004 / +0.003 | -1.611 / -1.612 / -1.612 | 0.34 / 0.23 | +1.1 / +0.0 |
| key 76 | +0.029 / -0.063 | -3.213 / -3.215 / -3.210 | 0.65 / 0.86 | -3.3 / -6.7 |
| key 95 | +0.104 / +0.060 | -9.009 / -9.080 / -9.046 | 1.09 / 0.57 | -2.5 / -1.3 |
| key 110 (stereo) | +0.278 / +0.234 | -14.829 / -14.886 / -14.877 | 0.28 / 0.24 | -54.7 / -16.9 |
| key 60, velocity 30 | -0.000 / +0.000 | -3.764 / -3.764 / -3.764 | 0.00 / 0.00 | -8.2 / -0.7 |
| key 60, velocity 127 | +0.028 / +0.016 | -1.401 / -1.408 / -1.405 | 0.72 / 0.38 | +1.5 / +0.1 |
| chord | +0.001 / -0.000 | -1.659 / -1.659 / -1.659 | 0.18 / 0.09 | -5.9 / -5.2 |

| check | tolerance | 20-tap (0.8.0) | 8-tap (0.9.0) |
|---|---|---|---|
| level against Hermite | ±0.3 dB | pass (+0.278) | pass (+0.234) |
| release slope against Hermite | ±1 % | pass (0.79 %) | pass (0.41 %) |
| octave bands up to the 8 kHz octave within 40 dB of the loudest, against Hermite | ±1 dB | 1.09 dB (key 95) | pass (0.86 dB) |

The 16 kHz octave is above most of these sources' bands: at key 110 the 20-tap kernel removed what the
transposition folds there, the 8-tap kernel keeps part of it as the reference does ((f), above the root).

Not reproduced on purpose (known differences from the fork): its one-frame position stall at each
voice's second block, its block-dependent float positions, and its reads past a sample's end at a
loop crossing (these samples end exactly at their loop ends; the engine stitches the loop).

Verified and closed (#1): the 8-tap kernel's aliasing two octaves above a sample's root (-46.6 dB)
matches the reference (-46.7 dB, see (f) below), while 1-12 semitones above the root stay below the
reference's alias floor and below-the-root images match within 1.9 dB; the old noise-image premise
is superseded by the 8-tap saw measurements, click-free releases/retriggers are locked by regression
tests (`sinc_aliasing_and_below_root_fidelity`, `release_and_retrigger_fade_without_clicks`), and
per-element levels (`element1_level`..`element32_level`) plus the Elements Overview Table widget are
exposed. The engine's segment ends wait for the next control step (at most 15 frames); on the pads
this touches nothing measurable (the attack ends on flat decays).

## (b) Against the reference: probe sound A

Recordings: the reference's takes `p2_62`, `p2_70`, `p2_78`, `p2_70v30` of run release-law-2026-11-14 (44.1 kHz; the
part alone at Part Volume 100, effects off; velocity 100, or 30 for `70v30`; note held 2.0 s; 40 s).
The engine and the fork rendered the same notes at 44.1 kHz. Levels: RMS in 0.25 s windows; "held"
is 1-2 s after the onset; tails relative to each take's own held level.

The engine renders without part volume (it belongs to the multi-part setup: the converter carries it as the
part's level); the engine's renders are lowered by -4.125 dB, Part Volume 100 on the reference's
measured part volume law (c), for this comparison.

| note | held: reference | engine | engine - reference |
|---|---|---|---|
| 62, velocity 100 | -28.44 dB | -28.50 | -0.06 dB |
| 70, velocity 100 | -28.78 | -28.81 | -0.02 |
| 78, velocity 100 | -28.79 | -28.77 | +0.02 |
| 70, velocity 30 | -31.63 | -31.26 | +0.37 |

(Before this round the engine, with the fork's staging and pan law, was 9.15-9.56 dB louder: the
fork's staging 2.07 dB, the sfizz pan law's +3.01 dB on the hard-panned mono key banks, and the part
volume 4.125 dB.) At velocity 30 the reference is 0.37 dB softer relative to velocity 100 than the
converted sensitivity 0 gives (D4).

Tail after the note-off, relative to the held level (dB), at 2-second steps from 0.1 s (engine with
this round's cutoff and filter-release laws, (d)):

| note | | 0.1 s | 2.1 | 4.1 | 6.1 | 8.1 | 10.1 | 14.1 | 20.1 | 30.1 | 36.1 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 62 | reference | -0.1 | -2.5 | -20.7 | -49.3 | -51.4 | -50.0 | -55.5 | -58.1 | -64.7 | -68.3 |
| | engine | -0.1 | -2.2 | -19.2 | -48.1 | -49.9 | -49.2 | -54.1 | -56.7 | -63.1 | -66.5 |
| 70 | reference | -0.7 | -4.3 | -30.5 | -56.5 | -56.5 | -55.4 | -53.2 | -64.0 | -63.0 | -72.2 |
| | engine | -0.9 | -3.9 | -29.0 | -56.0 | -56.0 | -55.0 | -53.1 | -63.6 | -62.9 | -71.6 |
| 78 | reference | -0.2 | -6.0 | -39.9 | -56.6 | -43.0 | -45.4 | -64.8 | -50.2 | -70.6 | -64.6 |
| | engine | -0.3 | -5.7 | -39.5 | -56.3 | -42.9 | -45.6 | -66.0 | -49.9 | -71.0 | -65.7 |
| 70, velocity 30 | reference | -1.0 | -10.9 | -36.3 | -53.5 | -53.5 | -52.5 | -50.3 | -61.0 | -60.1 | -69.2 |
| | engine | -1.0 | -10.3 | -38.3 | -53.3 | -53.4 | -52.4 | -50.6 | -60.9 | -60.4 | -69.0 |

Which way the tail differs, settled: with each take referred to its own held level and the part
volume applied (so absolute levels agree, -0.1 to +0.4 dB), the reference's tail is never louder than
the engine's. The earlier claim (the reference's tail 8-10 dB louder from the release on) compared
absolute levels without the 9 dB of staging, pan law and part volume; it is wrong. Before this round
the engine was 5.9-6.9 dB above the reference at 4.1 s (the fork's cutoff table at the bottom and its
filter-release time at index 86); now it is +1.5, +1.5, +0.4 and -2.0 dB.

| check | tolerance | result |
|---|---|---|
| absolute held level (part volume applied) | ±1 dB | pass (-0.11 to +0.29 dB) |
| tail while the filter envelope closes (4.1 s) | ±2 dB | pass (+1.5, +1.5, +0.4 dB; velocity 30 at the limit, -2.0 dB) |
| tail after the filter has closed (6.1-36.1 s) | ±3 dB | pass (largest 1.8 dB, note 62) |

## (c) Level staging, pan and part volume against the reference

Recordings `a_*` of run pcm-round2-2026-11-14 (44.1 kHz, one element, filter Thru,
effects off, velocity sensitivity 0): a mono saw source wave and a stereo pad source wave at note 60 with the
element pan at 1, 8, 16, ..., 127; the hard-panned mono key-bank pairs of the pads' wave at note 70
with element pans 1, 32, 64, 96, 127; part volume 127 to 16; element level 100 and 64. The engine
rendered the same source waves (the extraction is bit-identical to the converted library's).
Level: RMS per channel 0.5-1.2 s after the onset.

- Staging: a full-scale sample at element level 127, part volume 127, pan centre plays at -9.43 dB
  per channel, mono and stereo alike (the fork's staging was 2.07 dB above that; earlier estimated at
  1.84 dB from sine probes, K28).
- Pan: the key bank's pan and the element pan add in raw steps (a key bank's -100..100 as 1..127),
  clamped, and the sum takes the element's balance law (K1): the near side keeps the centre level,
  the far side falls as sin^2. Mono and stereo samples alike. A hard-panned mono key bank therefore
  plays at the centre level on its side (no +3 dB), and with the element pan hard left a right-panned
  key bank sounds at the centre on both sides.
- Part volume: (volume / 127)^2 on the 0.375 dB grid, the element level's law: 120 -1.125, 112 -2.25,
  100 -4.125, 90 -6.0, 80 -7.875, 64 -12.0, 48 -16.875, 32 -24.0, 16 -36.0 dB, every point within 0.01
  dB. It belongs to the multi-part setup (the part's level), not the engine's; the converter writes 0.851 (-1.40
  dB) for the pads' volume 118, where the law gives -1.125 dB: for the converter.

| check | tolerance | result |
|---|---|---|
| mono and stereo, element pans 1-127, each side | ±0.25 dB | pass (largest 0.14 dB, pan 120) |
| hard-panned key banks with element pans 1-127 | ±0.25 dB | pass (largest 0.18 dB, pan 1) |
| element level 100, 64 | ±0.25 dB | pass (0.00, 0.02) |

## (d) Filter laws against the reference

Recordings `b_*` (run pcm-round2-2026-11-14), one element, a saw or a white-noise source wave.

- Cutoff at the bottom of the range: a saw at note 36 (harmonics of 65.46 Hz) through type 0 at
  resonance 0, key follow 0, cutoff 0-384 in steps of 16; the cutoff fitted to the harmonics' levels
  against a model of the two 44.1 kHz sections (the same fit of the engine's renders returns the
  engine's table to 0.5 cents, which checks the method). From 264 up the fork's knots agree within
  35 cents (256 -35, 272 +7, 288 -17, 320 -23, 352 -22, 384 -10); below, the reference sits 60-310
  cents lower (the fork extrapolated below 144 and its knots 144-256 came from noise). The engine now
  takes the measured knots 0-256 (fit residual 0.08-0.26 dB on the harmonics): 0 -5932 cents (14.4 Hz),
  128 -4281, 256 -2773.
- Filter envelope release: the cutoff held at +4800 cents over index 300, released to 0 at indices
  48-104 with the amplitude held; the cutoff path fitted per 93 ms window. Straight in cents and taking
  1.5 x the decay table's time, as the fork, except within each octave of 8 indices: 8k 1.0 (48 0.98,
  64 0.995, 72, 80, 88, 96, 104 within 1.5 %), 8k+2 0.9875 (82, 90), 8k+4 0.973 (76, 84, 92, 100), 8k+6
  0.9525 (86); odd places interpolated. Residual: the path fits within 31 cents rms, but the best fit
  needs the reference's release to start 15-150 ms after the engine's, growing with the index (not the
  recorder's event jitter, which is under 12 ms): not modelled.
- Filter envelope hold (the piano holds 127): 96, 112, 127 against the fork's law (extrapolated past
  80): the reference 1.0 %, 1.3 %, 1.8 % shorter. Kept.
- Types 4 and 5 (white noise, root key): cutoffs 373-1023, HPF cutoffs 0-512: every octave band to 8 kHz
  within 0.35 dB of the reference (an overall +0.14 dB); the 16 kHz octave 0.4-1.1 dB low, the
  interpolation kernel's droop at the root (item (e)).
- Element EQ: the probes did not load on the reference (the recorder kept the previous performance;
  so did a white-noise Thru probe), so EQ is not measured.

## (e) Voice end

Recordings `c_end*`: a sine source wave at element level 127 (and 64 once), release 96, 104, 112, 120. The
reference's release is a straight line in dB at the table's rate down to -96.45 dB below the held
level (96: -96.46, 96 at level 64: -96.43, 104: -96.47, 112: -96.47 on the fitted line at the last
non-zero sample), where the voice ends (digital silence). The take at 120 was too short to reach its
end (92 s) and is not used. The engine now ends there too (it ended at -90 dB, the fork's floor):
end level re held, last 50 ms, reference / engine: 96 -96.39 / -96.25, 104 -96.48 / -96.38, 112
-96.53 / -96.40 dB; end time after the onset 13.39 / 13.45, 26.08 / 26.19, 51.33 / 51.68 s (the
recorder's note-off falls 0-0.35 s off its nominal time). Decays to level 0 keep the fork's -90 dB
floor (K44: the reference holds about -95 dB there; not measured here).

| check | tolerance | result |
|---|---|---|
| level where the voice ends, releases 96-112 | ±0.5 dB | pass (0.10-0.14 dB) |

## (f) Interpolation against the reference

Recordings `d_saw*`: a saw source wave's single-cycle loops (44.1 kHz, root keys 24, 36, 48) played at
their root and 1-11 semitones above, filter Thru. The output's harmonic levels against the stored
cycle's own give the kernel's response at each harmonic's source frequency; the power off the
harmonics (images, aliases) is read against the total. (The white-noise Thru probes did not load on
the reference, see (d); the root-24 region's analysis did not resolve, so below the root the
reference was measured in round 3 instead, below.)

Response at 0.5 / 0.7 / 0.8 / 0.85 / 0.9 / 0.95 of the source's Nyquist (dB), and off-harmonic power (rerun for
0.9.0 with both builds; 0.8.0's 20-tap bank, 0.9.0's 8-tap bank, docs/design.md):

| transposition | reference | 20 taps (0.8.0), 44.1 kHz | 8 taps, 44.1 kHz | 8 taps, 48 kHz host |
|---|---|---|---|---|
| root (1.000) | 0.0 -0.7 -0.7 -0.4 -0.2 0.0; -78 dB | 0.0 -0.7 -0.7 -0.4 -0.1 0.0; -90 | 0.0 -0.7 -0.7 -0.4 -0.1 0.0; -90 | -0.1 -2.0 -2.4 -2.9 -3.6 -4.7; -70 |
| +1 (1.059) | -0.4 -2.1 -4.1 -5.6 -6.7 -7.9; -69 | 0.0 -0.4 -2.2 -3.6 -6.4 -9.7; -81 | -0.4 -2.4 -4.7 -5.4 -6.4 -7.4; -72 | -0.4 -2.8 -4.2 -5.0 -6.1 -7.5; -74 |
| +2 (1.122) | -1.6 -4.5 -6.5 -8.1; -70 | -0.4 -2.0 -7.2 -11.8; -87 | -1.4 -4.5 -7.1 -8.5; -74 | -1.9 -4.2 -6.3 -7.7; -77 |
| +5 (1.335) | -5.5 -13.6; -73 | -0.5 -11.2; -81 | -5.9 -13.5; -78 | -5.7 -14.1; -85 |
| +7 (1.498) | -10.5; -75 | -11.1; -89 | -10.1; -83 | -10.2; -84 |
| +11 (1.888) | -17.3; -75 | -17.9; -84 | -16.8; -78 | -17.2; -84 |

Further up (round 0.9.0, run pcm-interp8-2026-11-14, takes `x_up*`): the root-48 cycle at note 48 raised by the
pitch bend alone, response at 0.1 / 0.2 / 0.3 / 0.5 of the source's Nyquist:

| transposition | reference | 20 taps (0.8.0), 44.1 kHz | 8 taps, 44.1 kHz | 8 taps, 48 kHz host |
|---|---|---|---|---|
| +12 (2.0) | -0.5 -2.6 -6.2 -18.3; -73.3 | -0.0 -0.2 -1.5 -17.9; -75.9 | -0.5 -2.6 -6.2 -18.2; -73.8 | -0.5 -2.5 -5.9 -18.0; -82.9 |
| +24 (4.0) | -0.5 -2.4; -46.7 | -0.9 -5.6; -56.6 | -0.5 -2.4; -46.6 | -0.5 -2.4; -48.4 |
| +36 (8.0) | not measured | -0.9; -38.0 | -0.5; -35.6 | -0.6; -36.1 |

- At the root the reference passes the source unchanged; so does the engine at 44.1 kHz (the 1.0 kernel's row 0
  is the identity). At a 48 kHz host the root is a transposition of 0.919 at the output rate and plays through
  the kernel: its droop is the reference's own below the root, and the off-harmonic -70 dB are its images that a
  48 kHz output folds off the harmonics (above 22 kHz mostly; the 20-tap bank: -84).
- Above the root the reference's cutoff follows the step, with an 8-tap kernel's slope: the 8-tap bank fits it
  within 0.75 dB at every measured point from 1 to 24 semitones (the 20-tap bank was off by up to 5 dB) and
  aliases as it does: less than the reference from 1 to 12 semitones, as much at 24 (-46.6 against -46.7 dB; the
  20-tap bank 10 dB less). The cutoff for each transposition (`laws::kernelCutoff`): 0.88, 0.78, 0.495, 0.33, 0.08
  at 1, 2, 5, 7, 11 semitones, the best fits of the continuous 8-tap kernel to the reference's response (within
  0.5 dB rms each), linear between, and 0.05 from 12 semitones (the reference at 12 and 24 fits 0.01-0.05: an
  8-tap kernel narrower than that is all window).
- +36: the reference's take (note 59, 11 semitones above the root, bend +24) played 24 semitones above the root,
  as the +24 take: in that take its pitch stops there (register D23); no reference take at +36.

Below the root (round 3, run pcm-round3-2026-11-14, takes `q_bend*`): the root-48 cycle at note 48 bent
down by the pitch bend (range -1 to -12; a coarse tune would pick another sample: the reference selects
by key plus coarse tune). The reference's response is the same at 1, 5, 7 and 12 semitones down: 0.3 /
0.5 / 0.7 / 0.8 / 0.85 / 0.9 / 0.95 of the source's Nyquist about -0.4 / -0.2 / -1.2 / -2.2 / -2.6 / -3.9 /
-5.0 dB, off-harmonic power -72 to -83 dB. The 8-tap 1.0 kernel fits it within 0.19 / 0.35 / 0.15 / 0.06 dB
rms at 1 / 5 / 7 / 12 semitones down (44.1 kHz; at most 0.59 dB), the 20-tap bank's 0.95 within 1.04 / 1.42 /
1.00 / 1.07 (at most 2.27). At 24 semitones down (take `x_down24`, band levels against the reference's at the
same points) the 8-tap kernel is within 0.06 dB rms (at most 0.09), the 20-tap 1.06 (at most 1.63). The take at
2 semitones down does not resolve in this analysis for either.

Images below the root (0.9.0, the same `q_bend*` takes): a single-cycle loop has no harmonic above its
length's half, so the output's harmonics above it are images alone (harmonic m is the image of source harmonic
L - m); their level against the source harmonic's, banded by where the image sits, 1.0-1.1 / 1.1-1.2 / 1.2-1.4 /
1.4-1.6 of the source's Nyquist (dB):

| down | reference | 20 taps (0.8.0), 44.1 kHz | 8 taps, 44.1 kHz | 8 taps, 48 kHz host |
|---|---|---|---|---|
| 7 | -8.2 -11.3 -18.5 -31.7 | -17.1 -37.2 -68.0 -80.8 | -8.2 -11.3 -18.3 -31.3 | -8.0 -12.0 -18.3 -32.9 |
| 12 | -8.1 -12.3 -18.9 -34.8 | -16.7 -38.4 -80.3 -79.3 | -8.0 -12.0 -18.3 -32.9 | -8.3 -11.7 -18.2 -33.3 |

| check | tolerance | 20 taps (0.8.0) | 8 taps (0.9.0) |
|---|---|---|---|
| root, 0.5-0.95 of the source's Nyquist, 44.1 kHz | ±0.5 dB of the reference | pass (0.04 dB) | pass (0.04 dB) |
| above the root, aliases, 1-11 semitones | at or below the reference's | pass (-81 to -89 against -69 to -75) | pass (-72 to -83, 48 kHz host -74 to -85) |
| +12, aliases | at or below the reference's (-73.3) | pass (-75.9) | pass (-73.8; 48 kHz host -82.9) |
| +24, aliases | the reference's within 0.5 dB, or below (-46.7) | pass (-56.6) | pass (-46.6; 48 kHz host -48.4) |
| +36, aliases | reported (no reference take) | -38.0 | -35.6 |
| below the root, response, 1-12 semitones | reported (fit rms) | 1.00-1.42 dB rms, at most 2.27 | 0.06-0.35 dB rms, at most 0.59 |
| 24 semitones down, response | reported (rms against the reference) | 1.06 dB, at most 1.63 | 0.06 dB, at most 0.09 |
| below the root, images | the reference's within 2 dB | fail (8.6-61 dB fewer) | pass (within 1.9 dB) |
| above the root, response | reported | up to 5.0 dB off (+5: -0.5 against -5.5 at 0.5 of Nyquist) | within 0.75 dB at every point, 1-24 semitones |

## (g) Probe sounds B (a piano) and C (a bass) against the reference

Recordings `e_*`: probe sound B, an 854-region stereo piano (18 elements, 854 regions of 854 stereo samples, filter
types 5, 4 and 0, element EQ Boost6, half damper, a key-off element, level scaling, time key follow)
and probe sound C, a two-layer bass (2 elements of a stereo pad wave an octave apart, filter type 4),
each alone, effects off, Part Volume 127; the piano's part Velocity Sensitivity Offset set to 64 (its
own offset, above 64, is not carried by the converter and not built here: at velocity 80 it plays the reference 1.51 dB louder, D10). Piano:
keys 33, 48, 60, 72, 96 at velocities 30, 80, 120, held 3 s; bass: keys 35, 37, 40 at velocity 100,
held 2 s. The engine rendered the same source samples through sound texts written from the
parts' own parameters (the converter is out of scope). Measures: level 0.05-1.0 s after the
onset; octave bands 62.5 Hz-8 kHz over 0.05-1.5 s (Welch), the largest difference within 40 dB of
the loudest after the level difference; the time to 10 and 20 dB below the peak; the release, the
time from the note-off to 30 dB below the level there.

Measured on the way (recordings `f_*`, `h_*`, `i_*`, `j_*`, `k_*`, `l_*`):
- Element EQ: with any filter type but Thru, Boost6, Boost12 and Boost18 are flat gains of +6.02,
  +12.04 and +18.06 dB (every octave band within 0.15 dB) and 2-band at 0 dB is flat (0.02-0.1 dB);
  with the filter Thru the EQ is bypassed (all types equal). P.EQ and 2-band with gain: (k).
- Half damper (a sine, release 40): with the switch on and the pedal down, a key-up enters the
  release at the half damper time (103: 4.07 dB/s, 127: 0.61, 64: 121 dB/s, the release table's rates);
  at pedal 64 the index in between in proportion (40 + 63 x 64 / 127 = 72: 60.6 dB/s, table 60.5); pedal
  up: the element's own release; switch off: the pedal holds the note. On the piano, whose envelope is
  still in its decays at the key-up, the note plays on under the pedal exactly as held: the engine
  starts the half damper's release only at the sustain. Round 3 takes `w_*` (run pcm-round3-2026-11-14) confirm
  it and add: a sine still decaying toward a sustain of 80 at the key-up decays on under the pedal as held; half
  pedal before the key-up releases at the index in between (60 dB/s at 64); the pedal moved during the release
  (127, 64, 127, 32, 0) changes the rate each time; the pedal pressed only after the key-up (during the
  element's own release) slows the release to the half damper time. A release entered again keeps the new
  index's rate from where it stands (4.25 dB/s from -35 dB at time 103; the table 4.07), it does not take the
  full-scale segment's time. Engine against reference on the four takes: every rate within 0.1 dB per 0.2 s,
  the transitions within the recorder's timing (50 ms).
- Filter gain 200-255 against the fork's law (relative to 230): within 0.44 dB (245: +5.66 measured,
  +5.22 the law).

| take | level eng - ref (dB) | bands (dB) | to -10 dB ref / eng (s) | to -20 dB | release to -30 dB |
|---|---|---|---|---|---|
| piano 33, v30 / 80 / 120 | -0.12 / -0.16 / -0.20 | 0.25 / 0.52 / 0.23 | - | - / - / 3.00, 3.04 | 0.33, 0.32 / 0.30, 0.32 / 0.35, 0.35 |
| piano 48 | -0.16 / -0.22 / -0.24 | 0.12 / 0.08 / 0.05 | 0.99, 1.03 / 0.86, 0.91 / 0.90, 0.91 | 2.00, 2.05 / 1.77, 1.86 / 1.74, 1.83 | 0.35, 0.35 / 0.36, 0.37 / 0.35, 0.35 |
| piano 60 | -0.15 / -0.22 / -0.26 | 0.10 / 0.13 / 0.09 | 1.07, 1.14 / 0.89, 0.93 / 0.72, 0.76 | 2.19, 2.32 / 1.95, 2.07 / 1.71, 1.81 | 0.19, 0.21 / 0.31, 0.33 / 0.31, 0.30 |
| piano 72 | -0.20 / -0.27 / -0.30 | 0.11 / 0.14 / 0.34 | 0.10, 0.09 / 0.28, 0.29 / 0.24, 0.25 | 0.87, 0.90 / 1.06, 1.11 / 0.94, 0.99 | 0.16, 0.21 / 0.18, 0.17 / 0.24, 0.22 |
| piano 96 | -0.30 / -0.40 / -0.43 | 0.10 / 0.20 / 0.20 | 0.08, 0.08 / 0.09, 0.09 / 0.09, 0.09 | 0.18 (all) | 1.69, 1.66 / 2.03, 2.00 / 1.37, 1.38 |
| piano 60 v80, pedal down before the key-up, up at 4.7 s | -0.22 | 0.13 | 0.89, 0.93 | 1.95, 2.07 | after the pedal: 0.42, 0.43 (0.20 before the key-off element moved to the pedal's release) |
| bass 35 | +0.20 | 0.79 | 2.38, 2.38 | 2.70, 2.70 | 1.41, 1.41 |
| bass 37 | +0.21 | 0.74 | 2.29, 2.29 | 2.98, 2.95 | 1.48, 1.45 |
| bass 40 | +0.17 | 0.73 | 2.43, 2.31 | 2.95, 2.94 | 1.75, 1.58 |

| check | tolerance | result |
|---|---|---|
| level | ±1 dB | pass: piano -0.12 to -0.43, bass +0.17 to +0.21 |
| octave bands within 40 dB of the loudest | ±2 dB | pass: piano largest 0.52, bass 0.79 |
| times to -10 and -20 dB | ±10 % | pass: piano largest 6 %, bass 5 % |
| release to -30 dB | ±0.1 s or ±10 % | pass: piano largest 0.05 s; bass 40 at the limit (1.58 against 1.75, 9.7 %; a new take of the same note gives 1.58 on the reference, its note-off is the recorder's); after the pedal 0.43 against 0.42 |

The bass's two elements play the same stereo pad samples, the second at coarse tune -12. The bass
rows above are rendered with the sound text corrected for what round 3 measured (D11): the reference
picks an element's sample by the key plus its coarse tune, not by the key. Recorded by layer (round 3,
run pcm-round3-2026-11-14, takes `m_bas_*`): the reference's whole part is the sum of its layers
(gains 1.001 and 1.000, residual -37 dB); the first layer matched the engine already; the second,
played from the key's own region transposed an octave down, was +10.6 dB at 62.5 Hz and -10 dB at 8
kHz off; from the region of the key 12 below (root 30 for key 40, not root 42) every band after 0.5 s
is within 0.2 dB and its release to -30 dB is 1.58 s on both. A sine probe two octaves apart and a saw
an octave below its element's region confirm the selection (takes `m_tune_c12`, `m_down*`). In the
first 0.5 s the bands above 2 kHz are 0.6-1.6 dB low on both layers: open (with D3).

## (h) The part's velocity sensitivity against the reference

Recordings `m_vs_*` and `n_vs_*` (run pcm-round3-2026-11-14): a sine at element velocity sensitivity
+63 (a gate: only the top of the range sounds) and +32 (factor 1: level 40 log10 of the 0-2047
velocity), 14 and 18 depth / offset pairs, each at 7 or 11 velocities; `n_vlim_*`: two elements split
at velocity 64 and panned apart; `n_fvel_*`: a saw through type 0 at cutoff velocity sensitivity +63.
Each note's level is inverted through the element law to the velocity it played.

- Law (`laws::partVelocity2048`): the note's velocity on the element law's 0-2047 scale (16 a step to
  64, then 1023 / 63 a step), times the depth on that scale over 1024, plus twice the offset on that
  scale less 1024, truncated, clamped to 0-2047. Depth 64 and offset 64 leave the velocity as played;
  depth 0 leaves the offset alone. Fit over 150 notes at +32: rms 0.057 dB, at most 0.16 dB; the 98
  gate notes at +63 agree at every velocity. A form centred on 64 ((v - 64) depth / 64 + offset) is off
  by up to 64 steps.
- The moved velocity is the note's for everything: the element velocity limits (offset 96 plays every
  note on the upper element; 1023 on the scale counts as velocity 63, so the velocity is the highest
  step at or below), the level, and the cutoff velocity sensitivity (offset 96 opens the filter from
  velocity 64).
- Engine against reference, note by note: every level take within 0.12 dB; element selection equal on
  all 44 notes of the split takes; probe sound B (offset 69 against 64 at key 60, velocity 80): the
  reference +1.51 dB, the engine +1.50 dB.

Found on the way: the cutoff velocity sensitivity law (the fork's) leaves the saw at +63 23-26 dB too
quiet at velocities 20-40 (D15), and an element after the first plays 5.6 dB below the first with the
filter thru (D16, resolved in (i)).

| check | tolerance | result |
|---|---|---|
| level against the reference, 18 depth / offset pairs x 11 velocities | ±0.25 dB | pass (largest 0.12 dB) |
| element velocity limits under depth / offset | equal | pass (44 of 44 notes) |
| probe sound B, offset 69 against 64 | ±0.25 dB | pass (+1.50 against +1.51) |

## (i) Elements after the first, with the filter thru

Recordings `m_ph*`, `o_*`, `p_*` (run pcm-round3-2026-11-14): sines, saws and white noise on one to four
identical elements, element 2 alone (element 1 off or at level 0), element 8 alone, filter gains 128-255,
the filter thru and type 0 wide open. Two identical elements sum to 1.52 times one, every note alike: the
second is a scaled copy of the first (0.5227, no delay; residual -110 dB).

- With the filter thru, elements 2-8 play 5.63 dB below element 1, whatever the filter gain (which a thru
  filter ignores for every element); with a filter, elements 1 and 2 are alike. The engine takes 15 steps of
  the 0.375 dB grid, -5.625 dB, for elements 2-8 with the filter thru, by the element's number in the part
  (`element_number`, which the converter writes: a converter drops elements that are off, so the order
  of the sound's elements is not the number).
- Engine against reference: every take within 0.03 dB (19 takes), and the split takes of (h) within 0.10 dB.
- Found on the way: with type 0 wide open at the default filter gain (230) the engine is 0.21 dB above the
  reference (the fork's gain law there; D17).

| check | tolerance | result |
|---|---|---|
| level, one to four elements, element 2 and 8 alone, thru and type 0 | ±0.25 dB | pass (largest 0.03 dB with the filter thru; 0.21 dB with type 0) |

Element connection (run pcm-round3-2026-11-14, takes `u_conn*`): a saw through type 0 wide open with its
element connection at thru, insertion A and insertion B, both insertion switches off. All three play at
the same level (-20.364, -20.364, -20.369 dB; the waveforms equal after the recorder's note timing,
residual -66 dB), so `element_connection` changes only the output port (with `split_outputs`); the
engine within 0.2 dB of the reference on all three (the type 0 gain of D17).

## (j) Cutoff velocity sensitivity against the reference

Recordings `t_cv_*` (run pcm-round3-2026-11-14): a saw at key 36 through type 0, resonance 0, key follow 0,
envelope depth 0, at base cutoffs 150-700 and sensitivities -64 to +63 (11 pairs), 11 velocities each. Each
note's octave bands (0.15-0.45 s after its note-on) are matched against the engine's at every base cutoff
(sensitivity 0) to give the cutoff index the note played.

- The fork's law holds wherever the moved index stays at or above 0: the index moves by 0.115 x
  sensitivity x (velocity - 115) (+63 counting as 64, negative sensitivities mirroring the velocity as
  128 - v). Per unit of sensitivity the reference moves -12.95, -10.9, -8.65, -5.83, -4.06, -1.8, 0 and
  +1.26 to +1.58 at velocities 1, 20, 40, 64, 80, 100, 115 and 127 (the law: -13.1, -10.9, -8.6, -5.9, -4.0,
  -1.7, 0, +1.4), the same for every sensitivity and base cutoff.
- Engine against reference, note by note: every note within 40 dB of its take's loudest within 2.1 dB in
  level and 2.5 dB in octave bands (76 notes). Where base plus shift falls below index 0 the reference
  keeps going darker but not as the engine's table (which stops at index 0); those notes are 40-140 dB
  below the take's loudest (D15).

## (k) Element EQ against the reference

Recordings `s_*` (run pcm-round3-2026-11-14), `x_*` and `z_*` (run pcm-round4-2026-11-14): white noise through type 0
wide open, each EQ setting against the EQ thru: the peak (P.EQ) at frequency raw 0-511 (83-251 every 8; 187-255 every 4 at
Q raw 0, 4, 8, 12, 16, 20, 25, 31), Q 0-31, gains 32-96; the 2-band's low shelf at raw 0-511 (46-182 every 8) and high
shelf at raw 0-511 (131-241 every 8), gains 32-96, both bands together, and Q with the 2-band. Each take's response
(1/24-octave bands, 80 Hz-18 kHz) is fitted with a model; every one of the 191 takes within 0.05 dB rms of its model.

- Gains: (raw - 64) x 0.375 dB in both bands, boost and cut symmetric in dB.
- The peak is a biquad whose poles are those of a state-variable section at f = 2 sin(pi F / 44100), damping d = 1 / Q:
  a1 = f^2 + f d - 2, a2 = 1 - f d; the zeros keep the response at 1 at DC and at the Nyquist frequency with the gain
  at the centre (a boost: b = (1 + f d (G - 1) / 2, a1, 1 - f d (G + 1) / 2)); a cut is the boost inverted. With this
  model one frequency per raw value and one Q per raw Q fit every take (a constant-Q biquad needs the centre and Q to
  move with each other, by up to 19 %). Q = 0.7 x 2^(raw / 8): measured 0.701, 0.992, 1.400, 1.979, 2.795, 3.945, 6.10,
  10.22 at raw 0, 4, 8, 12, 16, 20, 25, 31 (the law 0.700, 0.990, 1.400, 1.980, 2.800, 3.960, 6.10, 10.27).
- One frequency table serves the peak and both shelves (the peak and the high shelf agree within 0.02 % at every raw value
  both were measured at); 14 Hz at raw 0 to 19.8 kHz at 255, irregular within its octaves (20-34 raw steps an octave);
  the raw value's low 8 bits index it (300 plays as 44). The high shelf's frequency stays within raw 131-241.
- The shelves are first order through the bilinear transform at K = 1.006 x 2 sin(pi F / 44100), the boost's pole and the
  cut's zero at the corner; Q does not change them.
- Near the top the peak's frequency is replaced by a lower one of its Q's own once the table passes a threshold that also
  depends on Q (Q raw 0: 3.74 kHz from raw 211 on; 8: 8.67 kHz from 239; 31: 14.4 kHz at 255); between the measured Q values
  both are interpolated (inferred).
- Engine against reference (the same takes, the engine's response against its own EQ thru): largest difference in 1/6-octave
  bands 0.24 dB (round 3 takes), 0.46 dB (round 4 frequency takes; raw 30 at 62 Hz, the analysis's lowest band), 0.37 dB
  (the top-of-range takes; Q raw 31 at 10 kHz); mean rms 0.03 dB. At other host rates the bands keep their frequencies in
  Hz (the coefficients at the host's rate; not compared with the reference).

| check | tolerance | result |
|---|---|---|
| response, every EQ take, 1/6-octave bands 62.5 Hz-16 kHz | ±0.5 dB | pass (largest 0.46 dB, 224 takes) |

## (l) Controller boxes against the reference

Recordings `v_*` (run pcm-round3-2026-11-14), `y_*` and `l_*` (run pcm-round4-2026-11-14): one or two boxes from the mod
wheel (and foot controller 1, breath, foot controller 2, the pitch bend) to the fine and coarse tune (sines, read in cents),
the cutoff, resonance and high-pass cutoff (saws and noise, read as the static setting whose octave bands match) and the
element level (sines at element levels 127, 100, 64, 32), the source stepped through 6 or 17 values while a note holds.

- A controller value v (0-127) enters a box as c = 8 v up to 64, then 512 + (v - 64) x 512 / 63 (1024 at 127): the wheel
  at 64 is 512, not 516 (the coarse tune at ratio +63: 1181 cents, not 1190). Foot controller 1 (CC 11) and breath (CC 2)
  map alike; foot controller 2 stays at the top (CC 4 does not move it); the pitch bend enters as its 14-bit value / 16
  (and bends the pitch as well). Every one of 68 fine-tune steps within 0.1 cent of the law.
- A box's output is (curve(c) + o - 1024) x ratio / 8 within +-8192 (o 1024 unipolar, 512 bipolar; ratio +127 plays as
  +128). Each box moves its destination by trunc(output x span / 8192), toward zero, before the boxes on one
  destination are summed (two boxes of +64: 24 cents at wheel 16, where the sum truncated once would give 25); the sum
  stays within +-span (two +64 boxes stop at 100 cents from wheel 64 on).
- Spans: fine tune 100 cents and coarse tune 2400 cents (whole cents, not tune steps); cutoff 1023 index steps (a box
  lands on the static index: base 300 + 255 at ratio +32, wheel 64, within the analysis's 3 steps); resonance 128 (within
  one step); element level 128 steps of the level law (16 boxes at four levels: rms 0.32 dB, the largest errors below
  -30 dB); high-pass cutoff 1023 (one take within 2 steps at 6080; inferred from the cutoff).
- Curves of type 0: parameter 5 is linear; 0, 2 and 8 measured at 17 points (whole cents: +-5 of 1024); 6, 9, 10 and two
  of type 2 were the analog engine's measurements of the same boxes. Since 0.9.10 the engine plays 35 curves (81 since 0.9.11) measured on the
  reference at the wheel's 128 values (a box on a pitch at ratio +8: about 1 of 1024; `crates/sample-voice/src/curves.rs`), straight between
  them; they agree with those 17-point tables at their points within 5 of 1024 (11 for the analog engine's, whose points
  sat at its earlier source map's values). Measured again against a take without a box, the 19 curves that start at the top
  (types 3, 14, 16 and 17, type 4 with 0 and 2, type 10 with 12) come down to 0 from there: they had been stored against their
  value at rest, 1024 too low (617 for type 4 with 2). Parameter 2 shapes every type but 0, 10, 16 and 17 (14 settings of those
  measured, no value differs). The table has 320 curves: 49 more with parameter 2 above 0, all that stock sampled parts use, were
  measured on 2026-12-26 the same way (a box on the pitch of an FM sound, a plain sine, at ratio +32, the wheel stepped through
  its 128 values, against a take without a box). Each was taken twice: every reading lies within 0.35 of a whole number and both
  takes give the same one. Two curves already in the table, taken again with them, read the same at all 128 values. The curves'
  shapes do not depend on the engine: the same values serve the three.
- Channel pressure (box source 2) enters a box through the same map as the wheel and moves it while the note holds
  (2026-12-05, `data/measurements/box-source-2-2026-12-05`: a Sine at key 69, one box to the fine tune at ratio +63, the
  source stepped 0, 8, ..., 120, 127 every 0.3 s; the pressure take equals the wheel take at every value, largest
  difference 0.5 cent; ratio -64 and the bipolar box follow the law within 3.0 cents, the sine's own +1.5 cent offset
  inside every error).
- The filter envelope's attack and decay 1 times (destinations 81 and 82; `data/measurements/box-dest-81-82-2026-12-05`,
  `esp3/`, one box ratio +16 from the mod wheel, a saw at 130.81 Hz through the probe's lowpass and filter envelope, the
  onset from a 65.41 Hz marker, the times read as the static series `s_atk` / `s_dcy` reads them): span 128 index steps,
  read at note-on. Wheel 0 plays the base index, wheel 64 adds 16 steps and wheel 127 adds 32 (attack 15.0 / 90.0 / 525.0
  ms against the static 32 / 48 / 64; decay 1 15.0 / 107.5 / 710.0 against 32 / 48 / 64). The box set's slots sum and clamp to -128..127;
  the sum is added to the element's time byte at the key-on and clamped to 0..127.
  Two boxes of +16 on 81 at wheel 64 from base 32 (`jobs4.txt`, `esp4/`) take 537.5 ms, the static 64 (522.5): the sum.
  The clamp at 127 is not measured (its takes are longer than the analysis window). The engine's own renders (`eng/`) are not
  a comparison: their decay 1 base is 0 where the takes' is 32, and their unlooped saw ends before the analysis's end
  window, so no engine-against-take table is given; the core test checks each box against the static index it lands on.
- The amplitude envelope's decay 1 and decay 2 times (destinations 76 and 77) and the filter envelope's decay 2 time
  (83), span 128 index steps, read at note-on, and the filter envelope's release time (84), span 128 index steps, read at
  the note-off: the box set's slots sum and clamp to -128..127, each is added to the element's time byte and the sum
  clamped to 0..127. Not measured: the reference
  was rendered with the probe in `data/measurements/box-dest-76-77-83-84-2026-12-07` (84 takes, `esp4/`), but its takes show
  no envelope time (every onset-to-peak and peak-to-half time reads 0-5 ms, noise, and the static series do not order by
  index), so the span, the sum of two boxes and the read time are as above, not from takes; the core test
  checks each box against the static index it lands on. A probe that shows the times is still to be written.
- The pitch envelope's hold, attack, decay 1 and decay 2 times (destinations 70-73) and the filter envelope's hold time
  (80), span 128 index steps, read at note-on, and the pitch envelope's release time (74), span 128 index steps, read at
  the note-off: measured on the reference (2026-12-20, 45 takes: sines with PEG Depth +32 for 70-74, a saw through LPF24D
  at cutoff 200 and FEG Depth +63 for 80, base index 32, mod wheel box ratio +-32 at wheel 0/64/127 against static indices
  16/32/48/64). At ratio +32 and wheel 64 (+32 steps -> index 64), every destination matches static 64: PEG hold 431.0 vs
  423.0 ms, PEG attack 401.1 vs 401.1 ms, PEG decay 1 399.1 vs 399.1 ms, PEG decay 2 399.1 vs 399.1 ms, PEG release 396.4
  vs 396.4 ms, FEG hold 429.0 vs 429.0 ms; ratio -32 at wheel 64 (-32 steps -> index 0) collapses each stage to instant;
  moving the wheel from 0 to 127 after note-on and before note-off on destination 74 matches static-plus-64 (not base 32),
  proving destination 74 is read at note-off. Core test `peg_feg_time_box_dests`.
- Not measured or not built: the boxes on the envelope depths (the filter envelope's depth did not move while a note held:
  read at note-on, not verified), the element LFO, pan, the part LFO. The knobs, ribbon and switches: (m).
- Engine: core test `controller_boxes` (the fine tune at five wheel values, the sum and clamp, a bipolar box, coarse,
  the element's switch, a curve, the bend as a source; cutoff and level boxes equal to their static settings), core test
  `box_source_2_pressure` (the fine tune at the takes' pressure values, and the sound not reported) and the
  ABI test `box_sources_drive_their_boxes`. Found on the way: a box made the reference's thru-filter sine probes of one
  recording batch play 6-40 dB quieter; the same jobs recorded again played at the normal level (a recorder-state
  artefact; only levels within one take are used).

## (m) The part's own box sources against the reference

Recordings `a_knob*`, `a_ribbon`, `a_sw1`, `a_sw2` (run pcm-round5-2026-11-14): one box on the fine tune (ratio +63,
read in cents against the take with the source at 0), the source a knob's stored part value (knob 1 at 0, 64, 256, 511,
512, 768, 1000, 1023; knob 8 at 768), the ribbon by its controller (CC 16) at 17 values, switches 1 and 2 by theirs
(CC 86, 87) at 0, 1, 63, 64, 65, 127.

- A stored knob value K enters the box as c = K: every one within 0.05 cent of trunc(K x 63 / 8 x 100 / 8192) (512 and
  511 both 49 cents, 1023 98). Knob 8 plays as knob 1. The knob's own controller (CC 17) did not move it in these
  probes.
- The ribbon by CC 16 follows the controllers' map (8 v up to 64, then 512 / 63 a step) at all 17 values within 0.1 cent.
- The switches by CC 86 / 87 also follow that map (63 plays 48 cents, 64 and 65 49): a continuous source; the switch
  itself sends 0 and 127, so the parameter is off (0) or on (1024).
- The filter envelope's depth as a box destination (`a_fegd_*`: a saw through type 0 at cutoff 300, the envelope's levels
  at the top, a note per wheel value through a ratio +32 box): the wheel at 64 and at 127 sound as the static depths
  +16 and +32 within 0.01 dB in every octave band, so its span is 64 raw steps; a held note does not follow the wheel
  (round 3, `v_fegd_*`): the depth is read when the note starts.
- The element LFO's depth through boxes (`b_pmd_*`, `b_amd_*`, `b_pmdw_*`, `a_pmd_*`, `a_amd_*`): a box from knob 1 on the element LFO's
  pitch and amplitude depth at ratios 8, 16, 32, 63 and -32, stored values 16-1023, and the mod wheel through pitch-depth boxes of 16, 32, 63 at
  wheel 32, 64, 96, 127. The depth is one function of the box output o = c x ratio / 8, whatever the ratio or the source
  (wheel and knob at the same o within 0.3 %): peak-to-peak pitch 0 up to o = 32, 4.61 cents from 64, 9.22 at 1024, then
  doubling about every 1024 to 1047 cents at 8056; amplitude 2.56 dB at 1024, 5.14 at 2048, 12.13 at 4092, 82.5 at 8056.
  A negative ratio gives no pitch modulation. The reference's depths come in steps (0.92 cent). The fork's law (K19:
  2^((2 ratio + cc - 253) / 16)) meets this only at large depths (6.45 cents measured against 0.31 at wheel 32, ratio
  16), and K30's amplitude points sit 0.3 dB below these at large depths and far below at small ones; both replaced. Hold-
  outs (batch A, ratio 32, knob 256 / 512 / 768 / 1023): 9.30 / 18.56 / 36.17 / 72.39 cents against the knots' 9.22 /
  18.44 / 35.97 / 71.95 (within 0.9 %); amplitude 5.14 and 12.14 dB against 5.14 and 12.13. Between the knots
  interpolated (unverified). Negative amplitude ratios (measured on a sine wave): ratios -32 and -64 alone give no
  amplitude modulation (0 dB swing); a -32 box cancels a +32 box linearly at mod wheel 0 / 64 / 127 (11.70 / 4.97 /
  0.00 dB swing, matching net box outputs 4096 / 2048 / 0).
- Per-box truncation, checked again on static knob values (`b_tr_*`): two, three or four boxes on the fine tune, each
  a fraction of a cent (knob 512 or 1023, ratio +1 or +2). Three boxes of 0.781 cent play 0.00 cents (summed then
  truncated: 2), three of 1.561 play 2.96 (4), two of 1.561 play 2.04 (3), three of 1.562 play 2.96 (4); single boxes
  of 2.344 and 1.561 play 2.04 and 1.02. On this engine's fine tune each box is truncated toward zero before the sum
  (as the round-4 takes `y_fine_sum`: 17 of 17 steps per box, the sum rule misses 6). The analog engine finds the sum
  truncated once on its cutoff. Checked on this engine's other destinations (`e_*`, `f_*`, `g_*`, knob boxes of +-1 and
  +-2, each a fraction of a step): the element level (11 settings against static levels 84-100: per box truncated, all
  11; summed and truncated 8, floored or rounded 7), the coarse tune (5 settings: 111 / 74 / 37 / -111 / 63 cents, the
  sum rules give 112, 75, -112, 65), the cutoff (three +1 boxes from knob 700, 10.94 steps each: the static index 448,
  per box, not 450; three -1: 448, not 446; band-shape distance 0.004 against 0.07). So on this engine every destination
  measured truncates each box before the sum. Two things found on the way: the cutoff's span is 1024, not 1023 (the
  wheel at 127 through +8 and at 64 through one or three +1 boxes land on 448, not 447), and a knob stored at 1023 plays
  as 1024 (a coarse box of +64 at knob 1000 / 1022 / 1023: 2343 / 2395 / 2400 cents), as a ratio of +127 plays +128.
  The analog engine's three +1 boxes on its cutoff (647, not 645) would fit per-box truncation too if its source there
  were 1024 rather than 1023 and its span 1024; that is for its own measurement to settle.
- The amplitude envelope's attack and release boxes (`b_att_*`, `b_rel_*`, `c_*_move*`): span 128 index steps; release
  slopes and attack times equal the static index's at 12 of 14 settings (the two others are analysis failures on the
  fastest releases, 20 ms to -50 dB). The release takes the box at the note-off (the wheel moved from 0 to 127 during
  the hold plays index 72, from 127 to 0 index 40); a wheel moved during the release changes its rate on the reference
  (1328 dB/s against 1871 for the new index from the start), which the engine does not follow (D18). The attack is read
  at note-on (inferred: the probe could not tell).
- The controllers' map above 64 takes whole steps, truncated: 512 + (v - 64) x 512 / 63 rounded down (round 6, batch N: a
  box of +63 on the part LFO's depth, 128 steps a full box, plays depths 78 / 94 / 110 at wheel 80 / 96 / 112, where the exact
  quotient gives 79 / 95 / 111; 45 wheel steps over five boxes all agree with the truncated map).
- Engine: the knobs, ribbon and switches are CLAP parameters (`docs/parameters.md`); ABI test
  `knobs_ribbon_and_switches_drive_their_boxes`; a destination's modulation sounds as the linear box it stands for
  (`modulation_sounds_as_the_equivalent_linear_box`, sample for sample).

## (n) High-pass key follow against the reference

Recordings `a_hkf*` (run pcm-round5-2026-11-14): white noise through type 4 (low-pass wide open, high-pass at 400), the
high-pass key follow at 0, 32, 64, 96 and 127, a note each at keys 24, 48, 60, 72 and 96; half-octave bands of each
note against the same note at key follow 64, the reference against the engine's render of the same probe.

- The high-pass moves by the cutoff key follow's law, (raw - 64) x 3.125 cents a key about key 60: rms 0.60 dB over 262
  bands within 40 dB of the passband (worst 4.6 dB, a noise band), key follow 0 to 127 alike. Key follow 64 is none.
- Engine: `fil_hpf_keyfollow`; core test `filter_types_4_5` (key follow 0 at key 84 lets a 110 Hz tone through a
  440 Hz high-pass; without the law it falls 24 dB).

## (o) Filter cutoff scaling and pitch key follow against the reference

Cutoff scaling (`a_cs_*`, run pcm-round5-2026-11-14): white noise through type 0 at cutoff 512 (key follow 0), break
points and offsets set three ways (all offsets +64; -64 / +64 / -32 / +127 at 36 / 48 / 60 / 72; +100 / -100 / 0 / +50 at
20 / 50 / 70 / 100) and all at -128, twelve keys each; each note matched against the engine's static cutoffs in 2-step
increments by its third-octave band shape.

- The cutoff index moves by 3.125 index steps an offset unit, the offset linear in key between the break points and flat
  beyond: rms 8.4 index steps over 28 notes (worst 22; notes past index 900, where the table tops out, and keys 12, 24
  and 108, where the transposed noise is too narrow to match, left out). A law in cents (37 cents a unit) fits no better
  (rms 78 against 94 cents). How scaling combines with boxes on the cutoff is not measured (the engine adds the scaling
  to the base the boxes move).

Pitch key follow (`i_pkf*`, `j_pkf*`, `a_pkf*`): a sine at keys 48 and 72 about centre 60 at every raw value 0-127, and
five keys about centres 48, 60 and 72 at four values.

- The centre note keeps its pitch; every key from it moves by a fixed number of cents a key: whole cents at every raw
  value (within 0.013), 0 at 64, 100 at 96, 200 at 127 and -200 at 0, in runs of 1 and 5 cents a step (64-74: 1, 74-90:
  5, ...); up and down alike within 0.022 cent. Centres 48 and 72: within 1 cent at 3,840 cents. The table is the
  engine's (`laws::pitchKeyFollowCents`). With an element's coarse tune folded into the key map by the converter, the
  centre is taken against the moved root (not measured together).

## (p) The part LFO against the reference

Recordings (runs pcm-round5-2026-11-14, batch D before its resonance take, and pcm-round6-2026-11-14, batch K): a sine at
key 60 (velocity 100, filter thru) with the part LFO on its pitch (destination 65), level (64) or pan (68); white noise
through type 0 at cutoff 512 for the cutoff (66). The pitch tracked by zero crossings, the level and pan by RMS over
each half of a square's cycle, the cutoff by third-octave band shapes matched against the engine's static cutoffs. Batch
D's takes after its resonance take play loud and level-modulated (a recorder fault) and are not used; batch K re-recorded
them.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| speed (Hz) | 2^(-4.26258 + 0.124591 s) at 2-63 (saw resets over 6-70 s; triangle zero crossings); speed 1 a 565 s cycle; 0 none | the same | within 0.7 % | 19 speeds |
| pitch depth (cents of the swing) | whole cents every 4 steps: 6 at 4, 23 at 32, 112 at 64, 531 at 96, 2400 at 127 | the table, linear between knots (between them unverified) | within 0.1 cent at the knots | 33 depths |
| waves | 13 shapes at speed 32: triangle from zero rising, triangle+ 0..1, saw up 0..1, saw down 0..-1, squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, trapezoid (twice the triangle, clipped), S/H 1 uniform within +-1, S/H 2 zero on 28 of 63 cycles, else uniform | the same; S/H by distribution (the sequences differ) | engine against reference pitch: squares rms 0.15 cents, saws 0.6, triangle+ 1.2, triangle and trapezoid 2.0-2.2 (the recorder's onset scatter, about 5 ms, on slopes of up to 740 cents a second) | 13 takes, 213-238 points each; S/H 63 cycles each |
| start phase | 0, 90, 120, 180, 240, 270 degrees: the wave from that phase | the same | rms 2.8-4.4 cents (speed 40) | 6 takes, 108 points each |
| start | 6-14 ms after the note | 10 ms (`laws::kPartLfoLag`) | the scatter | 4 takes |
| envelope | delay, fade in (dB line from -26 dB), hold, fade out (dB line to -26 dB): 0.017476 x 2^(raw / 13.635) s | the same | rms 0.3-1.5 dB of the swing | 15 takes |
| user wave | steps x A / 64 (+63 as +64); 2, 3, 4, 6, 8, 12, 16 steps; slope up / down / both: a straight line to the next step where it rises / falls / always, else held | the same | rms 0.03 cents (6 steps), 0.7-2.3 (slopes) | 10 takes |
| key-on reset | off: one oscillator, started by the first note, not reset later; each on: every note its own from its start (a second note's oscillator from its own start while the first runs on); first on: one, reset at a note while no other key is down | the same | phases within the tracker's resolution | 3 takes, two notes tracked apart |
| box on slot 1's depth (57) | trunc(output x 128 / 8192) depth steps, within 0-127 | the same | every step the law's depth | 45 wheel steps |
| slots | slots 2 and 3 as slot 1; two slots on the pitch add (64 + 64: 224.5 cents; 32 + 96: 555.6 against 554.5); the element's switch for a slot keeps it out | the same | within 1.3 cents | 5 takes |
| element ratio | no effect on the pitch (ratios 0-96, slots 1, 2); the level slot inert at 0 (as with depth 0); the cutoff still at 0 and at about half its swing at 64 | the cutoff's and the level's slots scaled by ratio / 127 (level: ratio 0 measured, scaling in between assumed as for the cutoff), the pitch's unscaled; the pan's and resonance's reported | - | 8 takes |
| element phase offset | no effect: offsets 1-5 on one element, 120 and 180 degrees on a second element two octaves up (each tracked apart), resets each on and first on | no effect; with reset off and more than one element reported | - | 8 takes |
| level | the low half of a square: depth level steps down from level 127 (the top half held at 127) | levelGain(127 - depth) | within 0.17 dB, rms 0.07 | 15 depths |
| pan | raw pan steps added, saturating: 34, 50, 57, 61, 62 at depths 16-80 (the balance law's grid), the far side silent from 96 | the table, linear between 16-step knots | within 0.22 dB | 5 depths and 3 silent |
| cutoff | 8 index steps a depth step | the same | the band-shape fits of engine and reference within 4 index steps | 5 depths, 10 plateaus |

The envelope (batch M, `m_delay*`, `m_fade*`, `m_hold*`, `m_fout*`, `m_dfh`: a square at speed 56 on the pitch, the
swing's size over time): the delay, fade in, hold and fade out take one time law, 0.017476 x 2^(raw / 13.635) s (0.20 s at
48, 0.45 at 64, 2.3 at 96, 5.2 at 112; within 4 % at 40-120 over 11 settings, within 0.02 s below); the fade in rises
along a straight line in dB from -26 dB to full, the fade out falls along one to -26 dB and then stops; a hold of 127 holds
for ever; they follow each other (delay, fade in, hold, fade out: `m_dfh`). Engine against reference over 15 takes: rms
0.3-1.5 dB of the swing's size (floored at -30 dB), the worst points at the segments' edges.

A recorder hazard found on the way: after a take with the part LFO on the cutoff, the reference stays changed for the rest
of the session, across loads (the next sines play 6-11 dB quieter, the pan's swing roughly halves, a level slot stops; the
pitch is not affected); after a take with a high resonance the next takes play loud and level-modulated. Every level, pan
and cutoff figure above comes from takes recorded before either in their session; later takes were re-recorded or left
out.

Not built (reported): the random speed (tempo sync is built since, D28), the resonance destination (its takes clipped), destinations other than
the four.

A box on slot 1's depth (destination 57; batch N, `n_b57_*`: the wheel stepped 0-127 through ratios +32, +63, +127 at depth
0, +63 at depth 32 and -32 at depth 96, a square on the pitch): the depth moves by trunc(output x 128 / 8192) raw steps
within 0-127, read continuously; every one of 45 wheel steps plays the law's depth (swings within 0.5 %, and 0.1 cent at
the small ones). Slots 2 and 3's depth destinations (58, 59) are not measured (reported).

- Engine: `plfo_*` (part), `plfo_box_sw*`, `plfo_ratio*`, `plfo_phase_offset` (element); core test `part_lfo` (the pitch
  square's plateaus, the slot switch, level and pan plateaus, each-on and first-on phases); the fuzz sets every part
  LFO setting at random.

## (q) Element selection: the fork's laws

Not re-measured here: the sample-engine fork measured element selection on the reference (its K51; batches of sine
elements at distinct levels, a note at a time) and this engine carries its rules. Cycle elements take turns per group in
element order, one position per group shared by every key; a note no cycle element of the group covers starts the group
over. Random elements: one 8-bit draw per group, each covering element alike; the draw of 255 picks none unless the part's
first element is among them, then that one. The fork's hold-outs: 120 notes of two random elements, the reference 61 / 59
against the fork's 62 / 58; 400 notes, 219 / 200 against 211 / 187; with a velocity-limited third element at velocity
120, 59 / 42 / 49 against 49 / 48 / 53. The sequences differ by design: the reference's generator is shared by the whole
instrument and runs on across loads; here each sound slot has its own, started again at a load and a reset. The switch
modes follow the part's switches 1 and 2 at note-on (on from half way, the fork's 64 of 127). Legato elements play only in
a mono part, which this engine does not build (reported).

Key-on delay: the fork's 28 knots (K52: hold-outs at 10, 36, 60, 100, 108 within 0.2, 0.4, 9.8, 1.2 and 5.9 ms). Measured
here (run pcm-round6-2026-11-14, `l_kod_*`): time length 40 on a sine, the note held to 2.1 s starts the element 1.40-1.45
s after the note (50 ms analysis bins; the knot is 1.426 s); the note released at 0.5 s, before the delay, starts nothing
(silent over 2.7 s). The engine starts a held-back layer on its own frame and drops it when the note ends first (core test
`key_on_delay`: the onset frame in 128- and 37-frame blocks, a note-off and a choke before the delay leave no voice). A
note length at the tempo (`keyon_delay_note`) is reported.

- Engine: `xa_control` 3-7 and 1 in a poly part, `element_group`; core test `element_selection` (three cycle elements
  in turn beside a normal one in another group, the switch modes, 400 notes of two random elements: one a note, each
  more than 160).

## (r) The part's offsets against the reference

Recordings `l_po*` (run pcm-round6-2026-11-14; batch A's `a_po_*` played quiet and were re-recorded): white noise through
type 0 at cutoff 400 with the part's cutoff offset at -48 to +63, and at 700 with -32, 0, +32; a saw (note 36) through type
0 at resonance 40 with the resonance offset at -16 to +16. Each matched against the engine's static settings by band
shape.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| cutoff offset | 8 index steps a unit, at both base cutoffs (400 + 8 o: 144, 272, 336, 464, 528, 656, 784, 904 read 148, 272, 336, 464, 528, 656, 784, 908; 700 - 256: 444) | `part_cutoff`, 8 a unit, within 0-1023 | within 4 index steps (-48: the noise near the bottom of the table, 40 against 16; 700 + 256: the table's top) | 13 notes |
| resonance offset | 2 steps a unit (7, 23, 38, 55, 73 against 8, 24, 40, 56, 72) | `part_resonance`, 2 a unit, within 0-127 | within 2 steps | 5 notes |

| filter envelope depth offset | 2 depth steps a unit (`n_pofeg*`: white noise through type 0 at 300 with the envelope held at its top; base depths 0, 16, 32 with offsets -32 to +32 read as the static depths 2 o away; the reference's own static depths `n_fegref*` read as themselves from -16 to +32) | `part_feg_depth`, 2 a unit, within -64..+63 | the same depth (the reading saturates at 49 near the cutoff's top) | 8 notes |

The offsets act on every element before velocity, scaling, boxes and the part LFO (assumed: the order not measured). The
amplitude envelope's offsets (attack, decay, sustain, release) are not built: the attack and sustain takes suggest 2 steps
a unit.

- Engine: `part_cutoff`, `part_resonance`, `part_feg_depth` (applied when the sound is compiled: no cost while playing); core test
  `part_offsets`.

## (s) Resonance velocity sensitivity against the reference

Recordings `a_rvs_*` (run pcm-round5-2026-11-14) and `l_rvs_*`, `l_rref*` (run pcm-round6-2026-11-14): a saw (note 36)
through type 0 at cutoff 400 at velocities 1, 20, 40, 64, 80, 100 and 127; base resonances 0, 32, 64, 96, 127 with
sensitivities -64, -48, -16, +16, +32, +48, +63 (the batch L takes at element level 80, below clipping). Each note matched
against the engine's static resonances by band shape, the engine's reading turned into the reference's by the reference's
own static resonances 0-127 every 8 (`l_rref*`: the engine reads 64 as 66, 96 as 100, 127 as 120).

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| resonance at velocity v | the element's less abs(s) x (127 - v) / 126 for s > 0, abs(s) x (v - 1) / 126 for s < 0 (full sensitivity: 64 steps across the velocity range, the base at velocity 127 or 1), within 0-127 | `laws::resonanceAtVelocity` (rounded; +63 as +64), at note-on | rms 0.58 steps, at most 1.7 | 84 notes (12 settings x 7) |

Pitch velocity sensitivity (`a_pvs*`, `l_pvs*`): a sine at key 60, velocities as above, sensitivities -64, -48, -32, -16,
-1, +1, +16, +32, +48, +63: every note moves by v x s x 1200 / 8192 cents (+63 as +64: an octave at full velocity and
sensitivity, nothing at velocity 0): rms 0.29 cents, at most 0.7, over 70 notes (each take's own offset, about 1-2 cents,
removed). Engine: `pitch_velsens` (`laws::pitchVelocityCents`, at note-on); core test `pitch_velocity`.

Random pitch depth (`l_rnd*`): 40 notes of a sine at each of depths 16, 32, 64 and 127. Every pitch lies on an 18.75-cent
grid (1200 / 64); the extremes are +-3, 7, 15 and 31 steps, (depth - 1) / 4; the spread is that of a uniform draw
(standard deviations 31, 80, 153, 337 cents against 37, 75, 162, 336 expected from 40 draws). The engine draws each note's
step from its own generator (the reference's sequence is not reproduced; started again at a reset). Engine:
`pitch_random`; core test `random_pitch`.

- Engine: `fil_res_velsens`; core test `resonance_velocity` (the law's values; a step through resonance 100 at the
  softest velocity rings as resonance 36).

## (t) Filter types 1, 2, 3, 6, 7 and 10 against the reference

Recordings `p_*`, `q_*`, `r_*`, `s_*`, `u_*` (run pcm-round7-2026-11-14) and the fork's runs `fl1`-`fl3`: white noise at
key 60, one element, against a thru take of the same recorder session (each session's first take: a thru take after a
filtered one replays the filtered performance, so later thru takes were not used), 1/6-octave bands from 31 Hz to 15 kHz,
bands within 50 dB of the thru level, an engine render of the same sound against the engine's thru. Resonance takes at
element level 40, a take at resonance 80 or more alone at the end of its recorder session (later takes in a session play at
wrong levels after one). "Fit": the takes the law was fitted on (the fork's runs; for type 3 also the resonance-64 takes
`u_*` and `s_t3_560_r64`); "held out": this round's other takes (cutoffs 32-1023 between the fitted ones, resonance 16-120,
widths 0-127).

| type | law | fit: rms / max dB (points) | held out: rms / max dB (points, takes) |
|---|---|---|---|
| 1 | a low-pass section at the resonance, then one at the same cutoff with damping 1 | 0.44 / 3.53 (625) | 0.43 / 3.23 (480, 14); resonance 88-120: 0.39 / 1.21 (119) |
| 2 | a low-pass section, then the one-pole low-pass at the cutoff | 0.42 / 3.57 (675) | 0.39 / 2.19 (658, 17) |
| 3 | the one-pole low-pass at the cutoff, then a low-pass section 340 cutoff indices higher (below the table's top); past it the section rises 9 cents an index while its damping stays within 0.9 of the section's stability bound | 1.01 / 17.68 (858); this round's 0.62 / 2.72 (336) | below the top 0.63 / 6.49 (454, 11); above, resonance 0: 0.43 / 1.89 (371, 7); resonant (24-127): 1.66 / 21.9 (742, 14), of them 24-32: 0.40 / 1.87 (159, 3) |
| 6 | two high-pass sections at the resonance | below resonance 88: 0.28 / 1.12 (626) | 0.30 / 1.31 (541, 14) |
| 7 | one high-pass section at the resonance | 0.33 / 3.85 (852) | 0.29 / 1.13 (774, 17) |
| 10 | a low-pass section 38.2 cents a width step above 7.5 over the cutoff, a high-pass section as far below, both damping 1 | 0.63 / 2.99 (594) | 0.62 / 2.65 (625, 14) |

- Type 3's section, fitted per take (frequency and damping free) on 13 resonant takes below the top: 340.0 cutoff indices
  above the cutoff (standard deviation 4.2 indices, 64 to 560), its damping the resonance's (within 8 %); the held-out
  takes at resonance 96 (288, 416) and 16-112 (384) sit 1.3, 5.3 and -1 indices from it. In cents the same takes scatter as
  much (3,966 +- 56). Past the top (cutoff above 572) the reference's section goes on rising (about 8.6 kHz at 592, 15 kHz at
  704) where a 44.1 kHz section with that damping would be unstable; at resonance 0 it leaves the one-pole's response.
  The engine holds the section where its damping stays within 0.9 of the stability bound (`laws::sectionTopCents`), which
  keeps it stable at every setting; the misfit left is resonance 56-127 at cutoffs 592-688 (the peak placed below the
  reference's, up to 22 dB off in the bands beside it) and the fork's takes at cutoff 512, resonance 64-127 (the reference
  332.6 indices above the cutoff there, the law 340: up to 17.7 dB beside a sharp peak).
- Key follow (+48 at keys 36 and 84), cutoff velocity sensitivity (+48 at velocities 40 and 127) and a static filter
  envelope offset (+24) on types 3 and 6: the engine's shared cutoff laws, each take against the key-60 thru at velocity 127
  (to 4 kHz at key 36, 10 kHz at key 84): rms 0.16-0.78 dB, at most 2.1, 10 takes.
- Filter gain 255 and 192 on types 0, 1, 3, 6, 7 and 10, each against the session's thru: the engine's medians within
  0.17 dB of the reference's except type 10 (+0.54 dB, its own passband offset; also +0.5 to +1.2 in two held-out takes at width 64).
- Two high-pass sections at resonance 88 and above (type 6; as type 0, the fork's K24): the reference saturates (peaks
  43-55 dB over the passband with harmonics, the stopband filled) where the engine stays linear (peaks to 62 dB at 120):
  rms 23-37 dB over those takes (register D19).
- Type 21 (run filter-types-2026-12-05b, README there; the same noise method, each take against its session's first,
  element-1 thru take): flat, no section, at a filter's level. At cutoffs 0-1023, resonance 0-127 and HPF cutoffs 0-512 the
  bands sit 5.6-5.7 dB below the thru (mean -5.70; the filter gain law at its default 230: -5.45); filter gain 255: +3.13
  (the law +3.25); EQ Boost12: +6.31 (the law -5.45 + 12.04 = +6.59); element 2 (element 1 off): -5.70 against the
  element-1 thru, where element 2 thru reads -5.60 (acceptance (i)), so the element's number does not reach it. The engine
  plays it through the thru plan at the filtered level (`filterGain`, the EQ boosts, no element-number step); a 2-band or
  parametric element EQ on it is not built (reported). Core test `filter_type_21`.
- Engine: `fil_type` 1, 2, 3, 6, 7, 10 (`filterOf`, `laws::filterOffsetCents`, `laws::sectionTopCents`); core test
  `filter_types` (each type's level at 12 tones against the sections' response computed in the test; every built type at
  cutoffs 0-1023 and resonance 0 and 127 stays finite and within the sections' peak gain).

## (t2) Filter types 8 and 16 against the reference

Recordings `t8_*`, `t16_*` (run filter-types-2026-12-05b, README there; the same noise method as (t), each take against
its session's first, element-1 thru take): white noise at key 60, one element, 1/6-octave bands from 31 Hz to 15 kHz,
the bands within 50 dB of the thru level. Each type has cutoffs 128-768 at resonance 0 and cutoff 512 at resonance
32, 64 and 96. "engine" is the engine's own render (white noise at 44.1 kHz, each take against a type 18 take at the
same element level), band by band against the reference's take, no constant removed; the same at 48 and 96 kHz to
0.02 dB:

| type | law | engine against the reference: rms / max dB (bands) |
|---|---|---|
| 8 | two band-pass (state-variable band) sections in series at the cutoff, the voice's damping (`filterDamping`), at the filter's level | 0.51 / 3.64 (262, resonance 0-32); 1.40 / 7.03 (89, resonance 64-96) |
| 16 | two band sections in parallel at the cutoff: one at twice the amplitude (+6 dB), the same damping and level | 0.40 / 2.39 (371, resonance 0-32); 0.64 / 3.23 (106, resonance 64-96) |

- The model agrees: type 8 is two
  band units in series at one cutoff, both with the resonance; type 16 is two band units in parallel, both with the
  resonance and at the filter's level, the second's cutoff moved by the Distance (types 14-20). The takes are at
  Distance 0, where the two are one section twice over; type 16 at another Distance is reported (`notCovered`).
  Shape alone (a constant removed) picks the count: one section leaves 4.5-11.0 dB rms on the type 8 takes, two leave
  0.13-1.80; on type 16 two leave 6.4-14.2, one 0.17-0.65.
- Both types are band-pass: a peak at the cutoff, about 6 dB an octave on each side for type 16 and 12 dB for type 8
  (two sections); resonance raises the peak (`filterDamping`, the same law as the other section types). The measured peak
  sits at the filter's level for type 16 (one section's -6 dB at resonance 0, then +6 dB) and 6 dB below it for type 8
  (two sections' -12 dB). The engine is 0.22-0.34 dB louder on every take (the gain law's -5.45 dB at 230 against the
  measured -5.70, as for type 21).
- The larger residual at resonance 96 is mostly the band method, not the filter: the peak (446 Hz) sits on the edge
  between two bands, and `an.py` starts each take's window at its own onset, which a slow resonant take crosses up to
  2000 frames after the thru, so take and thru are different stretches of the noise. At 1.3 Hz resolution over the same
  stretch the peaks agree: type 8 at resonance 96 53.6 dB at 448 Hz, 8 Hz wide (the engine 54.6 dB at 447 Hz, 9 Hz);
  type 16 30.2 dB at 448 Hz, 16 Hz wide (the engine 30.6 dB at 447 Hz, 12 Hz); resonance 64 within 0.3 dB. The engine's
  peak is up to 1 dB taller (register D31).
- Engine: `fil_type` 8 (`Filter::Band2`) and 16 (`Filter::Band2X2`) (`filterOf`, `Kernel::chain` K 9 and 10); core test
  `filter_types` (the band sections' level at the measured cutoffs against their response computed in the test; 24
  bands of the takes, a tone at each band's centre against the thru, within 0.75 dB, the largest miss 0.34; types 8
  and 16 at 96 kHz stay finite and bounded); core test `coverage` (type 16 at a Distance other than 0 reported).

## (u) Mono mode: the fork's law, not measured here

The engine's mono mode is the fork's law, carried over as it is written there; no take of the reference's mono mode was
recorded for this engine (the reference's own mono behaviour is the fork's `xa1`/`xa1b` notes, not a measurement of
this repository).

- The law: a note of a mono part cuts the sound's other notes' element voices with the fork's off time (6 ms,
  `Default::offTime`, K54); the newest held key starts again when the sounding note ends (a held key started again
  counts itself held, the fork's `oscairnRetrigger_`); a legato element plays on a note while another key is held, in a
  group with a plain element (one of the part's elements, not a key-off one), whose plain elements give way
  (`ElementSelection::select`, the fork's `mono_` cases); key-off elements still sound at a legato note's end; a
  cut note is still held (its slot stays on, silent, until its key is up), so the shell ends it only at its own
  note-off.
- What is not the fork's: key-off elements are cut too (the fork does not cut them), and the restart picks the newest
  held key by note-on order (the fork's `oscairnMonoNoteOff` order); neither is measured on the reference.
- Engine: `Compiled::mono`, `Core::noteOn_`/`restartMono_`/`selectElements`, the 6 ms `choke`; core test `mono_mode`;
  ABI test `mono_mode_plays_the_newest_note_and_restarts_the_held_key`.

## (u) Random pan depth against the reference

Recordings `depthNNN`, `p32_depthNNN`, `p96_depthNNN`, `p32_depth127_lfo010`/`lfo050` (run random-pan-2026-12-04, README
there): a mono sine at key 60, 64-192 strikes per depth at depths 0-127, at element pan 64, 32 and 96 (the balance law is flat
from 48 to 80, so a step shows only off-centre). Each strike's R/L level read back as a raw pan through `pan001..127` (the
documented balance law fits those 9-119). The law is measured (its distribution tables and its
generator), and checked strike by strike against the takes (`scripts/lcg.py`).

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| draw per element voice | a whole number of raw pan steps, added to the element pan, clamped to raw 1-127, then the balance law; none at depth 0, every depth from 1 up spreads | `laws::randomPanSteps` (`pan_random`) at the voice's start | - | all takes |
| distribution | the reference's: the depth picks one of 32 tables of 256 weights over -63..+63 (symmetric; widest +-1, 1, 11, 37, 63 at depths 1, 2, 16, 64, 127), a byte of its generator falls in them in the order 0, +1, -1, +2, -2, ... | the same tables | exact | every strike below |
| generator | 8 bits, x 179 + 17 mod 256 from 0: 128 states, odd and even bytes in turn; stepped twice for every element voice, the first step its pan byte; with the law, a path through the generator's states explains every strike of every take at the exact step (2880 strikes at depths 1-127 and element pans 32 and 96, plus 96 at `lfo010`; shuffled strikes leave 13-150 a take unexplained) | `laws::panDrawStep`, twice in `startLayer`, from 0 at a reset | exact | 16 takes |
| left lean (was "not explained") | at depths 96 and 127 about 63% of the strikes go left (118/70, 123/66, 116/60); the pan bytes are every other state, so they come from one parity at a time: over 64 voices at depth 127 the odd states give 51 left and 12 right, the even ones 29 and 34; the takes mix the two, which is the 63% | the generator's odd states from a reset (51/12 at depth 127 over 64 voices) | the engine leans further left than the takes: no LFO draws between voices (D30) | `p32_`/`p96_depth096`, `127` |
| other draws | something else steps the same generator once about every 1.2 s (47 extra steps in 192 strikes at every depth, part LFO speed 10 as at 32); at part LFO speed 50 about 4 a second (118 in 96 strikes): the LFOs draw from it too | none | the sequence (D30) | `p32_depth127_lfo010`, `lfo050` |

Not measured: stereo key banks (the same balance law, mono and stereo alike, (c)); which LFO makes the 1.2 s draws. The
first two builds' laws (+-(depth - 1) / 4 uniform, then a triangle within +-(depth + 1) / 2 fitted to these takes) are
replaced. Engine: `pan_random`; core test `random_pan`.

## (v) Alternate pan depth against the reference

Recordings in run alternate-pan-2026-12-04 (README there): a mono sine, effects off, the performance loaded fresh for each
take; each strike's level at its own key (Goertzel, 50-120 ms after the event) read back as a raw pan through the
calibration takes of random-pan-2026-12-04. `A_pPP_dDD`: 24 non-overlapping strikes of key 60 (0.15 s held, 0.3 s apart) at
element pan PP and depth DD; `B`: keys 60 and 67 in turn, each held 0.45 s (overlapping); `C`: two elements, one playing only
key 60, the other only 67, keys in turn; `D`: a key-off element (`XA Control` Key Off) alone, notes 60 then 67 nested (on 60,
on 67, off 67, off 60), 12 times; `E`: with random pan.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| first note, side | the parameter's sign: +32 at pan 64 reads 96, -32 reads 32; +1/-1 at pan 32 read 33/31, +8/-8 read 40-41/24 | `laws::alternatePanSteps`, side 0 the sign | exact | first strike of every `A` take |
| alternation | the other side every next note, every strike of all 8 `A` takes (24 each; a note-off between does not flip it) and of `B` (overlapping: 60 always 95-97, 67 always 31-33) | `altSide_`, flipped at every note-on | exact | 216 strikes |
| steps | whole raw steps, the depth's number, except +63 (raw 127): 64 steps (pan 32 reads 96, then 1-2: 32 - 64 clamped); -64 at pan 96 reads 32, then 126-127 (clamped) | the same; +63 moves 64 | exact | `A_p32_dp63`, `A_p96_dm64` |
| per part | one side for the sound: element 1 (key 60 only) always 96, element 2 (key 67 only) always 32 (a per-element counter would alternate each) | the sound's side, the same for all elements | exact | `C`, 24 strikes |
| key-off elements | their own side, the parameter's sign the first key-off sound, flipped at each: 67's (first off) always 95-97, 60's always 31-35, though 60's notes took the + side | `altOffSide_`, flipped at each note's key-off start | exact | `D`, 24 key-off sounds |
| with random pan | one sum, one clamp: with the random pan's law (acceptance (u), its generator), every strike explained by `clamp(pan + alt + draw)`: 64 of 64 at pan 32, +8, random 16; 64 of 64 at pan 16, +32, random 127 (clamping pan + alt first leaves 7 unexplained; the sides swapped, 62 and 50) | `e[AmpPan] + bankPan + panDraw + alt`, one clamp | exact | `E`, 128 strikes |

Not measured: a stereo sample (the mono balance law only); the side when a note starts no element (the engine flips it
at every note-on; the reference flips it at the end of its note-on, not measured for a note with no element); what
resets the sides besides loading the sound (the reference resets both in its part initialization). `D2` (key-off,
non-overlapping notes 0.3 s apart) is not readable: each key-off sound still plays when the next of the same key starts.
Engine: `pan_alternate`; core test `alternate_pan`; ABI test `alternate_pan_depth_alternates_the_notes`.

## (w) Portamento against the reference

Recordings (run portamento-2026-12-04, README there; recorded in real time): one AWM2 part, one `Sine`
element (key 60 at 261.6 Hz), effects off, Portamento Switch on in the part and the performance. Takes: rate 1, full-time,
re-struck notes 60, 72, 60, 84, 60 (or 60, 62, 60 at slow times) at times 0, 1, 2, 3, 4, 8, 16, 24, 32, 48, 64, 80, 96, 112,
120, 127; time 64 in time modes 1-3 and times 16 and 100 in time 1 over +-2, +-12, +-24 semitones; fingered and full-time,
poly and mono, legato and re-struck; a mono top key released over a held one; a note while the last still glides (time 100);
the performance's switch off; the performance's time offset -32. The pitch of each note from the sine's zero crossings, period
by period (`scripts/an.py`, `table.py`).

The model: the time picks a rate index from a 128-entry table; in time modes 1 and 3 the index is the one whose value in a
128-entry rate table is nearest that table's value at the time's index x the distance in cents / 1200; a time below 1 sets
no start offset; two of the cases clamp the distance to 1200 cents. Both tables are in `crates/sample-voice/src/measured.rs`.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| path | a straight line in cents (not in frequency), in equal steps 9.977 ms apart (440 samples at 44.1 kHz) on a clock not tied to the note: the first step 0-10 ms after the onset | the glide's cents less a step at each tick of one engine clock (`laws::kGlideTick`) | - | every gliding note |
| rate 1, cents a second, times 1, 2-4, 8, 16, 24, 32, 48, 64, 80, 96, 100, 112, 120, 127 | 42988, 37936, 33817, 24861, 17600, 13108, 7201, 3664, 1781, 753, 593, 242.3, 108.5, 12.13 (the same for every interval and both directions; times 2, 3 and 4 alike, as their rate index is) | the index's table value / 1.2775: 43004, 37977, 33824, 24860, 17598, 13102, 7201, 3663, 1780, 753, 594, 242.7, 108.0, 11.74 | within 0.4% but time 127 (3.2% slow) | 14 times |
| time 0 | no glide | none | - | 11 notes |
| time 1 / time 2 | about the octave's time for any interval (time 64: 0.31-0.34 s for 2, 12 and 24 semitones); the step is the nearest index's (time 64 over 2400 cents: 71.86 cents a step, index 96's 71.85; time 16 over 2400: 490.7, index 120's table / 1.2775 = 490.8; time 100 over 200 and 2400: index 7 and 48 within 1%) | the nearest index, its rate | as rate 1 | 3 takes |
| rate 2 / time 2 | start at most an octave away (24 semitones up or down glide from 12 away) | the distance clamped to +-1200 cents | - | 4 notes each |
| fingered / full-time | fingered glides only while another key is down (poly and mono); full-time every note, also after the last note ended | as measured | - | 4 takes |
| the source | the last note's key, not where its glide had got to (time 100: 84 struck 0.4 s into a glide from 60 to 72, at 200 cents above 60, starts at 72, 1200 cents below, not 2200) | `glideFrom_`, the last note's key | - | 1 take |
| mono, a top key released over a held one | the held key comes back gliding, in both modes | the restarted held key glides (it counts as held) | - | 2 takes |
| the performance's switch and time offset | switch off: no glide; offset -32 at part time 64 plays time 32 (130.8 cents a step) | not in the engine: the converter's (it writes `portamento` = the part's time when both switches are on; the offset is not added yet) | - | 2 takes |

The engine's render (`pcbench render` with a 441 Hz sine, the takes' own events; `scripts/compare.py`) against the reference's,
each note's path aligned on its onset: rate 1 time 64, octave: glide 318 against 311 ms (up), 321 against 327 ms (down), path
rms 31 and 21 cents, 4-5 cents with the best shift within 10 ms (the two clocks' phases); time 112 and time 100 in time 1: path
rms 0.8-4.6 cents; time 127: 16.77 against 16.23 s over 200 cents (rms 5 cents); time 64 in rate 2 and time 2: path rms 2-36,
shifted 1.5-7 cents; times 1 and 16: glides of 2-10 steps, path rms 21-214 cents on the onset (a step's phase), 3-66 shifted.
Not compared through `pcbench`: mono (its note-off finds no key whose voice mono cut); the core test covers fingered legato.

Not measured: velocity or other controllers on the time, the Legato Slope, other sample rates (the tick is taken as 9.977 ms at
every rate), key-off elements under portamento (they sound at their pitch), a note held back by a key-on delay (it glides from
its start). The first build's law (only times 1-3 glide, a straight line in the step, "modes" 0-3)
was wrong in each part and is replaced. Engine: `laws::portamentoIndex`, `portamentoCentsPerSecond`; core test `portamento`.

## (x) Key assign Single: the re-struck key's fade against the reference

Recordings in run single-retrigger-2026-12-04 (README there; recorded in real time): `jobs2.txt` (`scripts/mk2.py`),
key 96 struck again 0.5 s apart at velocities 127 and 50 on a sine whose pitch follows velocity, so the old and new voice sit
near 4166 and 2745 Hz; `scripts/an2.py` fits both sinusoids over 2 ms windows and prints each voice's level.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| Single, the old note | a straight line in dB from the new note's onset, from the level it stands at: 2.3-2.6 dB a ms between -10 and -45 dB (about 25 ms per 60 dB); below the fit's -60 to -70 dB floor about 30 ms after the strike | `Core::chokeRelease`: the release segment entered again at `laws::kSingleRetriggerSecondsPer60dB` (25 ms per 60 dB) down to the release's end, then the slot is free and NOTE_END goes out | 2 dB at 10 and 20 ms | `v_single_held` |
| held, released, pedaled | the same line held (`v_single_held`), released and in its release (`v_single_off`, starting 1.4 dB down) and held by the pedal (`v_single_ped`) | the same line from the level the note stands at; a note-off or the pedal coming up during it changes nothing | as above | 3 takes |
| the element's release time | no effect: release 0 and 127 (`v_single_held_r0`, `_r127`) identical to release 96 | the line replaces the element's release | - | 2 takes |
| Multi | the old note goes on, no fade (`v_multi_held`, `v_multi_ped`) | unchanged: the notes stack | - | 2 takes |

Not measured: other sample rates (the line is in seconds, so the same at every rate), a stereo sample, several elements, how
the reference's damp rate maps to 25 ms per 60 dB (not measured). Gives-up and sheds keep the 3 ms straight fade (`Core::choke`).
Engine: `Core::chokeRelease`, `Plugin::start`; core test `single_retrigger`; ABI test
`key_assign_single_ends_the_earlier_note_on_its_key`.

## (y) Overlapping key banks against the reference

Recordings: run rd73-level-2026-11-25 (the owner's "Rd 73 Chill"; `B_nobox_v127`, the KEYBOARD part alone, dry, Part
Volume 127, no box) and run issue-19-2026-12-05 (README there: the same part at Performance Volume 118, as stored, and
127, `M_pv118`, `M_pv127`; `M_pv118` repeats `B_nobox_v127` within 0.02 dB). Keys 48, 60 and 72 at velocities 20-127, each
note's RMS 5-205 ms after its onset (`scripts/levels.py`, `englv.py` there); the engine's render of the converted
KEYBOARD sound (`pcbench render` at 44.1 kHz, `eng/` there) before and after.

Element 3 of the part (velocities 1-75, level 117) uses a waveform (`04a6f78a...`, read with `samplepack waveform show`)
whose banks 46-48 (level -9.00 dB) and 48-50 (level -7.88 dB) both reach key 48 at every velocity. The engine started
both; the reference plays one, and its level is the later bank's.

| what | measured | engine | tolerance | points |
|---|---|---|---|---|
| key 48, velocities 20/40/60 (element 3) | engine minus reference before: +3.02/+3.04/+3.00 dB against +1.18 to +1.31 at keys 60 and 72; after: +1.37/+1.38/+1.34 | one region: a key two banks of different key ranges both reach at one velocity belongs to the later bank in canonical order (with the coarse tune applied, past velocity layers between them) | 0.2 dB of keys 60 and 72 | 3 notes |
| velocities 80-127 (element 3 does not play) | +1.08 to +1.12 at key 48, unchanged | unchanged | - | 4 notes |
| Performance Volume 118 | 1.11-1.13 dB below Performance Volume 127 on every note; the engine (no master) minus the reference at 127: median +0.06 dB (-0.05 to +0.25), at 118: +1.18 (the "1.15 dB louder") | not the Sampler's: the converter writes the master as -1.49 dB at 118, so with it applied the engine plays 0.31 dB below the reference (median, -0.11 to -0.42) | - | 21 notes |

Not measured: the reference's key-bank selection (not measured beyond this key); the rule rests on this one key, where the earlier bank's
level would put key 48 1.12 dB below its neighbors. A bank nested inside an earlier bank's range cuts that bank's top.
Engine: `expand` in `crates/sample-voice/src/sound.rs`; core test `overlapping_key_banks`.

## (z) The motion sequence lanes, envelope followers and foot switch as box sources, on the reference

Run box-sources-2026-12-22: a sine at key 69, effects off, one box on the fine tune at ratio +63 (98 cents a full box), read
in cents; the sine itself reads +1.5 to +2 with no box. The other sources' maps: (l) and (m).

| source | take | reference | engine |
|---|---|---|---|
| lane 1 (18), the lane switched off | unipolar box | +2: nothing added | 0: the same |
| lane 1, the lane switched off | bipolar box | -47 to -48: the source rests at 0, so the box holds half its swing below | -49: the same |
| lane 1 running, 16 rising steps (0-112, then 127) | unipolar box | every step a ramp from 0 towards the step's value; the highest, over four periods of the sine (9 ms) near the end of the step at 127, +96.5 | the lane's value x reads as c = round(1023 x), the top 1024, as a knob: +98 at 1 |
| envelope follower 1 (22), the part's own output | unipolar box, element levels 100 and 50 | +65 and +51 while the note sounds | host-driven (`follower1`..`follower16`, `ad_follower`, `master_follower`, ids 75-90, 92-93) on the knobs' scale |
| foot switch (5), by CC 88 | unipolar box, 11 values during a note, 64 and 127 before it | +1.5 throughout: it did not move the box in these takes | host-driven (`foot_switch`, id 91), off 0 / on 1024 as switches 1-2 |

- The engine reads the lanes (18-21) and does not make them: a lane's steps, their curves, smoothing, length, speed, trigger and
  loop are not in the sound format, so a running lane needs a host that computes it and sends its value as the parameters
  `motion1`..`motion4` (`docs/parameters.md`). Until one does, a box on a running lane plays as if the lane were off.
- An envelope follower follows a part's output level; which part, and its output after the effects, are the host's to know.
- Stock use (the 3631 Performances; sampled parts switched on, boxes on destinations that are not the host's): 261 parts have
  a box on one of these sources. In 84 of them every such box reads a lane that is switched off, which the engine now plays as
  the reference does; 177 have one on a running lane or an envelope follower. None uses the foot switch.
- Not measured: lanes 2-4 on their own, the lane's map between its ends (its steps never hold still in these takes).
- Engine: core test `motion_lane_sources`, ABI test `motion_lanes_drive_their_boxes_and_are_not_saved`.

## (aa) The amplitude envelope's decay slopes against the reference

Run ep-decay-2026-12-26: a looped saw at key 48, filter thru, effects off, held 3-5 s, 76 takes over decay times 72-127 (40 and 64
for where they end) and levels 0-127; the slope of a line through the level in dB. Then an electric piano part at keys 36-84.

- A decay's slope is its distance over the full-scale segment's time, as before, but it comes in steps: eight an octave, 8 to
  15 times 1.0128 dB a second and their doublings and halvings. The decay table's own times (from index 31) are such steps.
- It is never slower than 0.57 dB a second, falling or rising, whatever the time. Decay 1 at time 120 from level 127 to 124
  (0.4 dB) is over in 0.7 s; the engine took over 100 s, so such a sound never reached its decay 2.
- Decay 2 to level 0 plays one step faster than the same decay 1 does.

| decay | reference, dB a second | engine before | engine now |
|---|---|---|---|
| 1, time 88, 127 to 0 | -14.18 | -14.18 | -14.18 |
| 1, time 104, 127 to 64 | -0.569 | -0.473 | -0.570 |
| 1, time 120, 127 to 112 | -0.569 | -0.022 | -0.570 |
| 2, time 112, 64 to 127 | +0.571 | +0.236 | +0.570 |
| 2, time 88, 127 to 0 | -15.19 | -14.18 | -15.19 |
| 2, time 86, 127 to 0 | -18.23 | -16.20 | -18.23 |
| 2, time 115, 124 to 0 | -1.518 | not reached | -1.519 |

The electric piano (decays 120 to 124 and 115 to 0, time key follow +6), engine minus reference over 0.25 s windows, its change
from 0.5 s to 4.5 s after the onset: before +6.1, +6.4, +7.7, +8.4 and +9.6 dB at keys 36, 48, 60, 72 and 84; now
+0.2, 0.0, +0.2, +0.5 and +0.6 dB, as with its envelope flat (the part's box on a running sequence lane left out: D32).

- Engine: `decay_slope` in `crates/sample-voice/src/laws.rs`; core test `decay_slopes`.
- Not measured: decay times below 72 (their slopes are assumed to come in the same steps), and the level a decay to 0 ends at.

## Known differences (this engine's register)

| # | what | size | status |
|---|---|---|---|
| D1 | Output staging | - | resolved: the reference's, measured (c) |
| D2 | Key-bank pan | - | resolved: summed with the element pan, the balance law (c); key-bank pans between the extremes not measured (no source wave tried has them) |
| D3 | The filter envelope's release starts 15-150 ms later on the reference (growing with the index) | path within 31 cents rms (d) | open; the cutoff table below 264 and the release times within an octave are now measured |
| D4 | Velocity: the pads convert with sensitivity 0; the reference plays velocity 30 0.4 dB softer relative to 100 | 0.4 dB | open (converter or law) |
| D5 | A segment's end waits for the next control step | at most 15 frames | by design |
| D6 | Upward transposition | the cutoff follows the step (f) | resolved (0.9.0): the 8-tap bank fits the reference within 0.75 dB at every measured point, 1-24 semitones, and aliases as it does |
| D7 | Passband at and below the root | - | resolved: flat at the root (f); below it the 8-tap 1.0 kernel, the reference's response within 0.06-0.35 dB rms and its images within 1.9 dB (f, 0.9.0) |
| D8 | Voice end | - | resolved: -96.45 dB, measured (e) |
| D10 | Part Velocity Sensitivity Depth / Offset | - | resolved: measured and built (`vel_depth`, `vel_offset`; (h)); the converter must write them |
| D11 | Probe sound C, the bass (two layers an octave apart) | - | resolved: the converter's (an element's sample is picked by key plus coarse tune, (g)); the first 0.5 s 0.6-1.6 dB low above 2 kHz, open |
| D12 | The release after the sustain pedal goes up | - | resolved: key-off elements start at the pedal's release (g) |
| D13 | A half damper element under the pedal releases only from its sustain | - | resolved: six cases measured (g), including the pedal pressed after the key-up and moved during the release |
| D14 | Key-off elements release 2.0 s after their start whatever their settings | the fork's K42, measured once | as the fork |
| D15 | Cutoff velocity sensitivity where the moved cutoff index falls below 0 | notes 40-140 dB below the loudest differ by up to tens of dB; every note within 40 dB within 2.1 dB (j) | resolved above index 0 (the fork's law verified, j); below it not modeled |
| D16 | Elements 2-8 with the filter thru | - | resolved: 5.625 dB below element 1 by `element_number` (i); the converter must write the number |
| D17 | Filter gain 230 with type 0 wide open | the engine 0.21 dB above the reference (i) | open (the fork's law) |
| D18 | An amplitude envelope release box whose source moves during the release | the reference changes the release's rate; the engine keeps the rate taken at the note-off | open |
| D19 | The part LFO's level law at element ratios above 0, in particular on the negative half of a wave | not measured; the engine's may differ | open |
| D9 | Host rates above 44.1 kHz | the filter sections' response within 0.3 dB of the 44.1 kHz one's at every measured point (48, 88.2, 96, 176.4, 192 kHz); rates below 44.1 kHz play the plain sections, their response scaled by the rate | resolved from 44.1 kHz up; below it not covered |
| D19 | Two high-pass sections (type 6) at resonance 88 and above: the reference saturates | its peaks 43-55 dB with harmonics; the engine linear, to 62 dB (t) | open (as type 0, the fork's K24) |
| D20 | Type 3's section where it passes the top of the table with resonance 56 and above, and at cutoff 512 | up to 22 dB beside the peak at cutoffs 592-688, 17.7 dB at 512 (t) | open: the reference's section above 7290 Hz is not a stable 44.1 kHz section |
| D21 | Type 10's passband | the engine 0.5-1.2 dB louder at width 64 in three takes (t) | open (the fork's law) |
| D22 | A released voice ends once its output gain is below -96 dBFS (`docs/design.md`, the quiet end) | the reference plays on to -96.45 dB below the held level; output below -96 dBFS cut | by design (approved departure) |
| D23 | Pitch more than 24 semitones above the root | one reference take (11 semitones by key, 24 by the bend) played 24 above the root (f); the engine plays the full pitch | open (one take; the engine sets no pitch ceiling) |
| D24 | The instrument sleeps (CLAP_PROCESS_SLEEP) when nothing sounds or waits. The one state that runs with time while no voice sounds is the engine clock, which the part LFO's free-running phase (`plfo_keyon_reset=0`) and its random waves' seed (any reset setting) read | the clock catches up from the host's `steady_time` when it wakes, so the phase is as if every idle block had been rendered; a host that gives no `steady_time` (-1) leaves the clock where it stopped, and the phase restarts from there | by design |
| D25 | Mono mode is the fork's law (K54, xa1), not measured on the reference: key-off elements are cut too, and the restart's held-key order is the engine's | the fork's 6 ms off time; the rest as written | open (no take); the law is the fork's |
| D26 | The element's velocity cross fade (`vel_xfade`) | the fade's shape unmeasured: the engine widens the element's limits (not the key banks' splits inside its waveform) by the fade for the selection and fades a straight line in amplitude across the widened band (K55; the fork measured nothing, and no take of the reference was recorded here) | open (the law is built and reported as covered; the shape is the engine's) |
| D28 | The part LFO's tempo sync (`plfo_tempo_sync`, `plfo_tempo_speed`) | one cycle a note length of the reference's list (its parameter table: 16th, 8th/3, 16th., 8th, 4th/3, 8th., 4th, 2nd/3, 4th., 2nd, Whole/3, 2nd., 4thX4-8, 4thX16, 4thX32, 4thX64 at 5-24), at the host's tempo (120 bpm without one), the phase on a beat clock from the note or the sound's start; no take of the reference | open (the list is the reference's; the timing and the phase at a tempo change are the engine's) |
| D29 | Alternate pan depth (`pan_alternate`) | measured and matched ((v)); the side when a note starts no element and what resets the sides besides loading the sound are the engine's (flipped at every note-on; reset at install and reset) | open (those two cases) |
| D30 | Random pan depth's draw sequence (`pan_random`) | the reference's LFOs step the same 8-bit generator as the voices (one step about every 1.2 s in the probe, more at a fast part LFO), so its pan bytes move between the generator's odd and even states; the engine's LFOs do not, so from a reset its voices take the odd states only: at depth 127, 51 of 64 left against the reference's 63% in the takes ((u)) | open (which LFOs draw, and when, is not measured) |
| D31 | Band types 8 and 16 at resonance 64 and above | the engine's peak up to 1 dB taller than the reference's at resonance 96, 1.4 Hz lower; the 1/6-octave residual beside the peak (type 8 7.0 dB) is mostly the band method (t2) | open (a finer take would settle the last dB) |
| D32 | A controller box on a running motion sequence lane (sources 18-21) | the reference steps the lane; the engine plays the value the host sends, and the lane's rest (0) when none does ((z)). `notCovered` does not report it: the sound does not say whether its lanes run | open (the host's) |
| D33 | Where decay 1 ends | the reference ends a moving decay 1 (time above 0) one 0.375 dB step below its level's, and holds that when decay 2 has the same level; the engine ends on the level ((aa)'s run, levels 8-127, up and down) | open |

Analysis scripts and renders: the measuring machine's scratch area (`acc.py`, `acc2.py`,
`refcmp.py`); not in this repository.
