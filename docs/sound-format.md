# Sound format v1

A sound is one blob: element parameter sets in the reference's raw units (`docs/sound-parameters.md`
lists every element and part parameter with its index, range and default), and what each element plays:
either regions over sample references, or a waveform (an Oscairn Waveform file, named by its id) that
the engine expands into regions when it prepares the sound. `crates/sample-voice` (`sound.rs`, `text.rs`) writes, reads, validates
and expands it; the text form is for tests and hand-written sounds. Version 1 only adds to version 0:
a version 0 blob or text reads exactly as before, and a sound without waveforms that is not a drum kit
is written as version 0. A reader refuses a later version.

## Blob (little-endian)

| offset | field |
|---|---|
| 0 | `OSMP` |
| 4 | u16 version (0 or 1), u16 flags (0) |
| 8 | u32 size of the whole blob |
| 12 | u32 CRC-32 (IEEE) of bytes 16 to the end |
| 16 | u16 samples, u16 elements, u16 regions, u16 part parameters (185 now; a blob with fewer, written before the later ones were added, reads with those at their defaults) |
| 24 | part parameters, i16 each, in the order of `PARTS` (`crates/sample-voice/src/params.rs`) |
| | samples: u8 length, then the reference's bytes (no NUL): in version 0 a relative path (no `..` segment, no leading `/`); in version 1 `sample:` and the sample's id as 64 lowercase hex digits |
| | elements: u16 count, then count x (u16 parameter index in the order of `PARAMS` (`crates/sample-voice/src/params.rs`), i16 value); indices increasing; only values that differ from the default; at most 73 |
| | regions, 32 bytes each: u8 lokey, hikey, lovel, hivel, root; i8 transpose; u8 loop (0 none, 1 forward); u8 0; u16 element; u16 sample; i32 tune (1/100 cent); i32 level (1/100 dB); i16 pan (1/100 of -100..100); u16 0; u32 loop start; u32 loop end (exclusive) |
| | version 1 only: u16 W (0 to 73), then W waveform ids, 32 bytes each |

Element parameters added with version 1 (at the end of `PARAMS`; their defaults are version 0's
behaviour): `waveform` (0 to 73: 0 none, else 1 + the index of the element's waveform id), `key_lo`,
`key_hi` (0 to 127; 0 and 127), `vel_lo`, `vel_hi` (1 to 127; 1 and 127), `coarse` (-48 to +48
semitones; 0) and `fine` (-64 to +63, raw; 0). The element's level and pan stay `amp_level` and
`amp_pan`.

Validation refuses: a wrong magic, version, flags or size, a CRC mismatch, counts above the limits
(4096 samples, 73 elements, 4096 regions, 73 waveforms; version 0.13.2 and older refuse more than 1024 samples or regions), no element, a part
or element value outside its range, element indices out of order or unknown, a bad reference, a region
with a bad range, root, tune (±12,000 cents), level (-144 to +48 dB), pan, element or sample index, a
loop with start not below end, loop points without a loop, non-zero reserved bytes, trailing bytes; an
element naming a waveform the sound does not list, an element with both a waveform and regions, an
element with a waveform whose key or velocity limits are inverted, and a sound with neither a region
nor an element on a waveform. A version 0 sound needs at least one sample and one region; a version 1
sound whose elements all play waveforms has none. A drum kit is refused as "Drum kits" below says. Every
single-byte corruption and every truncation of a test blob is refused (`crates/sample-voice/tests/core`).

Parameter indices are stable: `PARAMS` and `PARTS` only grow at their ends; a new
parameter's default must be the behavior sounds had without it. So the part's `key_assign` (0 single, 1 multi)
defaults to multi: the notes on one key stack, as before it existed. Single ends the same sound's earlier notes on
that key with the measured fade (a straight line in dB, 25 ms per 60 dB; docs/acceptance.md (x)) and their NOTE_END.

## Drum kits

A drum kit is a version 1 sound with the part parameter `drum_kit` = 1 (0, the default, is every other
sound). Its elements are drum keys, one per key: an element's key is `key_lo` = `key_hi`, a note from 24 to
96, the reference's 73 keys C0..C6 (research/YamahaMODXRevEng `docs/params/drum-key.md`: key number 00-48,
C0-C6; `docs/pfm-format.md`: the drum part is `[73] key` blocks). A kit has at most 73 elements; a key
that is off (the reference's Drum Key Switch) is not written, as the converter drops an element that is
off. A key plays what any element plays: its regions or its waveform, with up to 73 waveforms in a drum
kit (one per key when every key carries its own waveform). A sound that is not a kit
has the same limits; version 0.12.1 and older refuse one of more than 32 elements or 32 waveforms.

A waveform-backed drum key always sounds as if its waveform were struck at MIDI note 60 (C3), regardless
of which key (24 to 96) holds it: `expand()` picks the key banks that cover note 60 (after applying
`coarse`), maps each resulting region to `[key, key]` with `root = key`, and folds `60 - b.root` into
`transpose` alongside `coarse` (so `coarse` and `fine` shift from the C3 pitch). Explicit regions on a
drum key are unchanged.

The drum key parameters no element parameter expressed are appended at the end of `PARAMS`, with
defaults that leave every existing sound unchanged: `receive_note_off` (0 or 1; 0), `alternate_group`
(0 to 127; 0), `key_output` (0 to 95, the key's output select; 0) and `key_assign` (0 single, 1 multi;
1). When `receive_note_off` is 0, a drum key ignores note-off and plays until its envelope or sample
ends; when 1, note-off fades it along a straight line in dB at 25 ms per 60 dB. When `alternate_group`
is 1 to 127, striking the key fades every sounding note on the same sound in the same group along the
same 25 ms per 60 dB line (0 does not choke). When `key_assign` is 0 (or the part's `key_assign` is 0),
re-striking the key fades its earlier sounding notes on the same sound along that same line; when 1,
they stack. The other drum key parameters are element parameters already (`amp_level`, `amp_pan`,
`pan_random`, `pan_alternate`, `element_connection`, `amp_velsens`, `ampeg_*`, `coarse`, `fine`,
`pitch_velsens`, `fil_*`, `eq_*`). The key's reverb and variation sends have no parameter (the format
has no sends).

A kit is refused when `drum_kit` is not 0 or 1, the kit has no element or more than 73, it has more than
73 waveforms, an element's key limits are not one key or its key is outside 24-96, two elements are on
one key, the sound is version 0 (version 0 has no `drum_kit`), or it fails a check every sound passes. `compile()`
plays both region-backed and waveform-backed drum kits. `notCovered()` still reports `key_output` at any
value other than 0.

## Text form

```
oscairn-sampler-sound/1
part bend_up=12
sample sample:2b7c...(64 hex digits)
waveform 9f04...(64 hex digits)
element ampeg_attack=30 ampeg_release=127 fil_type=0 fil_cutoff=244 waveform=1 coarse=-12 key_hi=95
element amp_level=100
region key=0-33 vel=1-127 root=30 tune=9.38 level=-7.12 pan=-100 element=1 sample=0 loop=544-93904
```

One item a line; the first line is `oscairn-sampler-sound/0` or `oscairn-sampler-sound/1`; `sample`, `waveform`
(version 1 only) and `element` lines are numbered from 0 in their own order; tune, level and pan take
at most two decimals; `loop=start-end` with the end exclusive (an SFZ `loop_end` plus one); a `#` line
is a comment. Errors name their line.

## Expansion of waveforms

When a sound is prepared (never on the audio thread) each element with a waveform gets regions in the
same table the explicit regions fill, after them, element by element in order and, within an element,
key bank by key bank in the waveform's canonical order. For an element with key limits
[key_lo, key_hi], velocity limits [vel_lo, vel_hi], coarse tune c and fine tune s, a key bank b gives at
most one region:

- keys: [b.lo - c, b.hi - c], except that every bank whose lowest key is the lowest key of any bank in
  the waveform starts at key 0 instead, and every bank whose highest key is the highest of the waveform
  ends at key 127 instead; then met with [key_lo, key_hi] (the sample is chosen by key plus coarse tune);
- velocities: b's range met with [vel_lo, vel_hi];
- root: b's root; transpose: b's transpose plus c (the same pitch as root b.root - c, which may lie
  outside 0 to 127);
- tune: b's tune plus s x 100 / 64 cents truncated toward zero, in whole cents;
- level, pan, loop, loop points, start and end: b's;
- an empty key or velocity range gives no region.

A sound whose regions would then exceed 4,096 is refused, as is a key bank whose transpose or tune would
leave its range. Key banks may overlap: a key two banks both reach belongs to the later bank in the
waveform's canonical order (the earlier bank's range ends one key below the later bank's start), so a note
starts one region per key, up to the core's 16 regions a note may start; the coverage report names a sound
that would exceed it.

A waveform's id resolves through the host's `resolve` on the reference `waveform:<id>` to its file;
the file must pass every check of the waveform specification and hold the waveform of that id. Its
samples are sample references `sample:<id>`, as direct ones are.

## Samples

A `sample:<id>` reference is resolved by the host's `resolve_sample` to a record in a pack; a version 0
path reference is resolved as the asset `<library>/<path>/<reference>` from the base asset reference the
sound comes with (sound contexts' `prepare`, or the state), and names a pack holding one record. Each
region keeps its first frames in memory and streams the rest (docs/design.md, "Streaming").

A region from a key bank plays the sample's frames from `start` to `end` (exclusive; 0 is the sample's
end): its frame 0 is the sample's frame `start`. Its loop points count from the sample's frame 0, as
the waveform specification states (start <= loop start < loop end <= end).

## What the converter will need

To write this format instead of SFZ for element parts:

- one `element` line (or blob element) per element, its parameters by the ids of `PARAMS`,
  which are the fork's `oscairn_*` opcode stems (`oscairn_ampeg_attack` is `ampeg_attack`), plus
  `amp_level` (the element level, today `group_volume`), `amp_pan` (today `oscairn_pan`),
  `elfo_pitch_ratio` / `elfo_amp_ratio` (today `oscairn_elfo_pitch_oncc1` / `_amp_oncc1`), and the
  selection ones (`xa_control`, `element_group`, `keyon_delay`, `keyon_delay_note`);
  `pan_random` (the element's random pan depth, raw 0-127, 0 none: each element voice a whole number of raw pan steps from the measured distribution tables, added to the element's pan and the key bank's before the balance law; measured, acceptance (u));
  `pan_random_shape` (0 the reference's distributions, the default; 1-5 even, centre-weighted, edge-weighted, bias left, bias right over the same reach: an option the reference does not have, which a converter leaves at 0);
  `pan_alternate` (the alternate pan depth, raw -64..+63 as displayed, 0 none: the sound's side flips at every
  note-on, the parameter's sign the first note after the sound is installed or reset, in raw pan steps (+63: 64)
  added to the element's pan and the key bank's before the balance law; key-off elements keep their own side,
  flipped at each key-off start; measured, acceptance (v));
  `pan_scaling` (scaling pan depth, -64..+63, 0 none, +63 acts as +64: raw pan steps shifted from key 60, added before clamp);
  `fine_keyfollow` (fine tune key follow scaling sensitivity, -64..+63, 0 none, +63 acts as +64: scales fine tune about key 60);
  `vel_xfade` (the element's velocity cross fade, raw 0-127, 0 none: the element's velocity limits
  widened by it for the selection, and a straight line in amplitude across the widened band, K55; in
  version 0 the converter writes the regions widened and the element's `vel_lo` / `vel_hi`, which the
  fade's gain reads, and leaves the key banks' own velocity splits as they are);
- in version 1, a waveform per element (its id in a `waveform` line, `waveform=N` on the element) with the
  element's `key_lo`, `key_hi`, `vel_lo`, `vel_hi`, `coarse` and raw `fine`, which the engine expands
  ("Expansion of waveforms"); in version 0, one `region` per key bank and element written out by that
  same rule;
- each element's number in the reference's part (`element_number`, 1-128, 1-8 in a part of the reference: the elements that are off are
  dropped, so the order is not the number) and its connection (`element_connection`), with the part's
  `split_outputs` when the host should get the insertion ports;
- the part's bend range (`bend_up`, `bend_down`), its velocity sensitivity depth and offset (`vel_depth`,
  `vel_offset`, raw 0-127, 64 neutral), `mono` when set (the fork's law: K54, xa1), and the portamento: `portamento`
  the time 0-127 (0 off), `portamento_mode` (0 fingered, 1 full-time, the default) and `portamento_time_mode` (0 rate 1, the
  default; 1 time 1; 2 rate 2; 3 time 2), as the reference stores them (acceptance w);
- the part's key assign (`key_assign`, the reference's Key Assign Mode as it stores it: 0 single, 1 multi);
- each element's EQ raw as the reference stores it (`eq_type`, `eq_q`, `eq_freq1`, `eq_gain1`, `eq_freq2`, `eq_gain2`; the
  frequencies 0-511 as they are: the engine reads their low 8 bits, as the reference, and keeps the high shelf within
  131-241);
- the part's controller boxes 1-32 in their order, raw: `boxN_src`, `boxN_dst` (the reference's destination number; 0 or
  a box switched off: none), `boxN_ratio` (-128..+127 as displayed), `boxN_pol`, `boxN_bank`, `boxN_curve`, `boxN_p1`,
  `boxN_p2`, and each element's switch for each box (`box_sw1`..`box_sw32`, on by default); the mod wheel's element LFO
  pitch and amplitude boxes stay `elfo_pitch_ratio` / `elfo_amp_ratio` (other sources' boxes on the element LFO's pitch and amplitude depth stay boxes, destinations 64 and 65; the
  depth law is the same, `docs/acceptance.md` (m)); boxes on destinations or from
  sources the engine does not play are kept and reported by `notCovered()`;
- each element's HPF Cutoff Key Follow Sensitivity raw (`fil_hpf_keyfollow`, 0-127, 64 none);
- each element's filter cutoff scaling raw (`fil_scaling_key1`-`4`, MIDI notes; `fil_scaling_offset1`-`4`, raw - 128 as
  displayed) and pitch key follow raw (`pitch_keyfollow`, 0-127, 96 = 100 cents a key; `pitch_keyfollow_center`, the
  note); the region table keeps 100 cents a key from its roots, the engine applies the key follow about the centre;
- the part's knob values (`knob1`..`knob8`, raw 0-1023 as stored; default 512): the shell's knob parameters
  start there, and boxes from the knobs (sources 8-15) read them; boxes from the ribbon (6) and switches 1-2 (16, 17)
  read the shell's parameters of those names (`docs/parameters.md`), which the host's controls drive. A plain box
  (one source, one destination, a curve the host has) may instead become a host control-tree target on the
  destination's parameter (ids 14-19, an offset in raw steps; a full box is the destination's span);
- the part LFO raw (`plfo_wave`, `plfo_speed`, `plfo_phase`, `plfo_tempo_sync`, `plfo_tempo_speed`, `plfo_delay`, `plfo_fade_in`,
  `plfo_hold`, `plfo_fade_out`, `plfo_keyon_reset`, `plfo_dst1`-`3` (the reference's LFO destination number),
  `plfo_depth1`-`3`, `plfo_user_cycle`, `plfo_user_slope`, `plfo_user_step1`-`16` (as displayed, -64..+63),
  `plfo_random_speed`, `plfo_loop`) and each element's `plfo_box_sw1`-`3`, `plfo_ratio1`-`3` and `plfo_phase_offset` (0-5);
- the part's cutoff, resonance and filter envelope depth offsets raw as displayed (`part_cutoff`, `part_resonance`,
  `part_feg_depth`, -64..+63): the engine applies them (8, 2 and 2 steps a unit); do not fold them into the elements;
- the samples as references relative to the base it gives the sound (the asset library's folder).
