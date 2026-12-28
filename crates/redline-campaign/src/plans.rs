//! Operational plans drawn on the map: points, kind, activation (which commits assigned
//! armies' units to orders), deterministic daily progress, cancel and delete.

use crate::defs::Definitions;
use crate::state::{CampaignState, CmdError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperationRec {
    pub id: String,
    pub tag: String,
    pub name_key: String,
    pub kind: String,
    #[serde(default)]
    pub army_ids: Vec<String>,
    /// Flat design-space points `[x, y, ...]` in milli-pixels.
    #[serde(default)]
    pub points: Vec<i64>,
    pub objective_x: i64,
    pub objective_y: i64,
    pub status: String,
    pub created_tick: i64,
    #[serde(default)]
    pub progress_bps: i64,
    #[serde(default)]
    pub front_slot: Option<i64>,
    /// Paused active plans freeze progress and reject direct edits until resumed.
    #[serde(default)]
    pub paused: bool,
    /// Tick at which the current pause began.
    #[serde(default)]
    pub paused_at: Option<i64>,
    /// Accumulated paused days excluded from progress elapsed time.
    #[serde(default)]
    pub paused_ticks: i64,
}

fn operation_name_key(kind: &str) -> &'static str {
    match kind {
        "defensive" => "operation.defensive",
        "frontline" => "operation.frontline",
        _ => "operation.offensive",
    }
}

/// Pre-drafted defensive plan for the Baltic theatre (editable/activatable by the player).
pub fn default_operations() -> BTreeMap<String, OperationRec> {
    let mut out = BTreeMap::new();
    let plan = OperationRec {
        id: "op-rus-west-1".to_string(),
        tag: "RUS".to_string(),
        name_key: "operation.russianShield".to_string(),
        kind: "defensive".to_string(),
        army_ids: vec!["army-RUS-1".to_string()],
        points: vec![
            1_094_000, 164_000, 1_100_000, 172_000, 1_104_000, 181_000, 1_102_000, 191_000,
        ],
        objective_x: 1_094_000,
        objective_y: 164_000,
        status: "draft".to_string(),
        created_tick: 0,
        progress_bps: 0,
        front_slot: Some(0),
        paused: false,
        paused_at: None,
        paused_ticks: 0,
    };
    out.insert(plan.id.clone(), plan);
    out
}

/// `create_plan` — save a drawn operation plan as a draft. Points are milli-pixel `[x,y,...]`.
pub fn create_plan(state: &mut CampaignState, args: &Value, tick: i64) -> Result<Value, CmdError> {
    let tag = crate::engine::arg_s(args, "tag")?.to_string();
    let kind = crate::engine::arg_s(args, "kind")?.to_string();
    if !matches!(
        kind.as_str(),
        "offensive" | "defensive" | "frontline" | "naval" | "air"
    ) {
        return Err(CmdError::new("plan.bad_kind", &kind));
    }
    let points: Vec<i64> = args
        .get("points")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    if points.len() < 4 || points.len() % 2 != 0 {
        return Err(CmdError::new("plan.too_short", ""));
    }
    let name_override = crate::engine::opt_s(args, "nameKey");
    let name_key = name_override
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| operation_name_key(&kind).to_string());
    let mut army_ids: Vec<String> = Vec::new();
    if let Some(arr) = args.get("armyIds").and_then(Value::as_array) {
        for v in arr {
            if let Some(id) = v.as_str() {
                let Some(army) = state.map.armies.get(id) else {
                    return Err(CmdError::new("army.unknown", id));
                };
                if army.tag != tag {
                    return Err(CmdError::new("army.not_yours", id));
                }
                if !army_ids.iter().any(|x| x == id) {
                    army_ids.push(id.to_string());
                }
            }
        }
    }
    state.seq += 1;
    let id = format!("op-{tag}-{}", state.seq);
    let n = points.len();
    let objective_x = points[n - 2];
    let objective_y = points[n - 1];
    state.operations.insert(
        id.clone(),
        OperationRec {
            id: id.clone(),
            tag,
            name_key,
            kind,
            army_ids,
            points,
            objective_x,
            objective_y,
            status: "draft".to_string(),
            created_tick: tick,
            progress_bps: 0,
            front_slot: crate::engine::opt_i(args, "frontSlot"),
            paused: false,
            paused_at: None,
            paused_ticks: 0,
        },
    );
    Ok(json!({ "id": id }))
}

/// Choose the objective point for each assigned army along the drawn plan line. A single army
/// strikes the final point (the historic objective); multiple armies are distributed evenly along
/// the axis (first to the first point, last to the objective) so the plan covers the front.
fn army_target(
    points: &[i64],
    objective_x: i64,
    objective_y: i64,
    index: usize,
    total: usize,
) -> (i64, i64) {
    let count = points.len() / 2;
    if count == 0 {
        return (objective_x, objective_y);
    }
    if total <= 1 {
        return (points[points.len() - 2], points[points.len() - 1]);
    }
    let slot = index * (count - 1) / (total - 1);
    (points[slot * 2], points[slot * 2 + 1])
}

fn posture_for_kind(kind: &str) -> i64 {
    if kind == "defensive" { 0 } else { 1 }
}

fn issue_plan_orders(
    state: &mut CampaignState,
    defs: &Definitions,
    op: &OperationRec,
    tick: i64,
) -> Result<i64, CmdError> {
    let order_kind = if op.kind == "defensive" {
        "defend"
    } else {
        "attack"
    };
    let total = op.army_ids.len();
    let mut moved = 0i64;
    for (index, army_id) in op.army_ids.iter().enumerate() {
        let Some(army) = state.map.armies.get(army_id) else {
            continue;
        };
        if army.tag != op.tag {
            continue;
        }
        let unit_ids: Vec<String> = army
            .unit_ids
            .iter()
            .filter(|u| state.map.units.contains_key(*u))
            .cloned()
            .collect();
        if unit_ids.is_empty() {
            continue;
        }
        let (tx, ty) = army_target(&op.points, op.objective_x, op.objective_y, index, total);
        let (count, _eta) = crate::mapforces::issue_orders_for_units(
            state,
            defs,
            &op.tag,
            &unit_ids,
            order_kind,
            tx,
            ty,
            tick,
            None,
            None,
            op.front_slot,
            false,
        )?;
        moved += count;
    }
    Ok(moved)
}

/// `update_plan` — edit a draft or paused active plan's axis points and/or assigned armies.
/// Active, unpaused plans must be paused first (`plan.active_edit`) so troop orders are not
/// silently rewritten mid-movement.
pub fn update_plan(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?.to_string();
    let existing = state
        .operations
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::new("plan.unknown", &id))?;
    if existing.tag != state.map.active_tag {
        return Err(CmdError::new("plan.not_yours", &existing.tag));
    }
    if existing.status != "draft" && !(existing.status == "active" && existing.paused) {
        return Err(CmdError::new("plan.active_edit", &id));
    }
    let mut updated = existing.clone();
    if let Some(points_val) = args.get("points") {
        let points: Vec<i64> = points_val
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        if points.len() < 4 || points.len() % 2 != 0 {
            return Err(CmdError::new("plan.too_short", ""));
        }
        let n = points.len();
        updated.objective_x = points[n - 2];
        updated.objective_y = points[n - 1];
        updated.points = points;
    }
    if let Some(arr) = args.get("armyIds").and_then(Value::as_array) {
        let mut army_ids: Vec<String> = Vec::new();
        for v in arr {
            if let Some(id) = v.as_str() {
                let Some(army) = state.map.armies.get(id) else {
                    return Err(CmdError::new("army.unknown", id));
                };
                if army.tag != updated.tag {
                    return Err(CmdError::new("army.not_yours", id));
                }
                if !army_ids.iter().any(|x| x == id) {
                    army_ids.push(id.to_string());
                }
            }
        }
        updated.army_ids = army_ids;
    }
    if let Some(kind) = crate::engine::opt_s(args, "kind") {
        if !matches!(
            kind.as_str(),
            "offensive" | "defensive" | "frontline" | "naval" | "air"
        ) {
            return Err(CmdError::new("plan.bad_kind", &kind));
        }
        if kind != updated.kind {
            updated.kind = kind.to_string();
            updated.name_key = operation_name_key(&kind).to_string();
        }
    }
    state.operations.insert(id.clone(), updated);
    Ok(json!({ "ok": true, "id": id }))
}

/// `pause_plan` — pause an active plan, freezing progress until resumed.
pub fn pause_plan(state: &mut CampaignState, args: &Value, tick: i64) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?.to_string();
    let op = state
        .operations
        .get(&id)
        .ok_or_else(|| CmdError::new("plan.unknown", &id))?;
    if op.tag != state.map.active_tag {
        return Err(CmdError::new("plan.not_yours", &op.tag));
    }
    if op.status != "active" {
        return Err(CmdError::new("plan.not_active", &id));
    }
    let were_paused = op.paused;
    if let Some(rec) = state.operations.get_mut(&id) {
        rec.paused = true;
        if rec.paused_at.is_none() {
            rec.paused_at = Some(tick);
        }
    }
    Ok(json!({ "ok": true, "changed": !were_paused, "paused": true }))
}

/// `resume_plan` — resume a paused plan, exclude paused days from progress and re-commit orders.
pub fn resume_plan(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?.to_string();
    let op = state
        .operations
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::new("plan.unknown", &id))?;
    if op.tag != state.map.active_tag {
        return Err(CmdError::new("plan.not_yours", &op.tag));
    }
    if op.status != "active" {
        return Err(CmdError::new("plan.not_active", &id));
    }
    if !op.paused {
        return Ok(
            json!({ "count": 0, "frontSlot": op.front_slot, "posture": posture_for_kind(&op.kind), "changed": false }),
        );
    }
    if op.army_ids.is_empty() {
        return Err(CmdError::new("plan.no_army", &id));
    }
    if let Some(rec) = state.operations.get_mut(&id) {
        let paused_days = rec.paused_at.map(|p| (tick - p).max(0)).unwrap_or(0);
        rec.paused_ticks += paused_days;
        rec.paused = false;
        rec.paused_at = None;
    }
    let moved = issue_plan_orders(state, defs, &op, tick)?;
    Ok(json!({
        "count": moved,
        "frontSlot": op.front_slot,
        "posture": posture_for_kind(&op.kind),
        "changed": true,
    }))
}

/// `activate_plan` — commit the assigned armies' units to attack/defend orders toward the
/// operation objective and mark the plan active. Returns the moved unit count plus the front
/// posture the wasm session should push (`{count, frontSlot?, posture}`).
pub fn activate_plan(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?.to_string();
    let op = state
        .operations
        .get(&id)
        .cloned()
        .ok_or_else(|| CmdError::new("plan.unknown", &id))?;
    if op.tag != state.map.active_tag {
        return Err(CmdError::new("plan.not_yours", &op.tag));
    }
    if op.army_ids.is_empty() {
        return Err(CmdError::new("plan.no_army", &id));
    }
    let moved = issue_plan_orders(state, defs, &op, tick)?;
    if let Some(rec) = state.operations.get_mut(&id) {
        rec.status = "active".to_string();
        rec.progress_bps = 0;
        rec.created_tick = tick;
        rec.paused = false;
        rec.paused_at = None;
        rec.paused_ticks = 0;
    }
    let posture = posture_for_kind(&op.kind);
    Ok(json!({
        "count": moved,
        "frontSlot": op.front_slot,
        "posture": posture,
    }))
}

/// `cancel_plan` — mark a plan cancelled.
pub fn cancel_plan(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?;
    let mut changed = false;
    if let Some(op) = state.operations.get_mut(id) {
        if op.status != "cancelled" {
            op.status = "cancelled".to_string();
            changed = true;
        }
    }
    Ok(json!({ "ok": true, "changed": changed }))
}

/// `delete_plan` — remove a plan from the operations list.
pub fn delete_plan(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "id")?;
    Ok(json!({ "ok": true, "removed": state.operations.remove(id).is_some() }))
}

/// Daily step: active operations advance toward completion (30 days offensive, 24 otherwise).
pub fn step_day(state: &mut CampaignState, tick: i64) {
    for op in state.operations.values_mut() {
        if op.status != "active" || op.paused {
            continue;
        }
        let goal = if op.kind == "offensive" { 30 } else { 24 };
        let elapsed = (tick - op.created_tick - op.paused_ticks).max(0);
        if elapsed >= goal {
            op.progress_bps = 10_000;
            op.status = "completed".to_string();
        } else {
            op.progress_bps = (elapsed * 10_000 / goal).clamp(0, 10_000);
        }
    }
}

fn px(v: i64) -> f64 {
    v as f64 / 1_000.0
}

pub fn projection(state: &CampaignState) -> Value {
    let mut out = Map::new();
    for (id, op) in &state.operations {
        out.insert(
            id.clone(),
            json!({
                "id": op.id,
                "tag": op.tag,
                "nameKey": op.name_key,
                "kind": op.kind,
                "armyIds": op.army_ids,
                "points": op.points.iter().map(|v| px(*v)).collect::<Vec<f64>>(),
                "objectiveX": px(op.objective_x),
                "objectiveY": px(op.objective_y),
                "status": op.status,
                "createdTick": op.created_tick,
                "progress": op.progress_bps as f64 / 10_000.0,
                "frontSlot": op.front_slot,
                "paused": op.paused,
                "pausedTicks": op.paused_ticks,
            }),
        );
    }
    Value::Object(out)
}
