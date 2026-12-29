//! Equipment market: offers, contracts, escrow, reserved stock, partial shipments, cancellation,
//! interruption and embargo rules. Integer cents only.
//!
//! Rules:
//!  • Signing reserves the full quantity out of the seller's on-hand stock and moves the buyer's
//!    money into escrow; reserved stock can never be sold again.
//!  • Each shipment delivers on its due day: goods enter the destination formation (or the
//!    buyer's reserve stockpile) and the seller is paid that shipment from escrow.
//!  • Cancelling or interrupting a contract cancels every pending shipment, refunds the
//!    undelivered value and returns the reserved goods to the seller's stock. Delivered units stay
//!    with the buyer and the seller keeps their payment. Settlement is idempotent (no double
//!    refunds or deliveries on retries).
//!  • An embargo blocks new contracts from that seller and interrupts its active contracts.
//!  • Transport (issue #14): each seller and buyer has a convoy capacity derived from ports,
//!    naval bases and the engine theatre naval pool. An active contract holds one slot on both
//!    sides from its transport start through its last pending shipment; extra contracts wait for
//!    the next free slot. Default lead times add a distance-based route allowance.
//!  • Convoy risk: conflict belligerents and sanctions add deterministic interception risk;
//!    insured shipments refund lost value through the same escrow/refund accounting as an
//!    interruption, while intercepted goods are not returned to the seller. Rolls are keyed on
//!    seed, tick, contract id and shipment index.

use crate::defs::{Definitions, ExportPolicy, OfferDef, date_at};
use crate::intel::WorldFacts;
use crate::state::{
    CampaignState, CmdError, ContractRec, MarketClimate, ShipmentRec, div_round, roll_text,
};
use std::collections::{BTreeMap, BTreeSet};

/// One map design pixel is projected as 20 km (integer route distance).
pub const MARKET_KM_PER_PX: i64 = 20;
/// Projected merchant convoy speed: 4 000 km per route day (ceil for the route allowance).
pub const MARKET_KM_PER_DAY: i64 = 4_000;
/// Transport slots per country (clamped convoy lanes).
pub const MARKET_TRANSPORT_MIN: i64 = 1;
pub const MARKET_TRANSPORT_MAX: i64 = 6;
/// Convoy interception risk added per belligerent endpoint in an active conflict.
pub const MARKET_CONFLICT_RISK_BPS: i64 = 500;
/// Extra risk when either endpoint is involved in an active sanction edge.
pub const MARKET_SANCTION_RISK_BPS: i64 = 300;
/// Risk ceiling per shipment (30%).
pub const MARKET_RISK_CAP_BPS: i64 = 3_000;
/// Insurance premium loading over expected loss: 125% of risk bps.
pub const MARKET_INSURANCE_LOADING_BPS: i64 = 12_500;

#[derive(Clone, Debug)]
pub struct ScheduleEntry {
    pub qty: i64,
    pub due_tick: i64,
}

/// Design-export listing defaults (issue #8): licence/build offers reuse escrow, shipment,
/// cancellation and embargo rules but reserve no seller stock. Every delivered unit builds the
/// revision's base/derived model in the buyer's reserve.
pub const DESIGN_EXPORT_DEFAULT_QTY: i64 = 20;
pub const DESIGN_EXPORT_MAX_QTY: i64 = 100;
pub const DESIGN_EXPORT_LEAD_DAYS: i64 = 7;
pub const DESIGN_EXPORT_LOT_SIZE: i64 = 4;
pub const DESIGN_EXPORT_LOT_INTERVAL_DAYS: i64 = 2;

pub fn delivered_qty(c: &ContractRec) -> i64 {
    c.shipments
        .iter()
        .filter(|s| s.status == "delivered")
        .map(|s| s.qty)
        .sum()
}

pub fn pending_qty(c: &ContractRec) -> i64 {
    c.shipments
        .iter()
        .filter(|s| s.status == "pending")
        .map(|s| s.qty)
        .sum()
}

pub fn offer_committed(state: &CampaignState, offer_id: &str) -> i64 {
    state
        .contracts
        .values()
        .filter(|c| c.offer_id == offer_id)
        .map(|c| {
            if c.status == "active" {
                c.reserved_qty
            } else {
                delivered_qty(c)
            }
        })
        .sum()
}

/// Static YAML offers plus runtime offers listed by AI sellers.
pub fn find_offer(state: &CampaignState, defs: &Definitions, offer_id: &str) -> Option<OfferDef> {
    defs.offers
        .get(offer_id)
        .cloned()
        .or_else(|| state.dynamic_offers.get(offer_id).cloned())
        .or_else(|| state.design_offers.get(offer_id).cloned())
}

/// Every tradable offer (static first, then dynamic surplus, then design export offers; each
/// group in BTreeMap id order).
pub fn all_offers(state: &CampaignState, defs: &Definitions) -> Vec<OfferDef> {
    defs.offers
        .values()
        .chain(state.dynamic_offers.values())
        .chain(state.design_offers.values())
        .cloned()
        .collect()
}

pub fn offer_remaining(state: &CampaignState, offer: &OfferDef) -> i64 {
    (offer.quantity - offer_committed(state, &offer.id)).max(0)
}

pub fn is_embargoed(state: &CampaignState, offer: &OfferDef, buyer_tag: &str) -> bool {
    is_embargoed_with(state, offer, buyer_tag, &state.market_climate)
}

pub fn is_embargoed_with(
    state: &CampaignState,
    offer: &OfferDef,
    buyer_tag: &str,
    climate: &MarketClimate,
) -> bool {
    offer.export.embargoed_to.iter().any(|t| t == buyer_tag)
        || state
            .ledger
            .get(&offer.seller)
            .map(|l| l.embargoes.iter().any(|t| t == buyer_tag))
            .unwrap_or(false)
        || climate
            .sanctioned
            .iter()
            .any(|(s, t)| s == &offer.seller && t == buyer_tag)
}

fn pair_key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn has_pair(pairs: &[(String, String)], a: &str, b: &str) -> bool {
    let k = pair_key(a, b);
    pairs
        .iter()
        .any(|(x, y)| (x == &k.0 && y == &k.1) || (x == &k.1 && y == &k.0))
}

/// Build the effective market climate from facts when available, otherwise use the last synced
/// state climate. Sorting/deduplicating keeps save state deterministic.
pub fn climate_from_facts(defs: &Definitions, facts: &WorldFacts) -> MarketClimate {
    let mut c = MarketClimate {
        naval_pool_bps: facts.naval_pool_bps.clone(),
        tension_bps: facts.tension_bps.clone(),
        world_tension_bps: facts.world_tension_bps,
        ..Default::default()
    };
    for pair in &facts.at_war {
        c.at_war.push(pair_key(&pair.0, &pair.1));
    }
    for (s, t) in &facts.sanctioned {
        c.sanctioned.push((s.clone(), t.clone()));
    }
    c.at_war.sort();
    c.at_war.dedup();
    c.sanctioned.sort();
    c.sanctioned.dedup();
    fill_fallback_pools(defs, &mut c);
    c
}

fn fill_fallback_pools(defs: &Definitions, climate: &mut MarketClimate) {
    for country in defs.countries.values() {
        let current = climate
            .naval_pool_bps
            .get(&country.tag)
            .copied()
            .unwrap_or(0);
        if current <= 0 {
            let ports: i64 = country.regions.iter().map(|r| r.ports).sum();
            let bases: i64 = country.regions.iter().map(|r| r.naval_bases).sum();
            climate.naval_pool_bps.insert(
                country.tag.clone(),
                (1_500 + ports * 60 + bases * 100).clamp(0, 10_000),
            );
        }
    }
}

pub fn sync_climate(state: &mut CampaignState, defs: &Definitions, facts: &WorldFacts) {
    state.market_climate = climate_from_facts(defs, facts);
}

fn effective_climate(
    state: &CampaignState,
    defs: &Definitions,
    facts: Option<&WorldFacts>,
) -> MarketClimate {
    match facts {
        Some(f) => climate_from_facts(defs, f),
        None => {
            let mut c = state.market_climate.clone();
            fill_fallback_pools(defs, &mut c);
            c
        }
    }
}

/// Transport capacity in convoy lanes: 1 + naval pool bps / 2 500 + ports / 20 + naval bases / 10,
/// clamped to 1..=6. The naval pool comes from the engine theatre naval pool when available,
/// otherwise a stable pack fallback derived from the same ports/bases.
pub fn transport_capacity_for(
    state: &CampaignState,
    defs: &Definitions,
    tag: &str,
    facts: Option<&WorldFacts>,
) -> i64 {
    let climate = effective_climate(state, defs, facts);
    transport_capacity_with(defs, tag, &climate)
}

pub fn transport_capacity_with(defs: &Definitions, tag: &str, climate: &MarketClimate) -> i64 {
    let Some(country) = defs.countries.get(tag) else {
        return MARKET_TRANSPORT_MIN;
    };
    let ports: i64 = country.regions.iter().map(|r| r.ports).sum();
    let bases: i64 = country.regions.iter().map(|r| r.naval_bases).sum();
    let pool = climate
        .naval_pool_bps
        .get(tag)
        .copied()
        .unwrap_or_else(|| (1_500 + ports * 60 + bases * 100).clamp(0, 10_000));
    (1 + pool / 2_500 + ports / 20 + bases / 10).clamp(MARKET_TRANSPORT_MIN, MARKET_TRANSPORT_MAX)
}

pub fn route_distance_km(seller: &str, buyer: &str) -> i64 {
    crate::mapforces::capital_distance_px(seller, buyer).saturating_mul(MARKET_KM_PER_PX)
}

pub fn route_days(distance_km: i64) -> i64 {
    if distance_km <= 0 {
        0
    } else {
        (distance_km + MARKET_KM_PER_DAY - 1) / MARKET_KM_PER_DAY
    }
}

/// Convoy interception risk in basis points for a route under a climate snapshot.
pub fn convoy_risk_bps(climate: &MarketClimate, seller: &str, buyer: &str) -> i64 {
    if has_pair(&climate.at_war, seller, buyer) {
        return MARKET_RISK_CAP_BPS;
    }
    let seller_belligerent = climate
        .at_war
        .iter()
        .any(|(a, b)| a == seller || b == seller);
    let buyer_belligerent = climate.at_war.iter().any(|(a, b)| a == buyer || b == buyer);
    let sanctioned = climate
        .sanctioned
        .iter()
        .any(|(s, t)| s == seller || t == seller || s == buyer || t == buyer);
    // Two-sided conflict exposure: both endpoints are belligerents in active fronts. A neutral
    // buyer trading with a belligerent seller (or vice versa) is treated as unblocked peacetime
    // trade; a third-party sanction edge on either endpoint still adds risk.
    let both_belligerent = seller_belligerent && buyer_belligerent;
    if !both_belligerent && !sanctioned {
        return 0;
    }
    let mut risk = 0i64;
    if both_belligerent {
        risk += MARKET_CONFLICT_RISK_BPS * 2;
    }
    if sanctioned {
        risk += MARKET_SANCTION_RISK_BPS;
    }
    let tension = climate
        .tension_bps
        .get(seller)
        .copied()
        .unwrap_or(0)
        .max(climate.tension_bps.get(buyer).copied().unwrap_or(0))
        .max(climate.world_tension_bps);
    risk += tension.max(0) / 20;
    risk.clamp(0, MARKET_RISK_CAP_BPS)
}

/// Insurance premium rate in bps of contract value: 125% of the risk bps.
pub fn insurance_premium_bps(risk_bps: i64) -> i64 {
    div_round(
        risk_bps.max(0).saturating_mul(MARKET_INSURANCE_LOADING_BPS),
        10_000,
    )
}

pub fn insurance_premium_cents(value_cents: i64, risk_bps: i64) -> i64 {
    div_round(
        value_cents
            .max(0)
            .saturating_mul(insurance_premium_bps(risk_bps)),
        10_000,
    )
}

/// Active-contract transport interval `(start_tick, end_tick)`. Legacy contracts without a
/// transport start fall back to `created_tick`; the end is the last pending shipment due day
/// (or any shipment when none remain pending).
pub fn contract_transport_interval(c: &ContractRec) -> (i64, i64) {
    let start = if c.transport_start_tick > 0 {
        c.transport_start_tick
    } else {
        c.created_tick
    };
    let pending_end = c
        .shipments
        .iter()
        .filter(|s| s.status == "pending")
        .map(|s| s.due_tick)
        .max();
    let end = pending_end.unwrap_or_else(|| {
        c.shipments
            .iter()
            .map(|s| s.due_tick)
            .max()
            .unwrap_or(start)
    });
    (start, end.max(start))
}

fn contract_uses_tag(c: &ContractRec, tag: &str) -> bool {
    c.seller_tag == tag || c.buyer_tag == tag
}

/// Active transport slots occupied by `tag` at `tick` (contracts whose interval covers `tick`).
pub fn transport_used_at(state: &CampaignState, tag: &str, tick: i64) -> i64 {
    state
        .contracts
        .values()
        .filter(|c| c.status == "active" && contract_uses_tag(c, tag))
        .filter(|c| {
            let (start, end) = contract_transport_interval(c);
            start <= tick && tick <= end
        })
        .count() as i64
}

/// Earliest tick >= `tick` at which both seller and buyer have a free transport slot.
pub fn next_transport_slot(
    state: &CampaignState,
    seller: &str,
    buyer: &str,
    tick: i64,
    seller_capacity: i64,
    buyer_capacity: i64,
) -> i64 {
    let mut candidates = BTreeSet::new();
    candidates.insert(tick);
    for c in state.contracts.values() {
        if c.status != "active" || (!contract_uses_tag(c, seller) && !contract_uses_tag(c, buyer)) {
            continue;
        }
        let (_, end) = contract_transport_interval(c);
        if end.saturating_add(1) > tick {
            candidates.insert(end.saturating_add(1));
        }
    }
    for candidate in candidates {
        let used = |tag: &str| -> i64 {
            state
                .contracts
                .values()
                .filter(|c| c.status == "active" && contract_uses_tag(c, tag))
                .filter(|c| {
                    let (start, end) = contract_transport_interval(c);
                    start <= candidate && candidate <= end
                })
                .count() as i64
        };
        if used(seller) < seller_capacity.max(1) && used(buyer) < buyer_capacity.max(1) {
            return candidate;
        }
    }
    tick
}

/// Default plan: split into lots of `lot_size`, first due after `lead_days + route_days`,
/// then every `lot_interval_days`.
pub fn default_schedule_with_route(
    offer: &OfferDef,
    qty: i64,
    tick: i64,
    route_days: i64,
) -> Vec<ScheduleEntry> {
    let mut out = Vec::new();
    let mut left = qty;
    let mut i = 0i64;
    while left > 0 {
        let lot = left.min(offer.lot_size.max(1));
        out.push(ScheduleEntry {
            qty: lot,
            due_tick: tick + offer.lead_days + route_days.max(0) + i * offer.lot_interval_days,
        });
        left -= lot;
        i += 1;
    }
    out
}

/// Default plan without a route allowance (kept for callers/tests that only need lot spacing).
pub fn default_schedule(offer: &OfferDef, qty: i64, tick: i64) -> Vec<ScheduleEntry> {
    default_schedule_with_route(offer, qty, tick, 0)
}

/// `list_design_offer` — list an exportable, non-retired design revision of `seller_tag` as a
/// targeted export offer for `buyer_tag`. The produced model id is resolved when the offer is
/// contracted/delivered; the seller's reserve is not reserved or consumed.
#[allow(clippy::too_many_arguments)]
pub fn list_design_offer(
    state: &mut CampaignState,
    defs: &Definitions,
    seller_tag: &str,
    design_id: &str,
    buyer_tag: &str,
    price_cents: i64,
    quantity: Option<i64>,
    tick: i64,
) -> Result<String, CmdError> {
    let seller = state
        .ledger
        .get(seller_tag)
        .cloned()
        .ok_or_else(|| CmdError::new("country.unknown", seller_tag))?;
    if !state.ledger.contains_key(buyer_tag) {
        return Err(CmdError::new("country.unknown", buyer_tag));
    }
    if seller_tag == buyer_tag {
        return Err(CmdError::new("offer.self", buyer_tag));
    }
    let design = state
        .designs
        .get(design_id)
        .cloned()
        .ok_or_else(|| CmdError::new("design.unknown", design_id))?;
    if design.tag != seller_tag {
        return Err(CmdError::new("design.not_owned", design_id));
    }
    if design.status == "retired" {
        return Err(CmdError::new("design.retired", design_id));
    }
    if !design.exportable {
        return Err(CmdError::new("design.not_exportable", design_id));
    }
    let qty = quantity.unwrap_or(DESIGN_EXPORT_DEFAULT_QTY);
    if qty <= 0 || qty > DESIGN_EXPORT_MAX_QTY {
        return Err(CmdError::new(
            "offer.bad_quantity",
            &format!("1..={DESIGN_EXPORT_MAX_QTY}"),
        ));
    }
    if price_cents <= 0 {
        return Err(CmdError::new("offer.bad_price", &price_cents.to_string()));
    }
    let model = crate::design::produced_model_id(defs, &design)
        .ok_or_else(|| CmdError::new("equipment.unknown", design_id))?;
    if state.design_offers.values().any(|o| {
        o.seller == seller_tag
            && o.design_id.as_deref() == Some(design_id)
            && o.buyer_tag.as_deref() == Some(buyer_tag)
            && offer_remaining(state, o) > 0
    }) {
        return Err(CmdError::new("offer.already_listed", design_id));
    }
    state.seq += 1;
    let id = format!(
        "offer.export.{}.{}",
        seller_tag.to_ascii_lowercase(),
        state.seq
    );
    let offer = OfferDef {
        id: id.clone(),
        name_key: "market.design_offer".into(),
        seller: seller_tag.to_string(),
        model,
        quantity: qty,
        condition: "new".into(),
        unit_price_cents: price_cents,
        currency: "USD".into(),
        available_from: date_at(defs, tick),
        export: ExportPolicy {
            embargoed_to: seller.embargoes.clone(),
        },
        lead_days: DESIGN_EXPORT_LEAD_DAYS,
        lot_size: DESIGN_EXPORT_LOT_SIZE.min(qty).max(1),
        lot_interval_days: DESIGN_EXPORT_LOT_INTERVAL_DAYS,
        design_id: Some(design_id.to_string()),
        buyer_tag: Some(buyer_tag.to_string()),
    };
    state.design_offers.insert(id.clone(), offer);
    state.push_log(
        tick,
        Some(seller_tag),
        "offer.design_listed",
        &[
            ("offer", id.clone()),
            ("design", design.label.clone()),
            ("buyer", buyer_tag.to_string()),
            ("price", price_cents.to_string()),
        ],
    );
    Ok(id)
}

/// Own design-export listings for the seller's market panel (remaining cap, price, buyer).
pub fn design_offer_listings(
    state: &CampaignState,
    defs: &Definitions,
    seller_tag: &str,
) -> Vec<serde_json::Value> {
    state
        .design_offers
        .values()
        .filter(|o| o.seller == seller_tag)
        .map(|o| {
            let active_contracts = state
                .contracts
                .values()
                .filter(|c| c.offer_id == o.id && c.status == "active")
                .count();
            serde_json::json!({
                "id": o.id,
                "nameKey": o.name_key,
                "designId": o.design_id,
                "model": o.model,
                "category": crate::design::resolve_equipment(state, defs, &o.model).map(|m| m.category).unwrap_or_default(),
                "buyerTag": o.buyer_tag,
                "quantity": o.quantity,
                "remaining": offer_remaining(state, o),
                "unitPriceCents": o.unit_price_cents,
                "currency": o.currency,
                "availableFrom": o.available_from,
                "leadDays": o.lead_days,
                "lotSize": o.lot_size,
                "lotIntervalDays": o.lot_interval_days,
                "activeContracts": active_contracts,
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn create_contract(
    state: &mut CampaignState,
    defs: &Definitions,
    offer_id: &str,
    buyer_tag: &str,
    qty: i64,
    schedule: Option<Vec<ScheduleEntry>>,
    destination: Option<String>,
    insured: Option<bool>,
    tick: i64,
    facts: Option<&WorldFacts>,
) -> Result<String, CmdError> {
    let Some(offer) = find_offer(state, defs, offer_id) else {
        return Err(CmdError::new("offer.unknown", offer_id));
    };
    if !state.ledger.contains_key(buyer_tag) {
        return Err(CmdError::new("country.unknown", buyer_tag));
    }
    if !state.ledger.contains_key(&offer.seller) {
        return Err(CmdError::new("country.unknown", &offer.seller));
    }
    if buyer_tag == offer.seller {
        return Err(CmdError::new("contract.self", &offer.seller));
    }
    let design_export = offer.design_id.is_some();
    if let Some(target) = &offer.buyer_tag {
        if target != buyer_tag {
            return Err(CmdError::new("contract.wrong_buyer", target));
        }
    }
    if let Some(design_id) = &offer.design_id {
        let valid = state
            .designs
            .get(design_id)
            .map(|d| d.tag == offer.seller && d.status != "retired" && d.exportable)
            .unwrap_or(false);
        if !valid {
            return Err(CmdError::new("offer.design_unavailable", design_id));
        }
    }
    if date_at(defs, tick).as_str() < offer.available_from.as_str() {
        return Err(CmdError::new(
            "offer.not_available",
            &format!("{} from {}", offer.id, offer.available_from),
        ));
    }
    let climate = effective_climate(state, defs, facts);
    if is_embargoed_with(state, &offer, buyer_tag, &climate) {
        return Err(CmdError::new(
            "contract.embargoed",
            &format!("{} -> {}", offer.seller, buyer_tag),
        ));
    }
    if has_pair(&climate.at_war, &offer.seller, buyer_tag) {
        return Err(CmdError::new(
            "contract.at_war",
            &format!("{} -> {}", offer.seller, buyer_tag),
        ));
    }
    if qty <= 0 {
        return Err(CmdError::new("contract.bad_quantity", &qty.to_string()));
    }
    let remaining = offer_remaining(state, &offer);
    let on_hand = state
        .ledger
        .get(&offer.seller)
        .and_then(|l| l.stockpile.get(&offer.model))
        .copied()
        .unwrap_or(0);
    if qty > remaining {
        return Err(CmdError::new(
            "contract.offer_exhausted",
            &format!("offer has {remaining} left"),
        ));
    }
    if !design_export && qty > on_hand {
        return Err(CmdError::new(
            "contract.seller_stock",
            &format!("seller holds {on_hand} unreserved {}", offer.model),
        ));
    }
    let total = qty
        .checked_mul(offer.unit_price_cents)
        .ok_or_else(|| CmdError::new("contract.bad_quantity", "price overflow"))?;
    let distance_km = route_distance_km(&offer.seller, buyer_tag);
    let route = route_days(distance_km);
    let risk_bps = convoy_risk_bps(&climate, &offer.seller, buyer_tag);
    let insured_flag = insured.unwrap_or(true) && risk_bps > 0;
    let insurance_cents = if insured_flag {
        insurance_premium_cents(total, risk_bps)
    } else {
        0
    };
    let pay_total = total.saturating_add(insurance_cents);
    let buyer_budget = state
        .ledger
        .get(buyer_tag)
        .map(|l| l.budget_cents)
        .unwrap_or(0);
    if buyer_budget < pay_total {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {pay_total}, have {buyer_budget}"),
        ));
    }
    if let Some(dest) = &destination {
        let exists = state
            .ledger
            .get(buyer_tag)
            .map(|l| l.formations.contains_key(dest))
            .unwrap_or(false);
        if !exists {
            return Err(CmdError::new("formation.unknown", dest));
        }
    }
    let entries = schedule.unwrap_or_else(|| default_schedule_with_route(&offer, qty, tick, route));
    if entries.is_empty() || entries.len() > 24 {
        return Err(CmdError::new(
            "contract.bad_schedule",
            "schedule must list 1..24 shipments",
        ));
    }
    let mut sum = 0i64;
    for e in &entries {
        if e.qty <= 0 || e.due_tick < tick {
            return Err(CmdError::new(
                "contract.bad_schedule",
                "invalid shipment quantity or due day",
            ));
        }
        sum += e.qty;
    }
    if sum != qty {
        return Err(CmdError::new(
            "contract.bad_schedule",
            &format!("shipment quantities sum to {sum}, contract quantity is {qty}"),
        ));
    }
    let seller_capacity = transport_capacity_with(defs, &offer.seller, &climate);
    let buyer_capacity = transport_capacity_with(defs, buyer_tag, &climate);
    let slot_start = next_transport_slot(
        state,
        &offer.seller,
        buyer_tag,
        tick,
        seller_capacity,
        buyer_capacity,
    );
    let wait_days = (slot_start - tick).max(0);
    let category = crate::design::resolve_equipment(state, defs, &offer.model)
        .map(|m| m.category)
        .unwrap_or_default();
    // Reserve seller stock (equipment offers only) and escrow buyer money atomically. A design
    // export is built for the buyer on delivery, so the seller's reserve is untouched.
    if !design_export {
        let seller = state.ledger.get_mut(&offer.seller).expect("checked");
        let left = on_hand - qty;
        if left <= 0 {
            seller.stockpile.remove(&offer.model);
        } else {
            seller.stockpile.insert(offer.model.clone(), left);
        }
    }
    let buyer = state.ledger.get_mut(buyer_tag).expect("checked");
    buyer.budget_cents -= pay_total;
    state.seq += 1;
    let id = format!("contract.{}", state.seq);
    // Shift the requested schedule by the transport wait, then sort by due day (stable by
    // schedule order) and re-index.
    let mut ordered: Vec<ScheduleEntry> = entries
        .into_iter()
        .map(|e| ScheduleEntry {
            qty: e.qty,
            due_tick: e.due_tick + wait_days,
        })
        .collect();
    ordered.sort_by_key(|e| e.due_tick);
    let shipments: Vec<ShipmentRec> = ordered
        .into_iter()
        .enumerate()
        .map(|(i, e)| ShipmentRec {
            index: i as i64,
            qty: e.qty,
            due_tick: e.due_tick,
            status: "pending".into(),
            delivered_tick: None,
        })
        .collect();
    state.contracts.insert(
        id.clone(),
        ContractRec {
            id: id.clone(),
            offer_id: offer.id.clone(),
            seller_tag: offer.seller.clone(),
            buyer_tag: buyer_tag.to_string(),
            model_id: offer.model.clone(),
            category,
            qty,
            unit_price_cents: offer.unit_price_cents,
            total_cents: total,
            paid_cents: pay_total,
            refunded_cents: 0,
            seller_received_cents: 0,
            reserved_qty: qty,
            shipments,
            status: "active".into(),
            created_tick: tick,
            destination_formation_id: destination,
            design_export,
            distance_km,
            route_days: route,
            transport_delay_days: wait_days,
            transport_start_tick: slot_start,
            risk_bps,
            insured: insured_flag,
            insurance_cents,
            lost_qty: 0,
            lost_value_cents: 0,
        },
    );
    state.push_log(
        tick,
        Some(buyer_tag),
        "contract.signed",
        &[
            ("contract", id.clone()),
            ("qty", qty.to_string()),
            ("total", total.to_string()),
            ("model", offer.model.clone()),
            ("risk", risk_bps.to_string()),
            ("insurance", insurance_cents.to_string()),
            ("delay", wait_days.to_string()),
            ("distance", distance_km.to_string()),
        ],
    );
    Ok(id)
}

fn deliver_shipment(
    state: &mut CampaignState,
    contract_id: &str,
    shipment_index: usize,
    tick: i64,
) {
    let Some(c) = state.contracts.get(contract_id).cloned() else {
        return;
    };
    let Some(ship) = c.shipments.get(shipment_index).cloned() else {
        return;
    };
    if ship.status != "pending" {
        return; // idempotent guard: no double delivery
    }
    let dest_exists = c
        .destination_formation_id
        .as_ref()
        .map(|d| {
            state
                .ledger
                .get(&c.buyer_tag)
                .map(|l| l.formations.contains_key(d))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if let Some(buyer) = state.ledger.get_mut(&c.buyer_tag) {
        if dest_exists {
            if let Some(f) = c
                .destination_formation_id
                .as_ref()
                .and_then(|d| buyer.formations.get_mut(d))
            {
                *f.equipment
                    .entry(c.category.clone())
                    .or_default()
                    .entry(c.model_id.clone())
                    .or_insert(0) += ship.qty;
            }
        } else {
            *buyer.stockpile.entry(c.model_id.clone()).or_insert(0) += ship.qty;
        }
    }
    if let Some(contract) = state.contracts.get_mut(contract_id) {
        if let Some(s) = contract.shipments.get_mut(shipment_index) {
            s.status = "delivered".into();
            s.delivered_tick = Some(tick);
        }
        contract.reserved_qty = (contract.reserved_qty - ship.qty).max(0);
        contract.seller_received_cents += ship.qty * contract.unit_price_cents;
    }
    state.push_log(
        tick,
        Some(&c.buyer_tag),
        "contract.delivered",
        &[
            ("contract", contract_id.to_string()),
            ("qty", ship.qty.to_string()),
            ("model", c.model_id.clone()),
        ],
    );
}

/// Settle one intercepted shipment: mark it lost, release its reserved quantity and refund its
/// value when the contract is insured. Unlike a cancellation/interruption, intercepted goods are
/// not returned to the seller's stockpile. Reuses the same escrow/refund accounting and is
/// idempotent (only pending shipments can be lost).
fn lose_shipment(state: &mut CampaignState, contract_id: &str, shipment_index: usize, tick: i64) {
    let Some(c) = state.contracts.get(contract_id).cloned() else {
        return;
    };
    let Some(ship) = c.shipments.get(shipment_index).cloned() else {
        return;
    };
    if ship.status != "pending" {
        return;
    }
    let value = ship.qty.saturating_mul(c.unit_price_cents);
    let refund = if c.insured { value } else { 0 };
    if refund > 0 {
        if let Some(buyer) = state.ledger.get_mut(&c.buyer_tag) {
            buyer.budget_cents = buyer.budget_cents.saturating_add(refund);
        }
    }
    if let Some(contract) = state.contracts.get_mut(contract_id) {
        if let Some(s) = contract.shipments.get_mut(shipment_index) {
            s.status = "lost".into();
        }
        contract.reserved_qty = (contract.reserved_qty - ship.qty).max(0);
        contract.refunded_cents = contract.refunded_cents.saturating_add(refund);
        contract.lost_qty = contract.lost_qty.saturating_add(ship.qty);
        contract.lost_value_cents = contract.lost_value_cents.saturating_add(value);
    }
    state.push_log(
        tick,
        Some(&c.buyer_tag),
        "contract.convoy_lost",
        &[
            ("contract", contract_id.to_string()),
            ("qty", ship.qty.to_string()),
            ("value", value.to_string()),
            ("refund", refund.to_string()),
            ("insured", if c.insured { "1" } else { "0" }.to_string()),
        ],
    );
}

/// Sync the public market climate, interrupt contracts blocked by war/sanctions, update convoy
/// risk, resolve due shipments (deterministic interception roll per shipment) and complete
/// contracts with nothing pending.
pub fn step_market(state: &mut CampaignState, defs: &Definitions, tick: i64, facts: &WorldFacts) {
    sync_climate(state, defs, facts);
    let ids: Vec<String> = state.contracts.keys().cloned().collect();
    for id in ids {
        let Some(c) = state.contracts.get(&id).cloned() else {
            continue;
        };
        if c.status != "active" {
            continue;
        }
        // War or an engine/campaign arms embargo interrupts active contracts like apply_embargo.
        let offer_blocked = state
            .ledger
            .get(&c.seller_tag)
            .map(|l| l.embargoes.iter().any(|t| t == &c.buyer_tag))
            .unwrap_or(false);
        let climate = state.market_climate.clone();
        if has_pair(&climate.at_war, &c.seller_tag, &c.buyer_tag)
            || offer_blocked
            || climate
                .sanctioned
                .iter()
                .any(|(s, t)| s == &c.seller_tag && t == &c.buyer_tag)
        {
            let _ = settle_active_contract(state, &id, "interrupted", tick);
            continue;
        }
        let risk = convoy_risk_bps(&climate, &c.seller_tag, &c.buyer_tag);
        if let Some(contract) = state.contracts.get_mut(&id) {
            contract.risk_bps = risk;
        }
        let Some(c) = state.contracts.get(&id).cloned() else {
            continue;
        };
        let mut due: Vec<(usize, i64, i64)> = c
            .shipments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.status == "pending" && s.due_tick <= tick)
            .map(|(i, s)| (i, s.due_tick, s.index))
            .collect();
        due.sort_by_key(|(_, t, idx)| (*t, *idx));
        for (i, _, ship_index) in due {
            let risk_now = state.contracts.get(&id).map(|c| c.risk_bps).unwrap_or(risk);
            let lost = if risk_now > 0 {
                let roll = roll_text(
                    &format!("convoy:{}:{}:{}", state.seed, id, ship_index),
                    tick,
                );
                roll < risk_now
            } else {
                false
            };
            if lost {
                lose_shipment(state, &id, i, tick);
            } else {
                deliver_shipment(state, &id, i, tick);
            }
        }
        let still_pending = state
            .contracts
            .get(&id)
            .map(|c| c.shipments.iter().any(|s| s.status == "pending"))
            .unwrap_or(false);
        if !still_pending {
            if let Some(c) = state.contracts.get_mut(&id) {
                if c.status == "active" {
                    c.status = if c.lost_qty > 0 {
                        "interrupted".into()
                    } else {
                        "completed".into()
                    };
                }
            }
        }
    }
}

/// Cancel or interrupt an active contract: cancel pending shipments, refund the undelivered
/// value to the buyer, return the reserved goods to the seller. No-op if already settled.
pub fn settle_active_contract(
    state: &mut CampaignState,
    contract_id: &str,
    reason: &str,
    tick: i64,
) -> Result<ContractRec, CmdError> {
    let Some(c) = state.contracts.get(contract_id).cloned() else {
        return Err(CmdError::new("contract.unknown", contract_id));
    };
    if c.status != "active" {
        return Ok(c);
    }
    let Some(_) = state.ledger.get(&c.buyer_tag) else {
        return Err(CmdError::new("country.unknown", &c.buyer_tag));
    };
    let Some(_) = state.ledger.get(&c.seller_tag) else {
        return Err(CmdError::new("country.unknown", &c.seller_tag));
    };
    let mut refund = 0i64;
    let mut unreceived = 0i64;
    for s in c.shipments.iter().filter(|s| s.status == "pending") {
        refund += s.qty * c.unit_price_cents;
        unreceived += s.qty;
    }
    let returned = c.reserved_qty.min(unreceived);
    if let Some(contract) = state.contracts.get_mut(contract_id) {
        for s in contract.shipments.iter_mut() {
            if s.status == "pending" {
                s.status = "cancelled".into();
            }
        }
        contract.reserved_qty = (contract.reserved_qty - returned).max(0);
        contract.refunded_cents += refund;
        contract.status = reason.to_string();
    }
    if returned > 0 && !c.design_export {
        if let Some(seller) = state.ledger.get_mut(&c.seller_tag) {
            *seller.stockpile.entry(c.model_id.clone()).or_insert(0) += returned;
        }
    }
    if refund > 0 {
        if let Some(buyer) = state.ledger.get_mut(&c.buyer_tag) {
            buyer.budget_cents += refund;
        }
    }
    let key = if reason == "interrupted" {
        "contract.interrupted"
    } else {
        "contract.cancelled"
    };
    state.push_log(
        tick,
        Some(&c.buyer_tag),
        key,
        &[
            ("contract", contract_id.to_string()),
            ("refund", refund.to_string()),
            ("qty", returned.to_string()),
        ],
    );
    Ok(state.contracts.get(contract_id).cloned().unwrap_or(c))
}

pub fn cancel_contract(
    state: &mut CampaignState,
    contract_id: &str,
    tick: i64,
) -> Result<ContractRec, CmdError> {
    settle_active_contract(state, contract_id, "cancelled", tick)
}

pub fn interrupt_contract(
    state: &mut CampaignState,
    contract_id: &str,
    tick: i64,
) -> Result<ContractRec, CmdError> {
    settle_active_contract(state, contract_id, "interrupted", tick)
}

/// Apply an arms embargo from seller to target: interrupts active contracts between them.
pub fn apply_embargo(
    state: &mut CampaignState,
    seller_tag: &str,
    target_tag: &str,
    tick: i64,
) -> Result<Vec<String>, CmdError> {
    if !state.ledger.contains_key(seller_tag) {
        return Err(CmdError::new("country.unknown", seller_tag));
    }
    if seller_tag == target_tag {
        return Err(CmdError::new("embargo.self", ""));
    }
    if let Some(seller) = state.ledger.get_mut(seller_tag) {
        if !seller.embargoes.iter().any(|t| t == target_tag) {
            seller.embargoes.push(target_tag.to_string());
        }
    }
    let ids: Vec<String> = state
        .contracts
        .values()
        .filter(|c| c.status == "active" && c.seller_tag == seller_tag && c.buyer_tag == target_tag)
        .map(|c| c.id.clone())
        .collect();
    let mut interrupted = Vec::new();
    for id in ids {
        settle_active_contract(state, &id, "interrupted", tick)?;
        interrupted.push(id);
    }
    Ok(interrupted)
}

/// Public offer listing for the buyer (sellable = min(remaining offer, unreserved seller stock)).
/// Includes the projected route, transport capacity/queue, risk and insurance estimate (issue #14).
pub fn offer_view(
    state: &CampaignState,
    defs: &Definitions,
    buyer_tag: &str,
) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    let buyer_budget = state
        .ledger
        .get(buyer_tag)
        .map(|l| l.budget_cents)
        .unwrap_or(0);
    let tick = state.last_tick;
    let mut climate = state.market_climate.clone();
    fill_fallback_pools(defs, &mut climate);
    for offer in all_offers(state, defs) {
        let is_design = offer.design_id.is_some();
        if is_design {
            if let Some(target) = &offer.buyer_tag {
                if target != buyer_tag {
                    continue;
                }
            }
        }
        let remaining = offer_remaining(state, &offer);
        let stock = if is_design {
            0
        } else {
            state
                .ledger
                .get(&offer.seller)
                .and_then(|l| l.stockpile.get(&offer.model))
                .copied()
                .unwrap_or(0)
        };
        let sellable = if is_design {
            remaining
        } else {
            remaining.min(stock)
        };
        let embargoed = is_embargoed_with(state, &offer, buyer_tag, &climate);
        let at_war = has_pair(&climate.at_war, &offer.seller, buyer_tag);
        let risk_bps = convoy_risk_bps(&climate, &offer.seller, buyer_tag);
        let premium_bps = insurance_premium_bps(risk_bps);
        let insurance_estimate = insurance_premium_cents(offer.unit_price_cents, risk_bps);
        let distance_km = route_distance_km(&offer.seller, buyer_tag);
        let route = route_days(distance_km);
        let seller_capacity = transport_capacity_with(defs, &offer.seller, &climate);
        let buyer_capacity = transport_capacity_with(defs, buyer_tag, &climate);
        let seller_used = transport_used_at(state, &offer.seller, tick);
        let buyer_used = transport_used_at(state, buyer_tag, tick);
        let wait_days = (next_transport_slot(
            state,
            &offer.seller,
            buyer_tag,
            tick,
            seller_capacity,
            buyer_capacity,
        ) - tick)
            .max(0);
        out.push(serde_json::json!({
            "id": offer.id,
            "nameKey": offer.name_key,
            "seller": offer.seller,
            "model": offer.model,
            "category": crate::design::resolve_equipment(state, defs, &offer.model).map(|m| m.category).unwrap_or_default(),
            "quantity": offer.quantity,
            "remaining": remaining,
            "stockOnHand": stock,
            "sellable": sellable,
            "condition": offer.condition,
            "unitPriceCents": offer.unit_price_cents,
            "currency": offer.currency,
            "leadDays": offer.lead_days,
            "lotSize": offer.lot_size,
            "lotIntervalDays": offer.lot_interval_days,
            "distanceKm": distance_km,
            "routeDays": route,
            "effectiveLeadDays": offer.lead_days + route,
            "transportWaitDays": wait_days,
            "sellerCapacity": seller_capacity,
            "sellerUsed": seller_used,
            "buyerCapacity": buyer_capacity,
            "buyerUsed": buyer_used,
            "riskBps": risk_bps,
            "insuranceRateBps": premium_bps,
            "insuranceEstimateCents": insurance_estimate,
            "embargoed": embargoed,
            "atWar": at_war,
            "affordable": buyer_budget >= offer.unit_price_cents,
            "availableFrom": offer.available_from,
            "designExport": is_design,
            "designId": offer.design_id,
            "buyerTag": offer.buyer_tag,
        }));
    }
    out.sort_by(|a, b| {
        a["id"]
            .as_str()
            .unwrap_or("")
            .cmp(b["id"].as_str().unwrap_or(""))
    });
    out
}
/// Number of distinct categories a seller currently lists (used by AI / summaries).
pub fn seller_categories(defs: &Definitions, seller: &str) -> BTreeSet<String> {
    defs.offers
        .values()
        .filter(|o| o.seller == seller)
        .filter_map(|o| defs.models.get(&o.model).map(|m| m.category.clone()))
        .collect::<BTreeSet<_>>()
}

/// Sum of reserved + on-hand units per model for a country (diagnostics).
pub fn stock_summary(state: &CampaignState, tag: &str) -> BTreeMap<String, i64> {
    state
        .ledger
        .get(tag)
        .map(|l| l.stockpile.clone())
        .unwrap_or_default()
}
