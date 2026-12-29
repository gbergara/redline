//! Parity fixtures for the eight authored policy programs (Phase 1 slice; provenance rows
//! `POLICY.*`). Exact integers for cost, immediate effects, duration, slot cap and expiry.
use redline_rules::calendar::from_ymd;

use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents};
use dzygar_flow::{Command, CommandQueue, RejectCode, Scheduler, TickCtx, advance_tick};
use redline_rules::economy::{
    GrowthInputs, InflationDrivers, quarter_growth_bps, quarterly_inflation_bps,
};
use redline_rules::phases::economy::{PURP_ECONOMY_GROWTH, eval as economy_eval};
use redline_rules::policy::{
    POLICIES, POLICY_COUNT, POLICY_SLOTS, PolicyModifiers, enact_policy, policy_def,
    policy_modifiers,
};
use redline_rules::{Cmd, CountryId, RedlineRules, World, synthetic_config};

fn usa() -> CountryId {
    CountryId::new(0, 0)
}

#[test]
fn parity_policy_table_has_eight_programs() {
    assert_eq!(POLICY_COUNT, 8);
    assert_eq!(POLICIES.len(), 8);
    assert_eq!(POLICY_SLOTS, 4);
    // Exact authored costs and durations (provenance POLICY.TABLE).
    let expected = [
        (100, 180),
        (120, 360),
        (80, 180),
        (100, 360),
        (90, 240),
        (100, 360),
        (110, 360),
        (90, 300),
    ];
    for (i, (cost, dur)) in expected.iter().enumerate() {
        let def = policy_def(i as u16 + 1).unwrap();
        assert_eq!(
            (def.cost_pp, def.duration_days),
            (*cost, *dur),
            "policy {}",
            i + 1
        );
    }
    assert!(policy_def(0).is_none());
    assert!(policy_def(9).is_none());
}

#[test]
fn parity_enact_policy_applies_cost_immediate_effects_and_slot() {
    let mut w = World::scenario_s12();
    let start = w.countries.treasury[0].0;
    // Policy 2 · Public Investment Program: 120 PP, −5,000,000 cents, stability +100, 360 days.
    enact_policy(&mut w, usa(), 2, 1_000).unwrap();
    assert_eq!(w.countries.pp[0], 500 - 120);
    assert_eq!(w.countries.treasury[0], Cents(start - 5_000_000));
    assert_eq!(w.countries.stability[0], Bps(6_500 + 100));
    assert_eq!(w.countries.active_policy_id[0][0], 2);
    assert_eq!(w.countries.active_policy_until[0][0], 1_360);

    // Policy 3 · Monetary Tightening: 80 PP, policy rate +200 bps (500 → 700), 180 days.
    enact_policy(&mut w, usa(), 3, 1_000).unwrap();
    assert_eq!(w.countries.pp[0], 500 - 120 - 80);
    assert_eq!(w.countries.policy_rate[0], Bps(700));
    assert_eq!(w.countries.active_policy_id[0][1], 3);
    assert_eq!(w.countries.active_policy_until[0][1], 1_180);

    // Policy 8 · Trade Liberalization: 90 PP, corporate tax −150 bps (2100 → 1950), stability +100.
    enact_policy(&mut w, usa(), 8, 1_000).unwrap();
    assert_eq!(w.countries.tax_corp[0], Bps(1_950));
    assert_eq!(w.countries.stability[0], Bps(6_700));
    assert_eq!(w.countries.pp[0], 500 - 120 - 80 - 90);
}

#[test]
fn parity_enact_policy_treasury_shortfall_goes_to_debt() {
    let mut w = World::scenario_s12();
    w.countries.treasury[0] = Cents(100);
    let debt_before = w.countries.debt[0].0;
    // Policy 7 · Energy Modernization costs 4,000,000 cents: 100 from treasury, rest to debt.
    enact_policy(&mut w, usa(), 7, 10).unwrap();
    assert_eq!(w.countries.treasury[0], Cents(0));
    assert_eq!(w.countries.debt[0], Cents(debt_before + 3_999_900));
}

#[test]
fn parity_enact_policy_rejections_pp_unknown_duplicate_slots() {
    // Insufficient PP: policy 3 costs 80, 79 PP is not enough.
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 79;
    assert_eq!(
        enact_policy(&mut w, usa(), 3, 10),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 80;
    assert_eq!(enact_policy(&mut w, usa(), 3, 10), Ok(()));

    // Unknown policy ids.
    let mut w = World::scenario_s12();
    assert_eq!(
        enact_policy(&mut w, usa(), 0, 10),
        Err(RejectCode::UnknownPolicy)
    );
    assert_eq!(
        enact_policy(&mut w, usa(), 9, 10),
        Err(RejectCode::UnknownPolicy)
    );

    // Already active while the duration has not expired.
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 500;
    enact_policy(&mut w, usa(), 1, 100).unwrap(); // until 280
    assert_eq!(
        enact_policy(&mut w, usa(), 1, 101),
        Err(RejectCode::AlreadyActive)
    );
    assert_eq!(
        enact_policy(&mut w, usa(), 1, 279),
        Err(RejectCode::AlreadyActive)
    );

    // Four slots is the cap; the fifth concurrent program is refused with SlotsFull.
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 1_000;
    for id in 1..=4u16 {
        enact_policy(&mut w, usa(), id, 100).unwrap();
    }
    assert_eq!(
        enact_policy(&mut w, usa(), 5, 100),
        Err(RejectCode::SlotsFull)
    );
    // An expired slot (policy 1 ends at 100 + 180 = 280) is reusable at tick 280.
    assert_eq!(enact_policy(&mut w, usa(), 5, 280), Ok(()));
    // Stale handle is rejected.
    let stale = CountryId::new(0, 4);
    assert_eq!(
        enact_policy(&mut w, stale, 1, 300),
        Err(RejectCode::InvalidTarget)
    );
}

#[test]
fn parity_policy_modifiers_sum_only_live_slots() {
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 1_000;
    // Policy 1: growth −15, inflation −20, spending −500, ends 100+180 = 280.
    enact_policy(&mut w, usa(), 1, 100).unwrap();
    // Policy 2: growth +35, inflation +10, spending +300, ends 100+360 = 460.
    enact_policy(&mut w, usa(), 2, 100).unwrap();
    assert_eq!(
        policy_modifiers(&w, 0, 100),
        PolicyModifiers {
            growth_bps: 20,
            inflation_bps: -10,
            stability_per_month_bps: 0,
            spending_offset_bps: -200
        }
    );
    assert_eq!(
        policy_modifiers(&w, 0, 279),
        PolicyModifiers {
            growth_bps: 20,
            inflation_bps: -10,
            stability_per_month_bps: 0,
            spending_offset_bps: -200
        }
    );
    // Policy 1 expires at tick 280.
    assert_eq!(
        policy_modifiers(&w, 0, 280),
        PolicyModifiers {
            growth_bps: 35,
            inflation_bps: 10,
            stability_per_month_bps: 0,
            spending_offset_bps: 300
        }
    );
    // Policy 2 expires at tick 460.
    assert_eq!(policy_modifiers(&w, 0, 460), PolicyModifiers::default());

    // Policy 5 adds monthly stability +40.
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 500;
    enact_policy(&mut w, usa(), 5, 0).unwrap();
    assert_eq!(policy_modifiers(&w, 0, 239).stability_per_month_bps, 40);
    assert_eq!(policy_modifiers(&w, 0, 240), PolicyModifiers::default());
}

#[test]
fn parity_enact_policy_command_runs_at_the_tick_boundary() {
    let mut w = World::scenario_s12();
    let tick = from_ymd(2024, 1, 3).0; // Wednesday, day 3: no monthly/weekly economy for USA
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    q.push(Command::new(
        0,
        1,
        tick,
        Cmd::EnactPolicy {
            country: usa(),
            policy: 2,
        },
    ));
    let cfg = synthetic_config(42);
    let report = advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(report.rejected, [RejectCode::None; 4]);
    assert_eq!(w.countries.pp[0], 500 - 120);
    assert_eq!(w.countries.treasury[0], Cents(300_000_000 - 5_000_000));
    assert_eq!(w.countries.active_policy_id[0][0], 2);
    assert_eq!(w.countries.active_policy_until[0][0], tick + 360);
}

#[test]
fn parity_policy_modifiers_feed_growth_and_inflation() {
    // USA on its quarterly slot day 2024-03-01 with clean inputs (debt 0, rate 4%, stab 6000).
    let tick = from_ymd(2024, 3, 1).0;
    let cx = TickCtx {
        tick,
        rev: 0,
        seed: 42,
        pack_hash: redline_rules::SYNTHETIC_PACK_HASH,
        rule_version: redline_rules::RULE_VERSION,
        budget: dzygar_flow::TickBudget::unlimited(),
        calendar: redline_rules::REDLINE_CALENDAR,
    };
    let base_world = || {
        let mut w = World::scenario_s12();
        let c = &mut w.countries;
        c.debt[0] = Cents(0);
        c.policy_rate[0] = Bps(400);
        c.threat[0] = Bps(0);
        c.stability[0] = Bps(6_000);
        c.potential_growth[0] = Bps(200);
        c.cycle_stage[0] = redline_rules::economy::CYCLE_RECOVERY;
        c.last_balance_bps[0] = Bps(1_000);
        c.gdp_micro[0] = dzygar_core::Micro(1_000_000_000_000_000_000);
        c.tax_corp[0] = Bps(2_000);
        c.tax_pop[0] = Bps(1_000);
        c.fx_factor[0] = Bps(10_000);
        c.baseline_spend[0] = Bps(9_000);
        w
    };

    // No policy: growth base 70 + shock; inflation from the base print.
    let w_base = base_world();
    let p_base = economy_eval(&w_base, 0, &cx);
    let shock = substream(42, tick, 0, PURP_ECONOMY_GROWTH).next_below(21) as i32 - 10;
    let growth_base = (70 + shock).clamp(-300, 400);
    assert_eq!(
        p_base.gdp_delta_micro.0,
        dzygar_core::mul_bps(w_base.countries.gdp_micro[0].0, Bps(growth_base))
    );
    let stage_base = redline_rules::economy::cycle_stage_for(Bps(growth_base), Bps(50));
    let pi_base = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(growth_base),
        potential_q_bps: Bps(50),
        tax_rate_bps: Bps(3_000),
        policy_rate_bps: Bps(400),
        cycle_stage: stage_base,
        balance_bps: Bps(1_000),
        fx_bps: Bps(10_000),
    });
    assert_eq!(p_base.inflation_q, Some(pi_base));

    // Policy 2 active (growth +35, inflation +10): growth shifts by +35, inflation recomputed
    // from the higher growth print and then offset by +10.
    let mut w_pol = base_world();
    w_pol.countries.pp[0] = 500;
    enact_policy(&mut w_pol, usa(), 2, tick).unwrap();
    let p_pol = economy_eval(&w_pol, 0, &cx);
    // Policy 2 also grants +100 stability immediately, so the stability term rises 10 → 11 bps
    // (stability 6100 vs 6000): base growth becomes 71 before the +35 policy growth modifier.
    let growth_pol = (71 + 35 + shock).clamp(-300, 400);
    assert_eq!(
        p_pol.gdp_delta_micro.0,
        dzygar_core::mul_bps(w_pol.countries.gdp_micro[0].0, Bps(growth_pol))
    );
    let stage_pol = redline_rules::economy::cycle_stage_for(Bps(growth_pol), Bps(50));
    let pi_raw = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(growth_pol),
        potential_q_bps: Bps(50),
        tax_rate_bps: Bps(3_000),
        policy_rate_bps: Bps(400),
        cycle_stage: stage_pol,
        balance_bps: Bps(1_000),
        fx_bps: Bps(10_000),
    });
    let pi_expected = Bps((pi_raw.0 + 10).clamp(-200, 2_500));
    assert_eq!(p_pol.inflation_q, Some(pi_expected));

    // Sanity: pure helpers agree with the formal base numbers (50 + 2×25 ... = 70 growth).
    let g = quarter_growth_bps(&GrowthInputs {
        potential_q_bps: Bps(50),
        stability_bps: Bps(6_000),
        service_burden_bps: Bps(0),
        policy_rate_bps: Bps(400),
        cycle_stage: redline_rules::economy::CYCLE_RECOVERY,
    });
    assert_eq!(g, Bps(70));
}

#[test]
fn parity_policy_table_constants_cover_effects_used_by_tests() {
    // Lock immediate/ongoing numbers for policies referenced above.
    let p2 = policy_def(2).unwrap();
    assert_eq!(p2.immediate.treasury_cents, -5_000_000);
    assert_eq!(p2.immediate.stability_bps, 100);
    assert_eq!(p2.ongoing.growth_bps, 35);
    assert_eq!(p2.ongoing.inflation_bps, 10);
    assert_eq!(p2.ongoing.spending_offset_bps, 300);
    let p3 = policy_def(3).unwrap();
    assert_eq!(p3.immediate.policy_rate_bps, 200);
    assert_eq!(p3.ongoing.inflation_bps, -60);
    let p8 = policy_def(8).unwrap();
    assert_eq!(p8.immediate.tax_corp_bps, -150);
    let p1 = policy_def(1).unwrap();
    assert_eq!(p1.ongoing.spending_offset_bps, -500);
    let p5 = policy_def(5).unwrap();
    assert_eq!(p5.ongoing.stability_per_month_bps, 40);
}
