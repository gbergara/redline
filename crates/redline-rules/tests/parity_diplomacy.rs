//! Parity fixtures for diplomacy (Appendix B cards 6 & 8; provenance rows `DIPLOMACY.*`).
//! UNSC/GA exact thresholds, voting window/early lock, cooldowns/costs, NATO program timings,
//! subject ladder + satellite tribute columns, UN membership bonus and snapshot round-trip.
use redline_rules::calendar::from_ymd;

use dzygar_core::Bps;
use dzygar_flow::{CommandQueue, RejectCode, Scheduler, advance_tick};
use redline_rules::diplomacy::{
    ASSOCIATED_SHARE_GATE_BPS, MAKE_SATELLITE_PP_COST, NATO_APPLY_PP_COST, NATO_ARTICLE5_DAYS,
    NATO_LEAVE_PP_COST, NATO_MEMBER, NATO_NONE, NATO_PENDING, NATO_PROCESSING_DAYS,
    NATO_REAPPLY_COOLDOWN_DAYS, POWER_RANK_COUNT, POWER_RANK_KEYS, SAT_CIVILIAN_INDUSTRY_BPS,
    SAT_EXTRA_TRADE_BPS, SAT_MANPOWER_SHARE_BPS, SAT_MILITARY_INDUSTRY_BPS,
    SAT_TRADE_COST_REDUCTION_BPS, SATELLITE_SHARE_GATE_BPS, SUBJECT_AUTONOMOUS,
    SUBJECT_INDEPENDENT, SUBJECT_PUPPET, SUBJECT_SATELLITE, article5_active, article5_triggers,
    invoke_article5, make_satellite, nato_apply, nato_blacklist, nato_leave, power_rank_key,
    process_nato_application, refresh_subject_tiers, subject_can_declare_war, subject_tribute,
    tier_for_share,
};
use redline_rules::influence::{
    REDUCE_AUTONOMY_COOLDOWN_DAYS, REDUCE_AUTONOMY_STEP_BPS, reduce_autonomy, reduce_autonomy_step,
};
use redline_rules::politics::{UN_MEMBER_STABILITY_BONUS_BPS as POL_UN_STAB, coalition_governs};
use redline_rules::un::{
    GA_BUDGET_RATE_PP_COST, GA_DEV_PROPOSAL_PP_COST, PROPOSAL_MOTION_COUNT, ProposalMotion,
    UN_ASCENSION_ELIGIBILITY_BPS, UN_BUDGET_RATE_MAX_BPS, UN_BUDGET_RATE_MIN_BPS,
    UN_GA_COOLDOWN_DAYS, UN_MEMBER_PP_GAIN_BONUS_BPS, UN_MEMBER_STABILITY_BONUS_BPS,
    UN_UNSC_COOLDOWN_DAYS, UN_VOTE_CLOSE_DAY, UN_VOTING_WINDOW_DAYS, UNSC_PASS_YES,
    UNSC_PROPOSAL_PP_COST, UNSC_SEATS, UnChamber, ascension_eligible, early_lock,
    ga_simple_majority, ga_two_thirds, motion_passes, pp_gain_with_bonus, propose, step,
    unsc_passes, valid_budget_rate_bps, vote_window_closed,
};
use redline_rules::{
    Cmd, CountryId, EdgeId, RedlineRules, WORLD_SNAPSHOT_MAGIC, WORLD_SNAPSHOT_VERSION, World,
    decode_world, encode_world,
};

fn usa() -> CountryId {
    CountryId::new(0, 0)
}
fn chn() -> CountryId {
    CountryId::new(1, 0)
}
fn deu() -> CountryId {
    CountryId::new(3, 0)
}
fn start_tick() -> u64 {
    from_ymd(2024, 1, 3).0
}
fn add_edge(world: &mut World, owner_raw: u32, target_raw: u32, share: Bps) {
    let id: EdgeId = world.edge_slots.alloc();
    debug_assert_eq!(id.slot(), world.influence.len());
    world.influence.push(owner_raw, target_raw, share);
    world.rebuild_influence_buckets();
}

#[test]
fn parity_card6_unsc_veto_and_threshold_fixtures() {
    // Appendix B card 6 fixtures:
    // (a) 9 yes, 0 P5 no -> pass
    // (b) 14 yes, 1 P5 no -> fail (veto)
    // (c) 8 yes, 0 no -> fail (threshold)
    // (d) 11 yes, 1 non-P5 no -> pass
    assert!(unsc_passes(9, false));
    assert!(!unsc_passes(14, true));
    assert!(!unsc_passes(8, false));
    assert!(unsc_passes(11, false));
    // Boundaries.
    assert_eq!(UNSC_SEATS, 15);
    assert_eq!(UNSC_PASS_YES, 9);
    assert!(!unsc_passes(8, false));
    assert!(!unsc_passes(9, true));
    assert!(unsc_passes(9, false));
}

#[test]
fn parity_card6_ga_thresholds_abstentions_and_motions() {
    // Ascension two-thirds: 2/3−1 fails, exact 2/3 passes (300 cast: 199 vs 200).
    assert!(!ga_two_thirds(199, 101));
    assert!(ga_two_thirds(200, 100));
    assert!(ga_two_thirds(67, 33));
    assert!(!ga_two_thirds(66, 34));
    // Simple majority: abstentions are in neither side.
    assert!(ga_simple_majority(6, 5));
    assert!(!ga_simple_majority(5, 5));
    assert!(!ga_simple_majority(0, 0));
    assert!(ga_simple_majority(1, 0));

    // Motion → chamber and threshold mapping for all six motions.
    assert_eq!(PROPOSAL_MOTION_COUNT, 6);
    let motions = [
        (
            0u8,
            ProposalMotion::UnscResolution,
            UnChamber::Unsc,
            250,
            20,
        ),
        (1, ProposalMotion::GaRaidSanctions, UnChamber::Ga, 150, 50),
        (2, ProposalMotion::GaDevelopment, UnChamber::Ga, 150, 50),
        (3, ProposalMotion::GaAscension, UnChamber::Ga, 150, 50),
        (4, ProposalMotion::GaUnscSeat, UnChamber::Ga, 150, 50),
        (5, ProposalMotion::GaBudgetRate, UnChamber::Ga, 200, 50),
    ];
    assert_eq!(UNSC_PROPOSAL_PP_COST, 250);
    assert_eq!(GA_DEV_PROPOSAL_PP_COST, 150);
    assert_eq!(GA_BUDGET_RATE_PP_COST, 200);
    assert_eq!(UN_UNSC_COOLDOWN_DAYS, 20);
    assert_eq!(UN_GA_COOLDOWN_DAYS, 50);
    for (id, motion, chamber, cost, cooldown) in motions {
        let parsed = ProposalMotion::from_u8(id).unwrap();
        assert_eq!(parsed, motion);
        assert_eq!(parsed.chamber(), chamber);
        assert_eq!(parsed.pp_cost(), cost);
        assert_eq!(parsed.cooldown_days(), cooldown);
    }
    // UNSC uses veto; GA raid/development simple majority; ascension/seat/budget two-thirds.
    assert!(!motion_passes(ProposalMotion::UnscResolution, 9, 0, true));
    assert!(motion_passes(ProposalMotion::UnscResolution, 9, 0, false));
    // Raid development: yes > no passes even below two-thirds.
    assert!(motion_passes(ProposalMotion::GaRaidSanctions, 6, 5, false));
    assert!(motion_passes(ProposalMotion::GaDevelopment, 6, 5, false));
    assert!(!motion_passes(ProposalMotion::GaAscension, 66, 34, false));
    assert!(motion_passes(ProposalMotion::GaAscension, 67, 33, false));
    assert!(!motion_passes(ProposalMotion::GaUnscSeat, 66, 34, false));
    assert!(motion_passes(ProposalMotion::GaUnscSeat, 67, 33, false));
    assert!(!motion_passes(ProposalMotion::GaBudgetRate, 66, 34, false));
    assert!(motion_passes(ProposalMotion::GaBudgetRate, 67, 33, false));
}

#[test]
fn parity_card6_voting_window_early_lock_rate_band_ascension() {
    assert_eq!(UN_VOTING_WINDOW_DAYS, 4);
    assert_eq!(UN_VOTE_CLOSE_DAY, 5);
    assert!(!vote_window_closed(100, 104));
    assert!(vote_window_closed(100, 105));

    // Early mathematical lock.
    assert_eq!(
        early_lock(ProposalMotion::UnscResolution, 9, 0, 6, false),
        Some(true)
    );
    assert_eq!(
        early_lock(ProposalMotion::UnscResolution, 8, 0, 0, false),
        Some(false)
    );
    assert_eq!(
        early_lock(ProposalMotion::UnscResolution, 14, 1, 0, true),
        Some(false)
    );
    assert_eq!(
        early_lock(ProposalMotion::UnscResolution, 8, 0, 1, false),
        None
    );
    // GA simple majority: 6 yes > 0 no + 4 remaining -> locked pass; 5 yes vs 6 remaining and
    // 0 no -> not locked.
    assert_eq!(
        early_lock(ProposalMotion::GaRaidSanctions, 6, 0, 4, false),
        Some(true)
    );
    assert_eq!(
        early_lock(ProposalMotion::GaRaidSanctions, 5, 0, 6, false),
        None
    );
    assert_eq!(
        early_lock(ProposalMotion::GaRaidSanctions, 0, 5, 5, false),
        Some(false)
    );
    // Two-thirds locks: already 2/3 of all remaining counts; fail lock if even all remaining
    // yes cannot reach 2/3.
    assert_eq!(
        early_lock(ProposalMotion::GaAscension, 70, 0, 10, false),
        Some(true)
    );
    assert_eq!(
        early_lock(ProposalMotion::GaAscension, 0, 60, 100, false),
        Some(false)
    );
    assert_eq!(
        early_lock(ProposalMotion::GaAscension, 50, 20, 30, false),
        None
    );

    // Budget rate band 0.01%–0.1% = 1..=10 bps.
    assert_eq!(UN_BUDGET_RATE_MIN_BPS, 1);
    assert_eq!(UN_BUDGET_RATE_MAX_BPS, 10);
    assert!(!valid_budget_rate_bps(0));
    assert!(valid_budget_rate_bps(1));
    assert!(valid_budget_rate_bps(10));
    assert!(!valid_budget_rate_bps(11));

    // Ascension eligibility ≈40% of GA membership, both sides.
    assert_eq!(UN_ASCENSION_ELIGIBILITY_BPS, 4_000);
    assert!(ascension_eligible(40, 100));
    assert!(!ascension_eligible(39, 100));
    assert!(ascension_eligible(2, 5));
    assert!(!ascension_eligible(1, 5));
    assert!(!ascension_eligible(0, 0));
}

#[test]
fn parity_card6_proposal_costs_cooldowns_and_world_step() {
    let mut w = World::scenario_s12();
    // Insufficient PP: UNSC costs 250 (249 refused, 250 accepted).
    w.countries.pp[0] = 249;
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::UnscResolution as u8,
            u32::MAX,
            0,
            100
        ),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 1_000;
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::UnscResolution as u8,
            u32::MAX,
            0,
            100
        ),
        Ok(())
    );
    assert_eq!(w.countries.pp[0], 750);
    assert!(w.un.active);
    assert_eq!(w.un.closes_tick, 105);
    assert_eq!(w.countries.unsc_cooldown_until[0], 120);
    // Another proposal while one is active is refused.
    assert_eq!(
        propose(
            &mut w,
            chn(),
            ProposalMotion::GaDevelopment as u8,
            u32::MAX,
            0,
            100
        ),
        Err(RejectCode::AlreadyActive)
    );
    // Step drains the voters deterministically and applies the motion; window closes at day 5.
    let cast = step(&mut w, 100, 42);
    assert!(cast > 0);
    if w.un.active {
        step(&mut w, 105, 42);
    }
    assert!(!w.un.active);
    // New proposal by USA blocked by 20-day cooldown until 120; exactly at 120 allowed.
    // UNSC cooldown is 20 days: 119 closed, 120 open. GA has its own 50-day cooldown.
    w.countries.pp[0] = 750;
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::UnscResolution as u8,
            u32::MAX,
            0,
            119
        ),
        Err(RejectCode::CooldownActive)
    );
    w.countries.pp[0] = 200;
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::GaDevelopment as u8,
            u32::MAX,
            0,
            120
        ),
        Ok(())
    );
    assert_eq!(w.countries.pp[0], 50);
    assert_eq!(w.countries.ga_cooldown_until[0], 170);
    step(&mut w, 120, 42);
    if w.un.active {
        step(&mut w, 125, 42);
    }
    assert!(!w.un.active);
    w.countries.pp[0] = 200;
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::GaDevelopment as u8,
            u32::MAX,
            0,
            169
        ),
        Err(RejectCode::CooldownActive)
    );
    assert_eq!(
        propose(
            &mut w,
            usa(),
            ProposalMotion::GaDevelopment as u8,
            u32::MAX,
            0,
            170
        ),
        Ok(())
    );
    // Budget-rate motion validates the rate band.
    let mut w2 = World::scenario_s12();
    w2.countries.pp[0] = 500;
    assert_eq!(
        propose(
            &mut w2,
            usa(),
            ProposalMotion::GaBudgetRate as u8,
            u32::MAX,
            0,
            10
        ),
        Err(RejectCode::OutOfRange)
    );
    assert_eq!(
        propose(
            &mut w2,
            usa(),
            ProposalMotion::GaBudgetRate as u8,
            u32::MAX,
            11,
            10
        ),
        Err(RejectCode::OutOfRange)
    );
    assert_eq!(
        propose(
            &mut w2,
            usa(),
            ProposalMotion::GaBudgetRate as u8,
            u32::MAX,
            10,
            10
        ),
        Ok(())
    );
    assert_eq!(w2.countries.pp[0], 300);
}

#[test]
fn parity_card8_nato_apply_process_blacklist_leave_article5() {
    let mut w = World::scenario_s12();
    // CHN is not a NATO member; USA is the leader/member.
    assert_eq!(w.nato_leader, 0);
    assert_eq!(NATO_APPLY_PP_COST, 50);
    assert_eq!(NATO_LEAVE_PP_COST, 100);
    assert_eq!(w.countries.nato_status[0], NATO_MEMBER);
    assert_eq!(w.countries.nato_status[1], NATO_NONE);
    // Apply 50 PP boundary.
    w.countries.pp[1] = 49;
    assert_eq!(
        nato_apply(&mut w, chn(), 100),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[1] = 50;
    assert_eq!(nato_apply(&mut w, chn(), 100), Ok(()));
    assert_eq!(w.countries.pp[1], 0);
    assert_eq!(w.countries.nato_status[1], NATO_PENDING);
    assert_eq!(
        nato_apply(&mut w, chn(), 101),
        Err(RejectCode::AlreadyActive)
    );
    // 30-day processing: day 129 stays pending; day 130 becomes member.
    assert_eq!(NATO_PROCESSING_DAYS, 30);
    assert!(!process_nato_application(&mut w, 1, 129));
    assert_eq!(w.countries.nato_status[1], NATO_PENDING);
    assert!(process_nato_application(&mut w, 1, 130));
    assert_eq!(w.countries.nato_status[1], NATO_MEMBER);

    // Leave costs 100 PP and starts the 270-day re-apply cooldown.
    w.countries.pp[1] = 99;
    assert_eq!(
        nato_leave(&mut w, chn(), 200),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[1] = 100;
    assert_eq!(nato_leave(&mut w, chn(), 200), Ok(()));
    assert_eq!(w.countries.pp[1], 0);
    assert_eq!(w.countries.nato_status[1], NATO_NONE);
    // 269 days later still in cooldown; 270 days later open (with 50 PP).
    w.countries.pp[1] = 50;
    assert_eq!(
        nato_apply(&mut w, chn(), 469),
        Err(RejectCode::CooldownActive)
    );
    assert_eq!(nato_apply(&mut w, chn(), 470), Ok(()));
    assert_eq!(NATO_REAPPLY_COOLDOWN_DAYS, 270);

    // Leader blacklist: only the leader may blacklist; target must be a non-member.
    assert_eq!(
        nato_blacklist(&mut w, chn(), deu(), 500),
        Err(RejectCode::GateClosed)
    );
    assert_eq!(
        nato_blacklist(&mut w, usa(), usa(), 500),
        Err(RejectCode::GateClosed)
    );
    let jpn = CountryId::new(4, 0); // not a NATO member in scenario_s12
    assert_eq!(nato_blacklist(&mut w, usa(), jpn, 500), Ok(()));
    w.countries.pp[4] = 100;
    assert_eq!(nato_apply(&mut w, jpn, 500), Err(RejectCode::GateClosed));
    w.countries.nato_status[1] = NATO_MEMBER;
    assert_eq!(
        nato_blacklist(&mut w, usa(), chn(), 501),
        Err(RejectCode::GateClosed)
    );

    // Article 5: member triggers; 30-day active window; non-member refused.
    assert!(article5_triggers(&w, 0));
    assert!(!article5_triggers(&w, 4));
    let jpn = CountryId::new(4, 0);
    assert_eq!(
        invoke_article5(&mut w, jpn, 600),
        Err(RejectCode::GateClosed)
    );
    assert_eq!(invoke_article5(&mut w, usa(), 600), Ok(()));
    assert_eq!(NATO_ARTICLE5_DAYS, 30);
    assert!(article5_active(&w, 0, 629));
    assert!(!article5_active(&w, 0, 630));
}

#[test]
fn parity_card8_subject_ladder_satellite_tributes_and_autonomy() {
    assert_eq!(SATELLITE_SHARE_GATE_BPS, 8_100);
    assert_eq!(ASSOCIATED_SHARE_GATE_BPS, 5_000);
    // Share tier boundaries.
    assert_eq!(tier_for_share(Bps(4_999)), SUBJECT_INDEPENDENT);
    assert_eq!(tier_for_share(Bps(5_000)), 1);
    assert_eq!(tier_for_share(Bps(8_099)), 1);
    assert_eq!(tier_for_share(Bps(8_100)), SUBJECT_SATELLITE);

    // Satellite tribute columns exact.
    let sat = subject_tribute(SUBJECT_SATELLITE);
    assert_eq!(sat.civilian_industry_bps, 2_500);
    assert_eq!(sat.civilian_industry_bps, SAT_CIVILIAN_INDUSTRY_BPS);
    assert_eq!(sat.military_industry_bps, 2_500);
    assert_eq!(sat.military_industry_bps, SAT_MILITARY_INDUSTRY_BPS);
    assert_eq!(sat.extra_trade_bps, 4_000);
    assert_eq!(sat.extra_trade_bps, SAT_EXTRA_TRADE_BPS);
    assert_eq!(sat.trade_cost_reduction_bps, 4_000);
    assert_eq!(sat.trade_cost_reduction_bps, SAT_TRADE_COST_REDUCTION_BPS);
    assert_eq!(sat.manpower_share_bps, 7_000);
    assert_eq!(sat.manpower_share_bps, SAT_MANPOWER_SHARE_BPS);
    assert!(!sat.can_declare_war);
    assert!(subject_tribute(SUBJECT_INDEPENDENT).can_declare_war);

    // Enslavement command at 8099 (closed) vs 8100 (open, 50 PP).
    assert_eq!(MAKE_SATELLITE_PP_COST, 50);
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(8_099));
    assert_eq!(
        make_satellite(&mut w, usa(), chn()),
        Err(RejectCode::GateClosed)
    );
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(8_100));
    w.countries.pp[0] = 49;
    assert_eq!(
        make_satellite(&mut w, usa(), chn()),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 50;
    assert_eq!(make_satellite(&mut w, usa(), chn()), Ok(()));
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(w.countries.subject_tier[1], SUBJECT_SATELLITE);
    assert_eq!(w.countries.subject_overlord[1], 0);
    assert!(!subject_can_declare_war(&w, 1));
    assert!(subject_can_declare_war(&w, 0));

    // Auto-influence tier refresh promotes on share crossing; never downgrades.
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(5_000));
    assert_eq!(refresh_subject_tiers(&mut w), 1);
    assert_eq!(w.countries.subject_tier[1], 1);
    w.influence.share_bps[0] = Bps(8_100);
    assert_eq!(refresh_subject_tiers(&mut w), 1);
    assert_eq!(w.countries.subject_tier[1], SUBJECT_SATELLITE);
    w.influence.share_bps[0] = Bps(100);
    assert_eq!(refresh_subject_tiers(&mut w), 0);
    assert_eq!(w.countries.subject_tier[1], SUBJECT_SATELLITE);

    // Reduce autonomy: 50 PP, 12% stacking step, 15-day cooldown, ladder advances.
    assert_eq!(REDUCE_AUTONOMY_STEP_BPS, 1_200);
    assert_eq!(reduce_autonomy_step(Bps(10_000)), Bps(8_800));
    assert_eq!(reduce_autonomy_step(Bps(8_800)), Bps(7_744));
    assert_eq!(reduce_autonomy_step(Bps(7_744)), Bps(6_815)); // 6814.72 -> 6815
    assert_eq!(REDUCE_AUTONOMY_COOLDOWN_DAYS, 15);
    let mut w = World::scenario_s12();
    add_edge(&mut w, usa().raw(), chn().raw(), Bps(8_100));
    w.countries.pp[0] = 200;
    let t0 = start_tick();
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), t0), Ok(()));
    assert_eq!(w.countries.autonomy_bps[1], Bps(8_800));
    assert_eq!(w.countries.subject_tier[1], 1);
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), t0 + 15), Ok(()));
    assert_eq!(w.countries.autonomy_bps[1], Bps(7_744));
    assert_eq!(w.countries.subject_tier[1], 2);
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), t0 + 30), Ok(()));
    assert_eq!(w.countries.autonomy_bps[1], Bps(6_815));
    assert_eq!(w.countries.subject_tier[1], SUBJECT_PUPPET);
    assert_eq!(reduce_autonomy(&mut w, usa(), chn(), t0 + 45), Ok(()));
    assert_eq!(w.countries.subject_tier[1], SUBJECT_AUTONOMOUS);
    assert_eq!(
        w.countries.autonomy_bps[1],
        reduce_autonomy_step(Bps(6_815))
    );
}

#[test]
fn parity_diplomacy_un_membership_bonus_power_ranks_and_snapshot() {
    assert_eq!(UN_MEMBER_STABILITY_BONUS_BPS, 100);
    assert_eq!(POL_UN_STAB, UN_MEMBER_STABILITY_BONUS_BPS);
    assert_eq!(UN_MEMBER_PP_GAIN_BONUS_BPS, 1_000);
    assert_eq!(redline_rules::un::stability_bonus_bps(true), 100);
    assert_eq!(redline_rules::un::stability_bonus_bps(false), 0);
    // +10% PP gain rounded half away from zero.
    assert_eq!(pp_gain_with_bonus(10, false), 10);
    assert_eq!(pp_gain_with_bonus(10, true), 11);
    assert_eq!(pp_gain_with_bonus(5, true), 6); // 5.5 -> 6
    assert_eq!(pp_gain_with_bonus(4, true), 4); // 4.4 -> 4
    // The weekly diplomacy phase feeds the bonus (10 base -> 11 member, 10 non-member).
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 100;
    w.countries.pp[1] = 100;
    w.countries.un_member[1] = 0;
    let monday = from_ymd(2024, 1, 8).0; // Monday
    let mut sched = Scheduler::new(monday);
    let mut q = CommandQueue::<Cmd>::new();
    let cfg = redline_rules::synthetic_config(42);
    advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
    assert_eq!(w.countries.pp[0], 111);
    assert_eq!(w.countries.pp[1], 110);
    // Non-member has no bonus; coalition helper sanity.
    assert!(coalition_governs(&w, 0));

    // Power ranking table.
    assert_eq!(POWER_RANK_COUNT, 5);
    assert_eq!(POWER_RANK_KEYS[0], "superpower");
    assert_eq!(power_rank_key(0), "superpower");
    assert_eq!(power_rank_key(4), "minor_power");
    assert_eq!(power_rank_key(99), "minor_power");

    // Snapshot magic/version bumped (Phase 2 statecraft/content + Phase 3 runtime → RLW8,
    // combat readiness factor → RLW9) and new state columns round-trip.
    assert_eq!(WORLD_SNAPSHOT_MAGIC, *b"RLW9");
    assert_eq!(WORLD_SNAPSHOT_VERSION, 9);
    let mut w = World::scenario_s12();
    w.countries.subject_tier[1] = SUBJECT_SATELLITE;
    w.countries.nato_status[1] = NATO_PENDING;
    w.countries.party_seats_bps[0] = [5_000, 500, 2_500, 2_000];
    w.countries.law_stance[0][2] = 2;
    w.countries.faction_id[0] = [1, 2, 3];
    w.countries.faction_opinion[0] = [19, 61, 80];
    w.un_ga_members = 12;
    let bytes = encode_world(&w);
    let back = decode_world(&bytes).unwrap();
    assert_eq!(
        redline_rules::hash_hex(&dzygar_world::write_hash(&w)).len(),
        32
    );
    assert_eq!(
        dzygar_world::write_hash(&w),
        dzygar_world::write_hash(&back)
    );
    assert_eq!(
        back.countries.party_seats_bps[0],
        [5_000, 500, 2_500, 2_000]
    );
    assert_eq!(back.countries.law_stance[0][2], 2);
    assert_eq!(back.countries.subject_tier[1], SUBJECT_SATELLITE);
    assert_eq!(back.un_ga_members, 12);
}
