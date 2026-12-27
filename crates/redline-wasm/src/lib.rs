//! Thin wasm-pack crate: the Redline RuleSet behind the worker boundary.
//!
//! `SoloSession` is the Phase-0 owner of the world for the synthetic S-rung campaign: advance
//! slices of days, read the last canonical hash, take a snapshot bundle and restore it into a
//! fresh session. The full revision-fenced `init / cmd / advance / projection / save / restore`
//! message loop with pack loading lands with the Phase-1 web client; the native tests here and
//! the headless browser smoke exercise the same Rust code path the worker runs.
#![forbid(unsafe_code)]
#![recursion_limit = "512"]

mod projection;

use dzygar_bridge::{BridgeError, Session};
use dzygar_core::{Bps, Cents};
use dzygar_flow::{Command, RejectCode};
use redline_rules::{
    Cmd, CountryId, FrontId, RedlineRules, Rung, World, hash_hex, synthetic_config,
};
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

/// Native-testable JSON command envelope for [`GameSession::submit`].
fn parse_envelope(text: &str) -> Result<Command<Cmd>, &'static str> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|_| "reject.badJson")?;
    let seat = v
        .get("seat")
        .and_then(serde_json::Value::as_u64)
        .ok_or("reject.badArgs")?;
    let seq = v
        .get("seq")
        .and_then(serde_json::Value::as_u64)
        .ok_or("reject.badArgs")?;
    let tick_guard = v
        .get("tickGuard")
        .and_then(serde_json::Value::as_u64)
        .ok_or("reject.badArgs")?;
    let action = v
        .get("action")
        .and_then(serde_json::Value::as_str)
        .ok_or("reject.badArgs")?;
    let country = |key: &str| -> Result<CountryId, &'static str> {
        let slot = v
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .ok_or("reject.badArgs")?;
        u32::try_from(slot)
            .map(|s| CountryId::new(s, 0))
            .map_err(|_| "reject.badArgs")
    };
    let u8_field = |key: &str| -> Result<u8, &'static str> {
        v.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|x| u8::try_from(x).ok())
            .ok_or("reject.badArgs")
    };
    let u32_field = |key: &str| -> Result<u32, &'static str> {
        v.get(key)
            .and_then(serde_json::Value::as_u64)
            .and_then(|x| u32::try_from(x).ok())
            .ok_or("reject.badArgs")
    };
    let i32_field = |key: &str| -> Result<i32, &'static str> {
        v.get(key)
            .and_then(serde_json::Value::as_i64)
            .and_then(|x| i32::try_from(x).ok())
            .ok_or("reject.badArgs")
    };
    let cmd = match action {
        "noop" => Cmd::Noop,
        "enactPolicy" => {
            let c = country("country")?;
            let policy = v
                .get("policy")
                .and_then(serde_json::Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .ok_or("reject.badArgs")?;
            Cmd::EnactPolicy { country: c, policy }
        }
        "spreadInfluence" => Cmd::SpreadInfluence {
            from: country("from")?,
            to: country("to")?,
        },
        "attemptCoup" => Cmd::AttemptCoup {
            from: country("from")?,
            to: country("to")?,
        },
        "reduceAutonomy" => Cmd::ReduceAutonomy {
            from: country("from")?,
            to: country("to")?,
        },
        "setFrontPosture" => {
            let front = v
                .get("front")
                .and_then(serde_json::Value::as_u64)
                .and_then(|f| u32::try_from(f).ok())
                .ok_or("reject.badArgs")?;
            let posture = v
                .get("posture")
                .and_then(serde_json::Value::as_u64)
                .and_then(|p| u8::try_from(p).ok())
                .ok_or("reject.badArgs")?;
            Cmd::SetFrontPosture {
                front: FrontId::new(front, 0),
                posture,
            }
        }
        "setStability" => {
            let value = v
                .get("value")
                .and_then(serde_json::Value::as_i64)
                .ok_or("reject.badArgs")?;
            Cmd::SetStability {
                country: country("country")?,
                value: Bps(i32::try_from(value).map_err(|_| "reject.badArgs")?),
            }
        }
        "addTreasury" => {
            let delta = v
                .get("delta")
                .and_then(serde_json::Value::as_i64)
                .ok_or("reject.badArgs")?;
            Cmd::AddTreasury {
                country: country("country")?,
                delta: Cents(delta),
            }
        }
        "inviteCoalition" => Cmd::InviteCoalition {
            country: country("country")?,
            party: u8_field("party")?,
        },
        "dismissCoalition" => Cmd::DismissCoalition {
            country: country("country")?,
            party: u8_field("party")?,
        },
        "seatFaction" => Cmd::SeatFaction {
            country: country("country")?,
            archetype: u8_field("archetype")?,
        },
        "dismissFaction" => Cmd::DismissFaction {
            country: country("country")?,
            slot: u8_field("slot")?,
        },
        "changeLaw" => Cmd::ChangeLaw {
            country: country("country")?,
            law: u8_field("law")?,
            stance: u8_field("stance")?,
        },
        "proposeUn" => Cmd::ProposeUn {
            country: country("country")?,
            motion: u8_field("motion")?,
            target: u32_field("target")?,
            rate_bps: i32_field("rateBps")?,
        },
        "natoApply" => Cmd::NatoApply {
            country: country("country")?,
        },
        "natoBlacklist" => Cmd::NatoBlacklist {
            actor: country("actor")?,
            target: country("target")?,
        },
        "natoLeave" => Cmd::NatoLeave {
            country: country("country")?,
        },
        "invokeArticle5" => Cmd::InvokeArticle5 {
            country: country("country")?,
        },
        "makeSatellite" => Cmd::MakeSatellite {
            from: country("from")?,
            to: country("to")?,
        },
        _ => return Err("reject.unknownAction"),
    };
    let seat = u16::try_from(seat).map_err(|_| "reject.badArgs")?;
    let seq = u32::try_from(seq).map_err(|_| "reject.badArgs")?;
    Ok(Command::new(seat, seq, tick_guard, cmd))
}

/// The 12-nation vertical-slice session behind the worker protocol: owns the scenario world,
/// accepts revision-fenced commands, advances slices, emits a delta frame per slice and builds
/// JSON projections for the UI mirror. Snapshots are full bundle bytes; `restore` enforces the
/// manifest build pins (D10).
#[wasm_bindgen]
pub struct GameSession {
    inner: Session<RedlineRules>,
    last_delta: Vec<u8>,
    last_delta_bytes: u32,
}

#[wasm_bindgen]
impl GameSession {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: u64) -> GameSession {
        let world = World::scenario_s12();
        let cfg = synthetic_config(seed);
        Self {
            inner: Session::new(world, cfg, SOLO_WASM_HASH, 0),
            last_delta: Vec::new(),
            last_delta_bytes: 0,
        }
    }

    /// JSON header: tick, rev, seed and build pins.
    pub fn header(&self) -> String {
        projection::header_json(&self.inner)
    }

    /// JSON projection of the current world for the UI mirror.
    pub fn projection(&self) -> String {
        projection::projection_json(&self.inner)
    }

    /// Queue one JSON command envelope (`{seat, seq, tickGuard, action, ...}`). Commands are
    /// applied in `(seat, seq)` order at the next `advance`; validation rejections surface in
    /// that advance's `rejected` array as language-neutral keys.
    pub fn submit(&mut self, envelope_json: &str) -> String {
        match parse_envelope(envelope_json) {
            Ok(cmd) => {
                self.inner.enqueue(cmd);
                serde_json::json!({ "ok": true, "queued": true }).to_string()
            }
            Err(code) => serde_json::json!({ "ok": false, "code": code }).to_string(),
        }
    }

    /// Advance `ticks` days (the UI sends slices of 1..=8). Returns a JSON summary of the last
    /// tick; `delta()` then holds one `WorldDelta` frame covering the whole slice.
    pub fn advance(&mut self, ticks: u32) -> Result<String, JsValue> {
        let out = self
            .inner
            .advance(ticks)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.last_delta = out.delta;
        self.last_delta_bytes = out.report.delta_bytes;
        let rejected: Vec<&'static str> = out
            .report
            .rejected
            .iter()
            .filter(|c| **c != RejectCode::None)
            .map(|c| c.key())
            .collect();
        Ok(serde_json::json!({
            "tick": out.report.tick,
            "rev": out.report.rev,
            "revAfter": self.inner.rev(),
            "tickAfter": self.inner.tick(),
            "hash": hash_hex(&out.report.hash),
            "deltaBytes": self.last_delta_bytes,
            "deltaBytesTotal": out.delta_bytes_total,
            "signalsPublished": out.report.signals_published,
            "rejected": rejected,
        })
        .to_string())
    }

    /// The last slice's encoded `WorldDelta` bytes.
    pub fn delta(&self) -> Vec<u8> {
        self.last_delta.clone()
    }

    pub fn delta_bytes(&self) -> u32 {
        self.last_delta_bytes
    }

    pub fn hash(&self) -> String {
        hash_hex(&self.inner.state_hash())
    }

    pub fn tick(&self) -> u64 {
        self.inner.tick()
    }

    pub fn rev(&self) -> u32 {
        self.inner.rev()
    }

    /// Save the session as a single-file snapshot bundle (Zstd when built with `zstd`).
    pub fn snapshot(&self) -> Result<Vec<u8>, JsValue> {
        let (bundle, _manifest) = self
            .inner
            .snapshot_bundle(if cfg!(feature = "zstd") { 3 } else { 0 })
            .map_err(|e: BridgeError| JsValue::from_str(&e.to_string()))?;
        Ok(bundle)
    }

    /// Restore a session from a snapshot bundle; refuses mismatched build pins (D10).
    #[wasm_bindgen(js_name = restore)]
    pub fn restore(bytes: &[u8]) -> Result<GameSession, JsValue> {
        Self::restore_from_bytes(bytes).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

impl GameSession {
    fn restore_from_bytes(bytes: &[u8]) -> Result<GameSession, BridgeError> {
        let (manifest, _chunks) = dzygar_snapshot::decode_bundle(bytes)?;
        let cfg = synthetic_config(manifest.seed);
        let inner = Session::<RedlineRules>::restore_bundle(bytes, cfg, SOLO_WASM_HASH)?;
        Ok(GameSession {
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

#[cfg(test)]
mod game_tests {
    use super::*;
    use dzygar_proto::WorldDelta;
    use serde_json::Value;

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn game_session_exposes_scenario_projection_and_advances_with_slice_delta() {
        let mut g = GameSession::new(42);
        let h = parse(&g.header());
        assert_eq!(h["seed"], 42);
        assert_eq!(h["ruleVersion"], redline_rules::RULE_VERSION);
        assert_eq!(g.tick(), 0);
        assert_eq!(g.rev(), 0);

        let p = parse(&g.projection());
        assert_eq!(p["countries"].as_array().unwrap().len(), 12);
        assert_eq!(p["blocs"].as_array().unwrap().len(), 3);
        assert_eq!(p["fronts"].as_array().unwrap().len(), 1);

        // Submit a policy command for tick 0 and advance one tick (tick guard matches).
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":1,"tickGuard":0,"action":"enactPolicy","country":0,"policy":2}"#,
        ));
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["tick"], 0);
        assert_eq!(summary["rev"], 0);
        assert_eq!(summary["revAfter"], 1);
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        assert_eq!(g.tick(), 1);
        assert_eq!(g.rev(), 1);
        assert_eq!(summary["hash"], g.hash());

        let p = parse(&g.projection());
        assert_eq!(p["tick"], 1);
        assert_eq!(p["countries"][0]["policies"].as_array().unwrap().len(), 1);
        assert_eq!(p["countries"][0]["policies"][0]["id"], 2);

        // Delta frame covers the slice: rev_before 0 → rev_after 1, tick 0.
        let frame = WorldDelta::decode(&g.delta()).unwrap();
        assert_eq!((frame.rev_before, frame.rev_after, frame.tick), (0, 1, 0));
        assert!(frame.changed_rows() > 0);

        // A multi-tick slice emits one frame spanning all committed revisions.
        let summary = parse(&g.advance(8).unwrap());
        assert_eq!(summary["tick"], 8);
        assert_eq!(summary["revAfter"], 9);
        let frame = WorldDelta::decode(&g.delta()).unwrap();
        assert_eq!((frame.rev_before, frame.rev_after, frame.tick), (1, 9, 8));
        assert_eq!(g.tick(), 9);

        // Stale tick guard is rejected as a language-neutral key at the next advance.
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":2,"tickGuard":3,"action":"spreadInfluence","from":0,"to":1}"#,
        ));
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(
            summary["rejected"],
            serde_json::json!(["reject.staleGuard"])
        );
        // Malformed / unknown actions are refused at submit time.
        assert_eq!(parse(&g.submit("not json"))["code"], "reject.badJson");
        assert_eq!(
            parse(&g.submit(r#"{"seat":0,"seq":3,"tickGuard":9,"action":"nope"}"#))["code"],
            "reject.unknownAction"
        );
    }

    #[test]
    fn game_session_commands_spread_and_front_posture_surface_in_projection() {
        let mut g = GameSession::new(7);
        // Find a tick whose weekday/day is quiet for USA (day 3 Wednesday from 2024-01-03).
        // Advance to tick = Tick::from_ymd(2024,1,3) so guard matches.
        let target = dzygar_core::Tick::from_ymd(2024, 1, 3).0;
        while g.tick() < target {
            g.advance(1).unwrap();
        }
        let tick = g.tick();
        let ack = parse(&g.submit(&format!(
            r#"{{"seat":0,"seq":1,"tickGuard":{tick},"action":"spreadInfluence","from":0,"to":1}}"#
        )));
        assert_eq!(ack["ok"], true);
        let a2 = parse(&g.submit(&format!(
            r#"{{"seat":0,"seq":2,"tickGuard":{tick},"action":"setFrontPosture","front":0,"posture":2}}"#
        )));
        assert_eq!(a2["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p = parse(&g.projection());
        assert_eq!(p["influenceEdges"].as_array().unwrap().len(), 1);
        assert_eq!(p["influenceEdges"][0]["owner"], 0);
        assert_eq!(p["influenceEdges"][0]["target"], 1);
        assert_eq!(p["influenceEdges"][0]["shareBps"], 225);
        assert_eq!(p["fronts"][0]["posture"], 2);
    }

    #[test]
    fn game_session_snapshot_restore_continues_identically() {
        let mut a = GameSession::new(11);
        a.advance(45).unwrap();
        let bundle = a.snapshot().unwrap();
        let mut b = GameSession::restore_from_bytes(&bundle).unwrap();
        assert_eq!(b.tick(), a.tick());
        assert_eq!(b.rev(), a.rev());
        assert_eq!(b.hash(), a.hash());
        let ha = parse(&a.advance(5).unwrap())["hash"].clone();
        let hb = parse(&b.advance(5).unwrap())["hash"].clone();
        assert_eq!(ha, hb);
        assert_eq!(a.hash(), b.hash());
        // Tampered bundle is a typed error, never a panic.
        let mut corrupt = bundle;
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        assert!(GameSession::restore_from_bytes(&corrupt).is_err());
    }

    #[test]
    fn game_session_parses_phase2_politics_and_diplomacy_commands() {
        let mut g = GameSession::new(42);
        // USA: law 0 stance 2 (80 PP), UN GA development motion (150 PP).
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":1,"tickGuard":0,"action":"changeLaw","country":0,"law":0,"stance":2}"#,
        ));
        assert_eq!(ack["ok"], true);
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":2,"tickGuard":0,"action":"proposeUn","country":0,"motion":2,"target":0,"rateBps":5}"#,
        ));
        assert_eq!(ack["ok"], true);
        // JPN (slot 4) is not a NATO member in the scenario: apply costs 50 PP.
        let ack = parse(
            &g.submit(r#"{"seat":0,"seq":3,"tickGuard":0,"action":"natoApply","country":4}"#),
        );
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p = parse(&g.projection());
        assert_eq!(p["countries"][0]["laws"][0]["stance"], 2);
        assert_eq!(p["countries"][0]["laws"][0]["stanceKey"], "loose");
        // Tick 0 is day 1 for country 0: the monthly close adds stability / 1 000 PP.
        assert_eq!(p["countries"][0]["pp"], 500 - 80 - 150 + 6);
        assert_eq!(p["un"]["active"], true);
        assert_eq!(p["un"]["motionKey"], "gaDevelopment");
        assert_eq!(p["un"]["proposer"], 0);
        assert!(p["un"]["pendingVoters"].as_u64().unwrap() >= 12);
        assert_eq!(p["countries"][4]["natoStatus"], 1);
        assert_eq!(p["countries"][4]["natoStatusKey"], "pending");
    }

    #[test]
    fn game_session_invites_and_dismisses_coalition_partner() {
        let mut g = GameSession::new(42);
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":1,"tickGuard":0,"action":"inviteCoalition","country":0,"party":3}"#,
        ));
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p = parse(&g.projection());
        assert_eq!(p["countries"][0]["parties"][3]["inCoalition"], true);
        assert_eq!(p["countries"][0]["coalitionSeatsBps"], 6000);
        assert_eq!(p["countries"][0]["coalitionGoverns"], true);
        assert_eq!(p["countries"][0]["pp"], 100 + 6);
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":2,"tickGuard":1,"action":"dismissCoalition","country":0,"party":3}"#,
        ));
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p = parse(&g.projection());
        assert_eq!(p["countries"][0]["parties"][3]["inCoalition"], false);
        assert_eq!(p["countries"][0]["coalitionSeatsBps"], 5500);
        // 75% refund of the 400 PP invite paid -> 106 + 300 = 406 PP.
        assert_eq!(p["countries"][0]["pp"], 406);
    }

    #[test]
    fn game_session_phase3_reinforce_consumes_reserves_and_updates_state_supply() {
        let mut g = GameSession::new(42);
        let ack = parse(&g.submit(
            r#"{"seat":0,"seq":1,"tickGuard":0,"action":"setFrontPosture","front":0,"posture":4}"#,
        ));
        assert_eq!(ack["ok"], true);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p = parse(&g.projection());
        let front = &p["fronts"][0];
        assert_eq!(front["posture"], 4);
        assert_eq!(front["reservesA"], 2000 - 100);
        assert!(front["strengthA"].as_i64().unwrap() > 6000);
        assert_eq!(front["stateA"], 14);
        let state_a = p["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|st| st["slot"] == 14)
            .unwrap();
        assert_eq!(state_a["supplyBps"], front["stateSupplyA"]);
        assert!(state_a["supplyBps"].as_i64().unwrap() > 0);
    }
}
