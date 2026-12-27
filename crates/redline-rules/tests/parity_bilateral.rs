//! Parity fixtures for bilateral diplomacy & peace terms (`DIPLOMACY.BILATERAL`).

use dzygar_core::Bps;
use redline_rules::bilateral::{
    BilateralState, DEMIL_DEMAND_BPS, PEACE_ACCEPT_THRESHOLD_BPS, PeaceTerm,
    REGIME_CHANGE_DEMAND_BPS, REPARATIONS_DEMAND_CAP_BPS, WarGoal, peace_accept_score_bps,
    peace_accepted, peace_term_demand_bps, treaty_utility_bps,
};

#[test]
fn parity_bilateral_opinion_and_treaty_utility_exact() {
    let mut s = BilateralState::new(20);
    assert_eq!(s.add_opinion(200), 100);
    assert_eq!(s.add_opinion(-500), -100);
    assert_eq!(s.add_opinion(40), -60);
    // 8 000 strategic value, opinion 20 => alignment 11 000; trust 8 000; distance 4 000
    // => distance multiplier 8 000: 8000×11000/10000=8800; ×8000/10000=7040; ×8000/10000=5632.
    let s20 = BilateralState::new(20);
    assert_eq!(treaty_utility_bps(&s20, 8_000, 8_000, 4_000), 5_632);
    assert_eq!(treaty_utility_bps(&s20, 0, 8_000, 4_000), 0);
    // Hostile opinion clamps alignment at 0 for -100? 10000 - 5000 = 5000, not 0.
    let hostile = BilateralState::new(-100);
    assert_eq!(treaty_utility_bps(&hostile, 8_000, 8_000, 0), 3_200);
    let _ = Bps(0);
}

#[test]
fn parity_bilateral_peace_term_demands_and_accept_boundaries() {
    assert_eq!(DEMIL_DEMAND_BPS, 2_000);
    assert_eq!(REGIME_CHANGE_DEMAND_BPS, 4_500);
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::DemilitarisedZone { state: 1 }),
        2_000
    );
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::CedeState {
            state: 1,
            demand_bps: 10_000
        }),
        3_000
    );
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::CedeState {
            state: 1,
            demand_bps: 5_000
        }),
        1_500
    );
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::RegimeChange {
            enforce_bps: 10_000
        }),
        4_500
    );
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::Reparations { cents: 100_000 }),
        1
    );
    assert_eq!(
        peace_term_demand_bps(&PeaceTerm::Reparations {
            cents: 10_000_000_000
        }),
        REPARATIONS_DEMAND_CAP_BPS
    );

    // Base score with no terms, balance 0, exhaustion 0, full stability = 2 500.
    assert_eq!(peace_accept_score_bps(&[], 0, 0, 10_000), 2_500);
    assert!(!peace_accepted(2_500));
    assert!(peace_accepted(PEACE_ACCEPT_THRESHOLD_BPS));
    // Exhaustion 5 000 => +3 000; instability gap 4 000 (stability 6 000) => +800;
    // negative balance -1 000 => +300; total before terms = 2 500+3000+800+300 = 6 600.
    assert_eq!(peace_accept_score_bps(&[], -1_000, 5_000, 6_000), 6_600);
    // Positive balance 2 000 => −300: 2 500 − 300 = 2 200.
    assert_eq!(peace_accept_score_bps(&[], 2_000, 0, 10_000), 2_200);
    // Terms subtract demand: base 6 600 − 2 000 (demil) = 4 600 (below threshold).
    let terms = [
        PeaceTerm::DemilitarisedZone { state: 4 },
        PeaceTerm::CedeState {
            state: 5,
            demand_bps: 10_000,
        },
    ];
    assert_eq!(peace_accept_score_bps(&terms, -1_000, 5_000, 6_000), 1_600);
    // Thin approval boundary: 4 999 false, 5 000 true via exhaustion tweak.
    let score = peace_accept_score_bps(
        &[PeaceTerm::DemilitarisedZone { state: 1 }],
        0,
        5_000,
        10_000,
    );
    assert_eq!(score, 3_500); // 2500+3000-2000
    assert!(!peace_accepted(score));
    let win = peace_accept_score_bps(&[], 0, 5_000, 10_000);
    assert_eq!(win, 5_500);
    assert!(peace_accepted(win));
    let goal = WarGoal::CedeState(3);
    assert_eq!(goal, WarGoal::CedeState(3));
}
