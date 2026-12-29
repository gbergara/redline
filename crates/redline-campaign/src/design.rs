//! Designers (fighters, helicopters, armor, naval): compatible modules, derived trade-offs,
//! named revisions, prototypes, weekly production lines, refits, exports and retirement.

use crate::defs::{
    Definitions, DesignerDef, EquipmentDef, ModuleDef, PlatformDef, SourceRef, date_at, is_date,
};
use crate::force::assigned_by_category;
use crate::state::{
    CampaignState, CmdError, DesignRec, DesignStats, LineRec, apply_bps, clamp_i64, div_round,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn stat_keys(category: &str) -> &'static [&'static str] {
    crate::defs::stat_keys(category)
}

pub fn compute_design_stats(
    defs: &Definitions,
    platform: &PlatformDef,
    modules: &BTreeMap<String, String>,
) -> DesignStats {
    let mut stats: BTreeMap<String, i64> = BTreeMap::new();
    for k in stat_keys(&platform.category) {
        stats.insert(
            (*k).to_string(),
            platform.base_stats.get(*k).copied().unwrap_or(0),
        );
    }
    let (mut cost_pct, mut upkeep_pct, mut build_pct, mut weight) = (0i64, 0i64, 0i64, 0i64);
    for (slot, mid) in modules {
        let Some(m) = defs.modules.get(mid) else {
            continue;
        };
        if &m.slot != slot {
            continue;
        }
        weight += m.weight;
        for (k, v) in &m.effects {
            match k.as_str() {
                "cost_pct" => cost_pct += v,
                "upkeep_pct" => upkeep_pct += v,
                "build_pct" => build_pct += v,
                other => {
                    if let Some(cur) = stats.get_mut(other) {
                        *cur += v;
                    }
                }
            }
        }
    }
    let base_cost = platform.base_stats.get("cost_cents").copied().unwrap_or(0);
    let base_upkeep = platform
        .base_stats
        .get("upkeep_cents_per_day")
        .copied()
        .unwrap_or(0);
    let base_build = platform.base_stats.get("build_days").copied().unwrap_or(1);
    DesignStats {
        stats,
        cost_cents: apply_bps(base_cost, 10_000 + cost_pct * 100).max(0),
        upkeep_cents_per_day: apply_bps(base_upkeep, 10_000 + upkeep_pct * 100).max(0),
        build_days: apply_bps(base_build, 10_000 + build_pct * 100).max(1),
        total_weight: weight,
    }
}

pub fn design_mission_power(category: &str, stats: &BTreeMap<String, i64>) -> i64 {
    let s = |k: &str| stats.get(k).copied().unwrap_or(0);
    match category {
        "equipment.fighter" => {
            s("speed") + s("payload") + s("detection") + s("range") - s("maintenance") / 2
        }
        "equipment.helicopter" => {
            s("payload") + s("detection") + s("range") + s("speed") - s("maintenance") / 2
        }
        "equipment.mbt" => {
            s("firepower") + s("protection") + s("mobility") / 2 - s("supply_demand") / 3
        }
        "equipment.frigate" => {
            s("firepower") + s("survivability") + s("detection") + s("endurance") + s("speed") / 2
        }
        _ => 0,
    }
}

pub fn validate_design(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    designer_id: &str,
    platform_id: &str,
    modules: &BTreeMap<String, String>,
    tick: i64,
) -> Vec<CmdError> {
    let mut errors = Vec::new();
    let Some(ledger) = state.ledger.get(tag) else {
        return vec![CmdError::new("country.unknown", tag)];
    };
    let Some(designer) = defs.designers.get(designer_id) else {
        return vec![CmdError::new("designer.unknown", designer_id)];
    };
    if !ledger.designers.contains(&designer.id) {
        errors.push(CmdError::new("designer.not_owned", &designer.id));
    }
    if let Some(t) = &designer.requires_tech {
        if !ledger.techs.contains(t) {
            errors.push(CmdError::new("designer.tech_locked", t));
        }
    }
    let Some(platform) = defs.platforms.get(platform_id) else {
        errors.push(CmdError::new("platform.unknown", platform_id));
        return errors;
    };
    if platform.designer_id != designer.id {
        errors.push(CmdError::new("platform.not_owned", &platform.id));
    }
    if let Some(base) = defs.models.get(&platform.base_model) {
        if let Some(t) = &base.requires_tech {
            if !ledger.techs.contains(t) {
                errors.push(CmdError::new("equipment.tech_locked", t));
            }
        }
    }
    let today = date_at(defs, tick);
    let mut weight = 0i64;
    for (slot, mid) in modules {
        let Some(m) = defs.modules.get(mid) else {
            errors.push(CmdError::new("module.unknown", mid));
            continue;
        };
        if m.category != platform.category {
            errors.push(CmdError::new(
                "module.incompatible",
                &format!("{mid} is {}, platform is {}", m.category, platform.category),
            ));
        }
        if !platform.allowed_modules.contains(mid) {
            errors.push(CmdError::new(
                "module.incompatible",
                &format!("{mid} is not compatible with {}", platform.id),
            ));
        }
        if !platform.slots.contains(&m.slot) {
            errors.push(CmdError::new(
                "module.incompatible",
                &format!("{mid} slot {} is not on {}", m.slot, platform.id),
            ));
        }
        if &m.slot != slot {
            errors.push(CmdError::new(
                "module.wrong_slot",
                &format!("{mid} belongs to slot {}, not {slot}", m.slot),
            ));
        }
        if let Some(t) = &m.requires_tech {
            if !ledger.techs.contains(t) {
                errors.push(CmdError::new(
                    "module.tech_locked",
                    &format!("{mid} requires {t}"),
                ));
            }
        }
        if !is_date(&m.available_from) || m.available_from.as_str() > today.as_str() {
            errors.push(CmdError::new(
                "module.not_available",
                &format!(
                    "{mid} available from {} (campaign date {today})",
                    m.available_from
                ),
            ));
        }
        weight += m.weight;
    }
    if weight > platform.max_weight {
        errors.push(CmdError::new(
            "design.weight_exceeded",
            &format!("{weight}/{}", platform.max_weight),
        ));
    }
    errors
}

pub fn active_design_count(state: &CampaignState, designer_id: &str) -> usize {
    state
        .designs
        .values()
        .filter(|d| d.designer_id == designer_id && d.status != "retired")
        .count()
}

pub fn create_design(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    input: CreateDesignInput,
    tick: i64,
) -> Result<String, CmdError> {
    let mut errors = validate_design(
        state,
        defs,
        tag,
        &input.designer_id,
        &input.platform_id,
        &input.modules,
        tick,
    );
    if let Some(designer) = defs.designers.get(&input.designer_id) {
        if active_design_count(state, &designer.id) as i64 >= designer.capacity {
            errors.push(CmdError::new(
                "designer.capacity",
                &format!(
                    "{} supports {} active design(s)",
                    designer.id, designer.capacity
                ),
            ));
        }
    }
    if let Some(e) = errors.into_iter().next() {
        return Err(e);
    }
    let platform = defs.platforms.get(&input.platform_id).expect("validated");
    let parent = input
        .base_design_id
        .as_ref()
        .and_then(|id| state.designs.get(id))
        .cloned();
    let rev = parent.as_ref().map(|p| p.rev + 1).unwrap_or(1);
    let stats = compute_design_stats(defs, platform, &input.modules);
    state.seq += 1;
    let id = format!("design.{}", state.seq);
    let label = input
        .label
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            let tail = platform.name_key.rsplit('.').next().unwrap_or("design");
            format!("{tail} r{rev}")
        });
    state.designs.insert(
        id.clone(),
        DesignRec {
            id: id.clone(),
            tag: tag.to_string(),
            designer_id: input.designer_id,
            platform_id: input.platform_id,
            category: platform.category.clone(),
            modules: input.modules,
            rev,
            label: label.clone(),
            base_design_id: parent.map(|p| p.id),
            stats,
            status: "prototype".into(),
            created_tick: tick,
            exportable: false,
            produced: 0,
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "design.prototyped",
        &[("id", id.clone()), ("label", label)],
    );
    Ok(id)
}

pub struct CreateDesignInput {
    pub designer_id: String,
    pub platform_id: String,
    pub modules: BTreeMap<String, String>,
    pub label: Option<String>,
    pub base_design_id: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn upgrade_design(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    design_id: &str,
    modules: Option<BTreeMap<String, String>>,
    add_modules: BTreeMap<String, String>,
    label: Option<String>,
    tick: i64,
) -> Result<String, CmdError> {
    let parent = state
        .designs
        .get(design_id)
        .cloned()
        .ok_or_else(|| CmdError::new("design.unknown", design_id))?;
    if parent.tag != tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    if parent.status == "retired" {
        return Err(CmdError::new("design.retired", design_id));
    }
    let mut mods = modules.unwrap_or_else(|| parent.modules.clone());
    for (k, v) in add_modules {
        mods.insert(k, v);
    }
    let default_label = format!("{} r{}", parent.label, parent.rev + 1);
    create_design(
        state,
        defs,
        tag,
        CreateDesignInput {
            designer_id: parent.designer_id,
            platform_id: parent.platform_id,
            modules: mods,
            label: Some(label.unwrap_or(default_label)),
            base_design_id: Some(parent.id),
        },
        tick,
    )
}

pub fn retire_design(
    state: &mut CampaignState,
    tag: &str,
    design_id: &str,
) -> Result<(), CmdError> {
    let Some(d) = state.designs.get(design_id) else {
        return Err(CmdError::new("design.unknown", design_id));
    };
    if d.tag != tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    if let Some(d) = state.designs.get_mut(design_id) {
        d.status = "retired".into();
    }
    for line in state.lines.values_mut() {
        if line.design_id == design_id {
            line.active = false;
        }
    }
    state
        .design_offers
        .retain(|_, o| o.design_id.as_deref() != Some(design_id));
    state.push_log(
        state.last_tick,
        Some(tag),
        "design.retired",
        &[("id", design_id.to_string())],
    );
    Ok(())
}

pub fn set_exportable(
    state: &mut CampaignState,
    tag: &str,
    design_id: &str,
    exportable: bool,
) -> Result<(), CmdError> {
    let d = state
        .designs
        .get_mut(design_id)
        .ok_or_else(|| CmdError::new("design.unknown", design_id))?;
    if d.tag != tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    d.exportable = exportable;
    if !exportable {
        state
            .design_offers
            .retain(|_, o| o.design_id.as_deref() != Some(design_id));
    }
    Ok(())
}

/// Industrial capacity and production efficiency constants (issue #10).
/// FormulaIds: `CAMPAIGN.PROD_CAPACITY`, `CAMPAIGN.PROD_RAMP`, `CAMPAIGN.PROD_CONVERSION`.
pub const CAPACITY_BASE_MIN: i64 = 5;
pub const CAPACITY_GDP_STEP_MUSD: i64 = 300_000;
pub const CAPACITY_BASE_MAX: i64 = 14;
pub const FACTORY_CAPACITY_UNITS: i64 = 2;
pub const SUPPLY_HUB_CAPACITY_UNITS: i64 = 1;
pub const LINE_START_EFFICIENCY_BPS: i64 = 4_000;
pub const LINE_RAMP_STEP_BPS: i64 = 2_000;
pub const LINE_REACTIVATE_DROP_BPS: i64 = 2_000;
pub const LINE_SWITCH_MAX_EFFICIENCY_BPS: i64 = 6_000;
pub const LINE_CONVERSION_COST_BPS: i64 = 2_500;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndustrialStatus {
    pub base_capacity: i64,
    pub factory_count: i64,
    pub supply_hub_count: i64,
    pub building_capacity: i64,
    pub capacity: i64,
    pub requested: i64,
    pub allocated: i64,
    pub allocations: BTreeMap<String, i64>,
}

/// Base industrial capacity from the country's starting economy (GDP in million USD):
/// `clamp(5 + gdp_musd / 300 000, 5, 14)` units/week. FormulaId: `CAMPAIGN.PROD_CAPACITY`.
pub fn base_capacity(defs: &Definitions, tag: &str) -> i64 {
    let gdp = defs
        .countries
        .values()
        .find(|c| c.tag == tag)
        .map(|c| c.start.gdp_musd)
        .unwrap_or(0);
    clamp_i64(
        CAPACITY_BASE_MIN + gdp / CAPACITY_GDP_STEP_MUSD,
        CAPACITY_BASE_MIN,
        CAPACITY_BASE_MAX,
    )
}

/// Output of a line for one weekly batch at the given efficiency (rounded half up, minimum 1
/// when the line holds at least one allocated unit). Never exceeds the allocated capacity.
pub fn line_output_units(allocated: i64, efficiency_bps: i64) -> i64 {
    if allocated <= 0 {
        return 0;
    }
    let eff = efficiency_bps.clamp(0, 10_000);
    div_round(allocated.saturating_mul(eff), 10_000).max(1)
}

/// Per-country industrial capacity and the weekly allocation of capacity across active lines.
/// Active lines request `units_per_week`; when total requests exceed capacity, capacity is split
/// proportionally by largest remainder with line-id tie-break, so the sum of allocations never
/// exceeds capacity. Completed factories add +2 and supply hubs +1 capacity each.
/// FormulaId: `CAMPAIGN.PROD_CAPACITY`.
pub fn industrial_status(state: &CampaignState, defs: &Definitions, tag: &str) -> IndustrialStatus {
    let mut factory_count = 0i64;
    let mut supply_hub_count = 0i64;
    for c in state.constructions.values() {
        if c.tag != tag || c.status != "complete" {
            continue;
        }
        match c.kind.as_str() {
            "factory" => factory_count += 1,
            "supply_hub" => supply_hub_count += 1,
            _ => {}
        }
    }
    let building_capacity =
        factory_count * FACTORY_CAPACITY_UNITS + supply_hub_count * SUPPLY_HUB_CAPACITY_UNITS;
    let base = base_capacity(defs, tag);
    let capacity = base + building_capacity;
    let mut allocations: BTreeMap<String, i64> = BTreeMap::new();
    let mut requested = 0i64;
    let mut active: Vec<(String, i64)> = Vec::new();
    for (id, l) in &state.lines {
        if l.tag == tag && l.active && l.units_per_week > 0 {
            requested += l.units_per_week;
            active.push((id.clone(), l.units_per_week));
        }
    }
    if requested <= capacity {
        for (id, rate) in &active {
            allocations.insert(id.clone(), *rate);
        }
    } else if requested > 0 {
        let mut remainders: Vec<(i64, String)> = Vec::new();
        let mut assigned = 0i64;
        for (id, rate) in &active {
            let num = rate.saturating_mul(capacity);
            let share = num / requested;
            allocations.insert(id.clone(), share);
            assigned += share;
            remainders.push((num % requested, id.clone()));
        }
        remainders.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut left = (capacity - assigned).max(0);
        for (_, id) in remainders {
            if left <= 0 {
                break;
            }
            if let Some(slot) = allocations.get_mut(&id) {
                *slot += 1;
                left -= 1;
            }
        }
    }
    let allocated = allocations.values().sum();
    IndustrialStatus {
        base_capacity: base,
        factory_count,
        supply_hub_count,
        building_capacity,
        capacity,
        requested,
        allocated,
        allocations,
    }
}

/// `switch_line` — retarget an existing line to another design of the same country, paying a
/// conversion cost of 25% of the new design's unit cost and partially resetting efficiency to
/// at most 60%. FormulaId: `CAMPAIGN.PROD_CONVERSION`.
pub fn switch_line(
    state: &mut CampaignState,
    tag: &str,
    line_id: &str,
    design_id: &str,
    tick: i64,
) -> Result<Value, CmdError> {
    let line = state
        .lines
        .get(line_id)
        .cloned()
        .ok_or_else(|| CmdError::new("line.unknown", line_id))?;
    if line.tag != tag {
        return Err(CmdError::new("line.not_owned", line_id));
    }
    if line.design_id == design_id {
        return Err(CmdError::new("line.same_design", design_id));
    }
    let design = state
        .designs
        .get(design_id)
        .cloned()
        .ok_or_else(|| CmdError::new("design.unknown", design_id))?;
    if design.tag != tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    if design.status == "retired" {
        return Err(CmdError::new("design.retired", design_id));
    }
    let conversion = apply_bps(design.stats.cost_cents, LINE_CONVERSION_COST_BPS).max(0);
    let old_label = state
        .designs
        .get(&line.design_id)
        .map(|d| d.label.clone())
        .unwrap_or_else(|| line.design_id.clone());
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    if ledger.budget_cents < conversion {
        return Err(CmdError::new(
            "line.conversion_funds",
            &format!("need {conversion} cents"),
        ));
    }
    ledger.budget_cents -= conversion;
    let efficiency = line
        .efficiency_bps
        .clamp(LINE_START_EFFICIENCY_BPS, 10_000)
        .min(LINE_SWITCH_MAX_EFFICIENCY_BPS);
    if let Some(l) = state.lines.get_mut(line_id) {
        l.design_id = design_id.to_string();
        l.efficiency_bps = efficiency;
        l.active = true;
        l.paid_cents += conversion;
    }
    if let Some(old) = state.designs.get_mut(&line.design_id) {
        if old.status == "production" {
            old.status = "prototype".into();
        }
    }
    if let Some(new) = state.designs.get_mut(design_id) {
        new.status = "production".into();
    }
    state.push_log(
        tick,
        Some(tag),
        "line.converted",
        &[
            ("from", old_label),
            ("design", design.label),
            ("cost", conversion.to_string()),
        ],
    );
    Ok(json!({
        "ok": true,
        "conversionCents": conversion,
        "efficiencyBps": efficiency,
    }))
}

pub fn start_production(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    design_id: &str,
    units_per_week: i64,
    tick: i64,
) -> Result<String, CmdError> {
    let d = state
        .designs
        .get(design_id)
        .cloned()
        .ok_or_else(|| CmdError::new("design.unknown", design_id))?;
    if d.tag != tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    if d.status == "retired" {
        return Err(CmdError::new("design.retired", design_id));
    }
    if state
        .lines
        .values()
        .any(|l| l.design_id == design_id && l.active)
    {
        return Err(CmdError::new("line.exists", design_id));
    }
    let Some(ledger) = state.ledger.get(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    if ledger.budget_cents < d.stats.cost_cents {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {} cents for the first unit", d.stats.cost_cents),
        ));
    }
    let rate = clamp_i64(units_per_week, 1, 50);
    if let Some(dm) = state.designs.get_mut(design_id) {
        dm.status = "production".into();
    }
    state.seq += 1;
    let id = format!("line.{}", state.seq);
    state.lines.insert(
        id.clone(),
        LineRec {
            id: id.clone(),
            tag: tag.to_string(),
            design_id: design_id.to_string(),
            units_per_week: rate,
            active: true,
            started_tick: tick,
            produced: 0,
            paid_cents: 0,
            efficiency_bps: LINE_START_EFFICIENCY_BPS,
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "line.started",
        &[("design", d.label), ("rate", rate.to_string())],
    );
    let _ = defs;
    Ok(id)
}

pub fn set_line_rate(
    state: &mut CampaignState,
    tag: &str,
    line_id: &str,
    units_per_week: i64,
) -> Result<(), CmdError> {
    let line = state
        .lines
        .get_mut(line_id)
        .ok_or_else(|| CmdError::new("line.unknown", line_id))?;
    if line.tag != tag {
        return Err(CmdError::new("line.not_owned", line_id));
    }
    let design = state
        .designs
        .get(&line.design_id)
        .ok_or_else(|| CmdError::new("design.unknown", &line.design_id))?;
    if design.status == "retired" {
        return Err(CmdError::new("design.retired", &line.design_id));
    }
    let was_active = line.active;
    line.units_per_week = clamp_i64(units_per_week, 1, 50);
    line.active = true;
    if !was_active {
        line.efficiency_bps = line
            .efficiency_bps
            .saturating_sub(LINE_REACTIVATE_DROP_BPS)
            .max(LINE_START_EFFICIENCY_BPS);
    }
    Ok(())
}

pub fn stop_line(state: &mut CampaignState, tag: &str, line_id: &str) -> Result<(), CmdError> {
    let line = state
        .lines
        .get_mut(line_id)
        .ok_or_else(|| CmdError::new("line.unknown", line_id))?;
    if line.tag != tag {
        return Err(CmdError::new("line.not_owned", line_id));
    }
    line.active = false;
    Ok(())
}

/// Weekly production: on every 7th day after the line started, build up to the line's
/// capacity allocation scaled by its current efficiency (rounded half up, at least one unit
/// when allocated capacity is positive) that the country can afford. Lines start at 40%
/// efficiency and gain +20 percentage points after each weekly batch up to 100%. Modified design
/// revisions produce their own dynamic model id (`design:<designId>`); unmodified revisions (no
/// fitted modules) still produce the platform's YAML base model id. Old models stay in service
/// in the reserve and in formations.
pub fn step_production(state: &mut CampaignState, defs: &Definitions, tick: i64) {
    let tags: BTreeSet<String> = state
        .lines
        .values()
        .filter(|l| l.active)
        .map(|l| l.tag.clone())
        .collect();
    let mut allocations_by_tag: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for tag in &tags {
        let status = industrial_status(state, defs, tag);
        allocations_by_tag.insert(tag.clone(), status.allocations);
    }
    let ids: Vec<String> = state.lines.keys().cloned().collect();
    for id in ids {
        let Some(line) = state.lines.get(&id).cloned() else {
            continue;
        };
        if !line.active || tick <= line.started_tick || (tick - line.started_tick) % 7 != 0 {
            continue;
        }
        let Some(d) = state.designs.get(&line.design_id).cloned() else {
            if let Some(l) = state.lines.get_mut(&id) {
                l.active = false;
            }
            continue;
        };
        let Some(model_id) = produced_model_id(defs, &d) else {
            if let Some(l) = state.lines.get_mut(&id) {
                l.active = false;
            }
            continue;
        };
        if d.status == "retired" {
            if let Some(l) = state.lines.get_mut(&id) {
                l.active = false;
            }
            continue;
        }
        let efficiency = line.efficiency_bps.clamp(0, 10_000);
        let allocated = allocations_by_tag
            .get(&line.tag)
            .and_then(|m| m.get(&id))
            .copied()
            .unwrap_or(0);
        let desired = line_output_units(allocated, efficiency);
        let unit_cost = d.stats.cost_cents;
        let mut n = 0i64;
        if desired > 0 {
            if let Some(ledger) = state.ledger.get_mut(&line.tag) {
                let affordable = if unit_cost > 0 {
                    ledger.budget_cents / unit_cost
                } else {
                    desired
                };
                n = desired.min(affordable);
                if n > 0 {
                    ledger.budget_cents -= n * unit_cost;
                    *ledger.stockpile.entry(model_id.clone()).or_insert(0) += n;
                }
            }
        }
        let next_efficiency = (efficiency + LINE_RAMP_STEP_BPS).min(10_000);
        if let Some(l) = state.lines.get_mut(&id) {
            l.efficiency_bps = next_efficiency;
            if n > 0 {
                l.produced += n;
                l.paid_cents += n * unit_cost;
            }
        }
        if n > 0 {
            if let Some(dm) = state.designs.get_mut(&line.design_id) {
                dm.produced += n;
            }
            state.push_log(
                tick,
                Some(&line.tag),
                "line.produced",
                &[
                    ("design", d.label.clone()),
                    ("qty", n.to_string()),
                    ("model", model_id),
                ],
            );
        }
    }
}

/// Produced units of a country's designs weighted by computed stats (mission results).
pub fn mission_power(state: &CampaignState, tag: &str, category: &str) -> i64 {
    state
        .designs
        .values()
        .filter(|d| d.tag == tag && d.category == category)
        .map(|d| d.produced * design_mission_power(&d.category, &d.stats.stats))
        .sum()
}

/// Replace assigned models of a category in a formation with a model from the reserve; the old
/// models return to the reserve. Partial refits allowed via `qty`.
pub fn refit_formation(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    formation_id: &str,
    category: &str,
    to_model: &str,
    qty: Option<i64>,
) -> Result<i64, CmdError> {
    let target = resolve_equipment(state, defs, to_model)
        .ok_or_else(|| CmdError::new("equipment.unknown", to_model))?;
    if target.category != category {
        return Err(CmdError::new(
            "equipment.unknown",
            &format!("{to_model} is not {category}"),
        ));
    }
    let ledger = state
        .ledger
        .get_mut(tag)
        .ok_or_else(|| CmdError::new("country.unknown", tag))?;
    let reserve = ledger.stockpile.get(to_model).copied().unwrap_or(0);
    if reserve <= 0 {
        return Err(CmdError::new("refit.no_stock", to_model));
    }
    let f = ledger
        .formations
        .get_mut(formation_id)
        .ok_or_else(|| CmdError::new("formation.unknown", formation_id))?;
    let current: BTreeMap<String, i64> = f
        .equipment
        .get(category)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|(m, q)| m != to_model && *q > 0)
        .collect();
    let available_replace: i64 = current.values().sum();
    let want = qty.unwrap_or(i64::MAX / 4);
    if want <= 0 {
        return Err(CmdError::new("equipment.bad_quantity", ""));
    }
    let take = want.min(reserve).min(available_replace);
    if take <= 0 {
        return Err(CmdError::new("refit.nothing_to_replace", category));
    }
    let mut order: Vec<(String, i64)> = current.into_iter().collect();
    order.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut left = take;
    for (model, have) in order {
        if left <= 0 {
            break;
        }
        let n = left.min(have);
        let entry = f.equipment.get_mut(category).expect("present");
        let remain = entry.get(&model).copied().unwrap_or(0) - n;
        if remain <= 0 {
            entry.remove(&model);
        } else {
            entry.insert(model.clone(), remain);
        }
        *ledger.stockpile.entry(model).or_insert(0) += n;
        left -= n;
    }
    let left_reserve = ledger.stockpile.get(to_model).copied().unwrap_or(0) - take;
    if left_reserve <= 0 {
        ledger.stockpile.remove(to_model);
    } else {
        ledger.stockpile.insert(to_model.to_string(), left_reserve);
    }
    let dest = f.equipment.entry(category.to_string()).or_default();
    *dest.entry(to_model.to_string()).or_insert(0) += take;
    state.push_log(
        state.last_tick,
        Some(tag),
        "formation.refitted",
        &[
            ("id", formation_id.to_string()),
            ("model", to_model.to_string()),
            ("qty", take.to_string()),
        ],
    );
    Ok(take)
}

/// Prefix of dynamic design-revision equipment model ids (`design:<designId>`).
pub const DESIGN_MODEL_PREFIX: &str = "design:";

/// Dynamic model id of a design revision (`design:<design id>`).
pub fn design_model_id(design_id: &str) -> String {
    format!("{DESIGN_MODEL_PREFIX}{design_id}")
}

/// Stockpile/catalog model id produced by a design revision.
/// Unmodified revisions (no fitted modules) produce the platform base model; any fitted module
/// yields the revision's own `design:<id>` model. FormulaId: `CAMPAIGN.DESIGN_MODEL`.
pub fn produced_model_id(defs: &Definitions, d: &DesignRec) -> Option<String> {
    let platform = defs.platforms.get(&d.platform_id)?;
    if d.modules.is_empty() {
        Some(platform.base_model.clone())
    } else {
        Some(design_model_id(&d.id))
    }
}

/// Base YAML model id of the platform behind a design (kept for callers that need the
/// unmodified platform model; production uses [`produced_model_id`]).
pub fn produced_model<'a>(defs: &'a Definitions, d: &DesignRec) -> Option<&'a str> {
    defs.platforms
        .get(&d.platform_id)
        .map(|p| p.base_model.as_str())
}

/// Resolve either a YAML base equipment model or a dynamic design-revision model (`design:<id>`)
/// into an `EquipmentDef`-shaped view. Dynamic models derive category, stats, cost, build time
/// and upkeep from the revision; base fields (fuel, crew, introduced) come from the platform's
/// base model. Retired revisions still resolve so old equipment stays in service.
pub fn resolve_equipment(
    state: &CampaignState,
    defs: &Definitions,
    model_id: &str,
) -> Option<EquipmentDef> {
    if let Some(m) = defs.models.get(model_id) {
        return Some(m.clone());
    }
    let design_id = model_id.strip_prefix(DESIGN_MODEL_PREFIX)?;
    let d = state.designs.get(design_id)?;
    let platform = defs.platforms.get(&d.platform_id)?;
    let base = defs.models.get(&platform.base_model)?;
    Some(EquipmentDef {
        id: model_id.to_string(),
        name_key: d.label.clone(),
        category: d.category.clone(),
        origin: d.tag.clone(),
        introduced: base.introduced.clone(),
        requires_tech: None,
        cost_cents: d.stats.cost_cents,
        build_days: d.stats.build_days,
        upkeep_cents_per_day: d.stats.upkeep_cents_per_day,
        fuel_litres_per_day: base.fuel_litres_per_day,
        crew: base.crew,
        stats: d.stats.stats.clone(),
        source: SourceRef {
            r#ref: "derived design revision".into(),
            status: "projected".into(),
        },
    })
}

/// Total equipment categories required by a unit-type composition (helper for projections).
pub fn category_breakdown(
    defs: &Definitions,
    components: &[crate::defs::ComponentDef],
) -> (i64, BTreeMap<String, i64>) {
    let t = crate::force::compute_totals(defs, components);
    (t.personnel, t.equipment)
}

/// Sum of assigned quantities for a formation (used in projections/tests).
pub fn total_assigned(f: &crate::state::FormationRec) -> i64 {
    assigned_by_category(f).values().sum()
}

/// Deterministic integer fraction helper kept public for tests.
pub fn pct_round(value: i64, den: i64) -> i64 {
    div_round(value * 100, den)
}

pub fn designer_owned(
    _defs: &Definitions,
    ledger: &crate::state::CountryLedger,
    designer: &DesignerDef,
) -> bool {
    ledger.designers.contains(&designer.id)
}

pub fn module_summary(defs: &Definitions, m: &ModuleDef) -> String {
    format!(
        "{}:{}",
        defs.modules
            .get(&m.id)
            .map(|x| x.slot.as_str())
            .unwrap_or(""),
        m.effects.len()
    )
}
