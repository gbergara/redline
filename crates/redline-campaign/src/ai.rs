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
use crate::intel::{WorldFacts, campaign_year, recruit_agent, start_mission, start_research};
use crate::market::{all_offers, is_embargoed, offer_committed, offer_remaining};
use crate::state::{CampaignState, CountryLedger, apply_bps, roll_text};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// AI design-export evaluation constants (issue #8). FormulaId: `CAMPAIGN.DESIGN_EXPORT`.
/// Buyers keep a strategic reserve of 30 days
/// of campaign income, need a low-risk diplomatic climate (seller index >= 35), and only buy
/// into a category with an unfilled formation shortage. AI sellers only list surplus designs
/// (produced revision model stock >= 2 and no own shortfall in its category), priced at 125% of
/// derived unit cost.
pub const AI_EXPORT_RESERVE_DAYS: i64 = 30;
pub const AI_EXPORT_MIN_RELATION: i64 = 35;
pub const AI_DESIGN_SURPLUS_MIN_QTY: i64 = 2;
pub const AI_DESIGN_EXPORT_MARGIN_BPS: i64 = 12_500;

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
    facts: &WorldFacts,
    tags: &[String],
) {
    for tag in tags {
        if !state.ledger.contains_key(tag) {
            continue;
        }
        ai_research(state, defs, tag, tick);
        ai_paths(state, defs, tag, tick);
        ai_intelligence(state, defs, tag, tick);
        ai_events(state, defs, tag, tick);
        ai_designers(state, defs, tag, tick);
        ai_sell_surplus(state, defs, tag, tick);
        ai_procurement(state, defs, tag, tick);
        ai_buy_design_exports(state, defs, tag, tick, facts);
        ai_production(state, defs, tag, tick);
        ai_strategic(state, defs, tag, tick, facts);
        ai_sell_design_exports(state, defs, tag, tick);
        ai_decisions(state, defs, tag, tick);
    }
}

fn ai_research(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let capacity = defs
        .countries
        .get(tag)
        .map(|c| c.research_slots.clamp(1, 3) as usize)
        .unwrap_or(1);
    let candidates: Vec<String> = defs.techs.keys().cloned().collect();
    for tech_id in candidates {
        let Some(ledger) = state.ledger.get(tag) else {
            return;
        };
        if ledger.research.slots.len() >= capacity {
            return;
        }
        if ledger.techs.iter().any(|t| t == &tech_id) {
            continue;
        }
        let Some(tech) = defs.techs.get(&tech_id) else {
            continue;
        };
        if tech.year > campaign_year(defs, tick) {
            continue;
        }
        if tech
            .prerequisites
            .iter()
            .all(|p| ledger.techs.iter().any(|t| t == p))
        {
            let _ = start_research(state, defs, tag, &tech_id, tick);
        }
    }
}

fn ai_paths(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    let Some(active) = crate::paths::active_path(state, defs, tag) else {
        let mut options: Vec<(String, i64)> = Vec::new();
        for p in defs.paths.values().filter(|p| p.country == tag) {
            if state
                .paths
                .get(&p.id)
                .map(|r| r.started_tick.is_some())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(first) = p.steps.first() else {
                continue;
            };
            if crate::paths::step_block_reason(state, defs, tag, first, tick).is_some() {
                continue;
            }
            options.push((p.id.clone(), p.ai_weight.max(0)));
        }
        if let Some(path_id) = crate::paths::pick_weighted(&options) {
            let _ = dispatch_value(
                state,
                defs,
                "start_path",
                &json!({ "tag": tag, "path": path_id }),
                tick,
            );
        }
        return;
    };
    let Some(progress) = state.paths.get(&active) else {
        return;
    };
    if progress.current_step.is_some() || progress.completed_tick.is_some() {
        return;
    }
    let options = crate::paths::available_next_steps(state, defs, tag, &active, tick);
    if options.is_empty() {
        return;
    }
    let weighted: Vec<(String, i64)> = options.into_iter().collect();
    if let Some(step_id) = crate::paths::pick_weighted(&weighted) {
        let _ = dispatch_value(
            state,
            defs,
            "choose_path_step",
            &json!({ "tag": tag, "path": active, "step": step_id }),
            tick,
        );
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
    // After the opening months, foreign agencies can run covert operations against the player's
    // country (propaganda first, then sabotage on alternating cycles).
    let active_tag = state.map.active_tag.clone();
    if tick >= 45 && agency.agents.len() >= 2 && (tick / 14) % 4 == 2 && active_tag != tag {
        let mission_id = if (tick / 14) % 8 == 2 {
            "mission.propaganda"
        } else {
            "mission.sabotage"
        };
        if defs.missions.contains_key(mission_id) {
            let _ = start_mission(
                state,
                defs,
                tag,
                mission_id,
                Some(idle.id.clone()),
                Some(active_tag),
                tick,
            );
            return;
        }
    }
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
            for offer in all_offers(state, defs)
                .into_iter()
                .filter(|o| o.design_id.is_none())
            {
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

/// Unfilled shortfall of a category across a country's formations (used by AI design exports).
fn category_shortage(state: &CampaignState, defs: &Definitions, tag: &str, category: &str) -> i64 {
    let Some(ledger) = state.ledger.get(tag) else {
        return 0;
    };
    let mut short = 0i64;
    for f in ledger.formations.values() {
        let req = crate::force::formation_required(state, defs, f)
            .get(category)
            .copied()
            .unwrap_or(0);
        let assigned = crate::force::assigned_by_category(f)
            .get(category)
            .copied()
            .unwrap_or(0);
        short += (req - assigned).max(0);
    }
    short
}

/// A design is surplus for an AI seller when it has a produced revision (produced > 0), its
/// produced model reserve holds at least `AI_DESIGN_SURPLUS_MIN_QTY` units, and the country has
/// no unfilled shortfall in that category.
fn design_surplus_model(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    d: &crate::state::DesignRec,
) -> Option<String> {
    if d.tag != tag || d.status == "retired" || d.produced <= 0 {
        return None;
    }
    let model = crate::design::produced_model_id(defs, d)?;
    let stock = state
        .ledger
        .get(tag)?
        .stockpile
        .get(&model)
        .copied()
        .unwrap_or(0);
    if stock < AI_DESIGN_SURPLUS_MIN_QTY {
        return None;
    }
    if category_shortage(state, defs, tag, &d.category) > 0 {
        return None;
    }
    Some(model)
}

/// AI sellers list surplus exportable designs at a deterministic margin for a buyer that needs
/// the category when possible (first non-embargoed country in BTreeMap order otherwise), and
/// prune listings whose design is no longer surplus.
pub fn ai_sell_design_exports(state: &mut CampaignState, defs: &Definitions, tag: &str, tick: i64) {
    if !state.ledger.contains_key(tag) {
        return;
    }
    let stale: Vec<String> = state
        .design_offers
        .values()
        .filter(|o| o.seller == tag && o.design_id.is_some())
        .filter_map(|o| {
            let design_id = o.design_id.as_deref()?;
            let surplus = state
                .designs
                .get(design_id)
                .and_then(|d| design_surplus_model(state, defs, tag, d))
                .is_some();
            if surplus { None } else { Some(o.id.clone()) }
        })
        .collect();
    for id in stale {
        state.design_offers.remove(&id);
    }
    let listed: BTreeSet<String> = state
        .design_offers
        .values()
        .filter(|o| o.seller == tag)
        .filter_map(|o| o.design_id.clone())
        .collect();
    let embargoes = state
        .ledger
        .get(tag)
        .map(|l| l.embargoes.clone())
        .unwrap_or_default();
    let all_tags: Vec<String> = state.ledger.keys().cloned().collect();
    let designs: Vec<crate::state::DesignRec> = state
        .designs
        .values()
        .filter(|d| d.tag == tag)
        .cloned()
        .collect();
    for d in designs {
        if listed.contains(&d.id) {
            continue;
        }
        if design_surplus_model(state, defs, tag, &d).is_none() {
            continue;
        }
        let buyers: Vec<String> = all_tags
            .iter()
            .filter(|t| t.as_str() != tag && !embargoes.contains(t))
            .cloned()
            .collect();
        if buyers.is_empty() {
            continue;
        }
        let buyer = buyers
            .iter()
            .find(|b| category_shortage(state, defs, b, &d.category) > 0)
            .cloned()
            .unwrap_or_else(|| buyers[0].clone());
        if let Some(dm) = state.designs.get_mut(&d.id) {
            dm.exportable = true;
        }
        let price = apply_bps(d.stats.cost_cents, AI_DESIGN_EXPORT_MARGIN_BPS).max(1);
        let _ =
            crate::market::list_design_offer(state, defs, tag, &d.id, &buyer, price, None, tick);
    }
}

/// AI buyers evaluate design-export offers targeted at them: they must have an unfilled
/// shortage in the offered category, a diplomatic climate at or above
/// `AI_EXPORT_MIN_RELATION` with the seller, no embargo, and enough budget above a strategic
/// reserve of `AI_EXPORT_RESERVE_DAYS` days of income to pay for at least one unit. Delivery
/// builds the revision's model in the buyer's reserve; one contract per AI pass.
fn ai_buy_design_exports(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    tick: i64,
    facts: &WorldFacts,
) {
    let Some(ledger) = state.ledger.get(tag).cloned() else {
        return;
    };
    let mut need: BTreeMap<String, i64> = BTreeMap::new();
    for f in ledger.formations.values() {
        let readiness = formation_readiness(state, defs, tag, &f.id, tick);
        let pending = pending_deliveries(state, tag, &f.id);
        for c in readiness.categories {
            if c.short > 0 && pending.get(&c.category).copied().unwrap_or(0) == 0 {
                *need.entry(c.category).or_insert(0) += c.short;
            }
        }
    }
    if need.is_empty() {
        return;
    }
    let reserve_floor = ledger.income_per_day.saturating_mul(AI_EXPORT_RESERVE_DAYS);
    let spendable = (ledger.budget_cents - reserve_floor).max(0);
    if spendable <= 0 {
        return;
    }
    let today = date_at(defs, tick);
    let offers: Vec<OfferDef> = state.design_offers.values().cloned().collect();
    for offer in offers {
        if offer.seller == tag {
            continue;
        }
        if let Some(target) = &offer.buyer_tag {
            if target != tag {
                continue;
            }
        }
        if offer.available_from.as_str() > today.as_str() {
            continue;
        }
        if is_embargoed(state, &offer, tag) {
            continue;
        }
        let Some(design_id) = offer.design_id.as_deref() else {
            continue;
        };
        let Some(design) = state.designs.get(design_id) else {
            continue;
        };
        if design.tag != offer.seller || design.status == "retired" || !design.exportable {
            continue;
        }
        let Some(model) = crate::design::resolve_equipment(state, defs, &offer.model) else {
            continue;
        };
        let Some(need_qty) = need.get(&model.category).copied() else {
            continue;
        };
        if need_qty <= 0 {
            continue;
        }
        let relation = facts.diplomacy.get(&offer.seller).copied().unwrap_or(50);
        if relation < AI_EXPORT_MIN_RELATION {
            continue;
        }
        let price = offer.unit_price_cents.max(1);
        let remaining = offer_remaining(state, &offer);
        if remaining <= 0 || spendable < price {
            continue;
        }
        let qty = need_qty.min(remaining).min(spendable / price);
        if qty <= 0 {
            continue;
        }
        let res = dispatch_value(
            state,
            defs,
            "sign_contract",
            &json!({ "buyer": tag, "offer": offer.id, "qty": qty }),
            tick,
        );
        if res.is_ok() {
            return;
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
            design_id: None,
            buyer_tag: None,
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
    let industrial = crate::design::industrial_status(state, defs, tag);
    if industrial.requested >= industrial.capacity {
        return;
    }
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

/// Strategic AI (issue #19): maintain layered short/long-range air defence, keep a small
/// conventional missile reserve, launch a rare recon satellite project and fire rare
/// short-range strike packages only against active war opponents.
fn ai_strategic(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    tick: i64,
    facts: &WorldFacts,
) {
    if defs.air_defence.is_empty() && defs.missiles.is_empty() && defs.satellites.is_empty() {
        return;
    }
    let Some((budget, income)) = state
        .ledger
        .get(tag)
        .map(|l| (l.budget_cents, l.income_per_day.max(1)))
    else {
        return;
    };
    let reserve = income.saturating_mul(30);
    // Rare satellite launch: at most yearly, capped by each program's max_active.
    if tick >= 360 && tick % 360 == 0 {
        if let Some(program) = defs.satellites.values().next() {
            let active = state
                .strategic
                .launches
                .values()
                .any(|l| l.tag == tag && l.program_id == program.id && l.status == "active");
            let owned = crate::strategic::satellite_count(state, tag);
            if !active
                && owned < program.max_active
                && budget > program.launch_cost_cents.saturating_add(reserve)
            {
                let _ = js(
                    state,
                    defs,
                    "launch_satellite",
                    &json!({ "tag": tag, "program": program.id }),
                    tick,
                );
            }
        }
    }
    // Layered air defence: keep at least two short-range and two long-range batteries.
    let owned: BTreeMap<String, i64> = state
        .strategic
        .air_defence
        .get(tag)
        .cloned()
        .unwrap_or_default();
    let count_range = |min: i64, max: i64| -> i64 {
        owned
            .iter()
            .filter_map(|(id, qty)| {
                defs.air_defence
                    .get(id)
                    .filter(|a| a.range_km >= min && a.range_km <= max)
                    .map(|_| (*qty).max(0))
            })
            .sum()
    };
    let short = count_range(0, 50);
    let long = count_range(100, i64::MAX);
    if tick >= 30 && tick % 30 == 0 {
        let want = if short < 2 {
            defs.air_defence
                .values()
                .filter(|a| a.range_km <= 50)
                .min_by_key(|a| (a.cost_cents, a.id.clone()))
        } else if long < 2 {
            defs.air_defence
                .values()
                .filter(|a| a.range_km >= 100)
                .min_by_key(|a| (a.cost_cents, a.id.clone()))
        } else {
            None
        };
        if let Some(ad) = want {
            if budget > ad.cost_cents.saturating_add(reserve) {
                let _ = js(
                    state,
                    defs,
                    "order_air_defence",
                    &json!({ "tag": tag, "battery": ad.id, "qty": 1 }),
                    tick,
                );
            }
        }
    }
    // Conventional missile reserve: keep a small short/medium stockpile.
    let missiles: BTreeMap<String, i64> = state
        .strategic
        .missiles
        .get(tag)
        .cloned()
        .unwrap_or_default();
    let short_missiles = missiles.get("missile.short_range").copied().unwrap_or(0);
    let medium_missiles = missiles.get("missile.medium_range").copied().unwrap_or(0);
    if tick >= 45 && tick % 45 == 0 && short_missiles < 6 {
        if let Some(m) = defs.missiles.get("missile.short_range") {
            let cost = m.cost_cents.saturating_mul(2);
            if budget > cost.saturating_add(reserve) {
                let _ = js(
                    state,
                    defs,
                    "order_missile",
                    &json!({ "tag": tag, "missile": m.id, "qty": 2 }),
                    tick,
                );
            }
        }
    }
    if tick >= 90 && tick % 90 == 0 && medium_missiles < 2 {
        if let Some(m) = defs.missiles.get("missile.medium_range") {
            if budget > m.cost_cents.saturating_add(reserve) {
                let _ = js(
                    state,
                    defs,
                    "order_missile",
                    &json!({ "tag": tag, "missile": m.id, "qty": 1 }),
                    tick,
                );
            }
        }
    }
    // Rare strike package against an active war opponent when a small reserve is available.
    if tick >= 45 && tick % 90 == 7 && short_missiles >= 2 {
        let mut targets: Vec<String> = facts
            .at_war
            .iter()
            .filter_map(|(a, b)| {
                if a == tag && b != tag {
                    Some(b.clone())
                } else if b == tag && a != tag {
                    Some(a.clone())
                } else {
                    None
                }
            })
            .filter(|t| state.ledger.contains_key(t))
            .collect();
        targets.sort();
        targets.dedup();
        if let Some(target) = targets.first() {
            let _ = js(
                state,
                defs,
                "launch_missile",
                &json!({
                    "tag": tag,
                    "target": target,
                    "missile": "missile.short_range",
                    "qty": 2
                }),
                tick,
            );
        }
    }
}
