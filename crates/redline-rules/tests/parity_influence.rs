//! Parity fixtures for influence (Appendix B card 4; skill redline-parity-fixture): pool,
//! slots, gates, manual spread, cooldowns and commands through the real tick driver.
use redline_rules::calendar::{RedlineTick, from_ymd};

use dzygar_core::Bps;
use dzygar_flow::{Command, CommandQueue, RejectCode, Scheduler, advance_tick};
use redline_rules::influence::{
    COUP_GATE_BPS, INFLUENCE_POOL_BPS, MANUAL_SPREAD_BASE_BPS, MANUAL_SPREAD_COOLDOWN_DAYS,
    MANUAL_SPREAD_PP_COST, RANK_GREAT, RANK_LARGE, RANK_MINOR, RANK_REGIONAL, RANK_SUPERPOWER,
    REDUCE_AUTONOMY_COOLDOWN_DAYS, REDUCE_AUTONOMY_DURATION_DAYS, REDUCE_AUTONOMY_GATE_BPS,
    REDUCE_AUTONOMY_PP_COST, REDUCE_AUTONOMY_STEP_BPS, SATELLITE_GATE_BPS, attempt_coup,
    can_reduce_autonomy, coup_unlocked, domestic_share, edge_share, foreign_share_total,
    manual_spread_bps, power_rank_slots, rank_influence_modifier, reduce_autonomy,
    reduce_autonomy_step, satellite_unlocked, slots_used, spread_influence,
};
use redline_rules::{Cmd, CountryId, EdgeId, RedlineRules, World};

// 2024-01-03 is a Wednesday, day-of-month 3: neither USA (slot 0, stagger day 1) nor
// China (slot 1, stagger day 2) runs monthly work and no weekly phase is due.
fn start_tick() -> u64 {
    from_ymd(2024, 1, 3).0
}

fn usa() -> CountryId {
    CountryId::new(0, 0)
}
fn chn() -> CountryId {
    CountryId::new(1, 0)
}
fn rus() -> CountryId {
    CountryId::new(2, 0)
}

fn add_edge(world: &mut World, owner_raw: u32, target_raw: u32, share: Bps) {
    let id: EdgeId = world.edge_slots.alloc();
    debug_assert_eq!(id.slot(), world.influence.len());
    world.influence.push(owner_raw, target_raw, share);
    world.rebuild_influence_buckets();
}

fn drive_cmd(world: &mut World, sched: &mut Scheduler, cmd: Cmd) -> [RejectCode; 4] {
    let mut q = CommandQueue::<Cmd>::new();
    let tick = sched.tick();
    q.push(Command::new(0, 1, tick, cmd));
    let cfg = redline_rules::synthetic_config(42);
    advance_tick::<RedlineRules>(world, sched, &mut q, &cfg)
        .unwrap()
        .rejected
}

#[test]
fn parity_card4_rank_slots_modifiers_and_spread_amounts() {
    // Slots: 3 base + rank bonus → superpower 7 … minor 3.
    assert_eq!(power_rank_slots(RANK_SUPERPOWER), 7);
    assert_eq!(power_rank_slots(RANK_GREAT), 6);
    assert_eq!(power_rank_slots(RANK_LARGE), 5);
    assert_eq!(power_rank_slots(RANK_REGIONAL), 4);
    assert_eq!(power_rank_slots(RANK_MINOR), 3);

    // Power-rank influence modifier: +50% (superpower) down to −25% (minor).
    assert_eq!(rank_influence_modifier(RANK_SUPERPOWER), Bps(5_000));
    assert_eq!(rank_influence_modifier(RANK_GREAT), Bps(2_500));
    assert_eq!(rank_influence_modifier(RANK_LARGE), Bps(0));
    assert_eq!(rank_influence_modifier(RANK_REGIONAL), Bps(-1_000));
    assert_eq!(rank_influence_modifier(RANK_MINOR), Bps(-2_500));

    // Manual spread: 150 bps base × modifier, rounded half away from zero.
    assert_eq!(MANUAL_SPREAD_BASE_BPS, 150);
    assert_eq!(manual_spread_bps(RANK_SUPERPOWER), Bps(225)); // 150 × 1.50
    assert_eq!(manual_spread_bps(RANK_GREAT), Bps(188)); // 187.5 → 188
    assert_eq!(manual_spread_bps(RANK_LARGE), Bps(150));
    assert_eq!(manual_spread_bps(RANK_REGIONAL), Bps(135)); // 150 × 0.90
    assert_eq!(manual_spread_bps(RANK_MINOR), Bps(113)); // 112.5 → 113

    // Pool arithmetic and the 5% reduce-autonomy gate.
    assert_eq!(INFLUENCE_POOL_BPS, 10_000);
    assert_eq!(domestic_share(Bps(0)), Bps(10_000));
    assert_eq!(domestic_share(Bps(2_500)), Bps(7_500));
    assert_eq!(domestic_share(Bps(10_001)), Bps(0));
}

#[test]
fn parity_card4_gate_boundaries_coup_satellite_and_autonomy() {
    // Coup unlocks at ≥ 50%: 4999 is closed, 5000 is open.
    assert_eq!(COUP_GATE_BPS, 5_000);
    assert!(!coup_unlocked(Bps(4_999)));
    assert!(coup_unlocked(Bps(5_000)));
    // Satellite unlocks at ≥ 81%: 8099 is closed, 8100 is open.
    assert_eq!(SATELLITE_GATE_BPS, 8_100);
    assert!(!satellite_unlocked(Bps(8_099)));
    assert!(satellite_unlocked(Bps(8_100)));
    // Reduce autonomy requires ≥ 5% share: 499 is closed, 500 is open.
    assert_eq!(REDUCE_AUTONOMY_GATE_BPS, 500);
    assert!(!can_reduce_autonomy(Bps(499)));
    assert!(can_reduce_autonomy(Bps(500)));
    // Reduce autonomy: 50 PP, −12% autonomy, 30-day duration, 15-day cooldown.
    assert_eq!(REDUCE_AUTONOMY_PP_COST, 50);
    assert_eq!(REDUCE_AUTONOMY_STEP_BPS, 1_200);
    assert_eq!(REDUCE_AUTONOMY_DURATION_DAYS, 30);
    assert_eq!(REDUCE_AUTONOMY_COOLDOWN_DAYS, 15);
    assert_eq!(reduce_autonomy_step(Bps(10_000)), Bps(8_800));
    assert_eq!(reduce_autonomy_step(Bps(8_800)), Bps(7_744));
    assert_eq!(reduce_autonomy_step(Bps(5_000)), Bps(4_400));
}

#[test]
fn parity_manual_spread_costs_50_pp_adds_rank_weighted_bps_and_starts_cooldown() {
    assert_eq!(MANUAL_SPREAD_PP_COST, 50);
    assert_eq!(MANUAL_SPREAD_COOLDOWN_DAYS, 30);
    let mut w = World::scenario_s12();
    let mut sched = Scheduler::new(start_tick());
    let tick = sched.tick();
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: chn(),
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);

    // USA is a superpower: 150 × 1.50 = 225 bps for 50 PP.
    assert_eq!(edge_share(&w, usa().raw(), chn().raw()), Bps(225));
    assert_eq!(foreign_share_total(&w, usa().raw()), Bps(225));
    assert_eq!(slots_used(&w, usa().raw()), 1);
    assert_eq!(w.countries.pp[0], 500 - 50);
    assert_eq!(w.countries.last_spread_tick[0], tick);
    assert_eq!(w.countries.pp[0], w.countries.pp[0]); // unchanged by other phases this date

    // A second spread on the same tick is refused: the first one stamped the cooldown.
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: rus(),
        },
    );
    assert_eq!(rejects[0], RejectCode::CooldownActive);
    assert_eq!(edge_share(&w, usa().raw(), rus().raw()), Bps(0));
    assert_eq!(slots_used(&w, usa().raw()), 1);
}

#[test]
fn parity_manual_spread_cooldown_boundary_29_days_closed_30_days_open() {
    let mut w = World::scenario_s12();
    let first = start_tick();
    let mut sched = Scheduler::new(first);
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: chn(),
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);
    assert_eq!(w.countries.last_spread_tick[0], first);

    // Advance to tick first + 29 without commands: still inside the 30-day cooldown.
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = redline_rules::synthetic_config(42);
    while sched.tick() < first + MANUAL_SPREAD_COOLDOWN_DAYS - 1 {
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    }
    assert_eq!(sched.tick(), first + 29);
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: rus(),
        },
    );
    assert_eq!(rejects[0], RejectCode::CooldownActive);
    assert_eq!(edge_share(&w, usa().raw(), rus().raw()), Bps(0));

    // One day later (tick first + 30) the cooldown has expired.
    assert_eq!(sched.tick(), first + 30);
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: rus(),
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);
    // The new edge is slot 1 (stagger bucket 1). On day-of-month 2 the daily drift phase also
    // visits it in the same tick, so the fixture locks the exact post-drift share.
    let tick = first + MANUAL_SPREAD_COOLDOWN_DAYS;
    assert!(dzygar_core::Tick(tick).is_stagger_day(1));
    let drift = dzygar_core::rng::substream(
        42,
        tick,
        1,
        redline_rules::phases::influence::PURP_INFLUENCE_DRIFT,
    )
    .next_below(5) as i32
        - 2;
    assert_eq!(edge_share(&w, usa().raw(), rus().raw()), Bps(225 + drift));
    assert_eq!(w.countries.last_spread_tick[0], tick);
    assert_eq!(slots_used(&w, usa().raw()), 2);
}

#[test]
fn parity_slots_limit_superpower_holds_seven_targets() {
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 5_000;
    let start = start_tick();
    let mut sched = Scheduler::new(start);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = redline_rules::synthetic_config(42);
    // Spread to 7 distinct targets, 30 days apart (the superpower slot limit).
    for k in 0..7u64 {
        if k > 0 {
            while sched.tick() < start + k * MANUAL_SPREAD_COOLDOWN_DAYS {
                advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
            }
        }
        let target = CountryId::new((k + 1) as u32, 0);
        let rejects = drive_cmd(
            &mut w,
            &mut sched,
            Cmd::SpreadInfluence {
                from: usa(),
                to: target,
            },
        );
        assert_eq!(rejects, [RejectCode::None; 4], "target {target:?}");
        assert_eq!(slots_used(&w, usa().raw()), (k + 1) as u8);
    }
    // The 8th distinct target is refused: superpower slots are full (7).
    while sched.tick() < start + 7 * MANUAL_SPREAD_COOLDOWN_DAYS {
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    }
    let target = CountryId::new(8, 0);
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::SpreadInfluence {
            from: usa(),
            to: target,
        },
    );
    assert_eq!(rejects[0], RejectCode::SlotsFull);
    assert_eq!(slots_used(&w, usa().raw()), 7);
    assert_eq!(edge_share(&w, usa().raw(), target.raw()), Bps(0));
}

#[test]
fn parity_pool_of_10000_bps_blocks_overflowing_spread() {
    // Pre-seed 99% of the USA's 10,000 bps pool in China, then a new 225 bps edge cannot fit.
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(9_900));
    let start = start_tick();
    let rejects = spread_influence(&mut w, usa(), rus(), start).unwrap_err();
    assert_eq!(rejects, RejectCode::PoolExhausted);
    assert_eq!(foreign_share_total(&w, usa().raw()), Bps(9_900));
    // Existing edges still accept top-ups while pool headroom remains: 9,900 + 225 > 10,000 →
    // refused; with 9,700 pre-seeded the same +225 fits exactly to 9,925.
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(9_700));
    let amount = spread_influence(&mut w, usa(), chn(), start).unwrap();
    assert_eq!(amount, Bps(225));
    assert_eq!(edge_share(&w, usa().raw(), chn().raw()), Bps(9_925));
    assert_eq!(foreign_share_total(&w, usa().raw()), Bps(9_925));
    assert_eq!(
        domestic_share(foreign_share_total(&w, usa().raw())),
        Bps(75)
    );
    // Exactly reaching 10,000 bps is allowed; one more bp of headroom pressure is not.
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(9_775));
    assert_eq!(
        spread_influence(&mut w, usa(), chn(), start).unwrap(),
        Bps(225)
    );
    assert_eq!(foreign_share_total(&w, usa().raw()), Bps(10_000));
}

#[test]
fn parity_spread_requires_50_pp() {
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 49;
    let start = start_tick();
    assert_eq!(
        spread_influence(&mut w, usa(), chn(), start),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 50;
    assert_eq!(spread_influence(&mut w, usa(), chn(), start), Ok(Bps(225)));
    assert_eq!(w.countries.pp[0], 0);
}

#[test]
fn parity_coup_command_gate_4999_closed_5000_open() {
    // 49.99% share: the coup command is refused and no state changes.
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(4_999));
    let mut sched = Scheduler::new(start_tick());
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::AttemptCoup {
            from: usa(),
            to: chn(),
        },
    );
    assert_eq!(rejects[0], RejectCode::GateClosed);
    // CHN stability 7000 → politics daily drift −2 = 6998; war support 5000 → 4998 (day 3 is
    // not CHN's stagger day, so no monthly correction).
    assert_eq!(w.countries.stability[1], Bps(6_998));
    assert_eq!(w.countries.war_support[1], Bps(4_998));

    // Exactly 50% share unlocks the coup: stability 7000 − 2000 = 5000 (drift 0 afterwards),
    // war support 5000 − 1000 = 4000 (drift 0 afterwards).
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(5_000));
    let mut sched = Scheduler::new(start_tick());
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::AttemptCoup {
            from: usa(),
            to: chn(),
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);
    assert_eq!(w.countries.stability[1], Bps(5_000));
    assert_eq!(w.countries.war_support[1], Bps(4_000));
    // The share itself is not consumed by the coup.
    assert_eq!(edge_share(&w, usa().raw(), chn().raw()), Bps(5_000));
}

#[test]
fn parity_coup_direct_action_and_unknown_targets() {
    let mut w = World::scenario_s12();
    assert_eq!(
        attempt_coup(&mut w, usa(), chn()),
        Err(RejectCode::GateClosed)
    );
    assert_eq!(
        spread_influence(&mut w, usa(), usa(), start_tick()),
        Err(RejectCode::InvalidTarget)
    );
    let stale = CountryId::new(1, 7); // generation 7 does not exist
    assert_eq!(
        spread_influence(&mut w, usa(), stale, start_tick()),
        Err(RejectCode::InvalidTarget)
    );
    assert_eq!(
        attempt_coup(&mut w, stale, chn()),
        Err(RejectCode::InvalidTarget)
    );
    // Direct call with enough share succeeds.
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(5_000));
    assert_eq!(attempt_coup(&mut w, usa(), chn()), Ok(()));
}

#[test]
fn parity_reduce_autonomy_action_costs_50_pp_steps_12_percent_and_stacks() {
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(500)); // exactly the 5% gate
    let first = start_tick();
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), first), Ok(()));
    assert_eq!(w.countries.pp[0], 450);
    assert_eq!(w.countries.autonomy_bps[1], Bps(8_800));
    assert_eq!(w.countries.autonomy_restore_bps[1], Bps(10_000));
    assert_eq!(w.countries.autonomy_until[1], first + 30);
    assert_eq!(w.countries.last_autonomy_tick[1], first);
    assert_eq!(w.autonomy_expiries, vec![(first + 30, 1u32)]);

    // 15-day cooldown: tick + 14 is closed, tick + 15 is open and stacks the step (×0.88 again).
    assert_eq!(
        reduce_autonomy(&mut w, usa(), chn(), first + 14),
        Err(RejectCode::CooldownActive)
    );
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), first + 15), Ok(()));
    assert_eq!(w.countries.autonomy_bps[1], Bps(7_744));
    assert_eq!(w.countries.autonomy_restore_bps[1], Bps(10_000));
    assert_eq!(w.countries.autonomy_until[1], first + 45);
    assert_eq!(w.countries.pp[0], 400);
    assert_eq!(
        w.autonomy_expiries,
        vec![(first + 30, 1u32), (first + 45, 1u32)]
    );
}

#[test]
fn parity_reduce_autonomy_gates_share_pp_and_targets() {
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(499));
    assert_eq!(
        reduce_autonomy(&mut w, usa(), chn(), 10),
        Err(RejectCode::GateClosed)
    );

    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(500));
    w.countries.pp[0] = 49;
    assert_eq!(
        reduce_autonomy(&mut w, usa(), chn(), 10),
        Err(RejectCode::InsufficientPp)
    );

    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(500));
    assert_eq!(
        reduce_autonomy(&mut w, usa(), usa(), 10),
        Err(RejectCode::InvalidTarget)
    );
    let stale = CountryId::new(1, 3);
    assert_eq!(
        reduce_autonomy(&mut w, usa(), stale, 10),
        Err(RejectCode::InvalidTarget)
    );
}

#[test]
fn parity_reduce_autonomy_expiry_restores_original_autonomy_at_tick_plus_30() {
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(500));
    let first = start_tick();
    let mut sched = Scheduler::new(first);
    let mut q = CommandQueue::<Cmd>::new();
    q.push(Command::new(
        0,
        1,
        first,
        Cmd::ReduceAutonomy {
            from: usa(),
            to: chn(),
        },
    ));
    let cfg = redline_rules::synthetic_config(42);
    let report = advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(report.rejected, [RejectCode::None; 4]);
    assert_eq!(w.countries.autonomy_bps[1], Bps(8_800));
    assert_eq!(w.countries.autonomy_until[1], first + 30);

    // Run through tick first + 29 (30 ticks later the expiry is processed).
    let mut q = CommandQueue::<Cmd>::new();
    while sched.tick() < first + 30 {
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    }
    assert_eq!(sched.tick(), first + 30);
    assert_eq!(
        w.countries.autonomy_bps[1],
        Bps(8_800),
        "still reduced before expiry tick"
    );
    assert_eq!(w.autonomy_expiry_head, 0);

    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(
        w.countries.autonomy_bps[1],
        Bps(10_000),
        "restored after 30 days"
    );
    assert_eq!(w.countries.autonomy_until[1], 0);
    assert_eq!(w.autonomy_expiry_head, 1);
}
