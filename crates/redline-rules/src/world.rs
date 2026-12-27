//! The Redline world: every hot column, the synthetic world generator used by the Scale Lab,
//! and canonical state encoding (contract D7).

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Micro, div_round, mul_q32};
use dzygar_world::{CanonicalState, Slots};

use crate::arenas::{CountryArena, CountryInit, DueRow, FrontArena, InfluenceArena, StateArena};
use crate::history::HistoryRuntime;
use crate::ids::{CountryKind, EdgeKind, FrontKind, StateKind};
use crate::occupation::OCC_DEFAULT_GARRISON_BPS;
use crate::sanctions::SanctionEdge;
use crate::supply::{SUPPLY_DEPOT_CAPACITY_BPS, StateNetwork};
use crate::un::UnProposal;
use crate::war::RESERVE_INITIAL;

/// Reserved world-generation purpose tag (not used inside ticks).
pub const PURP_WORLDGEN: u16 = 0;

/// How many stagger buckets the influence drift index uses (days 1..=28).
pub const STAGGER_BUCKETS: usize = 28;

/// One bloc record: 8-byte ASCII tag plus a 16-bit membership mask (bit `i` = nation slot `i`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlocRecord {
    pub tag: [u8; 8],
    pub member_mask: u16,
}

impl BlocRecord {
    #[inline]
    pub const fn has_member(&self, nation_slot: u16) -> bool {
        nation_slot < 16 && self.member_mask & (1 << nation_slot) != 0
    }
}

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
    /// Authored blocs (Phase 1 slice: 3). Empty for the synthetic Scale-Lab worlds.
    pub blocs: Vec<BlocRecord>,
    /// Timed reduce-autonomy expiries sorted by `(expiry_tick, country_slot)`; consumed from
    /// `autonomy_expiry_head` by the Events phase (no whole-country scans).
    pub autonomy_expiries: Vec<(u64, u32)>,
    pub autonomy_expiry_head: usize,
    // --- Phase 2 statecraft: global diplomacy state ----------------------------------------
    /// NATO-style program leader (country slot).
    pub nato_leader: u32,
    /// Active UN proposal (at most one world-wide) and UN bookkeeping.
    pub un: UnProposal,
    pub un_ga_members: u32,
    pub un_budget_rate_bps: i32,
    pub un_last_result_passed: u8,
    pub un_last_result_tick: u64,
    /// Static state adjacency + corridor rail levels (supply network topology).
    pub network: StateNetwork,
    /// Sorted list of state slots controlled by a foreign power (active occupation set).
    pub occupied_states: Vec<u32>,
    // --- Phase 2 statecraft: compiled history runtime --------------------------------------
    /// Global world tension in bps used by compiled `Cond::WorldTensionBetween`.
    pub world_tension_bps: Bps,
    /// Campaign mode selector: 0 Historical, 1 Dynamic (default), 2 Sandbox.
    pub campaign_mode: u8,
    /// Active compiled modifiers `(country slot, modifier id, days)` sorted.
    pub active_modifiers: Vec<(u32, u16, u16)>,
    /// Compiled history runtime state (cursors, timing wheel, signal dirty queue).
    pub history: HistoryRuntime,
    /// Sparse decision cooldowns `(country slot, decision id, until tick)` sorted.
    pub decision_cooldowns: Vec<(u32, u32, u64)>,
    /// Sparse active/expired sanction edges sorted by `(target, sender, kind)`.
    pub sanctions: Vec<SanctionEdge>,
    /// Derived index: country slots bucketed by `slot % 28` (staggered daily work, no scans).
    pub country_buckets: Vec<Vec<u32>>,
    /// Derived inverted index: crisis signal key -> subscribed card ids (built once).
    pub crisis_signal_index: dzygar_events::SignalIndex,
    /// Cyclic cursor for the weekly L2 front-commander sweep (deterministic bounded work).
    pub front_cursor: u32,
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

/// One authored row of the 12-nation scenario table.
struct S12Nation {
    tag: [u8; 3],
    gdp_micro: i64,
    debt_ratio_bps: i32,
    treasury: i64,
    tax_corp: i32,
    tax_pop: i32,
    stability: i32,
    war_support: i32,
    pp: i32,
    rank: u8,
    policy_rate: i32,
    threat: i32,
    tension: i32,
    fx: i32,
    spend: i32,
    potential: i32,
}

impl S12Nation {
    #[allow(clippy::too_many_arguments)]
    const fn new(
        tag: [u8; 3],
        gdp_micro: i64,
        debt_ratio_bps: i32,
        treasury: i64,
        tax_corp: i32,
        tax_pop: i32,
        stability: i32,
        war_support: i32,
        pp: i32,
        rank: u8,
        policy_rate: i32,
        threat: i32,
        tension: i32,
        fx: i32,
        spend: i32,
        potential: i32,
    ) -> Self {
        Self {
            tag,
            gdp_micro,
            debt_ratio_bps,
            treasury,
            tax_corp,
            tax_pop,
            stability,
            war_support,
            pp,
            rank,
            policy_rate,
            threat,
            tension,
            fx,
            spend,
            potential,
        }
    }
}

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
            blocs: Vec::new(),
            autonomy_expiries: Vec::new(),
            autonomy_expiry_head: 0,
            nato_leader: 0,
            un: UnProposal::default(),
            un_ga_members: counts.nations,
            un_budget_rate_bps: 5,
            un_last_result_passed: 0,
            un_last_result_tick: 0,
            network: StateNetwork::default(),
            occupied_states: Vec::new(),
            world_tension_bps: Bps(0),
            campaign_mode: crate::history::MODE_DYNAMIC,
            active_modifiers: Vec::new(),
            history: HistoryRuntime::default(),
            decision_cooldowns: Vec::new(),
            sanctions: Vec::new(),
            country_buckets: vec![Vec::new(); STAGGER_BUCKETS],
            crisis_signal_index: crate::signals::crisis_signal_index(),
            front_cursor: 0,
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
            let policy_rate = Bps(50 + val(seed, i, 50, 800) as i32);
            let threat = Bps(val(seed, i, 51, 5_000) as i32);
            let tension = Bps(val(seed, i, 52, 3_000) as i32);
            let fx_factor = Bps(9_500 + val(seed, i, 53, 1_500) as i32);
            let baseline_spend = Bps(8_500 + val(seed, i, 54, 1_500) as i32);
            let potential_growth = Bps(150 + val(seed, i, 55, 300) as i32);
            w.countries.push(CountryInit {
                tag,
                treasury,
                debt,
                gdp_micro: Micro(gdp_micro),
                tax_corp,
                tax_pop,
                stability,
                war_support,
                pp,
                power_rank,
                policy_rate,
                threat,
                tension,
                fx_factor,
                baseline_spend,
                potential_growth,
            });
            w.countries.dirty.set(i);
        }

        // Authored nuclear stockpiles: powers hold survivable second-strike forces; others zero.
        for i in 0..counts.nations {
            let slot = i as usize;
            let rank = w.countries.power_rank[slot];
            let (warheads, fraction) = match rank {
                0 => (
                    300 + val(seed, i, 70, 101) as u16,
                    4_000 + val(seed, i, 71, 1_501) as i32,
                ),
                1 => (
                    180 + val(seed, i, 72, 81) as u16,
                    3_500 + val(seed, i, 73, 1_001) as i32,
                ),
                2 => (
                    60 + val(seed, i, 74, 41) as u16,
                    3_000 + val(seed, i, 75, 1_001) as i32,
                ),
                _ => (0, 0),
            };
            w.countries.warheads[slot] = warheads;
            w.countries.survivable_fraction_bps[slot] = Bps(fraction);
            w.countries.deterrence_score[slot] =
                crate::nuclear::deterrence_score(u32::from(warheads), Bps(fraction)) as u16;
        }

        for i in 0..counts.states {
            let id = w.state_slots.alloc::<StateKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let owner = i % counts.nations;
            let row = i / counts.nations;
            let depot = if row == 0 {
                SUPPLY_DEPOT_CAPACITY_BPS
            } else {
                0
            };
            w.states.push(
                owner,
                owner,
                1_000 + val(seed, i, 20, 99_000) as i64,
                Bps(val(seed, i, 21, 10_001) as i32),
                Bps(val(seed, i, 22, 2_001) as i32),
                Bps(5_000 + val(seed, i, 23, 5_001) as i32),
                val(seed, i, 24, 5) as u8,
                Bps(depot),
                Bps(10_000),
                Bps(0),
                Bps(OCC_DEFAULT_GARRISON_BPS),
            );
        }

        // State adjacency: a rows × nations grid. Vertical edges connect a country's own
        // states (row 0 holds its depot); horizontal edges are borders between neighbours.
        let mut edges: Vec<(u32, u32, Bps)> =
            Vec::with_capacity(counts.states.saturating_mul(2) as usize);
        for i in 0..counts.states {
            if i.saturating_add(counts.nations) < counts.states {
                edges.push((i, i + counts.nations, Bps(8_000 + (i % 4) as i32 * 400)));
            }
            let col = i % counts.nations;
            if col + 1 < counts.nations && i + 1 < counts.states {
                edges.push((i, i + 1, Bps(7_000 + (i % 3) as i32 * 500)));
            }
        }

        let anchor_row = if counts.states >= counts.nations.saturating_mul(2) {
            1
        } else {
            0
        };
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
            let mut state_a = anchor_row * counts.nations + a;
            if state_a >= counts.states {
                state_a = a % counts.states;
            }
            let mut state_b = anchor_row * counts.nations + b;
            if state_b >= counts.states {
                state_b = b % counts.states;
            }
            // The front's two states share a corridor/border edge.
            edges.push((state_a, state_b, Bps(8_500)));
            w.fronts.push(
                raw_a,
                raw_b,
                3_000 + val(seed, i, 30, 6_000) as i32,
                3_000 + val(seed, i, 31, 6_000) as i32,
                Bps(6_000 + val(seed, i, 32, 4_001) as i32),
                Bps(6_000 + val(seed, i, 33, 4_001) as i32),
                crate::war::POSTURE_HOLD,
                0,
                state_a,
                state_b,
                RESERVE_INITIAL,
                RESERVE_INITIAL,
            );
        }
        w.network = StateNetwork::from_undirected(counts.states as usize, &edges);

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
        w.world_tension_bps = Bps(w.countries.tension.iter().map(|b| b.0).max().unwrap_or(0));
        w.history = HistoryRuntime::new_with_mode(&w.countries.tag, w.campaign_mode);
        crate::signals::init_country_signals(&mut w);
        w.rebuild_country_buckets();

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

    /// Rebuild the derived country stagger buckets (`slot % 28`) after generation / decode.
    pub fn rebuild_country_buckets(&mut self) {
        self.country_buckets = vec![Vec::new(); STAGGER_BUCKETS];
        for slot in self.country_slots.iter_alive() {
            self.country_buckets[(slot as usize) % STAGGER_BUCKETS].push(slot);
        }
    }

    /// Rebuild derived indices after snapshot decode (never hashed or serialized).
    pub fn rebuild_derived(&mut self) {
        self.rebuild_influence_buckets();
        self.rebuild_country_buckets();
        self.crisis_signal_index = crate::signals::crisis_signal_index();
    }

    /// Authored 12-nation / ~60-state / 3-bloc scenario for the Phase 1 vertical slice
    /// (paper §12): four nations per power tier, five states each, NATO / EU / BRICS blocs.
    /// Numbers are clean-room game units (GDP in 10^-6 currency) authored for this scenario.
    pub fn scenario_s12() -> Self {
        const S12: [S12Nation; 12] = [
            S12Nation::new(
                *b"USA",
                2_400_000_000_000_000_000,
                12_000,
                300_000_000,
                2_100,
                2_200,
                6_500,
                5_500,
                500,
                0,
                500,
                1_500,
                1_500,
                10_000,
                9_300,
                250,
            ),
            S12Nation::new(
                *b"CHN",
                1_700_000_000_000_000_000,
                8_000,
                400_000_000,
                2_500,
                1_500,
                7_000,
                5_000,
                450,
                1,
                350,
                2_000,
                1_800,
                9_800,
                9_000,
                420,
            ),
            S12Nation::new(
                *b"RUS",
                200_000_000_000_000_000,
                2_000,
                80_000_000,
                2_000,
                1_300,
                5_200,
                6_000,
                380,
                1,
                800,
                4_000,
                3_200,
                11_500,
                9_200,
                150,
            ),
            S12Nation::new(
                *b"DEU",
                400_000_000_000_000_000,
                6_500,
                120_000_000,
                3_000,
                3_000,
                7_200,
                3_200,
                400,
                2,
                400,
                1_000,
                1_200,
                10_000,
                9_200,
                220,
            ),
            S12Nation::new(
                *b"JPN",
                450_000_000_000_000_000,
                24_000,
                100_000_000,
                2_300,
                2_000,
                7_600,
                3_000,
                380,
                2,
                50,
                2_000,
                1_400,
                9_500,
                9_400,
                180,
            ),
            S12Nation::new(
                *b"GBR",
                310_000_000_000_000_000,
                10_000,
                90_000_000,
                2_500,
                2_200,
                6_400,
                3_800,
                360,
                2,
                500,
                1_200,
                1_300,
                10_000,
                9_200,
                210,
            ),
            S12Nation::new(
                *b"FRA",
                280_000_000_000_000_000,
                11_000,
                85_000_000,
                2_800,
                3_000,
                6_000,
                3_800,
                360,
                2,
                400,
                1_500,
                1_300,
                10_000,
                9_400,
                200,
            ),
            S12Nation::new(
                *b"IND",
                320_000_000_000_000_000,
                8_500,
                60_000_000,
                3_000,
                1_200,
                6_200,
                4_500,
                340,
                2,
                650,
                3_500,
                2_400,
                11_000,
                9_100,
                380,
            ),
            S12Nation::new(
                *b"BRA",
                190_000_000_000_000_000,
                9_000,
                45_000_000,
                3_400,
                1_500,
                5_700,
                3_600,
                300,
                3,
                1_000,
                1_000,
                1_700,
                12_000,
                9_300,
                230,
            ),
            S12Nation::new(
                *b"TUR",
                100_000_000_000_000_000,
                5_000,
                30_000_000,
                2_200,
                1_800,
                5_400,
                4_800,
                310,
                3,
                1_500,
                3_000,
                2_600,
                15_000,
                9_200,
                280,
            ),
            S12Nation::new(
                *b"POL",
                70_000_000_000_000_000,
                5_500,
                25_000_000,
                1_900,
                1_700,
                6_300,
                5_200,
                280,
                3,
                575,
                4_500,
                2_900,
                10_000,
                9_200,
                260,
            ),
            S12Nation::new(
                *b"ZAF",
                40_000_000_000_000_000,
                7_500,
                15_000_000,
                2_800,
                1_900,
                5_300,
                3_400,
                260,
                3,
                825,
                800,
                1_600,
                13_500,
                9_300,
                180,
            ),
        ];
        const S12_STATES_PER_NATION: u32 = 5;
        const NATO_MEMBERS: [u8; 6] = [0, 3, 5, 6, 9, 10];
        const EU_MEMBERS: [u8; 3] = [3, 6, 10];
        const BRICS_MEMBERS: [u8; 5] = [1, 2, 7, 8, 11];

        let mut w = Self {
            countries: CountryArena::with_capacity(12),
            states: StateArena::with_capacity(60),
            fronts: FrontArena::with_capacity(1),
            influence: InfluenceArena::with_capacity(0),
            influence_buckets: vec![Vec::new(); STAGGER_BUCKETS],
            country_slots: Slots::with_capacity(12),
            state_slots: Slots::with_capacity(60),
            front_slots: Slots::with_capacity(1),
            edge_slots: Slots::with_capacity(0),
            due_rows: Vec::new(),
            due_head: 0,
            dormant_cards: 6,
            blocs: Vec::with_capacity(3),
            autonomy_expiries: Vec::new(),
            autonomy_expiry_head: 0,
            nato_leader: 0,
            un: UnProposal::default(),
            un_ga_members: 12,
            un_budget_rate_bps: 5,
            un_last_result_passed: 0,
            un_last_result_tick: 0,
            network: StateNetwork::default(),
            occupied_states: Vec::new(),
            world_tension_bps: Bps(0),
            campaign_mode: crate::history::MODE_DYNAMIC,
            active_modifiers: Vec::new(),
            history: HistoryRuntime::default(),
            decision_cooldowns: Vec::new(),
            sanctions: Vec::new(),
            country_buckets: vec![Vec::new(); STAGGER_BUCKETS],
            crisis_signal_index: crate::signals::crisis_signal_index(),
            front_cursor: 0,
        };

        for (i, n) in S12.iter().enumerate() {
            let id = w.country_slots.alloc::<CountryKind>();
            debug_assert_eq!(id.slot(), i);
            let gdp_cents = div_round(n.gdp_micro, 10_000);
            let debt = Cents(mul_q32(
                gdp_cents,
                (i64::from(n.debt_ratio_bps) << 32) / 10_000,
            ));
            w.countries.push(CountryInit {
                tag: n.tag,
                treasury: Cents(n.treasury),
                debt,
                gdp_micro: Micro(n.gdp_micro),
                tax_corp: Bps(n.tax_corp),
                tax_pop: Bps(n.tax_pop),
                stability: Bps(n.stability),
                war_support: Bps(n.war_support),
                pp: n.pp,
                power_rank: n.rank,
                policy_rate: Bps(n.policy_rate),
                threat: Bps(n.threat),
                tension: Bps(n.tension),
                fx_factor: Bps(n.fx),
                baseline_spend: Bps(n.spend),
                potential_growth: Bps(n.potential),
            });
            w.countries.dirty.set(i as u32);
        }

        // Phase 2 statecraft scenario columns: UNSC seats (P5 by tag, elected for the rest),
        // NATO membership from the existing bloc table, and varied ruling subideologies.
        const P5_SLOTS: [usize; 5] = [0, 1, 2, 5, 6];
        const NATO_SLOTS: [usize; 6] = [0, 3, 5, 6, 9, 10];
        const SLOT_SUBIDEO: [u8; 12] = [11, 20, 15, 10, 14, 11, 5, 6, 3, 15, 10, 20];
        for i in 0..12usize {
            w.countries.un_sc_seat[i] = if P5_SLOTS.contains(&i) { 1 } else { 2 };
            w.countries.subideology[i] = SLOT_SUBIDEO[i];
            w.countries.ideology_group[i] = crate::politics::subideology_group(SLOT_SUBIDEO[i]);
            w.countries.party_subideo[i] = [
                SLOT_SUBIDEO[i],
                (SLOT_SUBIDEO[i] + 5) % 24,
                (SLOT_SUBIDEO[i] + 12) % 24,
                (SLOT_SUBIDEO[i] + 18) % 24,
            ];
            if NATO_SLOTS.contains(&i) {
                w.countries.nato_status[i] = crate::diplomacy::NATO_MEMBER;
            }
        }
        // Authored scenario nuclear stockpiles (clean-room game values): P5 powers only.
        const S12_WARHEADS: [u16; 12] = [400, 280, 260, 0, 0, 100, 90, 0, 0, 0, 0, 0];
        const S12_SURVIVABLE_BPS: [i32; 12] =
            [5_000, 4_500, 4_000, 0, 0, 4_500, 4_000, 0, 0, 0, 0, 0];
        for i in 0..12usize {
            w.countries.warheads[i] = S12_WARHEADS[i];
            w.countries.survivable_fraction_bps[i] = Bps(S12_SURVIVABLE_BPS[i]);
            w.countries.deterrence_score[i] = crate::nuclear::deterrence_score(
                u32::from(S12_WARHEADS[i]),
                Bps(S12_SURVIVABLE_BPS[i]),
            ) as u16;
        }

        let total_states = 12 * S12_STATES_PER_NATION;
        for i in 0..total_states {
            let id = w.state_slots.alloc::<StateKind>();
            debug_assert_eq!(id.slot(), i as usize);
            let owner = i / S12_STATES_PER_NATION;
            // Deterministic authored state profile from the state slot (no RNG dependency).
            let j = i % S12_STATES_PER_NATION;
            // Each nation's border state carries its depot (j = 4).
            let depot = if j == 4 { SUPPLY_DEPOT_CAPACITY_BPS } else { 0 };
            w.states.push(
                owner,
                owner,
                20_000 + i64::from(j) * 5_000,
                Bps(7_000 + (j as i32) * 500),
                Bps(500 + ((i % 7) as i32) * 150),
                Bps(7_500 + ((i % 5) as i32) * 500),
                (i % 5) as u8,
                Bps(depot),
                Bps(10_000),
                Bps(0),
                Bps(OCC_DEFAULT_GARRISON_BPS),
            );
        }
        // Authored corridor graph: a rail chain inside every nation plus the RUS–POL border.
        let mut edges: Vec<(u32, u32, Bps)> = Vec::with_capacity(total_states as usize + 4);
        for n in 0..12u32 {
            let base = n * S12_STATES_PER_NATION;
            for j in 0..(S12_STATES_PER_NATION - 1) {
                let rail = match j {
                    0 => 9_000,
                    1 => 8_500,
                    2 => 8_000,
                    _ => 8_000,
                };
                edges.push((base + j, base + j + 1, Bps(rail)));
            }
        }
        // RUS anchor state 14 borders POL anchor state 54.
        edges.push((14, 54, Bps(9_000)));
        w.network = StateNetwork::from_undirected(total_states as usize, &edges);

        // One authored land front for the slice: RUS (slot 2) facing POL (slot 10) on the
        // border, standing at Hold until a posture order changes it.
        let front_id = w.front_slots.alloc::<FrontKind>();
        debug_assert_eq!(front_id.slot(), 0);
        w.fronts.push(
            2,
            10,
            6_000,
            5_000,
            Bps(8_500),
            Bps(9_000),
            crate::war::POSTURE_HOLD,
            0,
            14,
            54,
            RESERVE_INITIAL,
            RESERVE_INITIAL,
        );

        let mut bloc = |tag: &[u8; 8], members: &[u8]| {
            let mut mask = 0u16;
            for &m in members {
                mask |= 1u16 << m;
            }
            w.blocs.push(BlocRecord {
                tag: *tag,
                member_mask: mask,
            });
        };
        bloc(b"NATO\0\0\0\0", &NATO_MEMBERS);
        bloc(b"EU\0\0\0\0\0\0", &EU_MEMBERS);
        bloc(b"BRICS\0\0\0", &BRICS_MEMBERS);
        w.world_tension_bps = Bps(w.countries.tension.iter().map(|b| b.0).max().unwrap_or(0));
        w.history = HistoryRuntime::new_with_mode(&w.countries.tag, w.campaign_mode);
        crate::signals::init_country_signals(&mut w);
        w.rebuild_country_buckets();
        w
    }

    /// Reinitialise the compiled-history runtime (used after world generation and by tests
    /// that switch campaign mode before the first tick).
    pub fn init_history(&mut self) {
        self.history = HistoryRuntime::new_with_mode(&self.countries.tag, self.campaign_mode);
    }

    /// Select a campaign mode before the first tick (0 Historical, 1 Dynamic, 2 Sandbox) and
    /// rebuild the history timing wheel with that mode's padded windows.
    pub fn set_campaign_mode(&mut self, mode: u8) {
        self.campaign_mode = mode;
        self.init_history();
    }

    /// Apply a compiled modifier for `days` (stored sorted; idempotent per country/modifier).
    pub fn apply_modifier(&mut self, slot: u32, modifier: u16, days: u16) {
        if let Some(existing) = self
            .active_modifiers
            .iter_mut()
            .find(|(s, m, _)| *s == slot && *m == modifier)
        {
            existing.2 = existing.2.saturating_add(days);
            return;
        }
        let entry = (slot, modifier, days);
        let pos = self
            .active_modifiers
            .binary_search(&entry)
            .unwrap_or_else(|p| p);
        self.active_modifiers.insert(pos, entry);
    }

    /// Insert a state into the sorted occupied set (no-op when already present).
    pub fn mark_occupied(&mut self, state: u32) {
        if let Err(pos) = self.occupied_states.binary_search(&state) {
            self.occupied_states.insert(pos, state);
        }
    }

    /// Remove a state from the sorted occupied set.
    pub fn clear_occupied(&mut self, state: u32) {
        if let Ok(pos) = self.occupied_states.binary_search(&state) {
            self.occupied_states.remove(pos);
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
            .sum::<usize>()
            + self
                .country_buckets
                .iter()
                .map(|b| b.capacity() * core::mem::size_of::<u32>())
                .sum::<usize>();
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
            + self.blocs.capacity() * core::mem::size_of::<BlocRecord>()
            + self.autonomy_expiries.capacity() * core::mem::size_of::<(u64, u32)>()
            + self.network.heap_bytes()
            + self.occupied_states.capacity() * core::mem::size_of::<u32>()
            + self.active_modifiers.capacity() * core::mem::size_of::<(u32, u16, u16)>()
            + self.history.cursors.capacity()
                * core::mem::size_of::<crate::history::HistoryCursor>()
            + self.history.scheduled.capacity() * core::mem::size_of::<crate::history::HistoryDue>()
            + self.history.dirty.capacity() * core::mem::size_of::<u32>()
            + self.history.tag_slots.capacity() * core::mem::size_of::<u32>()
            + self.decision_cooldowns.capacity() * core::mem::size_of::<(u32, u32, u64)>()
            + self.sanctions.capacity() * core::mem::size_of::<SanctionEdge>()
    }
}

impl CanonicalState for World {
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u32(self.dormant_cards);
        w.write_u32(self.nato_leader);
        w.write_u32(self.un_ga_members);
        w.write_i32(self.un_budget_rate_bps);
        w.write_u8(self.un_last_result_passed);
        w.write_u64(self.un_last_result_tick);
        w.write_u8(u8::from(self.un.active));
        w.write_u8(self.un.motion);
        w.write_u32(self.un.proposer);
        w.write_u32(self.un.target);
        w.write_i32(self.un.rate_bps);
        w.write_u64(self.un.opened_tick);
        w.write_u64(self.un.closes_tick);
        w.write_u16(self.un.yes);
        w.write_u16(self.un.no);
        w.write_u16(self.un.abstain);
        w.write_u8(u8::from(self.un.p5_veto));
        w.write_u16(self.un.seats_total);
        w.write_u32(self.un.pending_voters.len() as u32);
        for v in &self.un.pending_voters {
            w.write_u32(*v);
        }
        w.write_u32(self.blocs.len() as u32);
        for b in &self.blocs {
            w.update(&b.tag);
            w.write_u16(b.member_mask);
        }
        w.write_u64(self.autonomy_expiry_head as u64);
        let exp_start = self.autonomy_expiry_head.min(self.autonomy_expiries.len());
        let expiries = &self.autonomy_expiries[exp_start..];
        w.write_u64(expiries.len() as u64);
        for (tick, slot) in expiries {
            w.write_u64(*tick);
            w.write_u32(*slot);
        }
        w.write_i32(self.world_tension_bps.0);
        w.write_u8(self.campaign_mode);
        w.write_u32(self.active_modifiers.len() as u32);
        for (slot, modifier, days) in &self.active_modifiers {
            w.write_u32(*slot);
            w.write_u16(*modifier);
            w.write_u16(*days);
        }
        w.write_u32(self.history.cursors.len() as u32);
        for c in &self.history.cursors {
            w.write_u8(c.state);
            w.write_u64(c.armed_tick);
            w.write_u64(c.next_eval_tick);
            w.write_u8(c.fired_choice);
            w.write_u8(c.alt_fired);
            w.write_u64(c.resolved_tick);
        }
        let sched_head = self
            .history
            .scheduled_head
            .min(self.history.scheduled.len());
        w.write_u64(sched_head as u64);
        let sched_rest = &self.history.scheduled[sched_head..];
        w.write_u64(sched_rest.len() as u64);
        for d in sched_rest {
            w.write_u64(d.tick);
            w.write_u32(d.event_id);
            w.write_u8(d.kind);
        }
        w.write_u32(self.history.dirty.len() as u32);
        for id in &self.history.dirty {
            w.write_u32(*id);
        }
        w.write_u32(self.decision_cooldowns.len() as u32);
        for (slot, decision, until) in &self.decision_cooldowns {
            w.write_u32(*slot);
            w.write_u32(*decision);
            w.write_u64(*until);
        }
        w.write_u32(self.sanctions.len() as u32);
        for e in &self.sanctions {
            w.write_u32(e.target);
            w.write_u32(e.sender);
            w.write_u8(e.kind);
            w.write_u64(e.until_tick);
            w.write_u16(e.compliance_bps);
        }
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
        self.network.write_canonical(w);
        self.occupied_states.write_canonical(w);
        self.front_cursor.write_canonical(w);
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
    fn scenario_s12_has_twelve_nations_sixty_states_three_blocs() {
        let w = World::scenario_s12();
        let counts = w.live_counts();
        assert_eq!(counts.nations, 12);
        assert_eq!(counts.states, 60);
        assert_eq!(counts.fronts, 1);
        assert_eq!(counts.event_cards, 6);
        assert_eq!(counts.influence_edges, 0);
        assert_eq!(w.blocs.len(), 3);
        assert_eq!(w.blocs[0].tag, *b"NATO\0\0\0\0");
        assert_eq!(w.blocs[0].member_mask.count_ones(), 6);
        assert_eq!(w.blocs[1].member_mask.count_ones(), 3);
        assert_eq!(w.blocs[2].member_mask.count_ones(), 5);
        assert_eq!(w.countries.tag[0], *b"USA");
        assert_eq!(w.countries.power_rank[0], 0);
        assert_eq!(w.countries.tag[11], *b"ZAF");
        assert_eq!(w.fronts.a[0], 2);
        assert_eq!(w.fronts.b[0], 10);
        assert_eq!(w.fronts.strength_a[0], 6_000);
        assert_eq!(w.fronts.posture[0], crate::war::POSTURE_HOLD);
        assert_eq!(w.fronts.status[0], 0);
        // Deterministic: two builds hash identically.
        let w2 = World::scenario_s12();
        assert_eq!(dzygar_world::write_hash(&w), dzygar_world::write_hash(&w2));
        assert!(w.hot_bytes() < 100_000);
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
