//! Cabinet appointments (role → character id) and their trait effects.
//!
//! C3b: cabinet appointments (formerly the TypeScript campaign appointment map). Defaults come from the roster
//! carried with the campaign pack (`Definitions.characters`); trait effects drive construction
//! pricing/duration and army readiness in Rust (`constructions`, `mapforces`).

use crate::defs::{CharacterDef, Definitions};
use crate::state::{CampaignState, CmdError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub const ROLES: [&str; 4] = ["finance", "foreign", "defence", "general"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentRec {
    #[serde(default)]
    pub finance: Option<String>,
    #[serde(default)]
    pub foreign: Option<String>,
    #[serde(default)]
    pub defence: Option<String>,
    #[serde(default)]
    pub general: Option<String>,
}

impl AppointmentRec {
    pub fn get(&self, role: &str) -> Option<&str> {
        match role {
            "finance" => self.finance.as_deref(),
            "foreign" => self.foreign.as_deref(),
            "defence" => self.defence.as_deref(),
            "general" => self.general.as_deref(),
            _ => None,
        }
    }

    pub fn set(&mut self, role: &str, id: Option<String>) {
        match role {
            "finance" => self.finance = id,
            "foreign" => self.foreign = id,
            "defence" => self.defence = id,
            "general" => self.general = id,
            _ => {}
        }
    }
}

fn role_character_id(defs: &Definitions, tag: &str, role: &str) -> Option<String> {
    defs.characters
        .values()
        .find(|c| c.tag == tag && c.role == role)
        .map(|c| c.id.clone())
}

/// Deterministic default cabinet for every playable power (roster role holders).
pub fn default_appointments(defs: &Definitions) -> BTreeMap<String, AppointmentRec> {
    let mut out = BTreeMap::new();
    for tag in crate::mapforces::PLAYABLE_TAGS {
        let mut rec = AppointmentRec::default();
        for role in ROLES {
            rec.set(role, role_character_id(defs, tag, role));
        }
        out.insert(tag.to_string(), rec);
    }
    out
}

/// `appoint_minister` — appoint a same-country character to a cabinet role. Appointing a new
/// general also hands them command of the country's first army (`army-<tag>-1`).
pub fn appoint(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
) -> Result<Value, CmdError> {
    let tag = crate::engine::arg_s(args, "tag")?.to_string();
    let role = crate::engine::arg_s(args, "role")?.to_string();
    let character_id = crate::engine::arg_s(args, "characterId")?.to_string();
    if !ROLES.contains(&role.as_str()) {
        return Err(CmdError::new("appoint.bad_role", &role));
    }
    if !defs.characters.is_empty() {
        match defs.characters.get(&character_id) {
            None => return Err(CmdError::new("appoint.unknown_character", &character_id)),
            Some(c) if c.tag != tag => {
                return Err(CmdError::new("appoint.foreign_character", &character_id));
            }
            Some(_) => {}
        }
    }
    state
        .appointments
        .entry(tag.clone())
        .or_default()
        .set(&role, Some(character_id.clone()));
    let mut army_updated = false;
    if role == "general" {
        let army_id = format!("army-{tag}-1");
        if let Some(army) = state.map.armies.get_mut(&army_id) {
            if army.tag == tag && army.commander_id != character_id {
                army.commander_id = character_id;
                army_updated = true;
            }
        }
    }
    Ok(json!({ "ok": true, "armyUpdated": army_updated }))
}

fn character_for<'a>(
    defs: &'a Definitions,
    state: &CampaignState,
    tag: &str,
    role: &str,
) -> Option<&'a CharacterDef> {
    if let Some(id) = state.appointments.get(tag).and_then(|a| a.get(role)) {
        if let Some(c) = defs.characters.get(id) {
            return Some(c);
        }
    }
    defs.characters
        .values()
        .find(|c| c.tag == tag && c.role == role)
}

/// True when the appointed role holder for `tag` has the named trait.
pub fn has_trait(
    defs: &Definitions,
    state: &CampaignState,
    tag: &str,
    role: &str,
    trait_name: &str,
) -> bool {
    character_for(defs, state, tag, role)
        .map(|c| c.traits.iter().any(|t| t == trait_name))
        .unwrap_or(false)
}

pub fn projection(state: &CampaignState) -> Value {
    let mut out = Map::new();
    for (tag, rec) in &state.appointments {
        let mut obj = Map::new();
        for role in ROLES {
            if let Some(id) = rec.get(role) {
                obj.insert(role.to_string(), Value::String(id.to_string()));
            }
        }
        out.insert(tag.clone(), Value::Object(obj));
    }
    Value::Object(out)
}
