//! Determinism contract tests (paper §05, D1–D10) on Redline's RuleSet.

use dzygar_core::{Bps, Cents, Tick};
use dzygar_flow::{Command, CommandQueue, RejectCode, Scheduler, TickConfig, advance_tick};
use dzygar_world::write_hash;
use redline_rules::{
    Cmd, CountryId, RULE_VERSION, RedlineRules, Rung, SYNTHETIC_PACK_HASH, World, hash_hex,
    replay_hash, synthetic_config,
};

fn run(seed: u64, start_tick: u64, ticks: u32, cfg: &TickConfig) -> ([u8; 16], Scheduler) {
    let mut world = World::synthetic(Rung::S.counts().unwrap(), seed);
    let mut sched = Scheduler::new(start_tick);
    let mut cmds = CommandQueue::<Cmd>::new();
    let mut hash = write_hash(&world);
    for _ in 0..ticks {
        hash = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, cfg)
            .expect("tick")
            .hash;
    }
    (hash, sched)
}

#[test]
fn same_seed_same_ticks_same_hash() {
    // Ten simulated years (3650 days) through the full eight-phase driver, twice.
    let ticks = 10 * 365;
    let a = replay_hash(Rung::S, 42, 0, ticks);
    let b = replay_hash(Rung::S, 42, 0, ticks);
    assert_eq!(a, b);
    assert_ne!(a, [0u8; 16]);
}

#[test]
fn seed_tick_pack_and_rule_version_all_enter_the_hash() {
    let base_cfg = synthetic_config(42);
    let (base, _) = run(42, 0, 30, &base_cfg);

    // Different run seed.
    let (other_seed, _) = run(43, 0, 30, &synthetic_config(43));
    assert_ne!(base, other_seed);

    // Different start tick (calendar inputs reach the phases).
    let (other_start, _) = run(42, 500, 30, &base_cfg);
    assert_ne!(base, other_start);

    // Same seed, different pad: the RNG substreams and the hash header both change.
    let mut world_pad = World::synthetic(Rung::S.counts().unwrap(), 42);
    let mut sched = Scheduler::new(0);
    let mut q = CommandQueue::<Cmd>::new();
    let mut cfg = base_cfg.clone();
    cfg.pack_hash = [7u8; 32];
    let r = advance_tick::<RedlineRules>(&mut world_pad, &mut sched, &mut q, &cfg).unwrap();
    assert_ne!(base, r.hash);

    // A rule_version bump changes the hash even with identical state.
    let mut cfg2 = base_cfg.clone();
    cfg2.rule_version = RULE_VERSION + 1;
    let (other_rule, _) = run(42, 0, 30, &cfg2);
    assert_ne!(base, other_rule);

    // And the pack hash constant used by the smoke harness is pinned.
    assert_eq!(synthetic_config(42).pack_hash, SYNTHETIC_PACK_HASH);
}

#[test]
fn cadence_table_and_stagger_shapes() {
    // tick 0 = 2000-01-01, a Saturday and day-of-month 1.
    let cfg = synthetic_config(42);
    let mut world = World::synthetic(Rung::S.counts().unwrap(), 42);
    let mut sched = Scheduler::new(0);
    let mut cmds = CommandQueue::<Cmd>::new();

    let r0 = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
    assert_eq!(r0.tick, 0);
    assert_eq!(r0.rev, 0);
    assert_eq!(
        r0.phases[0].units, 193,
        "economy runs for every alive country"
    );
    assert_eq!(r0.phases[1].units, 193);
    assert_eq!(
        r0.phases[2].units, 193,
        "diplomacy is due on day 1 via the monthly stagger"
    );
    // 4632 influence edges split over 28 buckets: bucket 0 holds ceil(4632/28) = 166.
    assert_eq!(r0.phases[3].units, 166);
    // Staggered monthly cabinet: slots 0,28,56,...,168 = 7 countries on day 1.
    assert_eq!(r0.phases[4].units, 7);
    assert_eq!(r0.phases[5].units, 96, "supply over active fronts");
    assert_eq!(r0.phases[6].units, 96, "combat over active fronts");
    assert_eq!(r0.phases[7].units, 1, "one due event row at tick 0");
    assert!(r0.signals_published > 0);

    // Commit advances rev and tick.
    assert_eq!(sched.rev(), 1);
    assert_eq!(sched.tick(), 1);
    // Dirty bits were cleared at commit.
    assert_eq!(world.countries.dirty.count_ones(), 0);

    // Day 2: AI picks the next 7 slots, no event is due, influence uses bucket 1.
    let r1 = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
    assert_eq!(r1.tick, 1);
    assert_eq!(r1.rev, 1);
    assert_eq!(r1.phases[4].units, 7);
    assert_eq!(r1.phases[7].units, 0);
    assert_eq!(
        r1.phases[3].units as usize,
        world.influence_buckets[1].len()
    );
    assert!(!r1.hash.iter().all(|b| *b == 0));
}

#[test]
fn quiet_sunday_skips_weekly_monthly_and_staggered_work() {
    // 2000-01-30 is tick 29: a Sunday with day-of-month 30 (no monthly window).
    let cfg = synthetic_config(42);
    let mut world = World::synthetic(Rung::S.counts().unwrap(), 42);
    let mut sched = Scheduler::new(Tick::from_ymd(2000, 1, 30).0);
    let mut cmds = CommandQueue::<Cmd>::new();
    let r = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
    assert_eq!(r.phases[0].units, 193, "daily economy still runs");
    assert_eq!(r.phases[1].units, 193, "daily politics still runs");
    assert_eq!(r.phases[2].units, 0, "diplomacy is weekly/monthly only");
    assert_eq!(r.phases[3].units, 0, "no influence bucket on day 30");
    assert_eq!(r.phases[4].units, 0, "no staggered cabinet on day 30");
    assert_eq!(r.phases[5].units, 96);
    assert_eq!(r.phases[6].units, 96);
    // Due rows at ticks 0,7,14,21,28 all arrive on the first tick actually simulated.
    assert_eq!(r.phases[7].units, 5);
}

#[test]
fn commands_are_sorted_deduplicated_and_revision_fenced() {
    let make = |order: &[usize]| {
        let mut world = World::synthetic(Rung::S.counts().unwrap(), 7);
        let mut sched = Scheduler::new(0);
        let mut q = CommandQueue::<Cmd>::new();
        let country = CountryId::new(5, 0);
        let all = [
            Command::new(
                0,
                1,
                0,
                Cmd::SetStability {
                    country,
                    value: Bps(7_500),
                },
            ),
            Command::new(
                1,
                1,
                0,
                Cmd::AddTreasury {
                    country,
                    delta: Cents(1_000),
                },
            ),
            Command::new(
                0,
                2,
                0,
                Cmd::AddTreasury {
                    country,
                    delta: Cents(250),
                },
            ),
            Command::new(
                1,
                2,
                0,
                Cmd::AddTreasury {
                    country,
                    delta: Cents(-1_000),
                },
            ),
        ];
        for &i in order {
            q.push(all[i].clone());
        }
        let cfg = synthetic_config(7);
        let report = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut q, &cfg).unwrap();
        (report.hash, world.countries.treasury[5].0, report.rejected)
    };

    let base = make(&[0, 1, 2, 3]);
    assert_eq!(base.2, [RejectCode::None; 4]);
    for order in [[3, 2, 1, 0], [2, 0, 3, 1], [1, 3, 0, 2]] {
        let got = make(&order);
        assert_eq!(got.0, base.0, "shuffled arrival order {order:?}");
        assert_eq!(got.1, base.1);
    }

    // The four commands net to +250 cents on top of the same tick without commands.
    let clean = {
        let mut world = World::synthetic(Rung::S.counts().unwrap(), 7);
        let mut sched = Scheduler::new(0);
        let mut q = CommandQueue::<Cmd>::new();
        advance_tick::<RedlineRules>(&mut world, &mut sched, &mut q, &synthetic_config(7)).unwrap();
        world.countries.treasury[5].0
    };
    assert_eq!(base.1, clean + 250);

    // Duplicate seq is a no-op, stale tick_guard is rejected, stale handle is rejected.
    let mut world = World::synthetic(Rung::S.counts().unwrap(), 7);
    let mut sched = Scheduler::new(0);
    let mut q = CommandQueue::<Cmd>::new();
    let country = CountryId::new(5, 0);
    let stale = CountryId::new(5, 9);
    q.push(Command::new(
        0,
        1,
        0,
        Cmd::AddTreasury {
            country,
            delta: Cents(1_000),
        },
    ));
    q.push(Command::new(
        0,
        1,
        0,
        Cmd::AddTreasury {
            country,
            delta: Cents(1_000),
        },
    ));
    q.push(Command::new(
        0,
        2,
        4,
        Cmd::AddTreasury {
            country,
            delta: Cents(1_000),
        },
    ));
    q.push(Command::new(
        0,
        3,
        0,
        Cmd::AddTreasury {
            country: stale,
            delta: Cents(1_000),
        },
    ));
    q.push(Command::new(
        0,
        4,
        0,
        Cmd::SetStability {
            country,
            value: Bps(20_000),
        },
    ));
    let cfg = synthetic_config(7);
    let report = advance_tick::<RedlineRules>(&mut world, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(world.countries.treasury[5].0, clean + 1_000);
    for code in [
        RejectCode::DuplicateSeq,
        RejectCode::StaleGuard,
        RejectCode::InvalidTarget,
        RejectCode::OutOfRange,
    ] {
        assert!(
            report.rejected.contains(&code),
            "missing {code:?} in {:?}",
            report.rejected
        );
    }
}

#[test]
fn hash_hex_round_trips_length() {
    let h = replay_hash(Rung::S, 1, 0, 1);
    let hex = hash_hex(&h);
    assert_eq!(hex.len(), 32);
    assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
}
