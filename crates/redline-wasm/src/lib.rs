//! Thin wasm-pack crate: instantiates Redline's RuleSet for the browser worker.
//!
//! Phase 0 exposes the replay smoke: the same `replay_hash` the native bench calls, compiled to
//! wasm32. The full revision-fenced `SoloSession` bridge lands with `dzygar-bridge` / `redline-wasm`
//! wiring in Phase 0 Week 2.
#![forbid(unsafe_code)]

use wasm_bindgen::prelude::*;

/// Canonical replay hash of the S-rung synthetic world after `years` years at `seed`.
/// Must equal `dzygar-bench replay --rung S --seed <seed> --years <years>`.
#[wasm_bindgen]
pub fn replay_hash(seed: u64, years: u32) -> String {
    let ticks = years.saturating_mul(365);
    let hash = redline_rules::replay_hash(redline_rules::Rung::S, seed, 0, ticks);
    redline_rules::hash_hex(&hash)
}

/// Canonical replay hash for an explicit start tick and tick count (used by determinism tests).
#[wasm_bindgen]
pub fn replay_hash_ticks(seed: u64, start_tick: u64, ticks: u32) -> String {
    let hash = redline_rules::replay_hash(redline_rules::Rung::S, seed, start_tick, ticks);
    redline_rules::hash_hex(&hash)
}

#[wasm_bindgen]
pub fn rules_version() -> u16 {
    redline_rules::RULE_VERSION
}

/// Number of phases in Redline's fixed order (always 8).
#[wasm_bindgen]
pub fn phase_count() -> u32 {
    redline_rules::PHASE_COUNT as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_entry_point_matches_native_replay_hash() {
        let native = redline_rules::replay_hash(redline_rules::Rung::S, 42, 0, 3_650);
        assert_eq!(replay_hash(42, 10), redline_rules::hash_hex(&native));
        assert_eq!(
            replay_hash_ticks(42, 0, 3_650),
            redline_rules::hash_hex(&native)
        );
        assert_eq!(rules_version(), 1);
        assert_eq!(phase_count(), 8);
    }
}
