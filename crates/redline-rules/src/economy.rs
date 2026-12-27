//! Economy formulas from Appendix B cards 1–3, restated as pure fixed-point functions with a
//! FormulaId each (see `docs/provenance.md`). The phase body in
//! [`crate::phases::economy`] composes them; every coefficient is integer and locked by a
//! parity fixture under `tests/parity_economy.rs`.
//!
//! Units: money in `Cents`, rates in `Bps` (10_000 = 100%). An *interest rate* of `11.65%` is
//! `Bps(1165)`; a *debt/GDP ratio* of `0.60` is a Q32.32 number (`mul_q32(1000, ratio) = 600`
//! bps of "percentage points × 100").

use dzygar_core::{Bps, Cents, Q32, div_round, mul_bps, mul_q32};

/// ECON.INTEREST_RATE — floor 0.8% in bps.
pub const INTEREST_MIN_BPS: i32 = 80;
/// ECON.INTEREST_RATE — cap 50% in bps.
pub const INTEREST_MAX_BPS: i32 = 5_000;

/// ECON.WEEKLY_SERVICE — 0.00019 = 19 / 100_000.
pub const WEEKLY_SERVICE_NUM: i128 = 19;
pub const WEEKLY_SERVICE_DEN: i128 = 100_000 * 1_000_000; // 1e11 incl. the bps conversions
/// ECON.WEEKLY_SERVICE — exchange-rate factor cap (`2.0`).
pub const FX_FACTOR_MAX_BPS: i32 = 20_000;
/// ECON.WEEKLY_SERVICE — weeks are approximated as 52 for the annualised stress ratio.
pub const WEEKS_PER_YEAR: i64 = 52;
/// ECON.RESTRUCTURING — projected service / revenue gate (75%).
pub const RESTRUCTURING_GATE_BPS: i32 = 7_500;

/// ECON.INFLATION_QUARTER — neutral quarterly print (2% annual target / 4 ≈ 50 bps? The ring
/// averages four quarterly prints; the neutral quarterly print is fixed at 50 bps so a neutral
/// year averages 2%.)
pub const NEUTRAL_INFLATION_Q_BPS: i32 = 50;
/// ECON.INFLATION_QUARTER — neutral policy rate 4% and neutral total tax rate 30%.
pub const NEUTRAL_POLICY_RATE_BPS: i32 = 400;
pub const NEUTRAL_TAX_RATE_BPS: i32 = 3_000;
/// ECON.INFLATION_QUARTER — output floor / ceiling for one quarterly print.
pub const INFLATION_Q_MIN_BPS: i32 = -200;
pub const INFLATION_Q_MAX_BPS: i32 = 2_500;
/// ECON.GROWTH_QUARTER — bounds for one quarterly real GDP growth print.
pub const GROWTH_Q_MIN_BPS: i32 = -300;
pub const GROWTH_Q_MAX_BPS: i32 = 400;
/// ECON.GROWTH_QUARTER — keyed shock range in bps per quarter (inclusive −10..=+10).
pub const GROWTH_SHOCK_RANGE_BPS: u32 = 10;

/// Cycle stages stored in `CountryArena::cycle_stage`.
pub const CYCLE_RECOVERY: u8 = 0;
pub const CYCLE_EXPANSION: u8 = 1;
pub const CYCLE_SLOWDOWN: u8 = 2;
pub const CYCLE_RECESSION: u8 = 3;

/// Debt / GDP as a signed Q32.32 ratio, rounded half away from zero. A non-positive GDP yields 0.
#[inline]
pub fn debt_to_gdp_q32(debt_cents: i64, gdp_cents: i64) -> Q32 {
    if debt_cents <= 0 || gdp_cents <= 0 {
        return 0;
    }
    let num = (i128::from(debt_cents) << 32) + i128::from(gdp_cents) / 2;
    let q = num / i128::from(gdp_cents);
    q.clamp(0, i128::from(i64::MAX)) as Q32
}

/// ECON.INTEREST_RATE (Appendix B card 1):
///
/// `interest = clamp( debt/GDP × 10 + 0.33 × policy_rate + 5 × threat + 0.1 × crisis_tension, 0.8, 50 )`
///
/// in percentage points; returned as bps (11.65% → `Bps(1165)`). `threat` and `tension` are
/// 0..=10_000 bps ("0.8" = 8000).
pub fn interest_rate_bps(
    debt_gdp: Q32,
    policy_rate_bps: Bps,
    threat_bps: Bps,
    tension_bps: Bps,
) -> Bps {
    // debt/GDP × 10 percentage points = ratio × 1000 bps.
    let debt_term = mul_q32(1_000, debt_gdp);
    // 0.33 × policy_rate (bps in → bps out).
    let policy_term = mul_bps(i64::from(policy_rate_bps.0), Bps(3_300));
    // 5 × threat (threat 0.8 = 8000 → 4 pp = 400 bps).
    let threat_term = mul_bps(i64::from(threat_bps.0), Bps(500));
    // 0.1 × tension (tension 0.5 = 5000 → 0.05 pp = 5 bps).
    let tension_term = mul_bps(i64::from(tension_bps.0), Bps(10));
    let total = debt_term
        .saturating_add(policy_term)
        .saturating_add(threat_term)
        .saturating_add(tension_term);
    Bps(total.clamp(i64::from(INTEREST_MIN_BPS), i64::from(INTEREST_MAX_BPS)) as i32)
}

/// ECON.WEEKLY_SERVICE (Appendix B card 1):
///
/// `weekly_service = debt × 0.00019 × interest × fx_factor` (fx_factor ≤ 2).
///
/// `interest_bps` is the interest rate in bps (11.65% → 1165); `fx_bps` is the exchange-rate
/// factor (1.0 → 10_000, capped at 20_000). Rounds half away from zero on the magnitude.
pub fn weekly_debt_service(debt: Cents, interest_bps: Bps, fx_bps: Bps) -> Cents {
    let fx = i128::from(fx_bps.0.clamp(0, FX_FACTOR_MAX_BPS));
    let interest = i128::from(interest_bps.0.max(0));
    let negative = debt.0 < 0;
    let num = i128::from(debt.0.unsigned_abs()) * WEEKLY_SERVICE_NUM * interest * fx;
    let mag = (num + WEEKLY_SERVICE_DEN / 2) / WEEKLY_SERVICE_DEN;
    let signed = if negative { -mag } else { mag };
    Cents(signed.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
}

/// Annualised service bill (52 weekly payments) used by the restructuring gate and growth drag.
#[inline]
pub fn annual_debt_service(weekly: Cents) -> Cents {
    Cents(weekly.0.saturating_mul(WEEKS_PER_YEAR))
}

/// ECON.RESTRUCTURING (Appendix B card 2): the crisis gate opens when
/// `projected_service / revenue ≥ 0.75` (7500 bps). `revenue` ≤ 0 is treated as 1 cent.
pub fn restructuring_ratio_bps(projected_service: Cents, revenue: Cents) -> Bps {
    let den = revenue.0.max(1);
    let num = i128::from(projected_service.0.max(0)) * 10_000;
    let bps = (num + i128::from(den) / 2) / i128::from(den);
    Bps(bps.clamp(0, i128::from(i32::MAX)) as i32)
}

/// True when the restructuring gate fires (ratio ≥ 7500 bps).
#[inline]
pub fn restructuring_due(projected_service: Cents, revenue: Cents) -> bool {
    restructuring_ratio_bps(projected_service, revenue).0 >= RESTRUCTURING_GATE_BPS
}

/// Inputs to ECON.GROWTH_QUARTER (all in bps).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GrowthInputs {
    /// Potential quarterly growth = annual potential × 2500 bps.
    pub potential_q_bps: Bps,
    pub stability_bps: Bps,
    /// Annual debt service as bps of GDP.
    pub service_burden_bps: Bps,
    pub policy_rate_bps: Bps,
    pub cycle_stage: u8,
}

/// ECON.GROWTH_QUARTER — deterministic quarterly real GDP growth before the keyed shock:
///
/// `base = potential_q + 0.01 × (stability − 5000) − 0.1 × service_burden − 0.05 × max(policy − 400, 0) + cycle_term`
///
/// cycle terms: Recovery +10, Expansion +5, Slowdown −10, Recession −25 bps. Clamped to
/// `[−300, 400]` bps.
pub fn quarter_growth_bps(g: &GrowthInputs) -> Bps {
    let stability_term = mul_bps(i64::from(g.stability_bps.0) - 5_000, Bps(100));
    let service_term = mul_bps(i64::from(g.service_burden_bps.0.max(0)), Bps(1_000));
    let policy_gap = i64::from(g.policy_rate_bps.0) - i64::from(NEUTRAL_POLICY_RATE_BPS);
    let policy_term = mul_bps(policy_gap.max(0), Bps(500));
    let cycle_term: i64 = match g.cycle_stage {
        CYCLE_RECOVERY => 10,
        CYCLE_EXPANSION => 5,
        CYCLE_SLOWDOWN => -10,
        CYCLE_RECESSION => -25,
        _ => 0,
    };
    let total = i64::from(g.potential_q_bps.0)
        .saturating_add(stability_term)
        .saturating_sub(service_term)
        .saturating_sub(policy_term)
        .saturating_add(cycle_term);
    Bps(total.clamp(i64::from(GROWTH_Q_MIN_BPS), i64::from(GROWTH_Q_MAX_BPS)) as i32)
}

/// ECON.CYCLE_STAGE — derive the cycle stage from the quarter's growth print:
/// growth > potential + 25 → Expansion; growth > potential → Recovery; growth > 0 → Slowdown;
/// otherwise Recession.
pub fn cycle_stage_for(growth_q_bps: Bps, potential_q_bps: Bps) -> u8 {
    let g = growth_q_bps.0;
    let p = potential_q_bps.0;
    if g > p.saturating_add(25) {
        CYCLE_EXPANSION
    } else if g > p {
        CYCLE_RECOVERY
    } else if g > 0 {
        CYCLE_SLOWDOWN
    } else {
        CYCLE_RECESSION
    }
}

/// The six quarterly inflation drivers named in Appendix B card 3.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InflationDrivers {
    pub gdp_growth_q_bps: Bps,
    pub potential_q_bps: Bps,
    pub tax_rate_bps: Bps,
    pub policy_rate_bps: Bps,
    pub cycle_stage: u8,
    /// Monthly budget balance as bps of revenue (surplus positive, deficit negative).
    pub balance_bps: Bps,
    /// Exchange-rate factor in bps (10_000 = stable; above = weaker currency).
    pub fx_bps: Bps,
}

/// ECON.INFLATION_QUARTER (Appendix B card 3) — one quarterly print in bps:
///
/// `π_q = 50 + 2 × (growth_q − potential_q) − 0.10 × (tax_rate − 3000) − 0.25 × (policy − 400)
///        + cycle_term − 0.05 × balance_bps + 0.02 × (fx − 10_000)`
///
/// cycle terms: Recovery −10, Expansion 0, Slowdown +15, Recession −25. Clamped to
/// `[−200, 2500]` bps. The annual figure is the mean of four consecutive prints.
pub fn quarterly_inflation_bps(d: &InflationDrivers) -> Bps {
    let growth_gap = i64::from(d.gdp_growth_q_bps.0) - i64::from(d.potential_q_bps.0);
    let growth_term = 2 * growth_gap;
    let tax_term = mul_bps(
        i64::from(d.tax_rate_bps.0) - i64::from(NEUTRAL_TAX_RATE_BPS),
        Bps(1_000),
    );
    let policy_gap = i64::from(d.policy_rate_bps.0) - i64::from(NEUTRAL_POLICY_RATE_BPS);
    let policy_term = mul_bps(policy_gap, Bps(2_500));
    let cycle_term: i64 = match d.cycle_stage {
        CYCLE_RECOVERY => -10,
        CYCLE_EXPANSION => 0,
        CYCLE_SLOWDOWN => 15,
        CYCLE_RECESSION => -25,
        _ => 0,
    };
    let balance_term = mul_bps(i64::from(d.balance_bps.0), Bps(500));
    let fx_term = mul_bps(i64::from(d.fx_bps.0) - 10_000, Bps(200));
    let total = i64::from(NEUTRAL_INFLATION_Q_BPS)
        .saturating_add(growth_term)
        .saturating_sub(tax_term)
        .saturating_sub(policy_term)
        .saturating_add(cycle_term)
        .saturating_sub(balance_term)
        .saturating_add(fx_term);
    Bps(total.clamp(
        i64::from(INFLATION_Q_MIN_BPS),
        i64::from(INFLATION_Q_MAX_BPS),
    ) as i32)
}

/// ECON.INFLATION_ANNUAL (Appendix B card 3): mean of the four-print ring, rounded half away
/// from zero via [`div_round`].
#[inline]
pub fn annual_inflation_bps(ring: [Bps; 4]) -> Bps {
    let sum: i64 = ring.iter().map(|b| i64::from(b.0)).sum();
    Bps(div_round(sum, 4) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debt_ratio_rounds_to_q32() {
        // 600 / 1000 = 0.6; Q32.32(0.6) = 2576980378 (rounded from .6).
        assert_eq!(debt_to_gdp_q32(600, 1_000), 2_576_980_378);
        assert_eq!(debt_to_gdp_q32(0, 1_000), 0);
        assert_eq!(debt_to_gdp_q32(100, 0), 0);
        // mul_q32(1000, ratio) recovers 600 bps.
        assert_eq!(mul_q32(1_000, debt_to_gdp_q32(600, 1_000)), 600);
    }
}
