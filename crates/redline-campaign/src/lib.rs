//! Redline campaign systems — authoritative, simulation-owned campaign state.
//!
//! Boundaries (see docs/architecture-campaign.md):
//!  • This crate owns all rules and mutable state for force structure (reusable templates and
//!    deployed formations), equipment stockpiles and readiness, the equipment market (offers,
//!    contracts, escrow, shipments, embargoes), equipment designers and production lines,
//!    research, intelligence agencies/reports and events/decisions.
//!  • It is deterministic and integer-only: no floats, no wall clock, no HashMap iteration.
//!  • It never touches Dzygar engine crates directly; the wasm session feeds it definitions and
//!    read-only world facts, and persists its state inside the sealed snapshot bundle.
//!  • Projections expose only public information: report estimates carry confidence and age, and
//!    hidden true values are never serialised. AI decisions live here and use the same commands
//!    as the player, so an AI-only run is a plain native test.

pub mod ai;
pub mod appointments;
pub mod constructions;
pub mod defs;
pub mod design;
pub mod dispatches;
pub mod engine;
pub mod events;
pub mod force;
pub mod intel;
pub mod mapforces;
pub mod market;
pub mod paths;
pub mod plans;
pub mod politics;
pub mod projection;
pub mod state;
pub mod strategic;

use defs::Definitions;
use state::CampaignState;

/// Language-neutral command/validation error (code + optional detail).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdError {
    pub code: String,
    pub detail: String,
}

impl CmdError {
    pub fn new(code: &str, detail: &str) -> CmdError {
        CmdError {
            code: code.to_string(),
            detail: detail.to_string(),
        }
    }
}

impl std::fmt::Display for CmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.detail.is_empty() {
            write!(f, "{}", self.code)
        } else {
            write!(f, "{}: {}", self.code, self.detail)
        }
    }
}

impl std::error::Error for CmdError {}

/// Validated definitions plus authoritative state.
#[derive(Clone, Debug)]
pub struct Campaign {
    pub defs: Definitions,
    pub state: CampaignState,
    /// Original pack JSON (manifest + files) kept so snapshots are self-contained.
    pub pack_json: String,
}

impl Campaign {
    pub fn from_pack_json(pack_json: &str, seed: u64, tick: i64) -> Result<Campaign, Vec<String>> {
        let defs = Definitions::from_pack_json(pack_json)?;
        let mut state = CampaignState::from_defs(&defs, seed);
        state.last_tick = tick;
        Ok(Campaign {
            defs,
            state,
            pack_json: pack_json.to_string(),
        })
    }

    /// Restore from the two snapshot sections (pack JSON + state JSON).
    pub fn from_snapshot(pack_json: &str, state_json: &str) -> Result<Campaign, String> {
        let defs = Definitions::from_pack_json(pack_json).map_err(|e| e.join("; "))?;
        let mut state: CampaignState =
            serde_json::from_str(state_json).map_err(|e| format!("campaign state: {e}"))?;
        if state.version == 0 || state.version > state::STATE_VERSION {
            return Err(format!(
                "campaign state version {} is not supported (expected up to {})",
                state.version,
                state::STATE_VERSION
            ));
        }
        // Migration C3a/C3b: v1 states predate Rust-owned map forces; v1/v2 states predate the
        // Rust-owned plans, construction queue, dispatches and appointments. Attach the
        // deterministic defaults and bump to the current version.
        if state.version < 3 {
            if state.version == 1 {
                state.map = mapforces::default_map_forces(&defs);
            }
            state.appointments = appointments::default_appointments(&defs);
            state.operations = plans::default_operations();
            state.constructions = Default::default();
            state.dispatches = Default::default();
            state.modifiers = Default::default();
            state.version = 3;
        }
        // Migration C4 (#4): v3 states clamp formation training/supply/fuel into 0..=100 and
        // continue with time-based dynamics from the stored values.
        if state.version == 3 {
            crate::force::migrate_v4(&mut state);
            state.version = state::STATE_VERSION;
        }
        // Migration for pre-#19 saves: initialise the strategic baseline when the additive
        // strategic slice is absent (new saves always carry at least the per-country maps).
        crate::state::StrategicState::ensure_started(&mut state, &defs);
        Ok(Campaign {
            defs,
            state,
            pack_json: pack_json.to_string(),
        })
    }

    pub fn state_json(&self) -> String {
        serde_json::to_string(&self.state).unwrap_or_else(|_| "{}".into())
    }

    /// Apply one command JSON object `{ "op": "...", ...args }` at the campaign's current tick.
    pub fn apply_json(&mut self, value: &serde_json::Value) -> Result<serde_json::Value, CmdError> {
        self.apply_json_with_facts(value, None)
    }

    /// Apply one command with read-only world facts (engine treasury etc.) available to rules.
    pub fn apply_json_with_facts(
        &mut self,
        value: &serde_json::Value,
        facts: Option<&intel::WorldFacts>,
    ) -> Result<serde_json::Value, CmdError> {
        let op = value
            .get("op")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CmdError::new("reject.bad_args", "op"))?;
        let tick = self.state.last_tick;
        engine::dispatch_value_with_facts(&mut self.state, &self.defs, op, value, tick, facts)
    }

    /// Fresh public projection as JSON text.
    pub fn projection_value(&self, ai_player_tag: Option<&str>) -> serde_json::Value {
        projection::campaign_projection(self, ai_player_tag)
    }
}
