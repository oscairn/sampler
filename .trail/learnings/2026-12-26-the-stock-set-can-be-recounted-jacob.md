---
title: "The stock set can be recounted in seconds without a full conversion, and what is left on part LFO and box destinations is the host's"
author: Jacob
date: 2026-12-26
branch: feat/86-87-89-mod-coverage
cost: { minutes: 15, tokens: 204575 }
id: l-20e24d60
scope: repo
status: active
src: agent
touches:
  - crates/sample-voice/tests/core/coverage.rs
  - docs/plan.md
---

## Decided
Count stock coverage by giving each part to the converter's sound builder and its text form straight to the engine's coverage report, without packing samples. All 3631 Performances take under 10 seconds; the converter's full run is slow and an earlier recount was abandoned for it.

Part LFO slots on insertion effects and controller boxes on rotary effect parameters stay reported although the engine will never play them: the converter relies on the report.

In the code: the converter's `pcm.build` with the current plugin version, `pcm.text`, then `pcbench coverage`; the count is in docs/plan.md, "Count at 0.13.6".

## Tried and ruled out
- Writing the sounds as format 0 with short sample names: every drum kit is refused, as a kit needs format 1. Made-up `sample:` ids of 64 hex digits work, since the report reads no audio.
- Counting from a converted library: its sounds always pass, as the converter removes each gap before it writes them.

## Watch out
- Add the Performance's own offsets to the part's (both of the converter's offset tables), or a clamped part cutoff is missed.
- Drop elements past the 8th when the part's Extended Element Switch is off, as the converter does before it builds.
- A box on a part LFO slot's depth (57-59) makes that slot count as moving, so a slot left at its default destination is then reported as the host's.
