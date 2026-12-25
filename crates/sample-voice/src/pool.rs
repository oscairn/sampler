// SPDX-License-Identifier: AGPL-3.0-or-later
//! The element voices of one plan: per-sample state as structure of arrays, read four voices a lane, and each voice's
//! scalar side (the control step's envelopes and the way through its sample).
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::{Index, IndexMut};

use crate::boxes::LIVE_DESTS;
use crate::envelope::{AmpEnvelope, CentsEnvelope, Chain, Stage};
use crate::filter::Section;
use crate::model::Model;
use crate::plan::{Plan, POOLS};
use crate::POOL_VOICES;
use oscairn_sample_playback::simd::{Vf, W};
use oscairn_sample_playback::{Heads, Reader, Streams};

/// The first voice of a lane: a multiple of `W` below [`POOL_VOICES`].
#[derive(Clone, Copy)]
pub(crate) struct Lane(usize);

impl Lane {
    /// The lanes that hold `voices` voices.
    #[inline(always)]
    pub fn of(voices: usize) -> impl Iterator<Item = Lane> {
        (0..voices.min(POOL_VOICES)).step_by(W).map(Lane)
    }
    /// The lane voice `i` is in.
    pub fn with(i: usize) -> Lane {
        Lane(i / W * W)
    }
    #[inline(always)]
    pub fn first(self) -> usize {
        self.0
    }
}

/// One value a voice.
#[derive(Clone)]
#[repr(C, align(64))]
pub(crate) struct Row([f32; POOL_VOICES]);

impl Row {
    #[inline(always)]
    pub fn load(&self, l: Lane) -> Vf {
        const { assert!(POOL_VOICES.is_multiple_of(W)) };
        // SAFETY: a lane lies in the array
        unsafe { Vf::load(self.0.as_ptr().add(l.0)) }
    }
    #[inline(always)]
    pub fn store(&mut self, l: Lane, x: Vf) {
        // SAFETY: a lane lies in the array
        unsafe { x.store(self.0.as_mut_ptr().add(l.0)) }
    }
}
impl Index<usize> for Row {
    type Output = f32;
    #[inline(always)]
    fn index(&self, i: usize) -> &f32 {
        &self.0[i]
    }
}
impl IndexMut<usize> for Row {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        &mut self.0[i]
    }
}

macro_rules! each_coefficient {
    ($do:ident) => {
        $do!(inv, ci, ki, kf, k, kfg, c1, c2, c1m, c2m)
    };
}

impl Section<Row> {
    #[inline(always)]
    pub fn load(&self, l: Lane) -> Section<Vf> {
        macro_rules! load { ($($c:ident),*) => { Section { $($c: self.$c.load(l)),* } }; }
        each_coefficient!(load)
    }
    #[inline(always)]
    pub fn store(&mut self, l: Lane, s: &Section<Vf>) {
        macro_rules! store { ($($c:ident),*) => {{ $(self.$c.store(l, s.$c);)* }}; }
        each_coefficient!(store);
    }
    pub fn set(&mut self, i: usize, s: &Section<f32>) {
        macro_rules! set { ($($c:ident),*) => {{ $(self.$c[i] = s.$c;)* }}; }
        each_coefficient!(set);
    }
}

/// The per-sample state.
#[repr(C)]
pub(crate) struct Rows {
    /// The amplitude envelope, per sample: g = min(max(g m + a, lo), hi).
    pub g: Row,
    pub m: Row,
    pub a: Row,
    pub lo: Row,
    pub hi: Row,
    /// The output gains, left and right (level, pan, volume, LFO), and their ramps.
    pub gain: [Row; 2],
    pub gain_ramp: [Row; 2],
    /// The filter cutoff in cents from 440 Hz: without the envelope (key follow, velocity in), and the envelope's.
    pub cutoff: Row,
    pub envelope_cents: Row,
    /// Cents the first section sits above the cutoff (type 10: the second as far below).
    pub offset: Row,
    /// The cents from 440 Hz the sections rise to at most.
    pub top: Row,
    /// The resonance's damping, before the limit.
    pub damping: Row,
    pub sections: [Section<Row>; 2],
    /// [section][channel][delay]
    pub state: [[[Row; 4]; 2]; 2],
    /// The element EQ: b0, b1, b2, a1, a2 (identity when it is flat), and its states [channel][delay].
    pub eq: [Row; 5],
    pub eq_state: [[Row; 2]; 2],
}

const ROWS: usize = core::mem::size_of::<Rows>() / core::mem::size_of::<Row>();

impl Rows {
    fn all(&mut self) -> &mut [Row; ROWS] {
        // SAFETY: `Rows` is nothing but `ROWS` rows, one after another (repr(C), one alignment)
        unsafe { &mut *core::ptr::from_mut(self).cast() }
    }
    /// Voice `i` silent, its filter finite.
    pub fn clear(&mut self, i: usize) {
        self.all().iter_mut().for_each(|r| r[i] = 0.0);
        self.damping[i] = 2.0;
        self.eq[0][i] = 1.0;
    }
    fn copy(&mut self, to: usize, from: usize) {
        self.all().iter_mut().for_each(|r| r[to] = r[from]);
    }
    #[inline]
    pub fn set_chain(&mut self, i: usize, c: &Chain) {
        self.g[i] = c.g;
        self.m[i] = c.m;
        self.a[i] = c.a;
        self.lo[i] = c.lo;
        self.hi[i] = c.hi;
    }
}

/// What the control step keeps of a voice. Laid out by use, a 64-byte line at a time: 64 voices pass through a 32 KB
/// cache several times a piece, so what every pass reads shares the first line, and what a moving voice's control step
/// reads the next ones (docs/cost.md).
#[repr(C, align(64))]
pub(crate) struct Voice {
    // ---- every pass ----
    pub reader: Reader,
    /// Control steps change nothing until an event makes it dirty.
    pub steady: bool,
    pub dirty: bool,
    /// Not yet through a control step.
    pub fresh: bool,
    pub filter_moves: bool,
    /// The element EQ shapes the sound.
    pub eq: bool,
    pub bus: u8,
    pub releasing: bool,
    /// `reap` looks at it though it neither releases nor ran out: `release_at` waits, or it decayed to nothing.
    pub ends: bool,
    // ---- a moving voice's control step ----
    pub amp: AmpEnvelope,
    /// A key-off element: the engine clock its release starts at.
    pub release_at: Option<i64>,
    pub filter_envelope: CentsEnvelope,
    pub pitch_envelope: CentsEnvelope,
    /// The constant gain: velocity, element and region level, filter gain, staging.
    pub level: f32,
    pub volume: f32,
    /// The pan's gains.
    pub pan: [f32; 2],
    /// Portamento: cents the pitch starts from the note's at the voice's start (0: no glide), cents a tick moves them.
    pub glide: f32,
    pub glide_step: f32,
    /// The filter envelope's cents the coefficients were designed for, and the pitch cents the step was set for.
    pub designed_cents: f32,
    pub set_pitch: f32,
    /// Released: the envelope level under which its output stays below -96 dBFS.
    pub quiet: f32,
    /// The slot's layer id.
    pub id: u16,
    pub slot: u8,
    pub sound: u8,
    pub channel: u8,
    pub element: u8,
    /// Boxes, element LFO ratios or the sound's offsets may move this voice (else control skips them).
    pub mods: bool,
    /// The model's output polarity.
    pub inverted: bool,
    /// Releasing under the pedal.
    pub pedal_release: bool,
    /// Shed or choked: it ends at its own fade's end, its filter's ring not faded out.
    pub cut: bool,
    /// Bit d: a slot on destination d ([`crate::lfo::Dest`]) reaches it.
    pub lfo_reach: u8,
    // ---- modulation and events ----
    /// The engine clock of its first sample.
    pub start: i64,
    /// Source frames per output frame at the region's pitch, no modulation.
    pub base_step: f64,
    /// The controller boxes' live destinations: the moved values' bases (raw) and the steps they move by now.
    pub base: [i32; LIVE_DESTS],
    pub moved: [i32; LIVE_DESTS],
    /// For each of the sound's part LFO slots that reach the element, its depth ratio (it scales a slot on the cutoff,
    /// the level, the resonance or the element LFO's speed).
    pub lfo_ratios: [Option<f32>; 3],
    /// A half damper element's release index with the pedal down.
    pub half_damper: Option<i32>,
    /// The mod wheel's element LFO ratios, pitch and amplitude (0: none).
    pub elfo_ratios: [f32; 2],
    /// The element LFO's phase in cycles, integrated while its speed is modulated.
    pub elfo_phase: f32,
    /// The constant gain without the element's level.
    pub level_rest: f32,
    /// The pan before the part LFO (raw).
    pub pan_raw: i32,
    /// The release index, time shifts in.
    pub release_base: i32,
    /// The cutoff's key and velocity cents; the high-pass's key cents.
    pub key_cents: f32,
    pub high_cents: f32,
}

// the lines above, on the 64-bit devices they are laid out for
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::offset_of!(Voice, amp) == 64);
    assert!(core::mem::offset_of!(Voice, filter_envelope) == 192);
    assert!(core::mem::offset_of!(Voice, start) == 384);
    assert!(size_of::<Voice>() == 512);
};

impl Voice {
    /// Brings the amplitude envelope to include sample `to`. The one way to it: a voice may be over here, unreleased.
    #[inline]
    pub fn advance_amp(&mut self, to: i64, rate: f64, model: &Model) {
        self.amp.advance(to, rate, model);
        self.ends |= self.amp.stage == Stage::Done;
    }
    /// The order voices are given up in, the lowest first.
    pub fn loudness(&self, g: f32) -> f32 {
        g * self.level * self.volume
    }
}

pub(crate) struct Pool {
    pub plan: Plan,
    /// The voices that sound: the first rows.
    pub voices: Vec<Voice>,
    pub rows: Box<Rows>,
    pub heads: Box<Heads<POOL_VOICES>>,
}

impl Pool {
    fn new(plan: Plan) -> Self {
        // SAFETY: all-zero bytes are a valid `Rows` (nothing but floats)
        let mut rows: Box<Rows> = unsafe { Box::new_zeroed().assume_init() };
        (0..POOL_VOICES).for_each(|i| rows.clear(i));
        Self { plan, voices: Vec::with_capacity(POOL_VOICES), rows, heads: Box::default() }
    }
    pub fn full(&self) -> bool {
        self.voices.len() == POOL_VOICES
    }
    pub fn find(&self, id: u16) -> Option<usize> {
        self.voices.iter().position(|v| v.id == id)
    }
}

/// Every plan's pool, and which of them have voices.
pub(crate) struct Pools {
    pools: Vec<Pool>,
    /// Bit k: pool k has voices.
    active: u64,
}

impl Index<usize> for Pools {
    type Output = Pool;
    #[inline(always)]
    fn index(&self, k: usize) -> &Pool {
        &self.pools[k]
    }
}
impl IndexMut<usize> for Pools {
    #[inline(always)]
    fn index_mut(&mut self, k: usize) -> &mut Pool {
        &mut self.pools[k]
    }
}

impl Default for Pools {
    fn default() -> Self {
        const { assert!(POOLS <= 64) };
        Self { pools: (0..POOLS).map(|k| Pool::new(Plan::of_pool(k))).collect(), active: 0 }
    }
}

impl Pools {
    /// Bytes they hold on the heap.
    pub const BYTES: usize = POOLS
        * (size_of::<Pool>() + POOL_VOICES * size_of::<Voice>() + size_of::<Rows>() + size_of::<Heads<POOL_VOICES>>());

    #[inline(always)]
    pub fn silent(&self) -> bool {
        self.active == 0
    }
    /// The indices of the pools with voices now.
    #[inline(always)]
    pub fn active(&self) -> impl Iterator<Item = usize> {
        let mut left = self.active;
        core::iter::from_fn(move || {
            let k = left.trailing_zeros() as usize;
            left &= left.wrapping_sub(1);
            (k < 64).then_some(k)
        })
    }
    pub fn iter(&self) -> core::slice::Iter<'_, Pool> {
        self.pools.iter()
    }
    pub fn each_voice(&mut self, mut f: impl FnMut(&mut Voice)) {
        for k in self.active() {
            self.pools[k].voices.iter_mut().for_each(&mut f);
        }
    }
    /// Adds a voice to pool `k`, which has room; its index. Its row is clear.
    pub fn add(&mut self, k: usize, v: Voice) -> usize {
        let p = &mut self.pools[k];
        let i = p.voices.len();
        debug_assert!(i < POOL_VOICES);
        p.voices.push(v);
        p.heads.start(i);
        self.active |= 1 << k;
        i
    }
    /// Ends voice `i` of pool `k` now; the pool's last voice takes its place.
    pub fn free(&mut self, k: usize, i: usize, streams: &mut Streams) {
        let p = &mut self.pools[k];
        p.voices[i].reader.stop(streams);
        p.voices.swap_remove(i);
        let last = p.voices.len();
        if i != last {
            p.rows.copy(i, last);
            p.heads.copy(i, last);
        }
        // the vacated row renders silence through finite coefficients
        p.rows.clear(last);
        if last == 0 {
            self.active &= !(1 << k);
        }
    }
}
