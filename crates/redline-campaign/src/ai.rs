//! AI-only campaign behaviour: deterministic research, intelligence tasking, procurement of
//! shortages through the market, prototype production and national decisions. Runs in Rust for
//! every non-player country; in an AI-only run every country takes these decisions.

use crate::defs::{Definitions, ExportPolicy, ModuleDef, OfferDef, PlatformDef, date_at};
use crate::design::{
    CreateDesignInput, active_design_count, compute_design_stats, create_design, retire_design,
    upgrade_design,
};
use crate::engine::dispatch_value;
use crate::events::{decision_block_reason, eligible_events, resolve_event};
use crate::force::{formation_readiness, pending_deliveries};
use crate::intel::{WorldFacts, recruit_agent, start_mission, start_research};
use crate::market::{all_offers, is_embargoed, offer_committed, offer_remaining};
use crate::state::{CampaignState, CountryLedger, apply_bps, roll_text};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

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
        ai_designers(state, defs, tag, tick);
        ai_sell_surplus(state, defs, tag, tick);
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
            for offer in all_offers(state, defs) {
                if offer.seller == tag || is_embargoed(state, &offer, tag) {
                    continue;
                }
                let Some(model) = crate::design::resolve_equipment(state, defs, &offer.model)
                else {
                    continue;
                };
                if model.category != cat.category {
                    continue;
                }
                let remaining = offer_remaining(state, &offer);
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

/// Heuristic module value used by AI design choice: positive stat effects are worth 10 points
/// per unit; cost/upkeep/build percentages are penalised. Deterministic tie-break by module id.
fn module_score(m: &ModuleDef) -> i64 {
    let mut score: i64 = 0;
    for (k, v) in &m.effects {
        match k.as_str() {
            "cost_pct" => score -= v * 8 / 10,
            "upkeep_pct" => score -= v * 4 / 10,
            "build_pct" => score -= v * 4 / 10,
            _ => score += v * 10,
        }
    }
    score
}

/// Best unlocked, in-date module for every slot of a platform (at most one module per slot).
fn best_modules(
    defs: &Definitions,
    ledger: &CountryLedger,
    platform: &PlatformDef,
    today: &str,
) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for slot in &platform.slots {
        let mut best: Option<(i64, &String)> = None;
        for mid in &platform.allowed_modules {
            let Some(m) = defs.modules.get(mid) else {
                continue;
            };
            if &m.slot != slot {
                continue;
            }
            if let Some(t) = &m.requires_tech {
                if !ledger.techs.contains(t) {
                    continue;
                }
            }
            if today < m.available_from.as_str() {
                continue;
            }
            let score = module_score(m);
            if best
                .as_ref()
                .map(|(s, id)| score > *s || (score == *s && mid < *id))
                .unwrap_or(true)
            {
                best = Some((score, mid));
            }
        }
        if let Some((_, id)) = best {
            out.insert(slot.clone(), id.clone());
        }
    }
    out
}

/// AI designers: prototype one named variant when the country can afford it, preferring a
/// designer whose category matches a live equipment shortage (then the cheapest affordable
/// platform). Modules are chosen deterministically from the slots that are unlocked and in date.
fn ai_designers(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(ledger) = state.ledger.get(tag).cloned() else {
        return;
    };
    let today = date_at(defs, tick);
    // Existing design: upgrade it when newly unlocked / in-date modules improve the score. The
    // previous revision is retired (its produced models stay in service) and production switches
    // to the new revision on the next AI production pass.
    let active: Vec<crate::state::DesignRec> = state
        .designs
        .values()
        .filter(|d| d.tag == tag && d.status != "retired")
        .cloned()
        .collect();
    if let Some(current) = active.iter().max_by_key(|d| (d.rev, d.id.clone())) {
        let Some(platform) = defs.platforms.get(&current.platform_id) else {
            return;
        };
        let best = best_modules(defs, &ledger, platform, &today);
        let cur_score: i64 = current
            .modules
            .values()
            .filter_map(|id| defs.modules.get(id))
            .map(module_score)
            .sum();
        let new_score: i64 = best
            .values()
            .filter_map(|id| defs.modules.get(id))
            .map(module_score)
            .sum();
        if best == current.modules || new_score <= cur_score {
            return;
        }
        let Some(designer) = defs.designers.get(&current.designer_id) else {
            return;
        };
        if active_design_count(state, &designer.id) as i64 >= designer.capacity {
            return;
        }
        let stats = compute_design_stats(defs, platform, &best);
        if ledger.budget_cents < stats.cost_cents.saturating_mul(2) {
            return;
        }
        let label = format!(
            "{} AI r{}",
            platform
                .id
                .trim_start_matches("platform.")
                .to_ascii_uppercase(),
            current.rev + 1
        );
        if let Ok(new_id) = upgrade_design(
            state,
            defs,
            tag,
            &current.id,
            Some(best),
            BTreeMap::new(),
            Some(label),
            tick,
        ) {
            let _ = retire_design(state, tag, &current.id);
            state.push_log(
                tick,
                Some(tag),
                "design.upgraded",
                &[("from", current.id.clone()), ("to", new_id)],
            );
        }
        return;
    }
    let mut wanted: Vec<String> = Vec::new();
    for f in ledger.formations.values() {
        let r = formation_readiness(state, defs, tag, &f.id, tick);
        for c in r.categories {
            if c.short > 0 {
                wanted.push(c.category);
            }
        }
    }
    wanted.sort();
    wanted.dedup();
    let mut platforms: Vec<&PlatformDef> = Vec::new();
    for d in defs.designers.values() {
        if !ledger.designers.contains(&d.id) {
            continue;
        }
        if let Some(t) = &d.requires_tech {
            if !ledger.techs.contains(t) {
                continue;
            }
        }
        if active_design_count(state, &d.id) as i64 >= d.capacity {
            continue;
        }
        for p in defs.platforms.values() {
            if p.designer_id == d.id {
                platforms.push(p);
            }
        }
    }
    platforms.sort_by_key(|p| {
        let want = if wanted.iter().any(|w| w == &p.category) {
            0
        } else {
            1
        };
        let cost = p.base_stats.get("cost_cents").copied().unwrap_or(i64::MAX);
        (want, cost, p.id.clone())
    });
    for p in platforms {
        let modules = best_modules(defs, &ledger, p, &today);
        let stats = compute_design_stats(defs, p, &modules);
        if ledger.budget_cents < stats.cost_cents.saturating_mul(2) {
            continue;
        }
        let input = CreateDesignInput {
            designer_id: p.designer_id.clone(),
            platform_id: p.id.clone(),
            modules,
            label: Some(format!(
                "{} AI r1",
                p.id.trim_start_matches("platform.").to_ascii_uppercase()
            )),
            base_design_id: None,
        };
        if create_design(state, defs, tag, input, tick).is_ok() {
            return;
        }
    }
}

/// AI sellers: list surplus reserve stock as dynamic market offers (models not already listed by
/// the static pack offers), and prune offers that are sold out or no longer backed by stock.
fn ai_sell_surplus(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(ledger) = state.ledger.get(tag).cloned() else {
        return;
    };
    let stale: Vec<String> = state
        .dynamic_offers
        .values()
        .filter(|o| o.seller == tag)
        .filter_map(|o| {
            let stock = ledger.stockpile.get(&o.model).copied().unwrap_or(0);
            if offer_committed(state, &o.id) >= o.quantity || stock <= 0 {
                Some(o.id.clone())
            } else {
                None
            }
        })
        .collect();
    for id in stale {
        state.dynamic_offers.remove(&id);
    }
    let listed_static: BTreeSet<String> = defs
        .offers
        .values()
        .filter(|o| o.seller == tag)
        .map(|o| o.model.clone())
        .collect();
    let listed_dynamic: BTreeSet<String> = state
        .dynamic_offers
        .values()
        .filter(|o| o.seller == tag)
        .map(|o| o.model.clone())
        .collect();
    let today = date_at(defs, tick);
    for (model, qty) in ledger.stockpile.clone() {
        if qty <= 0 || listed_static.contains(&model) || listed_dynamic.contains(&model) {
            continue;
        }
        let Some(m) = crate::design::resolve_equipment(state, defs, &model) else {
            continue;
        };
        // Surplus is offered at a modest margin over unit cost.
        let price = apply_bps(m.cost_cents, 11_800).max(1);
        let lot = if price >= 1_000_000_000 { 2 } else { 10 };
        state.seq += 1;
        let id = format!("offer.ai.{}.{}", tag.to_ascii_lowercase(), state.seq);
        let offer = OfferDef {
            id: id.clone(),
            name_key: "market.ai_offer".into(),
            seller: tag.to_string(),
            model: model.clone(),
            quantity: qty,
            condition: "new".into(),
            unit_price_cents: price,
            currency: "USD".into(),
            available_from: today.clone(),
            export: ExportPolicy {
                embargoed_to: ledger.embargoes.clone(),
            },
            lead_days: 4,
            lot_size: lot.min(qty).max(1),
            lot_interval_days: 2,
        };
        state.dynamic_offers.insert(id.clone(), offer);
        state.push_log(
            tick,
            Some(tag),
            "offer.listed",
            &[("offer", id), ("model", model), ("qty", qty.to_string())],
        );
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
