//! The entire campaign-mode selector (paper §07, block 21): one engine, one `ModeProfile`.
//!
//! Historical, Dynamic and Sandbox differ only in these numbers — never in a code path.

/// How the effective MTTH curve bends around the historical anchor / over time.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HazardCurve {
    /// Historical mode: logistic hazard around the authored anchor.
    Logistic { steepness_bps: i32 },
    /// Dynamic mode: geometric hazard from the compiled MTTH.
    Geometric,
    /// Sandbox mode: flat hazard with a wider window.
    Flat,
}

/// How strictly predicate gates are enforced.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GateTier {
    Strict,
    Standard,
    Relaxed,
}

/// Complete mode definition. `10_000` bps = 100%.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ModeProfile {
    /// Extra window on each side, in bps of the authored span.
    pub window_pad_bps: i32,
    pub hazard_curve: HazardCurve,
    /// `10_000` = authored MTTH modifiers at full strength.
    pub factor_damp_bps: i32,
    pub gate_tier: GateTier,
    /// Weight on alt-history branches.
    pub alt_weight_bps: i32,
    /// AI multiplier on historical-tagged programs/choices.
    pub hist_prior_bps: i32,
    /// Generic template shocks injected per decade.
    pub injector_per_decade: u8,
}

impl ModeProfile {
    pub const fn historical() -> Self {
        Self {
            window_pad_bps: 0,
            hazard_curve: HazardCurve::Logistic {
                steepness_bps: 9_000,
            },
            factor_damp_bps: 2_500,
            gate_tier: GateTier::Strict,
            alt_weight_bps: 3_000,
            hist_prior_bps: 18_000,
            injector_per_decade: 0,
        }
    }

    pub const fn dynamic() -> Self {
        Self {
            window_pad_bps: 5_000,
            hazard_curve: HazardCurve::Geometric,
            factor_damp_bps: 10_000,
            gate_tier: GateTier::Standard,
            alt_weight_bps: 10_000,
            hist_prior_bps: 12_000,
            injector_per_decade: 1,
        }
    }

    pub const fn sandbox() -> Self {
        Self {
            window_pad_bps: 30_000,
            hazard_curve: HazardCurve::Flat,
            factor_damp_bps: 5_000,
            gate_tier: GateTier::Relaxed,
            alt_weight_bps: 20_000,
            hist_prior_bps: 10_000,
            injector_per_decade: 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_modes_differ_in_every_dimension_that_matters() {
        let h = ModeProfile::historical();
        let d = ModeProfile::dynamic();
        let s = ModeProfile::sandbox();
        assert_ne!(h, d);
        assert_ne!(d, s);
        // Windows widen Historical < Dynamic < Sandbox.
        assert!(h.window_pad_bps < d.window_pad_bps);
        assert!(d.window_pad_bps < s.window_pad_bps);
        // Gates relax Historical (Strict) → Dynamic (Standard) → Sandbox (Relaxed).
        assert!(h.gate_tier < d.gate_tier);
        assert!(d.gate_tier < s.gate_tier);
        // Template shocks only outside Historical.
        assert_eq!(h.injector_per_decade, 0);
        assert_eq!(d.injector_per_decade, 1);
        assert_eq!(s.injector_per_decade, 4);
        assert!(matches!(
            h.hazard_curve,
            HazardCurve::Logistic {
                steepness_bps: 9_000
            }
        ));
        assert!(matches!(d.hazard_curve, HazardCurve::Geometric));
        assert!(matches!(s.hazard_curve, HazardCurve::Flat));
    }
}
