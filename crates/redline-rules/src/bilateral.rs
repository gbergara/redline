//! Bilateral diplomacy & peace terms (paper §02 Diplomacy v1.0 row; provenance
//! `DIPLOMACY.BILATERAL`). Pure typed relation records, treaty utility and typed conditional
//! peace terms with deterministic accept weights (no prose, no script).

use dzygar_core::{Bps, div_round, mul_bps};

pub const OPINION_MIN: i16 = -100;
pub const OPINION_MAX: i16 = 100;
/// Each opinion point shifts alignment by 50 bps around neutral 10 000 (range 5 000..15 000).
pub const OPINION_ALIGNMENT_BPS_PER_POINT: i32 = 50;
/// Distance factor: distance_bps 10 000 halves the discounted utility.
pub const DISTANCE_DISCOUNT_BPS: i32 = 5_000;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BilateralState {
    pub opinion: i16,
    pub guarantee: bool,
    pub military_access: bool,
    pub non_aggression: bool,
}

impl BilateralState {
    pub const fn new(opinion: i16) -> Self {
        Self {
            opinion,
            guarantee: false,
            military_access: false,
            non_aggression: false,
        }
    }

    pub fn add_opinion(&mut self, delta: i32) -> i16 {
        let next = i32::from(self.opinion).saturating_add(delta);
        self.opinion = next.clamp(i32::from(OPINION_MIN), i32::from(OPINION_MAX)) as i16;
        self.opinion
    }
}

/// Treaty utility: strategic value × opinion alignment × trust × distance discount, integer bps
/// clamped 0..=10 000.
pub fn treaty_utility_bps(
    state: &BilateralState,
    strategic_value_bps: i32,
    trust_bps: i32,
    distance_bps: i32,
) -> i32 {
    let alignment =
        (10_000 + i32::from(state.opinion) * OPINION_ALIGNMENT_BPS_PER_POINT).clamp(0, 20_000);
    let value = mul_bps(
        i64::from(strategic_value_bps.clamp(0, 10_000)),
        Bps(alignment),
    );
    let value = mul_bps(value, Bps(trust_bps.clamp(0, 10_000)));
    let dist_mult = 10_000 - distance_bps.clamp(0, 10_000) / 2;
    let with_dist = mul_bps(value, Bps(dist_mult));
    with_dist.clamp(0, 10_000) as i32
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WarGoal {
    CedeState(u16),
    DemilitarisedZone(u16),
    RegimeChange,
    Reparations(i64),
}

/// Typed conditional peace term. `enforce_bps` / `demand_bps` scale the negotiated demand.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PeaceTerm {
    CedeState { state: u16, demand_bps: i32 },
    Reparations { cents: i64 },
    DemilitarisedZone { state: u16 },
    RegimeChange { enforce_bps: i32 },
}

pub const PEACE_BASE_ACCEPT_BPS: i32 = 2_500;
pub const PEACE_WAR_EXHAUSTION_WEIGHT_BPS: i32 = 6_000;
pub const PEACE_STABILITY_DEFICIT_WEIGHT_BPS: i32 = 2_000;
pub const PEACE_NEGATIVE_BALANCE_WEIGHT_BPS: i32 = 3_000;
pub const PEACE_POSITIVE_BALANCE_WEIGHT_BPS: i32 = 1_500;
pub const PEACE_ACCEPT_THRESHOLD_BPS: i32 = 5_000;
pub const CEDE_STATE_DEMAND_BPS: i32 = 3_000;
pub const DEMIL_DEMAND_BPS: i32 = 2_000;
pub const REGIME_CHANGE_DEMAND_BPS: i32 = 4_500;
/// Reparations demand: cents / 100 000, capped at 4 000 bps.
pub const REPARATIONS_DEMAND_DIVISOR: i64 = 100_000;
pub const REPARATIONS_DEMAND_CAP_BPS: i32 = 4_000;

/// Demand cost of a typed term in bps.
pub fn peace_term_demand_bps(term: &PeaceTerm) -> i32 {
    match term {
        PeaceTerm::CedeState { demand_bps, .. } => mul_bps(
            i64::from(CEDE_STATE_DEMAND_BPS),
            Bps((*demand_bps).clamp(0, 20_000)),
        ) as i32,
        PeaceTerm::Reparations { cents } => (div_round(cents.abs(), REPARATIONS_DEMAND_DIVISOR)
            as i32)
            .clamp(0, REPARATIONS_DEMAND_CAP_BPS),
        PeaceTerm::DemilitarisedZone { .. } => DEMIL_DEMAND_BPS,
        PeaceTerm::RegimeChange { enforce_bps } => mul_bps(
            i64::from(REGIME_CHANGE_DEMAND_BPS),
            Bps((*enforce_bps).clamp(0, 10_000)),
        ) as i32,
    }
}

/// Deterministic AI accept weight for a peace offer (bps, clamped 0..=10 000):
/// `base + exhaustion pressure + stability deficit pressure + balance pressure − total demand`.
pub fn peace_accept_score_bps(
    terms: &[PeaceTerm],
    balance_bps: i32,
    war_exhaustion_bps: i32,
    stability_bps: i32,
) -> i32 {
    let demand: i32 = terms.iter().map(peace_term_demand_bps).sum();
    let exhaustion = mul_bps(
        i64::from(war_exhaustion_bps.clamp(0, 10_000)),
        Bps(PEACE_WAR_EXHAUSTION_WEIGHT_BPS),
    ) as i32;
    let instability_gap = (10_000 - stability_bps.clamp(0, 10_000)).max(0);
    let instability = mul_bps(
        i64::from(instability_gap),
        Bps(PEACE_STABILITY_DEFICIT_WEIGHT_BPS),
    ) as i32;
    let balance = if balance_bps < 0 {
        mul_bps(
            i64::from((-balance_bps).clamp(0, 10_000)),
            Bps(PEACE_NEGATIVE_BALANCE_WEIGHT_BPS),
        ) as i32
    } else {
        -mul_bps(
            i64::from(balance_bps.clamp(0, 10_000)),
            Bps(PEACE_POSITIVE_BALANCE_WEIGHT_BPS),
        ) as i32
    };
    (PEACE_BASE_ACCEPT_BPS + exhaustion + instability + balance - demand).clamp(0, 10_000)
}

#[inline]
pub fn peace_accepted(score_bps: i32) -> bool {
    score_bps >= PEACE_ACCEPT_THRESHOLD_BPS
}
