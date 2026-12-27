//! The Redline world: every hot column, the synthetic world generator used by the Scale Lab,
//! and canonical state encoding (contract D7).

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Micro, div_round, mul_q32};
use dzygar_world::{CanonicalState, Slots};

use crate::arenas::{CountryArena, DueRow, FrontArena, InfluenceArena, StateArena};
use crate::ids::{CountryKind, EdgeKind, FrontKind, StateKind};

/// Reserved world-generation purpose tag (not used inside ticks).
pub const PURP_WORLDGEN: u16 = 0;

/// How many stagger buckets the influence drift index uses (days 1..=28).
pub const STAGGER_BUCKETS: usize = 28;

/// Every hot table of the simulation. Owned by the worker; never sent to the UI thread.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub countries: CountryArena,
    pub states: StateArena,
    pub fronts: FrontArena,
    pub influence: InfluenceArena,
    /// Derived index: edge slots bucketed by `slot % 28` (day-of-month staggered drift).
    pub influence_buckets: Vec<Vec<u32>>,
    pub country_slots: Slots,
    pub state_slots: Slots,
    pub front_slots: Slots,
    pub edge_slots: Slots,
    /// Live due rows, sorted by `(due_tick, event_id, country)`; `due_head` rows are consumed.
    pub due_rows: Vec<DueRow>,
    pub due_head: usize,
    /// Dormant card catalog size. The catalog itself lives in the static history pack and is
    /// never iterated on a tick (paper §07, exit criterion "50k dormant cards < 50 µs/day").
    pub dormant_cards: u32,
}

/// Entity counts for one Scale-Lab rung (Appendix C).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Counts {
    pub nations: u32,
    pub states: u32,
    pub fronts: u32,
    pub event_cards: u32,
    pub influence_edges: u32,
}

/// Scale-Lab rungs (Appendix C).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Rung {
    S,
    M,
    L,
    XL,
    E,
}

impl Rung {
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_uppercase().as_str() {
            "S" => Some(Self::S),
            "M" => Some(Self::M),
            "L" => Some(Self::L),
            "XL" => Some(Self::XL),
            "E" => Some(Self::E),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::S => "S",
            Self::M => "M",
            Self::L => "L",
            Self::XL => "XL",
            Self::E => "E",
        }
    }

    /// `None` for the raw entity-micro rung E (no world).
    pub const fn counts(self) -> Option<Counts> {
        match self {
            Self::S => Some(Counts {
                nations: 193,
                states: 1_268,
                fronts: 96,
                event_cards: 50_000,
                influence_edges: 4_632,
            }),
            Self::M => Some(Counts {
                nations: 2_000,
                states: 12_000,
                fronts: 1_000,
                event_cards: 500_000,
                influence_edges: 50_000,
            }),
            Self::L => Some(Counts {
                nations: 20_000,
                states: 120_000,
                fronts: 10_000,
                event_cards: 5_000_000,
                influence_edges: 500_000,
            }),
            Self::XL => Some(Counts {
                nations: 100_000,
                states: 1_000_000,
                fronts: 50_000,
                event_cards: 25_000_000,
                influence_edges: 2_000_000,
            }),
            Self::E => None,
        }
    }
}

/// Deterministic generator value in `0..bound` for `(seed, row, field)`.
#[inline]
fn val(seed: u64, row: u32, field: u32, bound: u64) -> u64 {
    substream(seed, row as u64, field, PURP_WORLDGEN).next_below(bound)
}

/// Number of synthetic live due rows scheduled by the world generator (one every 7 days for
/// 50 years). Dormant cards are *not* materialised.
pub const SYNTHETIC_DUE_ROWS: u32 = 2_609;

impl World {
    /// Build a deterministic synthetic world for a Scale-Lab rung.
    pub fn synthetic(counts: Counts, seed: u64) -> Self {
        assert!(
            counts.nations >= 2,
            "synthetic world needs at least two nations"
        );
        assert!(counts.states >= 1 && counts.fronts >= 1 && counts.event_cards >= 1);

        let mut w = Self {
            countries: CountryArena::with_capacity(counts.nations),
            states: StateArena::with_capacity(counts.states),
            fronts: FrontArena::with_capacity(counts.fronts),
            influence: InfluenceArena::with_capacity(counts.influence_edges),
            influence_buckets: vec![Vec::new(); STAGGER_BUCKETS],
            country_slots: Slots::with_capacity(counts.nations),
            state_slots: Slots::with_capacity(counts.states),
            front_slots: Slots::with_capacity(counts.fronts),
            edge_slots: Slots::with_capacity(counts.influence_edges),
            due_rows: Vec::with_capacity(SYNTHETIC_DUE_ROWS as usize),
            due_head: 0,
            dormant_cards: counts.event_cards,
        };

        for i in 0..counts.nations {
            let id = w.country_slots.alloc::<CountryKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let tag = [
                b'A' + (val(seed, i, 10, 26) as u8),
                b'A' + (val(seed, i, 11, 26) as u8),
                b'A' + (val(seed, i, 12, 26) as u8),
            ];
            let gdp_micro =
                100_000_000_000_000_000i64 + (val(seed, i, 1, 9_000_000) as i64) * 100_000_000_000;
            let gdp_cents = div_round(gdp_micro, 10_000);
            let debt_q = (((val(seed, i, 2, 7_000) + 2_000) as i64) << 32) / 10_000;
            let debt = Cents(mul_q32(gdp_cents, debt_q));
            let treasury = Cents(val(seed, i, 3, 10_000_000_000_000) as i64);
            let tax_corp = Bps(1_500 + val(seed, i, 4, 2_000) as i32);
            let tax_pop = Bps(1_000 + val(seed, i, 5, 3_500) as i32);
            let stability = Bps(3_000 + val(seed, i, 6, 5_000) as i32);
            let war_support = Bps(1_000 + val(seed, i, 7, 5_000) as i32);
            let pp = 100 + val(seed, i, 8, 400) as i32;
            let power_rank = val(seed, i, 9, 5) as u8;
            w.countries.push(
                tag,
                treasury,
                debt,
                Micro(gdp_micro),
                tax_corp,
                tax_pop,
                stability,
                war_support,
                pp,
                power_rank,
            );
            w.countries.dirty.set(i);
        }

        for i in 0..counts.states {
            let id = w.state_slots.alloc::<StateKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let owner = i % counts.nations;
            w.states.push(
                owner,
                owner,
                1_000 + val(seed, i, 20, 99_000) as i64,
                Bps(val(seed, i, 21, 10_001) as i32),
                Bps(val(seed, i, 22, 2_001) as i32),
                Bps(5_000 + val(seed, i, 23, 5_001) as i32),
                val(seed, i, 24, 5) as u8,
            );
        }

        for i in 0..counts.fronts {
            let id = w.front_slots.alloc::<FrontKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let a = i % counts.nations;
            let mut b = (i * 7 + 13) % counts.nations;
            if b == a {
                b = (b + 1) % counts.nations;
            }
            let raw_a = (a) & 0x00FF_FFFF; // generation 0 for every synthetic country
            let raw_b = (b) & 0x00FF_FFFF;
            w.fronts.push(
                raw_a,
                raw_b,
                3_000 + val(seed, i, 30, 6_000) as i32,
                3_000 + val(seed, i, 31, 6_000) as i32,
                Bps(6_000 + val(seed, i, 32, 4_001) as i32),
                Bps(6_000 + val(seed, i, 33, 4_001) as i32),
            );
        }

        for i in 0..counts.influence_edges {
            let id = w.edge_slots.alloc::<EdgeKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let owner = val(seed, i, 40, counts.nations as u64) as u32;
            let target =
                (owner + 1 + val(seed, i, 41, (counts.nations - 1) as u64) as u32) % counts.nations;
            w.influence.push(
                owner & 0x00FF_FFFF,
                target & 0x00FF_FFFF,
                Bps(10 + val(seed, i, 42, 1_490) as i32),
            );
        }
        w.rebuild_influence_buckets();

        for k in 0..SYNTHETIC_DUE_ROWS {
            w.due_rows.push(DueRow {
                due_tick: k as u64 * 7,
                event_id: k % counts.event_cards,
                country: (k % counts.nations) & 0x00FF_FFFF,
            });
        }
        debug_assert!(w.due_rows.windows(2).all(|p| p[0] <= p[1]));

        w
    }

    /// Rebuild the derived `slot % 28` buckets from live edge slots (called by the world
    /// generator and after snapshot decode; never part of the canonical hash).
    pub fn rebuild_influence_buckets(&mut self) {
        self.influence_buckets = vec![Vec::new(); STAGGER_BUCKETS];
        for slot in self.edge_slots.iter_alive() {
            self.influence_buckets[(slot as usize) % STAGGER_BUCKETS].push(slot);
        }
    }

    /// Live entity counts (for reports).
    pub fn live_counts(&self) -> Counts {
        Counts {
            nations: self.country_slots.alive_count(),
            states: self.state_slots.alive_count(),
            fronts: self.front_slots.alive_count(),
            event_cards: self.dormant_cards,
            influence_edges: self.edge_slots.alive_count(),
        }
    }

    /// Hot-state bytes estimate: every live column + slots + due rows + derived buckets.
    pub fn hot_bytes(&self) -> usize {
        let slots_bytes = |s: &Slots| {
            s.generations().len()
                + core::mem::size_of_val(s.alive_bits().words())
                + core::mem::size_of_val(s.free_stack())
        };
        let buckets: usize = self
            .influence_buckets
            .iter()
            .map(|b| b.capacity() * core::mem::size_of::<u32>())
            .sum();
        self.countries.heap_bytes()
            + self.states.heap_bytes()
            + self.fronts.heap_bytes()
            + self.influence.heap_bytes()
            + slots_bytes(&self.country_slots)
            + slots_bytes(&self.state_slots)
            + slots_bytes(&self.front_slots)
            + slots_bytes(&self.edge_slots)
            + self.due_rows.capacity() * core::mem::size_of::<DueRow>()
            + buckets
    }
}

impl CanonicalState for World {
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u32(self.dormant_cards);
        // Only the unconsumed suffix of the due table describes future behaviour.
        let head = self.due_head.min(self.due_rows.len());
        w.write_u64(head as u64);
        let remaining = &self.due_rows[head..];
        w.write_u64(remaining.len() as u64);
        for row in remaining {
            w.write_u64(row.due_tick);
            w.write_u32(row.event_id);
            w.write_u32(row.country);
        }
        self.country_slots.write_canonical(w);
        self.state_slots.write_canonical(w);
        self.front_slots.write_canonical(w);
        self.edge_slots.write_canonical(w);
        self.countries.write_canonical(w);
        self.states.write_canonical(w);
        self.fronts.write_canonical(w);
        self.influence.write_canonical(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_world_is_deterministic_and_has_rung_counts() {
        let counts = Rung::S.counts().unwrap();
        let a = World::synthetic(counts, 42);
        let b = World::synthetic(counts, 42);
        let c = World::synthetic(counts, 43);
        assert_eq!(a.live_counts(), counts);
        assert_eq!(dzygar_world::write_hash(&a), dzygar_world::write_hash(&b));
        assert_ne!(dzygar_world::write_hash(&a), dzygar_world::write_hash(&c));
        assert_eq!(a.due_rows.len(), SYNTHETIC_DUE_ROWS as usize);
        assert_eq!(
            a.influence_buckets.iter().map(Vec::len).sum::<usize>(),
            counts.influence_edges as usize
        );
    }

    #[test]
    fn world_hot_bytes_is_under_the_budget_for_rung_s() {
        let w = World::synthetic(Rung::S.counts().unwrap(), 42);
        let bytes = w.hot_bytes();
        assert!(
            bytes < 2 * 1024 * 1024,
            "hot world {bytes} bytes exceeds 2 MB"
        );
    }

    #[test]
    fn rung_ladder_matches_appendix_c() {
        assert_eq!(Rung::S.counts().unwrap().nations, 193);
        assert_eq!(Rung::M.counts().unwrap().states, 12_000);
        assert_eq!(Rung::L.counts().unwrap().fronts, 10_000);
        assert_eq!(Rung::XL.counts().unwrap().event_cards, 25_000_000);
        assert!(Rung::E.counts().is_none());
        assert_eq!(Rung::parse("xl"), Some(Rung::XL));
        assert_eq!(Rung::parse("?"), None);
    }
}
