//! Force structure: template totals derived from unit types, template revisions, formations,
//! assigned equipment, reserve stockpiles and readiness diagnostics.

use crate::defs::{ComponentDef, Definitions, EquipmentPolicy};
use crate::design::resolve_equipment;
use crate::intel::WorldFacts;
use crate::state::{
    CampaignState, CmdError, FormationRec, TemplateRec, TemplateRevision, apply_bps, clamp_i64,
    div_round,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

// --- Formation time dynamics (issue #4) ------------------------------------------------------
/// Newly raised formations start with low training (points 0..=100).
pub const NEW_FORMATION_TRAINING: i64 = 40;
/// Base daily training accrual (one point per day → 40 to 70 in 30 days).
pub const TRAINING_BASE_PER_DAY: i64 = 1;
/// Extra daily training points per national training-ground level (0..=3).
pub const TRAINING_PER_LEVEL_PER_DAY: i64 = 1;
/// Cap on decision/modifier training acceleration (`training_bonus` points/day).
pub const TRAINING_BONUS_CAP_PER_DAY: i64 = 5;
/// Daily supply convergence toward the state/front supply target (points/day).
pub const SUPPLY_ADJUST_PER_DAY: i64 = 2;
/// Daily fuel drain while the country has moving/attacking map units.
pub const FUEL_DRAIN_MOVING_PER_DAY: i64 = 5;
/// Budget price per missing supply point when resupplying a formation.
pub const RESUPPLY_SUPPLY_CENTS_PER_POINT: i64 = 5_000_000;
/// Budget price per missing fuel point when resupplying a formation.
pub const RESUPPLY_FUEL_CENTS_PER_POINT: i64 = 8_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemplateTotals {
    pub personnel: i64,
    pub equipment: BTreeMap<String, i64>,
    pub fuel_litres_per_day: i64,
    pub supply_tons_per_day: i64,
    pub training_days: i64,
    pub base_cost_cents: i64,
    pub estimated_equipment_cost_cents: i64,
    pub estimated_cost_cents: i64,
    pub speed_kmh: i64,
    pub mode: String,
    pub attack: i64,
    pub defense: i64,
    pub breakthrough: i64,
    pub component_count: i64,
}

pub fn compute_totals(defs: &Definitions, components: &[ComponentDef]) -> TemplateTotals {
    let mut t = TemplateTotals {
        speed_kmh: i64::MAX,
        ..Default::default()
    };
    let mut modes: Vec<String> = Vec::new();
    for comp in components {
        let ut = match defs.unit_types.get(&comp.r#type) {
            Some(u) if comp.count > 0 => u,
            _ => continue,
        };
        let n = comp.count;
        t.personnel += ut.personnel * n;
        t.fuel_litres_per_day += ut.fuel_litres_per_day * n;
        t.supply_tons_per_day += ut.supply_tons_per_day * n;
        t.training_days = t.training_days.max(ut.training_days);
        t.base_cost_cents += ut.base_cost_cents * n;
        t.attack += ut.combat.attack * n;
        t.defense += ut.combat.defense * n;
        t.breakthrough += ut.combat.breakthrough * n;
        t.speed_kmh = t.speed_kmh.min(ut.mobility.speed_kmh);
        modes.push(ut.mobility.mode.clone());
        for e in &ut.equipment {
            *t.equipment.entry(e.category.clone()).or_insert(0) += e.count * n;
        }
        t.component_count += 1;
    }
    let has = |m: &str| modes.iter().any(|x| x == m);
    t.mode = if has("naval") {
        "naval".into()
    } else if has("air") {
        "air".into()
    } else if has("tracked") {
        "tracked".into()
    } else if has("wheeled") {
        "wheeled".into()
    } else {
        modes.first().cloned().unwrap_or_else(|| "light".into())
    };
    if t.speed_kmh == i64::MAX {
        t.speed_kmh = 0;
    }
    for (cat, qty) in &t.equipment {
        let cheapest = defs
            .models
            .values()
            .filter(|m| &m.category == cat)
            .map(|m| m.cost_cents)
            .min();
        if let Some(c) = cheapest {
            t.estimated_equipment_cost_cents += c * qty;
        }
    }
    t.estimated_cost_cents = t.base_cost_cents + t.estimated_equipment_cost_cents;
    t
}

pub fn validate_template(
    defs: &Definitions,
    components: &[ComponentDef],
    policy: &EquipmentPolicy,
) -> Vec<CmdError> {
    let mut errors = Vec::new();
    if components.is_empty() {
        errors.push(CmdError::new("template.empty_components", ""));
    }
    let mut required: BTreeSet<&str> = BTreeSet::new();
    for c in components {
        match defs.unit_types.get(&c.r#type) {
            None => errors.push(CmdError::new("template.unknown_unit_type", &c.r#type)),
            Some(ut) => {
                if c.count <= 0 {
                    errors.push(CmdError::new("template.bad_count", &c.r#type));
                } else {
                    for e in &ut.equipment {
                        required.insert(&e.category);
                    }
                }
            }
        }
    }
    if policy.category.is_empty() {
        errors.push(CmdError::new("template.policy_required", ""));
    } else if !defs.categories.contains_key(&policy.category) {
        errors.push(CmdError::new("template.unknown_category", &policy.category));
    } else if !required.is_empty() && !required.contains(policy.category.as_str()) {
        errors.push(CmdError::new(
            "template.policy_not_required",
            &policy.category,
        ));
    }
    errors
}

pub fn template_revision<'a>(
    state: &'a CampaignState,
    template_id: &str,
    rev: Option<i64>,
) -> Option<&'a TemplateRevision> {
    let rec = state.templates.get(template_id)?;
    let want = rev.unwrap_or(rec.active_rev);
    rec.revisions
        .iter()
        .find(|r| r.rev == want)
        .or_else(|| rec.revisions.last())
}

pub fn required_equipment(
    state: &CampaignState,
    defs: &Definitions,
    template_id: &str,
    rev: i64,
) -> BTreeMap<String, i64> {
    match template_revision(state, template_id, Some(rev)) {
        Some(r) => compute_totals(defs, &r.components).equipment,
        None => BTreeMap::new(),
    }
}

pub fn formation_required(
    state: &CampaignState,
    defs: &Definitions,
    f: &FormationRec,
) -> BTreeMap<String, i64> {
    required_equipment(state, defs, &f.template_id, f.template_rev)
}

pub fn assigned_by_category(f: &FormationRec) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for (cat, models) in &f.equipment {
        out.insert(cat.clone(), models.values().sum::<i64>());
    }
    out
}

/// Pending deliveries from active contracts: category -> qty.
pub fn pending_deliveries(
    state: &CampaignState,
    tag: &str,
    formation_id: &str,
) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for c in state.contracts.values() {
        if c.status != "active"
            || c.buyer_tag != tag
            || c.destination_formation_id.as_deref() != Some(formation_id)
        {
            continue;
        }
        let pending: i64 = c
            .shipments
            .iter()
            .filter(|s| s.status == "pending")
            .map(|s| s.qty)
            .sum();
        if pending > 0 {
            *out.entry(c.category.clone()).or_insert(0) += pending;
        }
    }
    out
}

pub fn active_modifier_bonus(state: &CampaignState, tag: &str, tick: i64) -> i64 {
    match state.ledger.get(tag) {
        None => 0,
        Some(l) => clamp_i64(
            l.modifiers
                .iter()
                .filter(|m| m.key == "readiness_bonus" && m.until_tick >= tick)
                .map(|m| m.value)
                .sum(),
            -30,
            30,
        ),
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessCategory {
    pub category: String,
    pub required: i64,
    pub assigned: i64,
    pub short: i64,
    pub pending: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessCause {
    pub key: String,
    pub penalty: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outstanding: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub readiness: i64,
    pub equipment_penalty: i64,
    pub supply_penalty: i64,
    pub fuel_penalty: i64,
    pub training_penalty: i64,
    pub modifier_bonus: i64,
    pub causes: Vec<ReadinessCause>,
    pub categories: Vec<ReadinessCategory>,
    pub fully_equipped: bool,
}

/// Readiness = 100 − equipment shortage − supply − fuel − training + active modifiers.
/// Filling equipment removes only the equipment penalty; other causes remain and are itemised.
pub fn formation_readiness(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    tick: i64,
) -> Readiness {
    let Some(ledger) = state.ledger.get(tag) else {
        return Readiness::default();
    };
    let Some(f) = ledger.formations.get(formation_id) else {
        return Readiness::default();
    };
    let req = formation_required(state, defs, f);
    let assigned = assigned_by_category(f);
    let pending = pending_deliveries(state, tag, formation_id);
    let mut total_req = 0i64;
    let mut total_short = 0i64;
    let mut ratio_sum = 0i64;
    let mut cat_count = 0i64;
    let mut categories = Vec::new();
    for (cat, r) in &req {
        if *r <= 0 {
            continue;
        }
        let a = assigned.get(cat).copied().unwrap_or(0);
        let short = (r - a).max(0);
        total_req += r;
        total_short += short;
        // Shortfalls are averaged per category (each category weighted equally), so a missing
        // tank or aircraft is never diluted by thousands of rifles in another category.
        ratio_sum += div_round(short * 10_000, *r);
        cat_count += 1;
        categories.push(ReadinessCategory {
            category: cat.clone(),
            required: *r,
            assigned: a.min(*r),
            short,
            pending: pending.get(cat).copied().unwrap_or(0),
        });
    }
    let short_bps = if cat_count > 0 {
        div_round(ratio_sum, cat_count)
    } else {
        0
    };
    let _ = total_req;
    let equipment_penalty = clamp_i64(apply_bps(short_bps, 45), 0, 45);
    let supply_penalty = clamp_i64(
        apply_bps(10_000 - clamp_i64(f.supply * 100, 0, 10_000), 12),
        0,
        12,
    );
    let fuel_penalty = clamp_i64(
        apply_bps(10_000 - clamp_i64(f.fuel * 100, 0, 10_000), 10),
        0,
        10,
    );
    let training_penalty = clamp_i64(
        apply_bps(10_000 - clamp_i64(f.training * 100, 0, 10_000), 18),
        0,
        18,
    );
    let modifier_bonus = active_modifier_bonus(state, tag, tick);
    let readiness = clamp_i64(
        100 - equipment_penalty - supply_penalty - fuel_penalty - training_penalty + modifier_bonus,
        0,
        100,
    );
    let mut causes = Vec::new();
    if equipment_penalty > 0 {
        causes.push(ReadinessCause {
            key: "equipment".into(),
            penalty: equipment_penalty,
            value: None,
            outstanding: Some(total_short),
        });
    }
    if supply_penalty > 0 {
        causes.push(ReadinessCause {
            key: "supply".into(),
            penalty: supply_penalty,
            value: Some(f.supply),
            outstanding: None,
        });
    }
    if fuel_penalty > 0 {
        causes.push(ReadinessCause {
            key: "fuel".into(),
            penalty: fuel_penalty,
            value: Some(f.fuel),
            outstanding: None,
        });
    }
    if training_penalty > 0 {
        causes.push(ReadinessCause {
            key: "training".into(),
            penalty: training_penalty,
            value: Some(f.training),
            outstanding: None,
        });
    }
    Readiness {
        readiness,
        equipment_penalty,
        supply_penalty,
        fuel_penalty,
        training_penalty,
        modifier_bonus,
        causes,
        categories,
        fully_equipped: total_short == 0,
    }
}

/// WAR.READINESS campaign side: per-country front readiness factor in basis points
/// (`0..=10_000`), the equal-weight average of every formation's readiness (`0..=100` × 100).
/// Countries without formations (or without a campaign ledger) report full readiness 10 000.
/// Equipment shortfalls, outstanding pending deliveries, supply, fuel, training and active
/// decision modifiers all flow through [`formation_readiness`].
pub fn country_readiness_bps(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    tick: i64,
) -> i64 {
    let Some(ledger) = state.ledger.get(tag) else {
        return 10_000;
    };
    if ledger.formations.is_empty() {
        return 10_000;
    }
    let mut sum = 0i64;
    let mut count = 0i64;
    for f in ledger.formations.values() {
        let readiness = formation_readiness(state, defs, tag, &f.id, tick);
        sum += clamp_i64(readiness.readiness, 0, 100);
        count += 1;
    }
    if count == 0 {
        10_000
    } else {
        clamp_i64(div_round(sum * 100, count), 0, 10_000)
    }
}

/// Daily formation dynamics (issue #4):
/// * training accrues toward 100 at `1 + training_level + clamp(training_bonus, 0, 5)` points/day;
/// * supply moves `SUPPLY_ADJUST_PER_DAY` toward the front supply (priority) or state supply from
///   `WorldFacts`, when the engine provides a target;
/// * fuel drains `FUEL_DRAIN_MOVING_PER_DAY` while the country has move/attack map orders.
pub fn step_formations(state: &mut CampaignState, tick: i64, facts: &WorldFacts) {
    let tags: Vec<String> = state.ledger.keys().cloned().collect();
    for tag in tags {
        let training_level = facts
            .training_level
            .get(&tag)
            .copied()
            .unwrap_or(0)
            .clamp(0, 3);
        let training_bonus = crate::events::modifier_total(state, &tag, "training_bonus", tick)
            .clamp(0, TRAINING_BONUS_CAP_PER_DAY);
        let training_rate =
            TRAINING_BASE_PER_DAY + training_level * TRAINING_PER_LEVEL_PER_DAY + training_bonus;
        let supply_target = facts
            .front_supply
            .get(&tag)
            .or_else(|| facts.state_supply.get(&tag))
            .copied()
            .map(|v| clamp_i64(v, 0, 100));
        let moving = state.map.units.values().any(|u| {
            u.tag == tag
                && u.order
                    .as_ref()
                    .map(|o| o.kind == "move" || o.kind == "attack")
                    .unwrap_or(false)
        });
        let Some(ledger) = state.ledger.get_mut(&tag) else {
            continue;
        };
        for f in ledger.formations.values_mut() {
            f.training = clamp_i64(f.training + training_rate, 0, 100);
            if let Some(target) = supply_target {
                if f.supply < target {
                    f.supply = (f.supply + SUPPLY_ADJUST_PER_DAY).min(target);
                } else if f.supply > target {
                    f.supply = (f.supply - SUPPLY_ADJUST_PER_DAY).max(target);
                }
            }
            if moving {
                f.fuel -= FUEL_DRAIN_MOVING_PER_DAY;
            }
            f.training = clamp_i64(f.training, 0, 100);
            f.supply = clamp_i64(f.supply, 0, 100);
            f.fuel = clamp_i64(f.fuel, 0, 100);
        }
    }
}

/// Budget cost in cents to refill a formation's supply and fuel to 100.
pub fn resupply_cost_cents(f: &FormationRec) -> i64 {
    let supply_missing = (100 - f.supply.clamp(0, 100)).max(0);
    let fuel_missing = (100 - f.fuel.clamp(0, 100)).max(0);
    supply_missing * RESUPPLY_SUPPLY_CENTS_PER_POINT + fuel_missing * RESUPPLY_FUEL_CENTS_PER_POINT
}

/// `resupply_formation` — buy missing supply and fuel points from the campaign budget.
pub fn resupply_formation(
    state: &mut CampaignState,
    args: &serde_json::Value,
) -> Result<serde_json::Value, CmdError> {
    let tag = crate::engine::arg_s(args, "tag")?.to_string();
    let fid = crate::engine::arg_s(args, "formation")?.to_string();
    let Some(ledger) = state.ledger.get_mut(&tag) else {
        return Err(CmdError::new("country.unknown", &tag));
    };
    let Some(f) = ledger.formations.get(&fid) else {
        return Err(CmdError::new("formation.unknown", &fid));
    };
    let cost = resupply_cost_cents(f);
    if ledger.budget_cents < cost {
        return Err(CmdError::new(
            "resupply.insufficient_budget",
            &format!("cost {cost}"),
        ));
    }
    ledger.budget_cents -= cost;
    let f = ledger.formations.get_mut(&fid).expect("checked above");
    f.supply = 100;
    f.fuel = 100;
    Ok(serde_json::json!({
        "ok": true,
        "costCents": cost,
        "supply": f.supply,
        "fuel": f.fuel,
    }))
}

/// State version 3 → 4 migration: clamp legacy formation training/supply/fuel to 0..=100;
/// dynamics start from those stored values on the next campaign day.
pub fn migrate_v4(state: &mut CampaignState) {
    for ledger in state.ledger.values_mut() {
        for f in ledger.formations.values_mut() {
            f.training = clamp_i64(f.training, 0, 100);
            f.supply = clamp_i64(f.supply, 0, 100);
            f.fuel = clamp_i64(f.fuel, 0, 100);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Mutations (called from the command dispatcher)
// ---------------------------------------------------------------------------------------------

fn ledger_mut<'a>(
    state: &'a mut CampaignState,
    tag: &str,
) -> Result<&'a mut crate::state::CountryLedger, CmdError> {
    state
        .ledger
        .get_mut(tag)
        .ok_or_else(|| CmdError::new("country.unknown", tag))
}

pub fn create_template(
    state: &mut CampaignState,
    defs: &Definitions,
    by_tag: Option<&str>,
    components: Vec<ComponentDef>,
    policy: EquipmentPolicy,
    custom_name: Option<String>,
) -> Result<String, CmdError> {
    let mut errors = validate_template(defs, &components, &policy);
    if let Some(t) = by_tag {
        match state.ledger.get(t) {
            None => errors.push(CmdError::new("country.unknown", t)),
            Some(ledger) => {
                for comp in &components {
                    if let Some(ut) = defs.unit_types.get(&comp.r#type) {
                        if let Some(tech) = &ut.requires_tech {
                            if !ledger.techs.iter().any(|x| x == tech) {
                                errors.push(CmdError::new("template.tech_locked", tech));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(e) = errors.into_iter().next() {
        return Err(e);
    }
    state.seq += 1;
    let id = format!("template.user.{}", state.seq);
    let rev = TemplateRevision {
        rev: 1,
        label: "r1".into(),
        created_tick: state.last_tick,
        components,
        equipment_policy: policy.clone(),
    };
    state.templates.insert(
        id.clone(),
        TemplateRec {
            id: id.clone(),
            name_key: None,
            custom_name: custom_name.filter(|s| !s.trim().is_empty()),
            available_from: defs.manifest.start_date.clone(),
            tags: vec!["custom".into()],
            equipment_policy: policy,
            revisions: vec![rev],
            active_rev: 1,
            retired: false,
            created_by: by_tag.map(|s| s.to_string()),
        },
    );
    state.push_log(
        state.last_tick,
        by_tag,
        "template.created",
        &[("id", id.clone())],
    );
    Ok(id)
}

pub fn duplicate_template(
    state: &mut CampaignState,
    defs: &Definitions,
    template_id: &str,
    by_tag: Option<&str>,
) -> Result<String, CmdError> {
    let src = state
        .templates
        .get(template_id)
        .cloned()
        .ok_or_else(|| CmdError::new("template.unknown", template_id))?;
    let active = src
        .revisions
        .iter()
        .find(|r| r.rev == src.active_rev)
        .or_else(|| src.revisions.last())
        .cloned()
        .unwrap_or_default();
    let base = src.custom_name.clone().unwrap_or_else(|| src.id.clone());
    create_template(
        state,
        defs,
        by_tag,
        active.components,
        active.equipment_policy,
        Some(format!("{base} (copy)")),
    )
}

pub fn rename_template(
    state: &mut CampaignState,
    template_id: &str,
    custom_name: &str,
) -> Result<(), CmdError> {
    let rec = state
        .templates
        .get_mut(template_id)
        .ok_or_else(|| CmdError::new("template.unknown", template_id))?;
    let name = custom_name.trim();
    if name.is_empty() {
        return Err(CmdError::new("template.name_empty", ""));
    }
    rec.custom_name = Some(name.to_string());
    Ok(())
}

pub fn revise_template(
    state: &mut CampaignState,
    defs: &Definitions,
    template_id: &str,
    components: Vec<ComponentDef>,
    policy: EquipmentPolicy,
    label: Option<String>,
) -> Result<i64, CmdError> {
    let rec = state
        .templates
        .get(template_id)
        .cloned()
        .ok_or_else(|| CmdError::new("template.unknown", template_id))?;
    if rec.retired {
        return Err(CmdError::new("template.retired", template_id));
    }
    if let Some(e) = validate_template(defs, &components, &policy)
        .into_iter()
        .next()
    {
        return Err(e);
    }
    let tick = state.last_tick;
    let rec = state.templates.get_mut(template_id).expect("checked");
    let rev = rec.revisions.iter().map(|r| r.rev).max().unwrap_or(0) + 1;
    rec.revisions.push(TemplateRevision {
        rev,
        label: label
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("r{rev}")),
        created_tick: tick,
        components,
        equipment_policy: policy.clone(),
    });
    rec.active_rev = rev;
    rec.equipment_policy = policy;
    state.push_log(
        tick,
        None,
        "template.revised",
        &[("id", template_id.to_string()), ("rev", rev.to_string())],
    );
    Ok(rev)
}

pub fn retire_template(state: &mut CampaignState, template_id: &str) -> Result<(), CmdError> {
    let rec = state
        .templates
        .get_mut(template_id)
        .ok_or_else(|| CmdError::new("template.unknown", template_id))?;
    rec.retired = true;
    Ok(())
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RevisionDelta {
    pub category: String,
    pub required_before: i64,
    pub required_after: i64,
    pub assigned: i64,
    pub surplus_model_qty: Vec<(String, i64)>,
    pub shortage_after: i64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RevisionPreview {
    pub formation_id: String,
    pub from_rev: i64,
    pub to_rev: i64,
    pub deltas: Vec<RevisionDelta>,
}

/// Which assigned models would return to the stockpile (and which shortages remain) if `to_rev`
/// were applied to this formation. Matches `apply_revision` exactly.
pub fn preview_revision(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    to_rev: i64,
) -> Result<RevisionPreview, CmdError> {
    let ledger = state
        .ledger
        .get(tag)
        .ok_or_else(|| CmdError::new("country.unknown", tag))?;
    let f = ledger
        .formations
        .get(formation_id)
        .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
    let rec = state
        .templates
        .get(&f.template_id)
        .ok_or_else(|| CmdError::new("template.unknown", &f.template_id))?;
    if !rec.revisions.iter().any(|r| r.rev == to_rev) {
        return Err(CmdError::new(
            "template.revision_unknown",
            &format!("{}@{}", f.template_id, to_rev),
        ));
    }
    let before = formation_required(state, defs, f);
    let after = required_equipment(state, defs, &f.template_id, to_rev);
    let cats: BTreeSet<String> = before.keys().chain(after.keys()).cloned().collect();
    let mut deltas = Vec::new();
    for cat in cats {
        let req_before = before.get(&cat).copied().unwrap_or(0);
        let req_after = after.get(&cat).copied().unwrap_or(0);
        let models = f.equipment.get(&cat);
        let assigned: i64 = models.map(|m| m.values().sum()).unwrap_or(0);
        let mut surplus = (assigned - req_after).max(0);
        let mut remaining: Vec<(String, i64)> = models
            .map(|m| m.iter().map(|(k, v)| (k.clone(), *v)).collect())
            .unwrap_or_default();
        remaining.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut surplus_model_qty = Vec::new();
        for (model, qty) in remaining {
            if surplus <= 0 {
                break;
            }
            let take = qty.min(surplus);
            if take > 0 {
                surplus_model_qty.push((model, take));
                surplus -= take;
            }
        }
        let shortage_after = (req_after - assigned.min(req_after)).max(0);
        deltas.push(RevisionDelta {
            category: cat,
            required_before: req_before,
            required_after: req_after,
            assigned,
            surplus_model_qty,
            shortage_after,
        });
    }
    Ok(RevisionPreview {
        formation_id: formation_id.into(),
        from_rev: f.template_rev,
        to_rev,
        deltas,
    })
}

pub fn apply_revision(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    to_rev: i64,
) -> Result<RevisionPreview, CmdError> {
    let preview = preview_revision(state, defs, tag, formation_id, to_rev)?;
    let ledger = ledger_mut(state, tag)?;
    let f = ledger
        .formations
        .get_mut(formation_id)
        .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
    for d in &preview.deltas {
        for (model, qty) in &d.surplus_model_qty {
            if let Some(models) = f.equipment.get_mut(&d.category) {
                let have = models.get(model).copied().unwrap_or(0);
                let take = have.min(*qty);
                if take > 0 {
                    if have - take <= 0 {
                        models.remove(model);
                    } else {
                        models.insert(model.clone(), have - take);
                    }
                    *ledger.stockpile.entry(model.clone()).or_insert(0) += take;
                }
            }
        }
        if f.equipment
            .get(&d.category)
            .map(|m| m.is_empty())
            .unwrap_or(false)
        {
            f.equipment.remove(&d.category);
        }
    }
    f.template_rev = to_rev;
    state.push_log(
        state.last_tick,
        Some(tag),
        "formation.revised",
        &[
            ("id", formation_id.to_string()),
            ("rev", to_rev.to_string()),
        ],
    );
    Ok(preview)
}

pub fn create_formation(
    state: &mut CampaignState,
    tag: &str,
    template_id: &str,
    custom_name: Option<String>,
) -> Result<String, CmdError> {
    let rec = state
        .templates
        .get(template_id)
        .cloned()
        .ok_or_else(|| CmdError::new("template.unknown", template_id))?;
    if rec.retired {
        return Err(CmdError::new("template.retired", template_id));
    }
    let ledger = ledger_mut(state, tag)?;
    ledger.formation_seq += 1;
    let id = format!(
        "formation.{}.{}",
        tag.to_ascii_lowercase(),
        ledger.formation_seq
    );
    ledger.formations.insert(
        id.clone(),
        FormationRec {
            id: id.clone(),
            name_key: None,
            custom_name: custom_name.filter(|s| !s.trim().is_empty()),
            tag: tag.to_string(),
            template_id: template_id.to_string(),
            template_rev: rec.active_rev,
            equipment: BTreeMap::new(),
            training: NEW_FORMATION_TRAINING,
            supply: 100,
            fuel: 100,
        },
    );
    state.push_log(
        state.last_tick,
        Some(tag),
        "formation.created",
        &[("id", id.clone())],
    );
    Ok(id)
}

pub fn assign_equipment(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    model_id: &str,
    qty: i64,
) -> Result<(), CmdError> {
    let model = resolve_equipment(state, defs, model_id)
        .ok_or_else(|| CmdError::new("equipment.unknown", model_id))?;
    if qty <= 0 {
        return Err(CmdError::new("equipment.bad_quantity", ""));
    }
    if let Some(tech) = &model.requires_tech {
        if !state
            .ledger
            .get(tag)
            .map(|l| l.techs.iter().any(|t| t == tech))
            .unwrap_or(false)
        {
            return Err(CmdError::new("equipment.tech_locked", tech));
        }
    }
    let ledger = ledger_mut(state, tag)?;
    let have = ledger.stockpile.get(model_id).copied().unwrap_or(0);
    if have < qty {
        return Err(CmdError::new(
            "equipment.insufficient_reserve",
            &format!("{model_id}: have {have}, need {qty}"),
        ));
    }
    if have - qty <= 0 {
        ledger.stockpile.remove(model_id);
    } else {
        ledger.stockpile.insert(model_id.to_string(), have - qty);
    }
    let f = ledger
        .formations
        .get_mut(formation_id)
        .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
    *f.equipment
        .entry(model.category.clone())
        .or_default()
        .entry(model_id.to_string())
        .or_insert(0) += qty;
    Ok(())
}

pub fn unassign_equipment(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    model_id: &str,
    qty: i64,
) -> Result<(), CmdError> {
    let model = resolve_equipment(state, defs, model_id)
        .ok_or_else(|| CmdError::new("equipment.unknown", model_id))?;
    if qty <= 0 {
        return Err(CmdError::new("equipment.bad_quantity", ""));
    }
    let ledger = ledger_mut(state, tag)?;
    let f = ledger
        .formations
        .get_mut(formation_id)
        .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
    let have = f
        .equipment
        .get(&model.category)
        .and_then(|m| m.get(model_id))
        .copied()
        .unwrap_or(0);
    if have < qty {
        return Err(CmdError::new(
            "equipment.not_assigned",
            &format!("{model_id}: have {have}, need {qty}"),
        ));
    }
    let models = f.equipment.get_mut(&model.category).expect("checked");
    if have - qty <= 0 {
        models.remove(model_id);
    } else {
        models.insert(model_id.to_string(), have - qty);
    }
    if models.is_empty() {
        f.equipment.remove(&model.category);
    }
    *ledger.stockpile.entry(model_id.to_string()).or_insert(0) += qty;
    Ok(())
}

/// Fill a formation's shortages from the country reserve, largest matching stockpile first.
pub fn auto_fill_formation(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
) -> Result<i64, CmdError> {
    let (req, assigned) = {
        let ledger = state
            .ledger
            .get(tag)
            .ok_or_else(|| CmdError::new("country.unknown", tag))?;
        let f = ledger
            .formations
            .get(formation_id)
            .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
        (formation_required(state, defs, f), assigned_by_category(f))
    };
    let mut remaining_short = 0i64;
    for (cat, need) in &req {
        let mut short = (need - assigned.get(cat).copied().unwrap_or(0)).max(0);
        if short <= 0 {
            continue;
        }
        loop {
            if short <= 0 {
                break;
            }
            let best = {
                let stock = state
                    .ledger
                    .get(tag)
                    .map(|l| l.stockpile.clone())
                    .unwrap_or_default();
                let mut cands: Vec<(String, i64)> = stock
                    .into_iter()
                    .filter(|(m, q)| {
                        *q > 0
                            && resolve_equipment(state, defs, m)
                                .map(|d| &d.category == cat)
                                .unwrap_or(false)
                    })
                    .collect();
                cands.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                cands.into_iter().next()
            };
            let Some((model, have)) = best else { break };
            let take = short.min(have);
            assign_equipment(state, defs, tag, formation_id, &model, take)?;
            short -= take;
        }
        remaining_short += short;
    }
    Ok(remaining_short)
}

pub fn formation_count_for(state: &CampaignState, tag: &str) -> i64 {
    state
        .ledger
        .get(tag)
        .map(|l| l.formations.len() as i64)
        .unwrap_or(0)
}
