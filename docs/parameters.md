# CLAP parameters

Per sound (a parameter event with a channel reaches the sounds that channel selects; without one, every selected
sound). The ids are stable: a new parameter gets a new id, an id is never reused or renumbered. Every sound parameter
(all except ids 26 and 65) is automatable; the box destinations (ids 14-24, 59-64) are also modulatable
(`CLAP_PARAM_IS_MODULATABLE`). Ids 26 (`Late Stream Sheds`) and 65 (`Model`, hidden) are the instance's, read-only
(`CLAP_PARAM_IS_READONLY`), not the sound's.

| id | name | patch-text key | range | default | what it does |
|---|---|---|---|---|---|
| 0 | Level | `level` | 0..1 | 1 | the sound's level, linear (1 = the sound's own level) |
| 1 | Pan | `pan` | -1..1 | 0 | balance |
| 2 | Polyphony Limit | `polyphony` | 1..64, stepped | 64 | the most voices the sound keeps |
| 3-10 | Knob 1-8 | `knob1`..`knob8` | 0..1 | the sound's own value (part parameter `knobN` / 1023; its default 512) | the part's knob N as a controller box source (sources 8-15); a box sees round(value x 1023), the top (1023) as 1024 |
| 11 | Ribbon | `ribbon` | 0..1 | 0 | the ribbon as a box source (6); a box sees it as the controller value round(value x 127) |
| 12, 13 | Switch 1, Switch 2 | `switch1`, `switch2` | 0 or 1, stepped | 0 | the part's switches 1 and 2 as box sources (16, 17): off 0, on 1024 |
| 14 | Cutoff | `cutoff` | -1024..1024 | 0 | the box destination cutoff: raw index steps added to every element's |
| 15 | Resonance | `resonance` | -128..128 | 0 | the box destination resonance, raw steps |
| 16 | Element Level | `element_level` | -128..128 | 0 | the box destination element level, raw steps |
| 17 | Coarse Tune | `coarse` | -2400..2400 | 0 | the box destination coarse tune, cents |
| 18 | Fine Tune | `fine` | -100..100 | 0 | the box destination fine tune, cents |
| 19 | High-Pass Cutoff | `hpf_cutoff` | -1024..1024 | 0 | the box destination high-pass cutoff (filter types 4 and 5), raw index steps |
| 20 | Filter EG Depth | `feg_depth` | -64..64 | 0 | the box destination filter envelope depth, raw steps; read when a note starts (as the reference reads its box) |
| 21, 22 | Element LFO Pitch Depth, Element LFO Amp Depth | `elfo_pitch_mod`, `elfo_amp_mod` | -8192..8192 | 0 | the box destinations element LFO pitch / amplitude depth in box-output units (a full box is 8192), added to the boxes' outputs and the mod wheel's element LFO ratios before the depth law |
| 23, 24 | AEG Attack, AEG Release | `attack`, `release` | -128..128 | 0 | the box destinations amplitude envelope attack (read at note-on) and release (read at the note-off), index steps |
| 25 | Output Bus | `bus` | 0..8, stepped | 0 | the output bus the sound plays on: 0 Main, n shared context output bus n (see [Output ports](#output-ports)) |
| 26 | Late Stream Sheds | (none) | 0..2^32-1, read-only, stepped | 0 | element voices the instance shed for want of streamed audio since it was made: a late stream, or no free stream (the count the plugin's `org.oscairn.sampler.streaming/draft-1` extension returns); the plugin sends a value change to the host when it moves (in `process`, or `flush`) |
| 27-58 | Element 1-32 Level | `element1_level`..`element32_level` | -128..128 | 0 | one element's level (the sound's element n, in the order its elements are written): raw steps of the element level destination, see [Element levels](#element-levels-ids-27-58) |
| 59, 60 | FEG Attack, FEG Decay 1 | `feg_attack`, `feg_decay1` | -128..128 | 0 | the box destinations the filter envelope's attack (81) and decay 1 time (82), read at note-on, raw index steps; see [Envelope times](#envelope-times-ids-59-64) |
| 61, 62, 63, 64 | AEG Decay 1, AEG Decay 2, FEG Decay 2, FEG Release | `aeg_decay1`, `aeg_decay2`, `feg_decay2`, `feg_release` | -128..128 | 0 | the box destinations the amplitude envelope's decay 1 (76) and decay 2 (77) times, read at note-on, and the filter envelope's decay 2 (83, read at note-on) and release (84, read at the note-off) times, raw index steps; see [Envelope times](#envelope-times-ids-59-64) |
| 65 | Model | `model` | 0..N-1, read-only, stepped | 0 | legacy hidden read-only mirror of the sound's DSP model (0 `Oscairn`, 1..N-1 installed `org.oscairn.sampler.model` items); selection uses `oscairn.item-choice/draft-1` (`picker: "model"`) and the `item-picker` on `Layouts/sampler.json`; see [models.md](models.md) |
| 66 | Part Cutoff | `part_cutoff` | -64..63, stepped | 0 | the part's cutoff offset in the sound format's unit (8 cutoff index steps per unit), added to each element's cutoff and clamped to 0..1023 before the boxes; moves sounding voices live and is saved as an optional trailing token when non-zero |
| 67 | Part AEG Attack | `part_aeg_attack` | -64..63, stepped | 0 | the part's amplitude envelope attack offset (2 index steps per unit), added to each element's attack time and clamped to 0..127 before time scaling (read at note-on) |
| 68 | Part AEG Decay | `part_aeg_decay` | -64..63, stepped | 0 | the part's amplitude envelope decay offset (2 index steps per unit), added to each element's decay 1 and decay 2 times and clamped to 0..127 before time scaling (read at note-on) |
| 69 | Part AEG Sustain | `part_aeg_sustain` | -64..63, stepped | 0 | the part's amplitude envelope sustain level offset (2 level steps per unit), added to each element's decay 2 level and clamped to 0..127 (read at note-on and live while sustaining) |
| 70 | Part AEG Release | `part_aeg_release` | -64..63, stepped | 0 | the part's amplitude envelope release offset (2 index steps per unit), added to each element's release time and clamped to 0..127 (read at note-off) |
| 71-74 | Motion Lane 1-4 | `motion1`..`motion4` | 0..1 | 0 | the part's motion sequence lane N as a controller box source (sources 18-21), as the host computes it; a box sees round(value x 1023), the top as 1024; 0 is a lane that is off; not saved |
| 75-90 | Envelope Follower 1-16 | `follower1`..`follower16` | 0..1 | 0 | part N's envelope follower as a controller box source (sources 22-37), as the host computes it; a box sees round(value x 1023), the top as 1024; 0 is silence; not saved |
| 91 | Foot Switch | `foot_switch` | 0 or 1, stepped | 0 | the foot switch as a controller box source (5): off 0, on 1024; not saved |
| 92 | A/D Envelope Follower | `ad_follower` | 0..1 | 0 | the A/D input envelope follower as a controller box source (38), as the host computes it; a box sees round(value x 1023), the top as 1024; 0 is silence; not saved |
| 93 | Master Envelope Follower | `master_follower` | 0..1 | 0 | the master bus envelope follower as a controller box source (39), as the host computes it; a box sees round(value x 1023), the top as 1024; 0 is silence; not saved |
| 94-125 | Element 1-32 On | `element1_on`..`element32_on` | 0 or 1, stepped | 1 | per-element active switch (initialized from the loaded sound: 1 for present elements, 0 for empty slots); 0 immediately mutes sounding voices and gates new notes; saved as a trailing token when changed from the sound's stored value |
| 126-157 | Element 1-32 Pan | `element1_pan`..`element32_pan` | -64..63, stepped | 0 | per-element pan (initialized from `amp_pan - 64`); applied live to sounding voices and new notes; saved as a trailing token when changed |
| 158-189 | Element 1-32 Coarse Tune | `element1_coarse`..`element32_coarse` | -48..48, stepped | 0 | per-element coarse tune in semitones (initialized from `coarse`); applied live to sounding voices and new notes; saved as a trailing token when changed |
| 190-221 | Element 1-32 Fine Tune | `element1_fine`..`element32_fine` | -64..63, stepped | 0 | per-element fine tune in raw steps (initialized from `fine`); applied live to sounding voices and new notes; saved as a trailing token when changed |
| 222-253 | Element 1-32 Cutoff | `element1_cutoff`..`element32_cutoff` | 0..1023, stepped | 1023 | per-element filter cutoff (initialized from `fil_cutoff`); applied live to sounding voices and new notes; saved as a trailing token when changed |
| 254-285 | Element 1-32 Resonance | `element1_resonance`..`element32_resonance` | 0..127, stepped | 0 | per-element filter resonance (initialized from `fil_resonance`); applied live to sounding voices and new notes; saved as a trailing token when changed |
| 286-317 | Element 1-32 Key Low | `element1_key_low`..`element32_key_low` | 0..127, stepped | 0 | per-element lower MIDI key limit (initialized from the sound's element/region range); gates new notes; saved as a trailing token when changed |
| 318-349 | Element 1-32 Key High | `element1_key_high`..`element32_key_high` | 0..127, stepped | 127 | per-element upper MIDI key limit (initialized from the sound's element/region range); gates new notes; saved as a trailing token when changed |
| 350-381 | Element 1-32 Vel Low | `element1_vel_low`..`element32_vel_low` | 1..127, stepped | 1 | per-element lower MIDI velocity limit (initialized from the sound's element/region range); gates new notes; saved as a trailing token when changed |
| 382-413 | Element 1-32 Vel High | `element1_vel_high`..`element32_vel_high` | 1..127, stepped | 127 | per-element upper MIDI velocity limit (initialized from the sound's element/region range); gates new notes; saved as a trailing token when changed |

A host passes no MIDI controller for the ribbon, the knobs or the switches (only CC 1, 2, 4, 11, 64-67, 120, 123 and
pitch bend reach a plugin), so they are parameters. The maps were measured on the reference through a box on the fine
tune (`docs/acceptance.md` (m)): a stored knob value enters a box as itself, the ribbon as its controller (CC 16) by
the controllers' map, the switches (and foot switch) as their controllers at 0 and 127. The motion sequence lanes and
envelope followers (1-16, A/D and master) are parameters for the same reason: the engine does not run the sequence or
follow other parts' audio, the host sends each lane's or follower's value ((z)). A knob starts at the sound's stored value
(`prepare` text, or a state that holds no knobs); a value given in the `prepare` shell line or its parameter list wins.

## Box destinations (ids 14-24, 59-64)

Each destination the core's boxes move is a parameter, so that a converter can map a plain source-to-destination box
onto the host's control tree with a host-side curve instead of an in-engine box. Its value is an offset in the
destination's raw steps (cents for the tunings), saved with the sound. A modulation (`CLAP_EVENT_PARAM_MOD`, the
amount in the same unit) adds to it. The sum, toward zero, joins the destination's box steps before their clamp to
+-span (the box law: each box adds trunc(output x span / 8192)), and the destination stays within its range; it
reaches every element (no element switch applies). So a modulation of a = m x span (m normalised, 1 a full box) moves
the destination as a linear box whose output is m x 8192 does. A modulation is not saved, not shown as the value, and
stays with the sound slot until the host changes it; a modulation for one note (a note id or a key) is not applied.
The filter envelope's attack, decay 1 and decay 2 times (ids 59, 60 and 63) and the amplitude envelope's decay 1 and
decay 2 times (ids 61 and 62) are destinations too, but they are read at note-on, so they reach new notes only; the
filter envelope's release time (id 64) is read at the note-off.

For a linear box both paths give the same result: the ABI test `modulation_sounds_as_the_equivalent_linear_box` plays
the mod wheel at 127 through a box of ratio +8 on the cutoff against a modulation of 128.9 steps (128 toward zero) (and ratio +63 on
the fine tune against 98.4375 cents), sample for sample the same. In-engine boxes stay for what a host curve does not
express: the reference's curve shapes, several boxes summed and clamped, the bipolar offset, an element's switch.
Coverage (`coverage::gaps`) judges the sound with its boxes; a value or modulation set from outside can take a
destination beyond what was measured, as a knob can.

## Element levels (ids 27-58)

Each element has a level parameter of its own, so that a host can move the elements of a sound separately without a
controller box: element n of the sound (n from 1, in the order the sound lists its elements; the first 32) is id 26 + n.
Elements past the 32nd have no element level parameter.
The value is an offset in the element level destination's raw steps, the unit of id 16: it adds to id 16 and to the
element's boxes before their sum is clamped to +-128, and the element's level index is its `amp_level` plus that sum,
within 0..127. So the level law underneath is the element level's own, (index / 127)^2 on a 0.375 dB grid, with
index 0 true silence; a host that wants steps of a given size in dB gives the parameter a table curve. The default 0
leaves the sound as it was, bit for bit. A value is cut toward zero to a whole step.

It reaches sounding voices as well as new notes: every sounding voice of the element re-reads it at its control step
(every 16 frames) and ramps its gain linearly over the step, the same path as a box on the element level. Values are
saved with the sound (state 6), and `sound_values` and `prepare` take them by id. Ids 27-58 follow the shed count's
id 26 because that id was already in use when the element levels were added.

## Envelope times (ids 59-64)

The filter envelope's attack and decay 1 times are box destinations 81 and 82 (raw index steps, span 128, read at
note-on: the box set's slots sum, and the sum is added to the element's time byte). Ids 59 and 60 are appended after the
element levels; a value is an offset in the same raw steps, added to the element's time and clamped before the time
scaling, and a modulation adds to it as any destination's does. A note already sounding does not follow a change.

The amplitude envelope's decay 1 and decay 2 times (box destinations 76 and 77, ids 61 and 62) are read at note-on
the same way (crates/sample-voice, destinations 76 and 77: raw index steps, the sum clamps to 0..127); a value
is an offset in those steps, and a modulation adds to it as any destination's does. A note already sounding does not
follow a change.

The filter envelope's decay 2 time (box destination 83) is read at note-on the same way, and its release time (box destination 84) at the note-off. Ids 63
and 64 are offsets in those same raw steps (id 63 at note-on, id 64 at note-off), added to the element's time and
clamped before the time scaling; a modulation adds to them as any destination's does.

## Output ports

Three CLAP stereo output ports with stable ids: 0 `Main`, 1 `To Insert A`, and 2 `To Insert B`. While one sound alone
is selected on the MIDI channels and its Output Bus is 0, a sound that splits its outputs (part parameter
`split_outputs`) sends each element on its connection, 1 to `To Insert A` (port 1) and 2 to `To Insert B` (port 2), the
rest to `Main`. With `clap.audio-ports-activation` ports 1 and 2 play only once the host has activated them: an
inactive port costs nothing and its elements play on `Main`. If a second sound is selected, or the sound's Output Bus
is non-zero, its elements play on the sound's own bus with the rest of it (and split again once it is alone on bus 0).

Parts sharing one instance (`oscairn.sound-snapshots/draft-5`, with `draft-4` compatibility): internal sharing buses
1-8 are not CLAP audio output ports. The plugin reports `context_bus_count() == 8` and accepts up to 8 stereo context
output buffers per block via `context_outputs(plugin, buffers, count)` (1-based: `buffers[n - 1]` is bus `n`). A sound
whose Output Bus is `n` (`1..=count`) plays all of its voices into `buffers[n - 1]`; when `context_outputs` is not
provided (`(null, 0)`, e.g. in a standalone DAW or non-shared Part) or `n > count`, it falls back cleanly to `Main`.
`save_sound` writes one sound alone, as the Default of a whole snapshot, on every channel and on Main (Output Bus 0);
`sound_values` gives ids 0-25, 27-58 and 59-64 of a sound no channel selects. A loaded state or snapshot selects its sound on every
channel (a CLAP state: from the next block). While a sound retires (no channel selects it) and the host gives a
ring-out buffer, what it plays on Main goes into the buffer's channels 0 and 1, or 2 and 3 once `choke_retiring` fades
it out over the choke time; what it plays on other ports stays there.

## Key assign

A sound's notes on one key follow its part parameter `key_assign` (`docs/sound-format.md`), not a CLAP parameter.
Multi (1, the default): the notes stack, as every sound did before 0.9.6. Single (0): a note ends the notes of the same sound already sounding on its key, held, released or held
by the sustain pedal, with the choke fade (3 ms) and their NOTE_END, as a voice given up for the limits; other keys,
and other sounds of the instance on the same key, play on.

## Editor hints (`oscairn.ui`)

Every parameter has a hint: Level (role level, priority 1), Pan (pan), Cutoff (cutoff, 2), Resonance (resonance, 3),
Element Level (level 1), Filter EG Depth (filter envelope, 4), FEG Attack (filter attack), FEG Decay 1 (filter
decay) and FEG Release (filter release); the element LFO depths are a group, AEG Attack (attack, 5), AEG Release
(release, 6); the knobs are one group, the ribbon with the switches another (the switches as switches), the tunings
with the high-pass cutoff a third, the motion lanes a group of their own, and the envelope followers another; Output Bus has the output bus role (`OSCAIRN_ROLE_OUTPUT_BUS`).

## State

The CLAP state `oscairn-sampler-state 6` and the sound-contexts snapshot `oscairn-sampler-contexts/6` save ids 0-25, 27-58
and 59-64 (not the modulation, nor the motion lanes 71-74, envelope followers 75-90 and 92-93, or foot switch 91, which load at 0), then the sound, followed by optional trailing tokens when non-default: `model=<id>` (and `model_sha256=<sha256>` when known) when the model is not built-in Oscairn, and `part_cutoff=<n>`, `part_aeg_attack=<n>`, `part_aeg_decay=<n>`, `part_aeg_sustain=<n>`, `part_aeg_release=<n>` when any of ids 66-70 is non-zero. A state 5 (ids 0-25, 27-58 and 59-60) still loads, with the envelope times
at 0; so do a state 4 (ids 0-25 and 27-58), a state 3 (ids 0-25), a state 2 (ids 0-24)
and a state 1 (ids 0-2 only), on Main and with their knobs at the sound's values; an older snapshot does not.

## Hidden settings

Environment variables the plugin reads, each at the line that reads it. An unset variable, or one with any other
value, is the default.

| name | values | default | what it does |
|---|---|---|---|
| `OSCAIRN_SAMPLER_MAX_VOICES` | a whole decimal number 1 to 64 | no cap | the instance's voice cap (`crates/sampler-clap/src/plugin.rs`, `cap`) |
| `OSCAIRN_SAMPLER_MAX_VOICES_PER_SOUND` | a whole decimal number 1 to 64 | no cap | each sound's voice cap (the same) |
| `OSCAIRN_SAMPLER_INTERPOLATION` | `hermite` | unset | `hermite` plays Hermite interpolation; anything else leaves the default interpolation (`crates/sampler-clap/src/plugin.rs`) |
| `OSCAIRN_SAMPLER_DECODE_WHOLE` | `1` | unset | `1` decodes every region whole when a sound loads, so nothing streams; anything else streams (`crates/sampler-clap/src/plugin.rs`, `decode_whole`) |
| `OSCAIRN_SAMPLER_TRACE` | `1` | unset | `1` prints a line on stderr for each sound prepared; anything else is silent (`oscairn-sample-io`, `loader.rs`) |
