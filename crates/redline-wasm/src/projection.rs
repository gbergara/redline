//! JSON projections for the UI mirror (language-neutral keys; the UI localises at render time).
//! Nothing here enters the simulation hash or a save: projections are read-only views built on
//! demand from the authoritative world owned by the worker.

use dzygar_bridge::Session;
use redline_rules::policy::{POLICY_COUNT, POLICY_SLOTS, policy_def};
use redline_rules::{RedlineRules, World, crisis, economy, influence, war};
use serde_json::{Value, json};

/// Localisation keys for the eight authored policy programs (resolved by the UI catalogue).
pub const POLICY_KEYS: [&str; POLICY_COUNT as usize] = [
    "policy.fiscalConsolidation",
    "policy.publicInvestment",
    "policy.monetaryTightening",
    "policy.taxReform",
    "policy.socialCompact",
    "policy.defenseBuildUp",
    "policy.energyModernization",
    "policy.tradeLiberalization",
];

fn tag_string(tag: &[u8]) -> String {
    let end = tag.iter().position(|b| *b == 0).unwrap_or(tag.len());
    String::from_utf8_lossy(&tag[..end]).into_owned()
}

/// Header: tick / rev / seed / build pins, as the worker reports at `init`.
pub fn header_json(session: &Session<RedlineRules>) -> String {
    let h = session.header();
    json!({
        "tick": h.tick,
        "rev": h.rev,
        "seed": h.seed,
        "packHash": hex(&h.pack_hash),
        "wasmHash": hex(&h.wasm_hash),
        "ruleVersion": h.rule_version,
    })
    .to_string()
}

/// Full UI projection of the current world.
pub fn projection_json(session: &Session<RedlineRules>) -> String {
    let w: &World = session.world();
    let tick = session.tick();

    let mut countries = Vec::new();
    for slot in w.country_slots.iter_alive() {
        let s = slot as usize;
        let c = &w.countries;
        let gdp_cents = dzygar_core::div_round(c.gdp_micro[s].0, 10_000).max(1);
        let debt_ratio_bps = dzygar_core::div_round(c.debt[s].0.saturating_mul(10_000), gdp_cents);
        let mut active_policies = Vec::new();
        for i in 0..POLICY_SLOTS {
            let id = c.active_policy_id[s][i];
            let until = c.active_policy_until[s][i];
            if id != 0 && until > tick {
                active_policies.push(json!({
                    "slot": i,
                    "id": id,
                    "untilTick": until,
                }));
            }
        }
        countries.push(json!({
            "slot": slot,
            "tag": tag_string(&c.tag[s]),
            "treasury": c.treasury[s].0,
            "debt": c.debt[s].0,
            "gdpMicro": c.gdp_micro[s].0,
            "debtRatioBps": debt_ratio_bps,
            "taxCorpBps": c.tax_corp[s].0,
            "taxPopBps": c.tax_pop[s].0,
            "stabilityBps": c.stability[s].0,
            "warSupportBps": c.war_support[s].0,
            "pp": c.pp[s],
            "powerRank": c.power_rank[s],
            "policyRateBps": c.policy_rate[s].0,
            "threatBps": c.threat[s].0,
            "tensionBps": c.tension[s].0,
            "fxBps": c.fx_factor[s].0,
            "spendEnvelopeBps": c.baseline_spend[s].0,
            "potentialGrowthBps": c.potential_growth[s].0,
            "cycleStage": c.cycle_stage[s],
            "restructuring": c.restructuring_flag[s],
            "lastBalanceBps": c.last_balance_bps[s].0,
            "inflationAnnualBps": c.annual_inflation_bps(s).0,
            "inflationQuarterBps": c.inflation_ring[c.inflation_head[s] as usize][s].0,
            "inflationRingBps": [
                c.inflation_ring[0][s].0,
                c.inflation_ring[1][s].0,
                c.inflation_ring[2][s].0,
                c.inflation_ring[3][s].0,
            ],
            "autonomyBps": c.autonomy_bps[s].0,
            "lastSpreadTick": if c.last_spread_tick[s] == influence::NO_TICK { Value::Null } else { json!(c.last_spread_tick[s]) },
            "lastAutonomyTick": if c.last_autonomy_tick[s] == influence::NO_TICK { Value::Null } else { json!(c.last_autonomy_tick[s]) },
            "policies": active_policies,
            "crisis": {
                "resolvedMask": c.crisis_resolved[s],
                "armedMask": c.crisis_armed[s],
                "altMask": c.crisis_alt[s],
            },
        }));
    }

    let mut blocs = Vec::new();
    for b in &w.blocs {
        let members: Vec<u16> = (0..16u16).filter(|m| b.has_member(*m)).collect();
        blocs.push(json!({ "tag": tag_string(&b.tag), "members": members }));
    }

    let mut fronts = Vec::new();
    for slot in w.front_slots.iter_alive() {
        let s = slot as usize;
        let f = &w.fronts;
        fronts.push(json!({
            "slot": slot,
            "a": f.a[s],
            "b": f.b[s],
            "strengthA": f.strength_a[s],
            "strengthB": f.strength_b[s],
            "supplyA": f.supply_a[s].0,
            "supplyB": f.supply_b[s].0,
            "posture": f.posture[s],
            "status": f.status[s],
        }));
    }

    let mut edges = Vec::new();
    for slot in w.edge_slots.iter_alive() {
        let e = slot as usize;
        edges.push(json!({
            "slot": slot,
            "owner": w.influence.owner[e],
            "target": w.influence.target[e],
            "shareBps": w.influence.share_bps[e].0,
        }));
    }

    let mut catalog = Vec::new();
    for id in 1..=POLICY_COUNT {
        if let Some(def) = policy_def(id) {
            catalog.push(json!({
                "id": id,
                "key": POLICY_KEYS[(id - 1) as usize],
                "costPp": def.cost_pp,
                "durationDays": def.duration_days,
                "immediate": {
                    "stabilityBps": def.immediate.stability_bps,
                    "warSupportBps": def.immediate.war_support_bps,
                    "treasury": def.immediate.treasury_cents,
                    "taxCorpBps": def.immediate.tax_corp_bps,
                    "taxPopBps": def.immediate.tax_pop_bps,
                    "policyRateBps": def.immediate.policy_rate_bps,
                },
                "ongoing": {
                    "growthBps": def.ongoing.growth_bps,
                    "inflationBps": def.ongoing.inflation_bps,
                    "stabilityPerMonthBps": def.ongoing.stability_per_month_bps,
                    "spendingOffsetBps": def.ongoing.spending_offset_bps,
                },
            }));
        }
    }

    json!({
        "tick": tick,
        "rev": session.rev(),
        "seed": session.config().seed,
        "ruleVersion": session.config().rule_version,
        "countries": countries,
        "blocs": blocs,
        "fronts": fronts,
        "influenceEdges": edges,
        "policyCatalog": catalog,
        "constants": {
            "policySlots": POLICY_SLOTS,
            "manualSpreadPpCost": influence::MANUAL_SPREAD_PP_COST,
            "manualSpreadCooldownDays": influence::MANUAL_SPREAD_COOLDOWN_DAYS,
            "manualSpreadBaseBps": influence::MANUAL_SPREAD_BASE_BPS,
            "coupGateBps": influence::COUP_GATE_BPS,
            "satelliteGateBps": influence::SATELLITE_GATE_BPS,
            "reduceAutonomyPpCost": influence::REDUCE_AUTONOMY_PP_COST,
            "reduceAutonomyCooldownDays": influence::REDUCE_AUTONOMY_COOLDOWN_DAYS,
            "reduceAutonomyDurationDays": influence::REDUCE_AUTONOMY_DURATION_DAYS,
            "reduceAutonomyGateBps": influence::REDUCE_AUTONOMY_GATE_BPS,
            "postureCount": war::POSTURE_COUNT,
            "crisisCount": crisis::CRISIS_COUNT,
            "restructuringGateBps": economy::RESTRUCTURING_GATE_BPS,
        },
    })
    .to_string()
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use dzygar_bridge::Session;
    use redline_rules::{Rung, World, synthetic_config};
    use serde_json::Value;

    #[test]
    fn projection_of_scenario_has_twelve_countries_three_blocs_one_front() {
        let world = World::scenario_s12();
        let session = Session::<RedlineRules>::new(world, synthetic_config(42), [0u8; 32], 0);
        let p: Value = serde_json::from_str(&projection_json(&session)).unwrap();
        assert_eq!(p["countries"].as_array().unwrap().len(), 12);
        assert_eq!(p["blocs"].as_array().unwrap().len(), 3);
        assert_eq!(p["fronts"].as_array().unwrap().len(), 1);
        assert_eq!(p["countries"][0]["tag"], "USA");
        assert_eq!(p["countries"][0]["pp"], 500);
        assert_eq!(p["policyCatalog"].as_array().unwrap().len(), 8);
        assert_eq!(p["policyCatalog"][1]["key"], "policy.publicInvestment");
        assert_eq!(p["fronts"][0]["posture"], war::POSTURE_HOLD);
        // Header JSON carries the build pins.
        let h: Value = serde_json::from_str(&header_json(&session)).unwrap();
        assert_eq!(h["seed"], 42);
        assert_eq!(h["ruleVersion"], redline_rules::RULE_VERSION);
    }

    #[test]
    fn projection_reflects_enacted_policy_and_crisis_masks() {
        let mut world = World::scenario_s12();
        world.countries.pp[0] = 500;
        redline_rules::policy::enact_policy(&mut world, redline_rules::CountryId::new(0, 0), 2, 10)
            .unwrap();
        world.countries.crisis_armed[0] = 1 << 3;
        let session = Session::<RedlineRules>::new(world, synthetic_config(42), [0u8; 32], 0);
        let p: Value = serde_json::from_str(&projection_json(&session)).unwrap();
        assert_eq!(p["countries"][0]["policies"].as_array().unwrap().len(), 1);
        assert_eq!(p["countries"][0]["policies"][0]["id"], 2);
        assert_eq!(p["countries"][0]["policies"][0]["untilTick"], 370);
        assert_eq!(p["countries"][0]["crisis"]["armedMask"], 8);
    }

    #[test]
    fn projection_works_for_synthetic_rung_worlds_too() {
        let world = World::synthetic(Rung::S.counts().unwrap(), 7);
        let session = Session::<RedlineRules>::new(world, synthetic_config(7), [0u8; 32], 0);
        let p: Value = serde_json::from_str(&projection_json(&session)).unwrap();
        assert_eq!(p["countries"].as_array().unwrap().len(), 193);
        assert_eq!(p["blocs"].as_array().unwrap().len(), 0);
    }
}
