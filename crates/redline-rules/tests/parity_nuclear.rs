//! Parity fixtures for air/naval mission budgets and the nuclear deterrence score
//! (provenance rows `AIRNAV.*`, `NUC.*`).

use dzygar_core::Bps;
use redline_rules::airnav::{
    AIR_ATTRITION_RATE_BPS, AIR_MISSION_CLOSE_SUPPORT, AIR_MISSION_COUNT, AIR_MISSION_INTERDICTION,
    AIR_MISSION_RECON, AIR_MISSION_STRATEGIC_STRIKE, AIR_MISSION_SUPREMACY, MISSION_BUDGET_MAX_BPS,
    NAVAL_ATTRITION_RATE_BPS, NAVAL_MISSION_CONVOY_RAID, NAVAL_MISSION_COUNT, NAVAL_MISSION_ESCORT,
    NAVAL_MISSION_MINE_LAY, NAVAL_MISSION_PATROL, NAVAL_MISSION_STRIKE, TheatreMissionPool,
    air_attrition_loss_bps, allocate_budget, attrition_loss_bps, mission_effect_bps,
    naval_attrition_loss_bps,
};
use redline_rules::nuclear::{
    NUC_FRACTION_MAX_BPS, NUC_SURVIVABLE_CAP_WARHEADS, deterrence_score, survivable_warheads,
};

#[test]
fn parity_airnav_constants_and_mission_vocabulary() {
    assert_eq!(AIR_MISSION_COUNT, 5);
    assert_eq!(NAVAL_MISSION_COUNT, 5);
    assert_eq!(
        [
            AIR_MISSION_SUPREMACY,
            AIR_MISSION_INTERDICTION,
            AIR_MISSION_CLOSE_SUPPORT,
            AIR_MISSION_STRATEGIC_STRIKE,
            AIR_MISSION_RECON,
        ],
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        [
            NAVAL_MISSION_PATROL,
            NAVAL_MISSION_STRIKE,
            NAVAL_MISSION_CONVOY_RAID,
            NAVAL_MISSION_ESCORT,
            NAVAL_MISSION_MINE_LAY,
        ],
        [0, 1, 2, 3, 4]
    );
    assert_eq!(MISSION_BUDGET_MAX_BPS, 10_000);
    assert_eq!(AIR_ATTRITION_RATE_BPS, 400);
    assert_eq!(NAVAL_ATTRITION_RATE_BPS, 600);
    let pool = TheatreMissionPool::new(8_000, 6_000);
    assert_eq!(pool.air_bps, 8_000);
    assert_eq!(pool.naval_bps, 6_000);
}

#[test]
fn parity_airnav_allocation_exact_integers_and_clamps() {
    // Air weights: supremacy 4000, interdiction 2500, close support 2000, strike 1000, recon 500.
    let weights = [4_000, 2_500, 2_000, 1_000, 500];
    let alloc = allocate_budget(9_000, &weights);
    // total weight 10000: 3600, 2250, 1800, 900, 450 (sums to 9000 exactly).
    assert_eq!(alloc, [3_600, 2_250, 1_800, 900, 450]);

    // Remainder goes one bps at a time in fixed mission order among positive weights.
    let rem = allocate_budget(10, &[1, 1, 1, 0, 0]);
    // floor = 3 each? 10*1/3=3, sum 9, remainder 1 → mission 0 gets +1.
    assert_eq!(rem, [4, 3, 3, 0, 0]);
    let rem2 = allocate_budget(11, &[1, 1, 1, 0, 0]);
    assert_eq!(rem2, [4, 4, 3, 0, 0]);

    // Clamp: negative pool → zeros; pool above max clamps to 10 000; zero weights → zeros.
    assert_eq!(allocate_budget(-1, &weights), [0; 5]);
    assert_eq!(
        allocate_budget(99_999, &[10_000, 0, 0, 0, 0]),
        [10_000, 0, 0, 0, 0]
    );
    assert_eq!(allocate_budget(10_000, &[0; 5]), [0; 5]);
    // Negative weights count as zero.
    assert_eq!(
        allocate_budget(1_000, &[-5_000, 1_000, 0, 0, 0]),
        [0, 1_000, 0, 0, 0]
    );

    // Navel pool 6000 split equally three ways: 2000 each.
    let naval = allocate_budget(6_000, &[1, 1, 1, 0, 0]);
    assert_eq!(naval, [2_000, 2_000, 2_000, 0, 0]);
}

#[test]
fn parity_airnav_attrition_and_effect_exact_integers() {
    // Exposed = assigned × enemy_counter; loss = exposed × rate.
    // 5000 × 4000 bps = 2000; air 4% = 80 bps, naval 6% = 120 bps.
    assert_eq!(air_attrition_loss_bps(5_000, 4_000), Bps(80));
    assert_eq!(naval_attrition_loss_bps(5_000, 4_000), Bps(120));
    assert_eq!(attrition_loss_bps(5_000, 4_000, 400), Bps(80));
    // Zero enemy counter-pressure or zero assignment → no losses.
    assert_eq!(air_attrition_loss_bps(5_000, 0), Bps(0));
    assert_eq!(air_attrition_loss_bps(0, 10_000), Bps(0));
    // Clamping both sides.
    assert_eq!(air_attrition_loss_bps(-100, 99_999), Bps(0));
    assert_eq!(air_attrition_loss_bps(99_999, 10_000), Bps(400));
    // Mission effect: 5000 assigned under 4000 enemy pressure → 0.5 × 0.6 = 3000.
    assert_eq!(mission_effect_bps(5_000, 4_000), Bps(3_000));
    assert_eq!(mission_effect_bps(5_000, 10_000), Bps(0));
    assert_eq!(mission_effect_bps(5_000, -10), Bps(5_000));
}

#[test]
fn parity_nuclear_deterrence_survivor_cap_and_zero() {
    assert_eq!(NUC_SURVIVABLE_CAP_WARHEADS, 500);
    assert_eq!(NUC_FRACTION_MAX_BPS, 10_000);

    // Zero warheads / zero fraction / negative fraction all yield zero.
    assert_eq!(deterrence_score(0, Bps(10_000)), 0);
    assert_eq!(deterrence_score(1_000, Bps(0)), 0);
    assert_eq!(deterrence_score(1_000, Bps(-5_000)), 0);
    assert_eq!(survivable_warheads(0, Bps(0)), 0);

    // Exact product: 100 warheads × 50% survivable = 50; 300 × 25% = 75.
    assert_eq!(deterrence_score(100, Bps(5_000)), 50);
    assert_eq!(deterrence_score(300, Bps(2_500)), 75);
    // Rounding boundary: 3 × 1667 bps = 0.5001 → 1 (half away from zero).
    assert_eq!(deterrence_score(3, Bps(1_667)), 1);

    // Survivor cap: exactly at cap vs above, and product crossing the cap.
    assert_eq!(deterrence_score(500, Bps(10_000)), 500);
    assert_eq!(deterrence_score(501, Bps(10_000)), 500);
    assert_eq!(deterrence_score(600, Bps(5_000)), 300); // 300 < cap
    assert_eq!(deterrence_score(1_000, Bps(5_000)), 500); // raw 500 at cap
    assert_eq!(deterrence_score(2_000, Bps(5_000)), 500); // raw 1000 capped
    assert_eq!(deterrence_score(100_000, Bps(10_000)), 500);
    // Fraction above 100% clamps to 100%.
    assert_eq!(deterrence_score(600, Bps(20_000)), 500);
    assert_eq!(deterrence_score(400, Bps(20_000)), 400);
}
