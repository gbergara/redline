//! Basic occupation and resistance (paper §02 "Occupation & resistance", §12 weeks 21–30).
//!
//! Per-state control (0..=10 000 bps) and resistance (0..=10 000 bps) drift on each state's
//! monthly staggered day. A front that breaks flips the defender anchor state's controller to
//! the attacker and seeds occupation control/resistance; resistance grows from claims (foreign
//! controller) damped by garrison ratio and control, while compliance/control drifts with the
//! garrison suppression threshold. Pure fixed-point formulas, locked by `OCC.*` provenance rows
//! and `tests/parity_war_supply.rs`.

use dzygar_core::mul_bps;

/// Control set on a freshly captured state (50%).
pub const OCC_INITIAL_CONTROL_BPS: i32 = 5_000;
/// Resistance set on a freshly captured state.
pub const OCC_INITIAL_RESISTANCE_BPS: i32 = 2_500;
/// Monthly resistance growth base for an occupied state (6%).
pub const OCC_RESISTANCE_GROWTH_BASE_BPS: i32 = 600;
/// Monthly resistance decay on an unoccupied/owned state.
pub const OCC_RESISTANCE_DECAY_BPS: i32 = 500;
/// Monthly control gain when the garrison meets the suppression threshold.
pub const OCC_CONTROL_GAIN_BPS: i32 = 300;
/// Monthly control loss when the garrison is below the suppression threshold.
pub const OCC_CONTROL_LOSS_BPS: i32 = 200;
/// Garrison share needed to suppress resistance and grow control (30%).
pub const OCC_GARRISON_SUPPRESS_THRESHOLD_BPS: i32 = 3_000;
/// Default garrison share seeded on generated states (20%).
pub const OCC_DEFAULT_GARRISON_BPS: i32 = 2_000;

/// OCC.CONTROL_DRIFT — monthly control delta (bps) for one state.
pub fn control_drift_bps(occupied: bool, garrison_bps: i32) -> i32 {
    if !occupied {
        return OCC_CONTROL_GAIN_BPS;
    }
    if garrison_bps.clamp(0, 10_000) >= OCC_GARRISON_SUPPRESS_THRESHOLD_BPS {
        OCC_CONTROL_GAIN_BPS
    } else {
        -OCC_CONTROL_LOSS_BPS
    }
}

/// OCC.RESISTANCE_DRIFT — monthly resistance delta (bps) for one state:
///
/// `occupied ? base × (1 − garrison) × (1 − control) : −decay`
pub fn resistance_drift_bps(occupied: bool, control_bps: i32, garrison_bps: i32) -> i32 {
    if !occupied {
        return -OCC_RESISTANCE_DECAY_BPS;
    }
    let control = control_bps.clamp(0, 10_000);
    let garrison = garrison_bps.clamp(0, 10_000);
    let base = mul_bps(
        i64::from(OCC_RESISTANCE_GROWTH_BASE_BPS),
        dzygar_core::Bps(10_000 - garrison),
    );
    mul_bps(base, dzygar_core::Bps(10_000 - control)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupation_drift_bounds() {
        assert_eq!(control_drift_bps(false, 0), 300);
        assert_eq!(control_drift_bps(true, 3_000), 300);
        assert_eq!(control_drift_bps(true, 2_999), -200);
        assert_eq!(resistance_drift_bps(false, 5_000, 0), -500);
        assert_eq!(resistance_drift_bps(true, 5_000, 2_000), 240);
        assert_eq!(resistance_drift_bps(true, 10_000, 0), 0);
    }
}
