---
title: "One second-order allpass is enough for the filters at every host rate, and a cut note leaves a tail instead of fading on"
author: Jacob
date: 2026-12-24
branch: fix/fable-p0-5-rates-and-steal-fade
cost: { minutes: 33, tokens: 230590 }
id: l-2b31c00b
scope: repo
status: active
src: agent
touches:
  - crates/sample-voice/src/filter.rs
  - crates/sample-voice/src/engine.rs
  - crates/sample-voice/src/kernels.rs
  - crates/sampler-clap/src/notes.rs
---

## Decided
Above 44.1 kHz every host rate uses the same single second-order allpass in place of the reference's unit delay, whole multiples and rates past three times the reference included. A note cut for a new one is freed at once and leaves a 16-frame fade of what its filter would have put out next.

In the code: `FilterRate::new` in crates/sample-voice/src/filter.rs; `Engine::cut`, `Engine::leave_tail` in engine.rs, `next_frame` in kernels.rs.

Why: computed against the 44.1 kHz low-pass over cutoffs 20 to 7290 Hz up to 18 kHz, the largest level error is 0.15 dB at 48 kHz, 0.03 at 96, 0 at 88.2 (the allpass is then exactly two samples), 0.17 at 176.4 and 0.18 at 192.

## Tried and ruled out
- Whole delays plus an allpass past three times the reference: more filter state, to gain at most 0.18 dB.
- Letting the cut note's voices fade on without their slot: they keep their streams for those frames, and 64 notes of two streamed layers hold all 128, so the new note would lose layers.
- Fading the source's last level without the filter (what a full pool's steal did): under a closed low-pass the fade itself is the click.

## Watch out
- One recorded replay script at 88.2 kHz (1013) is this engine's output now, not the C++ engine's.
- In a plugin test, silent notes go before a released loud one once they are 50 ms old, and keys far above the root outrun their streams in long blocks and are shed.
