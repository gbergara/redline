//! Дзиґар AI toolkit — game-agnostic, integer-only scoring helpers (paper §06).
//!
//! The shared utility scorer is the integer dot product of basis-point weights and 0..=10_000
//! features:
//!
//! `U(a) = clamp( Σ w_i·c_i(x) · gate(a,x) · (10_000 − inertia(a)) / 10^12 , 0, 10_000 )`
//!
//! Every input is a fixed-point value; no float every enters a decision.
#![forbid(unsafe_code)]

pub mod goap;

use dzygar_core::Bps;

/// Dense feature ceiling: every feature and weight is clamped to `0..=10_000` bps.
const FEATURE_MAX: i64 = 10_000;

/// Identifier for one candidate action inside a [`UtilityTable`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct ActionId(pub u16);

/// Per-action gate vector (one bps gate per feature, 0 = blocked, 10_000 = open) and inertia
/// (0 = eager, 10_000 = frozen).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionRow {
    pub gates: Vec<Bps>,
    pub inertia: Bps,
}

/// Weights per feature plus one row per action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UtilityTable {
    pub weights: Vec<Bps>,
    pub actions: Vec<ActionRow>,
}

impl UtilityTable {
    /// Empty table; push weights and action rows in a fixed, deterministic order.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_weight(&mut self, weight: Bps) {
        self.weights.push(weight);
    }

    /// Add an action; gates shorter than `weights` are treated as open (10_000) beyond their
    /// length, so a caller can gate only the features it cares about.
    pub fn push_action(&mut self, gates: &[Bps], inertia: Bps) -> ActionId {
        let id = ActionId(self.actions.len() as u16);
        self.actions.push(ActionRow {
            gates: gates.to_vec(),
            inertia,
        });
        id
    }

    #[inline]
    pub fn action(&self, id: ActionId) -> Option<&ActionRow> {
        self.actions.get(id.0 as usize)
    }
}

/// Score one weight vector against features with a global gate and inertia (bps, 0..=10_000).
///
/// This is the same integer formula as [`score`], exposed so game modules can score candidate
/// orders with action-specific weight vectors (each still a fixed-point dot product).
pub fn score_weighted(weights: &[Bps], features: &[i32], gate: Bps, inertia: Bps) -> Bps {
    let n = weights.len().min(features.len());
    let mut dot: i128 = 0;
    for i in 0..n {
        let w = i64::from(weights[i].0).clamp(0, FEATURE_MAX);
        let c = i64::from(features[i]).clamp(0, FEATURE_MAX);
        dot += i128::from(w) * i128::from(c);
    }
    let gate = i64::from(gate.0).clamp(0, FEATURE_MAX);
    let inertia = i64::from(inertia.0).clamp(0, FEATURE_MAX);
    let k = gate * (FEATURE_MAX - inertia);
    // dot ≤ n × 10^8; k ≤ 10^8; product fits comfortably in i128 for any sane feature count.
    let denom: i128 = 1_000_000_000_000;
    let raw = (dot * i128::from(k) + denom / 2) / denom;
    let clamped = raw.clamp(0, FEATURE_MAX as i128);
    Bps(clamped as i32)
}

/// Score one action: integer dot product, gate, inertia decay, divide by 10^12, clamp 0..=10_000.
///
/// Features are clamped to `0..=10_000` and weights are clamped to `0..=10_000` (a negative
/// weight counts as 0). Missing action rows or mismatched vector lengths score 0.
pub fn score(util: &UtilityTable, features: &[i32], action: ActionId) -> Bps {
    let Some(row) = util.action(action) else {
        return Bps(0);
    };
    let n = util.weights.len().min(features.len());
    let gate = row.gates.iter().take(n).fold(FEATURE_MAX, |acc, g| {
        acc.min(i64::from(g.0).clamp(0, FEATURE_MAX))
    });
    score_weighted(
        &util.weights[..n],
        &features[..n],
        Bps(gate as i32),
        row.inertia,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> (UtilityTable, ActionId) {
        let mut t = UtilityTable::new();
        t.push_weight(Bps(10_000));
        let a = t.push_action(&[Bps(10_000)], Bps(0));
        (t, a)
    }

    #[test]
    fn full_weights_features_and_gate_hit_the_ceiling() {
        let (t, a) = table();
        assert_eq!(score(&t, &[10_000], a), Bps(10_000));
        // Two maxed features would be 20_000 before clamping.
        let mut t2 = UtilityTable::new();
        t2.push_weight(Bps(10_000));
        t2.push_weight(Bps(10_000));
        let a2 = t2.push_action(&[Bps(10_000), Bps(10_000)], Bps(0));
        assert_eq!(score(&t2, &[10_000, 10_000], a2), Bps(10_000));
    }

    #[test]
    fn gate_inertia_and_zero_terms_behave_multiplicatively() {
        let (mut t, _) = table();
        let half_gate = t.push_action(&[Bps(5_000)], Bps(0));
        assert_eq!(score(&t, &[10_000], half_gate), Bps(5_000));
        let half_inertia = t.push_action(&[Bps(10_000)], Bps(5_000));
        assert_eq!(score(&t, &[10_000], half_inertia), Bps(5_000));
        let mixed = t.push_action(&[Bps(5_000)], Bps(5_000));
        assert_eq!(score(&t, &[10_000], mixed), Bps(2_500));
        let blocked = t.push_action(&[Bps(0)], Bps(0));
        assert_eq!(score(&t, &[10_000], blocked), Bps(0));
        let frozen = t.push_action(&[Bps(10_000)], Bps(10_000));
        assert_eq!(score(&t, &[10_000], frozen), Bps(0));
    }

    #[test]
    fn linear_in_features_and_weights_and_clamped_inputs() {
        let mut t = UtilityTable::new();
        t.push_weight(Bps(5_000));
        let a = t.push_action(&[Bps(10_000)], Bps(0));
        assert_eq!(score(&t, &[4_000], a), Bps(2_000)); // 0.5 * 0.4 = 0.2
        assert_eq!(score(&t, &[-500], a), Bps(0)); // negative feature clamps to 0
        assert_eq!(score(&t, &[99_999], a), Bps(5_000)); // feature clamps to 10_000

        let mut neg = UtilityTable::new();
        neg.push_weight(Bps(-5_000)); // negative weight counts as 0
        let na = neg.push_action(&[Bps(10_000)], Bps(0));
        assert_eq!(score(&neg, &[10_000], na), Bps(0));

        // Missing action and shorter feature slice behave safely.
        assert_eq!(score(&t, &[4_000], ActionId(9)), Bps(0));
        assert_eq!(score(&t, &[], a), Bps(0));
    }

    #[test]
    fn gates_beyond_given_length_default_open() {
        let mut t = UtilityTable::new();
        t.push_weight(Bps(10_000));
        t.push_weight(Bps(10_000));
        let a = t.push_action(&[Bps(5_000)], Bps(0)); // second feature ungated
        assert_eq!(score(&t, &[10_000, 10_000], a), Bps(10_000));
        assert_eq!(score(&t, &[10_000, 0], a), Bps(5_000));
    }
}
