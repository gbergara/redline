//! Authoring schema for TOML content packs (paper §11). This is the *only* surface authors
//! write; compilation resolves string references (`"USA"`, `"detente"`, `"loc:..."`) into the
//! closed numeric IR in [`crate::cond`] / [`crate::effect`] / [`crate::compiled`].
//!
//! Unknown fields are rejected (`deny_unknown_fields`) so a typo cannot silently disappear.

use serde::Deserialize;

pub const SUPPORTED_SCHEMA: u16 = 1;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawFile {
    pub schema: u16,
    pub id: String,
    pub kind: String,
    pub version: u16,
    #[serde(default)]
    pub countries: Vec<RawCountry>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub modifiers: Vec<String>,
    #[serde(default)]
    pub policies: Vec<RawPolicy>,
    #[serde(default)]
    pub events: Vec<RawEvent>,
    #[serde(default)]
    pub states: Vec<RawState>,
    #[serde(default)]
    pub commodities: Vec<RawCommodity>,
    #[serde(default)]
    pub buildings: Vec<RawBuilding>,
    #[serde(default)]
    pub ideologies: Vec<RawNamed>,
    #[serde(default)]
    pub subideologies: Vec<RawSubideology>,
    #[serde(default)]
    pub factions: Vec<RawFaction>,
    #[serde(default)]
    pub laws: Vec<RawLaw>,
    #[serde(default)]
    pub blocs: Vec<RawBloc>,
    #[serde(default)]
    pub techs: Vec<RawTech>,
    #[serde(default)]
    pub equipment: Vec<RawEquipment>,
    #[serde(default)]
    pub doctrines: Vec<RawDoctrine>,
    #[serde(default)]
    pub training_levels: Vec<RawTraining>,
    #[serde(default)]
    pub decisions: Vec<RawDecision>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCountry {
    pub tag: String,
    pub name: String,
    pub rank: u8,
    #[serde(default)]
    pub p5: bool,
    #[serde(default)]
    pub nato_founder: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawPolicy {
    pub id: String,
    pub title: String,
    pub description: String,
    pub cost_pp: i32,
    pub duration_days: u32,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub major: Option<String>,
    #[serde(default)]
    pub gate: Option<RawCond>,
    #[serde(default)]
    pub effects: Vec<RawEffect>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawEvent {
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub window: RawWindow,
    pub scheduling: RawScheduling,
    pub prereqs: RawCond,
    #[serde(default)]
    pub mtth_modifiers: Vec<RawMtthMod>,
    pub choices: Vec<RawChoice>,
    #[serde(default)]
    pub alt: Option<RawAlt>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawWindow {
    pub earliest: String,
    pub latest: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawScheduling {
    pub cadence: String,
    pub base_mtth_days: u32,
    pub min_mtth_days: u32,
    pub max_mtth_days: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawMtthMod {
    pub cond: RawCond,
    pub factor_bps: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawChoice {
    pub id: String,
    pub title: String,
    pub ai_weight: u32,
    #[serde(default)]
    pub effects: Vec<RawEffect>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawAlt {
    pub title: String,
    #[serde(default)]
    pub effects: Vec<RawEffect>,
}

/// Closed predicate vocabulary in authoring form (strings are resolved at compile time).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RawCond {
    Always,
    Flag { country: String, flag: String },
    CountryStabilityGte { country: String, bps: u16 },
    WorldTensionBetween { lo_bps: u16, hi_bps: u16 },
    HasPosture { country: String, posture: String },
    Not { of: Box<RawCond> },
    All { items: Vec<RawCond> },
    Any { items: Vec<RawCond> },
}

/// Closed effect vocabulary in authoring form.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RawEffect {
    AddTreasury {
        country: String,
        cents: i64,
    },
    ChangeTax {
        country: String,
        tax: String,
        delta_bps: i16,
    },
    AddInfluence {
        from: String,
        to: String,
        delta_bps: i32,
    },
    AddStability {
        country: String,
        delta_bps: i32,
    },
    AddWarSupport {
        country: String,
        delta_bps: i32,
    },
    SetFlag {
        country: String,
        flag: String,
    },
    ApplyModifier {
        country: String,
        modifier: String,
        days: u16,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawState {
    pub id: u16,
    pub tag: String,
    pub region: u8,
    pub terrain: u8,
    pub gdp_share_micro: i64,
    #[serde(default)]
    pub population: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCommodity {
    pub key: String,
    pub name: String,
    pub base_price_cents: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawBuilding {
    pub key: String,
    pub name: String,
    pub cost_cents: i64,
    pub output_bps: i32,
    pub jobs_bps: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawNamed {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawSubideology {
    pub key: String,
    pub name: String,
    pub group: u8,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawFaction {
    pub key: String,
    pub name: String,
    pub group: u8,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawLaw {
    pub key: String,
    pub name: String,
    pub stances: Vec<RawNamed>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawBloc {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub leader: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub regional: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawTech {
    pub id: u16,
    pub key: String,
    pub title: String,
    pub category: String,
    pub era: u8,
    pub year: i32,
    pub slot_days: u32,
    #[serde(default)]
    pub requires: Vec<u16>,
    #[serde(default)]
    pub unlocks: Vec<RawUnlock>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawUnlock {
    pub kind: String,
    pub key: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawEquipment {
    pub key: String,
    pub title: String,
    pub class: String,
    pub firepower: i16,
    pub protection: i16,
    pub mobility: i16,
    #[serde(default)]
    pub variants: Vec<RawVariant>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawVariant {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub firepower_bonus: i16,
    #[serde(default)]
    pub protection_bonus: i16,
    #[serde(default)]
    pub mobility_bonus: i16,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawDoctrine {
    pub key: String,
    pub title: String,
    pub axis: u8,
    pub option: u8,
    pub required_xp: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawTraining {
    pub key: String,
    pub title: String,
    pub level: u8,
    pub xp_per_month: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawDecision {
    pub id: u16,
    pub key: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub major: Option<String>,
    pub cost_pp: i32,
    #[serde(default)]
    pub cooldown_days: u32,
    #[serde(default)]
    pub visible: Option<RawCond>,
    #[serde(default)]
    pub effects: Vec<RawEffect>,
}
