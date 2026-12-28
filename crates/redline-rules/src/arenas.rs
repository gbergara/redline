//! Structure-of-arrays arenas, written only by the tick's merge step (paper §04).
//!
//! Every hot entity family is a set of parallel `Vec` columns indexed by generational slot.
//! Copies are canonical-state encoders; column order is fixed and versioned by
//! [`crate::RULE_VERSION`].

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::{Bps, Cents, Micro};
use dzygar_world::{BitSet, CanonicalState};

macro_rules! heap_vec_bytes {
    ($($v:expr),* $(,)?) => {
        0usize $(+ core::mem::size_of_val($v.as_slice()))*
    };
}

/// Initial values for a new country row. Fields map 1:1 to [`CountryArena`] columns.
#[derive(Clone, Debug)]
pub struct CountryInit {
    pub tag: [u8; 3],
    pub treasury: Cents,
    pub debt: Cents,
    pub gdp_micro: Micro,
    pub tax_corp: Bps,
    pub tax_pop: Bps,
    pub stability: Bps,
    pub war_support: Bps,
    pub pp: i32,
    pub power_rank: u8,
    /// Central-bank policy rate in bps (5% → 500).
    pub policy_rate: Bps,
    /// External threat 0..=10_000 bps (0.8 → 8000).
    pub threat: Bps,
    /// Crisis tension 0..=10_000 bps.
    pub tension: Bps,
    /// Exchange-rate factor in bps (1.0 → 10_000, cap 20_000).
    pub fx_factor: Bps,
    /// Baseline monthly spending as bps of monthly revenue (9000 → 90%).
    pub baseline_spend: Bps,
    /// Potential annual real growth in bps (200 → 2.0%).
    pub potential_growth: Bps,
}

impl Default for CountryInit {
    fn default() -> Self {
        Self {
            tag: *b"AAA",
            treasury: Cents(0),
            debt: Cents(0),
            gdp_micro: Micro(100_000_000_000_000_000),
            tax_corp: Bps(2_000),
            tax_pop: Bps(1_500),
            stability: Bps(5_000),
            war_support: Bps(5_000),
            pp: 200,
            power_rank: 4,
            policy_rate: Bps(400),
            threat: Bps(0),
            tension: Bps(0),
            fx_factor: Bps(10_000),
            baseline_spend: Bps(9_000),
            potential_growth: Bps(200),
        }
    }
}

/// Neutral quarterly inflation print stored in every ring slot at world gen (50 bps quarterly
/// averages to the 2% annual target).
pub const INITIAL_INFLATION_Q_BPS: i32 = 50;

/// Country columns. Target ≤ 320 bytes/row hot.
#[derive(Clone, Debug)]
pub struct CountryArena {
    pub tag: Vec<[u8; 3]>,
    pub treasury: Vec<Cents>,
    pub debt: Vec<Cents>,
    pub gdp_micro: Vec<Micro>,
    pub tax_corp: Vec<Bps>,
    pub tax_pop: Vec<Bps>,
    pub stability: Vec<Bps>,
    pub war_support: Vec<Bps>,
    pub pp: Vec<i32>,
    pub power_rank: Vec<u8>,
    /// AI scratch/telemetry column: number of cabinet calls merged so far.
    pub ai_serial: Vec<u32>,
    // --- Phase 1 economy core (App. B cards 1–3) -------------------------------------------
    pub policy_rate: Vec<Bps>,
    pub threat: Vec<Bps>,
    pub tension: Vec<Bps>,
    pub fx_factor: Vec<Bps>,
    pub baseline_spend: Vec<Bps>,
    pub potential_growth: Vec<Bps>,
    /// Four-quarter inflation ring (quarterly prints in bps) and index of the newest print.
    pub inflation_ring: [Vec<Bps>; 4],
    pub inflation_head: Vec<u8>,
    /// Cycle stage (0 Recovery, 1 Expansion, 2 Slowdown, 3 Recession).
    pub cycle_stage: Vec<u8>,
    /// Last monthly budget balance in bps of revenue (surplus positive).
    pub last_balance_bps: Vec<Bps>,
    /// 1 when the monthly restructuring gate (service / revenue ≥ 75%) fired.
    pub restructuring_flag: Vec<u8>,
    /// Tick of the last manual influence spread (`influence::NO_TICK` = never).
    pub last_spread_tick: Vec<u64>,
    /// Active policy slots (4 per country): policy id (0 = empty) and expiry tick.
    pub active_policy_id: Vec<[u16; 4]>,
    pub active_policy_until: Vec<[u64; 4]>,
    /// Crisis-card state: one bit per built-in card (6 cards).
    pub crisis_resolved: Vec<u8>,
    pub crisis_armed: Vec<u8>,
    pub crisis_alt: Vec<u8>,
    /// Subject autonomy ladder: current autonomy, value to restore when the timed effect ends,
    /// expiry tick (0 = no effect) and the last reduce-autonomy action tick (`NO_TICK` = never).
    pub autonomy_bps: Vec<Bps>,
    pub autonomy_restore_bps: Vec<Bps>,
    pub autonomy_until: Vec<u64>,
    pub last_autonomy_tick: Vec<u64>,
    // --- Phase 2 statecraft: politics (App. B card 5) -------------------------------------
    /// Ruling ideology group 0..4 and subideology 0..23.
    pub ideology_group: Vec<u8>,
    pub subideology: Vec<u8>,
    /// Four parties: subideology, legislature share in bps (sums to 10 000), and whether each
    /// party sits in the governing coalition (bitmask) with the PP cost paid on invite.
    pub party_subideo: Vec<[u8; 4]>,
    pub party_seats_bps: Vec<[u16; 4]>,
    pub coalition_mask: Vec<u8>,
    pub coalition_cost_paid: Vec<[i32; 4]>,
    /// 12 core laws: current stance index and last change tick (`NO_TICK` = never).
    pub law_stance: Vec<[u8; 12]>,
    pub law_changed_tick: Vec<[u64; 12]>,
    /// 3 active internal-faction slots: archetype id (0 = empty) and opinion 0..=100.
    pub faction_id: Vec<[u8; 3]>,
    pub faction_opinion: Vec<[u8; 3]>,
    // --- Phase 2 statecraft: diplomacy / blocs (App. B cards 6 & 8) ------------------------
    pub nato_status: Vec<u8>,
    pub nato_applied_tick: Vec<u64>,
    pub nato_reapply_after: Vec<u64>,
    pub nato_blacklisted: Vec<u8>,
    pub nato_article5_until: Vec<u64>,
    pub un_member: Vec<u8>,
    /// 0 none, 1 P5 permanent, 2 elected UNSC seat.
    pub un_sc_seat: Vec<u8>,
    pub unsc_cooldown_until: Vec<u64>,
    pub ga_cooldown_until: Vec<u64>,
    /// Subject ladder tier (0 independent, 1..4 ladder) and overlord slot (`u32::MAX` none).
    pub subject_tier: Vec<u8>,
    pub subject_overlord: Vec<u32>,
    // --- Phase 2 statecraft: compiled-history runtime support ------------------------------
    /// Diplomatic/event flags (bitset, ids 1..=64 map to bits 0..=63).
    pub flags: Vec<u64>,
    /// AI/strategic posture (0..=5 SURVIVE..EXPAND) used by `Cond::HasPosture`.
    pub posture: Vec<u8>,
    // --- Phase 2 statecraft: industry & tech + economy rows --------------------------------
    /// Completed tech bitmask (tech ids 1..=64), research slots (tech id + progress bps),
    /// typed unlock bits for equipment (32), buildings (32), laws (16).
    pub tech_unlocked: Vec<u64>,
    pub research_tech: Vec<[u16; 3]>,
    pub research_progress_bps: Vec<[u16; 3]>,
    pub equipment_unlocked: Vec<u32>,
    pub buildings_unlocked: Vec<u32>,
    pub laws_unlocked: Vec<u16>,
    /// Production lines: equipment archetype id (0 = empty), capacity bps, efficiency bps.
    pub line_equipment: Vec<[u16; 4]>,
    pub line_capacity_bps: Vec<[u16; 4]>,
    pub line_efficiency_bps: Vec<[u16; 4]>,
    /// National equipment stockpiles (8 archetype slots) and 4 input-resource stocks.
    pub stockpiles: Vec<[u32; 8]>,
    pub resources: Vec<[i32; 4]>,
    /// Doctrine axes (3), doctrine XP per axis, training level (0..=3).
    pub doctrine_axis: Vec<[u8; 3]>,
    pub doctrine_xp: Vec<[i32; 3]>,
    pub training_level: Vec<u8>,
    /// Corruption stock 0..=10 000 bps.
    pub corruption_bps: Vec<Bps>,
    // --- Phase 3 integration: air/naval mission pools, nuclear deterrence, signal wake masks --
    /// Theatre air mission pool 0..=10 000 bps (updated by the L2/AI phase).
    pub air_pool_bps: Vec<Bps>,
    /// Theatre naval mission pool 0..=10 000 bps (updated by the L2/AI phase).
    pub naval_pool_bps: Vec<Bps>,
    /// Nuclear warhead stockpile.
    pub warheads: Vec<u16>,
    /// Survivable second-strike fraction in bps.
    pub survivable_fraction_bps: Vec<Bps>,
    /// Derived nuclear deterrence score (`NUC.DETERRENCE`).
    pub deterrence_score: Vec<u16>,
    /// Combat readiness factor (`WAR.READINESS`, 0..=10_000 bps) pushed from campaign
    /// formation readiness; full readiness by default.
    pub readiness_bps: Vec<Bps>,
    /// Per-country bitmask of crisis cards due for evaluation (6 bits).
    pub crisis_dirty_mask: Vec<u8>,
    /// Last published crisis signal bucket mask (6 bits, inverted-index source).
    pub crisis_signal_state: Vec<u8>,
    /// Sparse set of countries with any dirty crisis card bit (ascending iteration, no scans).
    pub crisis_dirty: BitSet,
    pub dirty: BitSet,
}

impl Default for CountryArena {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl CountryArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            tag: Vec::with_capacity(n),
            treasury: Vec::with_capacity(n),
            debt: Vec::with_capacity(n),
            gdp_micro: Vec::with_capacity(n),
            tax_corp: Vec::with_capacity(n),
            tax_pop: Vec::with_capacity(n),
            stability: Vec::with_capacity(n),
            war_support: Vec::with_capacity(n),
            pp: Vec::with_capacity(n),
            power_rank: Vec::with_capacity(n),
            ai_serial: Vec::with_capacity(n),
            policy_rate: Vec::with_capacity(n),
            threat: Vec::with_capacity(n),
            tension: Vec::with_capacity(n),
            fx_factor: Vec::with_capacity(n),
            baseline_spend: Vec::with_capacity(n),
            potential_growth: Vec::with_capacity(n),
            inflation_ring: std::array::from_fn(|_| Vec::with_capacity(n)),
            inflation_head: Vec::with_capacity(n),
            cycle_stage: Vec::with_capacity(n),
            last_balance_bps: Vec::with_capacity(n),
            restructuring_flag: Vec::with_capacity(n),
            last_spread_tick: Vec::with_capacity(n),
            active_policy_id: Vec::with_capacity(n),
            active_policy_until: Vec::with_capacity(n),
            crisis_resolved: Vec::with_capacity(n),
            crisis_armed: Vec::with_capacity(n),
            crisis_alt: Vec::with_capacity(n),
            autonomy_bps: Vec::with_capacity(n),
            autonomy_restore_bps: Vec::with_capacity(n),
            autonomy_until: Vec::with_capacity(n),
            last_autonomy_tick: Vec::with_capacity(n),
            ideology_group: Vec::with_capacity(n),
            subideology: Vec::with_capacity(n),
            party_subideo: Vec::with_capacity(n),
            party_seats_bps: Vec::with_capacity(n),
            coalition_mask: Vec::with_capacity(n),
            coalition_cost_paid: Vec::with_capacity(n),
            law_stance: Vec::with_capacity(n),
            law_changed_tick: Vec::with_capacity(n),
            faction_id: Vec::with_capacity(n),
            faction_opinion: Vec::with_capacity(n),
            nato_status: Vec::with_capacity(n),
            nato_applied_tick: Vec::with_capacity(n),
            nato_reapply_after: Vec::with_capacity(n),
            nato_blacklisted: Vec::with_capacity(n),
            nato_article5_until: Vec::with_capacity(n),
            un_member: Vec::with_capacity(n),
            un_sc_seat: Vec::with_capacity(n),
            unsc_cooldown_until: Vec::with_capacity(n),
            ga_cooldown_until: Vec::with_capacity(n),
            subject_tier: Vec::with_capacity(n),
            subject_overlord: Vec::with_capacity(n),
            flags: Vec::with_capacity(n),
            posture: Vec::with_capacity(n),
            tech_unlocked: Vec::with_capacity(n),
            research_tech: Vec::with_capacity(n),
            research_progress_bps: Vec::with_capacity(n),
            equipment_unlocked: Vec::with_capacity(n),
            buildings_unlocked: Vec::with_capacity(n),
            laws_unlocked: Vec::with_capacity(n),
            line_equipment: Vec::with_capacity(n),
            line_capacity_bps: Vec::with_capacity(n),
            line_efficiency_bps: Vec::with_capacity(n),
            stockpiles: Vec::with_capacity(n),
            resources: Vec::with_capacity(n),
            doctrine_axis: Vec::with_capacity(n),
            doctrine_xp: Vec::with_capacity(n),
            training_level: Vec::with_capacity(n),
            corruption_bps: Vec::with_capacity(n),
            air_pool_bps: Vec::with_capacity(n),
            naval_pool_bps: Vec::with_capacity(n),
            warheads: Vec::with_capacity(n),
            survivable_fraction_bps: Vec::with_capacity(n),
            deterrence_score: Vec::with_capacity(n),
            readiness_bps: Vec::with_capacity(n),
            crisis_dirty_mask: Vec::with_capacity(n),
            crisis_signal_state: Vec::with_capacity(n),
            crisis_dirty: BitSet::with_capacity(rows),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.tag.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.tag.is_empty()
    }

    pub fn push(&mut self, c: CountryInit) {
        let slot = self.tag.len() as u32;
        self.tag.push(c.tag);
        self.treasury.push(c.treasury);
        self.debt.push(c.debt);
        self.gdp_micro.push(c.gdp_micro);
        self.tax_corp.push(c.tax_corp);
        self.tax_pop.push(c.tax_pop);
        self.stability.push(c.stability);
        self.war_support.push(c.war_support);
        self.pp.push(c.pp);
        self.power_rank.push(c.power_rank);
        self.ai_serial.push(0);
        self.policy_rate.push(c.policy_rate);
        self.threat.push(c.threat);
        self.tension.push(c.tension);
        self.fx_factor.push(c.fx_factor);
        self.baseline_spend.push(c.baseline_spend);
        self.potential_growth.push(c.potential_growth);
        for ring in &mut self.inflation_ring {
            ring.push(Bps(INITIAL_INFLATION_Q_BPS));
        }
        self.inflation_head.push(0);
        self.cycle_stage.push(crate::economy::CYCLE_RECOVERY);
        self.last_balance_bps.push(Bps(0));
        self.restructuring_flag.push(0);
        self.last_spread_tick.push(crate::influence::NO_TICK);
        self.active_policy_id.push([0; 4]);
        self.active_policy_until.push([0; 4]);
        self.crisis_resolved.push(0);
        self.crisis_armed.push(0);
        self.crisis_alt.push(0);
        self.autonomy_bps.push(Bps(10_000));
        self.autonomy_restore_bps.push(Bps(10_000));
        self.autonomy_until.push(0);
        self.last_autonomy_tick.push(crate::influence::NO_TICK);
        // Phase 2 defaults: a conservative ruling party with a thin majority, 12 laws at
        // their middle stance, no factions, UN member, no NATO status, independent subject.
        self.ideology_group.push(2);
        self.subideology.push(10);
        self.party_subideo.push([10, 15, 5, 20]);
        self.party_seats_bps.push([5_500, 2_500, 1_500, 500]);
        self.coalition_mask.push(1);
        self.coalition_cost_paid.push([0; 4]);
        self.law_stance.push([1; 12]);
        self.law_changed_tick.push([crate::influence::NO_TICK; 12]);
        self.faction_id.push([0; 3]);
        self.faction_opinion.push([0; 3]);
        self.nato_status.push(0);
        self.nato_applied_tick.push(0);
        self.nato_reapply_after.push(0);
        self.nato_blacklisted.push(0);
        self.nato_article5_until.push(0);
        self.un_member.push(1);
        self.un_sc_seat.push(0);
        self.unsc_cooldown_until.push(0);
        self.ga_cooldown_until.push(0);
        self.subject_tier.push(0);
        self.subject_overlord.push(u32::MAX);
        self.flags.push(0);
        self.posture.push(0);
        self.tech_unlocked.push(0);
        self.research_tech.push([0; 3]);
        self.research_progress_bps.push([0; 3]);
        self.equipment_unlocked.push(0);
        self.buildings_unlocked.push(0);
        self.laws_unlocked.push(0);
        self.line_equipment.push([0; 4]);
        self.line_capacity_bps.push([0; 4]);
        self.line_efficiency_bps.push([0; 4]);
        self.stockpiles.push([0; 8]);
        self.resources
            .push([crate::industry::RESOURCE_START_UNITS; 4]);
        self.doctrine_axis.push([0; 3]);
        self.doctrine_xp.push([0; 3]);
        self.training_level.push(0);
        self.corruption_bps.push(Bps(0));
        self.air_pool_bps.push(Bps(0));
        self.naval_pool_bps.push(Bps(0));
        self.warheads.push(0);
        self.survivable_fraction_bps.push(Bps(0));
        self.deterrence_score.push(0);
        self.readiness_bps.push(Bps(10_000));
        // Every new country starts with all crisis cards queued for its first evaluation;
        // later updates wake cards through the inverted signal index.
        self.crisis_dirty_mask.push(crate::crisis::ALL_CARDS_MASK);
        self.crisis_signal_state.push(0);
        self.crisis_dirty.set(slot);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.tag,
            self.treasury,
            self.debt,
            self.gdp_micro,
            self.tax_corp,
            self.tax_pop,
            self.stability,
            self.war_support,
            self.pp,
            self.power_rank,
            self.ai_serial,
            self.policy_rate,
            self.threat,
            self.tension,
            self.fx_factor,
            self.baseline_spend,
            self.potential_growth,
            self.inflation_head,
            self.cycle_stage,
            self.last_balance_bps,
            self.restructuring_flag,
            self.last_spread_tick,
            self.active_policy_id,
            self.active_policy_until,
            self.crisis_resolved,
            self.crisis_armed,
            self.crisis_alt,
            self.autonomy_bps,
            self.autonomy_restore_bps,
            self.autonomy_until,
            self.last_autonomy_tick,
            self.ideology_group,
            self.subideology,
            self.party_subideo,
            self.party_seats_bps,
            self.coalition_mask,
            self.coalition_cost_paid,
            self.law_stance,
            self.law_changed_tick,
            self.faction_id,
            self.faction_opinion,
            self.nato_status,
            self.nato_applied_tick,
            self.nato_reapply_after,
            self.nato_blacklisted,
            self.nato_article5_until,
            self.un_member,
            self.un_sc_seat,
            self.unsc_cooldown_until,
            self.ga_cooldown_until,
            self.subject_tier,
            self.subject_overlord,
            self.flags,
            self.posture,
            self.tech_unlocked,
            self.research_tech,
            self.research_progress_bps,
            self.equipment_unlocked,
            self.buildings_unlocked,
            self.laws_unlocked,
            self.line_equipment,
            self.line_capacity_bps,
            self.line_efficiency_bps,
            self.stockpiles,
            self.resources,
            self.doctrine_axis,
            self.doctrine_xp,
            self.training_level,
            self.corruption_bps,
            self.air_pool_bps,
            self.naval_pool_bps,
            self.warheads,
            self.survivable_fraction_bps,
            self.deterrence_score,
            self.readiness_bps,
            self.crisis_dirty_mask,
            self.crisis_signal_state
        ) + self
            .inflation_ring
            .iter()
            .map(|r| core::mem::size_of_val(r.as_slice()))
            .sum::<usize>()
            + core::mem::size_of_val(self.dirty.words())
            + core::mem::size_of_val(self.crisis_dirty.words())
    }

    /// Current annual inflation in bps: mean of the four quarterly prints in the ring.
    #[inline]
    pub fn annual_inflation_bps(&self, slot: usize) -> Bps {
        crate::economy::annual_inflation_bps([
            self.inflation_ring[0][slot],
            self.inflation_ring[1][slot],
            self.inflation_ring[2][slot],
            self.inflation_ring[3][slot],
        ])
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.tag.write_canonical(w);
        self.treasury.write_canonical(w);
        self.debt.write_canonical(w);
        self.gdp_micro.write_canonical(w);
        self.tax_corp.write_canonical(w);
        self.tax_pop.write_canonical(w);
        self.stability.write_canonical(w);
        self.war_support.write_canonical(w);
        self.pp.write_canonical(w);
        self.power_rank.write_canonical(w);
        self.ai_serial.write_canonical(w);
        self.policy_rate.write_canonical(w);
        self.threat.write_canonical(w);
        self.tension.write_canonical(w);
        self.fx_factor.write_canonical(w);
        self.baseline_spend.write_canonical(w);
        self.potential_growth.write_canonical(w);
        for ring in &self.inflation_ring {
            ring.write_canonical(w);
        }
        self.inflation_head.write_canonical(w);
        self.cycle_stage.write_canonical(w);
        self.last_balance_bps.write_canonical(w);
        self.restructuring_flag.write_canonical(w);
        self.last_spread_tick.write_canonical(w);
        // Fixed-size per-country arrays: hashed explicitly in column order.
        for row in &self.active_policy_id {
            for id in row {
                w.write_u16(*id);
            }
        }
        for row in &self.active_policy_until {
            for until in row {
                w.write_u64(*until);
            }
        }
        self.crisis_resolved.write_canonical(w);
        self.crisis_armed.write_canonical(w);
        self.crisis_alt.write_canonical(w);
        self.autonomy_bps.write_canonical(w);
        self.autonomy_restore_bps.write_canonical(w);
        self.autonomy_until.write_canonical(w);
        self.last_autonomy_tick.write_canonical(w);
        self.ideology_group.write_canonical(w);
        self.subideology.write_canonical(w);
        for row in &self.party_subideo {
            for v in row {
                w.write_u8(*v);
            }
        }
        for row in &self.party_seats_bps {
            for v in row {
                w.write_u16(*v);
            }
        }
        self.coalition_mask.write_canonical(w);
        for row in &self.coalition_cost_paid {
            for v in row {
                w.write_i32(*v);
            }
        }
        for row in &self.law_stance {
            for v in row {
                w.write_u8(*v);
            }
        }
        for row in &self.law_changed_tick {
            for v in row {
                w.write_u64(*v);
            }
        }
        for row in &self.faction_id {
            for v in row {
                w.write_u8(*v);
            }
        }
        for row in &self.faction_opinion {
            for v in row {
                w.write_u8(*v);
            }
        }
        self.nato_status.write_canonical(w);
        self.nato_applied_tick.write_canonical(w);
        self.nato_reapply_after.write_canonical(w);
        self.nato_blacklisted.write_canonical(w);
        self.nato_article5_until.write_canonical(w);
        self.un_member.write_canonical(w);
        self.un_sc_seat.write_canonical(w);
        self.unsc_cooldown_until.write_canonical(w);
        self.ga_cooldown_until.write_canonical(w);
        self.subject_tier.write_canonical(w);
        self.subject_overlord.write_canonical(w);
        self.flags.write_canonical(w);
        self.posture.write_canonical(w);
        self.tech_unlocked.write_canonical(w);
        for row in &self.research_tech {
            for v in row {
                w.write_u16(*v);
            }
        }
        for row in &self.research_progress_bps {
            for v in row {
                w.write_u16(*v);
            }
        }
        self.equipment_unlocked.write_canonical(w);
        self.buildings_unlocked.write_canonical(w);
        self.laws_unlocked.write_canonical(w);
        for row in &self.line_equipment {
            for v in row {
                w.write_u16(*v);
            }
        }
        for row in &self.line_capacity_bps {
            for v in row {
                w.write_u16(*v);
            }
        }
        for row in &self.line_efficiency_bps {
            for v in row {
                w.write_u16(*v);
            }
        }
        for row in &self.stockpiles {
            for v in row {
                w.write_u32(*v);
            }
        }
        for row in &self.resources {
            for v in row {
                w.write_i32(*v);
            }
        }
        for row in &self.doctrine_axis {
            for v in row {
                w.write_u8(*v);
            }
        }
        for row in &self.doctrine_xp {
            for v in row {
                w.write_i32(*v);
            }
        }
        self.training_level.write_canonical(w);
        self.corruption_bps.write_canonical(w);
        self.air_pool_bps.write_canonical(w);
        self.naval_pool_bps.write_canonical(w);
        self.warheads.write_canonical(w);
        self.survivable_fraction_bps.write_canonical(w);
        self.deterrence_score.write_canonical(w);
        self.readiness_bps.write_canonical(w);
        self.crisis_dirty_mask.write_canonical(w);
        self.crisis_signal_state.write_canonical(w);
        self.crisis_dirty.write_canonical(w);
    }
}

/// State (province) columns. Target ≈ 96 bytes/row hot once war columns land.
#[derive(Clone, Debug, Default)]
pub struct StateArena {
    pub owner: Vec<u32>,
    pub controller: Vec<u32>,
    pub gdp_share_micro: Vec<i64>,
    pub infra_bps: Vec<Bps>,
    pub unrest_bps: Vec<Bps>,
    /// Derived supply state at the state (0..=10 000 bps), refreshed by phase 06.
    pub supply_bps: Vec<Bps>,
    pub terrain: Vec<u8>,
    /// Depot throughput capacity in bps (0 = no depot).
    pub depot_bps: Vec<Bps>,
    /// Occupier control 0..=10 000 bps.
    pub control_bps: Vec<Bps>,
    /// Occupation resistance 0..=10 000 bps.
    pub resistance_bps: Vec<Bps>,
    /// Garrison ratio 0..=10 000 bps.
    pub garrison_bps: Vec<Bps>,
    pub dirty: BitSet,
}

impl StateArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            owner: Vec::with_capacity(n),
            controller: Vec::with_capacity(n),
            gdp_share_micro: Vec::with_capacity(n),
            infra_bps: Vec::with_capacity(n),
            unrest_bps: Vec::with_capacity(n),
            supply_bps: Vec::with_capacity(n),
            terrain: Vec::with_capacity(n),
            depot_bps: Vec::with_capacity(n),
            control_bps: Vec::with_capacity(n),
            resistance_bps: Vec::with_capacity(n),
            garrison_bps: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.owner.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        owner: u32,
        controller: u32,
        gdp_share_micro: i64,
        infra_bps: Bps,
        unrest_bps: Bps,
        supply_bps: Bps,
        terrain: u8,
        depot_bps: Bps,
        control_bps: Bps,
        resistance_bps: Bps,
        garrison_bps: Bps,
    ) {
        self.owner.push(owner);
        self.controller.push(controller);
        self.gdp_share_micro.push(gdp_share_micro);
        self.infra_bps.push(infra_bps);
        self.unrest_bps.push(unrest_bps);
        self.supply_bps.push(supply_bps);
        self.terrain.push(terrain);
        self.depot_bps.push(depot_bps);
        self.control_bps.push(control_bps);
        self.resistance_bps.push(resistance_bps);
        self.garrison_bps.push(garrison_bps);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.owner,
            self.controller,
            self.gdp_share_micro,
            self.infra_bps,
            self.unrest_bps,
            self.supply_bps,
            self.terrain,
            self.depot_bps,
            self.control_bps,
            self.resistance_bps,
            self.garrison_bps
        ) + core::mem::size_of_val(self.dirty.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.owner.write_canonical(w);
        self.controller.write_canonical(w);
        self.gdp_share_micro.write_canonical(w);
        self.infra_bps.write_canonical(w);
        self.unrest_bps.write_canonical(w);
        self.supply_bps.write_canonical(w);
        self.terrain.write_canonical(w);
        self.depot_bps.write_canonical(w);
        self.control_bps.write_canonical(w);
        self.resistance_bps.write_canonical(w);
        self.garrison_bps.write_canonical(w);
    }
}

/// Active front segments: only segments with formations on both sides exist.
#[derive(Clone, Debug, Default)]
pub struct FrontArena {
    pub a: Vec<u32>, // attacker country raw id
    pub b: Vec<u32>, // defender country raw id
    pub strength_a: Vec<i32>,
    pub strength_b: Vec<i32>,
    pub supply_a: Vec<Bps>,
    pub supply_b: Vec<Bps>,
    /// Attacker posture (see `crate::war`: Hold / Push / Encircle / Withdraw / Reinforce).
    pub posture: Vec<u8>,
    /// 0 = active, 1 = broken (defender collapsed or attacker withdrew).
    pub status: Vec<u8>,
    /// State slots anchoring the attacker and defender sides of the segment (state adjacency).
    pub state_a: Vec<u32>,
    pub state_b: Vec<u32>,
    /// Reserve strength available to the attacker and defender sides (bps-like points).
    pub reserves_a: Vec<i32>,
    pub reserves_b: Vec<i32>,
    /// 1 when a player command owns the posture (AI L2 must not overwrite it).
    pub manual_order: Vec<u8>,
    /// Cut flags for the attacker and defender sides (1 = network target is zero).
    pub cut_a: Vec<u8>,
    pub cut_b: Vec<u8>,
    /// Sparse wake bitset set by signal crossings (supply cut/risk, strength risk).
    pub wake: BitSet,
    pub dirty: BitSet,
}

impl FrontArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            a: Vec::with_capacity(n),
            b: Vec::with_capacity(n),
            strength_a: Vec::with_capacity(n),
            strength_b: Vec::with_capacity(n),
            supply_a: Vec::with_capacity(n),
            supply_b: Vec::with_capacity(n),
            posture: Vec::with_capacity(n),
            status: Vec::with_capacity(n),
            state_a: Vec::with_capacity(n),
            state_b: Vec::with_capacity(n),
            reserves_a: Vec::with_capacity(n),
            reserves_b: Vec::with_capacity(n),
            manual_order: Vec::with_capacity(n),
            cut_a: Vec::with_capacity(n),
            cut_b: Vec::with_capacity(n),
            wake: BitSet::with_capacity(rows),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.a.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.a.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        a: u32,
        b: u32,
        strength_a: i32,
        strength_b: i32,
        supply_a: Bps,
        supply_b: Bps,
        posture: u8,
        status: u8,
        state_a: u32,
        state_b: u32,
        reserves_a: i32,
        reserves_b: i32,
    ) {
        self.a.push(a);
        self.b.push(b);
        self.strength_a.push(strength_a);
        self.strength_b.push(strength_b);
        self.supply_a.push(supply_a);
        self.supply_b.push(supply_b);
        self.posture.push(posture);
        self.status.push(status);
        self.state_a.push(state_a);
        self.state_b.push(state_b);
        self.reserves_a.push(reserves_a);
        self.reserves_b.push(reserves_b);
        self.manual_order.push(0);
        self.cut_a.push(0);
        self.cut_b.push(0);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(
            self.a,
            self.b,
            self.strength_a,
            self.strength_b,
            self.supply_a,
            self.supply_b,
            self.posture,
            self.status,
            self.state_a,
            self.state_b,
            self.reserves_a,
            self.reserves_b,
            self.manual_order,
            self.cut_a,
            self.cut_b
        ) + core::mem::size_of_val(self.dirty.words())
            + core::mem::size_of_val(self.wake.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.a.write_canonical(w);
        self.b.write_canonical(w);
        self.strength_a.write_canonical(w);
        self.strength_b.write_canonical(w);
        self.supply_a.write_canonical(w);
        self.supply_b.write_canonical(w);
        self.posture.write_canonical(w);
        self.status.write_canonical(w);
        self.state_a.write_canonical(w);
        self.state_b.write_canonical(w);
        self.reserves_a.write_canonical(w);
        self.reserves_b.write_canonical(w);
        self.manual_order.write_canonical(w);
        self.cut_a.write_canonical(w);
        self.cut_b.write_canonical(w);
        self.wake.write_canonical(w);
    }
}

/// Sparse influence edges (owner → target share in bps).
#[derive(Clone, Debug, Default)]
pub struct InfluenceArena {
    pub owner: Vec<u32>,
    pub target: Vec<u32>,
    pub share_bps: Vec<Bps>,
    pub dirty: BitSet,
}

impl InfluenceArena {
    pub fn with_capacity(rows: u32) -> Self {
        let n = rows as usize;
        Self {
            owner: Vec::with_capacity(n),
            target: Vec::with_capacity(n),
            share_bps: Vec::with_capacity(n),
            dirty: BitSet::with_capacity(rows),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.owner.is_empty()
    }

    pub fn push(&mut self, owner: u32, target: u32, share_bps: Bps) {
        self.owner.push(owner);
        self.target.push(target);
        self.share_bps.push(share_bps);
    }

    pub fn heap_bytes(&self) -> usize {
        heap_vec_bytes!(self.owner, self.target, self.share_bps)
            + core::mem::size_of_val(self.dirty.words())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.owner.write_canonical(w);
        self.target.write_canonical(w);
        self.share_bps.write_canonical(w);
    }
}

/// One live due row. Dormant catalog rows stay in the static pack and never enter hot memory.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DueRow {
    pub due_tick: u64,
    pub event_id: u32,
    pub country: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arenas_report_bytes_and_len() {
        let mut c = CountryArena::with_capacity(4);
        c.push(CountryInit {
            tag: *b"USA",
            treasury: Cents(1),
            debt: Cents(2),
            gdp_micro: Micro(3),
            tax_corp: Bps(10),
            tax_pop: Bps(20),
            stability: Bps(5_000),
            war_support: Bps(5_000),
            pp: 50,
            ..CountryInit::default()
        });
        assert_eq!(c.len(), 1);
        assert!(c.heap_bytes() > 0);
        assert_eq!(c.annual_inflation_bps(0), Bps(50));
        let s = StateArena::with_capacity(1);
        assert!(s.is_empty());
        let f = FrontArena::with_capacity(1);
        assert!(f.is_empty());
        let i = InfluenceArena::with_capacity(1);
        assert!(i.is_empty());
    }
}
