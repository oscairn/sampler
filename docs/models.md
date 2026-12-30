# Models

A **model** is the instrument-specific DSP calibration layer of Oscairn Sampler:
output gain and polarity, thru-element attenuation, amplitude envelope floors and
time scaling, single-key retrigger fade rate, filter ceiling/cutoff/resonance
scaling, element LFO rate, part LFO start lag, and portamento glide tick. In the
engine it is `Model` (`crates/sample-voice/src/model.rs`).

The CLAP parameters are documented in [parameters.md](parameters.md).

## What a model is

A model is a **managed library item** (Oscairn RFC 0052), not compiled code:
a folder `<Name>.osampler-model/` containing `model.json`, one JSON object of
format `org.oscairn.sampler.model`, version 1, parsed and validated by
`crates/sampler-clap/src/models.rs`. Its JSON Schema is [model.schema.json](model.schema.json), and
the item type is declared in `Types/org.oscairn.sampler/model.json`.

The one built-in model (always at index 0) is **Oscairn** (`id`:
`org.oscairn.sampler.oscairn`, `name`: `Oscairn`, `Model::default()`).
It is always available with zero model packages installed, matches the engine's
built-in defaults bit for bit, and supplies the default for every field a model
document leaves out.

The Yamaha AWM2 model (`Models-Yamaha/Yamaha AWM2.osampler-model/model.json`,
`id`: `org.oscairn.sampler.yamaha-awm2`, `name`: `Yamaha AWM2`) is packaged as a
separate `kind: "models"` package, `org.oscairn.sampler.yamaha` (see
[Packaging](#packaging)).

## The file format

```json
{
  "format": "org.oscairn.sampler.model",
  "version": 1,
  "info": {
    "id": "com.example.sampler.warm",
    "name": "Warm",
    "description": "",
    "tags": [],
    "color": "",
    "revision": "",
    "parent": "",
    "hash": "",
    "origin": null
  }
}
```

That is a complete, valid model: Oscairn under another name. The reader
(`crates/sampler-clap/src/models.rs`) and schema (`docs/model.schema.json`) enforce these rules:

- The file is a single JSON object of at most 1 MiB (`MAX_FILE_BYTES`).
- `format` must be `"org.oscairn.sampler.model"` and `version` must be integer `1`.
- `info` must be an object with `id` (1..64 ASCII `[A-Za-z0-9._-]`) and `name`
  (1..256 UTF-8 bytes, no control characters). Optional standard item metadata
  fields: `description`, `tags`, `color`, `revision`, `parent`, `hash`, `origin`.
- Unknown fields (top-level or inside `info`) are refused.
- Every DSP field is checked for its exact type and inclusive numeric range.
  Out-of-range values are refused, never clamped.
- Any omitted DSP field falls back to `Oscairn`'s default.

| Member | Type | Required | Range | Default (`Oscairn`) | Meaning |
| --- | --- | --- | --- | --- | --- |
| `format` | const | yes | `"org.oscairn.sampler.model"` | — | Identifies the item format. |
| `version` | const | yes | `1` | — | Format version. |
| `info` | object | yes | `id`, `name`, optional metadata | — | Item identity and display metadata. |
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
| `filter_cutoff_knots` | array | no | 2–16 `[x, y]` knots (`x`: `0..1023`, `y`: `5..24000`, strictly increasing `x`) | built-in law | Optional data-driven filter cutoff law (raw index → Hz). |
| `filter_res_knots` | array | no | 2–16 `[x, y]` knots (`x`: `0..127`, `y`: `0.02..4.0`, strictly increasing `x`) | built-in law | Optional data-driven filter resonance law (raw resonance → SVF damping). |
| `env_time_knots` | array | no | 2–16 `[x, y]` knots (`x`: `0..127`, `y`: `0..120`, strictly increasing `x`) | built-in law | Optional data-driven envelope time law (raw time → seconds). |
| `vel_curve_knots` | array | no | 2–16 `[x, y]` knots (`x`: `1..127`, `y`: `0..2`, strictly increasing `x`) | built-in law | Optional data-driven velocity curve (velocity → linear gain). |
| `pan_law_knots` | array | no | 2–16 `[x, y]` knots (`x`: `0..127`, `y`: `0..2`, strictly increasing `x`) | built-in law | Optional data-driven pan law (raw pan → left gain; right is mirrored). |
| `lfo_rate_knots` | array | no | 2–16 `[x, y]` knots (`x`: `0..127`, `y`: `0..100`, strictly increasing `x`) | built-in law | Optional data-driven LFO rate law (raw speed → Hz). |

## Model packages

| Path | Id | Name | Package |
| --- | --- | --- | --- |
| (built-in) | `org.oscairn.sampler.oscairn` | Oscairn | `org.oscairn.sampler` |
| `Models-Yamaha/Yamaha AWM2.osampler-model/model.json` | `org.oscairn.sampler.yamaha-awm2` | Yamaha AWM2 | `org.oscairn.sampler.yamaha` |
| `Models-Roland/Roland ZEN-Core.osampler-model/model.json` | `org.oscairn.sampler.roland-zencore` | Roland ZEN-Core | `org.oscairn.sampler.roland` |

## Discovery and selection (`oscairn.assets/draft-5` and `oscairn.item-choice/draft-1`)

At instance startup (`plugin.init`), the plugin discovers installed models:

- **Under Oscairn** (a host offering `oscairn.assets/draft-5` with `item_count`
  and `item_get`): queries `org.oscairn.sampler.model` items up to version 1.
- **Under any other CLAP host** (no `oscairn.assets/draft-5`): scans
  `Items/org.oscairn.sampler.model/<Name>.osampler-model/model.json` beside the `.clap` file.

Model selection uses `oscairn.item-choice/draft-1` (`set_item` / `get_item`) for
picker `"model"` and type `"org.oscairn.sampler.model"`, exposed in
`Layouts/sampler.json` as an `item-picker` element (`none: "Oscairn"`):

- `set_item` runs on the main thread, validates the document, publishes the new
  `Model` to the audio thread lock-free with zero audio-thread allocations,
  and calls `clap_host_state.mark_dirty`. Passing `item == NULL` selects the
  built-in `Oscairn` model.
- **Per-note latching**: each note latches its sound's `Model` at note-on.
  Sounding notes keep the model they started with; new notes play with the newly
  selected model.
- The legacy CLAP `Model` parameter (id 65) is kept as
  `CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_READONLY` for
  state compatibility.

## State compatibility

Saved CLAP states (`oscairn-sampler-state 6`) and sound-context snapshots
(`oscairn-sampler-contexts/6`) store optional trailing `model=<id>` and
`model_sha256=<sha256>` tokens on the patch line, omitted entirely when the
model is built-in `Oscairn`. States saved without a model token (or naming
legacy `org.oscairn.sampler.neutral`) load as `Oscairn`. If a saved state names
a model ID that is not installed on the current device, the plugin logs a
warning and falls back safely to `Oscairn`.

## Packaging

- The main plugin package (`org.oscairn.sampler`) ships the item type
  declaration `Types/org.oscairn.sampler/model.json` inside its init library
  (`tools/release/init_library.py`, `oscairn-sampler-init.olib`).
- The Yamaha model package (`org.oscairn.sampler.yamaha`, `kind: "models"`,
  tags `yamaha-v*`) is configured in `tools/release/models/yamaha.conf` and
  released by `.github/workflows/release-models.yml` using
  `tools/release/manifest.py --model` and `tools/release/selfcheck.py --model`.
