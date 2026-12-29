//! Parity fixtures for the Phase 3 state-level supply network, front encirclement, reserves,
//! and basic occupation/resistance (provenance rows `SUPPLY.*`, `OCC.*`, `WAR.*`).
use redline_rules::calendar::from_ymd;

use dzygar_core::Bps;
use dzygar_core::rng::{PURP_FRONT_COMBAT, substream};
use dzygar_flow::{CommandQueue, Scheduler, TickBudget, TickCtx, advance_tick};
use redline_rules::occupation::{
    OCC_CONTROL_GAIN_BPS, OCC_CONTROL_LOSS_BPS, OCC_GARRISON_SUPPRESS_THRESHOLD_BPS,
    OCC_INITIAL_CONTROL_BPS, OCC_INITIAL_RESISTANCE_BPS, control_drift_bps, resistance_drift_bps,
};
use redline_rules::phases::supply as supply_phase;
use redline_rules::supply::{
    SUPPLY_CORRIDOR_BASE_BPS, SUPPLY_CORRIDOR_RAIL_BONUS_BPS, SUPPLY_CUT_DRAIN_PER_DAY_BPS,
    SUPPLY_CUT_STRENGTH_LOSS_PER_DAY, SUPPLY_DEPOT_CAPACITY_BPS, SUPPLY_FULL_BPS,
    SUPPLY_MAX_RANGE_HOPS, SUPPLY_RANGE_FALLOFF_PER_HOP_BPS, clamp_throughput_bps,
    corridor_throughput_bps, deliverable_supply_bps, network_supply_bps, range_falloff_bps,
};
use redline_rules::war::{
    ENCIRCLE_DEFENDER_DRAIN_BPS, POSTURE_ENCIRCLE, POSTURE_HOLD, POSTURE_PUSH, POSTURE_REINFORCE,
    REINFORCE_STRENGTH_GAIN_PER_DAY, reinforce_transfer, resolve_combat_day,
};
use redline_rules::{Cmd, FrontId, RedlineRules, SYNTHETIC_PACK_HASH, World, synthetic_config};

fn cx(tick: u64) -> TickCtx {
    TickCtx {
        tick,
        rev: 0,
        seed: 42,
        pack_hash: SYNTHETIC_PACK_HASH,
        rule_version: redline_rules::RULE_VERSION,
        budget: TickBudget::unlimited(),
        calendar: redline_rules::REDLINE_CALENDAR,
    }
}

/// Run only the supply phase (isolates network/occupation math from combat attrition).
fn run_supply_phase(world: &mut World, tick: u64) {
    let context = cx(tick);
    let plan = supply_phase::plan(world, &context);
    let patches: Vec<_> = plan
        .iter()
        .map(|shard| supply_phase::eval(world, *shard, &context))
        .collect();
    supply_phase::merge(world, patches, &context);
}

#[test]
fn parity_supply_range_falloff_and_throughput_clamp_boundaries() {
    assert_eq!(SUPPLY_FULL_BPS, 10_000);
    assert_eq!(SUPPLY_MAX_RANGE_HOPS, 6);
    assert_eq!(SUPPLY_RANGE_FALLOFF_PER_HOP_BPS, 1_500);
    assert_eq!(SUPPLY_DEPOT_CAPACITY_BPS, 10_000);
    assert_eq!(SUPPLY_CORRIDOR_BASE_BPS, 3_000);
    assert_eq!(SUPPLY_CORRIDOR_RAIL_BONUS_BPS, 7_000);

    // Range falloff: exact step per hop, zero past max range.
    let expected = [10_000, 8_500, 7_000, 5_500, 4_000, 2_500, 1_000, 0];
    for (hop, want) in expected.into_iter().enumerate() {
        assert_eq!(range_falloff_bps(hop as u32), Bps(want), "hop {hop}");
    }

    // Corridor throughput: base 30% at rail 0, 100% at rail 10000, clamped both sides.
    assert_eq!(corridor_throughput_bps(Bps(0)), Bps(3_000));
    assert_eq!(corridor_throughput_bps(Bps(5_000)), Bps(6_500));
    assert_eq!(corridor_throughput_bps(Bps(10_000)), Bps(10_000));
    assert_eq!(corridor_throughput_bps(Bps(-1)), Bps(3_000));
    assert_eq!(corridor_throughput_bps(Bps(20_000)), Bps(10_000));

    // Deliverable = min(depot cap, corridor throughput) × falloff, clamped by demand.
    // Rail 5000 → throughput 6500. Depot 10000 at hop 1 → 6500 × 8500 bps = 5525.
    assert_eq!(
        deliverable_supply_bps(Bps(10_000), Bps(5_000), 1, 10_000),
        Bps(5_525)
    );
    // Demand clamp: 4000 demand clamps 5525 down to 4000.
    assert_eq!(
        deliverable_supply_bps(Bps(10_000), Bps(5_000), 1, 4_000),
        Bps(4_000)
    );
    // Depot cap binds below corridor: depot 2000 at hop 0 → 2000.
    assert_eq!(
        deliverable_supply_bps(Bps(2_000), Bps(10_000), 0, 10_000),
        Bps(2_000)
    );
    // Hop 7 is out of range → 0; negative/overflow inputs clamp.
    assert_eq!(
        deliverable_supply_bps(Bps(10_000), Bps(10_000), 7, 10_000),
        Bps(0)
    );
    assert_eq!(clamp_throughput_bps(12_000, 9_000), Bps(9_000));
    assert_eq!(clamp_throughput_bps(12_000, 20_000), Bps(10_000));
    assert_eq!(clamp_throughput_bps(-5, 5_000), Bps(0));
    assert_eq!(clamp_throughput_bps(5_000, -1), Bps(0));
}

#[test]
fn parity_supply_network_intact_cut_and_restore() {
    let mut w = World::scenario_s12();
    // Intact: RUS depot state 14 supplies itself at 100%; state 13 (hop 1 over rail 8000:
    // throughput 3000 + 0.7×8000 = 8600, falloff 8500 → 7310), state 12 (hop 2 → 6020),
    // state 10 (hop 4, bottleneck rail 8000, falloff 4000 → 3440).
    assert_eq!(network_supply_bps(&w, 14, 2, 10_000), Bps(10_000));
    assert_eq!(network_supply_bps(&w, 13, 2, 10_000), Bps(7_310));
    assert_eq!(network_supply_bps(&w, 12, 2, 10_000), Bps(6_020));
    assert_eq!(network_supply_bps(&w, 10, 2, 10_000), Bps(3_440));
    // POL depot state 54 is supplied too.
    assert_eq!(network_supply_bps(&w, 54, 10, 10_000), Bps(10_000));

    // Cut by flipping an intermediate corridor state (12) to enemy control: state 10 loses
    // its path to the depot, state 13 (still adjacent to 14) remains supplied.
    w.states.controller[12] = 10;
    assert_eq!(network_supply_bps(&w, 10, 2, 10_000), Bps(0));
    assert_eq!(network_supply_bps(&w, 13, 2, 10_000), Bps(7_310));
    w.states.controller[12] = 2;
    assert_eq!(network_supply_bps(&w, 10, 2, 10_000), Bps(3_440));

    // Cut corridor at the front (clear RUS depot): the RUS front side drains supply and
    // strength; the POL side stays intact and recovers.
    w.states.depot_bps[14] = Bps(0);
    run_supply_phase(&mut w, 10);
    assert_eq!(
        w.fronts.supply_a[0],
        Bps(8_500 - SUPPLY_CUT_DRAIN_PER_DAY_BPS),
        "cut side drains 500 bps/day"
    );
    assert_eq!(
        w.fronts.strength_a[0],
        6_000 - SUPPLY_CUT_STRENGTH_LOSS_PER_DAY,
        "cut side loses 25 strength/day"
    );
    assert_eq!(w.fronts.supply_b[0], Bps(9_000 + 150));
    assert_eq!(w.fronts.strength_b[0], 5_000);

    // Several cut days floor supply at 0 while strength keeps bleeding to the floor.
    for day in 11..28 {
        run_supply_phase(&mut w, day);
    }
    // 1 + 17 = 18 cut days: 8500 − 18×500 floors at 0; strength 6000 − 18×25 = 5550.
    assert_eq!(w.fronts.supply_a[0], Bps(0));
    assert_eq!(
        w.fronts.strength_a[0],
        6_000 - SUPPLY_CUT_STRENGTH_LOSS_PER_DAY * 18
    );

    // Restore the depot: supply reconnects and recovers at +150/day; strength stops bleeding.
    w.states.depot_bps[14] = Bps(10_000);
    let strength_before = w.fronts.strength_a[0];
    run_supply_phase(&mut w, 30);
    assert_eq!(w.fronts.supply_a[0], Bps(150));
    assert_eq!(w.fronts.strength_a[0], strength_before);
    for day in 31..44 {
        run_supply_phase(&mut w, day);
    }
    // 13 recovery days after the first: 14 × 150 = 2100 → clamped at 10 000.
    assert_eq!(w.fronts.supply_a[0], Bps(2_100));
    assert_eq!(w.states.supply_bps[14], Bps(10_000));
}

#[test]
fn parity_encirclement_drains_defender_supply() {
    let hold = resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_HOLD, 5);
    assert_eq!(hold.drain_b, 0);
    let enc = resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_ENCIRCLE, 5);
    assert_eq!(enc.drain_a, 150);
    assert_eq!(enc.drain_b, ENCIRCLE_DEFENDER_DRAIN_BPS);
    assert_eq!(enc.drain_b, 100);

    // Through the full tick: Encircle drains 100 bps from the defender after the supply phase.
    let tick = from_ymd(2024, 1, 3).0;
    let cfg = synthetic_config(42);
    let mut w = World::scenario_s12();
    w.fronts.supply_a[0] = Bps(10_000);
    w.fronts.supply_b[0] = Bps(10_000);
    w.fronts.posture[0] = POSTURE_ENCIRCLE;
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.fronts.supply_b[0], Bps(10_000 - 100));
    assert_eq!(w.fronts.supply_a[0], Bps(10_000 - 150));
}

#[test]
fn parity_reinforce_reserves_boundaries_and_tick() {
    assert_eq!(reinforce_transfer(5_000, 2_000), (100, 100));
    assert_eq!(reinforce_transfer(5_000, 30), (30, 30));
    assert_eq!(reinforce_transfer(9_850, 2_000), (50, 50));
    assert_eq!(reinforce_transfer(9_900, 2_000), (0, 0));
    assert_eq!(reinforce_transfer(5_000, 0), (0, 0));
    assert_eq!(reinforce_transfer(5_000, -10), (0, 0));
    assert_eq!(REINFORCE_STRENGTH_GAIN_PER_DAY, 100);

    let tick = from_ymd(2024, 1, 3).0;
    let cfg = synthetic_config(42);
    let mut w = World::scenario_s12();
    w.fronts.posture[0] = POSTURE_REINFORCE;
    w.fronts.strength_a[0] = 5_000;
    w.fronts.reserves_a[0] = 1_000;
    w.fronts.supply_a[0] = Bps(10_000);
    w.fronts.supply_b[0] = Bps(10_000);
    let roll = substream(42, tick, 0, PURP_FRONT_COMBAT).next_below(10_000) as i32;
    let day = resolve_combat_day(5_000, 5_000, 10_000, 10_000, POSTURE_REINFORCE, roll);
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(
        w.fronts.strength_a[0],
        5_000 - day.loss_a + REINFORCE_STRENGTH_GAIN_PER_DAY
    );
    assert_eq!(w.fronts.reserves_a[0], 900);
    assert_eq!(w.fronts.strength_b[0], 5_000 - day.loss_b);
    assert_eq!(w.fronts.posture[0], POSTURE_REINFORCE);
}

#[test]
fn parity_occupation_controller_flip_and_monthly_resistance_drift() {
    // Pure monthly formulas first.
    assert_eq!(control_drift_bps(true, 2_000), -OCC_CONTROL_LOSS_BPS);
    assert_eq!(
        control_drift_bps(true, OCC_GARRISON_SUPPRESS_THRESHOLD_BPS),
        OCC_CONTROL_GAIN_BPS
    );
    assert_eq!(
        control_drift_bps(false, 0),
        OCC_CONTROL_GAIN_BPS,
        "own state compliance recovers"
    );
    assert_eq!(
        resistance_drift_bps(true, 5_000, 2_000),
        240,
        "600 × (1−0.2) × (1−0.5)"
    );
    assert_eq!(resistance_drift_bps(false, 0, 0), -500);

    // Break the front on the scenario tick: RUS (2) takes POL's anchor state 54.
    let tick = from_ymd(2024, 1, 3).0;
    let cfg = synthetic_config(42);
    let mut w = World::scenario_s12();
    w.fronts.strength_a[0] = 9_900;
    w.fronts.strength_b[0] = 100;
    w.fronts.supply_a[0] = Bps(10_000);
    w.fronts.supply_b[0] = Bps(10_000);
    w.fronts.posture[0] = POSTURE_PUSH;
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.fronts.status[0], 1);
    assert_eq!(w.states.controller[54], 2, "attacker takes anchor state");
    assert_eq!(w.states.control_bps[54], Bps(OCC_INITIAL_CONTROL_BPS));
    assert_eq!(w.states.resistance_bps[54], Bps(OCC_INITIAL_RESISTANCE_BPS));
    assert_eq!(w.occupied_states, vec![54]);

    // State slot 54 staggers on day 54 % 28 + 1 = 27. Advance through 2024-01-27.
    let target = from_ymd(2024, 1, 27).0;
    while sched.tick() <= target {
        let mut q = CommandQueue::<Cmd>::new();
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    }
    // One monthly occupation tick: control 5000 − 200 = 4800; resistance 2500 + 240 = 2740.
    assert_eq!(w.states.control_bps[54], Bps(4_800));
    assert_eq!(w.states.resistance_bps[54], Bps(2_740));
    assert_eq!(w.states.controller[54], 2);
    // Occupied state is still listed and no other state was touched.
    assert_eq!(w.occupied_states, vec![54]);
    // A command-level posture validation still works after schema extension.
    let mut q2 = CommandQueue::<Cmd>::new();
    q2.push(dzygar_flow::Command::new(
        0,
        1,
        sched.tick(),
        Cmd::SetFrontPosture {
            front: FrontId::new(0, 0),
            posture: POSTURE_HOLD,
        },
    ));
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q2, &cfg).unwrap();
    assert_eq!(w.fronts.posture[0], POSTURE_HOLD);
}
