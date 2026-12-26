---
title: "A slow decay is never slower than 0.57 dB a second, and a piano's longer ring also came from playing flat"
author: Jacob
date: 2026-12-26
branch: fix/ep-decay-vs-esp
cost: { minutes: 33, tokens: 312452 }
id: l-66bee3e6
scope: repo
status: active
src: agent
touches:
  - docs/acceptance.md
---

## Decided
A decay's slope is rounded to the reference's steps (eight an octave) and never goes below 0.57 dB a second; decay 2 to level 0 plays one step faster. An electric piano whose first decay covers 0.4 dB therefore reaches its second one after 0.7 s.

In the code: `laws::decay_slope`, used by `AmpEnvelope::decay`; test `decay_slopes`; docs/acceptance.md (aa).

Why: 76 takes of a steady tone on the reference fall on these steps within 0.5 %. The decay table was right; only the time over short distances was wrong.

## Tried and ruled out
- A wrong decay table or time key follow: both match the reference on full-scale decays.
- The samples or their loops: with a flat envelope and the right pitch the piano fades as the reference.

## Watch out
- The converted piano also played 337 cents flat, so its samples ran slower and rang longer. A bipolar box on a running motion sequence lane pulls the pitch down when no host sends the lane. That is not fixed here. Check the pitch before comparing any decay.
- Eight of the twelve replay scripts now hold this engine's output, not the C++ engine's.
- Decay 1 ends one 0.375 dB step low on the reference; the engine does not copy that yet.
