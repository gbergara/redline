//! Authoritative campaign state: plain data, serde-serialisable for the snapshot wrapper,
//! deterministic (BTreeMap ordering, integer arithmetic, no clock, no floats, no RNG outside
//! keyed hashes).

pub use crate::CmdError;
use crate::defs::{ComponentDef, Definitions, EquipmentPolicy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STATE_VERSION: u32 = 4;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRevision {
    pub rev: i64,
    pub label: String,
    pub created_tick: i64,
    pub components: Vec<ComponentDef>,
    pub equipment_policy: EquipmentPolicy,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRec {
    pub id: String,
    pub name_key: Option<String>,
    pub custom_name: Option<String>,
    pub available_from: String,
    pub tags: Vec<String>,
    pub equipment_policy: EquipmentPolicy,
    pub revisions: Vec<TemplateRevision>,
    pub active_rev: i64,
    pub retired: bool,
    pub created_by: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormationRec {
    pub id: String,
    pub name_key: Option<String>,
    pub custom_name: Option<String>,
    pub tag: String,
    pub template_id: String,
    pub template_rev: i64,
    /// category -> model -> assigned quantity
    pub equipment: BTreeMap<String, BTreeMap<String, i64>>,
    pub training: i64,
    pub supply: i64,
    pub fuel: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DesignStats {
    pub stats: BTreeMap<String, i64>,
    pub cost_cents: i64,
    pub build_days: i64,
    pub upkeep_cents_per_day: i64,
    pub total_weight: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DesignRec {
    pub id: String,
    pub tag: String,
    pub designer_id: String,
    pub platform_id: String,
    pub category: String,
    pub modules: BTreeMap<String, String>,
    pub rev: i64,
    pub label: String,
    pub base_design_id: Option<String>,
    pub stats: DesignStats,
    pub status: String,
    pub created_tick: i64,
    pub exportable: bool,
    pub produced: i64,
}

fn default_line_efficiency_bps() -> i64 {
    10_000
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineRec {
    pub id: String,
    pub tag: String,
    pub design_id: String,
    pub units_per_week: i64,
    pub active: bool,
    pub started_tick: i64,
    pub produced: i64,
    pub paid_cents: i64,
    /// Production efficiency in basis points (0..=10_000). New lines start low and ramp up
    /// each weekly batch; legacy lines without the field load at full efficiency.
    #[serde(default = "default_line_efficiency_bps")]
    pub efficiency_bps: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShipmentRec {
    pub index: i64,
    pub qty: i64,
    pub due_tick: i64,
    pub status: String,
    pub delivered_tick: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContractRec {
    pub id: String,
    pub offer_id: String,
    pub seller_tag: String,
    pub buyer_tag: String,
    pub model_id: String,
    pub category: String,
    pub qty: i64,
    pub unit_price_cents: i64,
    pub total_cents: i64,
    pub paid_cents: i64,
    pub refunded_cents: i64,
    pub seller_received_cents: i64,
    pub reserved_qty: i64,
    pub shipments: Vec<ShipmentRec>,
    pub status: String,
    pub created_tick: i64,
    pub destination_formation_id: Option<String>,
    /// True when the contract is a design-export licence/build (no seller stock reservation or
    /// return; delivery builds the revision's model in the buyer's reserve).
    #[serde(default)]
    pub design_export: bool,
    /// Great-circle/design-map route distance in projected km (issue #14).
    #[serde(default)]
    pub distance_km: i64,
    /// Distance-derived route days added to the default lead time (issue #14).
    #[serde(default)]
    pub route_days: i64,
    /// Days the contract waited for a free transport slot before shipping (issue #14).
    #[serde(default)]
    pub transport_delay_days: i64,
    /// First tick at which this contract holds a transport slot (issue #14).
    #[serde(default)]
    pub transport_start_tick: i64,
    /// Convoy interception risk in basis points at the latest daily sync (issue #14).
    #[serde(default)]
    pub risk_bps: i64,
    /// Whether the buyer paid shipping insurance for this contract (issue #14).
    #[serde(default)]
    pub insured: bool,
    /// Non-refundable insurance premium paid at signing in cents (issue #14).
    #[serde(default)]
    pub insurance_cents: i64,
    /// Units lost to convoy interception (issue #14).
    #[serde(default)]
    pub lost_qty: i64,
    /// Value in cents of units lost to convoy interception (issue #14).
    #[serde(default)]
    pub lost_value_cents: i64,
}

/// Last observed public world climate used by the equipment market (issue #14): belligerent
/// pairs, arms-sanction pairs, theatre naval pool and country/world tension. Read-only facts
/// derived from the engine world; never hidden truth.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MarketClimate {
    #[serde(default)]
    pub at_war: Vec<(String, String)>,
    #[serde(default)]
    pub sanctioned: Vec<(String, String)>,
    #[serde(default)]
    pub naval_pool_bps: BTreeMap<String, i64>,
    #[serde(default)]
    pub tension_bps: BTreeMap<String, i64>,
    #[serde(default)]
    pub world_tension_bps: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IntelAgent {
    pub id: String,
    pub code: String,
    pub skill: i64,
    pub status: String,
    pub mission_id: Option<String>,
    /// A turned compromised agent: lower exposure and higher success on future missions.
    #[serde(default)]
    pub double_agent: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IntelMission {
    pub id: String,
    pub mission_id: String,
    pub agent_id: String,
    pub target_tag: String,
    pub start_tick: i64,
    pub end_tick: i64,
    pub status: String,
    pub exposure_bps: i64,
    pub outcome: Option<String>,
    pub report_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IntelReport {
    pub id: String,
    pub target_tag: String,
    pub domain: String,
    pub tick: i64,
    pub low: i64,
    pub high: i64,
    pub confidence: i64,
    pub unit: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgencyState {
    pub id: String,
    pub tag: String,
    pub funding_level: i64,
    pub security: i64,
    pub agents: Vec<IntelAgent>,
    pub networks: BTreeMap<String, i64>,
    pub missions: Vec<IntelMission>,
    pub reports: Vec<IntelReport>,
    pub seq: i64,
    /// Agency upgrade level (0..=3), funded with budget and campaign days.
    #[serde(default)]
    pub upgrade_level: i64,
    /// Tick when the current upgrade completes; None when idle.
    #[serde(default)]
    pub upgrade_ends_tick: Option<i64>,
    /// Placed moles per target country (0..=3): persistent network bonus on that target and
    /// discoverable by the target's counterintelligence sweeps.
    #[serde(default)]
    pub moles: BTreeMap<String, i64>,
}

/// Campaign effect applied to the engine world on the next tick boundary (drained by the wasm
/// `GameSession`; native tests can inspect the queued effect directly).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingWorldEffect {
    pub tag: String,
    #[serde(default)]
    pub stability_delta_bps: i64,
}

/// Progress of one national path: current step (in progress), completed step ids and timestamps.
/// A started path with no current step and no completed tick is awaiting a branch/continue choice.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PathProgress {
    #[serde(default)]
    pub path_id: String,
    #[serde(default)]
    pub started_tick: Option<i64>,
    #[serde(default)]
    pub current_step: Option<String>,
    #[serde(default)]
    pub step_started_tick: Option<i64>,
    #[serde(default)]
    pub completed_steps: Vec<String>,
    #[serde(default)]
    pub completed_tick: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ElectionRec {
    pub tick: i64,
    pub approval_bps: i64,
    pub outcome: String,
    pub stability_delta_bps: i64,
}

/// Per-country approval and election tracking. Approval is a campaign-level projected
/// mechanic driven by engine stability/war support and campaign events; election dates come
/// from the historical 2000 government term-end dates.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PoliticsRec {
    pub approval_bps: i64,
    pub next_election_tick: i64,
    #[serde(default)]
    pub last_election_tick: Option<i64>,
    #[serde(default)]
    pub last_election_outcome: Option<String>,
    #[serde(default)]
    pub last_election_approval_bps: Option<i64>,
    #[serde(default)]
    pub last_rally_tick: Option<i64>,
    #[serde(default)]
    pub elections: Vec<ElectionRec>,
}

fn default_funding_level() -> i64 {
    1
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResearchRec {
    /// Legacy/UI mirror of the first active slot (kept in sync by the research helpers).
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub progress: BTreeMap<String, i64>,
    /// Active research queue, at most the country's research slots (1–3).
    #[serde(default)]
    pub slots: Vec<String>,
    /// Fractional day credit in basis points per tech (10 000 bps = one full day).
    #[serde(default)]
    pub credit_bps: BTreeMap<String, i64>,
    /// Funding level: 0 low (-25% speed), 1 standard, 2 boosted (+25%, daily budget cost).
    #[serde(default = "default_funding_level")]
    pub funding_level: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModifierRec {
    pub key: String,
    pub value: i64,
    pub until_tick: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CountryLedger {
    pub tag: String,
    pub budget_cents: i64,
    pub income_per_day: i64,
    pub stockpile: BTreeMap<String, i64>,
    pub formations: BTreeMap<String, FormationRec>,
    pub formation_seq: i64,
    pub techs: Vec<String>,
    pub designers: Vec<String>,
    pub agency_id: Option<String>,
    pub embargoes: Vec<String>,
    pub flags: Vec<String>,
    pub modifiers: Vec<ModifierRec>,
    pub research: ResearchRec,
    pub decisions_used: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub tick: i64,
    pub tag: Option<String>,
    pub key: String,
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
}

/// National campaign modifiers granted by resolved illustrated dispatches.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CampaignModifiers {
    #[serde(default)]
    pub readiness_bonus: i64,
    #[serde(default)]
    pub construction_speed_bonus: i64,
    #[serde(default)]
    pub diplomacy_bonus: i64,
    #[serde(default)]
    pub influence_bonus: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StrategicOrder {
    pub id: String,
    pub tag: String,
    /// `"missile"` or `"air_defence"`.
    pub kind: String,
    pub item_id: String,
    pub qty: i64,
    pub started_tick: i64,
    pub due_tick: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SatelliteLaunch {
    pub id: String,
    pub tag: String,
    pub program_id: String,
    pub started_tick: i64,
    pub due_tick: i64,
    /// `"active"` while in orbit transit, `"done"` once the satellite is online.
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StrikeRec {
    pub id: String,
    pub tick: i64,
    pub attacker: String,
    pub target: String,
    pub weapon_id: String,
    pub qty: i64,
    pub intercepted: i64,
    pub hits: i64,
    pub interception_bps: i64,
    pub damage_bps: i64,
    pub stability_delta_bps: i64,
}

/// Simulation-owned strategic layer (issue #19): air-defence batteries, conventional missile
/// inventory/production orders, recon satellites and recent strikes. All maps are keyed by
/// country tag and item id; serde defaults keep older `RLC1` saves loadable.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StrategicState {
    #[serde(default)]
    pub air_defence: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub missiles: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub satellites: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub orders: BTreeMap<String, StrategicOrder>,
    #[serde(default)]
    pub launches: BTreeMap<String, SatelliteLaunch>,
    #[serde(default)]
    pub strikes: Vec<StrikeRec>,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub last_launch_tick: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CampaignState {
    pub version: u32,
    pub seed: u64,
    pub last_tick: i64,
    pub seq: u64,
    pub ledger: BTreeMap<String, CountryLedger>,
    pub templates: BTreeMap<String, TemplateRec>,
    pub designs: BTreeMap<String, DesignRec>,
    pub lines: BTreeMap<String, LineRec>,
    pub contracts: BTreeMap<String, ContractRec>,
    /// Runtime offers created by AI sellers listing their surplus (static offers live in the pack).
    #[serde(default)]
    pub dynamic_offers: BTreeMap<String, crate::defs::OfferDef>,
    /// Runtime design-export offers listed by countries for a specific buyer (issue #8).
    #[serde(default)]
    pub design_offers: BTreeMap<String, crate::defs::OfferDef>,
    pub intel: BTreeMap<String, AgencyState>,
    pub events_resolved: BTreeMap<String, String>,
    pub log: Vec<LogEntry>,
    /// Map forces: playable powers' armies, unit counters and map orders (migration C3a).
    #[serde(default)]
    pub map: crate::mapforces::MapForcesState,
    /// Cabinet appointments per country: role -> character id (migration C3b).
    #[serde(default)]
    pub appointments: BTreeMap<String, crate::appointments::AppointmentRec>,
    /// Operational plans drawn on the map (migration C3b).
    #[serde(default)]
    pub operations: BTreeMap<String, crate::plans::OperationRec>,
    /// Map construction queue (migration C3b).
    #[serde(default)]
    pub constructions: BTreeMap<String, crate::constructions::ConstructionRec>,
    /// Illustrated dispatch archive: campaign dispatches and simulated-news events (C3b).
    #[serde(default)]
    pub dispatches: crate::dispatches::DispatchState,
    /// National modifiers from resolved dispatches (C3b).
    #[serde(default)]
    pub modifiers: CampaignModifiers,
    /// Intel effects queued for the engine world on the next tick (stability shocks).
    #[serde(default)]
    pub pending_world_effects: Vec<PendingWorldEffect>,
    /// Approval and election tracking per country tag (projected campaign politics).
    #[serde(default)]
    pub politics: BTreeMap<String, PoliticsRec>,
    /// Last observed public world climate for market routes, capacity and risk (issue #14).
    #[serde(default)]
    pub market_climate: MarketClimate,
    /// National path progress keyed by path id (issue #15); additive (old saves load empty).
    #[serde(default)]
    pub paths: BTreeMap<String, PathProgress>,
    /// Conventional missiles, layered air defence, satellite launches and strikes (issue #19).
    #[serde(default)]
    pub strategic: StrategicState,
}

impl CampaignState {
    /// Deterministic initial state built from the pack definitions for `seed`.
    pub fn from_defs(defs: &Definitions, seed: u64) -> CampaignState {
        let mut st = CampaignState {
            version: STATE_VERSION,
            seed,
            map: crate::mapforces::default_map_forces(defs),
            appointments: crate::appointments::default_appointments(defs),
            operations: crate::plans::default_operations(),
            strategic: crate::state::StrategicState::from_defs(defs),
            ..Default::default()
        };
        for t in defs.templates.values() {
            let rev = TemplateRevision {
                rev: 1,
                label: "r1".into(),
                created_tick: 0,
                components: t.components.clone(),
                equipment_policy: t.equipment_policy.clone(),
            };
            st.templates.insert(
                t.id.clone(),
                TemplateRec {
                    id: t.id.clone(),
                    name_key: Some(t.name_key.clone()),
                    custom_name: None,
                    available_from: t.available_from.clone(),
                    tags: t.tags.clone(),
                    equipment_policy: t.equipment_policy.clone(),
                    revisions: vec![rev],
                    active_rev: 1,
                    retired: false,
                    created_by: None,
                },
            );
        }
        for c in defs.countries.values() {
            let mut formations = BTreeMap::new();
            for f in &c.formations {
                let rec = FormationRec {
                    id: f.id.clone(),
                    name_key: Some(f.name_key.clone()),
                    custom_name: None,
                    tag: c.tag.clone(),
                    template_id: f.template.clone(),
                    template_rev: 1,
                    equipment: f.equipment.clone(),
                    training: f.training.unwrap_or(100),
                    supply: f.supply.unwrap_or(100),
                    fuel: f.fuel.unwrap_or(100),
                };
                formations.insert(rec.id.clone(), rec);
            }
            let ledger = CountryLedger {
                tag: c.tag.clone(),
                budget_cents: c.start.budget_cents,
                income_per_day: c.start.budget_income_cents_per_day,
                stockpile: c.inventory.stockpile.clone(),
                formations,
                formation_seq: 0,
                techs: c.military.techs.clone(),
                designers: c.designers.clone(),
                agency_id: c.agency.clone(),
                embargoes: Vec::new(),
                flags: Vec::new(),
                modifiers: Vec::new(),
                research: ResearchRec {
                    current: None,
                    progress: BTreeMap::new(),
                    slots: Vec::new(),
                    credit_bps: BTreeMap::new(),
                    funding_level: 1,
                },
                decisions_used: BTreeMap::new(),
            };
            st.ledger.insert(c.tag.clone(), ledger);
            let next_election_tick = c
                .government
                .term_end
                .as_deref()
                .and_then(|d| crate::defs::tick_at_date(defs, d))
                .unwrap_or(1_460);
            st.politics.insert(
                c.tag.clone(),
                PoliticsRec {
                    approval_bps: 5_000,
                    next_election_tick,
                    ..PoliticsRec::default()
                },
            );
            if let Some(aid) = &c.agency {
                st.intel.insert(
                    aid.clone(),
                    AgencyState {
                        id: aid.clone(),
                        tag: c.tag.clone(),
                        funding_level: 1,
                        security: 20,
                        ..Default::default()
                    },
                );
            }
        }
        st
    }

    pub fn push_log(&mut self, tick: i64, tag: Option<&str>, key: &str, vars: &[(&str, String)]) {
        let mut map = BTreeMap::new();
        for (k, v) in vars {
            map.insert((*k).to_string(), v.clone());
        }
        self.log.push(LogEntry {
            tick,
            tag: tag.map(|s| s.to_string()),
            key: key.to_string(),
            vars: map,
        });
        if self.log.len() > 200 {
            let drop = self.log.len() - 200;
            self.log.drain(0..drop);
        }
    }
}

/// Integer helpers shared by the campaign modules.
#[inline]
pub fn div_round(num: i64, den: i64) -> i64 {
    if den == 0 {
        return 0;
    }
    let neg = (num < 0) != (den < 0);
    let n = num.unsigned_abs() as i128;
    let d = den.unsigned_abs() as i128;
    let q = (n * 2 + d) / (2 * d);
    let q = q as i64;
    if neg { -q } else { q }
}

#[inline]
pub fn apply_bps(value: i64, bps: i64) -> i64 {
    div_round(value.saturating_mul(bps), 10_000)
}

#[inline]
pub fn clamp_i64(v: i64, lo: i64, hi: i64) -> i64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// FNV-1a 32-bit hash over integer parts; deterministic roll in basis points 0..=9999.
pub fn roll_bps(parts: &[i64]) -> i64 {
    let mut h: u32 = 2_166_136_261;
    for p in parts {
        let v = *p;
        for b in v.to_le_bytes() {
            h ^= u32::from(b);
            h = h.wrapping_mul(16_777_619);
        }
        h ^= 0xff;
        h = h.wrapping_mul(16_777_619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(2_246_822_507);
    h ^= h >> 13;
    i64::from(h % 10_000)
}

/// Stable hash of a small text key (used to derive agent skill/rolls from ids).
pub fn roll_text(text: &str, salt: i64) -> i64 {
    let mut h: u32 = 2_166_136_261;
    for b in text.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16_777_619);
    }
    for b in salt.to_le_bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(2_246_822_507);
    h ^= h >> 13;
    i64::from(h % 10_000)
}
