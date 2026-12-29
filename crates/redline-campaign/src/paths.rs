//! National focus-like paths (issue #15): sequential and branching steps with tech/flag/budget/
//! date prerequisites, timed progress, completion effects applied exactly once and flag-based
//! integration with dispatch triggers and AI path selection.
//!
//! FormulaId: `CAMPAIGN.PATHS` (see docs/provenance.md).

use crate::defs::{Definitions, PathDef, PathStepDef, date_at};
use crate::events::apply_effects;
use crate::state::{CampaignState, CmdError, PathProgress, div_round};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn path_of<'a>(defs: &'a Definitions, path_id: &str) -> Result<&'a PathDef, CmdError> {
    defs.paths
        .get(path_id)
        .ok_or_else(|| CmdError::new("path.unknown", path_id))
}

fn step_of<'a>(path: &'a PathDef, step_id: &str) -> Option<&'a PathStepDef> {
    path.steps.iter().find(|s| s.id == step_id)
}

/// Country tag for a path definition (empty when unknown).
pub fn path_country<'a>(defs: &'a Definitions, path_id: &str) -> Option<&'a str> {
    defs.paths.get(path_id).map(|p| p.country.as_str())
}

/// Path currently occupying a country's national agenda, if any (started and not completed).
pub fn active_path(state: &CampaignState, defs: &Definitions, tag: &str) -> Option<String> {
    state
        .paths
        .values()
        .find(|p| {
            p.started_tick.is_some()
                && p.completed_tick.is_none()
                && defs
                    .paths
                    .get(&p.path_id)
                    .map(|d| d.country == tag)
                    .unwrap_or(false)
        })
        .map(|p| p.path_id.clone())
}

/// Why a step cannot be started now, or `None` when every prerequisite and cost is satisfied.
pub fn step_block_reason(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    step: &PathStepDef,
    tick: i64,
) -> Option<CmdError> {
    let Some(ledger) = state.ledger.get(tag) else {
        return Some(CmdError::new("country.unknown", tag));
    };
    let today = date_at(defs, tick);
    if let Some(from) = &step.prerequisites.available_from {
        if today.as_str() < from.as_str() {
            return Some(CmdError::new("path.not_available", step.id.as_str()));
        }
    }
    if let Some(to) = &step.prerequisites.date_to {
        if today.as_str() > to.as_str() {
            return Some(CmdError::new("path.expired", step.id.as_str()));
        }
    }
    for tech in &step.prerequisites.techs {
        if !ledger.techs.iter().any(|t| t == tech) {
            return Some(CmdError::new("path.tech_missing", tech));
        }
    }
    for flag in &step.prerequisites.flags {
        if !ledger.flags.iter().any(|f| f == flag) {
            return Some(CmdError::new("path.flag_missing", flag));
        }
    }
    for flag in &step.prerequisites.flags_absent {
        if ledger.flags.iter().any(|f| f == flag) {
            return Some(CmdError::new("path.flag_present", flag));
        }
    }
    let required = step.prerequisites.budget_cents.unwrap_or(0);
    if ledger.budget_cents < required {
        return Some(CmdError::new(
            "budget.insufficient",
            &format!("need {required}, have {}", ledger.budget_cents),
        ));
    }
    if ledger.budget_cents < step.cost_cents {
        return Some(CmdError::new(
            "budget.insufficient",
            &format!("need {}, have {}", step.cost_cents, ledger.budget_cents),
        ));
    }
    None
}

fn begin_step(state: &mut CampaignState, tag: &str, step: &PathStepDef) -> Result<(), CmdError> {
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    ledger.budget_cents = ledger.budget_cents.saturating_sub(step.cost_cents);
    Ok(())
}

/// `start_path` — start the first step of a country's path, paying its cost and enforcing
/// date/tech/flag/budget prerequisites and one active path per country.
pub fn start_path(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    path_id: &str,
    tick: i64,
) -> Result<Value, CmdError> {
    let path = path_of(defs, path_id)?.clone();
    if path.country != tag {
        return Err(CmdError::new("path.wrong_country", path_id));
    }
    if let Some(existing) = state.paths.get(path_id) {
        if existing.started_tick.is_some() {
            return Err(CmdError::new(
                if existing.completed_tick.is_some() {
                    "path.completed"
                } else {
                    "path.already_started"
                },
                path_id,
            ));
        }
    }
    if let Some(active) = active_path(state, defs, tag) {
        return Err(CmdError::new("path.active", &active));
    }
    let Some(first) = path.steps.first() else {
        return Err(CmdError::new("path.no_steps", path_id));
    };
    if let Some(err) = step_block_reason(state, defs, tag, first, tick) {
        return Err(err);
    }
    begin_step(state, tag, first)?;
    state.paths.insert(
        path_id.to_string(),
        PathProgress {
            path_id: path_id.to_string(),
            started_tick: Some(tick),
            current_step: Some(first.id.clone()),
            step_started_tick: Some(tick),
            completed_steps: Vec::new(),
            completed_tick: None,
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "path.started",
        &[("path", path_id.to_string()), ("step", first.id.clone())],
    );
    Ok(json!({ "ok": true, "step": first.id }))
}

/// `choose_path_step` — choose the next sequential or branching step after a completed step.
pub fn choose_path_step(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    path_id: &str,
    step_id: &str,
    tick: i64,
) -> Result<Value, CmdError> {
    let path = path_of(defs, path_id)?.clone();
    if path.country != tag {
        return Err(CmdError::new("path.wrong_country", path_id));
    }
    let Some(progress) = state.paths.get(path_id).cloned() else {
        return Err(CmdError::new("path.not_started", path_id));
    };
    if progress.completed_tick.is_some() {
        return Err(CmdError::new("path.completed", path_id));
    }
    if progress.current_step.is_some() {
        return Err(CmdError::new("path.step_active", path_id));
    }
    let Some(prev_id) = progress.completed_steps.last() else {
        return Err(CmdError::new("path.not_started", path_id));
    };
    let Some(prev) = step_of(&path, prev_id) else {
        return Err(CmdError::new("path.unknown_step", prev_id));
    };
    if !prev.next.iter().any(|n| n == step_id) {
        return Err(CmdError::new("path.invalid_branch", step_id));
    }
    if progress.completed_steps.iter().any(|s| s == step_id) {
        return Err(CmdError::new("path.step_done", step_id));
    }
    let Some(step) = step_of(&path, step_id) else {
        return Err(CmdError::new("path.unknown_step", step_id));
    };
    if let Some(err) = step_block_reason(state, defs, tag, step, tick) {
        return Err(err);
    }
    begin_step(state, tag, step)?;
    if let Some(rec) = state.paths.get_mut(path_id) {
        rec.current_step = Some(step_id.to_string());
        rec.step_started_tick = Some(tick);
    }
    state.push_log(
        tick,
        Some(tag),
        "path.step_started",
        &[("path", path_id.to_string()), ("step", step_id.to_string())],
    );
    Ok(json!({ "ok": true, "step": step_id }))
}

/// Advance every active path step by one campaign day. When a step's duration elapses its
/// completion effects apply exactly once and the step is recorded; the path completes when the
/// finished step has no next steps.
pub fn step_paths(state: &mut CampaignState, defs: &Definitions, tick: i64) {
    let ids: Vec<String> = state.paths.keys().cloned().collect();
    for path_id in ids {
        let Some(progress) = state.paths.get(&path_id).cloned() else {
            continue;
        };
        let (Some(step_id), Some(started)) =
            (progress.current_step.clone(), progress.step_started_tick)
        else {
            continue;
        };
        let Some(path) = defs.paths.get(&path_id).cloned() else {
            continue;
        };
        let Some(step) = step_of(&path, &step_id).cloned() else {
            continue;
        };
        if tick.saturating_sub(started) < step.duration_days.max(1) {
            continue;
        }
        let tag = path.country.clone();
        let _ = apply_effects(state, defs, &tag, &step.effects, tick);
        let final_step = step.next.is_empty();
        if let Some(rec) = state.paths.get_mut(&path_id) {
            if !rec.completed_steps.iter().any(|s| s == &step_id) {
                rec.completed_steps.push(step_id.clone());
            }
            rec.current_step = None;
            rec.step_started_tick = None;
            if final_step {
                rec.completed_tick = Some(tick);
            }
        }
        state.push_log(
            tick,
            Some(&tag),
            "path.step_completed",
            &[("path", path_id.clone()), ("step", step_id.clone())],
        );
        if final_step {
            state.push_log(
                tick,
                Some(&tag),
                "path.completed",
                &[("path", path_id.clone())],
            );
        }
    }
}

/// Effect list as a compact JSON array (used by catalog and path views).
pub fn effects_json(effects: &[crate::defs::EventEffectDef]) -> Vec<Value> {
    effects
        .iter()
        .map(|ef| {
            json!({
                "type": ef.r#type,
                "value": ef.value,
                "key": ef.key,
                "days": ef.days,
            })
        })
        .collect()
}

fn step_effects_json(step: &PathStepDef) -> Vec<Value> {
    effects_json(&step.effects)
}

fn prerequisite_json(step: &PathStepDef) -> Value {
    json!({
        "techs": step.prerequisites.techs,
        "flags": step.prerequisites.flags,
        "flagsAbsent": step.prerequisites.flags_absent,
        "budgetCents": step.prerequisites.budget_cents,
        "availableFrom": step.prerequisites.available_from,
        "dateTo": step.prerequisites.date_to,
    })
}

/// Catalog definition of every path and its steps (public definition data only).
pub fn catalog_json(defs: &Definitions) -> Vec<Value> {
    defs.paths
        .values()
        .map(|p| {
            json!({
                "id": p.id,
                "country": p.country,
                "nameKey": p.name_key,
                "aiWeight": p.ai_weight,
                "source": { "ref": p.source.r#ref, "status": p.source.status },
                "steps": p.steps.iter().map(|s| json!({
                    "id": s.id,
                    "nameKey": s.name_key,
                    "durationDays": s.duration_days,
                    "costCents": s.cost_cents,
                    "prerequisites": prerequisite_json(s),
                    "next": s.next,
                    "effects": step_effects_json(s),
                    "weight": s.weight,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn step_option_json(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    step: &PathStepDef,
    tick: i64,
    extra_block: Option<CmdError>,
) -> Value {
    let blocked = extra_block
        .or_else(|| step_block_reason(state, defs, tag, step, tick))
        .map(|e| e.code);
    json!({
        "id": step.id,
        "nameKey": step.name_key,
        "durationDays": step.duration_days,
        "costCents": step.cost_cents,
        "effects": step_effects_json(step),
        "blocked": blocked,
    })
}

/// Per-country path projection: status, active step progress and available/blocked options.
pub fn projection(state: &CampaignState, defs: &Definitions, tag: &str, tick: i64) -> Vec<Value> {
    let active_other = active_path(state, defs, tag);
    let mut out = Vec::new();
    for path in defs.paths.values().filter(|p| p.country == tag) {
        let rec = state.paths.get(&path.id);
        let status = match rec {
            None => "available",
            Some(p) if p.completed_tick.is_some() => "completed",
            Some(p) if p.current_step.is_some() => "active",
            Some(_) => "awaiting",
        };
        let active_step = rec.filter(|p| p.current_step.is_some()).and_then(|p| {
            let step_id = p.current_step.as_deref()?;
            let step = step_of(path, step_id)?;
            let started = p.step_started_tick.unwrap_or(tick);
            let elapsed = tick.saturating_sub(started).max(0);
            let duration = step.duration_days.max(1);
            let progress_bps = div_round(elapsed * 10_000, duration);
            Some(json!({
                "id": step.id,
                "nameKey": step.name_key,
                "startedTick": started,
                "elapsedDays": elapsed,
                "durationDays": duration,
                "remainingDays": (duration - elapsed).max(0),
                "progressBps": progress_bps.clamp(0, 10_000),
                "costCents": step.cost_cents,
                "effects": step_effects_json(step),
            }))
        });
        let mut options: Vec<Value> = Vec::new();
        match status {
            "available" => {
                if let Some(first) = path.steps.first() {
                    let extra = active_other
                        .as_ref()
                        .map(|a| CmdError::new("path.active", a));
                    options.push(step_option_json(state, defs, tag, first, tick, extra));
                }
            }
            "awaiting" => {
                if let Some(rec) = rec {
                    if let Some(last_id) = rec.completed_steps.last() {
                        if let Some(last) = step_of(path, last_id) {
                            for next in &last.next {
                                if let Some(step) = step_of(path, next) {
                                    options
                                        .push(step_option_json(state, defs, tag, step, tick, None));
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        out.push(json!({
            "id": path.id,
            "nameKey": path.name_key,
            "status": status,
            "startedTick": rec.and_then(|p| p.started_tick),
            "completedTick": rec.and_then(|p| p.completed_tick),
            "completedSteps": rec.map(|p| p.completed_steps.clone()).unwrap_or_default(),
            "activeStep": active_step,
            "options": options,
        }));
    }
    out
}

/// Deterministic weighted pick from `(id, weight)` options: highest utility first with weighted
/// score and id tiebreak. Used by the campaign AI (issue #15).
pub fn pick_weighted(options: &[(String, i64)]) -> Option<String> {
    options
        .iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(id, _)| id.clone())
}

/// Next valid branch choices for an awaiting path (for AI and tests).
pub fn available_next_steps(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    path_id: &str,
    tick: i64,
) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    let Some(path) = defs.paths.get(path_id) else {
        return out;
    };
    let Some(progress) = state.paths.get(path_id) else {
        return out;
    };
    if progress.completed_tick.is_some() || progress.current_step.is_some() {
        return out;
    }
    let Some(last_id) = progress.completed_steps.last() else {
        return out;
    };
    let Some(last) = step_of(path, last_id) else {
        return out;
    };
    let done: BTreeSet<&str> = progress
        .completed_steps
        .iter()
        .map(String::as_str)
        .collect();
    for next in &last.next {
        if done.contains(next.as_str()) {
            continue;
        }
        let Some(step) = step_of(path, next) else {
            continue;
        };
        if step_block_reason(state, defs, tag, step, tick).is_none() {
            out.insert(step.id.clone(), step.weight.max(0));
        }
    }
    out
}
