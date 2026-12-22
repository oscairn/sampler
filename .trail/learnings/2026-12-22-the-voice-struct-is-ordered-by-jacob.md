---
title: "The voice struct is ordered by cache line, and a voice can be over without being released"
author: Jacob
date: 2026-12-22
branch: p5-opus-sampler-bench
id: l-7e0b3de5
scope: repo
status: active
src: agent
touches:
  - crates/sample-voice/src/control.rs
  - docs/cost.md
  - tools/cost/cache-baseline.txt
  - crates/sample-voice/src/pool.rs
---

## Decided
The voice's fields are in a declared order (every pass's fields in the first 64 bytes, then a moving voice's control step, then modulation and events), because past 16 voices each line a pass reads is a first-level miss a voice a piece. Leaving the order to the compiler cost 16 % more misses than the C++ engine at 64 voices; ordered, it is 30 % under it.
A voice's amplitude envelope advances through one method that also marks the voice as over.
In the code: `Voice` and `Voice::advance_amp` in crates/sample-voice/src/pool.rs, `reap_voice` in engine.rs, figures in docs/cost.md.

## Tried and ruled out
Letting the reap skip every voice that is neither releasing nor out of source: a held note that decays to level 0 is over without either, and stayed for ever. Marking it only in the control step was not enough: a choke or a key-up also advances the envelope, and the voice then ended up to a piece late. The unit tests saw neither; 650 random scripts compared bit for bit before and after did.

## Watch out
On a Mac the gain is about 1 % of wall time (its first-level cache holds everything): judge layout changes by the cache gate, not by a Mac's clock.
Random scripts against the C++ engine: its `kill` leaves one of a note's voices behind (it walks a list it shortens), so after installing a sound again the two differ. That is not a port bug.
