# Oscairn Sampler: plan

## 1. Status

Version 0.9.5 (the version measured below). Implementation language today: C++ (the DSP core in `core/` and the
plugin shell). Everything in Oscairn's plugin set is to end up in Rust: the engines port after their coverage work, and new effect types are written in Rust from the start.

### Fixed sizes (issue #25)

The core's sizes were chosen, not derived. They were checked against the converted stock library
(`data/converted/stock-factory/arp-default/va-0.11.1-sampler-0.9.5-effects-0.3.5-fm2-0.3.1-2026-11-17/library`,
4,559 sampler contexts; `tools/stock-voices.py`) and dense playing (the 20 most demanding sounds, a 32-note
sustained pedal run plus repeated 10-note chords; `pcbench dense`).

| Size | Was | Now | The numbers | Memory an instance |
|---|---|---|---|---|
| Note slots (`kMaxVoices`) | 64 | 64 (kept) | the dense 42 notes (32 pedal + 10 chord) fit; 64 is the shell's and the device's cap | - |
| Element voices a plan (`kPoolVoices`) | 128 | 128 (kept) | the stock set's one-plan need for 42 held notes: median 42, p95 168, max 672; in dense playing 14 of the 20 sounds fill a pool at 128 (up to 2,414 refused notes and layers), 13 still do at 256 (up to 1,941) and some at 672 (up to 873): no size ends the refusals, so the size stays and what a full pool does is the open question (it steals the quietest/oldest Done, Fade, releasing, or active layer with a 16-frame fade-out tail and increments `Core::skippedNotes`: issue #58) | pools 2,210,560 bytes; `sizeof(Core)` 4,356,928 (256: 4,418,304 and 6,564,672) |
| Streams (`kStreams`) | 128 | 128 (kept) | dense peak 128 (the pool is taken), the I/O thread recycles rings | 2,107,392 bytes |

The refused notes and layers are counted (`Core::skippedNotes`, read by `pcbench dense`): a note with no slot, a
layer whose plan's pool is full, a region past a note's 16-layer limit. The sizes are printed by `pcbench sizes`.
`pcbench dense` gives a note no slot when all 64 still sound (the shell would take one) and runs no I/O thread, so its
counts are upper bounds.
The cost gates (`tools/cost/`) count instructions a block, which the pool's size does not change (the same loops
and field strides); they are run in the aarch64 container, not on the development machine.

## 2. Supported

What the engine plays of the reference's sample engine today, in short. The parameter-by-parameter record is
[coverage.md](coverage.md); the plugin parameters are in [parameters.md](parameters.md), the sound format in
[sound-format.md](sound-format.md), the comparison with the reference in [acceptance.md](acceptance.md), cost in
[cost.md](cost.md) and design in [design.md](design.md).

| Area | Played today | Not yet (reported, not approximated) |
|---|---|---|
| Samples and regions | 16-bit PCM, mono and stereo, any source rate; forward loops; regions stream from sample packs; 8-tap interpolation; waveforms expanded into regions (sound format v1); key and velocity limits, with the element's velocity cross fade; coarse and fine tune; region level and pan; up to 32 elements | regions or samples past 1024; elements past 32; host rates of 88.2 kHz and above 132.3 kHz |
| Element selection | trigger modes normal, key-off, cycle, random and the switch modes; element groups; key-on delay time | legato trigger mode (`xa_control=1`); key-on delay note length (tempo-synced) |
| Filter | all types 0 to 21 (including single/dual band-pass, notch, dual low/high-pass, low+band-pass, 9/18 thru, and 21 flat with element EQ); cutoff, resonance, gain, key follow, velocity sensitivities, high-pass cutoff in types 4 and 5, dual filter `fil_distance` (`75 * distance` cents), cutoff scaling break points | - |
| Envelopes | amplitude, filter and pitch envelopes with their velocity and key time laws; half damper | - |
| Level, pan, EQ | element level and pan, level velocity and key scaling, the element EQ, the element's random and alternate pan depths | Scaling Pan Depth; Fine Tune Key Follow Scaling Sensitivity |
| LFOs | element LFO (reference mode, plus pitch/amp/filter modulation depth and speed boxes); part LFO waves, speed, tempo sync and tempo speed, random speed, phase, key-on reset, user wave, delay, fade in, hold, fade out; all six synth-internal destinations (level 64, pitch 65, cutoff 66, resonance 67, pan 68, element LFO speed 69) and depth ratios | host-owned insertion effect LFO destinations (0-23, 32-55); part LFO phase offset with reset off |
| Modulation | controller boxes 1-16 on the destinations and sources listed in [coverage.md](coverage.md); knobs 1-8, ribbon and switches 1-2 as plugin parameters; box destinations as modulatable parameters | other box destinations, sources and curves; Key Controller Sets 1-4; Controller Sets 17-32 |
| Voices | polyphonic play, polyphony limit, velocity depth and offset, pitch bend range, voice shedding, sample-accurate note starts and ends; mono mode (the fork's law: K54, xa1); portamento (measured, acceptance w) | micro tuning |
| Outputs | nine stereo output ports; each element on its connection's port (insertion A or B) when the part splits its outputs | - |
| Drum kits | region-backed and waveform-backed drum kits (up to 73 keys and 73 waveforms, C3/60 waveform pitch, `receive_note_off`, `alternate_group`, per-key `key_assign`) | `key_output` individual-bus routing; the converter writes no drum-kit form yet, so every drum-kit part is muted |

## 3. Coverage

Measured with Sampler 0.9.5 on 2026-11-17. Two sets of Performances of the reference were converted: its factory (stock) set of 3631 Performances and a personal library of 87 Performances. "Fully covered": the engine's own coverage report lists nothing for that part that the engine does not play; it says nothing about effects, controls, scenes or sequences. "Best effort": the part plays, with at least one item reported. Neither set has a Performance with no sound-affecting drop yet (0 of 3631, 0 of 87): every Performance still needs work somewhere, in this plugin or elsewhere.

| Parts on this engine | Total | Fully covered | Best effort | Muted | Not measured | Switched off |
|---|---|---|---|---|---|---|
| Stock set: sampled parts | 5371 | 1892 | 3276 | 2 | 0 | 201 |
| Stock set: drum-kit parts | 701 | 0 | 0 | 701 | 0 | 0 |
| Personal library: sampled parts | 168 | 112 | 39 | 0 | 0 | 17 |

The measurement is complete: every sampled part of the stock set was packed and checked on all of its regions
(0 not measured).

Drum kits have a sound-format form and full engine playback for both region-backed and waveform-backed kits; the
converter writes no drum-kit form yet, so all 701 drum-kit parts of the stock set (655 Performances) are still muted.

In the personal library, the sampled parts' mod-wheel controller boxes: 113 carried (56 in the engine's sound, 57 as
host controls), 57 dropped (destinations the engine does not move yet, or host targets that do not exist yet).

### Count at the current version (2026-12-14, issue #14)

The factory set of 3631 Performances was converted again with the engine's own coverage report (`pcbench coverage`, built
from main at 41da539, Version 0.10.0) read through the converter. The converter still writes
sound format 4 and the 0.9.17 pin, and it still leaves out the element values the format has no place for (random,
alternate and scaling pan depth, velocity cross fade, detune, fine tune key follow scaling), so a feature the engine plays
but the converter does not yet carry still counts as a reason below. "Fully covered" is as defined above.

| Stock set: sampled parts | Total | Fully covered | Share |
|---|---|---|---|
| 0.9.10 (last count) | 5371 | 1933 | 36.0 % |
| main at 41da539 (this count) | 5371 | 2606 | 48.5 % |

Of the 5371 parts, 5228 were converted. The other 143 parts (72 Performances) were refused: the engine does not take an
element EQ with filter type 21, and they are counted as not covered. Of the 5228, 201 are switched off and 2 muted. The drum-kit
parts (673 of the converted ones) are muted and are not in the table.

The 20 commonest remaining reasons (parts that carry the reason; "Alone" is the parts for which
it is the only reason). 88 reasons remain in all. The sub-issue is in the last column.

| # | Reason | Parts | Alone | Issue |
|---|---|---|---|---|
| 1 | drum kit: no drum-kit form in the converter | 673 | 673 | #15 |
| 2 | Random Pan Depth | 468 | 47 | #5, #44 |
| 3 | Alternate Pan Depth (played by the engine since #7; the converter does not carry it) | 360 | 12 | #7 (closed), converter |
| 4 | Velocity Cross Fade | 301 | 132 | #9 |
| 5 | part LFO slot 1 destination (`plfo_dst1`) | 258 | 46 | #11 |
| 6 | controller box destination 63 | 200 | 37 | none |
| 7 | controller box destination 52 | 184 | 102 | none |
| 8 | Scaling Pan Depth | 178 | 63 | none |
| 9 | controller box destination 54 | 170 | 53 | none |
| 10 | controller box source 18 | 156 | 48 | none |
| 11 | controller box destination 58 | 140 | 42 | none |
| 12 | controller box destination 56 | 139 | 18 | none |
| 13 | part LFO slot 2 depth ratio (`plfo_ratio2`) | 136 | 18 | none |
| 14 | part LFO slot 1 depth ratio (`plfo_ratio1`) | 135 | 12 | none |
| 15 | Detune | 134 | 39 | none |
| 16 | controller box destination 53 | 132 | 64 | none |
| 17 | part LFO random speed (`plfo_random_speed`) | 123 | 37 | none |
| 18 | part LFO slot 2 destination (`plfo_dst2`) | 123 | 7 | none (as #11, slot 2) |
| 19 | controller box destination 66 | 108 | 29 | none |
| 20 | controller box destination 61 | 89 | 26 | none |

The filter types still reported are 12 (49 parts), 19 (46), 11 (43), 14 (33), 15 (23), 17 (9) and 13 (4), and the filter
distance of type 16 (80): #13. Other open reasons with parts: element EQ with filter type 21 (the 143 refused parts, no
issue), key-on delay note length (39, no issue), part cutoff offset (1, #16).

Reasons of the 0.9.5 count that no part carries any more: mono mode (#4), part LFO tempo sync (#6), controller box
destinations 75, 78, 81 and 82 (#8) and 76, 77, 83 and 84 (#61), controller box source 2 (#12), portamento (#10), and the
filter types 8, 16 and 21 as types. Alternate pan depth (#7) is played by the engine but still counted until the converter
carries it.

### Gaps

107 gaps of the stock set belong to this engine. "Changes the sound" is a classification of the gap, not a listening test: a stored value away from its default that is not carried counts as sound-affecting whether or not it is heard in a given Performance. Counts are Performances and parts of the stock set that carry the gap; parts switched off or muted are not counted against their other gaps.

| Gap | Performances (stock) | Parts (stock) | Changes the sound | Status |
|---|---|---|---|---|
| Element Connection Switch: elements routed to thru or to the other insertion all go through the insertions (approximated; needs the engine's outputs per insertion, with the host) | 923 | 1138 | yes | open |
| drum-kit part muted: the sound format has no drum-kit form | 655 | 701 | yes | open |
| mono mode (`mono`) | 408 | 479 | yes | done: the fork's law (K54, xa1) in the core; core test `mono_mode`, ABI test `mono_mode_plays_the_newest_note_and_restarts_the_held_key` |
| Random Pan Depth | 363 | 471 | yes | done: `pan_random`, each element voice a whole number of raw pan steps from the measured distribution tables, drawn from its 8-bit generator (two steps a voice), added to the element's pan and the key bank's before the balance law (measured, acceptance (u)); core test `random_pan`, ABI test `random_pan_depth_spreads_the_notes` |
| part LFO tempo sync (`plfo_tempo_sync`) | 313 | 378 | yes | done: one cycle a note length of the reference's list at the host's tempo (D28); core test `part_lfo_tempo_sync`, ABI test `part_lfo_tempo_sync_follows_the_host_tempo` |
| Alternate Pan Depth | 294 | 363 | yes | done: `pan_alternate`, the sound's side flips at every note-on (a note-off does not flip it; the same side for all its elements), the parameter's sign the first note after the sound is installed or reset, the depth in raw pan steps (+63: 64) added to the element's pan, the key bank's and the random pan before one clamp and the balance law; key-off elements take the sound's own key-off side, flipped at each note's key-off start (measured, acceptance (v)); core test `alternate_pan`, ABI test `alternate_pan_depth_alternates_the_notes` |
| controller box destination 81 (`boxN_dst=81`) | 264 | 313 | yes | done: the filter envelope's attack time, raw index steps (span 128), read at note-on; measured (acceptance l); core test `controller_boxes`, ABI test `feg_destinations_are_modulatable_offsets`; CLAP parameters 59-60 (`docs/parameters.md`) |
| portamento (`portamento`) | 243 | 276 | yes | done: `portamento`, `portamento_mode`, `portamento_time_mode`, measured (acceptance w); core test `portamento`. The converter still writes only `portamento` (the time when both switches are on): the mode, the time mode and the performance's time offset are not carried yet |
| Velocity Cross Fade | 238 | 303 | yes | done: `vel_xfade`, the element's limits (not the key banks' splits) widened by the fade for the selection and a straight line in amplitude across the widened band (K55; the shape not measured on the reference); core test `velocity_cross_fade`, ABI test `velocity_cross_fade_switches_elements_gradually` |
| Overlapping key banks | - | - | yes | done: a key two banks both reach at the same velocity belongs to the later bank (measured, acceptance (y)); core test `overlapping_key_banks` |
| controller box destination 82 (`boxN_dst=82`) | 227 | 280 | yes | done: the filter envelope's decay 1 time, raw index steps (span 128), read at note-on; measured (acceptance l); core test `controller_boxes`, ABI test `feg_destinations_are_modulatable_offsets`; CLAP parameters 59-60 (`docs/parameters.md`) |
| part LFO slot 1 destination (`plfo_dst1`) | 218 | 258 | yes | open |
| controller box source 2 (`boxN_src=2`) | 194 | 246 | yes | done: channel pressure enters a box through the wheel's map and moves it while the note holds (measured, acceptance (l)); core test `box_source_2_pressure`, ABI test `channel_pressure_moves_a_box` |
| controller box destination 52 (`boxN_dst=52`) | 173 | 185 | yes | open |
| controller box destination 63 (`boxN_dst=63`) | 170 | 200 | yes | open |
| Scaling Pan Depth | 166 | 182 | yes | open |
| filter type 8 (`fil_type=8`) | 140 | 146 | yes | open |
| controller box destination 76 (`boxN_dst=76`) | 134 | 214 | yes | done: the amplitude envelope's decay 1 time, raw index steps (span 128), read at note-on; not measured on the reference (acceptance l); core test `controller_boxes` |
| controller box destination 56 (`boxN_dst=56`) | 134 | 143 | yes | open |
| part LFO slot 1 depth ratio (`plfo_ratio1`) | 130 | 135 | yes | open |
| controller box destination 58 (`boxN_dst=58`) | 129 | 140 | yes | open |
| part LFO slot 2 depth ratio (`plfo_ratio2`) | 127 | 138 | yes | open |
| filter type 21 (`fil_type=21`) | 122 | 134 | yes | done: no section, flat at a filter's level, measured (acceptance t); core test `filter_type_21`; with a 2-band or parametric element EQ still reported |
| controller box source 18 (`boxN_src=18`) | 117 | 155 | yes | open |
| part LFO slot 2 destination (`plfo_dst2`) | 115 | 123 | yes | open |
| controller box destination 53 (`boxN_dst=53`) | 111 | 133 | yes | open |
| part LFO random speed (`plfo_random_speed`) | 106 | 124 | yes | open |
| controller box destination 54 (`boxN_dst=54`) | 104 | 170 | yes | open |
| controller box curve 0 (`boxN_curve=0`) | 100 | 145 | yes | done (0.9.10): every member of type 0 (parameters 0-10) measured at the wheel's 128 values; counted again with the engine's report on the stock set read through the converter, 0 parts (fully covered sampled parts 1892 to 1933 with the other types below) |
| Detune | 90 | 137 | yes | open |
| controller box destination 66 (`boxN_dst=66`) | 89 | 108 | yes | open |
| filter type 16 (`fil_type=16`) | 85 | 89 | yes | open |
| controller box curve 2 (`boxN_curve=2`) | 75 | 106 | yes | partly done (0.9.10): 14 members measured; counted again, 74 parts (56 Performances) on members not probed; 0.9.11: 17 more members measured, not counted again |
| controller box destination 61 (`boxN_dst=61`) | 71 | 90 | yes | open |
| controller box destination 84 (`boxN_dst=84`) | 69 | 97 | yes | done: the filter envelope's release time, raw index steps (span 128), read at the note-off; not measured on the reference (acceptance l); core test `controller_boxes` |
| controller box destination 77 (`boxN_dst=77`) | 65 | 90 | yes | done: the amplitude envelope's decay 2 time, raw index steps (span 128), read at note-on; not measured on the reference (acceptance l); core test `controller_boxes` |
| part LFO slot 3 depth ratio (`plfo_ratio3`) | 65 | 68 | yes | open |
| controller box destination 69 (`boxN_dst=69`) | 61 | 70 | yes | open |
| element trigger mode legato (`xa_control=1`) | 61 | 64 | yes | open |
| controller box destination 62 (`boxN_dst=62`) | 58 | 67 | yes | open |
| filter type 12 (`fil_type=12`) | 48 | 50 | yes | open |
| filter type 19 (`fil_type=19`) | 45 | 46 | yes | open |
| controller box curve 3 (`boxN_curve=3`) | 43 | 60 | yes | partly done (0.9.10): parameters 1, 2, 5, 6, 7 measured; counted again, 33 parts (25 Performances); 0.9.11: parameter 4 measured, not counted again |
| controller box source 19 (`boxN_src=19`) | 42 | 64 | yes | open |
| part LFO phase offset (`plfo_phase_offset`) | 42 | 43 | yes | open |
| filter type 11 (`fil_type=11`) | 39 | 43 | yes | open |
| Controller Set 17-32 | 38 | 52 | yes | open |
| Key Controller Set 1 | 34 | 53 | yes | open |
| part LFO slot 3 destination (`plfo_dst3`) | 34 | 37 | yes | open |
| Fine Tune Key Follow Scaling Sensitivity | 33 | 42 | yes | open |
| key-on delay note length, tempo-synced (`keyon_delay_note`) | 33 | 39 | yes | open |
| controller box destination 71 (`boxN_dst=71`) | 31 | 42 | yes | open |
| filter type 14 (`fil_type=14`) | 30 | 33 | yes | open |
| controller box destination 59 (`boxN_dst=59`) | 25 | 33 | yes | open |
| controller box ratio (`boxN_ratio`) | 25 | 27 | yes | open |
| filter type 15 (`fil_type=15`) | 23 | 23 | yes | open |
| controller box destination 83 (`boxN_dst=83`) | 22 | 31 | yes | done: the filter envelope's decay 2 time, raw index steps (span 128), read at note-on; not measured on the reference (acceptance l); core test `controller_boxes` |
| controller box destination 377 (`boxN_dst=377`) | 17 | 17 | yes | open |
| controller box source 22 (`boxN_src=22`) | 17 | 17 | yes | open |
| controller box curve 1 (`boxN_curve=1`) | 14 | 15 | yes | partly done (0.9.11): parameters 0, 2, 3, 4, 6, 7 measured; not counted again |
| controller box destination 379 (`boxN_dst=379`) | 14 | 14 | yes | open |
| controller box source 20 (`boxN_src=20`) | 13 | 20 | yes | open |
| Key Controller Set 2 | 13 | 17 | yes | open |
| Regions or samples past 1024 | 10 | 10 | yes | open |
| controller box curve 19 (`boxN_curve=19`) | 9 | 28 | yes | partly done (0.9.11): parameters 0, 1, 2 measured; not counted again |
| filter type 17 (`fil_type=17`) | 9 | 9 | yes | open |
| controller box destination 70 (`boxN_dst=70`) | 8 | 9 | yes | open |
| controller box source 23 (`boxN_src=23`) | 8 | 9 | yes | open |
| controller box destination 392 (`boxN_dst=392`) | 8 | 8 | yes | open |
| controller box source 21 (`boxN_src=21`) | 7 | 12 | yes | open |
| controller box destination 74 (`boxN_dst=74`) | 7 | 10 | yes | open |
| Element Pan Switch | 6 | 10 | yes | open |
| controller box curve 4 (`boxN_curve=4`) | 6 | 7 | yes | partly done (0.9.11): parameters 0, 2, 6, 7, 8, 9 measured; not counted again |
| pitch bend range down (`bend_down`) | 6 | 6 | yes | open |
| controller box destination 378 (`boxN_dst=378`) | 6 | 6 | yes | open |
| controller box curve 15 (`boxN_curve=15`) | 5 | 9 | yes | partly done (0.9.11): parameter 0 measured; not counted again |
| controller box source 25 (`boxN_src=25`) | 4 | 7 | yes | open |
| Elements past 32 | 4 | 6 | yes | open |
| controller box curve 13 (`boxN_curve=13`) | 4 | 4 | yes | open |
| filter type 13 (`fil_type=13`) | 4 | 4 | yes | open |
| controller box curve 11 (`boxN_curve=11`) | 3 | 5 | yes | partly done (0.9.11): parameters 1 and 8 measured; not counted again |
| controller box source 24 (`boxN_src=24`) | 3 | 5 | yes | open |
| Key Controller Set 3 | 3 | 3 | yes | open |
| Micro Tuning Scale | 3 | 3 | yes | open |
| controller box curve 9 (`boxN_curve=9`) | 3 | 3 | yes | done (0.9.10): parameter 0 measured; counted again, 0 parts |
| controller box destination 381 (`boxN_dst=381`) | 3 | 3 | yes | open |
| controller box destination 385 (`boxN_dst=385`) | 3 | 3 | yes | open |
| region (`region`) | 3 | 3 | yes | open |
| controller box curve 10 (`boxN_curve=10`) | 2 | 2 | yes | partly done (0.9.11): parameters 0 and 12 measured; not counted again |
| controller box curve 12 (`boxN_curve=12`) | 2 | 2 | yes | open |
| controller box curve 18 (`boxN_curve=18`) | 2 | 2 | yes | partly done (0.9.10): parameter 4 measured; counted again, 1 part; 0.9.11: parameters 7 and 8 measured, not counted again |
| element LFO amplitude ratio (`elfo_amp_ratio`) | 2 | 2 | yes | open |
| part muted: no element can play | 2 | 2 | yes | open |
| controller box source 29 (`boxN_src=29`) | 1 | 3 | yes | open |
| Key Controller Set 4 | 1 | 1 | yes | open |
| controller box curve 14 (`boxN_curve=14`) | 1 | 1 | yes | partly done (0.9.11): parameter 0 measured; not counted again |
| controller box curve 16 (`boxN_curve=16`) | 1 | 1 | yes | partly done (0.9.11): parameters 2, 3, 4, 6, 7, 8, 9, 10 measured; not counted again |
| controller box curve 5 (`boxN_curve=5`) | 1 | 1 | yes | open |
| controller box curve 6 (`boxN_curve=6`) | 1 | 1 | yes | open |
| controller box curve 8 (`boxN_curve=8`) | 1 | 1 | yes | open |
| controller box destination 380 (`boxN_dst=380`) | 1 | 1 | yes | open |
| controller box destination 383 (`boxN_dst=383`) | 1 | 1 | yes | open |
| controller box destination 384 (`boxN_dst=384`) | 1 | 1 | yes | open |
| controller box destination 391 (`boxN_dst=391`) | 1 | 1 | yes | open |
| controller box destination 72 (`boxN_dst=72`) | 1 | 1 | yes | open |
| controller box destination 80 (`boxN_dst=80`) | 1 | 1 | yes | open |
| controller box source 28 (`boxN_src=28`) | 1 | 1 | yes | open |
| part cutoff offset (`part_cutoff`) | 1 | 1 | yes | open |

Only in the personal library (not in the stock set):

| Gap | Performances (personal) | Parts (personal) | Changes the sound | Status |
|---|---|---|---|---|
| controller box curve 7 (`boxN_curve=7`) | 3 | 5 | yes | open |

## 4. Port to Rust

Status: not started.

A port counts as done when all of these hold: the test suite and the cost gates below are carried over and pass against the Rust build; a saved state of the C++ version opens and plays the same; the plugin id, the parameter ids and the sound format stay the same. For this plugin:

- Tests: the plugin-level suite in `tests/` (driving the built plugin through its binary interface only, including
  the fuzz rounds, allocation, state, sharing, streaming and thread tests) and the core's own tests, including
  `coverage_table`, which holds [coverage.md](coverage.md) to the engine's coverage report.
- Cost gates: `tools/cost/cg.sh` against `tools/cost/baseline.txt` and `tools/cost/cache-baseline.txt`
  ([cost.md](cost.md)).
- Saved state: `oscairn-sampler-state 3` and the snapshot `oscairn-sampler-contexts/3` open; states 2 and 1 still
  load as they do today.
- Same plugin id (`org.oscairn.sampler`), parameter ids 0-26 ([parameters.md](parameters.md)) and sound format
  versions 0 and 1, text and blob ([sound-format.md](sound-format.md)).

## 5. Shared building blocks

At the port to Rust the engine is cut into three reusable pieces, so other engines can use them: reading samples
from packs (already a separate library), sample playback (interpolation, looping, streaming), and the per-layer
voice (filter, envelopes, LFOs, controller routing). Each engine compiles the
pieces it uses into its own plugin at a pinned version (a build-time dependency: the shipped plugin stays
self-contained, and the pieces are optimized together with the engine's own loop). Until then new work keeps those pieces separable.

## 6. Next

In build order (the work packages' order across all engines is greedy: the package that brings the most stock
Performances to "no sound-affecting drop" first; this engine's packages are third and eleventh of seventeen).

1. The engine's reported items (2041 stock Performances touched): mono mode (408 Performances, done), Random Pan Depth
   (363, done), part LFO tempo sync (313, done), Alternate Pan Depth (294, done), the most used controller box destinations
   (81, 82, 52, 63, 76), portamento (243), then the filter types. Velocity Cross Fade (238, done).
2. Element connection to the insertions (923 Performances, approximated today), with the host.
3. Drum kits: a drum-kit form in the sound format and its playback (701 parts, 655 Performances muted today).
