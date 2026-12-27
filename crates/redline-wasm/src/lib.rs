//! Thin wasm-pack crate: the Redline RuleSet behind the worker boundary.
//!
//! `SoloSession` is the Phase-0 owner of the world for the synthetic S-rung campaign: advance
//! slices of days, read the last canonical hash, take a snapshot bundle and restore it into a
//! fresh session. The full revision-fenced `init / cmd / advance / projection / save / restore`
//! message loop with pack loading lands with the Phase-1 web client; the native tests here and
//! the headless browser smoke exercise the same Rust code path the worker runs.
#![forbid(unsafe_code)]

use dzygar_bridge::{BridgeError, Session};
use redline_rules::{RedlineRules, Rung, World, hash_hex, synthetic_config};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::*;

/// Placeholder build pin until the release pipeline embeds the wasm blake3 hash at build time.
const SOLO_WASM_HASH: [u8; 32] = [0u8; 32];

/// Canonical replay hash of the S-rung synthetic world after `years` years at `seed`.
/// Must equal `dzygar-bench replay --rung S --seed <seed> --years <years>`.
#[wasm_bindgen]
pub fn replay_hash(seed: u64, years: u32) -> String {
    let ticks = years.saturating_mul(365);
    let hash = redline_rules::replay_hash(Rung::S, seed, 0, ticks);
    redline_rules::hash_hex(&hash)
}

/// Canonical replay hash for an explicit start tick and tick count (used by determinism tests).
#[wasm_bindgen]
pub fn replay_hash_ticks(seed: u64, start_tick: u64, ticks: u32) -> String {
    let hash = redline_rules::replay_hash(Rung::S, seed, start_tick, ticks);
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

/// One world owner on the worker side: the S-rung synthetic campaign behind a tiny API the
/// Web Worker (and tests) can drive.
#[wasm_bindgen]
pub struct SoloSession {
    inner: Session<RedlineRules>,
    last_delta: Vec<u8>,
    last_delta_bytes: u32,
}

#[wasm_bindgen]
impl SoloSession {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: u64) -> SoloSession {
        let world = World::synthetic(Rung::S.counts().expect("rung S has a world"), seed);
        let cfg = synthetic_config(seed);
        Self {
            inner: Session::new(world, cfg, SOLO_WASM_HASH, 0),
            last_delta: Vec::new(),
            last_delta_bytes: 0,
        }
    }

    /// Advance `ticks` days (1..=8 per worker slice) and return the hex canonical state hash of
    /// the last committed tick. The delta frame of that tick is kept for [`SoloSession::delta`].
    pub fn advance(&mut self, ticks: u32) -> Result<String, JsValue> {
        let out = self
            .inner
            .advance(ticks)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.last_delta_bytes = out.report.delta_bytes;
        self.last_delta = out.delta;
        Ok(hash_hex(&out.report.hash))
    }

    /// Hex canonical hash of the world as it stands now (equals the last `advance` result).
    pub fn hash(&self) -> String {
        hash_hex(&self.inner.state_hash())
    }

    /// Next day to be simulated.
    pub fn tick(&self) -> u64 {
        self.inner.tick()
    }

    /// Committed revision (one per advanced day).
    pub fn rev(&self) -> u32 {
        self.inner.rev()
    }

    /// Size in bytes of the last tick's delta frame.
    pub fn delta_bytes(&self) -> u32 {
        self.last_delta_bytes
    }

    /// The last tick's encoded `WorldDelta` bytes (empty before the first advance).
    pub fn delta(&self) -> Vec<u8> {
        self.last_delta.clone()
    }

    /// Save the whole session as a single-file snapshot bundle (manifest + chunks). Uses Zstd
    /// when the crate is built with its `zstd` feature, raw otherwise.
    pub fn snapshot(&self) -> Result<Vec<u8>, JsValue> {
        let (bundle, _manifest) = self
            .inner
            .snapshot_bundle(if cfg!(feature = "zstd") { 3 } else { 0 })
            .map_err(|e: BridgeError| JsValue::from_str(&e.to_string()))?;
        Ok(bundle)
    }

    /// Restore a session from a snapshot bundle. Refuses mismatched build pins (D10) and never
    /// panics on corrupt bytes: errors come back with a language-neutral key.
    #[wasm_bindgen(js_name = restore)]
    pub fn restore(bytes: &[u8]) -> Result<SoloSession, JsValue> {
        Self::restore_from_bytes(bytes).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

impl SoloSession {
    /// Native-testable restore path: typed [`BridgeError`] instead of the JS value.
    fn restore_from_bytes(bytes: &[u8]) -> Result<SoloSession, BridgeError> {
        let (manifest, _chunks) = dzygar_snapshot::decode_bundle(bytes)?;
        let cfg = synthetic_config(manifest.seed);
        let inner = Session::<RedlineRules>::restore_bundle(bytes, cfg, SOLO_WASM_HASH)?;
        Ok(SoloSession {
            inner,
            last_delta: Vec::new(),
            last_delta_bytes: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_entry_point_matches_native_replay_hash() {
        let native = redline_rules::replay_hash(Rung::S, 42, 0, 3_650);
        assert_eq!(replay_hash(42, 10), redline_rules::hash_hex(&native));
        assert_eq!(
            replay_hash_ticks(42, 0, 3_650),
            redline_rules::hash_hex(&native)
        );
        assert_eq!(rules_version(), redline_rules::RULE_VERSION);
        assert_eq!(phase_count(), 8);
    }

    #[test]
    fn solo_session_advance_matches_replay_and_emits_delta() {
        let mut s = SoloSession::new(42);
        assert_eq!(s.tick(), 0);
        assert_eq!(s.rev(), 0);
        let mut last = String::new();
        for _ in 0..365 {
            last = s.advance(1).unwrap();
        }
        assert_eq!(last, replay_hash_ticks(42, 0, 365));
        assert_eq!(s.hash(), last);
        assert_eq!(s.tick(), 365);
        assert_eq!(s.rev(), 365);
        assert!(s.delta_bytes() > 0);
        let delta = s.delta();
        assert_eq!(delta.len() as u32, s.delta_bytes());
        let frame = dzygar_proto::WorldDelta::decode(&delta).unwrap();
        assert_eq!(frame.rev_before, 364);
        assert_eq!(frame.rev_after, 365);
        assert_eq!(frame.tick, 364);
    }

    #[test]
    fn solo_session_snapshot_restore_continues_identically() {
        let mut a = SoloSession::new(7);
        a.advance(200).unwrap();
        let bundle = a.snapshot().unwrap();
        let mut b = SoloSession::restore_from_bytes(&bundle).unwrap();
        assert_eq!(b.tick(), a.tick());
        assert_eq!(b.rev(), a.rev());
        assert_eq!(b.hash(), a.hash());

        let ha = a.advance(180).unwrap();
        let hb = b.advance(180).unwrap();
        assert_eq!(ha, hb);
        assert_eq!(a.hash(), b.hash());

        // A damaged bundle is a typed error, never a panic.
        let mut corrupt = bundle.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        assert!(SoloSession::restore_from_bytes(&corrupt).is_err());
    }

    #[test]
    fn snapshot_carries_the_build_pins() {
        let s = SoloSession::new(1);
        let bundle = s.snapshot().unwrap();
        let (manifest, _) = dzygar_snapshot::decode_bundle(&bundle).unwrap();
        assert_eq!(manifest.rule_version, redline_rules::RULE_VERSION);
        assert_eq!(manifest.pack_hash, redline_rules::SYNTHETIC_PACK_HASH);
        assert_eq!(manifest.seed, 1);
        assert_eq!(manifest.tick, 0);
        // A bundle from another seed cannot be restored into this seed's config.
        let mut wrong = bundle;
        let (m, c) = dzygar_snapshot::decode_bundle(&wrong).unwrap();
        let mut m2 = m.clone();
        m2.pack_hash[0] ^= 0xFF;
        let tampered = dzygar_snapshot::encode_bundle(&m2, &c).unwrap();
        assert!(SoloSession::restore_from_bytes(&tampered).is_err());
        wrong.clear();
    }
}
