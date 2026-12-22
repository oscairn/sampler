# Oscairn Sampler

Oscairn Sampler (`org.oscairn.sampler`) is a multi-layered sample-playback instrument for playing acoustic instruments, synth multisamples, and drum kits on the Oscairn platform.

## What it does

Oscairn Sampler covers the full range of sample-based sounds used in live performance and studio production:

- **Acoustic and electro-mechanical instruments** — pianos, strings, brass, woodwinds, guitars, and choirs built from velocity- and key-mapped sample regions.
- **Drum kits and percussion** — multi-velocity hits, key-mapped kits, and crisp sample-accurate note starts with tight voice management.
- **Layered and evolving synth textures** — stacked sample elements shaped with independent filters, envelopes, and LFO modulation.

## How it works

Each sound is made of sample regions mapped across the keyboard and velocity range. When you play a note, every matching region starts an element voice that streams 16-bit mono or stereo PCM audio from Oscairn Sample Packs (keeping the attack of each sample in memory for instant response while streaming longer tails from storage).

Each voice follows a classic subtractive sample-playback signal path:

1. **Sample playback & interpolation** — high-quality 8-tap table interpolation supporting any source sample rate and forward looping.
2. **Pitch shaping** — pitch envelope, key follow, velocity response, and portamento glide.
3. **Filter** — multi-mode resonant filtering (low-pass, high-pass, band-pass, dual-stage, and thru modes) driven by a dedicated filter envelope, velocity sensitivity, and key tracking.
4. **Amplitude & stereo placement** — multi-stage amplitude envelope (attack, decay 1, decay 2, release) with velocity curves, key-level scaling, and per-element level and pan.
5. **Modulation** — per-element LFOs, a shared part LFO, and real-time performance controllers (assignable knobs, cutoff, resonance, envelope offsets, and standard MIDI controllers).

## Models & customization

Oscairn Sampler includes the built-in **Oscairn** model (`org.oscairn.sampler.oscairn`), which works out of the box with no extra downloads.

Through Oscairn's managed model packages (RFC 0052, stored under `Items/org.oscairn.sampler.model/`), you can install additional calibration models — or create your own JSON model file — to adjust output gain and polarity, envelope floors and time scaling, filter cutoff/resonance scaling, LFO rates, and portamento response to match specific hardware workstations or custom voicings.

## Further reading

- [Parameters reference](parameters.md) — real-time CLAP parameters and performance controls.
- [Sound parameters](sound-parameters.md) — per-element and per-part sound parameters.
- [Models](models.md) — how sampler models work and how to install or author your own.
- [Repository README](../README.md) — building from source and developer documentation.
