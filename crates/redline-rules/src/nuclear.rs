//! Nuclear deterrence score (paper §02 "Missiles, drones & nuclear deterrence", §12).
//!
//! `deterrence = min(warheads × survivable second-strike fraction, survivor cap)`.
//! No tactical-nuke micro; the score is an integer warhead count that suppresses escalation.
//! Constants are provenance rows `NUC.*`, locked by `tests/parity_nuclear.rs`.

use dzygar_core::{Bps, mul_bps};

/// Cap on scored survivable second-strike warheads (beyond this, extra warheads add no score).
pub const NUC_SURVIVABLE_CAP_WARHEADS: u32 = 500;
/// Maximum survivable fraction (100%).
pub const NUC_FRACTION_MAX_BPS: i32 = 10_000;
/// Safety clamp on raw input warhead counts before fixed-point widening.
pub const NUC_INPUT_WARHEAD_CAP: u32 = 1_000_000;

/// NUC.DETERRENCE — survivable second-strike warheads after a first strike.
///
/// Zero warheads or a zero/clamped-negative fraction yields zero; the product is capped at
/// `NUC_SURVIVABLE_CAP_WARHEADS`.
pub fn survivable_warheads(warheads: u32, survivable_fraction_bps: Bps) -> u32 {
    let fraction = survivable_fraction_bps.0.clamp(0, NUC_FRACTION_MAX_BPS);
    let warheads = warheads.min(NUC_INPUT_WARHEAD_CAP);
    if warheads == 0 || fraction == 0 {
        return 0;
    }
    let raw = mul_bps(i64::from(warheads), Bps(fraction));
    raw.clamp(0, i64::from(NUC_SURVIVABLE_CAP_WARHEADS)) as u32
}

/// NUC.DETERRENCE — deterrence score = warheads × survivable second-strike fraction, capped.
#[inline]
pub fn deterrence_score(warheads: u32, survivable_fraction_bps: Bps) -> u32 {
    survivable_warheads(warheads, survivable_fraction_bps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterrence_boundaries() {
        assert_eq!(deterrence_score(0, Bps(10_000)), 0);
        assert_eq!(deterrence_score(500, Bps(0)), 0);
        assert_eq!(deterrence_score(500, Bps(-1)), 0);
        assert_eq!(deterrence_score(100, Bps(5_000)), 50);
        assert_eq!(deterrence_score(600, Bps(10_000)), 500);
        assert_eq!(deterrence_score(2_000, Bps(5_000)), 500);
    }
}
