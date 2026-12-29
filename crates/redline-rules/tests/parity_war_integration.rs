//! Phase 3 runtime integration fixtures: L2 front commander (weekly + signal wake + manual
//! override), L3 crisis/due-row responder, air/naval mission pool + nuclear deterrence state
//! updates, crisis signal-index wake-ups, and S-rung column movement through real ticks.
use redline_rules::calendar::{RedlineTick, from_ymd};

use dzygar_core::{Bps, Tick};
use dzygar_flow::{Command, CommandQueue, Scheduler, TickBudget, TickCtx, advance_tick};
use dzygar_world::write_hash;
use redline_rules::airnav::{
    air_attrition_loss_bps, naval_attrition_loss_bps, theatre_air_pool_bps, theatre_naval_pool_bps,
};
use redline_rules::crisis::{ALL_CARDS_MASK, CRISES, CrisisEvent};
use redline_rules::nuclear::deterrence_score;
use redline_rules::phases::ai as ai_phase;
use redline_rules::phases::events::{self as events_phase, EventsPatch};
use redline_rules::signals;
use redline_rules::war::{POSTURE_HOLD, POSTURE_WITHDRAW};
use redline_rules::{
    Cmd, Counts, DueRow, FrontId, RULE_VERSION, RedlineRules, SYNTHETIC_PACK_HASH, World,
    synthetic_config,
};

fn cx(tick: u64) -> TickCtx {
    TickCtx {
        tick,
        rev: 0,
        seed: 42,
        pack_hash: SYNTHETIC_PACK_HASH,
        rule_version: RULE_VERSION,
        budget: TickBudget::unlimited(),
        calendar: redline_rules::REDLINE_CALENDAR,
    }
}

#[test]
fn parity_integration_l2_front_commander_weekly_and_manual_override() {
    // 2024-01-08 is a Monday inside the authored scenario's first week.
    let monday = from_ymd(2024, 1, 8).0;
    assert!(Tick(monday).is_weekly());
    let cfg = synthetic_config(42);

    let mut w = World::scenario_s12();
    let mut sched = Scheduler::new(monday);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    // RUS 6000/5000, supply 8500/9000, reserves 2000: Push outranks Hold/Reinforce.
    assert_eq!(w.fronts.posture[0], 1, "L2 commander chooses Push");
    assert_eq!(w.fronts.manual_order[0], 0);

    // A player posture command marks the front manual and L2 never overwrites it.
    let mut wm = World::scenario_s12();
    let mut schedm = Scheduler::new(monday);
    let mut qm = CommandQueue::<Cmd>::new();
    qm.push(Command::new(
        0,
        1,
        monday,
        Cmd::SetFrontPosture {
            front: FrontId::new(0, 0),
            posture: POSTURE_HOLD,
        },
    ));
    advance_tick::<RedlineRules>(&mut wm, &mut schedm, &mut qm, &cfg).unwrap();
    assert_eq!(wm.fronts.posture[0], POSTURE_HOLD);
    assert_eq!(wm.fronts.manual_order[0], 1);
}

#[test]
fn parity_integration_front_signal_cut_wakes_commander_then_restore() {
    let cfg = synthetic_config(42);
    let mut w = World::scenario_s12();
    // Clear RUS's only depot: its front anchor loses network supply.
    w.states.depot_bps[14] = Bps(0);
    let mut sched = Scheduler::new(from_ymd(2024, 1, 3).0); // Wednesday
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert!(w.fronts.wake.contains(0), "cut publishes front wake");
    assert_eq!(w.fronts.cut_a[0], 1);
    assert_eq!(w.fronts.status[0], 0);
    assert!(w.fronts.supply_a[0].0 < 8_500);

    // Thursday is not a Monday, but the signal wake runs the L2 commander: encircled => Withdraw.
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.fronts.posture[0], POSTURE_WITHDRAW);
    assert!(!w.fronts.wake.contains(0), "wake cleared after order");

    // Restore the depot on Friday: supply phase reconnects and publishes a fresh wake.
    w.states.depot_bps[14] = Bps(10_000);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.fronts.cut_a[0], 0);
    assert!(w.fronts.wake.contains(0), "restore publishes wake");
    assert_eq!(
        w.fronts.posture[0], POSTURE_WITHDRAW,
        "AI ran before supply on Friday"
    );

    // Saturday: the wake lets the commander react with supplied facts and leave Withdraw.
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_ne!(w.fronts.posture[0], POSTURE_WITHDRAW);
    assert!(!w.fronts.wake.contains(0));
}

#[test]
fn parity_integration_l3_crisis_responder_chooses_main_or_containment() {
    let tick = from_ymd(2002, 1, 7).0; // Monday inside all windows

    // High stability + low war support: containment/alt response (stability -80 not -200).
    let mut w = World::scenario_s12();
    w.countries.stability[0] = Bps(7_000);
    w.countries.war_support[0] = Bps(1_000);
    let patch = EventsPatch::Crisis {
        slot: 0,
        card: 4,
        event: CrisisEvent::Fired(CRISES[4].fire),
    };
    events_phase::merge(&mut w, vec![patch], &cx(tick));
    assert_eq!(w.countries.stability[0], Bps(6_920));
    assert_eq!(w.countries.war_support[0], Bps(1_000));
    assert_eq!(w.countries.crisis_resolved[0] & (1 << 4), 1 << 4);
    assert_eq!(w.countries.crisis_armed[0] & (1 << 4), 1 << 4);
    assert_eq!(w.countries.crisis_alt[0] & (1 << 4), 0);

    // Low stability + high war support: authored main response (stability -200, war +300).
    let mut w2 = World::scenario_s12();
    w2.countries.stability[0] = Bps(3_000);
    w2.countries.war_support[0] = Bps(5_000);
    let patch2 = EventsPatch::Crisis {
        slot: 0,
        card: 4,
        event: CrisisEvent::Fired(CRISES[4].fire),
    };
    events_phase::merge(&mut w2, vec![patch2], &cx(tick));
    assert_eq!(w2.countries.stability[0], Bps(2_800));
    assert_eq!(w2.countries.war_support[0], Bps(5_300));
    assert_eq!(w2.countries.crisis_resolved[0] & (1 << 4), 1 << 4);
}

#[test]
fn parity_integration_l3_due_row_responder_runs_from_tick() {
    // Tiny world with a single due row on a quiet Sunday (day 30: no templates, no cabinet).
    let start = from_ymd(2024, 1, 30).0;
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
    w.due_rows.push(DueRow {
        due_tick: start,
        event_id: 0,
        country: 0,
    });
    w.due_head = 0;
    w.countries.crisis_resolved[0] = ALL_CARDS_MASK;
    w.countries.stability[0] = Bps(5_000);
    w.countries.war_support[0] = Bps(2_000);
    let pp_before = w.countries.pp[0];
    let mut sched = Scheduler::new(start);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &synthetic_config(42)).unwrap();
    // Responder chooses conciliate (stability +1 bps) rather than grant (+1 PP).
    assert_eq!(w.countries.stability[0], Bps(5_001));
    assert_eq!(w.countries.pp[0], pp_before);
    assert_eq!(w.due_head, 1);
}

#[test]
fn parity_integration_airnav_nuclear_phase_updates_and_combat_attrition() {
    // Direct AI phase eval/merge preserves exact authored formulas.
    let mut w = World::scenario_s12();
    w.countries.war_support[2] = Bps(5_000);
    w.countries.stability[2] = Bps(7_000);
    w.countries.power_rank[2] = 1;
    w.countries.warheads[2] = 300;
    w.countries.survivable_fraction_bps[2] = Bps(4_500);
    let c = cx(from_ymd(2024, 1, 3).0);
    let patch = ai_phase::eval(&w, 2, &c);
    ai_phase::merge(&mut w, vec![patch], &c);
    assert_eq!(
        w.countries.air_pool_bps[2],
        theatre_air_pool_bps(5_000, 7_000, 1)
    );
    assert_eq!(
        w.countries.naval_pool_bps[2],
        theatre_naval_pool_bps(7_000, 1)
    );
    assert_eq!(
        w.countries.deterrence_score[2],
        deterrence_score(300, Bps(4_500)) as u16
    );

    // A full Wednesday tick updates RUS's stagger-day pools and keeps deterrence consistent.
    let mut w2 = World::scenario_s12();
    let mut sched = Scheduler::new(from_ymd(2024, 1, 3).0);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w2, &mut sched, &mut q, &synthetic_config(42)).unwrap();
    assert!(w2.countries.air_pool_bps[2].0 > 0);
    assert!(w2.countries.naval_pool_bps[2].0 > 0);
    for s in 0..12 {
        assert_eq!(
            w2.countries.deterrence_score[s],
            deterrence_score(
                u32::from(w2.countries.warheads[s]),
                w2.countries.survivable_fraction_bps[s]
            ) as u16
        );
    }

    // Combat phase applies exact air/naval attrition to active front pools (Thursday: no
    // stagger-day pool refresh for RUS/POL).
    let mut w3 = World::scenario_s12();
    w3.countries.air_pool_bps[2] = Bps(5_000);
    w3.countries.air_pool_bps[10] = Bps(5_000);
    w3.countries.naval_pool_bps[2] = Bps(5_000);
    w3.countries.naval_pool_bps[10] = Bps(5_000);
    let mut sched3 = Scheduler::new(from_ymd(2024, 1, 4).0); // Thursday day 4
    let mut q3 = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w3, &mut sched3, &mut q3, &synthetic_config(42)).unwrap();
    let air_loss = air_attrition_loss_bps(5_000, 5_000).0;
    let naval_loss = naval_attrition_loss_bps(5_000, 5_000).0;
    assert_eq!(air_loss, 100);
    assert_eq!(naval_loss, 150);
    assert_eq!(w3.countries.air_pool_bps[2], Bps(4_900));
    assert_eq!(w3.countries.air_pool_bps[10], Bps(4_900));
    assert_eq!(w3.countries.naval_pool_bps[2], Bps(4_850));
    assert_eq!(w3.countries.naval_pool_bps[10], Bps(4_850));
}

#[test]
fn parity_integration_signal_index_wakes_only_subscribed_crisis_card() {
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
    w.dormant_cards = 0;
    w.countries.stability[0] = Bps(9_000);
    w.countries.war_support[0] = Bps(5_000);
    w.countries.crisis_resolved[0] = 0;
    w.countries.crisis_armed[0] = 0;
    w.countries.crisis_alt[0] = 0;
    w.countries.crisis_dirty_mask[0] = 0;
    w.countries.crisis_dirty.clear(0);
    w.countries.crisis_signal_state[0] = signals::country_signal_mask(&w, 0);

    // Cross the stability bucket (< 4800) before a Monday tick inside the 2001+ window.
    w.countries.stability[0] = Bps(4_000);
    let monday = from_ymd(2001, 1, 8).0; // Monday, day 8: slot 0 has no template shock
    assert!(Tick(monday).is_weekly());
    let mut sched = Scheduler::new(monday);
    let mut q = CommandQueue::<Cmd>::new();
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &synthetic_config(42)).unwrap();
    // Card 3 (social unrest, stability < 4800) was woken and evaluated; its armed bit is set
    // and it stays dirty until resolved, while no unrelated card was woken.
    assert_ne!(w.countries.crisis_armed[0] & (1 << 3), 0);
    assert_ne!(
        (w.countries.crisis_resolved[0] | w.countries.crisis_dirty_mask[0]) & (1 << 3),
        0
    );
    assert_eq!(w.countries.crisis_dirty_mask[0] & !(1 << 3), 0);
}

#[test]
fn parity_integration_s_rung_war_columns_move_and_replay_identically() {
    let counts = redline_rules::Rung::S.counts().unwrap();
    let run = || {
        let mut w = World::synthetic(counts, 42);
        let mut hash = write_hash(&w);
        let mut sched = Scheduler::new(from_ymd(2024, 1, 1).0); // Monday
        let mut q = CommandQueue::<Cmd>::new();
        let cfg = synthetic_config(42);
        for _ in 0..35 {
            hash = advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg)
                .unwrap()
                .hash;
        }
        (hash, w)
    };
    let (h1, w1) = run();
    let (h2, _) = run();
    assert_eq!(h1, h2);
    // Columns really moved through the phases.
    assert!(w1.fronts.strength_a.iter().any(|&v| v < 9_000));
    assert!(w1.states.supply_bps.iter().any(|&v| v.0 > 0));
    assert!(w1.fronts.posture.iter().any(|&p| p != POSTURE_HOLD));
    assert!(w1.fronts.dirty.count_ones() == 0);
    assert!(w1.countries.dirty.count_ones() == 0);
    assert!(w1.countries.ai_serial.iter().all(|&v| v >= 1));
    assert!(w1.countries.air_pool_bps.iter().all(|p| p.0 > 0));
    assert!(w1.countries.naval_pool_bps.iter().all(|p| p.0 > 0));
    for s in 0..w1.countries.len() {
        assert_eq!(
            w1.countries.deterrence_score[s],
            deterrence_score(
                u32::from(w1.countries.warheads[s]),
                w1.countries.survivable_fraction_bps[s]
            ) as u16
        );
        assert!((0..=10_000).contains(&w1.countries.air_pool_bps[s].0));
        assert!((0..=10_000).contains(&w1.countries.naval_pool_bps[s].0));
    }
}

#[test]
fn parity_integration_broken_front_occupation_replays_deterministically() {
    let run = || {
        let mut w = World::scenario_s12();
        w.fronts.strength_a[0] = 9_900;
        w.fronts.strength_b[0] = 100;
        w.fronts.supply_a[0] = Bps(10_000);
        w.fronts.supply_b[0] = Bps(10_000);
        w.fronts.posture[0] = 2; // Encircle
        let mut sched = Scheduler::new(from_ymd(2024, 1, 3).0);
        let mut q = CommandQueue::<Cmd>::new();
        let cfg = synthetic_config(42);
        for _ in 0..30 {
            advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
        }
        (write_hash(&w), w)
    };
    let (h1, w1) = run();
    let (h2, _) = run();
    assert_eq!(h1, h2);
    assert_eq!(w1.fronts.status[0], 1);
    assert_eq!(w1.states.controller[54], 2);
    assert!(w1.occupied_states.contains(&54));
    assert!(w1.states.control_bps[54].0 != 5_000 || w1.states.resistance_bps[54].0 != 2_500);
    assert!((0..=10_000).contains(&w1.states.control_bps[54].0));
    assert!((0..=10_000).contains(&w1.states.resistance_bps[54].0));
}
