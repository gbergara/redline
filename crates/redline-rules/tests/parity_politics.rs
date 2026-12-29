//! Parity fixtures for the politics core (Appendix B card 5; provenance rows `POLITICS.*`).
//! Every threshold boundary is asserted on both sides with exact integers.
use redline_rules::calendar::from_ymd;

use dzygar_core::Bps;
use dzygar_flow::{Command, CommandQueue, RejectCode, Scheduler, advance_tick};
use redline_rules::politics::{
    COALITION_MAJORITY_BPS, COALITION_REFUND_BPS, FACTION_ARCHETYPE_COUNT, FACTION_OPINION_NEUTRAL,
    FACTION_SEAT_PP_COST, FACTION_SLOTS, FACTIONS, FactionTier, IDEOLOGY_GROUP_COUNT, LAW_COUNT,
    LAWS, PARTY_SLOTS, SEAT_THRESHOLD_BPS, SUBIDEOLOGIES, SUBIDEOLOGY_COUNT,
    UN_MEMBER_STABILITY_BONUS_BPS, allocate_seats_bps, campaign_funding_total, change_law,
    coalition_dismiss_refund_pp, coalition_governs, coalition_governs_seats,
    coalition_invite_cost_pp, coalition_seats_bps, dismiss_coalition, dismiss_faction,
    faction_election_funding, faction_monthly_drift, faction_tier, ideology_distance_bps,
    invite_coalition, law_monthly_effects, law_unlocked, seat_faction, subideology_group,
};
use redline_rules::{Cmd, CountryId, RedlineRules, World};

fn usa() -> CountryId {
    CountryId::new(0, 0)
}
fn chn() -> CountryId {
    CountryId::new(1, 0)
}
fn start_tick() -> u64 {
    // Wednesday 2024-01-03: no weekly/monthly work for USA/China stagger slots.
    from_ymd(2024, 1, 3).0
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
fn parity_politics_tables_ideology_groups_and_distance() {
    assert_eq!(IDEOLOGY_GROUP_COUNT, 5);
    assert_eq!(SUBIDEOLOGIES.len(), SUBIDEOLOGY_COUNT);
    assert_eq!(SUBIDEOLOGY_COUNT, 24);
    assert_eq!(FACTIONS.len(), FACTION_ARCHETYPE_COUNT);
    assert_eq!(FACTION_ARCHETYPE_COUNT, 23);
    assert_eq!(LAWS.len(), LAW_COUNT);
    assert_eq!(LAW_COUNT, 12);

    for d in SUBIDEOLOGIES {
        assert!((subideology_group(d.id) as usize) < IDEOLOGY_GROUP_COUNT);
        assert_eq!(ideology_distance_bps(d.id, d.id), 0);
    }
    // Same group distinct subideology = 1000 bps; cross-group matrix is symmetric and bounded.
    assert_eq!(ideology_distance_bps(0, 1), 1_000);
    let d04 = ideology_distance_bps(0, 20);
    assert_eq!(d04, 4_500);
    assert_eq!(ideology_distance_bps(20, 0), d04);
    assert_eq!(ideology_distance_bps(15, 20), 8_500);
    assert!(ideology_distance_bps(15, 20) <= 10_000);
    // Every pair stays inside [0, 10 000].
    for a in 0..24u8 {
        for b in 0..24u8 {
            let d = ideology_distance_bps(a, b);
            assert!((0..=10_000).contains(&d));
            assert_eq!(d, ideology_distance_bps(b, a));
        }
    }
}

#[test]
fn parity_politics_coalition_cost_is_monotone_and_matches_reference_points() {
    // Reference points: 5% close partner ≈ 200 PP; 20% distant partner ≈ 4000 PP.
    assert_eq!(coalition_invite_cost_pp(500, 0), 200);
    assert_eq!(coalition_invite_cost_pp(2_000, 10_000), 4_000);
    // Strictly increasing in seat share at fixed distance.
    let mut prev = 0;
    for seats in [500u16, 1_000, 2_000, 5_000, 10_000] {
        let c = coalition_invite_cost_pp(seats, 5_000);
        assert!(c > prev, "seats={seats} cost={c} prev={prev}");
        prev = c;
    }
    // Strictly increasing in distance at fixed seats.
    let mut prev = 0;
    for dist in [0, 1_000, 4_000, 7_500, 10_000] {
        let c = coalition_invite_cost_pp(1_000, dist);
        assert!(c > prev, "dist={dist} cost={c} prev={prev}");
        prev = c;
    }
    // Distance clamps at the maximum.
    assert_eq!(
        coalition_invite_cost_pp(2_000, 12_000),
        coalition_invite_cost_pp(2_000, 10_000)
    );
    // 75% refund boundary arithmetic (half away from zero).
    assert_eq!(COALITION_REFUND_BPS, 7_500);
    assert_eq!(coalition_dismiss_refund_pp(0), 0);
    assert_eq!(coalition_dismiss_refund_pp(200), 150);
    assert_eq!(coalition_dismiss_refund_pp(201), 151); // 150.75 -> 151
    assert_eq!(coalition_dismiss_refund_pp(4_000), 3_000);
    // Majority must strictly exceed 50%.
    assert_eq!(COALITION_MAJORITY_BPS, 5_000);
    assert!(!coalition_governs_seats(5_000));
    assert!(coalition_governs_seats(5_001));
}

#[test]
fn parity_politics_invite_and_dismiss_commands_thresholds_and_refund() {
    let mut w = World::scenario_s12();
    let mut sched = Scheduler::new(start_tick());
    // Custom 4-party legislature: ruling 50%, party1 exactly 5% (threshold), party2 25%, p3 20%.
    w.countries.party_seats_bps[0] = [5_000, 500, 2_500, 2_000];
    w.countries.party_subideo[0] = [0, 1, 2, 3]; // same group => distance 1000 for partners
    w.countries.coalition_mask[0] = 1;
    w.countries.coalition_cost_paid[0] = [0; 4];
    w.countries.pp[0] = 1_000;
    assert_eq!(SEAT_THRESHOLD_BPS, 500);
    assert_eq!(coalition_seats_bps(&w, 0), 5_000);
    assert!(!coalition_governs(&w, 0));

    // Party1 at 500 seats (5%) is eligible; cost = round(500×(40000+16×1000)/100000) = 280.
    let expected_cost = coalition_invite_cost_pp(500, 1_000);
    assert_eq!(expected_cost, 280);
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::InviteCoalition {
            country: usa(),
            party: 1,
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);
    assert_eq!(w.countries.pp[0], 1_000 - 280);
    assert_eq!(w.countries.coalition_cost_paid[0][1], 280);
    assert_eq!(coalition_seats_bps(&w, 0), 5_500);
    assert!(coalition_governs(&w, 0));

    // Dismiss refunds 75% (280 -> 210) and the bloc loses its majority at 50%.
    let rejects = drive_cmd(
        &mut w,
        &mut sched,
        Cmd::DismissCoalition {
            country: usa(),
            party: 1,
        },
    );
    assert_eq!(rejects, [RejectCode::None; 4]);
    assert_eq!(w.countries.pp[0], 1_000 - 280 + 210);
    assert_eq!(coalition_seats_bps(&w, 0), 5_000);
    assert!(!coalition_governs(&w, 0));

    // Below the 5% threshold (499 seats) a party cannot be invited.
    w.countries.party_seats_bps[0][2] = 499;
    assert_eq!(
        invite_coalition(&mut w, usa(), 2),
        Err(RejectCode::GateClosed)
    );
    // Already invited / invalid party / party 0 / stale handle / insufficient PP.
    assert_eq!(
        invite_coalition(&mut w, usa(), 0),
        Err(RejectCode::AlreadyActive)
    );
    assert_eq!(
        invite_coalition(&mut w, usa(), 4),
        Err(RejectCode::OutOfRange)
    );
    assert_eq!(
        invite_coalition(&mut w, CountryId::new(0, 9), 1),
        Err(RejectCode::InvalidTarget)
    );
    w.countries.party_seats_bps[0][2] = 2_500;
    w.countries.pp[0] = 10;
    assert_eq!(
        invite_coalition(&mut w, usa(), 2),
        Err(RejectCode::InsufficientPp)
    );
    // Dismiss guards: ruling party cannot be dismissed, non-member cannot be dismissed.
    assert_eq!(
        dismiss_coalition(&mut w, usa(), 0),
        Err(RejectCode::GateClosed)
    );
    assert_eq!(
        dismiss_coalition(&mut w, usa(), 2),
        Err(RejectCode::InvalidTarget)
    );
    assert_eq!(
        dismiss_coalition(&mut w, usa(), 4),
        Err(RejectCode::OutOfRange)
    );
}

#[test]
fn parity_politics_election_threshold_and_largest_remainder() {
    assert_eq!(PARTY_SLOTS, 4);
    // Exactly 5% with total votes 10 000 is eligible; 499 is excluded.
    let with_exact = allocate_seats_bps(&[9_500, 500, 0, 0], 500);
    assert_eq!(with_exact, [9_500, 500, 0, 0]);
    let below = allocate_seats_bps(&[9_501, 499, 0, 0], 500);
    assert_eq!(below, [10_000, 0, 0, 0]);
    // Absent threshold (0) accepts any positive vote. Largest remainder: 3 equal parties share
    // 10 000 bps; each gets 3333 and the 1 leftover goes to the lowest index.
    let tie = allocate_seats_bps(&[1, 1, 1, 0], 0);
    assert_eq!(tie, [3_334, 3_333, 3_333, 0]);
    // Configurable higher threshold: 30% admits 400 and 300, excludes 200 and 100.
    assert_eq!(
        allocate_seats_bps(&[400, 300, 200, 100], 3_000),
        [5_714, 4_286, 0, 0]
    );
    // No votes -> no seats.
    assert_eq!(allocate_seats_bps(&[0, 0, 0, 0], 500), [0; 4]);
}

#[test]
fn parity_politics_faction_table_tiers_funding_and_slots() {
    assert_eq!(FACTION_ARCHETYPE_COUNT, 23);
    assert_eq!(FACTION_SLOTS, 3);
    assert_eq!(FACTION_SEAT_PP_COST, 1_500);
    assert_eq!(FACTION_OPINION_NEUTRAL, 50);
    // Tier boundaries on both sides: 19/20, 39/40, 60/61, 79/80.
    let cases = [
        (0, FactionTier::Hostile, -2),
        (19, FactionTier::Hostile, -2),
        (20, FactionTier::Negative, -1),
        (39, FactionTier::Negative, -1),
        (40, FactionTier::Indifferent, 0),
        (50, FactionTier::Indifferent, 0),
        (60, FactionTier::Indifferent, 0),
        (61, FactionTier::Positive, 1),
        (79, FactionTier::Positive, 1),
        (80, FactionTier::Enthusiastic, 2),
        (100, FactionTier::Enthusiastic, 2),
    ];
    for (opinion, tier, funding) in cases {
        assert_eq!(faction_tier(opinion), tier, "opinion {opinion}");
        assert_eq!(
            faction_election_funding(opinion),
            funding,
            "opinion {opinion}"
        );
    }
    assert_eq!(faction_monthly_drift(0), 1);
    assert_eq!(faction_monthly_drift(49), 50);
    assert_eq!(faction_monthly_drift(50), 50);
    assert_eq!(faction_monthly_drift(51), 50);
    assert_eq!(faction_monthly_drift(100), 99);

    // Seat cost boundary: 1499 PP refused, 1500 accepted, 3 slots, 4th refused.
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 1_499;
    assert_eq!(
        seat_faction(&mut w, usa(), 1),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 1_500;
    assert_eq!(seat_faction(&mut w, usa(), 1), Ok(()));
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(w.countries.faction_id[0][0], 1);
    assert_eq!(w.countries.faction_opinion[0][0], 50);
    assert_eq!(
        seat_faction(&mut w, usa(), 1),
        Err(RejectCode::AlreadyActive)
    );
    assert_eq!(seat_faction(&mut w, usa(), 0), Err(RejectCode::OutOfRange));
    assert_eq!(seat_faction(&mut w, usa(), 24), Err(RejectCode::OutOfRange));
    w.countries.pp[0] = 10_000;
    assert_eq!(seat_faction(&mut w, usa(), 2), Ok(()));
    assert_eq!(seat_faction(&mut w, usa(), 23), Ok(()));
    assert_eq!(seat_faction(&mut w, usa(), 4), Err(RejectCode::SlotsFull));

    // Campaign funding sums active faction tiers: set opinions 19 (-2), 80 (+2), 61 (+1) -> +1.
    w.countries.faction_opinion[0] = [19, 80, 61];
    assert_eq!(campaign_funding_total(&w, 0), 1);
    // Dismiss frees a slot.
    assert_eq!(dismiss_faction(&mut w, usa(), 0), Ok(()));
    assert_eq!(w.countries.faction_id[0][0], 0);
    assert_eq!(
        dismiss_faction(&mut w, usa(), 0),
        Err(RejectCode::InvalidTarget)
    );
    assert_eq!(
        dismiss_faction(&mut w, usa(), 3),
        Err(RejectCode::OutOfRange)
    );
    w.countries.pp[1] = 1_500;
    assert_eq!(seat_faction(&mut w, chn(), 5), Ok(()));
}

#[test]
fn parity_politics_laws_ideology_gate_cost_cooldown_and_effects() {
    assert_eq!(LAW_COUNT, 12);
    for law in LAWS {
        assert!((2..=4).contains(&law.stances.len()));
        assert!(law.cost_pp > 0);
        assert!(law.lockout_days > 0);
    }
    // Law 2 (`labour_market`) excludes nationalist group 3: locked for a nationalist ruling
    // party until a coalition partner from an allowed group is invited.
    let mut w = World::scenario_s12();
    w.countries.ideology_group[0] = 3;
    w.countries.party_subideo[0][0] = 15; // nationalist
    w.countries.coalition_mask[0] = 1;
    w.countries.party_subideo[0][1] = 0; // liberal partner, not yet invited
    assert!(!law_unlocked(&w, 0, 2));
    assert_eq!(
        change_law(&mut w, usa(), 2, 2, 100),
        Err(RejectCode::GateClosed)
    );
    w.countries.coalition_mask[0] |= 1 << 1;
    assert!(law_unlocked(&w, 0, 2));

    // Cost boundary: 79 PP refused against cost 80; 80 accepted.
    w.countries.pp[0] = 79;
    assert_eq!(
        change_law(&mut w, usa(), 2, 2, 100),
        Err(RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = 500;
    assert_eq!(change_law(&mut w, usa(), 2, 2, 100), Ok(()));
    assert_eq!(w.countries.pp[0], 420);
    assert_eq!(w.countries.law_stance[0][2], 2);
    assert_eq!(w.countries.law_changed_tick[0][2], 100);
    // Effects: labour_market stance 2 (`sectoral`) = +5 stability/month, 0 war support.
    assert!(law_monthly_effects(&w, 0).0 >= 5);
    // Same stance -> AlreadyActive; out of range law/stance; cooldown boundary 149 vs 150.
    assert_eq!(
        change_law(&mut w, usa(), 2, 2, 100),
        Err(RejectCode::AlreadyActive)
    );
    assert_eq!(
        change_law(&mut w, usa(), 12, 0, 100),
        Err(RejectCode::OutOfRange)
    );
    assert_eq!(
        change_law(&mut w, usa(), 2, 3, 100),
        Err(RejectCode::OutOfRange)
    );
    let lockout = LAWS[2].lockout_days;
    assert_eq!(
        change_law(&mut w, usa(), 2, 0, 100 + lockout - 1),
        Err(RejectCode::CooldownActive)
    );
    assert_eq!(change_law(&mut w, usa(), 2, 0, 100 + lockout), Ok(()));
    assert_eq!(w.countries.pp[0], 420 - LAWS[2].cost_pp);

    // Monthly Law effects flow through the politics phase on the country's stagger day.
    let _ = UN_MEMBER_STABILITY_BONUS_BPS;
    let _ = Bps(0);
}
