// SPDX-License-Identifier: AGPL-3.0-or-later
//! Oscairn Sampler, the CLAP plugin around the sample engine: sound contexts, notes, parameters, states, sample assets
//! and the voice budget. The sound itself is made by `oscairn-sample-voice`; what it plays is loaded and streamed by
//! `oscairn-sample-io`.
//!
//! - [`plugin`]: an instance: what each thread owns, and what they hand each other.
//! - [`notes`]: the audio thread's work: a block, its events, and the notes.
//! - [`budget`]: the order notes are given up in.
//! - [`params`], [`state`], [`sound`], [`models`]: the parameters, the text of states, the sounds built from it, the
//!   engine models.
//! - [`host`], [`ffi`]: what the plugin asks of the host, and what it offers it.
pub mod budget;
pub mod ffi;
pub mod host;
pub mod models;
pub mod notes;
pub mod params;
pub mod plugin;
pub mod sound;
pub mod state;
pub mod swap;

/// Notes at once.
pub const VOICES: usize = oscairn_sample_voice::MAX_VOICES;
/// Sound contexts; the first is the default sound.
pub const CONTEXTS: usize = oscairn_sample_voice::MAX_SOUNDS;
/// CLAP stereo output ports: Main, To Insert A, and To Insert B.
pub const PORTS: usize = 3;
/// Shared context output buses (`oscairn.sound-snapshots/draft-5`), 1-based (`1..=CONTEXT_BUSES`).
pub const CONTEXT_BUSES: usize = CONTEXTS;
