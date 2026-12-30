//! Command dispatch (JSON in, JSON payload or error out) and the per-day campaign step.
//! Everything reachable from the UI funnels through `dispatch_value`; AI uses the same path.

use crate::ai::ai_step;
use crate::defs::{ComponentDef, Definitions, EquipmentPolicy};
use crate::design::{self, CreateDesignInput};
use crate::events::{prune_modifiers, resolve_event, use_decision};
use crate::force;
use crate::intel::{self, WorldFacts};
use crate::mapforces;
use crate::market::{self, ScheduleEntry};
use crate::state::{CampaignState, CmdError};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(crate) fn arg_s<'a>(args: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::new("reject.bad_args", key))
}
pub(crate) fn opt_s(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(|s| s.to_string())
}
pub(crate) fn arg_i(args: &Value, key: &str) -> Result<i64, CmdError> {
    args.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| CmdError::new("reject.bad_args", key))
}
pub(crate) fn opt_i(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}
pub(crate) fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn parse_components(args: &Value) -> Result<Vec<ComponentDef>, CmdError> {
    let arr = args
        .get("components")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::new("reject.bad_args", "components"))?;
    let mut out = Vec::new();
    for c in arr {
        out.push(ComponentDef {
            r#type: c
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            count: c.get("count").and_then(Value::as_i64).unwrap_or(0),
        });
    }
    Ok(out)
}

fn parse_policy(args: &Value) -> EquipmentPolicy {
    let p = args.get("policy").cloned().unwrap_or(Value::Null);
    EquipmentPolicy {
        category: p
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        allow_older_models: p
            .get("allowOlderModels")
            .and_then(Value::as_bool)
            .or_else(|| p.get("allow_older_models").and_then(Value::as_bool))
            .unwrap_or(false),
    }
}

fn parse_modules(args: &Value, key: &str) -> Option<BTreeMap<String, String>> {
    let m = args.get(key)?.as_object()?;
    let mut out = BTreeMap::new();
    for (k, v) in m {
        if let Some(s) = v.as_str() {
            out.insert(k.clone(), s.to_string());
        }
    }
    Some(out)
}

fn parse_schedule(args: &Value, tick: i64) -> Option<Vec<ScheduleEntry>> {
    let arr = args.get("schedule")?.as_array()?;
    let mut out = Vec::new();
    for e in arr {
        let qty = e.get("qty").and_then(Value::as_i64)?;
        let due = match e.get("dueTick").and_then(Value::as_i64) {
            Some(t) => t,
            None => tick + e.get("afterDays").and_then(Value::as_i64)?,
        };
        out.push(ScheduleEntry { qty, due_tick: due });
    }
    Some(out)
}

/// Apply one campaign command. `op` is snake_case; argument keys are camelCase.
pub fn dispatch_value(
    state: &mut CampaignState,
    defs: &Definitions,
    op: &str,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    dispatch_value_with_facts(state, defs, op, args, tick, None)
}

/// Apply one campaign command with optional read-only world facts (engine treasury).
pub fn dispatch_value_with_facts(
    state: &mut CampaignState,
    defs: &Definitions,
    op: &str,
    args: &Value,
    tick: i64,
    facts: Option<&WorldFacts>,
) -> Result<Value, CmdError> {
    match op {
        "set_research" => {
            let tag = arg_s(args, "tag")?;
            intel::start_research(state, defs, tag, arg_s(args, "tech")?, tick)?;
            Ok(json!({ "ok": true }))
        }
        "hold_rally" => {
            let tag = arg_s(args, "tag")?;
            crate::politics::hold_rally(state, defs, tag, tick)
        }
        "set_research_funding" => {
            let tag = arg_s(args, "tag")?;
            intel::set_research_funding(state, defs, tag, arg_i(args, "level")?)
        }
        "order_missile" => crate::strategic::order_missile(
            state,
            defs,
            arg_s(args, "tag")?,
            arg_s(args, "missile")?,
            arg_i(args, "qty")?,
            tick,
        ),
        "order_air_defence" => crate::strategic::order_air_defence(
            state,
            defs,
            arg_s(args, "tag")?,
            arg_s(args, "battery")?,
            arg_i(args, "qty")?,
            tick,
        ),
        "launch_satellite" => crate::strategic::launch_satellite(
            state,
            defs,
            arg_s(args, "tag")?,
            arg_s(args, "program")?,
            tick,
        ),
        "launch_missile" => crate::strategic::launch_missile(
            state,
            defs,
            arg_s(args, "tag")?,
            arg_s(args, "target")?,
            arg_s(args, "missile")?,
            arg_i(args, "qty")?,
            tick,
        ),
        "create_template" => {
            let by = opt_s(args, "byTag");
            let id = force::create_template(
                state,
                defs,
                by.as_deref(),
                parse_components(args)?,
                parse_policy(args),
                opt_s(args, "name"),
            )?;
            Ok(json!({ "id": id }))
        }
        "duplicate_template" => {
            let by = opt_s(args, "byTag");
            let id =
                force::duplicate_template(state, defs, arg_s(args, "template")?, by.as_deref())?;
            Ok(json!({ "id": id }))
        }
        "rename_template" => {
            force::rename_template(state, arg_s(args, "template")?, arg_s(args, "name")?)?;
            Ok(json!({ "ok": true }))
        }
        "revise_template" => {
            let rev = force::revise_template(
                state,
                defs,
                arg_s(args, "template")?,
                parse_components(args)?,
                parse_policy(args),
                opt_s(args, "label"),
            )?;
            Ok(json!({ "rev": rev }))
        }
        "retire_template" => {
            force::retire_template(state, arg_s(args, "template")?)?;
            Ok(json!({ "ok": true }))
        }
        "preview_revision" => {
            let p = force::preview_revision(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
                arg_i(args, "rev")?,
            )?;
            Ok(serde_json::to_value(p).unwrap_or(Value::Null))
        }
        "apply_revision" => {
            let p = force::apply_revision(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
                arg_i(args, "rev")?,
            )?;
            Ok(serde_json::to_value(p).unwrap_or(Value::Null))
        }
        "create_formation" => {
            let id = force::create_formation(
                state,
                arg_s(args, "tag")?,
                arg_s(args, "template")?,
                opt_s(args, "name"),
            )?;
            Ok(json!({ "id": id }))
        }
        "assign_equipment" => {
            force::assign_equipment(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
                arg_s(args, "model")?,
                arg_i(args, "qty")?,
            )?;
            Ok(json!({ "ok": true }))
        }
        "unassign_equipment" => {
            force::unassign_equipment(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
                arg_s(args, "model")?,
                arg_i(args, "qty")?,
            )?;
            Ok(json!({ "ok": true }))
        }
        "auto_fill" => {
            let short = force::auto_fill_formation(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
            )?;
            Ok(json!({ "remainingShort": short }))
        }
        "create_design" => {
            let modules = parse_modules(args, "modules").unwrap_or_default();
            let id = design::create_design(
                state,
                defs,
                arg_s(args, "tag")?,
                CreateDesignInput {
                    designer_id: arg_s(args, "designer")?.to_string(),
                    platform_id: arg_s(args, "platform")?.to_string(),
                    modules,
                    label: opt_s(args, "label"),
                    base_design_id: None,
                },
                tick,
            )?;
            Ok(json!({ "id": id }))
        }
        "upgrade_design" => {
            let id = design::upgrade_design(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "design")?,
                parse_modules(args, "modules"),
                parse_modules(args, "addModules").unwrap_or_default(),
                opt_s(args, "label"),
                tick,
            )?;
            Ok(json!({ "id": id }))
        }
        "start_production" => {
            let id = design::start_production(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "design")?,
                opt_i(args, "rate").unwrap_or(1),
                tick,
            )?;
            Ok(json!({ "id": id }))
        }
        "set_line_rate" => {
            design::set_line_rate(
                state,
                arg_s(args, "tag")?,
                arg_s(args, "line")?,
                arg_i(args, "rate")?,
            )?;
            Ok(json!({ "ok": true }))
        }
        "stop_line" => {
            design::stop_line(state, arg_s(args, "tag")?, arg_s(args, "line")?)?;
            Ok(json!({ "ok": true }))
        }
        "switch_line" => design::switch_line(
            state,
            arg_s(args, "tag")?,
            arg_s(args, "line")?,
            arg_s(args, "design")?,
            tick,
        ),
        "retire_design" => {
            design::retire_design(state, arg_s(args, "tag")?, arg_s(args, "design")?)?;
            Ok(json!({ "ok": true }))
        }
        "set_exportable" => {
            design::set_exportable(
                state,
                arg_s(args, "tag")?,
                arg_s(args, "design")?,
                arg_bool(args, "exportable", true),
            )?;
            Ok(json!({ "ok": true }))
        }
        "refit" => {
            let qty = design::refit_formation(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "formation")?,
                arg_s(args, "category")?,
                arg_s(args, "toModel")?,
                opt_i(args, "qty"),
            )?;
            Ok(json!({ "replaced": qty }))
        }
        "list_design_offer" => {
            let id = market::list_design_offer(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "design")?,
                arg_s(args, "buyer")?,
                arg_i(args, "priceCents")?,
                opt_i(args, "quantity"),
                tick,
            )?;
            Ok(json!({ "id": id }))
        }
        "sign_contract" => {
            let schedule = parse_schedule(args, tick);
            let insured = args.get("insured").and_then(Value::as_bool);
            let id = market::create_contract(
                state,
                defs,
                arg_s(args, "offer")?,
                arg_s(args, "buyer")?,
                arg_i(args, "qty")?,
                schedule,
                opt_s(args, "destination"),
                insured,
                tick,
                facts,
            )?;
            Ok(json!({ "id": id }))
        }
        "cancel_contract" => {
            let c = market::cancel_contract(state, arg_s(args, "contract")?, tick)?;
            Ok(json!({ "id": c.id, "status": c.status, "refundedCents": c.refunded_cents }))
        }
        "interrupt_contract" => {
            let c = market::interrupt_contract(state, arg_s(args, "contract")?, tick)?;
            Ok(json!({ "id": c.id, "status": c.status, "refundedCents": c.refunded_cents }))
        }
        "apply_embargo" => {
            let interrupted =
                market::apply_embargo(state, arg_s(args, "seller")?, arg_s(args, "target")?, tick)?;
            Ok(json!({ "interrupted": interrupted }))
        }
        "set_funding" => {
            intel::set_funding(state, defs, arg_s(args, "tag")?, arg_i(args, "level")?)?;
            Ok(json!({ "ok": true }))
        }
        "recruit_agent" => {
            let id = intel::recruit_agent(state, arg_s(args, "tag")?, tick)?;
            Ok(json!({ "id": id }))
        }
        "start_mission" => {
            let id = intel::start_mission(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "mission")?,
                opt_s(args, "agent"),
                opt_s(args, "target"),
                tick,
            )?;
            Ok(json!({ "id": id }))
        }
        "upgrade_agency" => {
            intel::upgrade_agency(state, arg_s(args, "tag")?, tick)?;
            Ok(json!({ "ok": true }))
        }
        "turn_double_agent" => {
            intel::turn_double_agent(state, arg_s(args, "tag")?, arg_s(args, "agent")?, tick)?;
            Ok(json!({ "ok": true }))
        }
        "use_decision" => {
            use_decision(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "decision")?,
                tick,
            )?;
            Ok(json!({ "ok": true }))
        }
        "start_path" => {
            crate::paths::start_path(state, defs, arg_s(args, "tag")?, arg_s(args, "path")?, tick)
        }
        "choose_path_step" => crate::paths::choose_path_step(
            state,
            defs,
            arg_s(args, "tag")?,
            arg_s(args, "path")?,
            arg_s(args, "step")?,
            tick,
        ),
        "resolve_event" => {
            resolve_event(
                state,
                defs,
                arg_s(args, "tag")?,
                arg_s(args, "event")?,
                arg_s(args, "choice")?,
                tick,
            )?;
            Ok(json!({ "ok": true }))
        }
        // Map forces (migration C3a): armies, unit counters and orders.
        "set_player" => {
            let tag = arg_s(args, "tag")?;
            if !tag.is_empty() {
                state.map.active_tag = tag.to_string();
            }
            crate::dispatches::ensure_campaign_dispatches(state, tick);
            Ok(json!({ "ok": true, "activeTag": state.map.active_tag }))
        }
        "issue_order" => mapforces::issue_order(state, defs, args, tick),
        "immediate_order" => mapforces::immediate_order(state, args, tick),
        "cancel_orders" => mapforces::cancel_orders(state, args),
        "assign_commander" => mapforces::assign_commander(state, defs, args),
        "rename_army" => mapforces::rename_army(state, args),
        "create_army" => mapforces::create_army(state, defs, args),
        "assign_units_to_army" => mapforces::assign_units_to_army(state, args),
        // C3b: appointments, operational plans, constructions and dispatches.
        "appoint_minister" => crate::appointments::appoint(state, defs, args),
        "create_plan" => crate::plans::create_plan(state, args, tick),
        "activate_plan" => crate::plans::activate_plan(state, defs, args, tick),
        "update_plan" => crate::plans::update_plan(state, args),
        "pause_plan" => crate::plans::pause_plan(state, args, tick),
        "resume_plan" => crate::plans::resume_plan(state, defs, args, tick),
        "cancel_plan" => crate::plans::cancel_plan(state, args),
        "delete_plan" => crate::plans::delete_plan(state, args),
        "start_construction" => {
            crate::constructions::start_construction(state, defs, facts, args, tick)
        }
        "cancel_construction" => crate::constructions::cancel_construction(state, args),
        "ingest_news" => crate::dispatches::ingest_news(state, args),
        "mark_dispatch_read" => crate::dispatches::mark_read(state, args),
        "resolve_dispatch" => crate::dispatches::resolve(state, args),
        "resupply_formation" => force::resupply_formation(state, args),
        other => Err(CmdError::new("reject.unknown_action", other)),
    }
}

/// Advance one campaign day: income, research, weekly production, market deliveries, intel
/// resolution, then AI decisions for every AI country.
pub fn step_day(
    state: &mut CampaignState,
    defs: &Definitions,
    tick: i64,
    facts: &WorldFacts,
    ai_tags: &[String],
) {
    state.last_tick = tick;
    for ledger in state.ledger.values_mut() {
        ledger.budget_cents = ledger.budget_cents.saturating_add(ledger.income_per_day);
    }
    prune_modifiers(state, tick);
    intel::step_research(state, defs, tick);
    design::step_production(state, defs, tick);
    market::step_market(state, defs, tick, facts);
    force::step_formations(state, tick, facts);
    intel::step_intel(state, defs, tick, facts);
    mapforces::step_day(state, defs, tick, facts);
    crate::plans::step_day(state, tick);
    crate::constructions::step_day(state, tick);
    crate::dispatches::step_day(state, defs, tick);
    crate::politics::step_politics(state, defs, tick, facts);
    crate::paths::step_paths(state, defs, tick);
    crate::strategic::step_strategic(state, defs, tick);
    ai_step(state, defs, tick, facts, ai_tags);
}

/// Advance from `from_exclusive` to `to_inclusive` (inclusive), one day at a time.
pub fn advance_days(
    state: &mut CampaignState,
    defs: &Definitions,
    from_exclusive: i64,
    to_inclusive: i64,
    facts: &WorldFacts,
    ai_tags: &[String],
) {
    if to_inclusive <= from_exclusive {
        state.last_tick = state.last_tick.max(to_inclusive);
        return;
    }
    for tick in (from_exclusive + 1)..=to_inclusive {
        step_day(state, defs, tick, facts, ai_tags);
    }
}

/// Helper for projections: mutable JSON object insertion.
pub fn insert_opt(obj: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(v) = value {
        obj.insert(key.to_string(), v);
    }
}
