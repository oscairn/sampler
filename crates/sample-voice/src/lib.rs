// SPDX-License-Identifier: AGPL-3.0-or-later
//! A sample instrument's per-layer voice engine, with no dependency on a plugin API, the OS, threads or files.
//!
//! - [`sound`], [`text`], [`params`]: a sound (sound format v1, docs/sound-format.md): a region table over element
//!   parameter sets in the reference's raw units.
//! - [`laws`], [`measured`], [`boxes`], [`lfo`], [`eq`]: the reference's measured laws, applied to them; what they do not
//!   cover is reported by [`coverage::gaps`], never approximated in silence (docs/coverage.md).
//! - [`compiled`]: a sound bound to its regions' audio.
//! - [`engine`]: notes, controllers and rendering. A layer's plan (channels, filter) picks its pool and its kernel.
//!
//! [`Engine::new`] allocates everything the engine needs; no other call on it does, and a sound it lets go of is handed
//! back to the caller ([`Engine::install`]).
#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod boxes;
pub mod compiled;
mod control;
pub mod coverage;
mod curves;
mod denormals;
pub mod engine;
mod envelope;
pub mod eq;
mod filter;
mod kernels;
pub mod laws;
pub mod lfo;
pub mod measured;
pub mod model;
mod note;
pub mod osc;
mod pan_draw;
pub mod params;
pub mod plan;
mod pool;
pub mod sound;
mod tables;
pub mod text;
pub mod zen;

pub use compiled::Compiled;
pub use control::{PartOffset, CONTROLS};
pub use engine::{Counters, Engine, VoiceOutput, VoiceState};
pub use kernels::Buses;
pub use model::{KnotTable, Model};
pub use osc::OscType;
pub use oscairn_sample_playback as playback;
pub use plan::{Filter, Interpolation, Plan};
pub use sound::SoundData;
pub use zen::PairStructure;

/// The caller's voice slots (notes); a note plays every region it hits.
pub const MAX_VOICES: usize = 64;
/// Sound slots.
pub const MAX_SOUNDS: usize = 8;
/// Regions a note may start.
pub const MAX_LAYERS: usize = 40;
/// Element voices of one plan.
pub const POOL_VOICES: usize = 128;
/// Frames between control steps, from each block's start.
pub const SUB: usize = 16;
/// Output buses: 0-2 the caller's musical ports (Main, Insert A, Insert B), 3-10 shared context buses 1-8, 11-12 ring-out ([`Engine::route`]).
pub const OUTPUTS: usize = 13;
/// The elements with a level of their own ([`Engine::set_element_offset`]).
pub const ELEMENT_LEVELS: usize = 32;
