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

use crate::defs::{Definitions, ExportPolicy, OfferDef, date_at};
use crate::state::{CampaignState, CmdError, ContractRec, ShipmentRec};
use std::collections::{BTreeMap, BTreeSet};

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
    offer.export.embargoed_to.iter().any(|t| t == buyer_tag)
        || state
            .ledger
            .get(&offer.seller)
            .map(|l| l.embargoes.iter().any(|t| t == buyer_tag))
            .unwrap_or(false)
}

/// Default plan: split into lots of `lot_size`, first due after `lead_days`, then every
/// `lot_interval_days`.
pub fn default_schedule(offer: &OfferDef, qty: i64, tick: i64) -> Vec<ScheduleEntry> {
    let mut out = Vec::new();
    let mut left = qty;
    let mut i = 0i64;
    while left > 0 {
        let lot = left.min(offer.lot_size.max(1));
        out.push(ScheduleEntry {
            qty: lot,
            due_tick: tick + offer.lead_days + i * offer.lot_interval_days,
        });
        left -= lot;
        i += 1;
    }
    out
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
    tick: i64,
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
    if is_embargoed(state, &offer, buyer_tag) {
        return Err(CmdError::new(
            "contract.embargoed",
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
    let buyer_budget = state
        .ledger
        .get(buyer_tag)
        .map(|l| l.budget_cents)
        .unwrap_or(0);
    if buyer_budget < total {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {total}, have {buyer_budget}"),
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
    let entries = schedule.unwrap_or_else(|| default_schedule(&offer, qty, tick));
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
    buyer.budget_cents -= total;
    state.seq += 1;
    let id = format!("contract.{}", state.seq);
    // Sort shipments by due day (stable by schedule order) and re-index.
    let mut ordered: Vec<ScheduleEntry> = entries;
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
            paid_cents: total,
            refunded_cents: 0,
            seller_received_cents: 0,
            reserved_qty: qty,
            shipments,
            status: "active".into(),
            created_tick: tick,
            destination_formation_id: destination,
            design_export,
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

/// Deliver every shipment whose due day has arrived; complete contracts with nothing pending.
pub fn step_market(state: &mut CampaignState, tick: i64) {
    let ids: Vec<String> = state.contracts.keys().cloned().collect();
    for id in ids {
        let Some(c) = state.contracts.get(&id).cloned() else {
            continue;
        };
        if c.status != "active" {
            continue;
        }
        let mut due: Vec<(usize, i64, i64)> = c
            .shipments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.status == "pending" && s.due_tick <= tick)
            .map(|(i, s)| (i, s.due_tick, s.index))
            .collect();
        due.sort_by_key(|(_, t, idx)| (*t, *idx));
        for (i, _, _) in due {
            deliver_shipment(state, &id, i, tick);
        }
        let still_pending = state
            .contracts
            .get(&id)
            .map(|c| c.shipments.iter().any(|s| s.status == "pending"))
            .unwrap_or(false);
        if !still_pending {
            if let Some(c) = state.contracts.get_mut(&id) {
                if c.status == "active" {
                    c.status = "completed".into();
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
        let embargoed = is_embargoed(state, &offer, buyer_tag);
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
            "embargoed": embargoed,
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
