//! Public projection of the campaign systems for the UI mirror. Read-only view built on demand;
//! hidden truths (intelligence ground truth, internal rolls) and private AI scratch never appear.

use crate::Campaign;
use crate::defs::{Definitions, date_at};
use crate::design::{design_mission_power, design_model_id, mission_power, produced_model_id};
use crate::force::{compute_totals, formation_readiness, pending_deliveries, template_revision};
use crate::intel::report_reliability;
use crate::market;
use crate::state::CampaignState;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub fn catalog_json(defs: &Definitions) -> Value {
    let mut equipment = Map::new();
    for m in defs.models.values() {
        equipment.insert(m.id.clone(), json!({
            "id": m.id, "nameKey": m.name_key, "category": m.category, "origin": m.origin,
            "introduced": m.introduced, "requiresTech": m.requires_tech, "costCents": m.cost_cents, "buildDays": m.build_days,
            "upkeepCentsPerDay": m.upkeep_cents_per_day, "fuelLitresPerDay": m.fuel_litres_per_day,
            "crew": m.crew, "stats": m.stats, "source": { "ref": m.source.r#ref, "status": m.source.status },
        }));
    }
    let mut categories = Map::new();
    for c in defs.categories.values() {
        categories.insert(
            c.id.clone(),
            json!({ "id": c.id, "nameKey": c.name_key, "branch": c.branch }),
        );
    }
    let techs: Vec<Value> = defs
        .techs
        .values()
        .map(|t| {
            json!({
                "id": t.id, "nameKey": t.name_key, "summaryKey": t.summary_key, "year": t.year, "days": t.days,
                "prerequisites": t.prerequisites, "unlocks": t.effects.unlocks,
            })
        })
        .collect();
    let mut designer_categories = Vec::new();
    let mut by_cat: BTreeMap<String, Vec<&crate::defs::ModuleDef>> = BTreeMap::new();
    for m in defs.modules.values() {
        by_cat.entry(m.category.clone()).or_default().push(m);
    }
    for (cat, mods) in by_cat {
        let slots: Vec<String> = defs
            .designers
            .values()
            .filter(|d| d.category == cat)
            .flat_map(|d| d.platforms.iter().flat_map(|p| p.slots.clone()))
            .collect();
        let mut slots_sorted = slots;
        slots_sorted.sort();
        slots_sorted.dedup();
        designer_categories.push(json!({
            "category": cat,
            "categoryNameKey": format!("designer.category.{cat}"),
            "slots": slots_sorted,
            "modules": mods.iter().map(|m| json!({
                "id": m.id, "nameKey": m.name_key, "slot": m.slot, "weight": m.weight,
                "availableFrom": m.available_from, "requiresTech": m.requires_tech, "effects": m.effects,
            })).collect::<Vec<_>>(),
        }));
    }
    let designers: Vec<Value> = defs.designers.values().map(|d| json!({
        "id": d.id, "nameKey": d.name_key, "country": d.country, "category": d.category,
        "requiresTech": d.requires_tech, "capacity": d.capacity,
        "platforms": defs.platforms.values().filter(|p| p.designer_id == d.id).map(|p| json!({
            "id": p.id, "nameKey": p.name_key, "baseModel": p.base_model, "maxWeight": p.max_weight,
            "baseStats": p.base_stats, "slots": p.slots, "allowedModules": p.allowed_modules,
        })).collect::<Vec<_>>(),
    })).collect();
    let mut unit_types = Map::new();
    for u in defs.unit_types.values() {
        unit_types.insert(u.id.clone(), json!({
            "id": u.id, "nameKey": u.name_key, "branch": u.branch, "requiresTech": u.requires_tech, "personnel": u.personnel,
            "equipment": u.equipment.iter().map(|e| json!({ "category": e.category, "count": e.count })).collect::<Vec<_>>(),
            "fuelLitresPerDay": u.fuel_litres_per_day, "supplyTonsPerDay": u.supply_tons_per_day,
            "trainingDays": u.training_days, "baseCostCents": u.base_cost_cents,
            "mobility": { "speedKmh": u.mobility.speed_kmh, "mode": u.mobility.mode },
            "combat": { "attack": u.combat.attack, "defense": u.combat.defense, "breakthrough": u.combat.breakthrough },
            "tags": u.tags,
        }));
    }
    let offers: Vec<Value> = defs.offers.values().map(|o| json!({
        "id": o.id, "nameKey": o.name_key, "seller": o.seller, "model": o.model, "quantity": o.quantity,
        "condition": o.condition, "unitPriceCents": o.unit_price_cents, "currency": o.currency,
        "availableFrom": o.available_from, "leadDays": o.lead_days, "lotSize": o.lot_size,
        "lotIntervalDays": o.lot_interval_days, "embargoedTo": o.export.embargoed_to,
    })).collect();
    let missions: Vec<Value> = defs.missions.values().map(|m| json!({
        "id": m.id, "nameKey": m.name_key, "descriptionKey": m.description_key, "domain": m.domain,
        "durationDays": m.duration_days, "costCents": m.cost_cents, "exposureBps": m.exposure_bps,
    })).collect();
    let funding: Vec<Value> = defs.funding.iter().map(|f| json!({
        "level": f.level, "nameKey": f.name_key, "dailyCostCents": f.daily_cost_cents, "successBonusBps": f.success_bonus_bps,
    })).collect();
    let agencies: Vec<Value> = defs
        .agencies
        .values()
        .map(|a| json!({ "id": a.id, "nameKey": a.name_key, "country": a.country }))
        .collect();
    let decisions: Vec<Value> = defs.decisions.values().map(|d| json!({
        "id": d.id, "nameKey": d.name_key, "descriptionKey": d.description_key, "countries": d.countries,
        "availableFrom": d.available_from, "costCents": d.cost_cents, "cooldownDays": d.cooldown_days,
    })).collect();
    let events: Vec<Value> = defs.events.values().map(|e| json!({
        "id": e.id, "nameKey": e.name_key, "bodyKey": e.body_key, "kind": e.kind,
        "dateFrom": e.trigger.date_from, "dateTo": e.trigger.date_to,
        "choices": e.choices.iter().map(|c| json!({ "id": c.id, "labelKey": c.label_key })).collect::<Vec<_>>(),
    })).collect();
    let countries: Vec<Value> = defs
        .countries
        .values()
        .map(|c| {
            json!({
                "tag": c.tag, "nameKey": c.name_key, "startDate": c.start_date, "researchSlots": c.research_slots,
                "start": { "population": c.start.population, "gdpMusd": c.start.gdp_musd },
                "government": { "leader": c.government.leader, "partyKey": c.government.party_key, "ideologyKey": c.government.ideology_key, "termEnd": c.government.term_end },
                "indicators": c.indicators,
                "parties": c.parties.iter().map(|p| json!({
                    "nameKey": p.name_key, "ideologyKey": p.ideology_key, "role": p.role,
                })).collect::<Vec<_>>(),
                "regions": c.regions.iter().map(|r| json!({
                    "nameKey": r.name_key, "typeKey": r.type_key,
                    "population": r.population, "gdpShareBps": r.gdp_share_bps,
                    "industry": r.industry, "energy": r.energy, "resources": r.resources,
                    "agriculture": r.agriculture,
                    "ports": r.ports, "airports": r.airports, "railKm": r.rail_km,
                    "supplyHubs": r.supply_hubs,
                    "armyBases": r.army_bases, "airBases": r.air_bases, "navalBases": r.naval_bases,
                })).collect::<Vec<_>>(),
                "dataStatus": c.data_status,
                "sources": c.sources.iter().map(|s| json!({ "ref": s.r#ref, "status": s.status })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "equipment": equipment, "categories": categories, "techs": techs,
        "designerCategories": designer_categories, "designers": designers, "unitTypes": unit_types,
        "offers": offers, "missions": missions, "funding": funding, "agencies": agencies,
        "decisions": decisions, "events": events, "paths": crate::paths::catalog_json(defs),
        "strategic": crate::strategic::catalog_json(defs),
        "countries": countries,
    })
}

/// Base catalog plus runtime dynamic design-revision models (`design:<designId>`): each
/// revision is an equipment model with category, stats and cost derived from its platform +
/// modules, registered so stockpiles, formations, contracts and refits can resolve and display
/// it as a distinct row.
pub fn catalog_json_with_state(defs: &Definitions, state: &CampaignState) -> Value {
    let mut catalog = catalog_json(defs);
    let Some(equipment) = catalog.get_mut("equipment").and_then(Value::as_object_mut) else {
        return catalog;
    };
    for d in state.designs.values() {
        let Some(platform) = defs.platforms.get(&d.platform_id) else {
            continue;
        };
        let Some(base) = defs.models.get(&platform.base_model) else {
            continue;
        };
        let id = design_model_id(&d.id);
        equipment.insert(
            id.clone(),
            json!({
                "id": id, "nameKey": d.label, "category": d.category, "origin": d.tag,
                "introduced": base.introduced, "costCents": d.stats.cost_cents,
                "buildDays": d.stats.build_days, "upkeepCentsPerDay": d.stats.upkeep_cents_per_day,
                "fuelLitresPerDay": base.fuel_litres_per_day, "crew": base.crew,
                "stats": d.stats.stats,
                "source": { "ref": "derived design revision", "status": "projected" },
                "dynamic": true, "designId": d.id, "revision": d.rev, "ownerTag": d.tag,
                "label": d.label,
            }),
        );
    }
    catalog
}

pub fn campaign_projection(c: &Campaign, _player: Option<&str>) -> Value {
    let defs = &c.defs;
    let st = &c.state;
    let today = date_at(defs, st.last_tick);
    let mut countries = Map::new();
    let mut eligible: Map<String, Value> = Map::new();
    for (tag, ledger) in &st.ledger {
        let formations: Vec<Value> = ledger.formations.values().map(|f| {
            let readiness = formation_readiness(st, defs, tag, &f.id, st.last_tick);
            let req = crate::force::formation_required(st, defs, f);
            json!({
                "id": f.id, "nameKey": f.name_key, "customName": f.custom_name, "templateId": f.template_id,
                "templateRev": f.template_rev, "equipment": f.equipment, "training": f.training,
                "supply": f.supply, "fuel": f.fuel, "required": req,
                "pending": pending_deliveries(st, tag, &f.id), "readiness": readiness,
                "resupplyCostCents": crate::force::resupply_cost_cents(f),
            })
        }).collect();
        let designs: Vec<Value> = st.designs.values().filter(|d| &d.tag == tag).map(|d| {
            let power = design_mission_power(&d.category, &d.stats.stats);
            json!({
                "id": d.id, "designerId": d.designer_id, "platformId": d.platform_id, "category": d.category,
                "modules": d.modules, "rev": d.rev, "label": d.label, "baseDesignId": d.base_design_id,
                "stats": { "stats": d.stats.stats, "costCents": d.stats.cost_cents, "buildDays": d.stats.build_days, "upkeepCentsPerDay": d.stats.upkeep_cents_per_day, "totalWeight": d.stats.total_weight },
                "status": d.status, "createdTick": d.created_tick, "exportable": d.exportable, "produced": d.produced,
                "missionPower": power, "modelId": design_model_id(&d.id),
                "producedModelId": produced_model_id(defs, d).unwrap_or_default(),
            })
        }).collect();
        let industrial = crate::design::industrial_status(st, defs, tag);
        let lines: Vec<Value> = st.lines.values().filter(|l| &l.tag == tag).map(|l| {
            let allocated = industrial.allocations.get(&l.id).copied().unwrap_or(0);
            let efficiency_bps = l.efficiency_bps.clamp(0, 10_000);
            let forecast = if l.active { crate::design::line_output_units(allocated, efficiency_bps) } else { 0 };
            let unit_cost = st.designs.get(&l.design_id).map(|d| d.stats.cost_cents).unwrap_or(0);
            json!({
                "id": l.id, "designId": l.design_id, "unitsPerWeek": l.units_per_week,
                "allocatedUnitsPerWeek": allocated, "efficiencyBps": efficiency_bps,
                "efficiency": efficiency_bps as f64 / 10_000.0,
                "forecastUnitsPerWeek": forecast, "forecastCostCents": forecast.saturating_mul(unit_cost),
                "active": l.active, "startedTick": l.started_tick, "produced": l.produced, "paidCents": l.paid_cents,
            })
        }).collect();
        let contracts: Vec<Value> = st.contracts.values().filter(|k| &k.buyer_tag == tag || &k.seller_tag == tag).map(|k| json!({
            "id": k.id, "offerId": k.offer_id, "sellerTag": k.seller_tag, "buyerTag": k.buyer_tag,
            "modelId": k.model_id, "category": k.category, "qty": k.qty, "unitPriceCents": k.unit_price_cents,
            "totalCents": k.total_cents, "paidCents": k.paid_cents, "refundedCents": k.refunded_cents,
            "sellerReceivedCents": k.seller_received_cents, "reservedQty": k.reserved_qty,
            "shipments": k.shipments.iter().map(|s| json!({ "index": s.index, "qty": s.qty, "dueTick": s.due_tick, "status": s.status, "deliveredTick": s.delivered_tick })).collect::<Vec<_>>(),
            "status": k.status, "createdTick": k.created_tick, "destinationFormationId": k.destination_formation_id,
            "designExport": k.design_export, "distanceKm": k.distance_km, "routeDays": k.route_days,
            "transportDelayDays": k.transport_delay_days, "transportStartTick": k.transport_start_tick,
            "riskBps": k.risk_bps, "insured": k.insured, "insuranceCents": k.insurance_cents,
            "lostQty": k.lost_qty, "lostValueCents": k.lost_value_cents,
        })).collect();
        let mission_power_by_cat: BTreeMap<String, i64> = [
            "equipment.fighter",
            "equipment.helicopter",
            "equipment.mbt",
            "equipment.frigate",
        ]
        .iter()
        .map(|cat| ((*cat).to_string(), mission_power(st, tag, cat)))
        .collect();
        let decision_states: Vec<Value> = defs.decisions.values().map(|d| {
            let blocked = crate::events::decision_block_reason(st, defs, tag, &d.id, st.last_tick);
            json!({
                "id": d.id, "costCents": d.cost_cents, "cooldownDays": d.cooldown_days,
                "lastUsedTick": ledger.decisions_used.get(&d.id), "blocked": blocked.map(|e| e.code),
            })
        }).collect();
        eligible.insert(
            tag.clone(),
            json!(crate::events::eligible_events(st, defs, tag, st.last_tick)),
        );
        countries.insert(tag.clone(), json!({
            "tag": tag, "budgetCents": ledger.budget_cents, "incomePerDay": ledger.income_per_day,
            "politics": crate::politics::projection(st, defs, tag),
            "stockpile": ledger.stockpile, "techs": ledger.techs, "designers": ledger.designers,
            "agencyId": ledger.agency_id, "embargoes": ledger.embargoes, "flags": ledger.flags,
            "modifiers": ledger.modifiers.iter().map(|m| json!({ "key": m.key, "value": m.value, "untilTick": m.until_tick })).collect::<Vec<_>>(),
            "research": {
                "current": ledger.research.current,
                "progress": ledger.research.progress,
                "slots": ledger.research.slots,
                "capacity": defs.countries.get(tag).map(|c| c.research_slots.clamp(1, 3)).unwrap_or(1),
                "fundingLevel": ledger.research.funding_level,
                "fundingCostCents": crate::intel::RESEARCH_BOOST_COST_CENTS,
                "speedBps": crate::intel::research_speed_bps(st, defs, tag, st.last_tick),
                "forecastDays": ledger.research.slots.iter().filter_map(|tech_id| {
                    let tech = defs.techs.get(tech_id)?;
                    let progress = ledger.research.progress.get(tech_id).copied().unwrap_or(0);
                    let remaining_bps = (tech.days - progress).max(0).saturating_mul(10_000)
                        - ledger.research.credit_bps.get(tech_id).copied().unwrap_or(0);
                    let speed = crate::intel::research_speed_bps(st, defs, tag, st.last_tick).max(1);
                    let days = if remaining_bps <= 0 { 0 } else { (remaining_bps + speed - 1) / speed };
                    Some((tech_id.clone(), serde_json::json!(days)))
                }).collect::<serde_json::Map<String, Value>>(),
            },
            "formations": formations, "designs": designs, "lines": lines, "contracts": contracts,
            "industrial": {
                "baseCapacity": industrial.base_capacity,
                "factoryCount": industrial.factory_count,
                "supplyHubCount": industrial.supply_hub_count,
                "buildingCapacity": industrial.building_capacity,
                "capacity": industrial.capacity,
                "requestedCapacity": industrial.requested,
                "allocatedCapacity": industrial.allocated,
                "capacityUseBps": if industrial.capacity > 0 { industrial.requested.saturating_mul(10_000) / industrial.capacity } else { 0 },
            },
            "decisions": decision_states, "missionPower": mission_power_by_cat,
            "paths": crate::paths::projection(st, defs, tag, st.last_tick),
            "strategic": crate::strategic::country_json(st, defs, tag),
            "offers": market::offer_view(st, defs, tag),
            "designExports": market::design_offer_listings(st, defs, tag),
        }));
    }
    let templates: Map<String, Value> = st.templates.iter().map(|(id, t)| {
        let derived: BTreeMap<String, Value> = t.revisions.iter().map(|r| {
            let totals = compute_totals(defs, &r.components);
            (r.rev.to_string(), json!({
                "personnel": totals.personnel, "equipment": totals.equipment, "fuelLitresPerDay": totals.fuel_litres_per_day,
                "supplyTonsPerDay": totals.supply_tons_per_day, "trainingDays": totals.training_days,
                "baseCostCents": totals.base_cost_cents, "estimatedEquipmentCostCents": totals.estimated_equipment_cost_cents,
                "estimatedCostCents": totals.estimated_cost_cents, "speedKmh": totals.speed_kmh, "mode": totals.mode,
                "attack": totals.attack, "defense": totals.defense, "breakthrough": totals.breakthrough,
            }))
        }).collect();
        let active = template_revision(st, id, None);
        (id.clone(), json!({
            "id": t.id, "nameKey": t.name_key, "customName": t.custom_name, "availableFrom": t.available_from,
            "tags": t.tags, "retired": t.retired, "activeRev": t.active_rev, "createdBy": t.created_by,
            "revisions": t.revisions.iter().map(|r| json!({
                "rev": r.rev, "label": r.label, "createdTick": r.created_tick,
                "components": r.components.iter().map(|c| json!({ "type": c.r#type, "count": c.count })).collect::<Vec<_>>(),
                "policy": { "category": r.equipment_policy.category, "allowOlderModels": r.equipment_policy.allow_older_models },
            })).collect::<Vec<_>>(),
            "derived": derived,
            "activePolicy": active.map(|r| json!({ "category": r.equipment_policy.category, "allowOlderModels": r.equipment_policy.allow_older_models })),
        }))
    }).collect();
    let intel: Map<String, Value> = st.intel.iter().map(|(id, a)| (id.clone(), json!({
        "id": a.id, "tag": a.tag, "fundingLevel": a.funding_level, "security": a.security,
        "upgradeLevel": a.upgrade_level,
        "upgradeEndsTick": a.upgrade_ends_tick,
        "nextUpgradeCostCents": crate::intel::upgrade_cost_cents(a.upgrade_level),
        "nextUpgradeDays": crate::intel::upgrade_days(a.upgrade_level),
        "upgradeBonusBps": crate::intel::upgrade_bonus_bps(a.upgrade_level),
        "moles": a.moles,
        "agents": a.agents.iter().map(|g| json!({ "id": g.id, "code": g.code, "skill": g.skill, "status": g.status, "missionId": g.mission_id, "doubleAgent": g.double_agent })).collect::<Vec<_>>(),
        "networks": a.networks,
        "missions": a.missions.iter().map(|m| json!({
            "id": m.id, "missionId": m.mission_id, "agentId": m.agent_id, "targetTag": m.target_tag,
            "startTick": m.start_tick, "endTick": m.end_tick, "status": m.status, "exposureBps": m.exposure_bps,
            "outcome": m.outcome, "reportId": m.report_id,
        })).collect::<Vec<_>>(),
        "reports": a.reports.iter().rev().map(|r| json!({
            "id": r.id, "targetTag": r.target_tag, "domain": r.domain, "tick": r.tick, "low": r.low, "high": r.high,
            "confidence": r.confidence, "unit": r.unit, "reliability": report_reliability(r, st.last_tick), "ageDays": (st.last_tick - r.tick).max(0),
        })).collect::<Vec<_>>(),
    }))).collect();
    json!({
        "loaded": true,
        "today": today,
        "tick": st.last_tick,
        "seed": st.seed,
        "stateVersion": st.version,
        "packId": defs.manifest.pack_id,
        "startDate": defs.start_date,
        "latestHistoricalDate": defs.latest_historical_date,
        "baseStartDate": defs.manifest.start_date,
        "supportedStarts": defs.supported_starts.iter().map(|s| json!({
            "date": s.date, "latestHistoricalDate": s.latest_historical_date,
        })).collect::<Vec<_>>(),
        "catalog": catalog_json_with_state(defs, st),
        "countries": countries,
        "templates": templates,
        "intel": intel,
        "map": crate::mapforces::projection(st, defs),
        "appointments": crate::appointments::projection(st),
        "operations": crate::plans::projection(st),
        "constructions": crate::constructions::projection(st),
        "constructionCatalog": crate::constructions::catalog_projection(st, defs),
        "dispatches": crate::dispatches::projection(st),
        "modifiers": {
            "readinessBonus": st.modifiers.readiness_bonus,
            "constructionSpeedBonus": st.modifiers.construction_speed_bonus,
            "diplomacyBonus": st.modifiers.diplomacy_bonus,
            "influenceBonus": st.modifiers.influence_bonus,
        },
        "events": { "eligible": eligible, "resolved": st.events_resolved },
        "log": st.log.iter().rev().take(30).map(|l| json!({ "tick": l.tick, "tag": l.tag, "key": l.key, "vars": l.vars })).collect::<Vec<_>>(),
    })
}

/// Convenience for the wasm layer: projection for a single country's market view (unused by UI).
pub fn offers_json(state: &CampaignState, defs: &Definitions, buyer: &str) -> Value {
    Value::Array(market::offer_view(state, defs, buyer))
}
