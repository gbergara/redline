//! Parity fixtures for the six dynamic-history crisis cards (Phase 1 slice): hazard math
//! through `dzygar-events`, weekly cadence, firing inside the window, never-eligible archive
//! and armed-expiry alt-history fallback. Provenance rows `CRISIS.*` in `docs/provenance.md`.
use redline_rules::calendar::{RedlineTick, from_ymd};

use dzygar_core::{Bps, Cents, Micro, Tick};
use dzygar_flow::{CommandQueue, Scheduler, advance_tick};
use redline_rules::crisis::{
    CRISES, CRISIS_COUNT, CrisisCond, cond_met, mtth_eff_days, weekly_hazard_bps,
};
use redline_rules::{Cmd, Counts, RedlineRules, World, synthetic_config};

fn tiny_world(stability: i32) -> World {
    let mut w = World::synthetic(
        Counts {
            nations: 2,
            states: 2,
            fronts: 1,
            event_cards: 1,
            influence_edges: 0,
        },
        42,
    );
    w.due_rows.clear();
    w.due_head = 0;
    w.dormant_cards = 0;
    let c = &mut w.countries;
    c.stability[0] = Bps(stability);
    c.war_support[0] = Bps(5_000);
    c.threat[0] = Bps(0);
    c.fx_factor[0] = Bps(10_000);
    c.cycle_stage[0] = redline_rules::economy::CYCLE_RECOVERY;
    for ring in &mut c.inflation_ring {
        ring[0] = Bps(50);
    }
    c.gdp_micro[0] = Micro(10_000_000_000); // gdp_cents = 1_000_000
    c.debt[0] = Cents(100_000); // 10% of GDP → debt-ratio card never eligible
    c.policy_rate[0] = Bps(400);
    c.potential_growth[0] = Bps(200);
    c.last_balance_bps[0] = Bps(1_000);
    c.baseline_spend[0] = Bps(9_000);
    c.tax_corp[0] = Bps(2_000);
    c.tax_pop[0] = Bps(1_000);
    c.pp[0] = 500;
    w
}

fn first_monday_on_or_after(y: i32, m: u32, d: u32) -> u64 {
    let mut t = from_ymd(y, m, d).0;
    while !Tick(t).is_weekly() {
        t += 1;
    }
    t
}

#[test]
fn parity_crisis_table_windows_and_hazard_math() {
    assert_eq!(CRISES.len(), CRISIS_COUNT);
    // Card 3 (Social unrest): base 200 days, 45..600, inflation-above-300 mod factor 7_000.
    let w = tiny_world(4_000);
    assert!(cond_met(&w, 0, CRISES[3].cond), "stability 4000 < 4800");
    assert_eq!(mtth_eff_days(&w, 0, 3), 200);
    assert_eq!(weekly_hazard_bps(&w, 0, 3), Bps(350)); // 70_000 / 200
    // With annual inflation 400 bps the modifier kicks in: 200 × 0.70 = 140 → 500 bps.
    let mut w_hi = tiny_world(4_000);
    for ring in &mut w_hi.countries.inflation_ring {
        ring[0] = Bps(400);
    }
    assert!(cond_met(&w_hi, 0, CrisisCond::InflationAbove(Bps(300))));
    assert_eq!(mtth_eff_days(&w_hi, 0, 3), 140);
    assert_eq!(weekly_hazard_bps(&w_hi, 0, 3), Bps(500));

    // Card 0 (bond-market stress): only debt/GDP above 90% is eligible.
    let w = tiny_world(5_000);
    assert!(!cond_met(&w, 0, CRISES[0].cond));
    let mut w_debt = tiny_world(5_000);
    w_debt.countries.debt[0] = Cents(910_000); // 91% of 1,000,000 GDP cents
    assert!(cond_met(&w_debt, 0, CRISES[0].cond));
    // 90.00% exactly is not "above".
    let mut w_edge = tiny_world(5_000);
    w_edge.countries.debt[0] = Cents(900_000);
    assert!(!cond_met(&w_edge, 0, CRISES[0].cond));
}

#[test]
fn parity_crisis_not_evaluated_before_earliest_window() {
    // 2000-01-03 is a Monday before every card's earliest tick (2001-01-01).
    let mut w = tiny_world(3_000);
    let start = first_monday_on_or_after(2000, 1, 1);
    assert!(start < CRISES[0].earliest_tick);
    let mut sched = Scheduler::new(start);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.countries.crisis_resolved[0], 0);
    assert_eq!(w.countries.crisis_armed[0], 0);
    assert_eq!(w.countries.crisis_alt[0], 0);
}

#[test]
fn parity_crisis_social_unrest_fires_inside_window_on_a_monday_and_is_deterministic() {
    let run = || {
        let mut w = tiny_world(3_000);
        let start = first_monday_on_or_after(2001, 1, 1);
        let mut sched = Scheduler::new(start);
        let mut q = CommandQueue::<Cmd>::new();
        let cfg = synthetic_config(42);
        let bit = 1u8 << 3;
        let mut fired_tick = None;
        let mut resolved_snapshot = 0u8;
        let mut armed_snapshot = 0u8;
        let mut alt_snapshot = 0u8;
        for _ in 0..(12 * 365 + 366) {
            advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
            if fired_tick.is_none() && w.countries.crisis_resolved[0] & bit != 0 {
                let t = sched.tick() - 1;
                fired_tick = Some(t);
                resolved_snapshot = w.countries.crisis_resolved[0];
                armed_snapshot = w.countries.crisis_armed[0];
                alt_snapshot = w.countries.crisis_alt[0];
                break;
            }
        }
        (
            fired_tick,
            resolved_snapshot,
            armed_snapshot,
            alt_snapshot,
            w,
        )
    };

    let (fired, resolved, armed, alt, w) = run();
    let tick = fired.expect("social unrest should fire within the 12-year window");
    assert!(
        Tick(tick).is_weekly(),
        "crisis cards are evaluated on Mondays: tick {tick}"
    );
    assert!(tick >= CRISES[3].earliest_tick && tick <= CRISES[3].latest_tick);
    assert_eq!(resolved & (1 << 3), 1 << 3, "card 3 resolved");
    assert_eq!(armed & (1 << 3), 1 << 3, "card 3 was armed");
    assert_eq!(alt, 0, "fired card is not an alt-history fallback");
    // Effect applied: stability took the −400 bps hit (plus the +2 daily drift of that day).
    let c = &w.countries;
    assert!(
        c.stability[0].0 < 4_000,
        "stability should drop after the card"
    );

    // Same seed/config → identical firing tick and identical state hash.
    let (fired2, _, _, _, w2) = run();
    assert_eq!(fired, fired2);
    assert_eq!(dzygar_world::write_hash(&w), dzygar_world::write_hash(&w2));
}

#[test]
fn parity_crisis_never_eligible_card_is_archived_with_no_side_effect() {
    // Stability 9000 keeps the social-unrest precondition false for the whole window.
    let mut w = tiny_world(9_000);
    let start = first_monday_on_or_after(2013, 1, 1); // first Monday after the last window
    assert!(start > CRISES[3].latest_tick);
    let mut sched = Scheduler::new(start);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    // Every unresolved card is evaluated once (expired window) and archived with no effect.
    assert_eq!(w.countries.crisis_resolved[0], (1u8 << CRISIS_COUNT) - 1);
    assert_eq!(w.countries.crisis_armed[0], 0);
    assert_eq!(w.countries.crisis_alt[0], 0);
    // Only the ordinary politics daily drift (−2 bps from 9000) touched stability; the alt
    // fallback would have subtracted another 120 bps.
    assert_eq!(w.countries.stability[0], Bps(8_998));
}

#[test]
fn parity_crisis_armed_expiry_fires_alt_history_fallback() {
    // The card was armed during its window, then the window closed: alt effect fires instead.
    let mut w = tiny_world(3_000);
    let bit = 1u8 << 3;
    w.countries.crisis_armed[0] = bit;
    let start = first_monday_on_or_after(2013, 1, 1);
    let mut sched = Scheduler::new(start);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.countries.crisis_resolved[0], (1u8 << CRISIS_COUNT) - 1);
    assert_eq!(w.countries.crisis_alt[0], bit);
    // Alt effect of card 3 is stability −120 bps: 3000 − 120 = 2880, then daily drift +2 = 2882.
    assert_eq!(w.countries.stability[0], Bps(2_882));
}
