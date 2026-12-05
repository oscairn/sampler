---
title: "Cache gate: the first level simulated fully associative, 4-way conflict misses not gated"
author: Jacob
date: 2026-12-05
branch: cache-gate-stable
id: l-9a6fd464
scope: repo
status: active
src: agent
touches:
  - tools/cost/cache.sh
  - tools/cost/cache-baseline.txt
  - docs/cost.md
---

## Decided
tools/cost/cache.sh check simulates the 32 KB first-level data cache fully associative (--D1=32768,512,64), LL as the device; the plain report keeps the device's 4-way cache. Baselines in cache-baseline.txt are from the fully associative run.

Why: for 1 and 8 voices nearly every 4-way D1 miss is a conflict miss set by where the stack and heap land against the 8 KB-aligned kSinc. One binary: mono-sinc-1 43.8 in the local ubuntu:24.04 arm64 container, 86.0 in CI; 31.5 to 50.9 with 2 to 4 KB more environment. Fully associative: 1.8 everywhere (= DLmr, the sample stream). A dummy function plus tables: unchanged. One volatile read per sample from a 1 MB stream: mono-sinc-1 9.8, fails.

## Tried and ruled out
- Aligning kSinc (PR 45) fixed only the code-size part; stack and heap still move with argv, environment and allocations.
- Raising the limit: the swing (43.8 to 150.9 seen) is larger than any useful slack.

## Watch out
- A non-volatile read from a never-written global array did not add data reads at -O3; inject regressions with volatile.
- The device's L1 is physically indexed, so its conflict misses vary with page mapping anyway.
