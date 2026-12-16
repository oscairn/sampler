# Models

A **model** is the instrument-specific DSP calibration layer of Oscairn Sampler:
output gain and polarity, thru-element attenuation, amplitude envelope floors and
time scaling, single-key retrigger fade rate, filter ceiling/cutoff/resonance
scaling, element LFO rate, part LFO start lag, and portamento glide tick. In the
DSP core it is `pcm::ModelConfig` (`core/model.h`).

The CLAP parameters are documented in [parameters.md](parameters.md).

## What a model is

A model is a **data file**, not compiled code: one JSON object of kind
`org.oscairn.sampler/model`, format version 1, parsed and validated by
`src/model.cpp`. Its JSON Schema is [model.schema.json](model.schema.json).

The one built-in model (always at index 0) is **Neutral** (`id`:
`org.oscairn.sampler.neutral`, `name`: `Neutral`, `pcm::ModelConfig::neutral()`).
It is always available with zero files installed, matches the engine's built-in
defaults bit for bit, and supplies the default for every field a model file
leaves out.

The plugin ships `Models/yamaha-awm2.json` (`id`: `org.oscairn.sampler.yamaha-awm2`,
`name`: `Yamaha AWM2`), packaged as the Format 4 asset library
`org.oscairn.sampler.models` (see [Packaging](#packaging)).

## The file format

```json
{
  "kind": "org.oscairn.sampler/model",
  "version": 1,
  "id": "com.example.sampler.warm",
  "name": "Warm"
}
```

That is a complete, valid model: Neutral under another name. The reader
(`src/model.cpp`) and schema (`docs/model.schema.json`) enforce these rules:

- The file is a single JSON object of at most 1 MiB (`kMaxModelFileBytes`).
- `kind` must be `"org.oscairn.sampler/model"` and `version` must be integer `1`.
- Unknown fields are refused (`unknown field ...`).
- Every field is checked for its exact type, length/character set, and inclusive
  numeric range. Out-of-range values are refused, never clamped.
- Any omitted DSP field falls back to `Neutral`'s default.

| Member | Type | Required | Range | Default (`Neutral`) | Meaning |
| --- | --- | --- | --- | --- | --- |
| `kind` | const | yes | `"org.oscairn.sampler/model"` | — | Identifies the file kind. |
| `version` | const | yes | `1` | — | Format version. |
| `id` | string | yes | 1 to 128 chars `[A-Za-z0-9._-]` | `"org.oscairn.sampler.neutral"` | Stable reverse-DNS model identity saved in states. |
| `name` | string | yes | 1 to 64 chars, no control chars | `"Neutral"` | Display name shown by the `Model` parameter. |
| `notes` | string | no | 1 to 4096 chars | — | Optional provenance text (not read by DSP). |
| `output_gain_db` | number | no | `-24` to `24` | `0.0` | Linear gain multiplier `10^(db/20)` applied to the note's output. |
| `polarity` | enum | no | `"normal"` or `"inverted"` | `"normal"` | Output polarity (`+1` or `-1`). |
| `thru_element_db` | number | no | `-24` to `0` | `-5.625` | Attenuation in dB of elements 2-32 when the element filter is thru. |
| `amp_floor_db` | number | no | `-120` to `-40` | `-90.0` | Amplitude envelope decay floor in dB. |
| `release_end_db` | number | no | `-120` to `-40` | `-96.45` | Amplitude envelope release end floor in dB. |
| `single_retrigger_seconds_per_60db` | number | no | `0.001` to `1.0` | `0.025` | Key-assign Single re-struck key fade rate in seconds per 60 dB. |
| `attack_scale` | number | no | `0.1` to `10.0` | `1.0` | Multiplier on amplitude envelope attack duration. |
| `decay_scale` | number | no | `0.1` to `10.0` | `1.0` | Multiplier on amplitude envelope decay 1 and decay 2 times. |
| `release_scale` | number | no | `0.1` to `10.0` | `1.0` | Multiplier on amplitude envelope release time. |
| `filter_top_hz` | number | no | `1000` to `9000` | `7290.0` | Upper frequency ceiling in Hz for filter sections. |
| `cutoff_offset_cents` | number | no | `-2400` to `2400` | `0.0` | Constant cutoff offset in cents added to every filtered voice. |
| `resonance_scale` | number | no | `0.25` to `4.0` | `1.0` | Multiplier on filter resonance damping. |
| `elfo_hz` | number | no | `0.1` to `50.0` | `4.848` | Element LFO frequency in Hz. |
| `part_lfo_lag_seconds` | number | no | `0.0` to `0.5` | `0.01` | Part LFO start delay after note-on in seconds. |
| `glide_tick_seconds` | number | no | `0.001` to `0.1` | `440/44100` | Portamento glide clock step in seconds. |

## Shipped models

| File | Id | Name | Summary |
| --- | --- | --- | --- |
| (built-in) | `org.oscairn.sampler.neutral` | Neutral | Built-in defaults; always index 0 with zero files installed. |
| `Models/yamaha-awm2.json` | `org.oscairn.sampler.yamaha-awm2` | Yamaha AWM2 | Measured Yamaha AWM2 element voice laws declared explicitly as model data. |

## Installing and discovery

The plugin discovers models at instance startup (`plugin.init`):

- **Under Oscairn** (a host offering `oscairn.assets` draft 2 or later with
  `library_root`): queries `org.oscairn.sampler.models` (version `1.0.0` or later)
  and `org.oscairn.sampler.user-models` (any version), reading every `.json` file
  in each library's `Models/` folder. Users can install custom models in
  `org.oscairn.sampler.user-models` without recompiling.
- **Under any other CLAP host** (no `oscairn.assets` extension): reads
  `Models/*.json` beside the `.clap` file.

Invalid files or duplicate `id`s are refused and logged via `clap.log` (or
`stderr` when the host has no log extension); the first occurrence of an `id`
wins. Up to 64 models (including `Neutral`) are listed, with `Neutral` at index 0
and all loaded models sorted by `id` ascending.

## Selecting and per-note latching

The **Model** parameter (CLAP id 65, stepped `0..N-1`, not on `Layouts/sampler.json`
player pages) selects the model for a sound context:

- `value_to_text` returns the model's display `name`; `text_to_value` accepts the
  display `name` (case-insensitive), the stable `id`, or an integer index.
- Changing `Model` updates the sound context's active `ModelConfig` on the audio
  thread with zero allocations and no locks.
- **Per-note latching**: each note latches its sound's `ModelConfig` at note-on.
  Sounding notes keep the model they started with (so switching models never
  clicks or inverts a held note); new notes play with the newly selected model.

## State compatibility

Saved CLAP states (`oscairn-sampler-state 6`) and sound-context snapshots
(`oscairn-sampler-contexts/6`) store the stable **model ID string** as an
optional trailing `model=<id>` token on the patch line, omitted entirely when
the model is `Neutral`. States saved without a model ID load as `Neutral`. If a
saved state names a model ID that is not installed on the current device, the
plugin logs a warning and falls back safely to `Neutral`.

## Packaging

`tools/release/release.conf` declares `Models/` as a Format 4 `assets` part
(`ASSET_PARTS="org.oscairn.sampler.models 1.0.0 Models Oscairn Sampler models"`).
`tools/release/manifest.py` validates every `Models/*.json`, zips `Models/`
deterministically as `org.oscairn.sampler.models-<version>.zip`, lists it in
`assets`, and references it from `plugins[0].assets`. `tools/release/selfcheck.py`
verifies the archive and its models.
