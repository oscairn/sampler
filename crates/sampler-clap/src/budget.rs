// SPDX-License-Identifier: AGPL-3.0-or-later
//! The order voices are given up in, and what is reported of them, by oscairn.voice-budget draft 2 (voice-budget.h and
//! voice-budget-plugin.hpp in oscairn-clap). A unit here is a note, which the engine gives up only whole. Audio thread,
//! no allocation.
use oscairn_clap_sys::{
    oscairn_voice_budget_context as ContextLimits, oscairn_voice_budget_importance as ImportanceList,
    oscairn_voice_budget_least as Least, OSCAIRN_VOICE_BUDGET_LEGATO, OSCAIRN_VOICE_BUDGET_MAX_CONTEXTS,
    OSCAIRN_VOICE_BUDGET_MONO, OSCAIRN_VOICE_BUDGET_SELECTED as SELECTED, OSCAIRN_VOICE_BUDGET_STRUCK,
};

use crate::{CONTEXTS, VOICES};

const MOST_CONTEXTS: usize = OSCAIRN_VOICE_BUDGET_MAX_CONTEXTS as usize;
/// Notes listed for a context.
const LISTED: usize = 16;

/// The host's settings, as it last gave them.
#[derive(Default)]
pub struct Limits {
    /// Voices for the instance, 0: as many as the pool holds.
    pub limit: u32,
    contexts: [ContextLimits; MOST_CONTEXTS],
    count: usize,
}

impl Limits {
    pub fn set(&mut self, limit: u32, list: &[ContextLimits]) {
        self.limit = limit;
        self.count = list.len().min(MOST_CONTEXTS);
        self.contexts[..self.count].copy_from_slice(&list[..self.count]);
    }
    /// A context's settings: its own entry; else, when a channel selects it, the entry for the selected ones; else none.
    pub fn of(&self, id: u32, selected: bool) -> ContextLimits {
        let list = &self.contexts[..self.count];
        let own = list.iter().find(|c| c.context == id && id != SELECTED);
        let own = own.or_else(|| list.iter().rfind(|c| selected && c.context == SELECTED));
        own.copied().unwrap_or(ContextLimits { context: id, ..Default::default() })
    }
}

/// A note struck this recently is not judged by its level, and goes last in its tier.
const STRUCK_MS: f64 = 50.0;
/// Below this at the plugin's output a note counts as released.
const INAUDIBLE_DB: f32 = -60.0;
/// A note counts this much quieter for each second of its age, up to so many.
const AGED_DB_PER_SECOND: f64 = 1.0;
const AGED_SECONDS_MOST: f64 = 10.0;

const RELEASED: u8 = 0;
const PEDALED: u8 = 1;
const KEY_HELD: u8 = 2;

/// A note as the order sees it.
#[derive(Clone, Copy, Default)]
pub struct Candidate {
    pub context: u32,
    /// A channel selects its context.
    pub selected: bool,
    pub held: bool,
    /// Its key is up and a pedal holds it.
    pub pedaled: bool,
    /// Already fading out: giving it up frees nothing new.
    pub ending: bool,
    /// Its gain now at the plugin's output, linear.
    pub loudness: f64,
    /// A note-on serial, unique to each note a slot holds.
    pub serial: u64,
    /// Since its note-on; below 0 when unknown.
    pub age_ms: f64,
    /// The layers it runs.
    pub weight: f32,
}

/// The notes sounding, by slot.
pub type Candidates = [Option<Candidate>; VOICES];

/// A candidate with its key worked out: the smaller, the sooner it goes.
#[derive(Clone, Copy, Default)]
struct Ranked {
    c: Candidate,
    slot: usize,
    tier: u8,
    struck: bool,
    db: f32,
    audibility: f64,
}

impl Ranked {
    fn new(c: &Candidate, slot: usize) -> Self {
        let db = if c.loudness > 1e-6 { (20.0 * c.loudness.log10()).clamp(-120.0, 24.0) as f32 } else { -120.0 };
        let struck = (0.0..STRUCK_MS).contains(&c.age_ms);
        let tier = match () {
            _ if !struck && db < INAUDIBLE_DB => RELEASED,
            _ if c.held => KEY_HELD,
            _ if c.pedaled => PEDALED,
            _ => RELEASED,
        };
        let aged = (c.age_ms.max(0.0) / 1000.0 * AGED_DB_PER_SECOND).min(AGED_SECONDS_MOST * AGED_DB_PER_SECOND);
        Self { c: *c, slot, tier, struck, db, audibility: f64::from(db) - aged }
    }
    /// The key within one context.
    fn before(&self, o: &Self) -> bool {
        (self.tier, self.struck)
            .cmp(&(o.tier, o.struck))
            .then(self.audibility.total_cmp(&o.audibility))
            .then(self.c.serial.cmp(&o.c.serial))
            .is_lt()
    }
}

/// Each context's held notes, for its reserve.
struct HeldCount([(u32, u32); CONTEXTS]);

impl HeldCount {
    fn new(notes: &Candidates) -> Self {
        let mut held = Self([(SELECTED, 0); CONTEXTS]); // no context has that id
        for c in notes.iter().flatten().filter(|c| c.held && !c.ending) {
            if let Some(h) = held.0.iter_mut().find(|h| h.0 == c.context || h.0 == SELECTED) {
                *h = (c.context, h.1 + 1);
            }
        }
        held
    }
    fn of(&self, context: u32) -> u32 {
        self.0.iter().find(|h| h.0 == context).map_or(0, |h| h.1)
    }
    /// A note never given up for one in `incoming`: a mono sound's held key, and a context's reserve.
    fn keeps(&self, c: &Candidate, limits: &Limits, incoming: Option<u32>) -> bool {
        let own = limits.of(c.context, c.selected);
        let mono = u32::from(own.flags) & (OSCAIRN_VOICE_BUDGET_MONO | OSCAIRN_VOICE_BUDGET_LEGATO) != 0;
        c.held && (mono || (Some(c.context) != incoming && self.of(c.context) <= own.reserve))
    }
}

/// The slot of the note to give up for a new one in context `incoming`, from context `only` alone when given. `None`: no
/// note may go.
pub fn victim(notes: &Candidates, limits: &Limits, incoming: Option<u32>, only: Option<u32>) -> Option<usize> {
    let held = HeldCount::new(notes);
    let mut best: Option<(Ranked, (u8, bool, u8))> = None;
    for (slot, c) in notes.iter().enumerate() {
        let Some(c) = c.as_ref().filter(|c| !c.ending && only.is_none_or(|id| c.context == id)) else { continue };
        if held.keeps(c, limits, incoming) {
            continue;
        }
        let r = Ranked::new(c, slot);
        let other = incoming.is_some_and(|id| c.context != id);
        let key = (r.tier, other, limits.of(c.context, c.selected).priority);
        if best.as_ref().is_none_or(|(b, k)| key < *k || (key == *k && r.before(b))) {
            best = Some((r, key));
        }
    }
    best.map(|(r, _)| r.slot)
}

#[derive(Clone, Copy, Default)]
struct List {
    context: u32,
    selected: bool,
    voices: u16,
    weight: f32,
    count: usize,
    least: [Ranked; LISTED],
}

/// Each context's least important notes, in the order they would go with no note incoming: a context lowered by n gives
/// up the n it listed first.
#[derive(Default)]
pub struct Importance {
    lists: [List; CONTEXTS],
    count: usize,
}

impl Importance {
    /// Lists the notes as they are after a block.
    pub fn list(&mut self, notes: &Candidates, limits: &Limits) {
        self.count = 0;
        let held = HeldCount::new(notes);
        for (slot, c) in notes.iter().enumerate() {
            let Some(c) = c.as_ref().filter(|c| !c.ending) else { continue };
            let Some(k) = self.find(c) else { continue };
            let l = &mut self.lists[k];
            l.voices += 1;
            l.weight += if c.weight > 0.0 { c.weight } else { 1.0 };
            if !held.keeps(c, limits, None) {
                l.insert(Ranked::new(c, slot));
            }
        }
        // of the held notes a context lists only those beyond its reserve, the least important of them
        for l in &mut self.lists[..self.count] {
            let mut spare = held.of(l.context).saturating_sub(limits.of(l.context, l.selected).reserve);
            let all = l.least;
            let mut n = 0;
            for r in &all[..l.count] {
                if r.c.held {
                    if spare == 0 {
                        continue;
                    }
                    spare -= 1;
                }
                l.least[n] = *r;
                n += 1;
            }
            l.count = n;
        }
    }

    fn find(&mut self, c: &Candidate) -> Option<usize> {
        if let Some(k) = self.lists[..self.count].iter().position(|l| l.context == c.context) {
            return Some(k);
        }
        let l = self.lists.get_mut(self.count)?;
        *l = List { context: c.context, selected: c.selected, ..List::default() };
        self.count += 1;
        Some(self.count - 1)
    }

    /// The slot of the first note listed that still sounds there and may go now, from context `only` alone when given:
    /// a context's in its listed order, across contexts by the order.
    pub fn next(&self, notes: &Candidates, limits: &Limits, only: Option<u32>) -> Option<usize> {
        let held = HeldCount::new(notes);
        let mut best: Option<(&Ranked, (u8, u8))> = None;
        for l in self.lists[..self.count].iter().filter(|l| only.is_none_or(|id| l.context == id)) {
            let first = l.least[..l.count].iter().find(|r| {
                let same = |c: &&Candidate| !c.ending && c.serial == r.c.serial && c.context == r.c.context;
                notes[r.slot].as_ref().filter(same).is_some_and(|c| !held.keeps(c, limits, None))
            });
            let Some((r, now)) = first.and_then(|r| Some((r, notes[r.slot].as_ref()?))) else { continue };
            let key = (r.tier, limits.of(now.context, now.selected).priority);
            if best.is_none_or(|(b, k)| key < k || (key == k && r.before(b))) {
                best = Some((r, key));
            }
        }
        best.map(|(r, _)| r.slot)
    }

    /// Writes the lists out; how many.
    pub fn write(&self, out: &mut [ImportanceList]) -> u32 {
        let n = self.count.min(out.len());
        for (o, l) in out.iter_mut().zip(&self.lists[..n]) {
            *o = ImportanceList {
                context: l.context,
                voices: l.voices,
                count: l.count as u16,
                weight: l.weight,
                ..Default::default()
            };
            for (o, r) in o.least.iter_mut().zip(&l.least[..l.count]) {
                *o = Least {
                    tier: r.tier,
                    flags: if r.struck { OSCAIRN_VOICE_BUDGET_STRUCK as u8 } else { 0 },
                    age_ms: r.c.age_ms as u16, // unknown (below 0) is 0, the most 65535
                    level_db: r.db,
                    weight: if r.c.weight > 0.0 { r.c.weight } else { 1.0 },
                };
            }
        }
        n as u32
    }
}

impl List {
    fn insert(&mut self, r: Ranked) {
        let sooner = |o: &Ranked| o.before(&r);
        let at = self.least[..self.count].iter().take_while(|o| sooner(o)).count();
        if at == LISTED {
            return;
        }
        self.count = (self.count + 1).min(LISTED);
        self.least.copy_within(at..self.count - 1, at + 1);
        self.least[at] = r;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(context: u32, held: bool, loudness: f64, serial: u64) -> Option<Candidate> {
        Some(Candidate {
            context,
            selected: true,
            held,
            loudness,
            serial,
            age_ms: 1000.0,
            weight: 1.0,
            ..Candidate::default()
        })
    }

    #[test]
    fn released_then_quiet_then_old() {
        let mut notes: Candidates = [None; VOICES];
        let limits = Limits::default();
        assert_eq!(victim(&notes, &limits, None, None), None);
        notes[3] = note(1, true, 0.5, 1);
        notes[4] = note(1, true, 0.1, 2);
        notes[5] = note(1, true, 0.1, 3);
        assert_eq!(victim(&notes, &limits, None, None), Some(4));
        notes[6] = note(1, false, 1.0, 4);
        assert_eq!(victim(&notes, &limits, None, None), Some(6));
        assert_eq!(victim(&notes, &limits, None, Some(2)), None);
    }

    #[test]
    fn a_reserve_is_kept_and_the_list_is_followed() {
        let mut notes: Candidates = [None; VOICES];
        for k in 0..5 {
            notes[k] = note(7, true, 0.1 * (k + 1) as f64, k as u64);
        }
        let mut limits = Limits::default();
        limits.set(0, &[ContextLimits { context: 7, reserve: 3, ..Default::default() }]);
        let mut report = Importance::default();
        report.list(&notes, &limits);
        let mut out = [ImportanceList::default(); 2];
        assert_eq!(report.write(&mut out), 1);
        assert_eq!((out[0].voices, out[0].count), (5, 2));
        // the levels turn round after the list was made: its order holds
        for (k, n) in notes.iter_mut().take(5).enumerate() {
            n.as_mut().unwrap().loudness = 1.0 - 0.1 * k as f64;
        }
        assert_eq!(report.next(&notes, &limits, None), Some(0));
        notes[0] = None;
        assert_eq!(report.next(&notes, &limits, None), Some(1));
        notes[1] = None; // the reserve is reached
        assert_eq!(report.next(&notes, &limits, None).or_else(|| victim(&notes, &limits, None, None)), None);
    }
}
