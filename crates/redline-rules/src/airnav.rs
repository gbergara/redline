//! Theatre air and naval mission budgets (paper §02 "Air war" / "Naval war", §12 weeks 21–30).
//!
//! Mission pools are per-country bps budgets (air and naval); allocation is a deterministic
//! integer proportional split with remainder assigned in fixed mission order, and attrition is
//! a fixed-point product of assigned effort, enemy counter-pressure and the service attrition
//! rate. Constants are provenance rows `AIRNAV.*`, locked by `tests/parity_nuclear.rs`.

use dzygar_core::{Bps, mul_bps};

/// Five theatre air missions: supremacy, interdiction, close support, strategic strike, recon.
pub const AIR_MISSION_COUNT: usize = 5;
pub const AIR_MISSION_SUPREMACY: u8 = 0;
pub const AIR_MISSION_INTERDICTION: u8 = 1;
pub const AIR_MISSION_CLOSE_SUPPORT: u8 = 2;
pub const AIR_MISSION_STRATEGIC_STRIKE: u8 = 3;
pub const AIR_MISSION_RECON: u8 = 4;

/// Five naval missions: patrol, strike, convoy raid, escort, mine-lay.
pub const NAVAL_MISSION_COUNT: usize = 5;
pub const NAVAL_MISSION_PATROL: u8 = 0;
pub const NAVAL_MISSION_STRIKE: u8 = 1;
pub const NAVAL_MISSION_CONVOY_RAID: u8 = 2;
pub const NAVAL_MISSION_ESCORT: u8 = 3;
pub const NAVAL_MISSION_MINE_LAY: u8 = 4;

/// Maximum theatre mission pool per service (100%).
pub const MISSION_BUDGET_MAX_BPS: i32 = 10_000;
/// Per-day air attrition rate applied to exposed sorties (4%).
pub const AIR_ATTRITION_RATE_BPS: i32 = 400;
/// Per-day naval attrition rate applied to exposed sorties (6%).
pub const NAVAL_ATTRITION_RATE_BPS: i32 = 600;

/// Per-country theatre mission pools (air + naval) in bps of full theatre capacity.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TheatreMissionPool {
    pub air_bps: i32,
    pub naval_bps: i32,
}

impl TheatreMissionPool {
    pub const fn new(air_bps: i32, naval_bps: i32) -> Self {
        Self { air_bps, naval_bps }
    }
}

/// AIRNAV.ALLOC — split one mission pool across `N` missions in fixed order.
///
/// `alloc_i = floor(pool × weight_i / Σ weights)` with the integer remainder assigned one bps at
/// a time to positive-weight missions in ascending mission order. Pool and weights are clamped
/// to `0..=10 000`; a zero pool or zero total weight yields all zeros.
pub fn allocate_budget<const N: usize>(pool_bps: i32, weights: &[i32; N]) -> [i32; N] {
    let pool = pool_bps.clamp(0, MISSION_BUDGET_MAX_BPS) as i64;
    let mut w = vec![0i64; N];
    let mut total: i64 = 0;
    for i in 0..N {
        w[i] = i64::from(weights[i].clamp(0, MISSION_BUDGET_MAX_BPS));
        total += w[i];
    }
    let mut out = [0i32; N];
    if pool == 0 || total == 0 {
        return out;
    }
    let mut assigned: i64 = 0;
    for i in 0..N {
        let share = (pool * w[i]) / total;
        out[i] = share as i32;
        assigned += share;
    }
    let mut remainder = pool - assigned;
    while remainder > 0 {
        let mut progressed = false;
        for i in 0..N {
            if remainder > 0 && w[i] > 0 {
                out[i] += 1;
                remainder -= 1;
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out
}

/// AIRNAV.EFFECT — mission effect bps after enemy counter-pressure (0 = full contest).
#[inline]
pub fn mission_effect_bps(assigned_bps: i32, enemy_pressure_bps: i32) -> Bps {
    let assigned = assigned_bps.clamp(0, MISSION_BUDGET_MAX_BPS);
    let enemy = enemy_pressure_bps.clamp(0, MISSION_BUDGET_MAX_BPS);
    Bps(mul_bps(i64::from(assigned), Bps(MISSION_BUDGET_MAX_BPS - enemy)) as i32)
}

/// AIRNAV.ATTRITION — exposed fraction × service attrition rate (bps of pool lost per day).
pub fn attrition_loss_bps(assigned_bps: i32, enemy_counter_bps: i32, rate_bps: i32) -> Bps {
    let assigned = i64::from(assigned_bps.clamp(0, MISSION_BUDGET_MAX_BPS));
    let counter = Bps(enemy_counter_bps.clamp(0, MISSION_BUDGET_MAX_BPS));
    let exposed = mul_bps(assigned, counter);
    let rate = Bps(rate_bps.clamp(0, MISSION_BUDGET_MAX_BPS));
    Bps(mul_bps(exposed, rate) as i32)
}

/// AIRNAV.POOL — rank bonus to theatre pools (superpower..non-power).
pub const AIRNAV_RANK_BONUS_BPS: [i32; 5] = [2_000, 1_600, 1_200, 800, 400];
/// AIRNAV.POOL — base air theatre pool before rank/support/ stability terms.
pub const AIR_POOL_BASE_BPS: i32 = 2_000;
/// AIRNAV.POOL — base naval theatre pool before rank/stability terms.
pub const NAVAL_POOL_BASE_BPS: i32 = 1_500;

/// AIRNAV.POOL — air theatre pool update from country state:
/// `clamp(2000 + rank_bonus + 25% war_support + 10% stability, 0, 10 000)`.
pub fn theatre_air_pool_bps(war_support_bps: i32, stability_bps: i32, power_rank: u8) -> Bps {
    let rank_bonus = AIRNAV_RANK_BONUS_BPS[(power_rank as usize).min(4)];
    let support = mul_bps(
        i64::from(war_support_bps.clamp(0, MISSION_BUDGET_MAX_BPS)),
        Bps(2_500),
    );
    let stability = mul_bps(
        i64::from(stability_bps.clamp(0, MISSION_BUDGET_MAX_BPS)),
        Bps(1_000),
    );
    Bps(
        (i64::from(AIR_POOL_BASE_BPS) + i64::from(rank_bonus) + support + stability)
            .clamp(0, i64::from(MISSION_BUDGET_MAX_BPS)) as i32,
    )
}

/// AIRNAV.POOL — naval theatre pool update from country state:
/// `clamp(1500 + rank_bonus + 20% stability, 0, 10 000)`.
pub fn theatre_naval_pool_bps(stability_bps: i32, power_rank: u8) -> Bps {
    let rank_bonus = AIRNAV_RANK_BONUS_BPS[(power_rank as usize).min(4)];
    let stability = mul_bps(
        i64::from(stability_bps.clamp(0, MISSION_BUDGET_MAX_BPS)),
        Bps(2_000),
    );
    Bps(
        (i64::from(NAVAL_POOL_BASE_BPS) + i64::from(rank_bonus) + stability)
            .clamp(0, i64::from(MISSION_BUDGET_MAX_BPS)) as i32,
    )
}

/// AIRNAV.AIR_ATTRITION — air mission losses at the authored 4% rate.
#[inline]
pub fn air_attrition_loss_bps(assigned_bps: i32, enemy_air_supremacy_bps: i32) -> Bps {
    attrition_loss_bps(
        assigned_bps,
        enemy_air_supremacy_bps,
        AIR_ATTRITION_RATE_BPS,
    )
}

/// AIRNAV.NAVAL_ATTRITION — naval mission losses at the authored 6% rate.
#[inline]
pub fn naval_attrition_loss_bps(assigned_bps: i32, enemy_patrol_pressure_bps: i32) -> Bps {
    attrition_loss_bps(
        assigned_bps,
        enemy_patrol_pressure_bps,
        NAVAL_ATTRITION_RATE_BPS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_is_proportional_and_clamps() {
        let weights = [5_000, 3_000, 1_000, 500, 500];
        let alloc = allocate_budget(10_000, &weights);
        assert_eq!(alloc, [5_000, 3_000, 1_000, 500, 500]);
        // Remainder: 1 split among 2 equal weights, fixed order gives first +1.
        let rem = allocate_budget(1, &[5_000, 5_000, 0, 0, 0]);
        assert_eq!(rem, [1, 0, 0, 0, 0]);
        assert_eq!(allocate_budget(-5, &weights), [0; 5]);
        assert_eq!(allocate_budget(10_000, &[0; 5]), [0; 5]);
    }

    #[test]
    fn theatre_pools_are_bounded_and_rank_scaled() {
        // Superpower stability 6500, war support 5500: 2000 + 2000 + 1375 + 650 = 6025.
        assert_eq!(theatre_air_pool_bps(5_500, 6_500, 0), Bps(6_025));
        // Non-power stability 3000: 1500 + 400 + 600 = 2500.
        assert_eq!(theatre_naval_pool_bps(3_000, 4), Bps(2_500));
        assert!(theatre_air_pool_bps(10_000, 10_000, 0).0 <= MISSION_BUDGET_MAX_BPS);
        assert!(theatre_naval_pool_bps(0, 9).0 >= 0);
    }

    #[test]
    fn attrition_fixture() {
        assert_eq!(air_attrition_loss_bps(5_000, 4_000), Bps(80));
        assert_eq!(naval_attrition_loss_bps(5_000, 4_000), Bps(120));
        assert_eq!(mission_effect_bps(5_000, 4_000), Bps(3_000));
    }
}
