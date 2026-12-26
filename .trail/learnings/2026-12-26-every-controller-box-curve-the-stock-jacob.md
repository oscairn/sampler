---
title: Every controller box curve the stock sampled parts use is measured; the next ones can be read the same way in an hour
author: Jacob
date: 2026-12-26
branch: feat/measure-remaining-box-curves
cost: { minutes: 38, tokens: 184704 }
id: l-e4b80dae
scope: repo
status: active
src: agent
touches:
  - crates/sample-voice/src/curves.rs
---

## Decided
Only the curves stock sampled parts use were added, not every setting of every type: a sound of the user's own on another one still has that box reported and left out.

Curves are read on an FM sound (one sine, a box on the pitch), not a sampled one, as the shapes are the same in every engine and a sine's pitch reads to a third of a curve step. Each is taken twice, with a known curve or two in the same run as a check.

In the code: `CURVES` in crates/sample-voice/src/curves.rs, in order of type, parameter 1, parameter 2; the points tested are in `parameter_2_curves`.

## Watch out
- The stock count also moves with the converter: 22 more parts became fully covered when it began to pass rotary boxes to the rotary effect. Count before and after with the same converter.
- The analog parts use four curves this table does not have: 3/0/1, 4/6/3, 4/9/4 and 7/5/4 (type/parameter 1/parameter 2). They were measured in the same run but no sampled part uses them.
- User-bank curves are not in the sound at all, so they cannot be added to the table.
