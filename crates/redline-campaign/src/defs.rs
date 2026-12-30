//! Campaign data definitions: typed views over the YAML pack converted to JSON by the worker
//! loader, plus structural validation (duplicate ids, broken references, impossible dates,
//! negative quantities, incompatible modules, offers exceeding stock).
//!
//! The pack is data, never code: editing YAML and reloading changes the game without a Rust
//! change. Runtime validation mirrors `web/scripts/campaign/validate.mjs`; the Rust engine rejects
//! an invalid pack at load time so an invalid definition can never enter authoritative state.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const PACK_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    #[serde(default)]
    pub pack_id: String,
    #[serde(default)]
    pub title_key: String,
    #[serde(default)]
    pub start_date: String,
    #[serde(default)]
    pub latest_historical_date: String,
    #[serde(default)]
    pub projection_policy: String,
    #[serde(default)]
    pub load_order: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AirDefenceDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub range_km: i64,
    #[serde(default)]
    pub interception_bps: i64,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub build_days: i64,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct MissileDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub summary_key: String,
    #[serde(default)]
    pub range_km: i64,
    #[serde(default)]
    pub damage_bps: i64,
    #[serde(default)]
    pub evasion_bps: i64,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub build_days: i64,
    #[serde(default)]
    pub launch_window_days: i64,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SatelliteDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub summary_key: String,
    #[serde(default)]
    pub launch_cost_cents: i64,
    #[serde(default)]
    pub launch_days: i64,
    #[serde(default)]
    pub recon_bonus_bps: i64,
    #[serde(default)]
    pub network_bonus_bps: i64,
    #[serde(default)]
    pub visibility_bonus_bps: i64,
    #[serde(default)]
    pub max_active: i64,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StrategicCountryDef {
    #[serde(default)]
    pub air_defence: BTreeMap<String, i64>,
    #[serde(default)]
    pub missiles: BTreeMap<String, i64>,
    #[serde(default)]
    pub satellites: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StrategicFile {
    #[serde(default)]
    pub air_defence: Vec<AirDefenceDef>,
    #[serde(default)]
    pub missiles: Vec<MissileDef>,
    #[serde(default)]
    pub satellites: Vec<SatelliteDef>,
    #[serde(default)]
    pub countries: BTreeMap<String, StrategicCountryDef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CategoryDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub branch: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EquipmentDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    pub category: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub introduced: String,
    #[serde(default)]
    pub requires_tech: Option<String>,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub build_days: i64,
    #[serde(default)]
    pub upkeep_cents_per_day: i64,
    #[serde(default)]
    pub fuel_litres_per_day: i64,
    #[serde(default)]
    pub crew: i64,
    #[serde(default)]
    pub stats: BTreeMap<String, i64>,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SourceRef {
    #[serde(default)]
    pub r#ref: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TechDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub summary_key: String,
    #[serde(default = "default_tech_year")]
    pub year: i64,
    #[serde(default)]
    pub days: i64,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    #[serde(default)]
    pub effects: TechEffects,
}

fn default_tech_year() -> i64 {
    2000
}

fn default_research_slots() -> i64 {
    1
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TechEffects {
    #[serde(default)]
    pub unlocks: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ModuleDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    pub slot: String,
    #[serde(default = "one")]
    pub weight: i64,
    #[serde(default)]
    pub available_from: String,
    #[serde(default)]
    pub requires_tech: Option<String>,
    #[serde(default)]
    pub effects: BTreeMap<String, i64>,
    #[serde(skip)]
    pub category: String,
}

fn one() -> i64 {
    1
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PlatformDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    pub base_model: String,
    #[serde(default = "six")]
    pub max_weight: i64,
    #[serde(default)]
    pub base_stats: BTreeMap<String, i64>,
    #[serde(default)]
    pub slots: Vec<String>,
    #[serde(default)]
    pub allowed_modules: Vec<String>,
    #[serde(skip)]
    pub designer_id: String,
    #[serde(skip)]
    pub category: String,
}

fn six() -> i64 {
    6
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DesignerDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub requires_tech: Option<String>,
    #[serde(default = "one")]
    pub capacity: i64,
    #[serde(default)]
    pub platforms: Vec<PlatformDef>,
    #[serde(skip)]
    pub category: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DesignerCategoryDef {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub category_name_key: String,
    #[serde(default)]
    pub slots: Vec<String>,
    #[serde(default)]
    pub modules: Vec<ModuleDef>,
    #[serde(default)]
    pub designers: Vec<DesignerDef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EquipCount {
    pub category: String,
    #[serde(default)]
    pub count: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct UnitTypeDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub requires_tech: Option<String>,
    #[serde(default)]
    pub personnel: i64,
    #[serde(default)]
    pub equipment: Vec<EquipCount>,
    #[serde(default)]
    pub fuel_litres_per_day: i64,
    #[serde(default)]
    pub supply_tons_per_day: i64,
    #[serde(default)]
    pub training_days: i64,
    #[serde(default)]
    pub base_cost_cents: i64,
    #[serde(default)]
    pub mobility: Mobility,
    #[serde(default)]
    pub combat: Combat,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Mobility {
    #[serde(default)]
    pub speed_kmh: i64,
    #[serde(default)]
    pub mode: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Combat {
    #[serde(default)]
    pub attack: i64,
    #[serde(default)]
    pub defense: i64,
    #[serde(default)]
    pub breakthrough: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct ComponentDef {
    pub r#type: String,
    #[serde(default)]
    pub count: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct EquipmentPolicy {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub allow_older_models: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TemplateDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub available_from: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub components: Vec<ComponentDef>,
    #[serde(default)]
    pub equipment_policy: EquipmentPolicy,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct ExportPolicy {
    #[serde(default)]
    pub embargoed_to: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct OfferDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub seller: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub quantity: i64,
    #[serde(default)]
    pub condition: String,
    #[serde(default)]
    pub unit_price_cents: i64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub available_from: String,
    #[serde(default)]
    pub export: ExportPolicy,
    #[serde(default)]
    pub lead_days: i64,
    #[serde(default)]
    pub lot_size: i64,
    #[serde(default)]
    pub lot_interval_days: i64,
    /// Runtime design-export offers target a design revision owned by `seller`; absent for
    /// YAML equipment offers and AI surplus equipment offers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_id: Option<String>,
    /// Optional buyer country tag; design-export offers are normally listed for one country.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_tag: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct FundingLevelDef {
    #[serde(default)]
    pub level: i64,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub daily_cost_cents: i64,
    #[serde(default)]
    pub success_bonus_bps: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct MissionDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub description_key: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub duration_days: i64,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub exposure_bps: i64,
    #[serde(default)]
    pub skill: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AgencyDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub country: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EventEffectDef {
    #[serde(default)]
    pub r#type: String,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub days: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EventChoiceDef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label_key: String,
    #[serde(default)]
    pub effects: Vec<EventEffectDef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EventConditionDef {
    #[serde(default)]
    pub r#type: String,
    #[serde(default)]
    pub value_cents: Option<i64>,
    #[serde(default)]
    pub designer: Option<String>,
    #[serde(default)]
    pub tech: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EventTriggerDef {
    #[serde(default)]
    pub date_from: String,
    #[serde(default)]
    pub date_to: String,
    #[serde(default)]
    pub countries: Vec<String>,
    #[serde(default)]
    pub flags_absent: Vec<String>,
    /// Flags set by resolved events/decisions or national paths that must all be present.
    #[serde(default)]
    pub flags_required: Vec<String>,
    #[serde(default)]
    pub conditions: Vec<EventConditionDef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EventDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub body_key: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub once: bool,
    #[serde(default)]
    pub trigger: EventTriggerDef,
    #[serde(default)]
    pub choices: Vec<EventChoiceDef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DecisionDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub description_key: String,
    #[serde(default)]
    pub countries: Vec<String>,
    #[serde(default)]
    pub available_from: String,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub cooldown_days: i64,
    #[serde(default)]
    pub effects: Vec<EventEffectDef>,
}

fn default_ai_weight() -> i64 {
    100
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PathPrereqDef {
    #[serde(default)]
    pub techs: Vec<String>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub flags_absent: Vec<String>,
    #[serde(default)]
    pub budget_cents: Option<i64>,
    #[serde(default)]
    pub available_from: Option<String>,
    #[serde(default)]
    pub date_to: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PathStepDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub duration_days: i64,
    #[serde(default)]
    pub cost_cents: i64,
    #[serde(default)]
    pub prerequisites: PathPrereqDef,
    #[serde(default)]
    pub next: Vec<String>,
    #[serde(default)]
    pub effects: Vec<EventEffectDef>,
    #[serde(default = "default_ai_weight")]
    pub weight: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PathDef {
    pub id: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub steps: Vec<PathStepDef>,
    #[serde(default = "default_ai_weight")]
    pub ai_weight: i64,
    #[serde(default)]
    pub source: SourceRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CountryStart {
    #[serde(default)]
    pub population: i64,
    #[serde(default)]
    pub gdp_musd: i64,
    #[serde(default)]
    pub budget_cents: i64,
    #[serde(default)]
    pub budget_income_cents_per_day: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GovernmentDef {
    #[serde(default)]
    pub leader: String,
    #[serde(default)]
    pub party_key: Option<String>,
    #[serde(default)]
    pub ideology_key: Option<String>,
    #[serde(default)]
    pub term_end: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct MilitaryDef {
    #[serde(default)]
    pub doctrine_key: Option<String>,
    #[serde(default)]
    pub reserve_personnel: i64,
    #[serde(default)]
    pub techs: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct InventoryDef {
    #[serde(default)]
    pub stockpile: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CountryFormationDef {
    pub id: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub equipment: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub training: Option<i64>,
    #[serde(default)]
    pub supply: Option<i64>,
    #[serde(default)]
    pub fuel: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RegionDef {
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub type_key: String,
    #[serde(default)]
    pub population: i64,
    #[serde(default)]
    pub gdp_share_bps: i64,
    #[serde(default)]
    pub industry: Vec<String>,
    #[serde(default)]
    pub energy: Vec<String>,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub agriculture: Vec<String>,
    #[serde(default)]
    pub ports: i64,
    #[serde(default)]
    pub airports: i64,
    #[serde(default)]
    pub rail_km: i64,
    #[serde(default)]
    pub supply_hubs: i64,
    #[serde(default)]
    pub army_bases: i64,
    #[serde(default)]
    pub air_bases: i64,
    #[serde(default)]
    pub naval_bases: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PartyDef {
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub ideology_key: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CountryDef {
    pub id: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub start_date: String,
    #[serde(default = "default_research_slots")]
    pub research_slots: i64,
    #[serde(default)]
    pub data_status: BTreeMap<String, String>,
    #[serde(default)]
    pub indicators: BTreeMap<String, i64>,
    #[serde(default)]
    pub parties: Vec<PartyDef>,
    #[serde(default)]
    pub regions: Vec<RegionDef>,
    #[serde(default)]
    pub start: CountryStart,
    #[serde(default)]
    pub government: GovernmentDef,
    #[serde(default)]
    pub military: MilitaryDef,
    #[serde(default)]
    pub designers: Vec<String>,
    #[serde(default)]
    pub agency: Option<String>,
    #[serde(default)]
    pub inventory: InventoryDef,
    #[serde(default)]
    pub formations: Vec<CountryFormationDef>,
    #[serde(default)]
    pub sources: Vec<SourceRef>,
}

/// Lightweight character record supplied alongside the campaign pack by the roster
/// (`roster.json` + world leaders): id, country, cabinet role and traits. The campaign engine
/// uses traits for deterministic commander effects (movement speed; appointments in C3b). It is
/// optional data — packs without it fall back to untraited defaults.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CharacterDef {
    pub id: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub traits: Vec<String>,
}

/// One selectable scenario start (base start or a dated overlay effective date).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct StartInfo {
    pub date: String,
    pub latest_historical_date: String,
}

/// Dated overlay file: applied only when selected as the latest overlay <= the requested start.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct OverlayDef {
    #[serde(default)]
    pub effective_from: String,
    #[serde(default)]
    pub latest_historical_date: String,
    #[serde(default)]
    pub sources: Vec<SourceRef>,
    #[serde(default)]
    pub countries: BTreeMap<String, Value>,
    #[serde(default)]
    pub offers: Vec<Value>,
    #[serde(default)]
    pub events: Vec<Value>,
    #[serde(default)]
    pub decisions: Vec<Value>,
    #[serde(default)]
    pub techs: Vec<Value>,
}

/// Complete, validated campaign pack.
#[derive(Clone, Debug, Default)]
pub struct Definitions {
    pub manifest: Manifest,
    /// Effective scenario start date (base manifest date or requested overlay date).
    pub start_date: String,
    /// Effective latest sourced historical date for the selected start.
    pub latest_historical_date: String,
    /// All selectable historical starts declared by the pack (base + overlays).
    pub supported_starts: Vec<StartInfo>,
    pub categories: BTreeMap<String, CategoryDef>,
    pub models: BTreeMap<String, EquipmentDef>,
    pub techs: BTreeMap<String, TechDef>,
    pub modules: BTreeMap<String, ModuleDef>,
    pub platforms: BTreeMap<String, PlatformDef>,
    pub designers: BTreeMap<String, DesignerDef>,
    pub unit_types: BTreeMap<String, UnitTypeDef>,
    pub templates: BTreeMap<String, TemplateDef>,
    pub offers: BTreeMap<String, OfferDef>,
    pub agencies: BTreeMap<String, AgencyDef>,
    pub missions: BTreeMap<String, MissionDef>,
    pub funding: Vec<FundingLevelDef>,
    pub events: BTreeMap<String, EventDef>,
    pub decisions: BTreeMap<String, DecisionDef>,
    pub paths: BTreeMap<String, PathDef>,
    pub air_defence: BTreeMap<String, AirDefenceDef>,
    pub missiles: BTreeMap<String, MissileDef>,
    pub satellites: BTreeMap<String, SatelliteDef>,
    pub strategic_countries: BTreeMap<String, StrategicCountryDef>,
    pub countries: BTreeMap<String, CountryDef>,
    /// Roster characters (not part of the YAML pack files; carried in the pack JSON envelope).
    pub characters: BTreeMap<String, CharacterDef>,
}

fn parse_definitions(
    files: &[Value],
    manifest: &Manifest,
    characters: &BTreeMap<String, CharacterDef>,
) -> Result<Definitions, Vec<String>> {
    let mut defs = Definitions {
        manifest: manifest.clone(),
        characters: characters.clone(),
        ..Default::default()
    };
    let mut errors = Vec::new();
    if defs.manifest.schema_version != PACK_SCHEMA_VERSION {
        errors.push(format!(
            "manifest: schema_version must be {PACK_SCHEMA_VERSION}"
        ));
    }
    if !is_date(&defs.manifest.start_date) {
        errors.push("manifest: start_date must be YYYY-MM-DD".into());
    }
    // Pass 1: collect
    for f in files {
        let entry = f
            .get("entry")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let data = f.get("data").cloned().unwrap_or(Value::Null);
        let kind = data.get("kind").and_then(Value::as_str).unwrap_or("");
        let parse_to = |errors: &mut Vec<String>, what: &str, v: Value| -> Option<Value> {
            if v.is_null() {
                errors.push(format!("{entry}: missing {what}"));
                None
            } else {
                Some(v)
            }
        };
        match kind {
            "equipment_categories" => {
                if let Some(arr) = parse_to(
                    &mut errors,
                    "categories",
                    data.get("categories").cloned().unwrap_or(Value::Null),
                ) {
                    for item in arr.as_array().cloned().unwrap_or_default() {
                        match serde_json::from_value::<CategoryDef>(item) {
                            Ok(c) => {
                                if defs.categories.contains_key(&c.id) {
                                    errors.push(format!("{entry}: duplicate id \"{}\"", c.id));
                                } else {
                                    defs.categories.insert(c.id.clone(), c);
                                }
                            }
                            Err(e) => errors.push(format!("{entry}: bad category: {e}")),
                        }
                    }
                }
            }
            "equipment_models" => {
                if let Some(arr) = parse_to(
                    &mut errors,
                    "models",
                    data.get("models").cloned().unwrap_or(Value::Null),
                ) {
                    for item in arr.as_array().cloned().unwrap_or_default() {
                        match serde_json::from_value::<EquipmentDef>(item) {
                            Ok(m) => {
                                if defs.models.insert(m.id.clone(), m).is_some() {
                                    errors.push(format!("{entry}: duplicate id in models"));
                                }
                            }
                            Err(e) => errors.push(format!("{entry}: bad equipment model: {e}")),
                        }
                    }
                }
            }
            "techs" => {
                for item in data
                    .get("techs")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<TechDef>(item) {
                        Ok(t) => {
                            if defs.techs.insert(t.id.clone(), t).is_some() {
                                errors.push(format!("{entry}: duplicate tech id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad tech: {e}")),
                    }
                }
            }
            "designer_category" => match serde_json::from_value::<DesignerCategoryDef>(data) {
                Ok(dc) => {
                    let category = dc.category.clone();
                    for mut m in dc.modules {
                        m.category = category.clone();
                        if defs.modules.insert(m.id.clone(), m).is_some() {
                            errors.push(format!("{entry}: duplicate module id"));
                        }
                    }
                    for mut d in dc.designers {
                        d.category = category.clone();
                        for mut p in d.platforms.drain(..) {
                            p.designer_id = d.id.clone();
                            p.category = category.clone();
                            if defs.platforms.insert(p.id.clone(), p).is_some() {
                                errors.push(format!("{entry}: duplicate platform id"));
                            }
                        }
                        if defs.designers.insert(d.id.clone(), d).is_some() {
                            errors.push(format!("{entry}: duplicate designer id"));
                        }
                    }
                }
                Err(e) => errors.push(format!("{entry}: bad designer category: {e}")),
            },
            "unit_types" => {
                for item in data
                    .get("unit_types")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<UnitTypeDef>(item) {
                        Ok(u) => {
                            if defs.unit_types.insert(u.id.clone(), u).is_some() {
                                errors.push(format!("{entry}: duplicate unit type id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad unit type: {e}")),
                    }
                }
            }
            "templates" => {
                for item in data
                    .get("templates")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<TemplateDef>(item) {
                        Ok(t) => {
                            if defs.templates.insert(t.id.clone(), t).is_some() {
                                errors.push(format!("{entry}: duplicate template id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad template: {e}")),
                    }
                }
            }
            "market" => {
                for item in data
                    .get("offers")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<OfferDef>(item) {
                        Ok(o) => {
                            if defs.offers.insert(o.id.clone(), o).is_some() {
                                errors.push(format!("{entry}: duplicate offer id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad offer: {e}")),
                    }
                }
            }
            "intelligence" => {
                match serde_json::from_value::<Vec<FundingLevelDef>>(
                    data.get("funding_levels").cloned().unwrap_or(Value::Null),
                ) {
                    Ok(mut fl) => {
                        fl.sort_by_key(|f| f.level);
                        defs.funding = fl;
                    }
                    Err(e) => errors.push(format!("{entry}: bad funding_levels: {e}")),
                }
                for item in data
                    .get("missions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<MissionDef>(item) {
                        Ok(m) => {
                            if defs.missions.insert(m.id.clone(), m).is_some() {
                                errors.push(format!("{entry}: duplicate mission id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad mission: {e}")),
                    }
                }
                for item in data
                    .get("agencies")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<AgencyDef>(item) {
                        Ok(a) => {
                            if defs.agencies.insert(a.id.clone(), a).is_some() {
                                errors.push(format!("{entry}: duplicate agency id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad agency: {e}")),
                    }
                }
            }
            "events" => {
                for item in data
                    .get("events")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<EventDef>(item) {
                        Ok(e) => {
                            if defs.events.insert(e.id.clone(), e).is_some() {
                                errors.push(format!("{entry}: duplicate event id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad event: {e}")),
                    }
                }
            }
            "decisions" => {
                for item in data
                    .get("decisions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<DecisionDef>(item) {
                        Ok(d) => {
                            if defs.decisions.insert(d.id.clone(), d).is_some() {
                                errors.push(format!("{entry}: duplicate decision id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad decision: {e}")),
                    }
                }
            }
            "paths" => {
                for item in data
                    .get("paths")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    match serde_json::from_value::<PathDef>(item) {
                        Ok(p) => {
                            if defs.paths.insert(p.id.clone(), p).is_some() {
                                errors.push(format!("{entry}: duplicate path id"));
                            }
                        }
                        Err(e) => errors.push(format!("{entry}: bad path: {e}")),
                    }
                }
            }
            "country" => match serde_json::from_value::<CountryDef>(data) {
                Ok(c) => {
                    if defs.countries.insert(c.tag.clone(), c).is_some() {
                        errors.push(format!("{entry}: duplicate country tag"));
                    }
                }
                Err(e) => errors.push(format!("{entry}: bad country: {e}")),
            },
            "strategic" => match serde_json::from_value::<StrategicFile>(data) {
                Ok(sf) => {
                    for ad in sf.air_defence {
                        if defs.air_defence.insert(ad.id.clone(), ad).is_some() {
                            errors.push(format!("{entry}: duplicate air defence id"));
                        }
                    }
                    for m in sf.missiles {
                        if defs.missiles.insert(m.id.clone(), m).is_some() {
                            errors.push(format!("{entry}: duplicate missile id"));
                        }
                    }
                    for sat in sf.satellites {
                        if defs.satellites.insert(sat.id.clone(), sat).is_some() {
                            errors.push(format!("{entry}: duplicate satellite id"));
                        }
                    }
                    for (tag, force) in sf.countries {
                        if defs
                            .strategic_countries
                            .insert(tag.clone(), force)
                            .is_some()
                        {
                            errors.push(format!("{entry}: duplicate strategic country {tag}"));
                        }
                    }
                }
                Err(e) => errors.push(format!("{entry}: bad strategic file: {e}")),
            },
            other => errors.push(format!("{entry}: unknown kind \"{other}\"")),
        }
    }
    // Pass 2: validate references, dates and quantities
    defs.validate(&mut errors);
    if errors.is_empty() {
        Ok(defs)
    } else {
        Err(errors)
    }
}

impl Definitions {
    /// Parse the pack JSON produced by the worker's YAML loader:
    /// `{ "manifest": {...}, "files": [ { "entry": "equipment/ground.yaml", "data": {...} }, ... ] }`.
    pub fn from_pack_json(text: &str) -> Result<Definitions, Vec<String>> {
        let root: Value =
            serde_json::from_str(text).map_err(|e| vec![format!("campaign pack JSON: {e}")])?;
        let manifest: Manifest =
            serde_json::from_value(root.get("manifest").cloned().unwrap_or(Value::Null))
                .map_err(|e| vec![format!("manifest: {e}")])?;
        let raw_files = root
            .get("files")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let base_start = manifest.start_date.clone();
        let base_latest = manifest.latest_historical_date.clone();
        let selected_start = root
            .get("start_date")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| base_start.clone());
        let mut characters: BTreeMap<String, CharacterDef> = BTreeMap::new();
        if let Some(arr) = root.get("characters").and_then(Value::as_array) {
            for item in arr {
                if let Ok(c) = serde_json::from_value::<CharacterDef>(item.clone()) {
                    if !c.id.is_empty() {
                        characters.insert(c.id.clone(), c);
                    }
                }
            }
        }
        let mut errors = Vec::new();
        if manifest.schema_version != PACK_SCHEMA_VERSION {
            errors.push(format!(
                "manifest: schema_version must be {PACK_SCHEMA_VERSION}"
            ));
        }
        if !is_date(&base_start) {
            errors.push("manifest: start_date must be YYYY-MM-DD".into());
        }
        if !is_date(&base_latest) {
            errors.push("manifest: latest_historical_date must be YYYY-MM-DD".into());
        }
        if !is_date(&selected_start) {
            errors.push("pack start_date must be YYYY-MM-DD".into());
        } else if is_date(&base_start) && selected_start.as_str() < base_start.as_str() {
            errors.push(format!(
                "pack start_date {selected_start} is before the base start_date {base_start}"
            ));
        }
        let mut files: Vec<Value> = Vec::new();
        let mut overlays: Vec<(String, OverlayDef)> = Vec::new();
        for f in raw_files {
            let entry = f
                .get("entry")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string();
            let data = f.get("data").cloned().unwrap_or(Value::Null);
            let kind = data.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "overlay" {
                match serde_json::from_value::<OverlayDef>(data) {
                    Ok(o) => overlays.push((entry, o)),
                    Err(e) => errors.push(format!("{entry}: bad overlay: {e}")),
                }
            } else {
                files.push(f);
            }
        }
        let mut overlay_dates = BTreeSet::new();
        for (entry, o) in &overlays {
            if !is_date(&o.effective_from) {
                errors.push(format!("{entry}: effective_from must be YYYY-MM-DD"));
            } else if is_date(&base_start) && o.effective_from.as_str() < base_start.as_str() {
                errors.push(format!(
                    "{entry}: effective_from {} is before the base start_date {base_start}",
                    o.effective_from
                ));
            }
            if !overlay_dates.insert(o.effective_from.clone()) {
                errors.push(format!(
                    "{entry}: duplicate overlay effective_from {}",
                    o.effective_from
                ));
            }
            if !is_date(&o.latest_historical_date) {
                errors.push(format!(
                    "{entry}: latest_historical_date must be YYYY-MM-DD"
                ));
            } else if is_date(&o.effective_from)
                && o.latest_historical_date.as_str() < o.effective_from.as_str()
            {
                errors.push(format!(
                    "{entry}: latest_historical_date {} is before effective_from {}",
                    o.latest_historical_date, o.effective_from
                ));
            }
        }
        let mut supported: Vec<StartInfo> = vec![StartInfo {
            date: base_start.clone(),
            latest_historical_date: base_latest.clone(),
        }];
        for (_, o) in &overlays {
            if is_date(&o.effective_from) {
                supported.push(StartInfo {
                    date: o.effective_from.clone(),
                    latest_historical_date: o.latest_historical_date.clone(),
                });
            }
        }
        supported.sort_by(|a, b| a.date.cmp(&b.date));
        supported.dedup_by(|a, b| a.date == b.date);
        let selected_overlay_entry = if is_date(&selected_start)
            && is_date(&base_start)
            && selected_start.as_str() >= base_start.as_str()
        {
            overlays
                .iter()
                .filter(|(_, o)| {
                    is_date(&o.effective_from)
                        && o.effective_from.as_str() <= selected_start.as_str()
                })
                .max_by(|a, b| a.1.effective_from.cmp(&b.1.effective_from))
                .map(|(entry, _)| entry.clone())
        } else {
            None
        };

        // Parse the base pack once, then validate/apply every overlay against it so an invalid
        // unselected overlay is rejected too (matching the JS validator).
        let base_result = parse_definitions(&files, &manifest, &characters);
        if let Err(e) = &base_result {
            errors.extend(e.clone());
        }
        let mut selected_defs: Option<Definitions> = None;
        for (entry, o) in &overlays {
            let mut merged_files = files.clone();
            let mut merge_errors = Vec::new();
            apply_overlay(&mut merged_files, entry, o, &mut merge_errors);
            for f in &mut merged_files {
                if let Some(data) = f.get_mut("data") {
                    if data.get("kind").and_then(Value::as_str) == Some("country") {
                        if let Some(obj) = data.as_object_mut() {
                            obj.insert(
                                "start_date".into(),
                                Value::String(o.effective_from.clone()),
                            );
                        }
                    }
                }
            }
            let mut errs = merge_errors;
            match parse_definitions(&merged_files, &manifest, &characters) {
                Ok(mut d) => {
                    if selected_overlay_entry.as_deref() == Some(entry.as_str()) {
                        d.start_date = selected_start.clone();
                        d.latest_historical_date = o.latest_historical_date.clone();
                        d.supported_starts = supported.clone();
                        for c in d.countries.values_mut() {
                            c.start_date = selected_start.clone();
                        }
                        selected_defs = Some(d);
                    }
                }
                Err(e) => {
                    for err in e {
                        errs.push(if err.starts_with(entry.as_str()) {
                            err
                        } else {
                            format!("{entry}: {err}")
                        });
                    }
                }
            }
            errors.extend(errs);
        }
        if errors.is_empty() {
            if let Some(d) = selected_defs {
                return Ok(d);
            }
            if let Ok(mut d) = base_result {
                d.start_date = selected_start.clone();
                d.latest_historical_date = base_latest;
                d.supported_starts = supported;
                for c in d.countries.values_mut() {
                    c.start_date = selected_start.clone();
                }
                return Ok(d);
            }
        }
        Err(errors)
    }

    fn validate(&self, errors: &mut Vec<String>) {
        let tags: BTreeSet<&String> = self.countries.keys().collect();
        for c in self.categories.values() {
            if !is_date_or_empty(&c.branch) && c.branch.is_empty() {
                errors.push(format!("{}: missing branch", c.id));
            }
        }
        for m in self.models.values() {
            if !self.categories.contains_key(&m.category) {
                errors.push(format!(
                    "{}: category references unknown {}",
                    m.id, m.category
                ));
            }
            if !is_date(&m.introduced) {
                errors.push(format!(
                    "{}: introduced \"{}\" is not a valid date",
                    m.id, m.introduced
                ));
            }
            if m.cost_cents < 0
                || m.build_days < 1
                || m.upkeep_cents_per_day < 0
                || m.fuel_litres_per_day < 0
            {
                errors.push(format!("{}: negative cost or invalid build_days", m.id));
            }
            if !matches!(
                m.source.status.as_str(),
                "verified" | "estimated" | "disputed" | "projected" | "example"
            ) {
                errors.push(format!(
                    "{}: source.status \"{}\" is not valid",
                    m.id, m.source.status
                ));
            }
            if let Some(t) = &m.requires_tech {
                if !self.techs.contains_key(t) {
                    errors.push(format!(
                        "{}: requires_tech references unknown tech {}",
                        m.id, t
                    ));
                }
            }
        }
        for t in self.techs.values() {
            if t.days < 1 || t.days > 365 {
                errors.push(format!("{}: days must be 1..365", t.id));
            }
            if !(1900..=2200).contains(&t.year) {
                errors.push(format!("{}: year must be 1900..2200", t.id));
            }
            for p in &t.prerequisites {
                if !self.techs.contains_key(p) {
                    errors.push(format!(
                        "{}: prerequisite references unknown tech {}",
                        t.id, p
                    ));
                }
            }
        }
        for dc in self.techs.values() {
            for u in &dc.effects.unlocks {
                if !self.designers.contains_key(u)
                    && !self.modules.contains_key(u)
                    && !self.models.contains_key(u)
                    && !self.unit_types.contains_key(u)
                {
                    errors.push(format!(
                        "{}: effects.unlocks references unknown id {}",
                        dc.id, u
                    ));
                }
            }
        }
        for m in self.modules.values() {
            if m.weight < 1 || m.weight > 4 {
                errors.push(format!("{}: weight must be 1..4", m.id));
            }
            if !is_date(&m.available_from) {
                errors.push(format!(
                    "{}: available_from \"{}\" is not a valid date",
                    m.id, m.available_from
                ));
            }
            if let Some(t) = &m.requires_tech {
                if !self.techs.contains_key(t) {
                    errors.push(format!(
                        "{}: requires_tech references unknown tech {}",
                        m.id, t
                    ));
                }
            }
            let allowed = stat_keys(&m.category);
            for k in m.effects.keys() {
                if !allowed.contains(&k.as_str())
                    && !matches!(k.as_str(), "cost_pct" | "upkeep_pct" | "build_pct")
                {
                    errors.push(format!(
                        "{}: effect \"{}\" is not valid for {}",
                        m.id, k, m.category
                    ));
                }
            }
        }
        for p in self.platforms.values() {
            match self.models.get(&p.base_model) {
                None => errors.push(format!(
                    "{}: base_model references unknown equipment {}",
                    p.id, p.base_model
                )),
                Some(m) if m.category != p.category => errors.push(format!(
                    "{}: base_model {} is {}, expected {}",
                    p.id, p.base_model, m.category, p.category
                )),
                _ => {}
            }
            if p.max_weight < 1 {
                errors.push(format!("{}: max_weight must be positive", p.id));
            }
            for mid in &p.allowed_modules {
                match self.modules.get(mid) {
                    None => errors.push(format!(
                        "{}: allowed_modules references unknown module {}",
                        p.id, mid
                    )),
                    Some(m) => {
                        if m.category != p.category {
                            errors.push(format!(
                                "{}: incompatible module \"{}\" ({}) for {} platform",
                                p.id, mid, m.category, p.category
                            ));
                        } else if !p.slots.contains(&m.slot) {
                            errors.push(format!(
                                "{}: module \"{}\" slot \"{}\" is not on this platform",
                                p.id, mid, m.slot
                            ));
                        }
                    }
                }
            }
        }
        for d in self.designers.values() {
            if !tags.contains(&d.country) {
                errors.push(format!(
                    "{}: country \"{}\" has no country file",
                    d.id, d.country
                ));
            }
            if let Some(t) = &d.requires_tech {
                if !self.techs.contains_key(t) {
                    errors.push(format!(
                        "{}: requires_tech references unknown tech {}",
                        d.id, t
                    ));
                }
            }
            if d.capacity < 1 {
                errors.push(format!("{}: capacity must be positive", d.id));
            }
        }
        for u in self.unit_types.values() {
            if let Some(t) = &u.requires_tech {
                if !self.techs.contains_key(t) {
                    errors.push(format!(
                        "{}: requires_tech references unknown tech {}",
                        u.id, t
                    ));
                }
            }
            if u.personnel < 0
                || u.fuel_litres_per_day < 0
                || u.supply_tons_per_day < 0
                || u.training_days < 0
                || u.base_cost_cents < 0
                || u.mobility.speed_kmh <= 0
            {
                errors.push(format!("{}: negative quantity or invalid mobility", u.id));
            }
            for e in &u.equipment {
                if !self.categories.contains_key(&e.category) {
                    errors.push(format!(
                        "{}: equipment category references unknown {}",
                        u.id, e.category
                    ));
                }
                if e.count <= 0 {
                    errors.push(format!(
                        "{}: equipment count for {} must be positive",
                        u.id, e.category
                    ));
                }
            }
        }
        for t in self.templates.values() {
            if !is_date(&t.available_from) {
                errors.push(format!(
                    "{}: available_from \"{}\" is not a valid date",
                    t.id, t.available_from
                ));
            }
            if t.components.is_empty() {
                errors.push(format!("{}: components must not be empty", t.id));
            }
            let mut required = BTreeSet::new();
            for c in &t.components {
                match self.unit_types.get(&c.r#type) {
                    None => errors.push(format!(
                        "{}: component references unknown unit type \"{}\"",
                        t.id, c.r#type
                    )),
                    Some(ut) => {
                        if c.count <= 0 {
                            errors.push(format!(
                                "{}: component {} count must be positive",
                                t.id, c.r#type
                            ));
                        }
                        for e in &ut.equipment {
                            required.insert(e.category.clone());
                        }
                    }
                }
            }
            if !self.categories.contains_key(&t.equipment_policy.category) {
                errors.push(format!(
                    "{}: equipment_policy.category references unknown {}",
                    t.id, t.equipment_policy.category
                ));
            } else if !required.is_empty() && !required.contains(&t.equipment_policy.category) {
                errors.push(format!(
                    "{}: equipment_policy.category \"{}\" is not required by any component",
                    t.id, t.equipment_policy.category
                ));
            }
        }
        for o in self.offers.values() {
            if !tags.contains(&o.seller) {
                errors.push(format!(
                    "{}: seller \"{}\" has no country file",
                    o.id, o.seller
                ));
            }
            match self.models.get(&o.model) {
                None => errors.push(format!(
                    "{}: model references unknown equipment {}",
                    o.id, o.model
                )),
                Some(m) if m.origin != o.seller => errors.push(format!(
                    "{}: seller {} does not operate {}",
                    o.id, o.seller, o.model
                )),
                _ => {}
            }
            if o.quantity <= 0
                || o.unit_price_cents <= 0
                || o.lead_days < 1
                || o.lot_size < 1
                || o.lot_size > o.quantity
                || o.lot_interval_days < 0
            {
                errors.push(format!(
                    "{}: invalid quantity, price, lead_days or lot size",
                    o.id
                ));
            }
            if !is_date(&o.available_from) {
                errors.push(format!(
                    "{}: available_from \"{}\" is not a valid date",
                    o.id, o.available_from
                ));
            }
            for t in &o.export.embargoed_to {
                if !tags.contains(t) {
                    errors.push(format!(
                        "{}: export.embargoed_to references unknown country {}",
                        o.id, t
                    ));
                }
            }
            if let Some(seller) = self.countries.get(&o.seller) {
                let on_hand = seller
                    .inventory
                    .stockpile
                    .get(&o.model)
                    .copied()
                    .unwrap_or(0);
                if on_hand < o.quantity {
                    errors.push(format!(
                        "{}: seller {} holds {} × {} in stockpile but the offer promises {}",
                        o.id, o.seller, on_hand, o.model, o.quantity
                    ));
                }
            }
        }
        for m in self.missions.values() {
            if !matches!(
                m.domain.as_str(),
                "economy"
                    | "military"
                    | "diplomacy"
                    | "network"
                    | "counterintel"
                    | "infiltration"
                    | "sabotage"
                    | "propaganda"
                    | "passive"
            ) {
                errors.push(format!(
                    "{}: unknown intelligence domain \"{}\"",
                    m.id, m.domain
                ));
            }
            if m.duration_days < 0 || m.cost_cents < 0 || m.exposure_bps < 0 || m.skill < 0 {
                errors.push(format!("{}: negative intelligence mission quantity", m.id));
            }
        }
        for a in self.agencies.values() {
            if !tags.contains(&a.country) {
                errors.push(format!(
                    "{}: country \"{}\" has no country file",
                    a.id, a.country
                ));
            }
        }
        for e in self.events.values() {
            if !is_date(&e.trigger.date_from) || !is_date(&e.trigger.date_to) {
                errors.push(format!("{}: trigger dates must be valid YYYY-MM-DD", e.id));
            } else if e.trigger.date_to < e.trigger.date_from {
                errors.push(format!(
                    "{}: trigger.date_to is before date_from (impossible date window)",
                    e.id
                ));
            }
            if e.trigger.countries.is_empty() {
                errors.push(format!("{}: trigger.countries must not be empty", e.id));
            }
            for t in &e.trigger.countries {
                if !tags.contains(t) {
                    errors.push(format!(
                        "{}: trigger country \"{}\" has no country file",
                        e.id, t
                    ));
                }
            }
            if e.choices.is_empty() {
                errors.push(format!("{}: choices must not be empty", e.id));
            }
            for ch in &e.choices {
                self.validate_effects(&e.id, &ch.effects, errors);
            }
        }
        for d in self.decisions.values() {
            for tag in &d.countries {
                if !self.countries.contains_key(tag) {
                    errors.push(format!(
                        "{}: countries references unknown tag {}",
                        d.id, tag
                    ));
                }
            }
            if !is_date(&d.available_from) {
                errors.push(format!("{}: available_from is not a valid date", d.id));
            }
            if d.cost_cents < 0 || d.cooldown_days < 0 {
                errors.push(format!("{}: negative cost or cooldown", d.id));
            }
            self.validate_effects(&d.id, &d.effects, errors);
        }
        for p in self.paths.values() {
            if !self.countries.contains_key(&p.country) {
                errors.push(format!(
                    "{}: country references unknown tag {}",
                    p.id, p.country
                ));
            }
            if p.name_key.is_empty() {
                errors.push(format!("{}: missing name_key", p.id));
            }
            if p.ai_weight < 0 {
                errors.push(format!("{}: ai_weight must be non-negative", p.id));
            }
            if p.steps.is_empty() {
                errors.push(format!("{}: steps must not be empty", p.id));
                continue;
            }
            let mut ids: BTreeSet<&str> = BTreeSet::new();
            for st in &p.steps {
                if !ids.insert(st.id.as_str()) {
                    errors.push(format!("{}: duplicate step id {}", p.id, st.id));
                }
                if !(1..=365).contains(&st.duration_days) {
                    errors.push(format!(
                        "{}: step {} duration_days must be 1..=365",
                        p.id, st.id
                    ));
                }
                if st.cost_cents < 0 {
                    errors.push(format!(
                        "{}: step {} cost_cents must be non-negative",
                        p.id, st.id
                    ));
                }
                if st.prerequisites.budget_cents.unwrap_or(0) < 0 {
                    errors.push(format!(
                        "{}: step {} prerequisites.budget_cents must be non-negative",
                        p.id, st.id
                    ));
                }
                if st.weight < 0 {
                    errors.push(format!(
                        "{}: step {} weight must be non-negative",
                        p.id, st.id
                    ));
                }
                for t in &st.prerequisites.techs {
                    if !self.techs.contains_key(t) {
                        errors.push(format!(
                            "{}: step {} prereq tech references unknown tech {}",
                            p.id, st.id, t
                        ));
                    }
                }
                if let Some(from) = &st.prerequisites.available_from {
                    if !is_date(from) {
                        errors.push(format!(
                            "{}: step {} available_from is not a valid date",
                            p.id, st.id
                        ));
                    }
                }
                if let Some(to) = &st.prerequisites.date_to {
                    if !is_date(to) {
                        errors.push(format!(
                            "{}: step {} date_to is not a valid date",
                            p.id, st.id
                        ));
                    }
                    if let Some(from) = &st.prerequisites.available_from {
                        if is_date(from) && to.as_str() < from.as_str() {
                            errors.push(format!(
                                "{}: step {} date_to is before available_from",
                                p.id, st.id
                            ));
                        }
                    }
                }
                self.validate_effects(&format!("{}[{}]", p.id, st.id), &st.effects, errors);
            }
            for st in &p.steps {
                for next in &st.next {
                    if !ids.contains(next.as_str()) {
                        errors.push(format!(
                            "{}: step {} next references unknown step {}",
                            p.id, st.id, next
                        ));
                    }
                }
            }
            // Every step must be reachable from the first step.
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            let mut stack: Vec<&str> = vec![p.steps[0].id.as_str()];
            while let Some(id) = stack.pop() {
                if !seen.insert(id) {
                    continue;
                }
                if let Some(st) = p.steps.iter().find(|x| x.id == id) {
                    for next in &st.next {
                        if ids.contains(next.as_str()) {
                            stack.push(next.as_str());
                        }
                    }
                }
            }
            if seen.len() != p.steps.len() {
                errors.push(format!("{}: unreachable path steps", p.id));
            }
            let mut visiting = BTreeSet::new();
            let mut done = BTreeSet::new();
            if p.steps
                .iter()
                .any(|st| path_step_cycle(p, &st.id, &mut visiting, &mut done))
            {
                errors.push(format!("{}: path steps contain a cycle", p.id));
            }
        }
        for ad in self.air_defence.values() {
            if ad.name_key.is_empty() {
                errors.push(format!("{}: missing name_key", ad.id));
            }
            match self.models.get(&ad.model) {
                None => errors.push(format!(
                    "{}: model references unknown equipment {}",
                    ad.id, ad.model
                )),
                Some(m) if m.category != "equipment.sam" => errors.push(format!(
                    "{}: model {} must be an equipment.sam battery",
                    ad.id, ad.model
                )),
                _ => {}
            }
            if ad.range_km <= 0
                || !(0..=10_000).contains(&ad.interception_bps)
                || ad.cost_cents < 0
                || !(1..=365).contains(&ad.build_days)
            {
                errors.push(format!("{}: invalid air defence values", ad.id));
            }
            if !matches!(
                ad.source.status.as_str(),
                "verified" | "estimated" | "disputed" | "projected" | "example"
            ) {
                errors.push(format!("{}: invalid source status", ad.id));
            }
        }
        for m in self.missiles.values() {
            if m.name_key.is_empty() {
                errors.push(format!("{}: missing name_key", m.id));
            }
            if m.range_km <= 0
                || !(0..=10_000).contains(&m.damage_bps)
                || !(0..=10_000).contains(&m.evasion_bps)
                || m.cost_cents < 0
                || !(1..=365).contains(&m.build_days)
                || !(1..=365).contains(&m.launch_window_days)
            {
                errors.push(format!("{}: invalid missile values", m.id));
            }
            if !matches!(
                m.source.status.as_str(),
                "verified" | "estimated" | "disputed" | "projected" | "example"
            ) {
                errors.push(format!("{}: invalid source status", m.id));
            }
        }
        for sat in self.satellites.values() {
            if sat.name_key.is_empty() {
                errors.push(format!("{}: missing name_key", sat.id));
            }
            if sat.launch_cost_cents < 0
                || !(1..=365).contains(&sat.launch_days)
                || !(0..=10_000).contains(&sat.recon_bonus_bps)
                || !(0..=10_000).contains(&sat.network_bonus_bps)
                || !(0..=10_000).contains(&sat.visibility_bonus_bps)
                || !(1..=10).contains(&sat.max_active)
            {
                errors.push(format!("{}: invalid satellite values", sat.id));
            }
            if !matches!(
                sat.source.status.as_str(),
                "verified" | "estimated" | "disputed" | "projected" | "example"
            ) {
                errors.push(format!("{}: invalid source status", sat.id));
            }
        }
        for (tag, force) in &self.strategic_countries {
            if !tags.contains(tag) {
                errors.push(format!("strategic: country \"{tag}\" has no country file"));
            }
            for (id, qty) in &force.air_defence {
                if !self.air_defence.contains_key(id) {
                    errors.push(format!(
                        "strategic {tag}: air_defence references unknown battery {id}"
                    ));
                }
                if *qty < 0 {
                    errors.push(format!(
                        "strategic {tag}: negative air_defence quantity for {id}"
                    ));
                }
            }
            for (id, qty) in &force.missiles {
                if !self.missiles.contains_key(id) {
                    errors.push(format!(
                        "strategic {tag}: missiles references unknown missile {id}"
                    ));
                }
                if *qty < 0 {
                    errors.push(format!(
                        "strategic {tag}: negative missile quantity for {id}"
                    ));
                }
            }
            for (id, qty) in &force.satellites {
                if !self.satellites.contains_key(id) {
                    errors.push(format!(
                        "strategic {tag}: satellites references unknown satellite {id}"
                    ));
                }
                if *qty < 0 {
                    errors.push(format!(
                        "strategic {tag}: negative satellite quantity for {id}"
                    ));
                }
            }
        }
        for c in self.countries.values() {
            if c.tag.len() != 3 || !c.tag.chars().all(|ch| ch.is_ascii_uppercase()) {
                errors.push(format!("{}: tag must be three uppercase letters", c.id));
            }
            if !(1..=3).contains(&c.research_slots) {
                errors.push(format!("{}: research_slots must be 1..3", c.id));
            }
            if c.start.population < 0
                || c.start.gdp_musd < 0
                || c.start.budget_cents < 0
                || c.start.budget_income_cents_per_day < 0
            {
                errors.push(format!("{}: negative start quantity", c.id));
            }
            if let Some(end) = &c.government.term_end {
                if !is_date(end) {
                    errors.push(format!(
                        "{}: term_end \"{}\" is not a valid date",
                        c.id, end
                    ));
                }
            }
            for t in &c.military.techs {
                if !self.techs.contains_key(t) {
                    errors.push(format!("{}: techs references unknown tech {}", c.id, t));
                }
            }
            for d in &c.designers {
                match self.designers.get(d) {
                    None => errors.push(format!(
                        "{}: designers references unknown designer {}",
                        c.id, d
                    )),
                    Some(des) if des.country != c.tag => errors.push(format!(
                        "{}: designer {} belongs to {}",
                        c.id, d, des.country
                    )),
                    _ => {}
                }
            }
            if let Some(a) = &c.agency {
                match self.agencies.get(a) {
                    None => errors.push(format!("{}: agency references unknown {}", c.id, a)),
                    Some(ag) if ag.country != c.tag => {
                        errors.push(format!("{}: agency {} belongs to {}", c.id, a, ag.country))
                    }
                    _ => {}
                }
            }
            for (mid, qty) in &c.inventory.stockpile {
                if !self.models.contains_key(mid) {
                    errors.push(format!(
                        "{}: inventory.stockpile references unknown equipment {}",
                        c.id, mid
                    ));
                }
                if *qty < 0 {
                    errors.push(format!(
                        "{}: inventory.stockpile.{} must be a non-negative integer (got {})",
                        c.id, mid, qty
                    ));
                }
            }
            for f in &c.formations {
                let tpl = match self.templates.get(&f.template) {
                    None => {
                        errors.push(format!(
                            "{}: formation {} references unknown template \"{}\"",
                            c.id, f.id, f.template
                        ));
                        None
                    }
                    Some(t) => Some(t),
                };
                for (cat, models) in &f.equipment {
                    if !self.categories.contains_key(cat) {
                        errors.push(format!(
                            "{}: formation {} equipment category references unknown {}",
                            c.id, f.id, cat
                        ));
                    }
                    for (mid, qty) in models {
                        match self.models.get(mid) {
                            None => errors.push(format!(
                                "{}: formation {} references unknown equipment {}",
                                c.id, f.id, mid
                            )),
                            Some(m) => {
                                if &m.category != cat {
                                    errors.push(format!(
                                        "{}: formation {} places {} under {} (it is {})",
                                        c.id, f.id, mid, cat, m.category
                                    ));
                                }
                                if *qty < 0 {
                                    errors.push(format!(
                                        "{}: formation {} has negative quantity for {}",
                                        c.id, f.id, mid
                                    ));
                                }
                                if let Some(t) = tpl {
                                    let required: BTreeSet<&String> = t
                                        .components
                                        .iter()
                                        .filter_map(|comp| self.unit_types.get(&comp.r#type))
                                        .flat_map(|ut| ut.equipment.iter().map(|e| &e.category))
                                        .collect();
                                    if !required.contains(cat) {
                                        errors.push(format!("{}: formation {} assigns {} ({}) not required by template {}", c.id, f.id, mid, cat, f.template));
                                    }
                                }
                            }
                        }
                    }
                }
                for (name, val) in [
                    ("training", f.training),
                    ("supply", f.supply),
                    ("fuel", f.fuel),
                ] {
                    if let Some(v) = val {
                        if !(0..=100).contains(&v) {
                            errors.push(format!(
                                "{}: formation {} {} must be 0..100",
                                c.id, f.id, name
                            ));
                        }
                    }
                }
            }
        }
    }

    fn validate_effects(&self, owner: &str, effects: &[EventEffectDef], errors: &mut Vec<String>) {
        for ef in effects {
            match ef.r#type.as_str() {
                "budget_cents" | "intel_security" | "research_progress" => {
                    if ef.value.as_ref().and_then(Value::as_i64).is_none() {
                        errors.push(format!(
                            "{}: {} effect needs integer value",
                            owner, ef.r#type
                        ));
                    }
                }
                "modifier" => {
                    let key_ok = matches!(
                        ef.key.as_deref(),
                        Some(
                            "readiness_bonus"
                                | "construction_pct"
                                | "research_pct"
                                | "training_bonus"
                        )
                    );
                    if !key_ok || ef.value.as_ref().and_then(Value::as_i64).is_none() {
                        errors.push(format!("{}: modifier effect needs key in readiness_bonus|construction_pct|research_pct|training_bonus and integer value", owner));
                    }
                }
                "flag" => {
                    if ef.value.as_ref().and_then(Value::as_str).is_none() {
                        errors.push(format!("{owner}: flag effect needs a string value"));
                    }
                }
                other => errors.push(format!("{owner}: unknown effect type \"{other}\"")),
            }
        }
    }

    pub fn start_civil(&self) -> (i64, u32, u32) {
        let mut it = self.manifest.start_date.split('-');
        let y = it
            .next()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(2000);
        let m = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
        let d = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
        (y, m, d)
    }

    pub fn total_offer_quantity(&self, offer_id: &str) -> i64 {
        self.offers.get(offer_id).map(|o| o.quantity).unwrap_or(0)
    }
}

fn deep_merge(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(&k) {
                    Some(existing) => deep_merge(existing, v),
                    None => {
                        b.insert(k, v);
                    }
                }
            }
        }
        (b, p) => *b = p,
    }
}

fn merge_formations(data: &mut Map<String, Value>, patch: &Value) {
    let Some(items) = patch.as_array() else {
        data.insert("formations".into(), patch.clone());
        return;
    };
    let entry = data
        .entry("formations".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(arr) = entry.as_array_mut() else {
        *entry = patch.clone();
        return;
    };
    for item in items {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            if let Some(existing) = arr
                .iter_mut()
                .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
            {
                deep_merge(existing, item.clone());
                continue;
            }
        }
        arr.push(item.clone());
    }
}

fn apply_country_patch(data: &mut Value, patch: &Value) {
    let (Some(dobj), Some(pobj)) = (data.as_object_mut(), patch.as_object()) else {
        return;
    };
    for (k, v) in pobj {
        if matches!(k.as_str(), "id" | "tag" | "start_date") {
            continue;
        }
        if k == "formations" {
            merge_formations(dobj, v);
        } else {
            match dobj.get_mut(k) {
                Some(existing) => deep_merge(existing, v.clone()),
                None => {
                    dobj.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

fn merge_kind_entries(
    files: &mut [Value],
    overlay_entry: &str,
    kind: &str,
    field: &str,
    items: &[Value],
    errors: &mut Vec<String>,
) {
    if items.is_empty() {
        return;
    }
    let Some(file) = files.iter_mut().find(|f| {
        f.get("data")
            .and_then(|d| d.get("kind"))
            .and_then(Value::as_str)
            == Some(kind)
    }) else {
        errors.push(format!(
            "{overlay_entry}: overlay {kind} entries need a base {kind} file"
        ));
        return;
    };
    let Some(data) = file.get_mut("data").and_then(Value::as_object_mut) else {
        errors.push(format!(
            "{overlay_entry}: base {kind} file is not an object"
        ));
        return;
    };
    let entry = data
        .entry(field.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(arr) = entry.as_array_mut() else {
        errors.push(format!(
            "{overlay_entry}: base {kind}.{field} is not a list"
        ));
        return;
    };
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            errors.push(format!(
                "{overlay_entry}: every overlay {kind} entry needs an id"
            ));
            continue;
        };
        if let Some(pos) = arr
            .iter()
            .position(|e| e.get("id").and_then(Value::as_str) == Some(id))
        {
            arr[pos] = item.clone();
        } else {
            arr.push(item.clone());
        }
    }
}

fn apply_overlay(
    files: &mut [Value],
    overlay_entry: &str,
    overlay: &OverlayDef,
    errors: &mut Vec<String>,
) {
    let mut country_indices: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, f) in files.iter().enumerate() {
        let Some(data) = f.get("data") else { continue };
        if data.get("kind").and_then(Value::as_str) == Some("country") {
            if let Some(tag) = data.get("tag").and_then(Value::as_str) {
                country_indices.insert(tag.to_string(), idx);
            }
        }
    }
    for (tag, patch) in &overlay.countries {
        let Some(idx) = country_indices.get(tag).copied() else {
            errors.push(format!(
                "{overlay_entry}: country \"{tag}\" is not defined in the base pack"
            ));
            continue;
        };
        if !patch.is_object() {
            errors.push(format!(
                "{overlay_entry}: country patch {tag} must be a mapping"
            ));
            continue;
        }
        if let Some(patched_tag) = patch.get("tag").and_then(Value::as_str) {
            if patched_tag != tag {
                errors.push(format!(
                    "{overlay_entry}: country patch {tag} cannot change tag to {patched_tag}"
                ));
            }
        }
        if let Some(data) = files[idx].get_mut("data") {
            if let (Some(original_id), Some(patched_id)) = (
                data.get("id").and_then(Value::as_str),
                patch.get("id").and_then(Value::as_str),
            ) {
                if original_id != patched_id {
                    errors.push(format!(
                        "{overlay_entry}: country patch {tag} cannot change id {original_id} to {patched_id}"
                    ));
                }
            }
            apply_country_patch(data, patch);
            if !overlay.sources.is_empty() {
                if let Some(obj) = data.as_object_mut() {
                    let sources = obj
                        .entry("sources".to_string())
                        .or_insert_with(|| Value::Array(Vec::new()));
                    if let Some(arr) = sources.as_array_mut() {
                        for s in &overlay.sources {
                            arr.push(serde_json::json!({
                                "ref": s.r#ref,
                                "status": s.status,
                            }));
                        }
                    }
                }
            }
        }
    }
    merge_kind_entries(
        files,
        overlay_entry,
        "market",
        "offers",
        &overlay.offers,
        errors,
    );
    merge_kind_entries(
        files,
        overlay_entry,
        "events",
        "events",
        &overlay.events,
        errors,
    );
    merge_kind_entries(
        files,
        overlay_entry,
        "decisions",
        "decisions",
        &overlay.decisions,
        errors,
    );
    merge_kind_entries(
        files,
        overlay_entry,
        "techs",
        "techs",
        &overlay.techs,
        errors,
    );
}

fn path_step_cycle(
    path: &PathDef,
    id: &str,
    visiting: &mut BTreeSet<String>,
    done: &mut BTreeSet<String>,
) -> bool {
    if done.contains(id) {
        return false;
    }
    if !visiting.insert(id.to_string()) {
        return true;
    }
    if let Some(step) = path.steps.iter().find(|s| s.id == id) {
        for next in &step.next {
            if path_step_cycle(path, next, visiting, done) {
                return true;
            }
        }
    }
    visiting.remove(id);
    done.insert(id.to_string());
    false
}

/// Allowed designer stat keys per equipment category (mirrors the YAML validator).
pub fn stat_keys(category: &str) -> &'static [&'static str] {
    match category {
        "equipment.fighter" => &["speed", "range", "detection", "payload", "maintenance"],
        "equipment.helicopter" => &[
            "speed",
            "range",
            "detection",
            "payload",
            "maintenance",
            "lift",
        ],
        "equipment.mbt" => &[
            "firepower",
            "protection",
            "mobility",
            "reliability",
            "supply_demand",
        ],
        "equipment.frigate" => &[
            "displacement",
            "speed",
            "endurance",
            "survivability",
            "firepower",
            "detection",
            "aviation",
        ],
        _ => &[],
    }
}

pub fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let y: i64 = s[0..4].parse().unwrap_or(-1);
    let m: u32 = s[5..7].parse().unwrap_or(0);
    let d: u32 = s[8..10].parse().unwrap_or(0);
    if y < 1 || !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    };
    d >= 1 && d <= dim
}

fn is_date_or_empty(s: &str) -> bool {
    is_date(s)
}

/// Tick for an ISO date (`YYYY-MM-DD`) relative to the manifest start date (clamps before
/// start to tick 0). Returns None when the date is malformed.
pub fn tick_at_date(defs: &Definitions, date: &str) -> Option<i64> {
    if !is_date(date) {
        return None;
    }
    let parse = |range: std::ops::Range<usize>| -> i64 { date[range].parse().unwrap_or(0) };
    let (y, m, d) = (parse(0..4), parse(5..7) as u32, parse(8..10) as u32);
    let (sy, sm, sd) = defs.start_civil();
    let start = civil_days(sy, sm, sd);
    let target = civil_days(y, m, d);
    Some((target - start).max(0))
}

/// Days since a fixed proleptic-Gregorian civil epoch (Howard Hinnant's algorithm).
fn civil_days(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// ISO date for `tick` days after the manifest start date (proleptic Gregorian, no clock).
pub fn date_at(defs: &Definitions, tick: i64) -> String {
    let (mut y, mut m, mut d) = defs.start_civil();
    let mut left = tick.max(0);
    while left > 0 {
        let dim = days_in_month(y, m);
        let take = left.min((dim - d as i64 + 1).max(0));
        if take <= 0 {
            advance_month(&mut y, &mut m);
            d = 1;
            continue;
        }
        d += take as u32;
        left -= take;
        if d as i64 > dim {
            d = 1;
            advance_month(&mut y, &mut m);
        }
    }
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_in_month(y: i64, m: u32) -> i64 {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn advance_month(y: &mut i64, m: &mut u32) {
    *m += 1;
    if *m > 12 {
        *m = 1;
        *y += 1;
    }
}

/// Days from the pack start date to an ISO date (negative before start).
pub fn day_of(defs: &Definitions, iso: &str) -> i64 {
    if !is_date(iso) {
        return i64::MIN / 4;
    }
    let (y0, m0, d0) = defs.start_civil();
    let mut y1: i64 = iso[0..4].parse().unwrap_or(2000);
    let mut m1: u32 = iso[5..7].parse().unwrap_or(1);
    let mut d1: u32 = iso[8..10].parse().unwrap_or(1);
    let mut days: i64 = 0;
    // Move the target back to the start date.
    while (y1, m1, d1) > (y0, m0, d0) {
        days += 1;
        if d1 > 1 {
            d1 -= 1;
        } else {
            if m1 > 1 {
                m1 -= 1;
            } else {
                m1 = 12;
                y1 -= 1;
            }
            d1 = days_in_month(y1, m1) as u32;
        }
    }
    while (y1, m1, d1) < (y0, m0, d0) {
        days -= 1;
        let dim = days_in_month(y1, m1) as u32;
        if d1 < dim {
            d1 += 1;
        } else {
            d1 = 1;
            if m1 < 12 {
                m1 += 1;
            } else {
                m1 = 1;
                y1 += 1;
            }
        }
    }
    days
}
