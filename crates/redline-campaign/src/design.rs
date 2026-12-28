//! Designers (fighters, helicopters, armor, naval): compatible modules, derived trade-offs,
//! named revisions, prototypes, weekly production lines, refits, exports and retirement.

use crate::defs::{
    Definitions, DesignerDef, EquipmentDef, ModuleDef, PlatformDef, SourceRef, date_at, is_date,
};
use crate::force::assigned_by_category;
use crate::state::{
    CampaignState, CmdError, DesignRec, DesignStats, LineRec, apply_bps, clamp_i64, div_round,
};
use std::collections::BTreeMap;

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
    line.units_per_week = clamp_i64(units_per_week, 1, 50);
    line.active = true;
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

/// Weekly production: on every 7th day after the line started, build up to unitsPerWeek units
/// that the country can afford. Modified design revisions produce their own dynamic model id
/// (`design:<designId>`); unmodified revisions (no fitted modules) still produce the platform's
/// YAML base model id. Old models stay in service in the reserve and in formations.
pub fn step_production(state: &mut CampaignState, defs: &Definitions, tick: i64) {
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
        let unit_cost = d.stats.cost_cents;
        let Some(ledger) = state.ledger.get_mut(&line.tag) else {
            continue;
        };
        let affordable = if unit_cost > 0 {
            ledger.budget_cents / unit_cost
        } else {
            line.units_per_week
        };
        let n = line.units_per_week.min(affordable);
        if n <= 0 {
            continue;
        }
        ledger.budget_cents -= n * unit_cost;
        *ledger.stockpile.entry(model_id.clone()).or_insert(0) += n;
        if let Some(l) = state.lines.get_mut(&id) {
            l.produced += n;
            l.paid_cents += n * unit_cost;
        }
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
