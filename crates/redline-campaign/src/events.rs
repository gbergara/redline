//! Dated events, national decisions, modifiers and shared effect application. Event conditions
//! are evaluated against the evolving campaign (date window, flags, budget, designers, techs);
//! resolved events never fire again and never overwrite player choices.

use crate::defs::{Definitions, EventEffectDef, date_at};
use crate::intel::add_research_progress;
use crate::state::{CampaignState, CmdError, ModifierRec, clamp_i64};

pub fn eligible_events(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    tick: i64,
) -> Vec<String> {
    let today = date_at(defs, tick);
    let Some(ledger) = state.ledger.get(tag) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ev in defs.events.values() {
        if state.events_resolved.contains_key(&ev.id) {
            continue;
        }
        if today.as_str() < ev.trigger.date_from.as_str()
            || today.as_str() > ev.trigger.date_to.as_str()
        {
            continue;
        }
        if !ev.trigger.countries.iter().any(|t| t == tag) {
            continue;
        }
        if ev
            .trigger
            .flags_absent
            .iter()
            .any(|f| ledger.flags.iter().any(|x| x == f))
        {
            continue;
        }
        if ev
            .trigger
            .flags_required
            .iter()
            .any(|f| !ledger.flags.iter().any(|x| x == f))
        {
            continue;
        }
        let mut ok = true;
        for cond in &ev.trigger.conditions {
            let pass = match cond.r#type.as_str() {
                "budget_above" => ledger.budget_cents > cond.value_cents.unwrap_or(0),
                "has_designer" => cond
                    .designer
                    .as_ref()
                    .map(|d| ledger.designers.iter().any(|x| x == d))
                    .unwrap_or(false),
                "has_tech" => cond
                    .tech
                    .as_ref()
                    .map(|t| ledger.techs.iter().any(|x| x == t))
                    .unwrap_or(false),
                _ => false,
            };
            if !pass {
                ok = false;
                break;
            }
        }
        if ok {
            out.push(ev.id.clone());
        }
    }
    out
}

/// Apply an effect list for `tag`. Used by events, decisions and AI-only resolution.
pub fn apply_effects(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    effects: &[EventEffectDef],
    tick: i64,
) -> Result<(), CmdError> {
    if !state.ledger.contains_key(tag) {
        return Err(CmdError::new("country.unknown", tag));
    }
    let mut research_bonus = 0i64;
    for ef in effects {
        match ef.r#type.as_str() {
            "budget_cents" => {
                let v = ef.value.as_ref().and_then(|x| x.as_i64()).unwrap_or(0);
                if let Some(ledger) = state.ledger.get_mut(tag) {
                    ledger.budget_cents = (ledger.budget_cents + v).max(0);
                }
            }
            "modifier" => {
                let key = ef.key.clone().unwrap_or_default();
                let value = ef.value.as_ref().and_then(|x| x.as_i64()).unwrap_or(0);
                let days = ef.days.unwrap_or(60).max(1);
                if let Some(ledger) = state.ledger.get_mut(tag) {
                    ledger.modifiers.push(ModifierRec {
                        key,
                        value,
                        until_tick: tick + days,
                    });
                }
            }
            "flag" => {
                let flag = ef
                    .value
                    .as_ref()
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if !flag.is_empty() {
                    if let Some(ledger) = state.ledger.get_mut(tag) {
                        if !ledger.flags.iter().any(|f| f == &flag) {
                            ledger.flags.push(flag);
                        }
                    }
                }
            }
            "intel_security" => {
                let v = ef.value.as_ref().and_then(|x| x.as_i64()).unwrap_or(0);
                let aid = state.ledger.get(tag).and_then(|l| l.agency_id.clone());
                if let Some(a) = aid.as_ref().and_then(|id| state.intel.get_mut(id)) {
                    a.security = clamp_i64(a.security + v, 0, 100);
                }
            }
            "research_progress" => {
                research_bonus += ef.value.as_ref().and_then(|x| x.as_i64()).unwrap_or(0);
            }
            _ => {}
        }
    }
    if research_bonus != 0 {
        add_research_progress(state, defs, tag, research_bonus);
    }
    Ok(())
}

pub fn resolve_event(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    event_id: &str,
    choice_id: &str,
    tick: i64,
) -> Result<(), CmdError> {
    let Some(ev) = defs.events.get(event_id) else {
        return Err(CmdError::new("event.unknown", event_id));
    };
    if state.events_resolved.contains_key(event_id) {
        return Err(CmdError::new("event.already_resolved", event_id));
    }
    let eligible = eligible_events(state, defs, tag, tick);
    if !eligible.iter().any(|e| e == event_id) {
        return Err(CmdError::new("event.not_eligible", event_id));
    }
    let Some(choice) = ev.choices.iter().find(|c| c.id == choice_id) else {
        return Err(CmdError::new("event.unknown_choice", choice_id));
    };
    apply_effects(state, defs, tag, &choice.effects, tick)?;
    state
        .events_resolved
        .insert(event_id.to_string(), choice_id.to_string());
    state.push_log(
        tick,
        Some(tag),
        "event.resolved",
        &[
            ("event", event_id.to_string()),
            ("choice", choice_id.to_string()),
        ],
    );
    Ok(())
}

pub fn decision_block_reason(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    decision_id: &str,
    tick: i64,
) -> Option<CmdError> {
    let Some(d) = defs.decisions.get(decision_id) else {
        return Some(CmdError::new("decision.unknown", decision_id));
    };
    let Some(ledger) = state.ledger.get(tag) else {
        return Some(CmdError::new("country.unknown", tag));
    };
    if !d.countries.is_empty() && !d.countries.iter().any(|t| t == tag) {
        return Some(CmdError::new("decision.unavailable", decision_id));
    }
    if date_at(defs, tick).as_str() < d.available_from.as_str() {
        return Some(CmdError::new("decision.not_available", decision_id));
    }
    if let Some(last) = ledger.decisions_used.get(decision_id) {
        if tick < last + d.cooldown_days {
            return Some(CmdError::new(
                "decision.cooldown",
                &format!("available in {} day(s)", last + d.cooldown_days - tick),
            ));
        }
    }
    if ledger.budget_cents < d.cost_cents {
        return Some(CmdError::new(
            "budget.insufficient",
            &format!("need {}, have {}", d.cost_cents, ledger.budget_cents),
        ));
    }
    None
}

pub fn use_decision(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    decision_id: &str,
    tick: i64,
) -> Result<(), CmdError> {
    if let Some(err) = decision_block_reason(state, defs, tag, decision_id, tick) {
        return Err(err);
    }
    let d = defs.decisions.get(decision_id).expect("checked").clone();
    if let Some(ledger) = state.ledger.get_mut(tag) {
        ledger.budget_cents -= d.cost_cents;
        ledger.decisions_used.insert(decision_id.to_string(), tick);
    }
    apply_effects(state, defs, tag, &d.effects, tick)?;
    state.push_log(
        tick,
        Some(tag),
        "decision.used",
        &[("decision", decision_id.to_string())],
    );
    Ok(())
}

/// Drop expired modifiers for all ledgers (cheap, keeps the projection tidy).
pub fn prune_modifiers(state: &mut CampaignState, tick: i64) {
    for ledger in state.ledger.values_mut() {
        ledger.modifiers.retain(|m| m.until_tick >= tick);
    }
}

/// Active modifier value for a key (sum over unexpired entries).
pub fn modifier_total(state: &CampaignState, tag: &str, key: &str, tick: i64) -> i64 {
    state
        .ledger
        .get(tag)
        .map(|l| {
            l.modifiers
                .iter()
                .filter(|m| m.key == key && m.until_tick >= tick)
                .map(|m| m.value)
                .sum()
        })
        .unwrap_or(0)
}
