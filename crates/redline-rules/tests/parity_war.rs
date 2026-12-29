//! Parity fixtures for the one land front model (Phase 1 slice; provenance rows `WAR.*`):
//! posture table, combat-day resolution, posture command, supply recovery and breakthrough.
use redline_rules::calendar::from_ymd;

use dzygar_core::Bps;
use dzygar_core::rng::{PURP_FRONT_COMBAT, substream};
use dzygar_flow::{Command, CommandQueue, RejectCode, Scheduler, advance_tick};
use redline_rules::war::{
    ATTRITION_DIV_ATTACKER, ATTRITION_DIV_DEFENDER, COMBAT_READINESS_FULL_BPS, DEFENDER_BONUS_BPS,
    POSTURE_COUNT, POSTURE_ENCIRCLE, POSTURE_HOLD, POSTURE_PUSH, POSTURE_REINFORCE,
    POSTURE_WITHDRAW, STRENGTH_MAX, STRENGTH_MIN, SUPPLY_RECOVERY_PER_DAY_BPS,
    posture_modifier_bps, posture_supply_drain_bps, resolve_combat_day, resolve_combat_day_coupled,
};
use redline_rules::{Cmd, CountryId, FrontId, RedlineRules, World, synthetic_config};

fn start_tick() -> u64 {
    from_ymd(2024, 1, 3).0 // Wednesday day 3: no weekly/monthly economy work
}

#[test]
fn parity_war_posture_table_and_constants() {
    assert_eq!(POSTURE_COUNT, 5);
    assert_eq!(DEFENDER_BONUS_BPS, 1_000);
    assert_eq!(STRENGTH_MIN, 100);
    assert_eq!(STRENGTH_MAX, 9_900);
    assert_eq!(ATTRITION_DIV_ATTACKER, 250);
    assert_eq!(ATTRITION_DIV_DEFENDER, 200);
    assert_eq!(SUPPLY_RECOVERY_PER_DAY_BPS, 150);
    let expected = [
        (POSTURE_HOLD, 1_000, 50),
        (POSTURE_PUSH, 2_000, 200),
        (POSTURE_ENCIRCLE, 1_500, 150),
        (POSTURE_WITHDRAW, -2_000, 25),
        (POSTURE_REINFORCE, 0, 0),
    ];
    for (posture, modifier, drain) in expected {
        assert_eq!(posture_modifier_bps(posture), modifier, "posture {posture}");
        assert_eq!(
            posture_supply_drain_bps(posture),
            drain,
            "posture {posture}"
        );
    }
}

#[test]
fn parity_war_combat_day_resolution_is_locked() {
    // strength 6000/5000, supply 8000/9000, Push (+20%), roll 5:
    // eff_a = 6000 × 8000 × 12000 (bps²) = 5760; eff_b = 5000 × 9000 × 11000 = 4950.
    let d = resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_PUSH, 5);
    assert_eq!(d.eff_a, 5_760);
    assert_eq!(d.eff_b, 4_950);
    // loss_a = round(4950 / 250) + (5 / 3) % 3 = 20 + 1 = 21.
    assert_eq!(d.loss_a, 21);
    // loss_b = round(5760 / 200) + 5 % 3 = 29 + 2 = 31.
    assert_eq!(d.loss_b, 31);
    assert_eq!(d.drain_a, 200);
    assert!(!d.broken);

    // Hold posture lower attacker power: 6000 × 8000 × 11000 = 5280; roll 0 → loss_b = 26 + 0.
    let hold = resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_HOLD, 0);
    assert_eq!(hold.eff_a, 5_280);
    assert_eq!(hold.loss_a, 20); // round(4950/250)=20 + 0
    assert_eq!(hold.loss_b, 26); // round(5280/200)=26 + 0
    assert_eq!(hold.drain_a, 50);

    // Withdrawal: 6000 × 8000 × 8000 = 3840.
    let wd = resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_WITHDRAW, 0);
    assert_eq!(wd.eff_a, 3_840);
    assert_eq!(wd.drain_a, 25);

    // Breakthrough: defender at 120 strength, attacker 6000 at full supply, Push, roll 0:
    // eff_a = 7200, eff_b = 132, loss_b = 36 → 120 − 36 = 84 ≤ 100 and 7200 > 132 → broken.
    let br = resolve_combat_day(6_000, 120, 10_000, 10_000, POSTURE_PUSH, 0);
    assert_eq!(br.eff_a, 7_200);
    assert_eq!(br.eff_b, 132);
    assert_eq!(br.loss_b, 36);
    assert!(br.broken);
    // One notch stronger (200 → 164 left) does not break.
    let safe = resolve_combat_day(6_000, 200, 10_000, 10_000, POSTURE_PUSH, 0);
    assert_eq!(safe.loss_b, 36);
    assert!(!safe.broken);
    // Equal effective power does not count as a breakthrough even at the floor.
    let tie = resolve_combat_day(100, 100, 10_000, 10_000, POSTURE_REINFORCE, 0);
    assert!(tie.eff_a <= tie.eff_b);
    assert!(!tie.broken);
}

#[test]
fn parity_war_set_front_posture_command_and_validation() {
    let mut w = World::scenario_s12();
    let tick = start_tick();
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    q.push(Command::new(
        0,
        1,
        tick,
        Cmd::SetFrontPosture {
            front: FrontId::new(0, 0),
            posture: POSTURE_PUSH,
        },
    ));
    let cfg = synthetic_config(42);
    let report = advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(report.rejected, [RejectCode::None; 4]);
    assert_eq!(w.fronts.posture[0], POSTURE_PUSH);

    // Invalid posture value.
    let mut w2 = World::scenario_s12();
    let mut sched2 = Scheduler::new(tick);
    let mut q2 = CommandQueue::<Cmd>::new();
    q2.push(Command::new(
        0,
        1,
        tick,
        Cmd::SetFrontPosture {
            front: FrontId::new(0, 0),
            posture: 9,
        },
    ));
    let report = advance_tick::<RedlineRules>(&mut w2, &mut sched2, &mut q2, &cfg).unwrap();
    assert_eq!(report.rejected[0], RejectCode::OutOfRange);
    assert_eq!(w2.fronts.posture[0], POSTURE_HOLD);

    // Stale generational front handle.
    let mut q3 = CommandQueue::<Cmd>::new();
    q3.push(Command::new(
        0,
        1,
        tick,
        Cmd::SetFrontPosture {
            front: FrontId::new(0, 5),
            posture: POSTURE_HOLD,
        },
    ));
    let sched3 = Scheduler::new(tick);
    let mut w3 = World::scenario_s12();
    let mut sched3 = sched3;
    let report = advance_tick::<RedlineRules>(&mut w3, &mut sched3, &mut q3, &cfg).unwrap();
    assert_eq!(report.rejected[0], RejectCode::InvalidTarget);

    // Every valid posture is accepted (all five orders).
    for posture in 0..POSTURE_COUNT {
        let mut w = World::scenario_s12();
        let mut sched = Scheduler::new(tick);
        let mut q = CommandQueue::<Cmd>::new();
        q.push(Command::new(
            0,
            1,
            tick,
            Cmd::SetFrontPosture {
                front: FrontId::new(0, 0),
                posture,
            },
        ));
        let report = advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
        assert_eq!(report.rejected, [RejectCode::None; 4], "posture {posture}");
        assert_eq!(w.fronts.posture[0], posture);
    }
}

#[test]
fn parity_war_front_tick_flows_through_supply_then_combat() {
    // Day tick on the scenario's RUS (2) vs POL (10) front: initial strengths 6000/5000,
    // supply 8500/9000, posture Hold.
    let mut w = World::scenario_s12();
    let tick = start_tick();
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();

    // Supply phase runs first (06): 8500 + 150 = 8650, 9000 + 150 = 9150.
    let sup_a = 8_500 + SUPPLY_RECOVERY_PER_DAY_BPS;
    let sup_b = 9_000 + SUPPLY_RECOVERY_PER_DAY_BPS;
    // Combat (07) sees the post-supply view; actor key = front raw handle 0.
    let roll = substream(42, tick, 0, PURP_FRONT_COMBAT).next_below(10_000) as i32;
    let day = resolve_combat_day(6_000, 5_000, sup_a, sup_b, POSTURE_HOLD, roll);
    assert_eq!(w.fronts.strength_a[0], 6_000 - day.loss_a);
    assert_eq!(w.fronts.strength_b[0], 5_000 - day.loss_b);
    assert_eq!(w.fronts.supply_a[0], Bps(sup_a - day.drain_a));
    assert_eq!(w.fronts.supply_b[0], Bps(sup_b));
    assert_eq!(w.fronts.status[0], 0);
    assert_eq!(w.fronts.dirty.count_ones(), 0, "dirty cleared at commit");

    // Next day supply recovers again and the front keeps fighting deterministically.
    let mut q2 = CommandQueue::<Cmd>::new();
    let cfg2 = synthetic_config(42);
    let report2 = advance_tick::<RedlineRules>(
        &mut w,
        &mut Scheduler::from_state(sched.tick(), sched.rev()),
        &mut q2,
        &cfg2,
    )
    .unwrap();
    assert!(report2.hash.iter().any(|b| *b != 0));
}

#[test]
fn parity_war_broken_front_stops_recovering_and_fighting() {
    let mut w = World::scenario_s12();
    // Collapse the defender: status must flip to broken this tick and freeze afterwards.
    w.fronts.strength_a[0] = 9_900;
    w.fronts.strength_b[0] = 100;
    w.fronts.supply_a[0] = Bps(10_000);
    w.fronts.supply_b[0] = Bps(10_000);
    w.fronts.posture[0] = POSTURE_PUSH;
    let tick = start_tick();
    let mut sched = Scheduler::new(tick);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.fronts.status[0], 1);
    assert_eq!(w.fronts.strength_b[0], STRENGTH_MIN, "defender floored");

    let frozen_a = w.fronts.strength_a[0];
    let frozen_b = w.fronts.strength_b[0];
    let frozen_sup_a = w.fronts.supply_a[0];
    let frozen_sup_b = w.fronts.supply_b[0];
    // Two more days: broken fronts are skipped by Supply and Combat, so nothing moves.
    for _ in 0..2 {
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    }
    assert_eq!(w.fronts.strength_a[0], frozen_a);
    assert_eq!(w.fronts.strength_b[0], frozen_b);
    assert_eq!(w.fronts.supply_a[0], frozen_sup_a);
    assert_eq!(w.fronts.supply_b[0], frozen_sup_b);
    assert_eq!(w.fronts.status[0], 1);
}

/// WAR.READINESS — campaign formation readiness scales front effective power: a half-ready
/// attacker deals less damage (slower progress), and the same command on the defender lowers
/// the attacker's losses. Readiness clamps to 0..=10 000 bps; full readiness is the identity.
#[test]
fn parity_war_readiness_factor_scales_effective_power_and_progress() {
    assert_eq!(COMBAT_READINESS_FULL_BPS, 10_000);
    // Full readiness is the identity of the uncoupled formula.
    let full =
        resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 10_000, 10_000, POSTURE_PUSH, 5);
    assert_eq!(
        full,
        resolve_combat_day(6_000, 5_000, 8_000, 9_000, POSTURE_PUSH, 5)
    );

    // Attacker at 77.5% readiness: eff_a = 5760 × 7750 / 10000 = 4464; loss_b = 22 + 2 = 24.
    let half =
        resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 7_750, 10_000, POSTURE_PUSH, 5);
    assert_eq!(half.eff_a, 4_464);
    assert_eq!(half.eff_b, full.eff_b);
    assert_eq!(half.loss_a, full.loss_a);
    assert_eq!(half.loss_b, 24);
    assert!(half.eff_a < full.eff_a && half.loss_b < full.loss_b);

    // Defender readiness scales entrenchment: attacker suffers fewer losses.
    let def_half =
        resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 10_000, 5_000, POSTURE_PUSH, 5);
    assert_eq!(def_half.eff_b, 2_475);
    assert_eq!(def_half.loss_a, 11); // round(2475/250)=10 + 1
    assert!(def_half.loss_a < full.loss_a);
    // Half-readiness attacker against a half-ready defender: both sides weaker.
    let both_half =
        resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 5_000, 5_000, POSTURE_PUSH, 5);
    assert_eq!(both_half.eff_a, 2_880);
    assert_eq!(both_half.eff_b, 2_475);
    assert!(both_half.loss_a < full.loss_a && both_half.loss_b < full.loss_b);

    // Clamps: 0 readiness → zero effective power; over-range clamps to full; negative to zero.
    let zero = resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 0, 10_000, POSTURE_PUSH, 0);
    assert_eq!(zero.eff_a, 0);
    assert_eq!(zero.loss_b, 0);
    let clamped =
        resolve_combat_day_coupled(6_000, 5_000, 8_000, 9_000, 20_000, -1, POSTURE_PUSH, 5);
    assert_eq!(clamped.eff_a, full.eff_a);
    assert_eq!(clamped.eff_b, 0);

    // End-to-end tick: identical fronts, half-ready RUS attacker slows defender damage.
    let tick = start_tick();
    let cfg = synthetic_config(42);
    let mut w_full = World::scenario_s12();
    let mut w_half = World::scenario_s12();
    for w in [&mut w_full, &mut w_half] {
        w.fronts.strength_a[0] = 6_000;
        w.fronts.strength_b[0] = 5_000;
        w.fronts.supply_a[0] = Bps(8_500);
        w.fronts.supply_b[0] = Bps(9_000);
        w.fronts.posture[0] = POSTURE_PUSH;
    }
    let mut sched_full = Scheduler::new(tick);
    let mut q_full = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w_full, &mut sched_full, &mut q_full, &cfg).unwrap();
    let mut sched_half = Scheduler::new(tick);
    let mut q_half = CommandQueue::<Cmd>::new();
    q_half.push(Command::new(
        0,
        1,
        tick,
        Cmd::SetCountryReadiness {
            country: CountryId::new(2, 0),
            readiness_bps: Bps(5_000),
        },
    ));
    let report =
        advance_tick::<RedlineRules>(&mut w_half, &mut sched_half, &mut q_half, &cfg).unwrap();
    assert_eq!(report.rejected[0], RejectCode::None);
    assert_eq!(w_half.countries.readiness_bps[2], Bps(5_000));
    assert_eq!(w_full.countries.readiness_bps[2], Bps(10_000));
    assert!(
        w_half.fronts.strength_b[0] > w_full.fronts.strength_b[0],
        "half-ready attacker deals less damage: {} vs {}",
        w_half.fronts.strength_b[0],
        w_full.fronts.strength_b[0]
    );

    // Invalid readiness is rejected at the tick boundary and leaves the factor untouched.
    let mut w_bad = World::scenario_s12();
    let mut sched_bad = Scheduler::new(tick);
    let mut q_bad = CommandQueue::<Cmd>::new();
    q_bad.push(Command::new(
        0,
        1,
        tick,
        Cmd::SetCountryReadiness {
            country: CountryId::new(2, 0),
            readiness_bps: Bps(10_001),
        },
    ));
    let report =
        advance_tick::<RedlineRules>(&mut w_bad, &mut sched_bad, &mut q_bad, &cfg).unwrap();
    assert_eq!(report.rejected[0], RejectCode::OutOfRange);
    assert_eq!(w_bad.countries.readiness_bps[2], Bps(10_000));
}
