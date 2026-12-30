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
use dzygar_flow::{Command, RejectCode, TickReport};
use redline_campaign::Campaign as CampaignSystems;
use redline_campaign::ai::ai_tags;
use redline_campaign::engine::advance_days;
use redline_campaign::intel::WorldFacts;
use redline_rules::{
    Cmd, CountryId, FrontId, REDLINE_PROFILE, RedlineRules, Rung, World, hash_hex, synthetic_config,
};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::*;

/// Placeholder build pin until the release pipeline embeds the wasm blake3 hash at build time.
const SOLO_WASM_HASH: [u8; 32] = [0u8; 32];

/// Canonical replay hash of the S-rung synthetic world after `years` years at `seed`.
/// Must equal `redline-bench replay --rung S --seed <seed> --years <years>`.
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
        let (manifest, _chunks) = dzygar_snapshot::decode_bundle(bytes, &REDLINE_PROFILE)?;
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
        "setTaxRates" => Cmd::SetTaxRates {
            country: country("country")?,
            corp_bps: Bps(i32_field("corpBps")?),
            pop_bps: Bps(i32_field("popBps")?),
        },
        "setPolicyRate" => Cmd::SetPolicyRate {
            country: country("country")?,
            rate_bps: Bps(i32_field("rateBps")?),
        },
        "setSpendingEnvelope" => Cmd::SetSpendingEnvelope {
            country: country("country")?,
            spend_bps: Bps(i32_field("spendBps")?),
        },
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
        "setTrainingLevel" => {
            let c = country("country")?;
            let level = u8_field("level")?;
            Cmd::SetTrainingLevel { country: c, level }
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
    /// Authoritative campaign systems (force, market, designers, intel, research, events,
    /// and map forces / orders).
    campaign: Option<CampaignSystems>,
    player_tag: Option<String>,
    /// Sequence counter for engine commands enqueued by campaign operations (attack orders
    /// push the real front posture). Kept in a high range so UI envelopes keep their order.
    queued_seq: u32,
    /// Last combat-readiness factor pushed per country slot (0..=10_000 bps), so the coupled
    /// daily loop only enqueues engine commands when campaign formation readiness changes.
    readiness_sent: std::collections::BTreeMap<u32, i64>,
}

/// Snapshot wrapper magic: [magic 4][defs_len u32][state_len u32][defs JSON][state JSON][engine bundle].
const CAMPAIGN_MAGIC: &[u8; 4] = b"RLC1";

fn world_facts(inner: &Session<RedlineRules>, camp: &CampaignSystems) -> WorldFacts {
    let mut facts = WorldFacts::from_defs(&camp.defs);
    let w = inner.world();
    let mut tags_by_slot: Vec<Option<String>> = vec![None; w.countries.len()];
    for slot in w.country_slots.iter_alive() {
        let s = slot as usize;
        let tag = projection::tag_string(&w.countries.tag[s]);
        facts
            .treasury_cents
            .insert(tag.clone(), w.countries.treasury[s].0);
        facts
            .training_level
            .insert(tag.clone(), i64::from(w.countries.training_level[s]));
        facts
            .stability_bps
            .insert(tag.clone(), i64::from(w.countries.stability[s].0));
        facts
            .war_support_bps
            .insert(tag.clone(), i64::from(w.countries.war_support[s].0));
        facts.inflation_bps.insert(
            tag.clone(),
            i64::from(w.countries.annual_inflation_bps(s).0),
        );
        facts
            .naval_pool_bps
            .insert(tag.clone(), i64::from(w.countries.naval_pool_bps[s].0));
        facts
            .tension_bps
            .insert(tag.clone(), i64::from(w.countries.tension[s].0));
        if facts.economy.contains_key(&tag) {
            let gdp_musd =
                dzygar_core::div_round(w.countries.gdp_micro[s].0, 1_000_000_000_000).max(0);
            facts.economy.insert(tag.clone(), gdp_musd);
        }
        tags_by_slot[s] = Some(tag);
    }
    // Average state supply per owning country (0..=100) for formation supply convergence.
    let mut supply_sum = vec![0i64; w.countries.len()];
    let mut supply_count = vec![0i64; w.countries.len()];
    for s in 0..w.states.len() {
        let owner = (w.states.owner[s] & 0x00FF_FFFF) as usize;
        if owner < supply_sum.len() {
            supply_sum[owner] += i64::from(w.states.supply_bps[s].0);
            supply_count[owner] += 1;
        }
    }
    for (slot, tag) in tags_by_slot.into_iter().enumerate() {
        if let Some(tag) = tag {
            if supply_count[slot] > 0 {
                let avg_bps = dzygar_core::div_round(supply_sum[slot], supply_count[slot]);
                facts
                    .state_supply
                    .insert(tag, dzygar_core::div_round(avg_bps, 100).clamp(0, 100));
            }
        }
    }
    facts.world_tension_bps = i64::from(w.world_tension_bps.0);
    // Live front supply per belligerent tag (0..=100) for map unit supply refresh. A front
    // whose posture is not Hold (0) is an active conflict for convoy risk/embargo purposes.
    for slot in w.front_slots.iter_alive() {
        let s = slot as usize;
        let a = w.fronts.a[s] as usize;
        let b = w.fronts.b[s] as usize;
        if a < w.countries.tag.len() && b < w.countries.tag.len() {
            let ta = projection::tag_string(&w.countries.tag[a]);
            let tb = projection::tag_string(&w.countries.tag[b]);
            facts.front_supply.insert(
                ta.clone(),
                dzygar_core::div_round(w.fronts.supply_a[s].0 as i64, 100),
            );
            facts.front_supply.insert(
                tb.clone(),
                dzygar_core::div_round(w.fronts.supply_b[s].0 as i64, 100),
            );
            if w.fronts.posture[s] != 0 {
                facts.at_war.push((ta, tb));
            }
        }
    }
    let now = inner.tick();
    for edge in &w.sanctions {
        if edge.kind == redline_rules::sanctions::SANCTION_KIND_ARMS_EMBARGO && edge.active_at(now)
        {
            let sender = edge.sender as usize;
            let target = edge.target as usize;
            if sender < w.countries.tag.len() && target < w.countries.tag.len() {
                facts.sanctioned.push((
                    projection::tag_string(&w.countries.tag[sender]),
                    projection::tag_string(&w.countries.tag[target]),
                ));
            }
        }
    }
    facts
}

impl GameSession {
    fn with_start(seed: u64, start_tick: u64) -> GameSession {
        let world = World::scenario_s12();
        let cfg = synthetic_config(seed);
        Self {
            inner: Session::new(world, cfg, SOLO_WASM_HASH, start_tick),
            last_delta: Vec::new(),
            last_delta_bytes: 0,
            campaign: None,
            player_tag: Some("USA".to_string()),
            queued_seq: 0,
            readiness_sent: std::collections::BTreeMap::new(),
        }
    }
}

#[wasm_bindgen]
impl GameSession {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: u64) -> GameSession {
        Self::with_start(seed, 0)
    }

    /// Create a session whose world calendar starts at `start_tick` (days since 2000-01-01).
    /// Used by later-year historical starts (2004-01-01 = 1461, 2008-01-01 = 2922) so the
    /// engine world and the campaign overlay share the same date without replaying past ticks.
    #[wasm_bindgen(js_name = newAt)]
    pub fn new_at(seed: u64, start_tick: u64) -> GameSession {
        Self::with_start(seed, start_tick)
    }

    /// Load the campaign definitions pack (JSON produced from the editable YAML pack).
    /// Returns `{ok:true}` or `{ok:false, errors:[...]}`. An invalid pack is rejected and never
    /// enters authoritative state.
    #[wasm_bindgen(js_name = loadCampaignDefs)]
    pub fn load_campaign_defs(&mut self, pack_json: &str) -> String {
        let tick = self.inner.tick() as i64;
        let seed = self.inner.config().seed;
        match CampaignSystems::from_pack_json(pack_json, seed, tick) {
            Ok(mut c) => {
                let facts = world_facts(&self.inner, &c);
                redline_campaign::mapforces::refresh_supply(&mut c.state, &facts);
                self.campaign = Some(c);
                serde_json::json!({ "ok": true }).to_string()
            }
            Err(errors) => serde_json::json!({ "ok": false, "errors": errors }).to_string(),
        }
    }

    /// True when the session has no campaign pack yet (legacy save restored, or not loaded).
    #[wasm_bindgen(js_name = needsCampaignDefs)]
    pub fn needs_campaign_defs(&self) -> bool {
        self.campaign.is_none()
    }

    fn campaign_value(&self) -> serde_json::Value {
        match &self.campaign {
            Some(c) => c.projection_value(self.player_tag.as_deref()),
            None => serde_json::json!({ "loaded": false }),
        }
    }

    /// JSON header: tick, rev, seed and build pins.
    pub fn header(&self) -> String {
        projection::header_json(&self.inner)
    }

    /// JSON projection of the current world for the UI mirror, including the campaign systems
    /// projection (`campaign` key; `{loaded:false}` for legacy saves without a campaign pack).
    pub fn projection(&self) -> String {
        projection::projection_json_with_campaign(&self.inner, self.campaign_value())
    }

    /// Queue one JSON command envelope (`{seat, seq, tickGuard, action, ...}`). Commands are
    /// applied in `(seat, seq)` order at the next `advance`; validation rejections surface in
    /// that advance's `rejected` array as language-neutral keys.
    pub fn submit(&mut self, envelope_json: &str) -> String {
        // Campaign commands are applied immediately to simulation-owned campaign state by the
        // same worker; they never touch engine world state and are not queued to the next tick.
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(envelope_json) {
            if v.get("action").and_then(serde_json::Value::as_str) == Some("campaign") {
                let op = v.get("op").and_then(serde_json::Value::as_str);
                if op == Some("set_player") {
                    self.player_tag = v
                        .get("tag")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.to_string());
                    if let Some(camp) = self.campaign.as_mut() {
                        let _ = camp.apply_json(&v);
                    }
                    return serde_json::json!({ "ok": true, "queued": false }).to_string();
                }
                if self.campaign.is_none() {
                    return serde_json::json!({ "ok": false, "code": "campaign.not_loaded" })
                        .to_string();
                }
                let facts = {
                    let camp = self.campaign.as_ref().expect("checked above");
                    world_facts(&self.inner, camp)
                };
                let result = self
                    .campaign
                    .as_mut()
                    .expect("checked above")
                    .apply_json_with_facts(&v, Some(&facts));
                return match result {
                    Ok(payload) => {
                        let tick_guard = self.inner.tick();
                        // An accepted attack order pushes the real front posture through the
                        // engine command queue (applied at the next tick boundary).
                        if op == Some("issue_order")
                            && v.get("kind").and_then(serde_json::Value::as_str) == Some("attack")
                        {
                            if let Some(front) = v.get("frontSlot").and_then(|f| f.as_u64()) {
                                if let Ok(front) = u32::try_from(front) {
                                    let seq = self.next_seq();
                                    self.inner.enqueue(Command::new(
                                        0,
                                        seq,
                                        tick_guard,
                                        Cmd::SetFrontPosture {
                                            front: FrontId::new(front, 0),
                                            posture: 1,
                                        },
                                    ));
                                }
                            }
                        }
                        // Starting a construction pays its cost from the engine treasury.
                        if op == Some("start_construction") {
                            let slot = payload.get("slot").and_then(|x| x.as_i64());
                            let cost = payload.get("costCents").and_then(|x| x.as_i64());
                            if let (Some(slot), Some(cost)) = (slot, cost) {
                                if let Ok(slot) = u32::try_from(slot) {
                                    let seq = self.next_seq();
                                    self.inner.enqueue(Command::new(
                                        0,
                                        seq,
                                        tick_guard,
                                        Cmd::AddTreasury {
                                            country: CountryId::new(slot, 0),
                                            delta: Cents(-cost),
                                        },
                                    ));
                                }
                            }
                        }
                        // Activating an operation sets the real front posture (0 defensive,
                        // 1 otherwise) when the plan is attached to a front.
                        if op == Some("activate_plan") || op == Some("resume_plan") {
                            if let Some(front) = payload.get("frontSlot").and_then(|x| x.as_i64()) {
                                let posture = payload
                                    .get("posture")
                                    .and_then(|x| x.as_u64())
                                    .and_then(|p| u8::try_from(p).ok())
                                    .unwrap_or(1);
                                if let Ok(front) = u32::try_from(front) {
                                    let seq = self.next_seq();
                                    self.inner.enqueue(Command::new(
                                        0,
                                        seq,
                                        tick_guard,
                                        Cmd::SetFrontPosture {
                                            front: FrontId::new(front, 0),
                                            posture,
                                        },
                                    ));
                                }
                            }
                        }
                        serde_json::json!({ "ok": true, "queued": false, "result": payload })
                            .to_string()
                    }
                    Err(e) => {
                        serde_json::json!({ "ok": false, "code": e.code, "detail": e.detail })
                            .to_string()
                    }
                };
            }
        }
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
    ///
    /// With a campaign pack loaded the slice advances one day at a time: campaign formation
    /// readiness is pushed as `SetCountryReadiness` before each engine tick (WAR.READINESS), the
    /// engine tick runs, then the campaign steps one day with the fresh world facts. Without a
    /// campaign pack the engine slice advances directly (worker smoke/soak path).
    pub fn advance(&mut self, ticks: u32) -> Result<String, JsValue> {
        if ticks == 0 {
            // Preserve the engine's zero-tick rejection path.
            let _ = self
                .inner
                .advance(0)
                .map_err(|e| JsValue::from_str(&e.to_string()))?;
        }
        let (report, delta, delta_bytes_total) = if self.campaign.is_some() {
            self.advance_with_campaign(ticks)?
        } else {
            let out = self
                .inner
                .advance(ticks)
                .map_err(|e| JsValue::from_str(&e.to_string()))?;
            (out.report, out.delta, out.delta_bytes_total)
        };
        self.last_delta = delta;
        self.last_delta_bytes = report.delta_bytes;
        let rejected: Vec<&'static str> = report
            .rejected
            .iter()
            .filter(|c| **c != RejectCode::None)
            .map(|c| c.key())
            .collect();
        Ok(serde_json::json!({
            "tick": report.tick,
            "rev": report.rev,
            "revAfter": self.inner.rev(),
            "tickAfter": self.inner.tick(),
            "hash": hash_hex(&report.hash),
            "deltaBytes": self.last_delta_bytes,
            "deltaBytesTotal": delta_bytes_total,
            "signalsPublished": report.signals_published,
            "rejected": rejected,
        })
        .to_string())
    }

    /// Push changed per-country formation readiness factors as engine commands before the tick.
    fn sync_readiness_commands(&mut self) {
        let updates: Vec<(u32, i64)> = {
            let Some(camp) = self.campaign.as_ref() else {
                return;
            };
            let w = self.inner.world();
            let mut updates = Vec::new();
            for slot in w.country_slots.iter_alive() {
                let s = slot as usize;
                if s >= w.countries.tag.len() {
                    continue;
                }
                let tag = projection::tag_string(&w.countries.tag[s]);
                let readiness = redline_campaign::force::country_readiness_bps(
                    &camp.state,
                    &camp.defs,
                    &tag,
                    camp.state.last_tick,
                );
                if self.readiness_sent.get(&(s as u32)).copied() != Some(readiness) {
                    updates.push((s as u32, readiness));
                }
            }
            updates
        };
        let tick_guard = self.inner.tick();
        for (slot, readiness) in updates {
            let seq = self.next_seq();
            self.inner.enqueue(Command::new(
                0,
                seq,
                tick_guard,
                Cmd::SetCountryReadiness {
                    country: CountryId::new(slot, 0),
                    readiness_bps: Bps(readiness as i32),
                },
            ));
            self.readiness_sent.insert(slot, readiness);
        }
    }

    fn advance_with_campaign(&mut self, ticks: u32) -> Result<(TickReport, Vec<u8>, u32), JsValue> {
        let mut merged: Option<dzygar_proto::WorldDelta> = None;
        let mut last_frame: Vec<u8> = Vec::new();
        let mut last_report: Option<TickReport> = None;
        let mut delta_bytes_total = 0u32;
        for _ in 0..ticks {
            self.sync_readiness_commands();
            let out = self
                .inner
                .advance(1)
                .map_err(|e| JsValue::from_str(&e.to_string()))?;
            if let Ok(decoded) = dzygar_proto::WorldDelta::decode(&out.delta, &REDLINE_PROFILE) {
                match &mut merged {
                    None => merged = Some(decoded),
                    Some(acc) => {
                        acc.rev_after = decoded.rev_after;
                        acc.tick = decoded.tick;
                        for section in decoded.sections {
                            match acc.sections.iter_mut().find(|s| s.kind == section.kind) {
                                Some(existing) => existing.rows.union_with(&section.rows),
                                None => acc.sections.push(section),
                            }
                        }
                    }
                }
            }
            last_frame = out.delta;
            delta_bytes_total = delta_bytes_total.saturating_add(out.delta_bytes_total);
            last_report = Some(out.report);
            // Step the campaign systems one simulated day using the fresh engine facts.
            let mut pending_world_effects = Vec::new();
            if let Some(camp) = self.campaign.as_mut() {
                let facts = {
                    let inner = &self.inner;
                    world_facts(inner, camp)
                };
                let ai = ai_tags(&camp.state, self.player_tag.as_deref());
                let from = camp.state.last_tick;
                let to = self.inner.tick() as i64;
                advance_days(&mut camp.state, &camp.defs, from, to, &facts, &ai);
                pending_world_effects = std::mem::take(&mut camp.state.pending_world_effects);
            }
            // Apply campaign intelligence world effects (e.g. propaganda stability shocks) through
            // the existing engine SetStability command at the next tick boundary.
            for effect in pending_world_effects {
                let slot = {
                    let w = self.inner.world();
                    w.country_slots.iter_alive().find(|&slot| {
                        let s = slot as usize;
                        s < w.countries.tag.len()
                            && projection::tag_string(&w.countries.tag[s]) == effect.tag
                    })
                };
                let Some(slot) = slot else {
                    continue;
                };
                let current = self
                    .inner
                    .world()
                    .countries
                    .stability
                    .get(slot as usize)
                    .map(|b| i64::from(b.0))
                    .unwrap_or(5_000);
                let next = (current + effect.stability_delta_bps).clamp(0, 10_000) as i32;
                let tick_guard = self.inner.tick();
                let seq = self.next_seq();
                self.inner.enqueue(Command::new(
                    0,
                    seq,
                    tick_guard,
                    Cmd::SetStability {
                        country: CountryId::new(slot, 0),
                        value: Bps(next),
                    },
                ));
            }
        }
        let delta = merged.map_or(last_frame, |d| d.encode(&REDLINE_PROFILE));
        let report = last_report.expect("ticks >= 1 validated above");
        Ok((report, delta, delta_bytes_total))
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
        match &self.campaign {
            Some(c) => {
                let defs = c.pack_json.as_bytes();
                let state = c.state_json().into_bytes();
                let mut out = Vec::with_capacity(12 + defs.len() + state.len() + bundle.len());
                out.extend_from_slice(CAMPAIGN_MAGIC);
                out.extend_from_slice(&(defs.len() as u32).to_le_bytes());
                out.extend_from_slice(&(state.len() as u32).to_le_bytes());
                out.extend_from_slice(defs);
                out.extend_from_slice(&state);
                out.extend_from_slice(&bundle);
                Ok(out)
            }
            // No campaign pack loaded: emit the plain engine bundle (legacy-compatible).
            None => Ok(bundle),
        }
    }

    /// Restore a session from a snapshot; refuses mismatched build pins (D10). Snapshots written
    /// with campaign state carry it inside the wrapper; older plain bundles load with the engine
    /// state intact and `needsCampaignDefs() == true` so the worker can attach a fresh campaign.
    #[wasm_bindgen(js_name = restore)]
    pub fn restore(bytes: &[u8]) -> Result<GameSession, JsValue> {
        Self::restore_from_bytes(bytes).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

impl GameSession {
    fn next_seq(&mut self) -> u32 {
        self.queued_seq = self.queued_seq.saturating_add(1);
        1_000_000u32.saturating_add(self.queued_seq)
    }

    fn restore_from_bytes(bytes: &[u8]) -> Result<GameSession, BridgeError> {
        if bytes.len() >= 12 && &bytes[0..4] == CAMPAIGN_MAGIC {
            let defs_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
            let state_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
            let defs_start: usize = 12;
            let corrupt = || BridgeError::Snapshot(dzygar_snapshot::SnapshotError::BadLength);
            let state_start = defs_start.checked_add(defs_len).ok_or_else(corrupt)?;
            let bundle_start = state_start.checked_add(state_len).ok_or_else(corrupt)?;
            if bundle_start > bytes.len() {
                return Err(corrupt());
            }
            let defs = String::from_utf8(bytes[defs_start..state_start].to_vec())
                .map_err(|_| corrupt())?;
            let state = String::from_utf8(bytes[state_start..bundle_start].to_vec())
                .map_err(|_| corrupt())?;
            let bundle = &bytes[bundle_start..];
            let (manifest, _chunks) = dzygar_snapshot::decode_bundle(bundle, &REDLINE_PROFILE)?;
            let cfg = synthetic_config(manifest.seed);
            let inner = Session::<RedlineRules>::restore_bundle(bundle, cfg, SOLO_WASM_HASH)?;
            // Campaign state restore errors surface as corrupt snapshots (typed error path).
            let campaign = CampaignSystems::from_snapshot(&defs, &state).map_err(|_| corrupt())?;
            let player_tag = Some(campaign.state.map.active_tag.clone());
            return Ok(GameSession {
                inner,
                last_delta: Vec::new(),
                last_delta_bytes: 0,
                campaign: Some(campaign),
                player_tag,
                queued_seq: 0,
                readiness_sent: std::collections::BTreeMap::new(),
            });
        }
        let (manifest, _chunks) = dzygar_snapshot::decode_bundle(bytes, &REDLINE_PROFILE)?;
        let cfg = synthetic_config(manifest.seed);
        let inner = Session::<RedlineRules>::restore_bundle(bytes, cfg, SOLO_WASM_HASH)?;
        Ok(GameSession {
            inner,
            last_delta: Vec::new(),
            last_delta_bytes: 0,
            campaign: None,
            player_tag: Some("USA".to_string()),
            queued_seq: 0,
            readiness_sent: std::collections::BTreeMap::new(),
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
        let frame = dzygar_proto::WorldDelta::decode(&delta, &REDLINE_PROFILE).unwrap();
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
        let (manifest, _) = dzygar_snapshot::decode_bundle(&bundle, &REDLINE_PROFILE).unwrap();
        assert_eq!(manifest.rule_version, redline_rules::RULE_VERSION);
        assert_eq!(manifest.pack_hash, redline_rules::SYNTHETIC_PACK_HASH);
        assert_eq!(manifest.seed, 1);
        assert_eq!(manifest.tick, 0);
        // A bundle from another seed cannot be restored into this seed's config.
        let mut wrong = bundle;
        let (m, c) = dzygar_snapshot::decode_bundle(&wrong, &REDLINE_PROFILE).unwrap();
        let mut m2 = m.clone();
        m2.pack_hash[0] ^= 0xFF;
        let tampered = dzygar_snapshot::encode_bundle(&m2, &c, &REDLINE_PROFILE).unwrap();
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
        let frame = WorldDelta::decode(&g.delta(), &REDLINE_PROFILE).unwrap();
        assert_eq!((frame.rev_before, frame.rev_after, frame.tick), (0, 1, 0));
        assert!(frame.changed_rows() > 0);

        // A multi-tick slice emits one frame spanning all committed revisions.
        let summary = parse(&g.advance(8).unwrap());
        assert_eq!(summary["tick"], 8);
        assert_eq!(summary["revAfter"], 9);
        let frame = WorldDelta::decode(&g.delta(), &REDLINE_PROFILE).unwrap();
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
        // Advance to tick = from_ymd(2024,1,3) so guard matches.
        let target = redline_rules::calendar::from_ymd(2024, 1, 3).0;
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

    #[test]
    fn game_session_map_attack_order_pushes_front_posture_and_survives_snapshot() {
        let mut g = GameSession::new(42);
        assert!(g.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        let p0 = parse(&g.projection());
        assert_eq!(p0["campaign"]["map"]["armies"]["army-RUS-1"]["tag"], "RUS");
        assert_eq!(
            p0["campaign"]["map"]["units"].as_object().unwrap().len(),
            117
        );
        // Attack order for the RUS 1st Army on the RUS–POL front (slot 0).
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "issue_order",
                    "tag": "RUS", "unitIds": ["RUS-1-mbt", "RUS-2-ifv"],
                    "kind": "attack", "x": 1110000, "y": 180000,
                    "targetTag": "POL", "targetCountryId": 10, "frontSlot": 0
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        assert_eq!(ack["result"]["count"], 2);
        assert!(ack["result"]["eta"].as_i64().unwrap() >= 1);
        let p1 = parse(&g.projection());
        assert_eq!(
            p1["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["kind"],
            "attack"
        );
        assert_eq!(
            p1["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["frontSlot"],
            0
        );
        assert_eq!(
            p1["campaign"]["map"]["units"]["RUS-1-mbt"]["status"],
            "moving"
        );
        // A rejected order never enqueues a front-posture command.
        let bad = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "issue_order",
                    "tag": "USA", "unitIds": ["RUS-1-mbt"],
                    "kind": "attack", "x": 1110000, "y": 180000, "frontSlot": 0
                })
                .to_string(),
            ),
        );
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["code"], "order.not_your_unit");
        // Advancing one day applies the real setFrontPosture command through the engine.
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p2 = parse(&g.projection());
        assert_eq!(
            p2["fronts"][0]["posture"], 1,
            "attack order must push the real front posture in the engine world"
        );
        let prog = p2["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["progress"]
            .as_f64()
            .unwrap();
        assert!(prog > 0.0 && prog < 1.0, "order advances on the daily step");
        // Snapshot wrapper carries map forces + orders; a restored session continues identically.
        let bytes = g.snapshot().unwrap();
        let mut g2 = GameSession::restore(&bytes).unwrap();
        let p2b = parse(&g2.projection());
        assert_eq!(
            p2b["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["progress"],
            p2["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["progress"]
        );
        let h1 = parse(&g.advance(1).unwrap());
        let h2 = parse(&g2.advance(1).unwrap());
        assert_eq!(h1["hash"], h2["hash"]);
        let n1 = parse(&g.projection());
        let n2 = parse(&g2.projection());
        assert_eq!(
            n1["campaign"]["map"]["units"]["RUS-1-mbt"]["x"],
            n2["campaign"]["map"]["units"]["RUS-1-mbt"]["x"]
        );
        assert_eq!(
            n1["campaign"]["map"]["units"]["RUS-2-ifv"]["order"]["progress"],
            n2["campaign"]["map"]["units"]["RUS-2-ifv"]["order"]["progress"]
        );
    }

    #[test]
    fn game_session_c3b_appointments_constructions_plans_dispatches_and_snapshot() {
        let mut g = GameSession::new(42);
        assert!(g.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        let p0 = parse(&g.projection());
        assert_eq!(
            p0["campaign"]["appointments"]["USA"]["finance"],
            "USA-finance"
        );
        assert_eq!(
            p0["campaign"]["appointments"]["RUS"]["general"],
            "RUS-general"
        );
        assert_eq!(
            p0["campaign"]["operations"]["op-rus-west-1"]["status"],
            "draft"
        );
        assert_eq!(
            p0["campaign"]["constructionCatalog"]["USA"]
                .as_array()
                .unwrap()
                .len(),
            7
        );
        assert_eq!(
            p0["campaign"]["constructionCatalog"]["USA"][0]["costCents"],
            34_000_000
        );
        // Appoint the US leader as finance minister (same country; changes construction cost).
        let ack = parse(&g.submit(
            r#"{"action":"campaign","op":"appoint_minister","tag":"USA","role":"finance","characterId":"USA-leader"}"#,
        ));
        assert_eq!(ack["ok"], true, "{ack}");
        let p1 = parse(&g.projection());
        assert_eq!(
            p1["campaign"]["appointments"]["USA"]["finance"],
            "USA-leader"
        );
        // USA-leader is a reformer: −4 % cost → 38.4M.
        assert_eq!(
            p1["campaign"]["constructionCatalog"]["USA"][0]["costCents"],
            38_400_000
        );
        // Start a construction: the wasm session enqueues the real AddTreasury deduction.
        let treasury_before = p1["countries"][0]["treasury"].as_i64().unwrap();
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "start_construction",
                    "tag": "USA", "kind": "infrastructure", "x": 630600, "y": 272300,
                    "territorySlot": 0, "countryId": 0
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        let cid = ack["result"]["id"].as_str().unwrap().to_string();
        let cost = ack["result"]["costCents"].as_i64().unwrap();
        assert_eq!(cost, 38_400_000);
        let p2 = parse(&g.projection());
        assert_eq!(p2["campaign"]["constructions"][&cid]["status"], "building");
        assert_eq!(p2["campaign"]["constructions"][&cid]["costCents"], cost);
        // Rejected construction (wrong territory) enqueues no treasury command.
        let bad = parse(&g.submit(
            r#"{"action":"campaign","op":"start_construction","tag":"USA","kind":"factory","x":630600,"y":272300,"territorySlot":2}"#,
        ));
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["code"], "construct.own_territory");
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p3 = parse(&g.projection());
        // Control session with the same seed and no construction: the treasury difference is
        // exactly the construction cost enqueued as AddTreasury.
        let mut ctl = GameSession::new(42);
        assert!(ctl.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        ctl.advance(1).unwrap();
        let ctl_p = parse(&ctl.projection());
        assert_eq!(
            p3["countries"][0]["treasury"].as_i64().unwrap(),
            ctl_p["countries"][0]["treasury"].as_i64().unwrap() - cost,
            "treasury must pay the construction cost ({} → {})",
            treasury_before,
            p3["countries"][0]["treasury"]
        );
        assert_eq!(p3["campaign"]["constructions"][&cid]["status"], "building");
        let prog = p3["campaign"]["constructions"][&cid]["progress"]
            .as_f64()
            .unwrap();
        assert!((0.07..0.08).contains(&prog), "day 1 of 14: {prog}");
        // C3a attack order still pushes real front posture (regression).
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "issue_order",
                    "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "attack",
                    "x": 1110000, "y": 180000, "targetTag": "POL", "frontSlot": 0
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true);
        // Switch player to RUS, draw and activate an offensive plan on the front.
        assert_eq!(
            parse(&g.submit(r#"{"action":"campaign","op":"set_player","tag":"RUS"}"#))["ok"],
            true
        );
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "create_plan",
                    "tag": "RUS", "kind": "offensive",
                    "points": [1100000, 172000, 1104000, 178000, 1108000, 184000],
                    "armyIds": ["army-RUS-1"], "frontSlot": 0
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        let op_id = ack["result"]["id"].as_str().unwrap().to_string();
        let ack = parse(&g.submit(
            &serde_json::json!({"action":"campaign","op":"activate_plan","id":op_id}).to_string(),
        ));
        assert_eq!(ack["ok"], true, "{ack}");
        assert_eq!(ack["result"]["frontSlot"], 0);
        assert_eq!(ack["result"]["posture"], 1);
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p4 = parse(&g.projection());
        assert_eq!(p4["fronts"][0]["posture"], 1);
        assert_eq!(p4["campaign"]["operations"][&op_id]["status"], "active");
        assert!(
            p4["campaign"]["operations"][&op_id]["progress"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert_eq!(
            p4["campaign"]["map"]["units"]["RUS-1-mbt"]["order"]["kind"],
            "attack"
        );
        // Advance to day 6: the dated review dispatch appears for RUS; resolve it.
        g.advance(3).unwrap(); // tick 3..=5
        assert_eq!(parse(&g.header())["tick"], 5);
        g.advance(1).unwrap(); // tick 6
        let p5 = parse(&g.projection());
        assert_eq!(p5["campaign"]["dispatches"][0]["id"], "evt-campaign-RUS-1");
        let ack = parse(&g.submit(
            r#"{"action":"campaign","op":"resolve_dispatch","event":"evt-campaign-RUS-1","choice":"expand"}"#,
        ));
        assert_eq!(ack["ok"], true, "{ack}");
        let p6 = parse(&g.projection());
        assert_eq!(p6["campaign"]["modifiers"]["readinessBonus"], 6);
        assert_eq!(p6["campaign"]["modifiers"]["constructionSpeedBonus"], -4);
        assert_eq!(p6["campaign"]["dispatches"][0]["resolvedChoice"], "expand");
        // Snapshot round-trip carries all C3b state; restored session continues identically.
        let bytes = g.snapshot().unwrap();
        let mut g2 = GameSession::restore(&bytes).unwrap();
        let s6 = parse(&g2.projection());
        for key in [
            "appointments",
            "operations",
            "constructions",
            "dispatches",
            "modifiers",
        ] {
            assert_eq!(
                s6["campaign"][key], p6["campaign"][key],
                "snapshot keeps {key}"
            );
        }
        let h1 = parse(&g.advance(1).unwrap());
        let h2 = parse(&g2.advance(1).unwrap());
        assert_eq!(h1["hash"], h2["hash"]);
        assert_eq!(
            parse(&g.projection())["campaign"]["constructions"][&cid]["progress"],
            parse(&g2.projection())["campaign"]["constructions"][&cid]["progress"]
        );
    }

    /// Setup helper for the readiness-coupling test: configure every RUS formation either
    /// fully equipped or at half of each required category (missing equipment parked in the
    /// reserve stockpile so `auto_fill` can restore it like a real replacement delivery).
    fn configure_rus_readiness(g: &mut GameSession, half: bool) {
        let camp = g.campaign.as_mut().expect("pack loaded");
        let ids: Vec<String> = camp
            .state
            .ledger
            .get("RUS")
            .unwrap()
            .formations
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let req = {
                let f = camp
                    .state
                    .ledger
                    .get("RUS")
                    .unwrap()
                    .formations
                    .get(&id)
                    .unwrap();
                redline_campaign::force::formation_required(&camp.state, &camp.defs, f)
            };
            let mut equipment = std::collections::BTreeMap::new();
            for (cat, n) in &req {
                if *n <= 0 {
                    continue;
                }
                let model = camp
                    .state
                    .ledger
                    .get("RUS")
                    .unwrap()
                    .formations
                    .get(&id)
                    .unwrap()
                    .equipment
                    .get(cat)
                    .and_then(|m| m.keys().next().cloned())
                    .unwrap_or_else(|| {
                        camp.defs
                            .models
                            .values()
                            .find(|m| &m.category == cat)
                            .map(|m| m.id.clone())
                            .expect("model for required category")
                    });
                let (assigned, removed) = if half {
                    let assigned = *n / 2;
                    (assigned, *n - assigned)
                } else {
                    (*n, 0)
                };
                if assigned > 0 {
                    let mut map = std::collections::BTreeMap::new();
                    map.insert(model.clone(), assigned);
                    equipment.insert(cat.clone(), map);
                }
                if removed > 0 {
                    let ledger = camp.state.ledger.get_mut("RUS").unwrap();
                    *ledger.stockpile.entry(model).or_insert(0) += removed;
                }
            }
            let f = camp
                .state
                .ledger
                .get_mut("RUS")
                .unwrap()
                .formations
                .get_mut(&id)
                .unwrap();
            f.equipment = equipment;
            f.supply = 100;
            f.fuel = 100;
            f.training = 100;
        }
    }

    #[test]
    fn game_session_campaign_readiness_couples_to_front_and_recovers_after_delivery() {
        let mut full = GameSession::new(42);
        let mut half = GameSession::new(42);
        assert!(full.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        assert!(half.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        configure_rus_readiness(&mut full, false);
        configure_rus_readiness(&mut half, true);
        let readiness = |g: &GameSession| {
            let c = g.campaign.as_ref().unwrap();
            redline_campaign::force::country_readiness_bps(&c.state, &c.defs, "RUS", 0)
        };
        assert_eq!(readiness(&full), 10_000);
        let half_factor = readiness(&half);
        assert!(
            (7_000..8_000).contains(&half_factor),
            "half-equipped formations → readiness factor {half_factor}"
        );
        // Identical fronts ordered to Push; the half-equipped session resolves the same day.
        for g in [&mut full, &mut half] {
            let ack = parse(&g.submit(
                r#"{"seat":0,"seq":1,"tickGuard":0,"action":"setFrontPosture","front":0,"posture":1}"#,
            ));
            assert_eq!(ack["ok"], true, "{ack}");
        }
        full.advance(1).unwrap();
        half.advance(1).unwrap();
        let pf = parse(&full.projection());
        let ph = parse(&half.projection());
        assert_eq!(pf["countries"][2]["readinessBps"], 10_000);
        assert_eq!(ph["countries"][2]["readinessBps"], half_factor);
        // The fully ready attacker deals more damage: POL defender strength is lower.
        assert!(
            pf["fronts"][0]["strengthB"].as_i64().unwrap()
                < ph["fronts"][0]["strengthB"].as_i64().unwrap(),
            "full readiness must damage the defender more: full {} vs half {}",
            pf["fronts"][0]["strengthB"],
            ph["fronts"][0]["strengthB"]
        );
        // Replacement deliveries: auto-fill every RUS formation from the reserve stockpile.
        let ids: Vec<String> = {
            let c = half.campaign.as_ref().unwrap();
            c.state
                .ledger
                .get("RUS")
                .unwrap()
                .formations
                .keys()
                .cloned()
                .collect()
        };
        for id in &ids {
            let ack = parse(
                &half.submit(
                    &serde_json::json!({
                        "action": "campaign", "op": "auto_fill", "tag": "RUS", "formation": id
                    })
                    .to_string(),
                ),
            );
            assert_eq!(ack["ok"], true, "{ack}");
        }
        assert_eq!(
            readiness(&half),
            10_000,
            "deliveries restore full readiness"
        );
        // Advance one day: the engine readiness factor recovers to 10 000 and the daily damage
        // on the defender returns to the full-readiness rate (progress speeds back up).
        let b_before = ph["fronts"][0]["strengthB"].as_i64().unwrap();
        half.advance(1).unwrap();
        let pb = parse(&half.projection());
        assert_eq!(pb["countries"][2]["readinessBps"], 10_000);
        let recovered_damage = b_before - pb["fronts"][0]["strengthB"].as_i64().unwrap();
        let full_damage = 5_000 - pf["fronts"][0]["strengthB"].as_i64().unwrap();
        assert!(
            recovered_damage >= full_damage,
            "recovered readiness restores damage rate: {recovered_damage} vs {full_damage}"
        );
        // Engine hash stays deterministic across identical coupled runs.
        let mut twin = GameSession::new(42);
        assert!(twin.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        configure_rus_readiness(&mut twin, false);
        assert_eq!(
            parse(&twin.submit(
                r#"{"seat":0,"seq":1,"tickGuard":0,"action":"setFrontPosture","front":0,"posture":1}"#,
            ))["ok"],
            true
        );
        twin.advance(1).unwrap();
        assert_eq!(twin.hash(), full.hash());
    }

    #[test]
    fn game_session_formation_dynamics_training_supply_fuel_and_resupply() {
        let mut g = GameSession::new(42);
        assert!(g.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        let ack = parse(&g.submit(
            r#"{"action":"campaign","op":"create_formation","tag":"USA","template":"template.synthetic.ifv_company"}"#,
        ));
        assert_eq!(ack["ok"], true, "{ack}");
        let fid = ack["result"]["id"].as_str().unwrap().to_string();
        let form = |g: &GameSession| -> Value {
            let p = parse(&g.projection());
            p["campaign"]["countries"]["USA"]["formations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["id"] == fid)
                .cloned()
                .unwrap()
        };
        // New formations start at training 40; resupply cost is 0 while supply/fuel are full.
        let f0 = form(&g);
        assert_eq!(f0["training"], 40);
        assert_eq!(f0["supply"], 100);
        assert_eq!(f0["fuel"], 100);
        assert_eq!(f0["resupplyCostCents"], 0);
        // 7 days: training 40→47; supply converges from 100 toward state supply (−2/day → 86);
        // readiness causes carry the live dynamic values.
        g.advance(7).unwrap();
        let f7 = form(&g);
        assert_eq!(f7["training"], 47);
        assert_eq!(f7["supply"], 86);
        assert_eq!(f7["fuel"], 100);
        let causes = f7["readiness"]["causes"].as_array().unwrap();
        assert!(
            causes
                .iter()
                .any(|c| c["key"] == "supply" && c["value"] == 86),
            "supply cause carries dynamic value: {causes:?}"
        );
        assert!(
            causes
                .iter()
                .any(|c| c["key"] == "training" && c["value"] == 47),
            "training cause carries dynamic value: {causes:?}"
        );
        // A move order drains fuel by 5 points/day while active.
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "issue_order",
                    "tag": "USA", "unitIds": ["USA-1-mbt"], "kind": "move",
                    "x": 700_000, "y": 300_000
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        g.advance(1).unwrap();
        let f8 = form(&g);
        assert_eq!(f8["fuel"], 95);
        let causes8 = f8["readiness"]["causes"].as_array().unwrap();
        assert!(
            causes8
                .iter()
                .any(|c| c["key"] == "fuel" && c["value"] == 95),
            "fuel cause carries dynamic value: {causes8:?}"
        );
        // Resupply buys the missing supply and fuel points from the campaign budget.
        let cost = f8["resupplyCostCents"].as_i64().unwrap();
        assert!(cost > 0);
        let budget_before = parse(&g.projection())["campaign"]["countries"]["USA"]["budgetCents"]
            .as_i64()
            .unwrap();
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "action": "campaign", "op": "resupply_formation",
                    "tag": "USA", "formation": fid
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        assert_eq!(ack["result"]["costCents"], cost);
        let p = parse(&g.projection());
        assert_eq!(
            p["campaign"]["countries"]["USA"]["budgetCents"]
                .as_i64()
                .unwrap(),
            budget_before - cost
        );
        let f9 = form(&g);
        assert_eq!(
            (f9["supply"].as_i64(), f9["fuel"].as_i64()),
            (Some(100), Some(100))
        );
        assert_eq!(f9["resupplyCostCents"], 0);
        let causes9 = f9["readiness"]["causes"].as_array().unwrap();
        assert!(
            causes9
                .iter()
                .all(|c| c["key"] != "supply" && c["key"] != "fuel")
        );

        // Training grounds (engine training level 3, set via the real engine command) speed up
        // training for subsequent formations: 40 → 60 in 5 days at 1 + 3 = 4/day.
        let tick = parse(&g.header())["tick"].as_u64().unwrap();
        let ack = parse(
            &g.submit(
                &serde_json::json!({
                    "seat": 1, "seq": 99, "tickGuard": tick,
                    "action": "setTrainingLevel", "country": 0, "level": 3
                })
                .to_string(),
            ),
        );
        assert_eq!(ack["ok"], true, "{ack}");
        let ack = parse(&g.submit(
            r#"{"action":"campaign","op":"create_formation","tag":"USA","template":"template.synthetic.ifv_company"}"#,
        ));
        let fid2 = ack["result"]["id"].as_str().unwrap().to_string();
        g.advance(5).unwrap();
        let p = parse(&g.projection());
        let f2 = p["campaign"]["countries"]["USA"]["formations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == fid2)
            .unwrap()
            .clone();
        assert_eq!(
            f2["training"], 60,
            "training-ground acceleration from engine facts"
        );
        assert_eq!(p["countries"][0]["trainingLevel"], 3);
    }

    const PACK_JSON: &str = include_str!("../../redline-campaign/tests/fixtures/pack.json");

    #[test]
    fn game_session_campaign_defs_commands_projection_and_snapshot_wrapper() {
        let mut s = GameSession::new(42);
        // Before the pack is loaded the campaign section is empty but the engine still works.
        let p0: serde_json::Value = serde_json::from_str(&s.projection()).unwrap();
        assert_eq!(p0["campaign"]["loaded"], false);
        assert!(s.needs_campaign_defs());
        // Invalid packs are rejected with errors and never enter state.
        let bad = s.load_campaign_defs("{\"manifest\":{\"schema_version\":1,\"start_date\":\"2000-01-01\"},\"files\":[{\"entry\":\"countries/X.yaml\",\"data\":{\"kind\":\"country\",\"id\":\"country.x\",\"tag\":\"xx\"}}]}");
        assert!(bad.contains("\"ok\":false"));
        assert!(s.needs_campaign_defs());
        // Valid pack loads.
        let ok = s.load_campaign_defs(PACK_JSON);
        assert!(ok.contains("\"ok\":true"), "{ok}");
        assert!(!s.needs_campaign_defs());
        // Campaign command: create the synthetic formation and buy 10 BMP-3 with 6+4 deliveries.
        let env = |v: serde_json::Value| v.to_string();
        let r = s.submit(&env(serde_json::json!({"action":"campaign","op":"create_formation","tag":"USA","template":"template.synthetic.ifv_company"})));
        let r: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(r["ok"], true);
        let fid = r["result"]["id"].as_str().unwrap().to_string();
        let r = s.submit(&env(serde_json::json!({
            "action":"campaign","op":"sign_contract","buyer":"USA","offer":"offer.rus.bmp3_surplus","qty":10,"destination":fid,
            "schedule":[{"qty":6,"afterDays":1},{"qty":4,"afterDays":3}]
        })));
        let r: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(r["ok"], true, "{r}");
        let cid = r["result"]["id"].as_str().unwrap().to_string();
        // Invalid command returns a language-neutral code.
        let r: serde_json::Value = serde_json::from_str(&s.submit(&env(serde_json::json!({"action":"campaign","op":"sign_contract","buyer":"USA","offer":"offer.rus.bmp3_surplus","qty":99})))).unwrap();
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "contract.offer_exhausted");

        // Advance one day: engine tick 1 + first shipment of 6 delivered into the campaign.
        let summary: serde_json::Value = serde_json::from_str(&s.advance(1).unwrap()).unwrap();
        assert_eq!(summary["tickAfter"], 1, "summary: {summary}");
        let p1: serde_json::Value = serde_json::from_str(&s.projection()).unwrap();
        assert_eq!(p1["tick"], 1);
        assert_eq!(p1["campaign"]["loaded"], true);
        assert_eq!(p1["campaign"]["today"], "2000-01-02");
        let c1 = &p1["campaign"]["countries"]["USA"]["contracts"][0];
        assert_eq!(c1["id"], cid.as_str());
        assert_eq!(c1["status"], "active");
        assert_eq!(c1["shipments"][0]["status"], "delivered");
        assert_eq!(c1["shipments"][1]["status"], "pending");
        let form = &p1["campaign"]["countries"]["USA"]["formations"][0];
        assert_eq!(form["equipment"]["equipment.ifv"]["equipment.bmp3"], 6);
        // Campaign projection carries no hidden truth fields.
        let text = p1["campaign"].to_string();
        assert!(!text.contains("trueValue") && !text.contains("true_value"));

        // Snapshot wrapper round-trips both engine and campaign; a fresh session continues at day 2.
        let bytes = s.snapshot().unwrap();
        assert_eq!(&bytes[0..4], b"RLC1");
        let mut s2 = GameSession::restore(&bytes).unwrap();
        assert!(!s2.needs_campaign_defs());
        let p2: serde_json::Value = serde_json::from_str(&s2.projection()).unwrap();
        assert_eq!(p2["tick"], 1);
        assert_eq!(
            p2["campaign"]["countries"]["USA"]["contracts"][0]["reservedQty"],
            4
        );
        s2.advance(2).unwrap(); // tick 3 -> remaining 4 delivered
        let p3: serde_json::Value = serde_json::from_str(&s2.projection()).unwrap();
        let c3 = &p3["campaign"]["countries"]["USA"]["contracts"][0];
        assert_eq!(c3["status"], "completed");
        assert_eq!(c3["reservedQty"], 0);
        assert_eq!(c3["sellerReceivedCents"], 10 * 265_000_000i64);
        let form3 = &p3["campaign"]["countries"]["USA"]["formations"][0];
        assert_eq!(form3["equipment"]["equipment.ifv"]["equipment.bmp3"], 10);
        // Coupling: campaign formation readiness feeds the engine front (WAR.READINESS), so the
        // coupled hash differs from a plain session without campaign data; restoring the coupled
        // snapshot reproduces the state hash exactly.
        let mut plain = GameSession::new(42);
        plain.advance(3).unwrap();
        assert_ne!(plain.hash(), s2.hash());
        let twin = GameSession::restore(&s2.snapshot().unwrap()).unwrap();
        assert_eq!(twin.hash(), s2.hash());
        let rp = parse(&twin.projection());
        assert!(
            rp["countries"][2]["readinessBps"].as_i64().unwrap() < 10_000,
            "RUS campaign readiness is projected to the engine country: {}",
            rp["countries"][2]["readinessBps"]
        );

        // Legacy snapshot (plain engine bundle from a session without campaign defs) still restores.
        let legacy = GameSession::new(42).snapshot().unwrap();
        assert_ne!(&legacy[0..4], b"RLC1");
        let mut leg = GameSession::restore(&legacy).unwrap();
        assert!(leg.needs_campaign_defs());
        assert!(leg.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        let pl: serde_json::Value = serde_json::from_str(&leg.projection()).unwrap();
        assert_eq!(pl["campaign"]["loaded"], true);
        assert_eq!(
            pl["campaign"]["countries"]["USA"]["formations"][0]["id"],
            "formation.usa.1st_armored"
        );
    }
    #[test]
    fn game_session_campaign_pending_world_effects_apply_stability_shock() {
        let mut g = GameSession::new(42);
        assert!(g.load_campaign_defs(PACK_JSON).contains("\"ok\":true"));
        let p0 = parse(&g.projection());
        let before = p0["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap()["stabilityBps"]
            .as_i64()
            .unwrap();
        g.campaign
            .as_mut()
            .unwrap()
            .state
            .pending_world_effects
            .push(redline_campaign::state::PendingWorldEffect {
                tag: "USA".into(),
                stability_delta_bps: -500,
            });
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let _ = parse(&g.advance(1).unwrap());
        let p1 = parse(&g.projection());
        let after = p1["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap()["stabilityBps"]
            .as_i64()
            .unwrap();
        // Compare against an identical session without the intelligence shock so natural
        // engine stability changes cancel out.
        let mut control = GameSession::new(42);
        assert!(
            control
                .load_campaign_defs(PACK_JSON)
                .contains("\"ok\":true")
        );
        let _ = control.advance(2).unwrap();
        let pc = parse(&control.projection());
        let control_after = pc["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap()["stabilityBps"]
            .as_i64()
            .unwrap();
        assert_eq!(
            after,
            control_after - 500,
            "pending intelligence world effects apply real engine stability changes"
        );
        let _ = before;
    }
    #[test]
    fn game_session_economic_policy_commands_apply_and_reject_out_of_range() {
        let mut g = GameSession::new(42);
        let p0 = parse(&g.projection());
        let usa0 = p0["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap();
        assert!(usa0["interestRateBps"].as_i64().is_some());
        assert!(usa0["corruptionBps"].as_i64().is_some());
        for (seq, body) in [
            (
                1,
                r#"{"seat":0,"seq":1,"tickGuard":0,"action":"setTaxRates","country":0,"corpBps":2400,"popBps":2600}"#,
            ),
            (
                2,
                r#"{"seat":0,"seq":2,"tickGuard":0,"action":"setPolicyRate","country":0,"rateBps":750}"#,
            ),
            (
                3,
                r#"{"seat":0,"seq":3,"tickGuard":0,"action":"setSpendingEnvelope","country":0,"spendBps":10500}"#,
            ),
        ] {
            let ack = parse(&g.submit(body));
            assert_eq!(ack["ok"], true, "seq {seq}: {ack}");
        }
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["rejected"].as_array().unwrap().len(), 0);
        let p1 = parse(&g.projection());
        let usa1 = p1["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap();
        assert_eq!(usa1["taxCorpBps"], 2400);
        assert_eq!(usa1["taxPopBps"], 2600);
        assert_eq!(usa1["policyRateBps"], 750);
        assert_eq!(usa1["spendEnvelopeBps"], 10500);
        // Out-of-range policy is rejected at the next tick boundary without corrupting state.
        let bad = parse(&g.submit(
            r#"{"seat":0,"seq":4,"tickGuard":1,"action":"setTaxRates","country":0,"corpBps":7000,"popBps":2600}"#,
        ));
        assert_eq!(bad["ok"], true);
        let summary2 = parse(&g.advance(1).unwrap());
        assert_eq!(summary2["rejected"].as_array().unwrap().len(), 1);
        let p2 = parse(&g.projection());
        let usa2 = p2["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap();
        assert_eq!(usa2["taxCorpBps"], 2400);
    }

    #[test]
    fn game_session_later_year_start_aligns_world_calendar_and_snapshot() {
        let mut pack: serde_json::Value = serde_json::from_str(PACK_JSON).unwrap();
        pack["start_date"] = serde_json::Value::String("2004-01-01".into());
        let pack2004 = pack.to_string();
        let mut g = GameSession::new_at(42, 1461);
        let loaded = g.load_campaign_defs(&pack2004);
        assert!(loaded.contains("\"ok\":true"), "{loaded}");
        let p0 = parse(&g.projection());
        assert_eq!(p0["tick"], 1461);
        assert_eq!(p0["campaign"]["today"], "2004-01-01");
        assert_eq!(p0["campaign"]["startDate"], "2004-01-01");
        assert_eq!(p0["campaign"]["latestHistoricalDate"], "2004-12-31");
        let usa = p0["campaign"]["catalog"]["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap();
        assert_eq!(usa["government"]["leader"], "USA-leader-2004");
        assert_eq!(usa["startDate"], "2004-01-01");
        let summary = parse(&g.advance(1).unwrap());
        assert_eq!(summary["tickAfter"], 1462);
        let p1 = parse(&g.projection());
        assert_eq!(p1["campaign"]["today"], "2004-01-02");
        let bytes = g.snapshot().unwrap();
        let restored = GameSession::restore(&bytes).unwrap();
        let pr = parse(&restored.projection());
        assert_eq!(pr["tick"], 1462);
        assert_eq!(pr["campaign"]["today"], "2004-01-02");
        assert_eq!(pr["campaign"]["startDate"], "2004-01-01");
        assert_eq!(pr["campaign"]["latestHistoricalDate"], "2004-12-31");
        let usa_r = pr["campaign"]["catalog"]["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "USA")
            .unwrap();
        assert_eq!(usa_r["government"]["leader"], "USA-leader-2004");
        // Default constructor stays on the 2000 baseline.
        let old = GameSession::new(42);
        assert_eq!(parse(&old.projection())["tick"], 0);
    }
}
