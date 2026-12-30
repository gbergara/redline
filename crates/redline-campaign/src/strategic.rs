//! Strategic layer (issue #19): conventional short/medium-range missiles, layered SAM air
//! defence linked to existing equipment models, and recon-satellite launch projects.
//!
//! Rules are integer-only and deterministic. Nuclear deterrence remains owned by the engine
//! `redline-rules::nuclear`; this module only adds conventional strike/production/interception
//! and satellite intelligence bonuses. FormulaId: `CAMPAIGN.STRATEGIC`.
//!
//! Projection/constants: interception = clamp(sum(battery.interception_bps × count) −
//! missile.evasion_bps, 0, 8 000); each launched missile rolls
//! `roll_text("strike:{id}:{index}", tick) < interception` and hits add
//! `-(damage_bps × hits)` stability shock via `PendingWorldEffect`; production completes at
//! `tick + build_days × qty`; satellite launches complete at `tick + launch_days`; recon bonus
//! feeds intel mission success (+recon bps) and report confidence (+recon/100), network bonus
//! scales network gain, visibility bonus is exposed in the projection.

use crate::defs::Definitions;
use crate::state::{
    CampaignState, CmdError, PendingWorldEffect, SatelliteLaunch, StrategicOrder, StrategicState,
    StrikeRec, apply_bps, clamp_i64, roll_text,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_INTERCEPTION_BPS: i64 = 8_000;
pub const RECON_BONUS_CAP_BPS: i64 = 3_000;
pub const NETWORK_BONUS_CAP_BPS: i64 = 2_000;
pub const VISIBILITY_BONUS_CAP_BPS: i64 = 3_000;
pub const MAX_MISSILE_ORDER_QTY: i64 = 50;
pub const MAX_AIR_DEFENCE_ORDER_QTY: i64 = 20;
pub const MAX_STRIKE_QTY: i64 = 50;
pub const MAX_STRIKE_HISTORY: usize = 40;

impl StrategicState {
    /// Initial inventories from the pack's strategic data.
    pub fn from_defs(defs: &Definitions) -> StrategicState {
        let mut st = StrategicState::default();
        for (tag, force) in &defs.strategic_countries {
            st.air_defence
                .insert(tag.clone(), force.air_defence.clone());
            st.missiles.insert(tag.clone(), force.missiles.clone());
            st.satellites.insert(tag.clone(), force.satellites.clone());
        }
        st
    }

    /// Initialise the strategic baseline for an old save that predates issue #19.
    pub fn ensure_started(state: &mut CampaignState, defs: &Definitions) {
        let st = &state.strategic;
        let empty = st.seq == 0
            && st.orders.is_empty()
            && st.launches.is_empty()
            && st.air_defence.is_empty()
            && st.missiles.is_empty()
            && st.satellites.is_empty();
        if empty && !defs.strategic_countries.is_empty() {
            state.strategic = StrategicState::from_defs(defs);
        }
    }
}

fn country_ledger<'a>(
    state: &'a mut CampaignState,
    defs: &Definitions,
    tag: &str,
) -> Result<&'a mut crate::state::CountryLedger, CmdError> {
    if !defs.countries.contains_key(tag) {
        return Err(CmdError::new("country.unknown", tag));
    }
    state
        .ledger
        .get_mut(tag)
        .ok_or_else(|| CmdError::new("country.unknown", tag))
}

fn charge(ledger: &mut crate::state::CountryLedger, cost: i64) -> Result<(), CmdError> {
    if ledger.budget_cents < cost {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {cost}, have {}", ledger.budget_cents),
        ));
    }
    ledger.budget_cents -= cost;
    Ok(())
}

/// Queue conventional missile production: pay `cost_cents × qty` now, receive the missiles
/// after `build_days × qty` campaign days.
pub fn order_missile(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    missile_id: &str,
    qty: i64,
    tick: i64,
) -> Result<Value, CmdError> {
    let Some(missile) = defs.missiles.get(missile_id) else {
        return Err(CmdError::new("strategic.unknown_missile", missile_id));
    };
    if !(1..=MAX_MISSILE_ORDER_QTY).contains(&qty) {
        return Err(CmdError::new("strategic.bad_quantity", &qty.to_string()));
    }
    let cost = missile.cost_cents.saturating_mul(qty);
    let ledger = country_ledger(state, defs, tag)?;
    charge(ledger, cost)?;
    let due = tick.saturating_add(missile.build_days.max(1).saturating_mul(qty));
    state.strategic.seq += 1;
    let id = format!("order.{}", state.strategic.seq);
    state.strategic.orders.insert(
        id.clone(),
        StrategicOrder {
            id: id.clone(),
            tag: tag.to_string(),
            kind: "missile".into(),
            item_id: missile_id.to_string(),
            qty,
            started_tick: tick,
            due_tick: due,
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "strategic.missile_ordered",
        &[
            ("missile", missile_id.to_string()),
            ("qty", qty.to_string()),
            ("due", due.to_string()),
        ],
    );
    Ok(json!({ "id": id, "dueTick": due, "costCents": cost }))
}

/// Queue an air-defence battery build: pay `cost_cents × qty` now, receive after
/// `build_days × qty` campaign days.
pub fn order_air_defence(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    battery_id: &str,
    qty: i64,
    tick: i64,
) -> Result<Value, CmdError> {
    let Some(ad) = defs.air_defence.get(battery_id) else {
        return Err(CmdError::new("strategic.unknown_battery", battery_id));
    };
    if !(1..=MAX_AIR_DEFENCE_ORDER_QTY).contains(&qty) {
        return Err(CmdError::new("strategic.bad_quantity", &qty.to_string()));
    }
    let cost = ad.cost_cents.saturating_mul(qty);
    let ledger = country_ledger(state, defs, tag)?;
    charge(ledger, cost)?;
    let due = tick.saturating_add(ad.build_days.max(1).saturating_mul(qty));
    state.strategic.seq += 1;
    let id = format!("order.{}", state.strategic.seq);
    state.strategic.orders.insert(
        id.clone(),
        StrategicOrder {
            id: id.clone(),
            tag: tag.to_string(),
            kind: "air_defence".into(),
            item_id: battery_id.to_string(),
            qty,
            started_tick: tick,
            due_tick: due,
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "strategic.air_defence_ordered",
        &[
            ("battery", battery_id.to_string()),
            ("qty", qty.to_string()),
            ("due", due.to_string()),
        ],
    );
    Ok(json!({ "id": id, "dueTick": due, "costCents": cost }))
}

/// Start a recon-satellite launch project. One active launch per country/program is allowed.
pub fn launch_satellite(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    program_id: &str,
    tick: i64,
) -> Result<Value, CmdError> {
    let Some(program) = defs.satellites.get(program_id) else {
        return Err(CmdError::new("strategic.unknown_satellite", program_id));
    };
    let active_now = state
        .strategic
        .satellites
        .get(tag)
        .and_then(|m| m.get(program_id))
        .copied()
        .unwrap_or(0);
    let in_flight = state
        .strategic
        .launches
        .values()
        .filter(|l| l.tag == tag && l.program_id == program_id && l.status == "active")
        .count() as i64;
    if in_flight > 0 {
        return Err(CmdError::new("strategic.launch_in_progress", program_id));
    }
    if active_now + in_flight >= program.max_active {
        return Err(CmdError::new("strategic.satellite_limit", program_id));
    }
    let ledger = country_ledger(state, defs, tag)?;
    charge(ledger, program.launch_cost_cents)?;
    let due = tick.saturating_add(program.launch_days.max(1));
    state.strategic.seq += 1;
    let id = format!("launch.{}", state.strategic.seq);
    state.strategic.launches.insert(
        id.clone(),
        SatelliteLaunch {
            id: id.clone(),
            tag: tag.to_string(),
            program_id: program_id.to_string(),
            started_tick: tick,
            due_tick: due,
            status: "active".into(),
        },
    );
    state.push_log(
        tick,
        Some(tag),
        "strategic.satellite_launch_started",
        &[
            ("program", program_id.to_string()),
            ("due", due.to_string()),
        ],
    );
    Ok(json!({ "id": id, "dueTick": due, "costCents": program.launch_cost_cents }))
}

/// Air-defence interception chance in bps against `missile_id` for `tag` (defender).
pub fn interception_chance_bps(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    missile_id: &str,
) -> i64 {
    let evasion = defs
        .missiles
        .get(missile_id)
        .map(|m| m.evasion_bps)
        .unwrap_or(0);
    let raw: i64 = state
        .strategic
        .air_defence
        .get(tag)
        .map(|batteries| {
            batteries
                .iter()
                .filter_map(|(id, qty)| {
                    defs.air_defence
                        .get(id)
                        .map(|ad| ad.interception_bps.saturating_mul((*qty).max(0)))
                })
                .sum()
        })
        .unwrap_or(0);
    clamp_i64(raw.saturating_sub(evasion), 0, MAX_INTERCEPTION_BPS)
}

fn satellite_bonus(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    cap: i64,
    field: fn(&crate::defs::SatelliteDef) -> i64,
) -> i64 {
    let raw: i64 = state
        .strategic
        .satellites
        .get(tag)
        .map(|programs| {
            programs
                .iter()
                .filter_map(|(id, qty)| {
                    defs.satellites
                        .get(id)
                        .map(|p| field(p).saturating_mul((*qty).max(0)))
                })
                .sum()
        })
        .unwrap_or(0);
    clamp_i64(raw, 0, cap)
}

pub fn satellite_count(state: &CampaignState, tag: &str) -> i64 {
    state
        .strategic
        .satellites
        .get(tag)
        .map(|m| m.values().sum())
        .unwrap_or(0)
}

pub fn recon_bonus_bps(state: &CampaignState, defs: &Definitions, tag: &str) -> i64 {
    satellite_bonus(state, defs, tag, RECON_BONUS_CAP_BPS, |p| p.recon_bonus_bps)
}

pub fn network_bonus_bps(state: &CampaignState, defs: &Definitions, tag: &str) -> i64 {
    satellite_bonus(state, defs, tag, NETWORK_BONUS_CAP_BPS, |p| {
        p.network_bonus_bps
    })
}

pub fn visibility_bonus_bps(state: &CampaignState, defs: &Definitions, tag: &str) -> i64 {
    satellite_bonus(state, defs, tag, VISIBILITY_BONUS_CAP_BPS, |p| {
        p.visibility_bonus_bps
    })
}

/// Launch a conventional missile strike. The attacker spends `qty` missiles; each missile is
/// intercepted deterministically against the target's layered air defence, and hits queue a
/// negative stability shock (applied to the engine at the next tick boundary).
pub fn launch_missile(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    target: &str,
    missile_id: &str,
    qty: i64,
    tick: i64,
) -> Result<Value, CmdError> {
    if tag == target {
        return Err(CmdError::new("strategic.self_target", target));
    }
    let Some(missile) = defs.missiles.get(missile_id) else {
        return Err(CmdError::new("strategic.unknown_missile", missile_id));
    };
    if !(1..=MAX_STRIKE_QTY).contains(&qty) {
        return Err(CmdError::new("strategic.bad_quantity", &qty.to_string()));
    }
    if !defs.countries.contains_key(tag) || !state.ledger.contains_key(tag) {
        return Err(CmdError::new("country.unknown", tag));
    }
    if !defs.countries.contains_key(target) || !state.ledger.contains_key(target) {
        return Err(CmdError::new("country.unknown", target));
    }
    let available = state
        .strategic
        .missiles
        .get(tag)
        .and_then(|m| m.get(missile_id))
        .copied()
        .unwrap_or(0);
    if available < qty {
        return Err(CmdError::new(
            "strategic.insufficient_missiles",
            &format!("need {qty}, have {available}"),
        ));
    }
    if let Some(last) = state.strategic.last_launch_tick.get(tag).copied() {
        let ready = last.saturating_add(missile.launch_window_days.max(1));
        if tick < ready {
            return Err(CmdError::new(
                "strategic.launch_window",
                &format!("ready in {} day(s)", ready - tick),
            ));
        }
    }
    let chance = interception_chance_bps(state, defs, target, missile_id);
    if let Some(inv) = state.strategic.missiles.get_mut(tag) {
        if let Some(v) = inv.get_mut(missile_id) {
            *v -= qty;
        }
    }
    state
        .strategic
        .last_launch_tick
        .insert(tag.to_string(), tick);
    state.strategic.seq += 1;
    let id = format!("strike.{}", state.strategic.seq);
    let mut intercepted = 0i64;
    for i in 0..qty {
        let roll = roll_text(&format!("strike:{id}:{i}"), tick);
        if roll < chance {
            intercepted += 1;
        }
    }
    let hits = qty - intercepted;
    let damage = hits.saturating_mul(missile.damage_bps);
    let stability_delta = if hits > 0 && damage > 0 {
        state.pending_world_effects.push(PendingWorldEffect {
            tag: target.to_string(),
            stability_delta_bps: -damage,
        });
        -damage
    } else {
        0
    };
    let rec = StrikeRec {
        id: id.clone(),
        tick,
        attacker: tag.to_string(),
        target: target.to_string(),
        weapon_id: missile_id.to_string(),
        qty,
        intercepted,
        hits,
        interception_bps: chance,
        damage_bps: missile.damage_bps,
        stability_delta_bps: stability_delta,
    };
    state.strategic.strikes.push(rec);
    if state.strategic.strikes.len() > MAX_STRIKE_HISTORY {
        let drop = state.strategic.strikes.len() - MAX_STRIKE_HISTORY;
        state.strategic.strikes.drain(0..drop);
    }
    let remaining = state
        .strategic
        .missiles
        .get(tag)
        .and_then(|m| m.get(missile_id))
        .copied()
        .unwrap_or(0);
    state.push_log(
        tick,
        Some(tag),
        "strategic.strike",
        &[
            ("target", target.to_string()),
            ("weapon", missile_id.to_string()),
            ("qty", qty.to_string()),
            ("intercepted", intercepted.to_string()),
            ("hits", hits.to_string()),
            ("stability", stability_delta.to_string()),
        ],
    );
    Ok(json!({
        "id": id,
        "tick": tick,
        "attacker": tag,
        "target": target,
        "weaponId": missile_id,
        "qty": qty,
        "intercepted": intercepted,
        "hits": hits,
        "interceptionBps": chance,
        "damageBps": damage,
        "stabilityDeltaBps": stability_delta,
        "remaining": remaining,
    }))
}

/// Daily strategic step: complete due production orders and satellite launches.
pub fn step_strategic(state: &mut CampaignState, defs: &Definitions, tick: i64) {
    let due_orders: Vec<String> = state
        .strategic
        .orders
        .values()
        .filter(|o| o.due_tick <= tick)
        .map(|o| o.id.clone())
        .collect();
    for id in due_orders {
        let Some(order) = state.strategic.orders.remove(&id) else {
            continue;
        };
        match order.kind.as_str() {
            "missile" => {
                if defs.missiles.contains_key(&order.item_id) {
                    let inv = state
                        .strategic
                        .missiles
                        .entry(order.tag.clone())
                        .or_default();
                    *inv.entry(order.item_id.clone()).or_insert(0) += order.qty;
                    state.push_log(
                        tick,
                        Some(&order.tag),
                        "strategic.missile_delivered",
                        &[
                            ("missile", order.item_id.clone()),
                            ("qty", order.qty.to_string()),
                        ],
                    );
                }
            }
            "air_defence" if defs.air_defence.contains_key(&order.item_id) => {
                let inv = state
                    .strategic
                    .air_defence
                    .entry(order.tag.clone())
                    .or_default();
                *inv.entry(order.item_id.clone()).or_insert(0) += order.qty;
                state.push_log(
                    tick,
                    Some(&order.tag),
                    "strategic.air_defence_delivered",
                    &[
                        ("battery", order.item_id.clone()),
                        ("qty", order.qty.to_string()),
                    ],
                );
            }
            _ => {}
        }
    }
    let due_launches: Vec<String> = state
        .strategic
        .launches
        .values()
        .filter(|l| l.status == "active" && l.due_tick <= tick)
        .map(|l| l.id.clone())
        .collect();
    for id in due_launches {
        let Some((tag, program_id)) = state.strategic.launches.get_mut(&id).map(|l| {
            l.status = "done".into();
            (l.tag.clone(), l.program_id.clone())
        }) else {
            continue;
        };
        if defs.satellites.contains_key(&program_id) {
            let inv = state.strategic.satellites.entry(tag.clone()).or_default();
            *inv.entry(program_id.clone()).or_insert(0) += 1;
            state.push_log(
                tick,
                Some(&tag),
                "strategic.satellite_online",
                &[("program", program_id)],
            );
        }
    }
}

/// Catalog view for the UI: all strategic definitions with projected costs/stats.
pub fn catalog_json(defs: &Definitions) -> Value {
    json!({
        "airDefence": defs.air_defence.values().map(|ad| json!({
            "id": ad.id, "nameKey": ad.name_key, "model": ad.model, "rangeKm": ad.range_km,
            "interceptionBps": ad.interception_bps, "costCents": ad.cost_cents,
            "buildDays": ad.build_days,
            "source": { "ref": ad.source.r#ref, "status": ad.source.status },
        })).collect::<Vec<_>>(),
        "missiles": defs.missiles.values().map(|m| json!({
            "id": m.id, "nameKey": m.name_key, "summaryKey": m.summary_key,
            "rangeKm": m.range_km, "damageBps": m.damage_bps, "evasionBps": m.evasion_bps,
            "costCents": m.cost_cents, "buildDays": m.build_days,
            "launchWindowDays": m.launch_window_days,
            "source": { "ref": m.source.r#ref, "status": m.source.status },
        })).collect::<Vec<_>>(),
        "satellites": defs.satellites.values().map(|sat| json!({
            "id": sat.id, "nameKey": sat.name_key, "summaryKey": sat.summary_key,
            "launchCostCents": sat.launch_cost_cents, "launchDays": sat.launch_days,
            "reconBonusBps": sat.recon_bonus_bps, "networkBonusBps": sat.network_bonus_bps,
            "visibilityBonusBps": sat.visibility_bonus_bps, "maxActive": sat.max_active,
            "source": { "ref": sat.source.r#ref, "status": sat.source.status },
        })).collect::<Vec<_>>(),
    })
}

/// Per-country strategic projection for the UI mirror (no hidden state).
pub fn country_json(state: &CampaignState, defs: &Definitions, tag: &str) -> Value {
    let empty: BTreeMap<String, i64> = BTreeMap::new();
    let air_defence = state.strategic.air_defence.get(tag).unwrap_or(&empty);
    let missiles = state.strategic.missiles.get(tag).unwrap_or(&empty);
    let satellites = state.strategic.satellites.get(tag).unwrap_or(&empty);
    let orders: Vec<Value> = state
        .strategic
        .orders
        .values()
        .filter(|o| o.tag == tag)
        .map(|o| {
            json!({
                "id": o.id, "kind": o.kind, "itemId": o.item_id, "qty": o.qty,
                "startedTick": o.started_tick, "dueTick": o.due_tick,
            })
        })
        .collect();
    let launches: Vec<Value> = state
        .strategic
        .launches
        .values()
        .filter(|l| l.tag == tag)
        .map(|l| {
            json!({
                "id": l.id, "programId": l.program_id, "startedTick": l.started_tick,
                "dueTick": l.due_tick, "status": l.status,
            })
        })
        .collect();
    let strikes: Vec<Value> = state
        .strategic
        .strikes
        .iter()
        .rev()
        .filter(|s| s.attacker == tag || s.target == tag)
        .take(20)
        .map(|s| {
            json!({
                "id": s.id, "tick": s.tick, "attacker": s.attacker, "target": s.target,
                "weaponId": s.weapon_id, "qty": s.qty, "intercepted": s.intercepted,
                "hits": s.hits, "interceptionBps": s.interception_bps,
                "damageBps": s.damage_bps, "stabilityDeltaBps": s.stability_delta_bps,
            })
        })
        .collect();
    let interception: Vec<Value> = defs
        .missiles
        .values()
        .map(|m| {
            json!({
                "missile": m.id,
                "chanceBps": interception_chance_bps(state, defs, tag, &m.id),
            })
        })
        .collect();
    json!({
        "airDefence": air_defence,
        "missiles": missiles,
        "satellites": satellites,
        "orders": orders,
        "launches": launches,
        "strikes": strikes,
        "interception": interception,
        "reconBonusBps": recon_bonus_bps(state, defs, tag),
        "networkBonusBps": network_bonus_bps(state, defs, tag),
        "visibilityBonusBps": visibility_bonus_bps(state, defs, tag),
        "satelliteCount": satellite_count(state, tag),
        "lastLaunchTick": state.strategic.last_launch_tick.get(tag),
        "launchWindowDays": defs.missiles.values().map(|m| (m.id.clone(), m.launch_window_days)).collect::<BTreeMap<_, _>>(),
    })
}

/// Helper for AI/intel: scale a network gain by the satellite network bonus.
pub fn apply_network_bonus(state: &CampaignState, defs: &Definitions, tag: &str, gain: i64) -> i64 {
    let bonus = network_bonus_bps(state, defs, tag);
    if bonus <= 0 {
        gain
    } else {
        apply_bps(gain, 10_000 + bonus).max(gain)
    }
}
