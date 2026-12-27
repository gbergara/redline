//! AI-only campaign behaviour: deterministic research, intelligence tasking, procurement of
//! shortages through the market, prototype production and national decisions. Runs in Rust for
//! every non-player country; in an AI-only run every country takes these decisions.

use crate::defs::Definitions;
use crate::engine::dispatch_value;
use crate::events::{decision_block_reason, eligible_events, resolve_event};
use crate::force::{formation_readiness, pending_deliveries};
use crate::intel::{WorldFacts, recruit_agent, start_mission, start_research};
use crate::market::{is_embargoed, offer_remaining};
use crate::state::{CampaignState, roll_text};
use serde_json::{Value, json};

pub fn ai_tags(state: &CampaignState, player_tag: Option<&str>) -> Vec<String> {
    state
        .ledger
        .keys()
        .filter(|t| Some(t.as_str()) != player_tag)
        .cloned()
        .collect()
}

/// One deterministic AI decision pass for every listed country.
pub fn ai_step(
    state: &mut CampaignState,
    defs: &Definitions,
    tick: i64,
    _facts: &WorldFacts,
    tags: &[String],
) {
    for tag in tags {
        if !state.ledger.contains_key(tag) {
            continue;
        }
        ai_research(state, defs, tag);
        ai_intelligence(state, defs, tag, tick);
        ai_events(state, defs, tag, tick);
        ai_procurement(state, defs, tag, tick);
        ai_production(state, defs, tag, tick);
        ai_decisions(state, defs, tag, tick);
    }
}

fn ai_research(state: &mut CampaignState, defs: &Definitions, tag: &str) {
    let Some(ledger) = state.ledger.get(tag) else {
        return;
    };
    if ledger.research.current.is_some() {
        return;
    }
    for tech in defs.techs.values() {
        // BTreeMap order = sorted tech id, deterministic.
        if ledger.techs.iter().any(|t| t == &tech.id) {
            continue;
        }
        if tech
            .prerequisites
            .iter()
            .all(|p| ledger.techs.iter().any(|t| t == p))
        {
            let _ = start_research(state, defs, tag, &tech.id);
            return;
        }
    }
}

fn ai_intelligence(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(ledger) = state.ledger.get(tag) else {
        return;
    };
    let Some(aid) = ledger.agency_id.clone() else {
        return;
    };
    let Some(agency) = state.intel.get(&aid).cloned() else {
        return;
    };
    if agency.agents.len() < 2 && ledger.budget_cents > 600_000_000 {
        let _ = recruit_agent(state, tag, tick);
    }
    let Some(idle) = agency.agents.iter().find(|a| a.status == "idle").cloned() else {
        return;
    };
    let targets: Vec<&crate::defs::CountryDef> =
        defs.countries.values().filter(|c| c.tag != tag).collect();
    let Some(target) = targets.first() else {
        return;
    };
    let network = agency.networks.get(&target.tag).copied().unwrap_or(0);
    let _ = if network < 40 && defs.missions.contains_key("mission.network.build") {
        start_mission(
            state,
            defs,
            tag,
            "mission.network.build",
            Some(idle.id.clone()),
            Some(target.tag.clone()),
            tick,
        )
    } else {
        let m = if (tick / 14) % 2 == 0 {
            "mission.gather.economy"
        } else {
            "mission.gather.military"
        };
        start_mission(
            state,
            defs,
            tag,
            m,
            Some(idle.id.clone()),
            Some(target.tag.clone()),
            tick,
        )
    };
}

fn ai_events(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    for ev_id in eligible_events(state, defs, tag, tick) {
        let Some(ev) = defs.events.get(&ev_id).cloned() else {
            continue;
        };
        // Pick the first affordable choice (budget effects are checked against the ledger).
        let budget = state.ledger.get(tag).map(|l| l.budget_cents).unwrap_or(0);
        let mut choice = ev.choices.last().map(|c| c.id.clone());
        for ch in &ev.choices {
            let delta: i64 = ch
                .effects
                .iter()
                .filter(|e| e.r#type == "budget_cents")
                .filter_map(|e| e.value.as_ref().and_then(Value::as_i64))
                .sum();
            if budget + delta >= 0 {
                choice = Some(ch.id.clone());
                break;
            }
        }
        if let Some(c) = choice {
            let _ = resolve_event(state, defs, tag, &ev_id, &c, tick);
        }
    }
}

fn ai_procurement(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(ledger) = state.ledger.get(tag).cloned() else {
        return;
    };
    let mut bought = false;
    for f in ledger.formations.values() {
        let readiness = formation_readiness(state, defs, tag, &f.id, tick);
        let pending = pending_deliveries(state, tag, &f.id);
        for cat in &readiness.categories {
            if cat.short <= 0 {
                continue;
            }
            if pending.get(&cat.category).copied().unwrap_or(0) > 0 {
                continue;
            }
            for offer in defs.offers.values() {
                if offer.seller == tag || is_embargoed(state, offer, tag) {
                    continue;
                }
                let Some(model) = defs.models.get(&offer.model) else {
                    continue;
                };
                if model.category != cat.category {
                    continue;
                }
                let remaining = offer_remaining(state, offer);
                let sellable = remaining.min(
                    state
                        .ledger
                        .get(&offer.seller)
                        .and_then(|l| l.stockpile.get(&offer.model))
                        .copied()
                        .unwrap_or(0),
                );
                if sellable <= 0 {
                    continue;
                }
                let budget = state.ledger.get(tag).map(|l| l.budget_cents).unwrap_or(0);
                // Affordability guard: spend at most a third of the current budget on one lot.
                let affordable = (budget / 3) / offer.unit_price_cents.max(1);
                let qty = cat.short.min(sellable).min(affordable);
                if qty <= 0 {
                    continue;
                }
                let res = js(
                    &mut *state,
                    defs,
                    "sign_contract",
                    &json!({
                        "buyer": tag, "offer": offer.id, "qty": qty, "destination": f.id,
                    }),
                    tick,
                );
                if res.is_ok() {
                    bought = true;
                    break;
                }
            }
            if bought {
                return;
            }
        }
    }
}

fn js(
    state: &mut CampaignState,
    defs: &Definitions,
    op: &str,
    args: &Value,
    tick: i64,
) -> Result<Value, crate::state::CmdError> {
    dispatch_value(state, defs, op, args, tick)
}

fn ai_production(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(ledger) = state.ledger.get(tag).cloned() else {
        return;
    };
    for d in state
        .designs
        .values()
        .filter(|d| d.tag == tag && d.status == "prototype")
        .cloned()
        .collect::<Vec<_>>()
    {
        let has_line = state
            .lines
            .values()
            .any(|l| l.design_id == d.id && l.active);
        if has_line {
            continue;
        }
        if ledger.budget_cents > d.stats.cost_cents.saturating_mul(4) {
            let _ = js(
                state,
                defs,
                "start_production",
                &json!({ "tag": tag, "design": d.id, "rate": 1 }),
                tick,
            );
            return;
        }
    }
}

fn ai_decisions(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    for d in defs.decisions.values() {
        if decision_block_reason(state, defs, tag, &d.id, tick).is_some() {
            continue;
        }
        let budget = state.ledger.get(tag).map(|l| l.budget_cents).unwrap_or(0);
        if budget < d.cost_cents.saturating_mul(2) {
            continue;
        }
        let roll = roll_text(&format!("{}:{}:{}", state.seed, tag, d.id), tick);
        if roll % 100 < 4 {
            let _ = js(
                state,
                defs,
                "use_decision",
                &json!({ "tag": tag, "decision": d.id }),
                tick,
            );
            return;
        }
    }
}
