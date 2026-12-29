//! 01 Economy — Phase 1 v1.0 economy core (Appendix B cards 1–3):
//!
//! * Weekly (Mondays): debt service at the endogenous interest rate; paid from treasury, or
//!   capitalised into debt when treasury cannot cover it.
//! * Monthly (staggered country slot day): budget close — tax revenue on 1/12 of GDP against the
//!   baseline spending envelope; surplus builds treasury, deficit drains treasury then debt.
//!   Records the balance in bps of revenue and the restructuring gate (service/revenue ≥ 75%).
//! * Quarterly (staggered in Mar/Jun/Sep/Dec): GDP revision from potential growth, stability,
//!   debt-service burden, policy rate, cycle stage and a keyed shock; cycle stage; one
//!   quarterly inflation print pushed into the four-quarter ring.
//!
//! All formulas live in [`crate::economy`] and are locked by `tests/parity_economy.rs`.

use crate::calendar::RedlineTick;
use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Micro, div_round, mul_bps};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::economy::{self, GrowthInputs, InflationDrivers};
use crate::world::World;

/// Local RNG purpose: quarterly GDP shock per country.
pub const PURP_ECONOMY_GROWTH: u16 = 6;

/// One country's fiscal patch for the tick. All amounts are deltas applied by the merge step.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct EconomyPatch {
    pub slot: u32,
    pub treasury_delta: Cents,
    pub debt_delta: Cents,
    pub pp_delta: i32,
    pub gdp_delta_micro: Micro,
    /// Set on the monthly budget close: balance in bps of monthly revenue.
    pub balance_bps: Option<Bps>,
    /// Set on the quarterly print: new quarterly inflation in bps.
    pub inflation_q: Option<Bps>,
    /// Set on the quarterly revision: cycle stage (0..=3).
    pub cycle_stage: Option<u8>,
    /// Set on the monthly close: 1 when the restructuring gate fires, 0 otherwise.
    pub restructuring_flag: Option<u8>,
}

/// Active countries: every alive slot (the economy runs for the whole live set).
pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.country_slots.iter_alive().collect()
}

pub fn eval(world: &World, slot: u32, cx: &TickCtx) -> EconomyPatch {
    let s = slot as usize;
    let day = cx.day();
    let mut patch = EconomyPatch {
        slot,
        ..EconomyPatch::default()
    };

    // Nothing is due for this country today: skip the formula work entirely (the phase is
    // planned daily but weekly / monthly-staggered / quarterly-staggered steps are rare).
    let weekly = day.is_weekly();
    let monthly = day.is_stagger_day(slot);
    let quarterly = day.is_quarter_slot_day(slot);
    if !weekly && !monthly && !quarterly {
        return patch;
    }

    let c = &world.countries;
    let modifiers = crate::policy::policy_modifiers(world, s, cx.tick);
    let gdp_micro = c.gdp_micro[s].0;
    let gdp_cents = div_round(gdp_micro, 10_000).max(1);
    let debt = c.debt[s].0.max(0);
    let tax_rate = Bps(c.tax_corp[s].0.saturating_add(c.tax_pop[s].0));

    // Interest rate (card 1) and the weekly service bill.
    let debt_gdp = economy::debt_to_gdp_q32(debt, gdp_cents);
    let interest =
        economy::interest_rate_bps(debt_gdp, c.policy_rate[s], c.threat[s], c.tension[s]);
    let weekly_service = economy::weekly_debt_service(Cents(debt), interest, c.fx_factor[s]);
    let annual_service = economy::annual_debt_service(weekly_service);
    let base_annual_revenue = mul_bps(gdp_cents, tax_rate);
    // Corruption leaks revenue: collection efficiency = 10 000 − corruption_bps.
    let efficiency = crate::corruption::collection_efficiency_bps(c.corruption_bps[s].0);
    let annual_revenue = mul_bps(base_annual_revenue, Bps(efficiency));

    // Cash flow accumulates this tick's weekly service and monthly balance before it is
    // settled against treasury (then debt) in one pass — one deterministic outcome per tick.
    let mut cashflow: i64 = 0;
    if weekly && weekly_service.0 > 0 {
        cashflow = cashflow.saturating_sub(weekly_service.0);
    }

    // Monthly budget close on the country's staggered day.
    if monthly {
        let monthly_revenue = div_round(annual_revenue, 12);
        let spend_bps = Bps(c.baseline_spend[s]
            .0
            .saturating_add(modifiers.spending_offset_bps)
            .clamp(500, 15_000));
        let monthly_spending = mul_bps(monthly_revenue, spend_bps);
        let balance = monthly_revenue.saturating_sub(monthly_spending);
        cashflow = cashflow.saturating_add(balance);
        patch.pp_delta = c.stability[s].0 / 1_000;
        let balance_bps = if monthly_revenue > 0 {
            div_round(balance.saturating_mul(10_000), monthly_revenue)
        } else {
            0
        };
        patch.balance_bps = Some(Bps(balance_bps as i32));
        patch.restructuring_flag = Some(
            if economy::restructuring_due(annual_service, Cents(annual_revenue)) {
                1
            } else {
                0
            },
        );
    }

    // Settle the tick's cash flow against treasury, then capitalise any shortfall into debt.
    if cashflow >= 0 {
        patch.treasury_delta = Cents(cashflow);
    } else {
        let need = cashflow.saturating_neg();
        let treasury = c.treasury[s].0.max(0);
        if treasury >= need {
            patch.treasury_delta = Cents(-need);
        } else {
            patch.treasury_delta = Cents(-treasury);
            patch.debt_delta = Cents(need - treasury);
        }
    }

    // Quarterly revision in the country's staggered quarter day (Mar / Jun / Sep / Dec).
    if quarterly {
        let potential_q_i64 = mul_bps(i64::from(c.potential_growth[s].0), Bps(2_500));
        let potential_q = Bps(potential_q_i64.clamp(0, i64::from(i32::MAX)) as i32);
        let burden_i64 = div_round(annual_service.0.saturating_mul(10_000), gdp_cents);
        let burden = Bps(burden_i64.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        let growth_base = economy::quarter_growth_bps(&GrowthInputs {
            potential_q_bps: potential_q,
            stability_bps: c.stability[s],
            service_burden_bps: burden,
            policy_rate_bps: c.policy_rate[s],
            cycle_stage: c.cycle_stage[s],
        });
        let shock =
            substream(cx.seed, cx.tick, slot, PURP_ECONOMY_GROWTH).next_below(21) as i32 - 10;
        let growth = Bps((growth_base.0 + modifiers.growth_bps + shock)
            .clamp(economy::GROWTH_Q_MIN_BPS, economy::GROWTH_Q_MAX_BPS));
        patch.gdp_delta_micro = Micro(mul_bps(gdp_micro, Bps(growth.0)));
        let stage = economy::cycle_stage_for(growth, potential_q);
        patch.cycle_stage = Some(stage);
        let pi = economy::quarterly_inflation_bps(&InflationDrivers {
            gdp_growth_q_bps: growth,
            potential_q_bps: potential_q,
            tax_rate_bps: tax_rate,
            policy_rate_bps: c.policy_rate[s],
            cycle_stage: stage,
            balance_bps: c.last_balance_bps[s],
            fx_bps: c.fx_factor[s],
        });
        patch.inflation_q = Some(Bps((pi.0 + modifiers.inflation_bps)
            .clamp(economy::INFLATION_Q_MIN_BPS, economy::INFLATION_Q_MAX_BPS)));
    }

    patch
}

pub fn merge(world: &mut World, patches: Vec<EconomyPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(
        patches.windows(2).all(|w| w[0].slot < w[1].slot),
        "economy patches must merge in ascending slot order"
    );
    let day = cx.day();
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        let c = &mut world.countries;
        c.treasury[s] = c.treasury[s]
            .saturating_add(p.treasury_delta)
            .clamp(Cents(0), Cents(i64::MAX));
        if p.debt_delta.0 != 0 {
            c.debt[s] = c.debt[s]
                .saturating_add(p.debt_delta)
                .clamp(Cents(0), Cents(i64::MAX));
        }
        c.gdp_micro[s] = c.gdp_micro[s].saturating_add(p.gdp_delta_micro);
        if p.pp_delta != 0 {
            c.pp[s] = c.pp[s].saturating_add(p.pp_delta).clamp(0, 5_000);
        }
        if let Some(b) = p.balance_bps {
            c.last_balance_bps[s] = b;
        }
        if let Some(flag) = p.restructuring_flag {
            c.restructuring_flag[s] = flag;
            if flag == 1 {
                signals = signals.saturating_add(1);
            }
        }
        if let Some(stage) = p.cycle_stage {
            c.cycle_stage[s] = stage;
        }
        if let Some(pi) = p.inflation_q {
            let head = (c.inflation_head[s] as usize + 1) % 4;
            c.inflation_head[s] = head as u8;
            c.inflation_ring[head][s] = pi;
        }
        if day.is_stagger_day(p.slot) {
            signals = signals.saturating_add(1);
        }
        c.dirty.set(p.slot);
    }
    let alive: Vec<u32> = world.country_slots.iter_alive().collect();
    for slot in alive {
        crate::industry::advance_production_day(world, slot as usize);
    }
    MergeOutcome { signals }
}
