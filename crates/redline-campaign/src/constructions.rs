//! Map construction queue: infrastructure, factories, air/naval bases, fortifications, power
//! plants and supply hubs. Cost and duration include the finance minister's traits and the
//! national construction modifier; the cost is paid from the engine treasury through an
//! `AddTreasury` command enqueued by the wasm session (`GameSession::submit`).

use crate::defs::Definitions;
use crate::intel::WorldFacts;
use crate::state::{CampaignState, CmdError, div_round};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

struct ConstructionDef {
    kind: &'static str,
    name_key: &'static str,
    desc_key: &'static str,
    cost_cents: i64,
    duration_ticks: i64,
    effect_key: &'static str,
    icon: &'static str,
}

const CATALOG: [ConstructionDef; 7] = [
    ConstructionDef {
        kind: "infrastructure",
        name_key: "construction.infrastructure",
        desc_key: "construction.infrastructure.desc",
        cost_cents: 40_000_000,
        duration_ticks: 14,
        effect_key: "construction.infrastructure.effect",
        icon: "road",
    },
    ConstructionDef {
        kind: "factory",
        name_key: "construction.factory",
        desc_key: "construction.factory.desc",
        cost_cents: 60_000_000,
        duration_ticks: 21,
        effect_key: "construction.factory.effect",
        icon: "factory",
    },
    ConstructionDef {
        kind: "supply_hub",
        name_key: "construction.supply_hub",
        desc_key: "construction.supply_hub.desc",
        cost_cents: 35_000_000,
        duration_ticks: 10,
        effect_key: "construction.supply_hub.effect",
        icon: "mapPin",
    },
    ConstructionDef {
        kind: "airbase",
        name_key: "construction.airbase",
        desc_key: "construction.airbase.desc",
        cost_cents: 55_000_000,
        duration_ticks: 18,
        effect_key: "construction.airbase.effect",
        icon: "plane",
    },
    ConstructionDef {
        kind: "naval_base",
        name_key: "construction.naval_base",
        desc_key: "construction.naval_base.desc",
        cost_cents: 50_000_000,
        duration_ticks: 18,
        effect_key: "construction.naval_base.effect",
        icon: "anchor",
    },
    ConstructionDef {
        kind: "fortification",
        name_key: "construction.fortification",
        desc_key: "construction.fortification.desc",
        cost_cents: 30_000_000,
        duration_ticks: 8,
        effect_key: "construction.fortification.effect",
        icon: "shield",
    },
    ConstructionDef {
        kind: "power_plant",
        name_key: "construction.power_plant",
        desc_key: "construction.power_plant.desc",
        cost_cents: 70_000_000,
        duration_ticks: 24,
        effect_key: "construction.power_plant.effect",
        icon: "power",
    },
];

fn def(kind: &str) -> Option<&'static ConstructionDef> {
    CATALOG.iter().find(|d| d.kind == kind)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConstructionRec {
    pub id: String,
    pub tag: String,
    pub kind: String,
    pub name_key: String,
    pub x: i64,
    pub y: i64,
    #[serde(default)]
    pub country_id: Option<i64>,
    pub cost_cents: i64,
    pub started_tick: i64,
    pub duration_ticks: i64,
    pub status: String,
    #[serde(default)]
    pub progress_bps: i64,
}

/// Construction cost in cents for `tag` / `kind`: base cost × finance traits × national
/// construction modifier, floored at 60 % of base. Integer basis points only.
pub fn cost_cents(defs: &Definitions, state: &CampaignState, tag: &str, kind: &str) -> i64 {
    let Some(d) = def(kind) else {
        return 0;
    };
    let mut mul_bps = 10_000i64;
    if crate::appointments::has_trait(defs, state, tag, "finance", "economist") {
        mul_bps -= 1_000;
    }
    if crate::appointments::has_trait(defs, state, tag, "finance", "technocrat") {
        mul_bps -= 500;
    }
    if crate::appointments::has_trait(defs, state, tag, "finance", "reformer") {
        mul_bps -= 400;
    }
    mul_bps -= (state.modifiers.construction_speed_bonus.saturating_mul(50)).min(1_500);
    let mul_bps = mul_bps.max(6_000);
    div_round(d.cost_cents.saturating_mul(mul_bps), 10_000)
}

/// Construction duration in ticks for `tag` / `kind`: base duration × finance traits ×
/// construction modifier, floored at 55 % and at 3 ticks. Integer basis points only.
pub fn duration_ticks(defs: &Definitions, state: &CampaignState, tag: &str, kind: &str) -> i64 {
    let Some(d) = def(kind) else {
        return 1;
    };
    let mut mul_bps = 10_000i64;
    if crate::appointments::has_trait(defs, state, tag, "finance", "economist") {
        mul_bps -= 1_000;
    }
    if crate::appointments::has_trait(defs, state, tag, "finance", "organizer") {
        mul_bps -= 600;
    }
    mul_bps -= (state
        .modifiers
        .construction_speed_bonus
        .max(0)
        .saturating_mul(100))
    .min(2_000);
    let mul_bps = mul_bps.max(5_500);
    div_round(d.duration_ticks.saturating_mul(mul_bps), 10_000).max(3)
}

/// `start_construction` — validate territory and treasury, compute cost/duration and queue a
/// building project. Returns `{id, costCents, slot}` so the wasm session can enqueue the real
/// `AddTreasury` deduction.
pub fn start_construction(
    state: &mut CampaignState,
    defs: &Definitions,
    facts: Option<&WorldFacts>,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    let tag = crate::engine::arg_s(args, "tag")?.to_string();
    let kind = crate::engine::arg_s(args, "kind")?.to_string();
    let Some(d) = def(&kind) else {
        return Err(CmdError::new("construct.bad_kind", &kind));
    };
    let slot = crate::mapforces::slot_for_tag(&tag)
        .ok_or_else(|| CmdError::new("country.unknown", &tag))?;
    let territory_slot = crate::engine::opt_i(args, "territorySlot").unwrap_or(-1);
    if territory_slot != slot {
        return Err(CmdError::new("construct.own_territory", &tag));
    }
    let x = crate::engine::arg_i(args, "x")?;
    let y = crate::engine::arg_i(args, "y")?;
    let country_id = crate::engine::opt_i(args, "countryId");
    let cost = cost_cents(defs, state, &tag, &kind);
    if let Some(t) = facts.and_then(|f| f.treasury_cents.get(&tag)).copied() {
        if t < cost {
            return Err(CmdError::new("construct.no_funds", &tag));
        }
    }
    let duration = duration_ticks(defs, state, &tag, &kind);
    state.seq += 1;
    let id = format!("con-{tag}-{}", state.seq);
    state.constructions.insert(
        id.clone(),
        ConstructionRec {
            id: id.clone(),
            tag,
            kind,
            name_key: d.name_key.to_string(),
            x,
            y,
            country_id,
            cost_cents: cost,
            started_tick: tick,
            duration_ticks: duration,
            status: "building".to_string(),
            progress_bps: 0,
        },
    );
    Ok(json!({ "id": id, "costCents": cost, "slot": slot }))
}

/// `cancel_construction` — stop a queued/building project.
pub fn cancel_construction(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?;
    let mut changed = false;
    if let Some(p) = state.constructions.get_mut(id) {
        if p.status != "cancelled" && p.status != "complete" {
            p.status = "cancelled".to_string();
            changed = true;
        }
    }
    Ok(json!({ "ok": true, "changed": changed }))
}

/// Advance building projects one campaign day.
pub fn step_day(state: &mut CampaignState, tick: i64) {
    for c in state.constructions.values_mut() {
        if c.status != "building" && c.status != "queued" {
            continue;
        }
        let duration = c.duration_ticks.max(1);
        let elapsed = (tick - c.started_tick).max(0);
        if elapsed >= duration {
            c.progress_bps = 10_000;
            c.status = "complete".to_string();
        } else {
            c.progress_bps = ((elapsed * 10_000) / duration).clamp(0, 10_000);
        }
    }
}

fn px(v: i64) -> f64 {
    v as f64 / 1_000.0
}

pub fn projection(state: &CampaignState) -> Value {
    let mut out = Map::new();
    for (id, p) in &state.constructions {
        out.insert(
            id.clone(),
            json!({
                "id": p.id,
                "tag": p.tag,
                "kind": p.kind,
                "nameKey": p.name_key,
                "x": px(p.x),
                "y": px(p.y),
                "countryId": p.country_id,
                "costCents": p.cost_cents,
                "startedTick": p.started_tick,
                "durationTicks": p.duration_ticks,
                "progress": p.progress_bps as f64 / 10_000.0,
                "status": p.status,
            }),
        );
    }
    Value::Object(out)
}

/// Per-tag catalogue with computed cost/duration (trait and modifier aware) for the UI.
pub fn catalog_projection(state: &CampaignState, defs: &Definitions) -> Value {
    let mut out = Map::new();
    for tag in crate::mapforces::PLAYABLE_TAGS {
        let rows: Vec<Value> = CATALOG
            .iter()
            .map(|d| {
                json!({
                    "kind": d.kind,
                    "nameKey": d.name_key,
                    "descKey": d.desc_key,
                    "effectKey": d.effect_key,
                    "icon": d.icon,
                    "costCents": cost_cents(defs, state, tag, d.kind),
                    "durationTicks": duration_ticks(defs, state, tag, d.kind),
                })
            })
            .collect();
        out.insert(tag.to_string(), Value::Array(rows));
    }
    Value::Object(out)
}
