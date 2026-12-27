//! Weekly / monthly hazard from MTTH (Appendix B card 7).
//!
//! `p_fire_bps = clamp(numerator / mtth_eff_days, 0, 9_000)` where `numerator` is `70_000` for a
//! weekly slot and `300_000` for a monthly slot.
//! `mtth_eff = clamp(base × Π(factor_bps) / 10_000, min, max)`.
//! `roll = substream(seed, tick, event_id, PURP_EVENT_HAZARD).next_below(10_000); fire if roll < p`.

use dzygar_core::Bps;
use dzygar_core::rng::{PURP_EVENT_HAZARD, substream};

pub const WEEKLY_NUMERATOR: i64 = 70_000;
pub const MONTHLY_NUMERATOR: i64 = 300_000;
/// Weekly/monthly hazard never exceeds 90% in one slot.
pub const HAZARD_CAP_BPS: i32 = 9_000;

/// Which cadence slot is rolling.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HazardCadence {
    Weekly,
    Monthly,
}

impl HazardCadence {
    #[inline]
    pub const fn numerator(self) -> i64 {
        match self {
            Self::Weekly => WEEKLY_NUMERATOR,
            Self::Monthly => MONTHLY_NUMERATOR,
        }
    }
}

/// Hazard in basis points for one slot. Integer division truncates, then clamps to `0..=9_000`.
/// A zero/absent MTTH is clamped to 1 day so the capped hazard applies instead of dividing by zero.
#[inline]
pub fn hazard_bps(mtth_eff_days: u32, cadence: HazardCadence) -> Bps {
    let days = i64::from(mtth_eff_days.max(1));
    let p = (cadence.numerator() / days).clamp(0, i64::from(HAZARD_CAP_BPS));
    Bps(p as i32)
}

/// Apply one MTTH modifier factor (`10_000` = ×1, `5_000` = ×0.5, `15_000` = ×1.5) with
/// half-away-from-zero rounding, widening to i128 so large modifier chains never wrap.
#[inline]
fn apply_factor(value: u32, factor_bps: i32) -> u32 {
    let num = i128::from(value) * i128::from(factor_bps) + 5_000;
    let mag = num / 10_000;
    mag.clamp(0, i128::from(u32::MAX)) as u32
}

/// `mtth_eff = clamp(base × Π(factor_bps) / 10_000, min, max)` (factors applied in order).
pub fn effective_mtth_days(base: u32, factors_bps: &[i32], min: u32, max: u32) -> u32 {
    let mut v = base;
    for &f in factors_bps {
        v = apply_factor(v, f);
    }
    v.clamp(min, max)
}

/// Damp an authored factor toward neutral `10_000` by `damp_bps` (`10_000` = full strength).
/// `eff = 10_000 + (factor − 10_000) × damp_bps / 10_000`, rounded half away from zero.
pub fn damp_factor(factor_bps: i32, damp_bps: i32) -> i32 {
    let delta = i128::from(factor_bps - 10_000) * i128::from(damp_bps);
    let rounded = if delta >= 0 {
        (delta + 5_000) / 10_000
    } else {
        -((-delta + 5_000) / 10_000)
    };
    let eff = 10_000 + rounded;
    eff.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32
}

/// Keyed hazard roll for one event in one slot: `roll < p_bps` fires. `p <= 0` never fires.
#[inline]
pub fn roll_fires(seed: u64, tick: u64, event_id: u32, p_bps: Bps) -> bool {
    if p_bps.0 <= 0 {
        return false;
    }
    if p_bps.0 >= 10_000 {
        return true;
    }
    let mut rng = substream(seed, tick, event_id, PURP_EVENT_HAZARD);
    (rng.next_below(10_000) as i32) < p_bps.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hazard_matches_appendix_b_card_7() {
        // 70_000 / 10 = 7_000 bps; 300_000 / 10 = 30_000 -> capped at 9_000.
        assert_eq!(hazard_bps(10, HazardCadence::Weekly), Bps(7_000));
        assert_eq!(hazard_bps(10, HazardCadence::Monthly), Bps(9_000));
        assert_eq!(hazard_bps(80, HazardCadence::Weekly), Bps(875));
        assert_eq!(hazard_bps(7, HazardCadence::Weekly), Bps(9_000)); // 10_000 capped
        assert_eq!(hazard_bps(300, HazardCadence::Monthly), Bps(1_000));
        assert_eq!(hazard_bps(0, HazardCadence::Weekly), Bps(9_000)); // guard, no div-by-zero
        // Huge MTTH decays to zero without wrapping.
        assert_eq!(hazard_bps(u32::MAX, HazardCadence::Weekly), Bps(0));
    }

    #[test]
    fn effective_mtth_applies_factors_and_clamps() {
        assert_eq!(effective_mtth_days(100, &[], 10, 1_000), 100);
        assert_eq!(effective_mtth_days(100, &[5_000, 15_000], 1, 10_000), 75);
        assert_eq!(effective_mtth_days(100, &[5_000], 75, 10_000), 75); // min clamp
        assert_eq!(effective_mtth_days(100, &[30_000], 1, 250), 250); // max clamp
        // Rounding half away from zero: 9 × 1.5 = 13.5 -> 14.
        assert_eq!(effective_mtth_days(9, &[15_000], 0, u32::MAX), 14);
        // Overflow guard: absurd factor chains saturate instead of wrapping.
        assert_eq!(
            effective_mtth_days(u32::MAX, &[20_000], 0, u32::MAX),
            u32::MAX
        );
    }

    #[test]
    fn mode_damping_matches_block_21_profiles() {
        // Historical 2_500 bps, Dynamic 10_000 bps, Sandbox 5_000 bps.
        assert_eq!(damp_factor(20_000, 2_500), 12_500);
        assert_eq!(damp_factor(20_000, 10_000), 20_000);
        assert_eq!(damp_factor(20_000, 5_000), 15_000);
        assert_eq!(damp_factor(5_000, 2_500), 8_750); // negative delta rounds symmetric
        assert_eq!(damp_factor(10_000, 0), 10_000);
    }

    #[test]
    fn roll_is_keyed_and_statistically_sane() {
        assert!(!roll_fires(42, 0, 1, Bps(0)));
        assert!(roll_fires(42, 0, 1, Bps(10_000)));
        // Deterministic for identical inputs.
        assert_eq!(
            roll_fires(42, 7, 99, Bps(2_500)),
            roll_fires(42, 7, 99, Bps(2_500))
        );
        // ~25% of 20_000 draws at 2_500 bps fire, across distinct events/ticks.
        let hits = (0..20_000u32)
            .filter(|i| roll_fires(42, u64::from(*i) / 4, *i % 4, Bps(2_500)))
            .count();
        assert!((4_700..5_300).contains(&hits), "hits={hits}");
    }
}
