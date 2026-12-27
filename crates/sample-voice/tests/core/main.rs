// SPDX-License-Identifier: AGPL-3.0-or-later
//! The core's own tests, linked directly (no plugin): the sound format, the coverage report, the laws against the
//! fork's documented values, and voices rendered against independent computations of the fork's segment shapes, loops,
//! sample-accurate starts and the control grid.
// The C++ checks are written as !(a > b) so a NaN fails them; keep that form.
#![allow(clippy::neg_cmp_op_on_partial_ord)]
#[macro_use]
mod rig;

mod banks;
mod batch;
mod boxes;
mod coverage;
mod docs;
mod envelope;
mod filters;
mod format;
mod keysets;
mod kits;
mod laws;
mod levels;
mod lfo;
mod mods;
mod notes;
mod pitch;
mod streaming;
mod zencore;
