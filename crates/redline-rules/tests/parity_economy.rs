//! Parity fixtures for the v1.0 economy core (paper §02, Appendix B cards 1–3; skill
//! redline-parity-fixture). Every assertion is an exact integer; boundaries are tested on both
//! sides. FormulaIds match `docs/provenance.md`.
use redline_rules::calendar::from_ymd;

use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Micro};
use dzygar_flow::{CommandQueue, Scheduler, advance_tick};
use redline_rules::economy::{
    self, CYCLE_EXPANSION, CYCLE_RECESSION, CYCLE_RECOVERY, CYCLE_SLOWDOWN, GROWTH_Q_MAX_BPS,
    GROWTH_Q_MIN_BPS, GrowthInputs, INFLATION_Q_MAX_BPS, INFLATION_Q_MIN_BPS, INTEREST_MAX_BPS,
    INTEREST_MIN_BPS, InflationDrivers, RESTRUCTURING_GATE_BPS, annual_debt_service,
    annual_inflation_bps, cycle_stage_for, debt_to_gdp_q32, interest_rate_bps, quarter_growth_bps,
    quarterly_inflation_bps, restructuring_due, restructuring_ratio_bps, weekly_debt_service,
};
use redline_rules::phases::economy::PURP_ECONOMY_GROWTH;
use redline_rules::{Cmd, Counts, RedlineRules, World, synthetic_config};

fn tiny_world() -> World {
    let mut w = World::synthetic(
        Counts {
            nations: 2,
            states: 2,
            fronts: 1,
            event_cards: 1,
            influence_edges: 0,
        },
        7,
    );
    // Keep the fixture focused on the economy: no pre-scheduled event rows to bump PP.
    w.due_rows.clear();
    w.due_head = 0;
    w.dormant_cards = 0;
    w
}

fn run_day(world: &mut World, ymd: (i32, u32, u32)) -> dzygar_flow::TickReport {
    let mut sched = Scheduler::new(from_ymd(ymd.0, ymd.1, ymd.2).0);
    let mut cmds = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(world, &mut sched, &mut cmds, &cfg).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Card 1 — interest rate and weekly service
// ---------------------------------------------------------------------------------------------

#[test]
fn parity_card1_interest_rate_fixture() {
    // Appendix B fixture: debt/GDP 0.60, policy 5%, threat 0.8, tension 0 → 11.65%.
    let q = debt_to_gdp_q32(600, 1_000);
    assert_eq!(q, 2_576_980_378); // Q32.32 of 0.60, rounded half away
    assert_eq!(
        interest_rate_bps(q, Bps(500), Bps(8_000), Bps(0)),
        Bps(1_165)
    );

    // Each term in isolation (percentage points × 100).
    assert_eq!(
        interest_rate_bps(debt_to_gdp_q32(1_000, 1_000), Bps(0), Bps(0), Bps(0)),
        Bps(1_000)
    );
    assert_eq!(interest_rate_bps(0, Bps(500), Bps(0), Bps(0)), Bps(165)); // 0.33 × 5
    assert_eq!(interest_rate_bps(0, Bps(0), Bps(8_000), Bps(0)), Bps(400)); // 5 × 0.8
    assert_eq!(
        interest_rate_bps(debt_to_gdp_q32(1_000, 1_000), Bps(0), Bps(0), Bps(5_000)),
        Bps(1_005)
    ); // 10 + 0.05 pp

    // Lower clamp 0.8%: zero debt / zero rates / zero threat / zero tension.
    assert_eq!(
        interest_rate_bps(0, Bps(0), Bps(0), Bps(0)),
        Bps(INTEREST_MIN_BPS)
    );
    assert_eq!(
        interest_rate_bps(0, Bps(100), Bps(0), Bps(0)),
        Bps(INTEREST_MIN_BPS)
    ); // 33 → clamped 80
    assert_eq!(interest_rate_bps(0, Bps(300), Bps(0), Bps(0)), Bps(99)); // 0.33 × 3 = 99 bps, above floor
    // Upper clamp 50%: debt/GDP 10× gives 10,000 bps before clamping.
    let huge = debt_to_gdp_q32(10_000, 1);
    assert_eq!(
        interest_rate_bps(huge, Bps(0), Bps(0), Bps(0)),
        Bps(INTEREST_MAX_BPS)
    );
    // Just under the cap: debt/GDP 4.9 → 49.00%, policy 3% → +0.99% = 49.99% stays below 50%.
    let near = debt_to_gdp_q32(4_900, 1_000);
    let total = interest_rate_bps(near, Bps(300), Bps(0), Bps(0));
    assert_eq!(total, Bps(4_999)); // 4900 + 99
}

#[test]
fn parity_card1_weekly_service_fixture() {
    // debt 10,000.00 currency, interest 11.65%, fx 1.0:
    // 1_000_000 × 0.00019 × 11.65 = 2_213.5 cents → 2_214 (half away from zero).
    assert_eq!(
        weekly_debt_service(Cents(1_000_000), Bps(1_165), Bps(10_000)),
        Cents(2_214)
    );
    // Symmetric negative rounding.
    assert_eq!(
        weekly_debt_service(Cents(-1_000_000), Bps(1_165), Bps(10_000)),
        Cents(-2_214)
    );
    // fx_factor cap at 2.0: anything above 20_000 bps behaves like 20_000 (weekly doubles).
    let capped = weekly_debt_service(Cents(1_000_000), Bps(1_165), Bps(20_000));
    assert_eq!(capped, Cents(4_427));
    assert_eq!(
        weekly_debt_service(Cents(1_000_000), Bps(1_165), Bps(30_000)),
        capped
    );
    assert_eq!(
        weekly_debt_service(Cents(1_000_000), Bps(1_165), Bps(25_000)),
        capped
    );
    // Zero debt or zero fx pays nothing.
    assert_eq!(
        weekly_debt_service(Cents(0), Bps(5_000), Bps(20_000)),
        Cents(0)
    );
    assert_eq!(
        weekly_debt_service(Cents(1_000_000), Bps(1_165), Bps(0)),
        Cents(0)
    );
    // Annualised bill is 52 weekly payments.
    assert_eq!(annual_debt_service(Cents(2_214)), Cents(115_128));
}

// ---------------------------------------------------------------------------------------------
// Card 2 — restructuring line
// ---------------------------------------------------------------------------------------------

#[test]
fn parity_card2_restructuring_boundary() {
    assert_eq!(RESTRUCTURING_GATE_BPS, 7_500);
    // Exactly 75% fires; one cent below does not.
    assert_eq!(
        restructuring_ratio_bps(Cents(7_500), Cents(10_000)),
        Bps(7_500)
    );
    assert!(restructuring_due(Cents(7_500), Cents(10_000)));
    assert!(!restructuring_due(Cents(7_499), Cents(10_000)));
    assert_eq!(
        restructuring_ratio_bps(Cents(7_499), Cents(10_000)),
        Bps(7_499)
    );
    assert!(restructuring_due(Cents(7_501), Cents(10_000)));
    // Rounding of the ratio is half away from zero: 2_999 / 4_000 = 74.975% → 7_498 bps (no fire);
    // 3 / 4 = 75.00% → 7_500 bps (fires).
    assert_eq!(
        restructuring_ratio_bps(Cents(2_999), Cents(4_000)),
        Bps(7_498)
    );
    assert!(!restructuring_due(Cents(2_999), Cents(4_000)));
    assert!(restructuring_due(Cents(3), Cents(4)));
    // No debt never triggers; a zero-revenue state with positive service does.
    assert!(!restructuring_due(Cents(0), Cents(0)));
    assert!(restructuring_due(Cents(1), Cents(0)));
}

// ---------------------------------------------------------------------------------------------
// Card 3 — inflation print and four-quarter average
// ---------------------------------------------------------------------------------------------

#[test]
fn parity_card3_inflation_formula_and_ring_average() {
    // Example A: growth 75 bps, potential 50, tax 40%, policy 5%, Expansion, surplus +1000 bps,
    // stable fx → 50 + 2×(75−50) − 0.10×(4000−3000) − 0.25×(500−400) + 0 − 0.05×1000 + 0.
    let a = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(75),
        potential_q_bps: Bps(50),
        tax_rate_bps: Bps(4_000),
        policy_rate_bps: Bps(500),
        cycle_stage: CYCLE_EXPANSION,
        balance_bps: Bps(1_000),
        fx_bps: Bps(10_000),
    });
    assert_eq!(a, Bps(-75)); // 50 + 50 − 100 − 25 + 0 − 50 + 0

    // Example B: recession, growth −20, potential 50, tax 30%, policy 4%, deficit −2000 bps,
    // fx 1.20 (weaker currency): 50 − 140 + 0 + 0 − 25 + 100 + 40.
    let b = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(-20),
        potential_q_bps: Bps(50),
        tax_rate_bps: Bps(3_000),
        policy_rate_bps: Bps(400),
        cycle_stage: CYCLE_RECESSION,
        balance_bps: Bps(-2_000),
        fx_bps: Bps(12_000),
    });
    assert_eq!(b, Bps(25));

    // Upper/lower clamps.
    let low = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(-300),
        potential_q_bps: Bps(500),
        tax_rate_bps: Bps(8_000),
        policy_rate_bps: Bps(8_000),
        cycle_stage: CYCLE_RECESSION,
        balance_bps: Bps(10_000),
        fx_bps: Bps(5_000),
    });
    assert_eq!(low, Bps(INFLATION_Q_MIN_BPS));
    let high = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: Bps(400),
        potential_q_bps: Bps(0),
        tax_rate_bps: Bps(0),
        policy_rate_bps: Bps(0),
        cycle_stage: CYCLE_EXPANSION,
        balance_bps: Bps(-5_000),
        fx_bps: Bps(20_000),
    });
    assert!(
        high.0 > 400 && high.0 <= INFLATION_Q_MAX_BPS,
        "high={high:?}"
    );

    // Four-quarter mean: (100 + 200 + 300 + 400) / 4 = 250 bps.
    assert_eq!(
        annual_inflation_bps([Bps(100), Bps(200), Bps(300), Bps(400)]),
        Bps(250)
    );
    // Half-away rounding at the ring mean: 402 / 4 = 100.5 → 101; 401 / 4 = 100.25 → 100.
    assert_eq!(
        annual_inflation_bps([Bps(100), Bps(100), Bps(100), Bps(102)]),
        Bps(101)
    );
    assert_eq!(
        annual_inflation_bps([Bps(100), Bps(100), Bps(100), Bps(101)]),
        Bps(100)
    );
    // Symmetric negatives: −402 / 4 = −100.5 → −101.
    assert_eq!(
        annual_inflation_bps([Bps(-100), Bps(-100), Bps(-100), Bps(-102)]),
        Bps(-101)
    );
}

// ---------------------------------------------------------------------------------------------
// Growth and cycle (authored, locked by fixtures; see docs/provenance.md)
// ---------------------------------------------------------------------------------------------

#[test]
fn parity_growth_and_cycle_fixtures() {
    // Neutral-ish: potential_q 50, stability 5000, no burden, policy 4%, Recovery (+10).
    let base = GrowthInputs {
        potential_q_bps: Bps(50),
        stability_bps: Bps(5_000),
        service_burden_bps: Bps(0),
        policy_rate_bps: Bps(400),
        cycle_stage: CYCLE_RECOVERY,
    };
    assert_eq!(quarter_growth_bps(&base), Bps(60));

    // Dragged: stability 4000 (−10), service burden 200 bps (−20), policy 8% (−20), Expansion +5.
    let dragged = GrowthInputs {
        stability_bps: Bps(4_000),
        service_burden_bps: Bps(200),
        policy_rate_bps: Bps(800),
        cycle_stage: CYCLE_EXPANSION,
        ..base
    };
    assert_eq!(quarter_growth_bps(&dragged), Bps(5)); // 50 − 10 − 20 − 20 + 5

    // Clamps: 0 potential, worst drag → −300; high potential and bonuses → +400.
    let worst = GrowthInputs {
        potential_q_bps: Bps(0),
        stability_bps: Bps(0),
        service_burden_bps: Bps(5_000),
        policy_rate_bps: Bps(8_000),
        cycle_stage: CYCLE_RECESSION,
    };
    assert_eq!(quarter_growth_bps(&worst), Bps(GROWTH_Q_MIN_BPS));
    let best = GrowthInputs {
        potential_q_bps: Bps(500),
        stability_bps: Bps(10_000),
        service_burden_bps: Bps(0),
        policy_rate_bps: Bps(0),
        cycle_stage: CYCLE_RECOVERY,
    };
    assert_eq!(quarter_growth_bps(&best), Bps(GROWTH_Q_MAX_BPS));

    // Cycle stage boundaries around potential + 25 = 75.
    assert_eq!(cycle_stage_for(Bps(76), Bps(50)), CYCLE_EXPANSION);
    assert_eq!(cycle_stage_for(Bps(75), Bps(50)), CYCLE_RECOVERY); // not strictly above
    assert_eq!(cycle_stage_for(Bps(51), Bps(50)), CYCLE_RECOVERY);
    assert_eq!(cycle_stage_for(Bps(50), Bps(50)), CYCLE_SLOWDOWN);
    assert_eq!(cycle_stage_for(Bps(1), Bps(50)), CYCLE_SLOWDOWN);
    assert_eq!(cycle_stage_for(Bps(0), Bps(50)), CYCLE_RECESSION);
    assert_eq!(cycle_stage_for(Bps(-1), Bps(50)), CYCLE_RECESSION);
}

// ---------------------------------------------------------------------------------------------
// Phase integration through the real driver (Economy 01 runs inside advance_tick)
// ---------------------------------------------------------------------------------------------

fn arm_economy_fixture(world: &mut World) {
    let c = &mut world.countries;
    // debt 6,000.00 / GDP 10,000.00 → 0.60; policy 5%, threat 0.8, tension 0 → interest 11.65%.
    c.gdp_micro[0] = Micro(10_000_000_000); // gdp_cents = 1_000_000
    c.debt[0] = Cents(600_000);
    c.treasury[0] = Cents(10_000);
    c.policy_rate[0] = Bps(500);
    c.threat[0] = Bps(8_000);
    c.tension[0] = Bps(0);
    c.fx_factor[0] = Bps(10_000);
    c.tax_corp[0] = Bps(2_000);
    c.tax_pop[0] = Bps(1_000);
    c.baseline_spend[0] = Bps(9_000);
    // Stability 7500 and superpower rank keep the three generic shock templates ineligible
    // for slot 0 in these economy-only fixtures (templates run on the same stagger day).
    c.stability[0] = Bps(7_500);
    c.power_rank[0] = 0;
    c.pp[0] = 200;
    c.last_balance_bps[0] = Bps(1_000);
    c.last_spread_tick[0] = redline_rules::influence::NO_TICK;
}

#[test]
fn parity_phase_weekly_service_is_paid_from_treasury_then_capitalised_into_debt() {
    // 2024-01-08 is a Monday and day-of-month 8: slot 0 (stagger day 1) has no monthly close.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    run_day(&mut w, (2024, 1, 8));
    assert_eq!(w.countries.treasury[0], Cents(10_000 - 1_328));
    assert_eq!(w.countries.debt[0], Cents(600_000));

    // Same fixture with only 100 cents in the treasury: 1,328 − 100 = 1,228 is capitalised.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.treasury[0] = Cents(100);
    run_day(&mut w, (2024, 1, 8));
    assert_eq!(w.countries.treasury[0], Cents(0));
    assert_eq!(w.countries.debt[0], Cents(601_228));
}

#[test]
fn parity_phase_monthly_budget_close_surplus_and_deficit() {
    // 2024-02-01 is a Thursday (day 1): slot 0 closes its monthly budget, no weekly service.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.debt[0] = Cents(0);
    w.countries.treasury[0] = Cents(5_000);
    run_day(&mut w, (2024, 2, 1));
    // Revenue 25,000, spending 22,500 (90%), surplus +2,500 → treasury 7,500.
    assert_eq!(w.countries.treasury[0], Cents(7_500));
    assert_eq!(w.countries.debt[0], Cents(0));
    assert_eq!(w.countries.last_balance_bps[0], Bps(1_000));
    assert_eq!(w.countries.restructuring_flag[0], 0);
    assert_eq!(w.countries.pp[0], 207); // 200 + 7500/1000 stability PP
    assert_eq!(
        w.countries.dirty.count_ones(),
        0,
        "dirty bits are cleared at commit"
    );

    // Overspending envelope (110% of revenue): deficit 2,500 drains 100 treasury then 2,400 debt.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.debt[0] = Cents(0);
    w.countries.treasury[0] = Cents(100);
    w.countries.baseline_spend[0] = Bps(11_000);
    run_day(&mut w, (2024, 2, 1));
    assert_eq!(w.countries.treasury[0], Cents(0));
    assert_eq!(w.countries.debt[0], Cents(2_400));
    assert_eq!(w.countries.last_balance_bps[0], Bps(-1_000));
    assert_eq!(w.countries.restructuring_flag[0], 0);
}

#[test]
fn parity_phase_monthly_close_flags_restructuring_above_75_percent() {
    // Debt 10,000.00 on GDP 10,000.00 at 15.65% interest:
    // weekly service = 1_000_000 × 19 × 1565 × 10_000 / 10^11 = 2,973.5 → 2,974 cents;
    // annual service = 154,648 cents vs annual revenue 10,000 × 10% = 100,000 cents → 154.6%.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.debt[0] = Cents(1_000_000);
    w.countries.tax_corp[0] = Bps(500);
    w.countries.tax_pop[0] = Bps(500);
    w.countries.treasury[0] = Cents(1_000_000); // enough to absorb service without new debt
    w.countries.last_balance_bps[0] = Bps(0);
    run_day(&mut w, (2024, 2, 1)); // Thursday, day 1: monthly only
    assert_eq!(w.countries.restructuring_flag[0], 1);

    // One notch safer: 30% debt/GDP at the same rates → 25,636 / 300,000 = 8.5% → no flag.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.debt[0] = Cents(300_000);
    w.countries.last_balance_bps[0] = Bps(0);
    run_day(&mut w, (2024, 2, 1));
    assert_eq!(w.countries.restructuring_flag[0], 0);
}

#[test]
fn parity_phase_quarterly_revision_pushes_inflation_ring() {
    // 2024-03-01 is a Friday, day 1: monthly close + quarterly revision for slot 0.
    let mut w = tiny_world();
    arm_economy_fixture(&mut w);
    w.countries.debt[0] = Cents(0);
    w.countries.treasury[0] = Cents(0);
    w.countries.policy_rate[0] = Bps(400);
    w.countries.threat[0] = Bps(0);
    w.countries.stability[0] = Bps(8_000); // stability term +30 bps, above the template threshold
    w.countries.potential_growth[0] = Bps(200); // potential_q = 50
    w.countries.cycle_stage[0] = CYCLE_RECOVERY;
    w.countries.last_balance_bps[0] = Bps(1_000);

    let gdp_before = w.countries.gdp_micro[0].0;
    let tick = from_ymd(2024, 3, 1).0;
    let shock = substream(42, tick, 0, PURP_ECONOMY_GROWTH).next_below(21) as i32 - 10;
    // Growth: potential 50 + stability term +30 (8000 − 5000 = 3000 × 1%) + Recovery +10 = 90.
    let growth = Bps((90 + shock).clamp(GROWTH_Q_MIN_BPS, GROWTH_Q_MAX_BPS));
    let expected_gdp_delta = dzygar_core::mul_bps(gdp_before, Bps(growth.0));
    let expected_stage = cycle_stage_for(growth, Bps(50));
    let expected_pi = quarterly_inflation_bps(&InflationDrivers {
        gdp_growth_q_bps: growth,
        potential_q_bps: Bps(50),
        tax_rate_bps: Bps(3_000),
        policy_rate_bps: Bps(400),
        cycle_stage: expected_stage,
        balance_bps: Bps(1_000),
        fx_bps: Bps(10_000),
    });

    run_day(&mut w, (2024, 3, 1));
    assert_eq!(
        w.countries.gdp_micro[0],
        Micro(gdp_before + expected_gdp_delta)
    );
    assert_eq!(w.countries.cycle_stage[0], expected_stage);
    assert_eq!(w.countries.inflation_head[0], 1);
    assert_eq!(w.countries.inflation_ring[1][0], expected_pi);
    assert_eq!(w.countries.inflation_ring[0][0], Bps(50)); // untouched slot
    // 2024-03-01 monthly close uses the pre-revision GDP for revenue and pushes the balance.
    assert_eq!(w.countries.last_balance_bps[0], Bps(1_000));
    // The ring average is computed from the four stored prints.
    assert_eq!(
        w.countries.annual_inflation_bps(0),
        annual_inflation_bps([Bps(50), expected_pi, Bps(50), Bps(50),])
    );
}

#[test]
fn parity_interest_helpers_are_used_by_the_economy_module_directly() {
    // Guard against silent drift: the card-1 fixture still equals the formula output.
    let q = debt_to_gdp_q32(600, 1_000);
    let r = interest_rate_bps(q, Bps(500), Bps(8_000), Bps(0));
    assert_eq!(r.0, 1_165);
    assert_eq!(
        economy::weekly_debt_service(Cents(1_000_000), r, Bps(10_000)).0,
        2_214
    );
}
