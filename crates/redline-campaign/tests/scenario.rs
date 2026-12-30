//! Acceptance tests for the simulation-owned campaign systems.
//! The pack fixture is generated from the editable YAML pack by
//! `node web/scripts/campaign/pack-json.mjs --out crates/redline-campaign/tests/fixtures/pack.json`.

use redline_campaign::Campaign;
use redline_campaign::defs::Definitions;
use redline_campaign::design::{design_model_id, produced_model_id};
use redline_campaign::engine::{advance_days, dispatch_value, dispatch_value_with_facts, step_day};
use redline_campaign::force::{assign_equipment, formation_readiness};
use redline_campaign::intel::{
    WorldFacts, confidence_for, estimate_band, report_reliability, start_mission,
};
use redline_campaign::projection::campaign_projection;
use redline_campaign::state::CampaignState;
use serde_json::{Value, json};

const PACK: &str = include_str!("fixtures/pack.json");

fn new_campaign(seed: u64) -> Campaign {
    Campaign::from_pack_json(PACK, seed, 0).expect("pack fixture must validate")
}
fn no_ai() -> Vec<String> {
    Vec::new()
}
fn all_tags(c: &Campaign) -> Vec<String> {
    c.state.ledger.keys().cloned().collect()
}
fn facts(c: &Campaign) -> WorldFacts {
    WorldFacts::from_defs(&c.defs)
}
fn tick_day(c: &mut Campaign, days: i64, ai: &[String]) {
    let f = facts(c);
    let from = c.state.last_tick;
    advance_days(&mut c.state, &c.defs, from, from + days, &f, ai);
}
fn dispatch_live(
    c: &mut Campaign,
    op: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, redline_campaign::CmdError> {
    let tick = c.state.last_tick;
    dispatch_value(&mut c.state, &c.defs, op, &args, tick)
}
fn budget(c: &Campaign, tag: &str) -> i64 {
    c.state
        .ledger
        .get(tag)
        .map(|l| l.budget_cents)
        .unwrap_or(-1)
}
fn stock(c: &Campaign, tag: &str, model: &str) -> i64 {
    c.state
        .ledger
        .get(tag)
        .and_then(|l| l.stockpile.get(model))
        .copied()
        .unwrap_or(0)
}
fn assigned(c: &Campaign, tag: &str, formation: &str, category: &str) -> i64 {
    c.state
        .ledger
        .get(tag)
        .and_then(|l| l.formations.get(formation))
        .and_then(|f| f.equipment.get(category))
        .map(|m| m.values().sum())
        .unwrap_or(0)
}

/// Test helper: start a mission and advance days until it resolves successfully (retrying on a
/// deterministic failure). Tests set agency security high so exposure/capture cannot fire.
fn run_mission_success(
    c: &mut Campaign,
    ai: &[String],
    tag: &str,
    mission: &str,
    agent: &str,
    target: Option<&str>,
) {
    let aid = c
        .state
        .ledger
        .get(tag)
        .and_then(|l| l.agency_id.clone())
        .expect("agency");
    for _ in 0..6 {
        let tick = c.state.last_tick;
        let task = dispatch_value(
            &mut c.state,
            &c.defs,
            "start_mission",
            &json!({ "tag": tag, "mission": mission, "agent": agent, "target": target }),
            tick,
        )
        .expect("mission starts")["id"]
            .as_str()
            .unwrap()
            .to_string();
        let end = c.state.intel[&aid]
            .missions
            .iter()
            .rev()
            .find(|m| m.id == task)
            .unwrap()
            .end_tick;
        let f = facts(c);
        advance_days(&mut c.state, &c.defs, tick, end, &f, ai);
        let outcome = c.state.intel[&aid]
            .missions
            .iter()
            .find(|m| m.id == task)
            .unwrap()
            .outcome
            .clone();
        if outcome.as_deref() == Some("success") {
            return;
        }
    }
    panic!("mission {mission} did not succeed in six attempts");
}

/// The synthetic scenario from the brief: a formation requiring 30 vehicles with 20 assigned and
/// none in reserve; buy 10 from a seller holding 15; six arrive first; save/reload; four arrive.
#[test]
fn required_scenario_buy_deliver_reload_and_clear_shortage() {
    let mut c = new_campaign(42);
    let ai = no_ai();
    // Synthetic formation: template.synthetic.ifv_company requires exactly 30 IFVs.
    let fid = dispatch_value(&mut c.state, &c.defs, "create_formation", &json!({ "tag": "USA", "template": "template.synthetic.ifv_company", "name": "Synthetic IFV Company" }), 0).unwrap()["id"].as_str().unwrap().to_string();
    // 20 vehicles already assigned, nothing left in reserve.
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .stockpile
        .insert("equipment.bradley".into(), 20);
    assign_equipment(&mut c.state, &c.defs, "USA", &fid, "equipment.bradley", 20).unwrap();
    // No reserve of IFVs.
    for (m, q) in c.state.ledger.get_mut("USA").unwrap().stockpile.iter_mut() {
        if c.defs.models.get(m).map(|d| d.category.as_str()) == Some("equipment.ifv") {
            *q = 0;
        }
    }
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .stockpile
        .retain(|_, q| *q > 0);
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 20);
    // Another readiness problem that must survive fixing the equipment shortage.
    {
        let f = c
            .state
            .ledger
            .get_mut("USA")
            .unwrap()
            .formations
            .get_mut(&fid)
            .unwrap();
        f.supply = 60;
        f.fuel = 80;
        f.training = 90;
    }
    let r0 = formation_readiness(&c.state, &c.defs, "USA", &fid, 0);
    assert_eq!(r0.categories.len(), 1);
    assert_eq!(
        (
            r0.categories[0].required,
            r0.categories[0].assigned,
            r0.categories[0].short
        ),
        (30, 20, 10)
    );
    assert!(r0.equipment_penalty > 0);
    assert!(r0.supply_penalty > 0 && r0.fuel_penalty > 0 && r0.training_penalty > 0);
    let other_penalties = r0.supply_penalty + r0.fuel_penalty + r0.training_penalty;
    assert_eq!(r0.readiness, 100 - r0.equipment_penalty - other_penalties);

    // Seller RUS holds 15 BMP-3; the offer promises 15.
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 15);
    let buyer_budget0 = budget(&c, "USA");
    let unit_price = c
        .defs
        .offers
        .get("offer.rus.bmp3_surplus")
        .unwrap()
        .unit_price_cents;
    assert_eq!(unit_price, 265_000_000);

    // Buy 10: deliver 6 first (day 3), then 4 (day 6).
    let cid = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 10, "destination": fid,
            "schedule": [ { "qty": 6, "afterDays": 3 }, { "qty": 4, "afterDays": 6 } ],
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let contract = c.state.contracts.get(&cid).unwrap().clone();
    assert_eq!(
        (
            contract.qty,
            contract.reserved_qty,
            contract.status.as_str()
        ),
        (10, 10, "active")
    );
    assert_eq!(contract.total_cents, 10 * unit_price);
    assert_eq!(contract.paid_cents, 10 * unit_price);
    assert_eq!(contract.seller_received_cents, 0);
    // Reserved stock left the seller's unreserved stockpile: 5 remain and cannot be sold twice.
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
    assert_eq!(budget(&c, "USA"), buyer_budget0 - 10 * unit_price);
    // A second buyer trying to buy more than the remaining 5 must be rejected.
    let over = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 6,
        }),
        0,
    );
    assert!(
        over.is_err(),
        "seller must not be able to sell reserved stock again"
    );
    assert_eq!(over.unwrap_err().code, "contract.offer_exhausted");
    // Offer view reports sellable = 5 for the remaining unreserved stock.
    let offers = redline_campaign::market::offer_view(&c.state, &c.defs, "USA");
    let view = offers
        .iter()
        .find(|o| o["id"] == "offer.rus.bmp3_surplus")
        .unwrap();
    assert_eq!(view["sellable"], 5);

    // Day 3: first shipment of 6 arrives -> 26 of 30, 4 outstanding.
    tick_day(&mut c, 3, &ai);
    let r1 = formation_readiness(&c.state, &c.defs, "USA", &fid, 3);
    assert_eq!(
        (
            r1.categories[0].assigned,
            r1.categories[0].short,
            r1.categories[0].pending
        ),
        (26, 4, 4)
    );
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 26);
    {
        let k = c.state.contracts.get(&cid).unwrap();
        assert_eq!(k.reserved_qty, 4);
        assert_eq!(k.seller_received_cents, 6 * unit_price);
        assert_eq!(k.status, "active");
        assert_eq!(
            k.shipments
                .iter()
                .filter(|s| s.status == "delivered")
                .count(),
            1
        );
    }
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
    let income = c.state.ledger["USA"].income_per_day;
    // Daily net = procurement income minus the CIA's level-1 running cost (40M cents/day).
    let agency_cost = c
        .defs
        .funding
        .iter()
        .find(|f| f.level == 1)
        .unwrap()
        .daily_cost_cents;
    let net = income - agency_cost;
    assert_eq!(
        budget(&c, "USA"),
        buyer_budget0 + net * 3 - 10 * unit_price,
        "no extra charge on delivery"
    );
    // Equipment penalty is smaller but still present; other penalties unchanged.
    assert!(
        r1.equipment_penalty > 0 && r1.equipment_penalty < r0.equipment_penalty,
        "r1 pen {} r0 pen {} r1 cats {:?}",
        r1.equipment_penalty,
        r0.equipment_penalty,
        r1.categories
    );
    // Dynamic training: 90 → 93 over three days (penalty 2 → 1); supply/fuel unchanged
    // because no state/front supply facts or movement orders are present in this fixture.
    assert_eq!(
        (r1.supply_penalty, r1.fuel_penalty, r1.training_penalty),
        (r0.supply_penalty, r0.fuel_penalty, 1)
    );

    // Save and reload: state JSON round-trips through the snapshot sections.
    let state_json = c.state_json();
    let restored =
        Campaign::from_snapshot(PACK, &state_json).expect("snapshot sections must restore");
    // Compare the public projections of the two states at this tick.
    assert_eq!(c.projection_value(None), restored.projection_value(None));

    // Continue on the restored campaign: day 6 delivers the remaining 4.
    let mut c = restored;
    tick_day(&mut c, 3, &ai); // tick 6
    let r2 = formation_readiness(&c.state, &c.defs, "USA", &fid, 6);
    assert_eq!(
        (
            r2.categories[0].assigned,
            r2.categories[0].short,
            r2.categories[0].pending
        ),
        (30, 0, 0)
    );
    assert!(r2.fully_equipped);
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 30);
    {
        let k = c.state.contracts.get(&cid).unwrap();
        assert_eq!(k.status, "completed");
        assert_eq!(k.reserved_qty, 0);
        assert_eq!(k.seller_received_cents, 10 * unit_price);
        assert_eq!(k.refunded_cents, 0);
        assert_eq!(
            k.shipments
                .iter()
                .filter(|s| s.status == "delivered")
                .count(),
            2
        );
    }
    // Five left with the seller; correct payments; no further charges.
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
    assert_eq!(budget(&c, "USA"), buyer_budget0 + net * 6 - 10 * unit_price);
    // Equipment penalty removed, other readiness penalties remain.
    assert_eq!(r2.equipment_penalty, 0);
    assert!(r2.causes.iter().all(|k| k.key != "equipment"));
    for key in ["supply", "fuel", "training"] {
        assert!(
            r2.causes.iter().any(|k| k.key == key),
            "penalty {key} must remain"
        );
    }
    // Training has reached 96 (penalty 1); supply and fuel penalties remain unchanged.
    assert_eq!(
        (r2.supply_penalty, r2.fuel_penalty, r2.training_penalty),
        (r0.supply_penalty, r0.fuel_penalty, 1)
    );
    assert_eq!(
        r2.readiness,
        100 - (r2.supply_penalty + r2.fuel_penalty + r2.training_penalty)
    );

    // Advancing further never duplicates deliveries or refunds.
    tick_day(&mut c, 5, &ai);
    assert_eq!(
        assigned(&c, "USA", &fid, "equipment.ifv"),
        30,
        "deliveries must not repeat"
    );
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
    let k = c.state.contracts.get(&cid).unwrap();
    assert_eq!(
        (k.status.as_str(), k.refunded_cents, k.seller_received_cents),
        ("completed", 0, 10 * unit_price)
    );
}

/// Interrupted shipment and cancellation rules: pending shipments are cancelled, the undelivered
/// value is refunded once, reserved goods return to the seller, delivered units stay.
#[test]
fn interrupted_shipment_and_cancellation_rules() {
    let mut c = new_campaign(7);
    let ai = no_ai();
    let fid = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let price = c.defs.offers["offer.rus.bmp3_surplus"].unit_price_cents;
    let b0 = budget(&c, "USA");
    let cid = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 10, "destination": fid,
            "schedule": [ { "qty": 6, "afterDays": 2 }, { "qty": 4, "afterDays": 12 } ],
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
    tick_day(&mut c, 2, &ai);
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 6);
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);

    // Interrupt while 4 units are still pending: refund 4 × price, return 4 units to RUS.
    let res = dispatch_value(
        &mut c.state,
        &c.defs,
        "interrupt_contract",
        &json!({ "tag": "USA", "contract": cid }),
        2,
    )
    .unwrap();
    assert_eq!(res["status"], "interrupted");
    assert_eq!(res["refundedCents"], 4 * price);
    {
        let k = c.state.contracts.get(&cid).unwrap();
        assert_eq!(k.status, "interrupted");
        assert_eq!(k.reserved_qty, 0);
        assert_eq!(k.refunded_cents, 4 * price);
        assert_eq!(k.seller_received_cents, 6 * price);
        assert_eq!(k.paid_cents - k.refunded_cents, 6 * price);
        assert_eq!(
            k.shipments
                .iter()
                .filter(|s| s.status == "delivered")
                .count(),
            1
        );
        assert_eq!(
            k.shipments
                .iter()
                .filter(|s| s.status == "cancelled")
                .count(),
            1
        );
    }
    assert_eq!(
        stock(&c, "RUS", "equipment.bmp3"),
        9,
        "4 reserved units return to the seller"
    );
    assert_eq!(
        assigned(&c, "USA", &fid, "equipment.ifv"),
        6,
        "delivered units stay with the buyer"
    );
    // Budget: two days of net income (income minus agency running cost), minus the 6 units kept.
    let agency_cost = c
        .defs
        .funding
        .iter()
        .find(|f| f.level == 1)
        .unwrap()
        .daily_cost_cents;
    let net = c.state.ledger["USA"].income_per_day - agency_cost;
    assert_eq!(budget(&c, "USA"), b0 + net * 2 - 6 * price);

    // Idempotent settlement: retrying interrupt or cancel never refunds twice.
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "interrupt_contract",
        &json!({ "tag": "USA", "contract": cid }),
        3,
    )
    .unwrap();
    assert_eq!(again["refundedCents"], 4 * price);
    let _ = dispatch_value(
        &mut c.state,
        &c.defs,
        "cancel_contract",
        &json!({ "tag": "USA", "contract": cid }),
        4,
    )
    .unwrap();
    let k = c.state.contracts.get(&cid).unwrap();
    assert_eq!(
        (k.status.as_str(), k.refunded_cents, k.reserved_qty),
        ("interrupted", 4 * price, 0)
    );
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 9);
    assert_eq!(budget(&c, "USA"), b0 + net * 2 - 6 * price);
    // The cancelled shipment never arrives on day 12.
    tick_day(&mut c, 12, &ai);
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 6);

    // Buyer cancellation before any delivery: full refund and all stock released.
    let b1 = budget(&c, "USA");
    let cid2 = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 5, "destination": fid,
        }),
        14,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 4);
    assert_eq!(budget(&c, "USA"), b1 - 5 * price);
    let res2 = dispatch_value(
        &mut c.state,
        &c.defs,
        "cancel_contract",
        &json!({ "tag": "USA", "contract": cid2 }),
        14,
    )
    .unwrap();
    assert_eq!(res2["refundedCents"], 5 * price);
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 9);
    assert_eq!(budget(&c, "USA"), b1);
    assert_eq!(c.state.contracts.get(&cid2).unwrap().status, "cancelled");

    // Embargo: active contracts are interrupted with refunds, and new ones are rejected.
    let cid3 = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 4, "destination": fid,
            "schedule": [ { "qty": 4, "afterDays": 5 } ],
        }),
        14,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b2 = budget(&c, "USA");
    let emb = dispatch_value(
        &mut c.state,
        &c.defs,
        "apply_embargo",
        &json!({ "seller": "RUS", "target": "USA" }),
        14,
    )
    .unwrap();
    assert_eq!(emb["interrupted"], json!([cid3]));
    assert_eq!(c.state.contracts.get(&cid3).unwrap().status, "interrupted");
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 9);
    assert_eq!(budget(&c, "USA"), b2 + 4 * price);
    let blocked = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 1 }),
        14,
    );
    assert_eq!(blocked.unwrap_err().code, "contract.embargoed");

    // Bad schedules are rejected with actionable codes.
    let bad = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.usa.hemtt_surplus", "qty": 5,
            "schedule": [ { "qty": 2, "afterDays": 1 }, { "qty": 2, "afterDays": 2 } ],
        }),
        14,
    );
    assert!(bad.is_err());
}

/// AI-only simulation: every country is driven by the Rust AI for 60 days, deterministically.
#[test]
fn ai_only_simulation_runs_and_is_deterministic() {
    let run = || {
        let mut c = new_campaign(7);
        let ai = all_tags(&c);
        // AI procurement needs a buyer-side shortage in a category that is on offer for export:
        // USA 4th mech is short 28 IFVs (92 of 120) and RUS offers 15 BMP-3 (not embargoed to USA).
        tick_day(&mut c, 60, &ai);
        c
    };
    let a = run();
    let b = run();
    assert_eq!(
        a.state_json(),
        b.state_json(),
        "AI-only run must be deterministic"
    );
    assert_eq!(
        a.state.ledger.len(),
        redline_campaign::mapforces::PLAYABLE_TAGS.len(),
        "AI-only run covers all playable powers"
    );
    for tag in redline_campaign::mapforces::PLAYABLE_TAGS {
        assert!(
            a.state.ledger.contains_key(tag),
            "{tag} missing from the AI-only simulation"
        );
    }

    // Budgets never go negative and stockpiles/assignments stay non-negative.
    for (tag, l) in &a.state.ledger {
        assert!(l.budget_cents >= 0, "{tag} budget negative");
        for (m, q) in &l.stockpile {
            assert!(*q >= 0, "{tag} stockpile {m} negative");
        }
        for f in l.formations.values() {
            for (cat, models) in &f.equipment {
                for (m, q) in models {
                    assert!(*q >= 0, "{tag}/{} {cat}/{m} negative", f.id);
                }
            }
        }
    }
    // Research started for every country that still has a reachable tech (USA starts with all 8).
    for (tag, l) in &a.state.ledger {
        let available = a.defs.techs.values().any(|t| {
            !l.techs.iter().any(|x| x == &t.id)
                && t.prerequisites
                    .iter()
                    .all(|p| l.techs.iter().any(|x| x == p))
        });
        let progressed: i64 = l.research.progress.values().sum();
        assert!(
            !available || l.research.current.is_some() || progressed > 0,
            "{tag} never researched"
        );
    }
    // AI bought the offered BMP-3s for the USA shortage and they were delivered into the formation.
    let contracts: Vec<_> = a
        .state
        .contracts
        .values()
        .filter(|k| k.buyer_tag == "USA" && k.seller_tag == "RUS")
        .collect();
    assert!(!contracts.is_empty(), "AI must sign procurement contracts");
    assert!(
        contracts.iter().any(|k| k.status == "completed"),
        "contracts must deliver"
    );
    assert!(
        assigned(&a, "USA", "formation.usa.4th_mech", "equipment.ifv") > 92,
        "delivered IFVs must reach the shortage formation"
    );
    assert_eq!(stock(&a, "RUS", "equipment.bmp3"), 0);
    // Intelligence: agents recruited and networks/missions progressed.
    let agency = &a.state.intel["agency.usa.cia"];
    assert!(!agency.agents.is_empty(), "AI recruits agents");
    assert!(
        agency
            .missions
            .iter()
            .any(|m| m.status == "done" || m.status == "failed"),
        "AI runs missions"
    );
    assert!(
        agency.networks.values().any(|v| *v > 0),
        "AI builds networks"
    );
    // At least one report exists with a valid band and confidence; no hidden truth is serialised.
    let reports = &agency.reports;
    assert!(!reports.is_empty(), "AI gathers reports");
    for r in reports {
        assert!(r.low <= r.high);
        assert!(r.confidence >= 10 && r.confidence <= 95);
        assert!(r.tick <= a.state.last_tick);
    }
    let json = a.state_json();
    assert!(
        !json.contains("trueValue") && !json.contains("true_value"),
        "reports must not carry hidden truth"
    );
    // Events eligible for AI countries were resolved at least once when their window opened.
    assert!(
        a.state
            .events_resolved
            .contains_key("event.2000.budget_review"),
        "AI resolves dated events"
    );
}

/// Every playable power has a complete 1 Jan 2000 campaign baseline: status metadata, start
/// figures, designers, agency, inventory, 2–3 formations and projection coverage.
#[test]
fn all_twelve_playable_powers_have_full_campaign_baselines() {
    let c = new_campaign(5);
    let statuses = ["verified", "estimated", "disputed", "projected", "example"];
    let required_status = [
        "borders",
        "population",
        "gdp_musd",
        "budget",
        "inventory",
        "formations",
        "equipment_stats",
        "designers",
        "research",
        "intelligence",
        "government",
        "indicators",
    ];
    assert_eq!(c.defs.countries.len(), 12);
    let projection = redline_campaign::projection::campaign_projection(&c, None);
    for tag in redline_campaign::mapforces::PLAYABLE_TAGS {
        let country = c
            .defs
            .countries
            .get(tag)
            .unwrap_or_else(|| panic!("{tag}: missing country baseline"));
        assert_eq!(country.start_date, "2000-01-01", "{tag}");
        assert!(country.start.population > 0, "{tag}: population");
        assert!(country.start.gdp_musd > 0, "{tag}: gdp");
        assert!(country.start.budget_cents > 0, "{tag}: budget");
        assert!(
            country.start.budget_income_cents_per_day > 0,
            "{tag}: income"
        );
        let max_formations = if tag == "USA" { 4 } else { 3 };
        assert!(
            (2..=max_formations).contains(&country.formations.len()),
            "{tag}: expected 2–{max_formations} formations, got {}",
            country.formations.len()
        );
        assert!(!country.military.techs.is_empty(), "{tag}: techs");
        assert!(!country.designers.is_empty(), "{tag}: designers");
        assert!(country.agency.is_some(), "{tag}: agency");
        assert!(!country.inventory.stockpile.is_empty(), "{tag}: inventory");
        assert!(!country.sources.is_empty(), "{tag}: sources");
        assert!(
            country.indicators.len() >= 12,
            "{tag}: World Bank indicators"
        );
        assert_eq!(country.parties.len(), 4, "{tag}: historical parties");
        assert_eq!(country.regions.len(), 5, "{tag}: regional baselines");
        assert!(
            country
                .regions
                .iter()
                .all(|r| r.population > 0 && r.gdp_share_bps > 0)
        );
        assert!(
            country.regions.iter().all(|r| !r.agriculture.is_empty()
                && r.army_bases >= 0
                && r.air_bases >= 0
                && r.naval_bases >= 0),
            "{tag}: regional agriculture and military installations"
        );
        assert_eq!(
            Some(&country.parties[0].name_key),
            country.government.party_key.as_ref(),
            "{tag}: first historical party is the ruling party"
        );
        for key in required_status {
            let status = country
                .data_status
                .get(key)
                .unwrap_or_else(|| panic!("{tag}: missing data_status.{key}"));
            assert!(
                statuses.contains(&status.as_str()),
                "{tag}: bad status {status} for {key}"
            );
        }
        let ledger = c
            .state
            .ledger
            .get(tag)
            .unwrap_or_else(|| panic!("{tag}: missing ledger"));
        assert_eq!(ledger.formations.len(), country.formations.len(), "{tag}");
        let view = &projection["countries"][tag];
        assert_eq!(
            view["formations"].as_array().map(Vec::len),
            Some(country.formations.len()),
            "{tag}: projection formations"
        );
        assert!(!view["agencyId"].is_null(), "{tag}: projected agency");
        for (model, qty) in &country.inventory.stockpile {
            let def = c
                .defs
                .models
                .get(model)
                .unwrap_or_else(|| panic!("{tag}: stockpile model {model} is unknown"));
            assert!(
                def.introduced.as_str() <= country.start_date.as_str(),
                "{tag}: stockpile model {model} introduced {} after start {}",
                def.introduced,
                country.start_date
            );
            assert!(
                *qty >= 0,
                "{tag}: stockpile model {model} has negative quantity"
            );
        }
        for formation in &country.formations {
            for (category, models) in &formation.equipment {
                for (model, qty) in models {
                    let def = c.defs.models.get(model).unwrap_or_else(|| {
                        panic!("{tag}/{}: model {model} is unknown", formation.id)
                    });
                    assert_eq!(
                        &def.category, category,
                        "{tag}/{}: {model} is not in {category}",
                        formation.id
                    );
                    assert!(
                        def.introduced.as_str() <= country.start_date.as_str(),
                        "{tag}/{}: {model} introduced {} after start {}",
                        formation.id,
                        def.introduced,
                        country.start_date
                    );
                    assert!(
                        *qty >= 0,
                        "{tag}/{}: negative quantity for {model}",
                        formation.id
                    );
                }
            }
            let f = ledger
                .formations
                .get(&formation.id)
                .unwrap_or_else(|| panic!("{tag}: formation {} missing", formation.id));
            let readiness = formation_readiness(&c.state, &c.defs, tag, &formation.id, 0);
            if tag != "USA" && tag != "RUS" {
                // The ten new baselines start fully equipped and ready; USA/RUS keep their
                // deliberate campaign shortfalls (e.g. USA 4th Mech and RUS 27th Motor Rifle).
                assert_eq!(f.training, 100, "{tag}/{}", f.id);
                assert_eq!(f.supply, 100, "{tag}/{}", f.id);
                assert_eq!(f.fuel, 100, "{tag}/{}", f.id);
                assert_eq!(
                    readiness.readiness, 100,
                    "{tag}/{}: baseline formation should be fully ready",
                    formation.id
                );
            } else {
                assert!(
                    (0..=100).contains(&f.training)
                        && (0..=100).contains(&f.supply)
                        && (0..=100).contains(&f.fuel),
                    "{tag}/{}: values out of range",
                    f.id
                );
                assert!(
                    readiness.readiness >= 60,
                    "{tag}/{}: baseline readiness {}",
                    formation.id,
                    readiness.readiness
                );
            }
        }
    }
    // Every new offer is backed by seller stock and concerns a covered seller.
    for offer in c.defs.offers.values() {
        assert!(
            c.defs.countries.contains_key(&offer.seller),
            "{}: seller {} has no baseline",
            offer.id,
            offer.seller
        );
        let on_hand = c
            .defs
            .countries
            .get(&offer.seller)
            .and_then(|x| x.inventory.stockpile.get(&offer.model))
            .copied()
            .unwrap_or(0);
        assert!(
            on_hand >= offer.quantity,
            "{}: seller stock {on_hand} < offered {}",
            offer.id,
            offer.quantity
        );
    }
}

/// Designers: modules change derived stats, cost and mission power; production delivers models.
#[test]
fn designers_modules_production_and_mission_power() {
    let mut c = new_campaign(11);
    let ai = no_ai();
    // Incompatible module (naval module on a fighter platform) is rejected.
    let bad = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
            "modules": { "airframe": "module.fighter.airframe.light_4gen", "radar": "module.naval.sensors.spy1d" },
        }),
        0,
    );
    let bad_msg = bad
        .expect_err("naval sensor on a fighter platform must be rejected")
        .to_string();
    assert!(bad_msg.contains("module"), "unexpected error: {bad_msg}");

    let base = dispatch_value(&mut c.state, &c.defs, "create_design", &json!({
        "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
        "modules": { "airframe": "module.fighter.airframe.light_4gen", "radar": "module.fighter.radar.mech_scan" },
        "label": "Falcon A",
    }), 0).unwrap()["id"].as_str().unwrap().to_string();
    let d1 = c.state.designs[&base].clone();
    assert_eq!(d1.rev, 1);
    assert_eq!(d1.status, "prototype");
    // Extra payload module raises payload and cost (derived trade-off).
    let improved = dispatch_value(&mut c.state, &c.defs, "upgrade_design", &json!({
        "tag": "USA", "design": base, "addModules": { "payload": "module.fighter.payload.amraam_pylon" }, "label": "Falcon B",
    }), 0).unwrap()["id"].as_str().unwrap().to_string();
    let d2 = c.state.designs[&improved].clone();
    assert_eq!(d2.rev, 2);
    assert_eq!(d2.base_design_id.as_deref(), Some(base.as_str()));
    assert!(d2.stats.stats["payload"] > d1.stats.stats["payload"]);
    assert!(d2.stats.cost_cents > d1.stats.cost_cents);
    // Retiring the parent keeps the new revision alive; parent stops accepting production.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "retire_design",
        &json!({ "tag": "USA", "design": base }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.designs[&base].status, "retired");
    assert_eq!(c.state.designs[&improved].status, "prototype");

    // Production: start a line at 2/week; after 7 days two aircraft are built and paid for.
    // A modified design revision produces its own per-revision model id (`design:<id>`), not
    // the platform's base model id.
    let budget0 = budget(&c, "USA");
    let f16_before = stock(&c, "USA", "equipment.f16c");
    let rev2_model = design_model_id(&improved);
    let line = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": improved, "rate": 2 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(c.state.designs[&improved].status, "production");
    assert!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "start_production",
            &json!({ "tag": "USA", "design": improved, "rate": 2 }),
            0
        )
        .is_err(),
        "one active line per design"
    );
    tick_day(&mut c, 7, &ai);
    // Production starts at 40% efficiency: a 2/week line builds 1 airframe in its first week
    // (rounded half up) and ramps to 60% for the next weekly batch.
    let spent = c.state.designs[&improved].stats.cost_cents;
    assert_eq!(c.state.lines[&line].efficiency_bps, 6_000);
    let agency_cost = c
        .defs
        .funding
        .iter()
        .find(|f| f.level == 1)
        .unwrap()
        .daily_cost_cents;
    let net = c.state.ledger["USA"].income_per_day - agency_cost;
    assert_eq!(budget(&c, "USA"), budget0 + net * 7 - spent);
    assert_eq!(stock(&c, "USA", &rev2_model), 1);
    assert_eq!(
        stock(&c, "USA", "equipment.f16c"),
        f16_before,
        "base model reserve stays untouched when a modified revision is produced"
    );
    assert_eq!(c.state.lines[&line].produced, 1);
    // Mission results depend on the design's modules: power uses produced units × module stats.
    let power = redline_campaign::design::mission_power(&c.state, "USA", "equipment.fighter");
    assert!(power > 0);
    let old_power_per_unit =
        redline_campaign::design::design_mission_power(&d1.category, &d1.stats.stats);
    let new_power_per_unit =
        redline_campaign::design::design_mission_power(&d2.category, &d2.stats.stats);
    assert!(new_power_per_unit > old_power_per_unit);
    assert_eq!(power, new_power_per_unit);

    // Refit: move a newer model from reserve into a formation; old models return to reserve.
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .stockpile
        .insert("equipment.bmp3".into(), 3);
    let before_bradley = assigned(&c, "USA", "formation.usa.4th_mech", "equipment.ifv");
    let replaced = dispatch_value(&mut c.state, &c.defs, "refit", &json!({ "tag": "USA", "formation": "formation.usa.4th_mech", "category": "equipment.ifv", "toModel": "equipment.bmp3", "qty": 3 }), 7).unwrap();
    assert_eq!(replaced["replaced"], 3);
    let f = &c.state.ledger["USA"].formations["formation.usa.4th_mech"];
    assert_eq!(f.equipment["equipment.ifv"]["equipment.bmp3"], 3);
    assert_eq!(
        f.equipment["equipment.ifv"]["equipment.bradley"],
        before_bradley - 3
    );
    assert_eq!(
        stock(&c, "USA", "equipment.bradley"),
        15 + 3,
        "original 15 offer stock plus 3 returned"
    );
    assert_eq!(stock(&c, "USA", "equipment.bmp3"), 0);
}

/// Per-revision equipment models (issue #7): modified revisions produce distinct `design:<id>`
/// models, old revisions stay in service, refits swap from reserve by model id, the catalog
/// resolves dynamic models and readiness/shortfall math is unchanged. Unmodified revisions
/// (no fitted modules) still produce the platform's YAML base model.
#[test]
fn per_revision_design_models_produce_refit_catalog_and_readiness() {
    let mut c = new_campaign(17);
    let ai = no_ai();
    let a_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
            "modules": {
                "airframe": "module.fighter.airframe.light_4gen",
                "radar": "module.fighter.radar.mech_scan"
            },
            "label": "Falcon A",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "upgrade_design",
        &json!({
            "tag": "USA", "design": a_id,
            "addModules": { "payload": "module.fighter.payload.bvr_heavy" },
            "label": "Falcon B",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let a_model = design_model_id(&a_id);
    let b_model = design_model_id(&b_id);
    let a_design = c.state.designs[&a_id].clone();
    let b_design = c.state.designs[&b_id].clone();
    assert_eq!(
        produced_model_id(&c.defs, &a_design).as_deref(),
        Some(a_model.as_str())
    );
    assert_eq!(
        produced_model_id(&c.defs, &b_design).as_deref(),
        Some(b_model.as_str())
    );
    let a_resolved = redline_campaign::design::resolve_equipment(&c.state, &c.defs, &a_model)
        .expect("dynamic revision A resolves");
    assert_eq!(a_resolved.category, "equipment.fighter");
    assert_eq!(a_resolved.cost_cents, a_design.stats.cost_cents);
    assert_eq!(a_resolved.stats, a_design.stats.stats);

    // Produce three A airframes, then stop line A, produce B and keep A in reserve.
    let line_a = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": a_id, "rate": 1 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 21, &ai);
    assert_eq!(stock(&c, "USA", &a_model), 3);
    assert_eq!(stock(&c, "USA", &b_model), 0);
    assert_eq!(stock(&c, "USA", "equipment.f16c"), 0);
    dispatch_value(
        &mut c.state,
        &c.defs,
        "stop_line",
        &json!({ "tag": "USA", "line": line_a }),
        21,
    )
    .unwrap();
    let line_b = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": b_id, "rate": 1 }),
        21,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 7, &ai);
    assert_eq!(
        stock(&c, "USA", &a_model),
        3,
        "A airframes remain in reserve while B is produced"
    );
    assert_eq!(stock(&c, "USA", &b_model), 1);
    assert_eq!(stock(&c, "USA", "equipment.f16c"), 0);
    assert_eq!(c.state.lines[&line_b].produced, 1);

    // The catalog registers both revisions as distinct equipment models with derived values.
    let p = campaign_projection(&c, None);
    let catalog_eq = p["catalog"]["equipment"]
        .as_object()
        .expect("catalog equipment");
    let cat_a = catalog_eq.get(&a_model).expect("revision A in catalog");
    let cat_b = catalog_eq.get(&b_model).expect("revision B in catalog");
    assert_eq!(cat_a["category"], "equipment.fighter");
    assert_eq!(cat_a["nameKey"], "Falcon A");
    assert_eq!(cat_a["costCents"].as_i64(), Some(a_design.stats.cost_cents));
    assert_eq!(
        cat_a["stats"],
        serde_json::to_value(&a_design.stats.stats).unwrap()
    );
    assert_eq!(cat_b["revision"], b_design.rev);
    assert_eq!(cat_b["nameKey"], "Falcon B");
    assert!(cat_b["costCents"].as_i64().unwrap() > cat_a["costCents"].as_i64().unwrap());
    assert!(
        cat_b["stats"]["payload"].as_i64().unwrap() > cat_a["stats"]["payload"].as_i64().unwrap()
    );

    // A formation takes two A airframes, then refits one of them to B from the reserve.
    let fid = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.air_wing", "name": "Revision Test Wing" }),
        14,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "assign_equipment",
        &json!({ "tag": "USA", "formation": fid, "model": a_model, "qty": 2 }),
        14,
    )
    .unwrap();
    assert_eq!(stock(&c, "USA", &a_model), 1);
    assert_eq!(stock(&c, "USA", &b_model), 1);
    let before = formation_readiness(&c.state, &c.defs, "USA", &fid, 14);
    let replaced = dispatch_value(
        &mut c.state,
        &c.defs,
        "refit",
        &json!({
            "tag": "USA", "formation": fid, "category": "equipment.fighter",
            "toModel": b_model, "qty": 1,
        }),
        14,
    )
    .unwrap();
    assert_eq!(replaced["replaced"], 1);
    let formation = &c.state.ledger["USA"].formations[&fid];
    let fighters = &formation.equipment["equipment.fighter"];
    assert_eq!(fighters[&a_model], 1, "old revision stays in service");
    assert_eq!(fighters[&b_model], 1, "refitted revision joins it");
    assert_eq!(
        stock(&c, "USA", &a_model),
        2,
        "the displaced A airframe returns to reserve"
    );
    assert_eq!(stock(&c, "USA", &b_model), 0);
    let after = formation_readiness(&c.state, &c.defs, "USA", &fid, 14);
    assert_eq!(
        after.readiness, before.readiness,
        "readiness math unchanged"
    );
    assert_eq!(after.equipment_penalty, before.equipment_penalty);
    let cat_before = before
        .categories
        .iter()
        .find(|x| x.category == "equipment.fighter")
        .unwrap();
    let cat_after = after
        .categories
        .iter()
        .find(|x| x.category == "equipment.fighter")
        .unwrap();
    assert_eq!(
        (cat_before.required, cat_before.assigned, cat_before.short),
        (24, 2, 22)
    );
    assert_eq!(
        (cat_after.required, cat_after.assigned, cat_after.short),
        (24, 2, 22)
    );

    // Both model ids show up as distinct rows in the formation, stockpile and catalog projections.
    let p = campaign_projection(&c, None);
    let usa = &p["countries"]["USA"];
    assert_eq!(usa["stockpile"][&a_model], 2);
    assert_eq!(usa["stockpile"].get(&b_model), None);
    let proj_f = usa["formations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == fid.as_str())
        .unwrap();
    assert_eq!(proj_f["equipment"]["equipment.fighter"][&a_model], 1);
    assert_eq!(proj_f["equipment"]["equipment.fighter"][&b_model], 1);
    let design_b = usa["designs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == b_id.as_str())
        .unwrap();
    assert_eq!(design_b["modelId"], b_model.as_str());

    // An unmodified revision (empty module map) still produces the YAML base model.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "retire_design",
        &json!({ "tag": "USA", "design": a_id }),
        14,
    )
    .unwrap();
    let plain = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
            "modules": {}, "label": "Falcon Base",
        }),
        14,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        produced_model_id(&c.defs, &c.state.designs[&plain]).as_deref(),
        Some("equipment.f16c")
    );
    dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": plain, "rate": 1 }),
        14,
    )
    .unwrap();
    tick_day(&mut c, 7, &ai);
    assert_eq!(stock(&c, "USA", "equipment.f16c"), 1);
    assert_eq!(stock(&c, "USA", &design_model_id(&plain)), 0);
}

/// Issue #10: production capacity, weekly efficiency ramp, capacity capping across lines,
/// factory completion raising capacity for the next batch, and line conversion cost/reset.
#[test]
fn production_capacity_efficiency_ramp_and_factory_link() {
    let mut c = new_campaign(19);
    let ai = no_ai();
    let a = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.gdls", "platform": "platform.m1a2",
            "modules": { "chassis": "module.armor.chassis.tracked_heavy" }, "label": "Armor A",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.gdls", "platform": "platform.m1a2",
            "modules": { "chassis": "module.armor.chassis.modular_tracked" }, "label": "Armor B",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let model_a = design_model_id(&a);
    let model_b = design_model_id(&b);
    let line_a = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": a, "rate": 10 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let line_b = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "USA", "design": b, "rate": 10 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // USA base capacity = 14 from GDP; two lines request 20 and are capped by proportional shares.
    let ind0 = redline_campaign::design::industrial_status(&c.state, &c.defs, "USA");
    assert_eq!((ind0.base_capacity, ind0.capacity), (14, 14));
    assert_eq!((ind0.requested, ind0.allocated), (20, 14));
    assert_eq!(ind0.allocations[&line_a], 7);
    assert_eq!(ind0.allocations[&line_b], 7);
    // Start a factory at tick 0 (duration 19 with the default finance minister).
    let factory = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_construction",
        &json!({ "tag": "USA", "kind": "factory", "x": 630_600, "y": 272_300, "territorySlot": 0 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Week 1 at 40% efficiency: round(7 * 0.40) = 3 each; efficiency ramps to 60%.
    tick_day(&mut c, 7, &ai);
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 6_000);
    assert_eq!(stock(&c, "USA", &model_a), 3);
    assert_eq!(stock(&c, "USA", &model_b), 3);
    // Week 2 at 60%: round(7 * 0.60) = 4 each; efficiency ramps to 80%. Factory still building.
    tick_day(&mut c, 7, &ai);
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 8_000);
    assert_eq!(stock(&c, "USA", &model_a), 7);
    assert_eq!(stock(&c, "USA", &model_b), 7);
    assert_eq!(c.state.constructions[&factory].status, "building");
    let ind_building = redline_campaign::design::industrial_status(&c.state, &c.defs, "USA");
    assert_eq!(ind_building.capacity, 14);
    // Week 3: factory completed on day 19, so the day-21 batch sees capacity 16 (8 each) at 80%.
    tick_day(&mut c, 7, &ai);
    assert_eq!(c.state.constructions[&factory].status, "complete");
    let ind_done = redline_campaign::design::industrial_status(&c.state, &c.defs, "USA");
    assert_eq!(
        (
            ind_done.factory_count,
            ind_done.building_capacity,
            ind_done.capacity
        ),
        (1, 2, 16)
    );
    assert_eq!((ind_done.allocated, ind_done.requested), (16, 20));
    assert_eq!(ind_done.allocations[&line_a], 8);
    assert_eq!(stock(&c, "USA", &model_a), 7 + 6); // round(8 * 0.80) = 6
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 10_000);
    // Week 4 at full efficiency: 8 + 8 = 16 = capacity (requested 20 is capped).
    tick_day(&mut c, 7, &ai);
    assert_eq!(stock(&c, "USA", &model_a), 21);
    assert_eq!(stock(&c, "USA", &model_b), 21);
    let p = campaign_projection(&c, None);
    let usa = &p["countries"]["USA"];
    assert_eq!(usa["industrial"]["capacity"], 16);
    assert_eq!(usa["industrial"]["requestedCapacity"], 20);
    assert_eq!(usa["industrial"]["allocatedCapacity"], 16);
    assert_eq!(usa["industrial"]["capacityUseBps"], 12_500);
    let line_json = usa["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == line_a.as_str())
        .unwrap();
    assert_eq!(line_json["efficiencyBps"], 10_000);
    assert_eq!(line_json["allocatedUnitsPerWeek"], 8);
    assert_eq!(line_json["forecastUnitsPerWeek"], 8);
    assert!(line_json["forecastCostCents"].as_i64().unwrap() > 0);

    // Conversion: retarget line A to a third design, paying 25% of its unit cost and resetting
    // efficiency from 100% to 60%; the old design leaves production status.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "retire_design",
        &json!({ "tag": "USA", "design": b }),
        28,
    )
    .unwrap();
    let c_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.gdls", "platform": "platform.m1a2",
            "modules": { "chassis": "module.armor.chassis.tracked_heavy" }, "label": "Armor C",
        }),
        28,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let c_model = design_model_id(&c_id);
    let conversion = redline_campaign::state::apply_bps(
        c.state.designs[&c_id].stats.cost_cents,
        redline_campaign::design::LINE_CONVERSION_COST_BPS,
    );
    let budget_before = budget(&c, "USA");
    let switched = dispatch_value(
        &mut c.state,
        &c.defs,
        "switch_line",
        &json!({ "tag": "USA", "line": line_a, "design": c_id }),
        28,
    )
    .unwrap();
    assert_eq!(switched["conversionCents"], conversion);
    assert_eq!(budget(&c, "USA"), budget_before - conversion);
    assert_eq!(c.state.lines[&line_a].design_id, c_id);
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 6_000);
    assert_eq!(c.state.designs[&a].status, "prototype");
    assert_eq!(c.state.designs[&c_id].status, "production");
    // Next weekly batch at 60% efficiency for an allocated 16 units? Line B is retired/active
    // false, so line A alone requests 10 and is allocated 10; round(10 * 0.60) = 6 C models.
    tick_day(&mut c, 7, &ai);
    assert_eq!(stock(&c, "USA", &c_model), 6);
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 8_000);
    // Same-design conversion and insufficient funds are rejected without mutating state.
    let same = dispatch_value(
        &mut c.state,
        &c.defs,
        "switch_line",
        &json!({ "tag": "USA", "line": line_a, "design": c_id }),
        35,
    )
    .unwrap_err();
    assert_eq!(same.code, "line.same_design");
    c.state.ledger.get_mut("USA").unwrap().budget_cents = 0;
    let broke = dispatch_value(
        &mut c.state,
        &c.defs,
        "switch_line",
        &json!({ "tag": "USA", "line": line_a, "design": a }),
        35,
    )
    .unwrap_err();
    assert_eq!(broke.code, "line.conversion_funds");
    assert_eq!(c.state.lines[&line_a].design_id, c_id);
    assert_eq!(c.state.lines[&line_a].efficiency_bps, 8_000);
}

/// Research, intelligence reports: better networks narrow estimates; older reports decay.
#[test]
fn intelligence_reports_narrow_with_better_intel_and_decay_with_age() {
    // Confidence and band width respond monotonically to better networks/skill/funding/security.
    let low = confidence_for(0, 1, 0, 0);
    let high = confidence_for(100, 3, 3, 100);
    assert!(high > low);
    let truth = 1_000;
    let (l_lo, l_hi) = estimate_band(truth, low);
    let (h_lo, h_hi) = estimate_band(truth, high);
    assert!(l_lo <= truth && truth <= l_hi);
    assert!(h_lo <= truth && truth <= h_hi);
    assert!(
        (h_hi - h_lo) < (l_hi - l_lo),
        "better intel must narrow the estimate band"
    );

    let mut c = new_campaign(5);
    let ai = no_ai();
    let mut facts = facts(&c);
    facts.economy.insert("RUS".into(), 400_000);
    // Give the CIA a strong network so the first gather succeeds reliably; recruit one agent.
    {
        let a = c.state.intel.get_mut("agency.usa.cia").unwrap();
        a.networks.insert("RUS".into(), 80);
        a.agents.push(redline_campaign::state::IntelAgent {
            id: "agent.9".into(),
            code: "A-09".into(),
            skill: 3,
            status: "idle".into(),
            mission_id: None,
            double_agent: false,
        });
    }
    let b0 = budget(&c, "USA");
    start_mission(
        &mut c.state,
        &c.defs,
        "USA",
        "mission.gather.economy",
        Some("agent.9".into()),
        Some("RUS".into()),
        0,
    )
    .unwrap();
    assert_eq!(
        budget(&c, "USA"),
        b0 - c.defs.missions["mission.gather.economy"].cost_cents
    );
    for day in 1..=14 {
        step_day(&mut c.state, &c.defs, day, &facts, &ai);
    }
    let agency = c.state.intel["agency.usa.cia"].clone();
    let mission = agency
        .missions
        .iter()
        .find(|m| m.mission_id == "mission.gather.economy")
        .unwrap();
    if mission.outcome.as_deref() == Some("success") {
        let r = agency.reports.last().unwrap();
        assert_eq!(r.target_tag, "RUS");
        assert_eq!(r.domain, "economy");
        assert!(
            r.low <= 400_000 && 400_000 <= r.high,
            "estimate band must contain the true value"
        );
        assert!(r.confidence > low);
        // Reliability starts near confidence and decays with age; old reports are less reliable.
        let rel0 = report_reliability(r, r.tick);
        let rel30 = report_reliability(r, r.tick + 30);
        let rel90 = report_reliability(r, r.tick + 90);
        assert_eq!(rel0, r.confidence);
        assert!(rel30 < rel0 && rel90 < rel30);
        assert!(rel90 >= 5);
        // The report never stores the hidden true value.
        let serialized = serde_json::to_string(r).unwrap();
        assert!(!serialized.contains("true"));
    } else {
        // Even on the rare compromised/failure roll the mission must have settled and freed the agent.
        assert!(mission.status == "failed" || mission.status == "done");
    }
    // Research: unknown techs and missing prerequisites are rejected; valid projects progress
    // day by day and complete.
    let unknown = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "RUS", "tech": "tech.does_not_exist" }),
        14,
    );
    assert_eq!(unknown.unwrap_err().code, "research.unknown_tech");
    c.state
        .ledger
        .get_mut("RUS")
        .unwrap()
        .techs
        .retain(|t| t != "tech.fighter_3gen");
    let locked = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "RUS", "tech": "tech.fighter_4gen" }),
        14,
    );
    assert_eq!(locked.unwrap_err().code, "research.prerequisite_missing");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "RUS", "tech": "tech.fighter_3gen" }),
        14,
    )
    .unwrap();
    tick_day(&mut c, 18, &ai);
    assert!(
        c.state.ledger["RUS"]
            .techs
            .iter()
            .any(|t| t == "tech.fighter_3gen"),
        "18-day project completes"
    );
    let now = c.state.last_tick;
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "RUS", "tech": "tech.fighter_4gen" }),
        now,
    )
    .unwrap();
    tick_day(&mut c, 30, &ai);
    assert!(
        c.state.ledger["RUS"]
            .techs
            .iter()
            .any(|t| t == "tech.fighter_4gen"),
        "30-day follow-up completes"
    );
}

/// Templates: create, duplicate, rename, revise, preview surplus, apply selectively, retire.
#[test]
fn template_editing_revisions_and_surplus_equipment() {
    let mut c = new_campaign(3);
    let created = dispatch_value(&mut c.state, &c.defs, "create_template", &json!({
        "byTag": "USA", "name": "Test Mech Team",
        "components": [ { "type": "unit.mechanized_infantry", "count": 2 }, { "type": "unit.engineers", "count": 1 } ],
        "policy": { "category": "equipment.ifv", "allowOlderModels": true },
    }), 0).unwrap();
    let tid = created["id"].as_str().unwrap().to_string();
    let id2 = dispatch_value(
        &mut c.state,
        &c.defs,
        "duplicate_template",
        &json!({ "template": tid, "byTag": "USA" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "rename_template",
        &json!({ "template": id2, "name": "Renamed Copy" }),
        0,
    )
    .unwrap();
    assert_eq!(
        c.state.templates[&id2].custom_name.as_deref(),
        Some("Renamed Copy")
    );
    // Invalid template (policy not required by components) is rejected.
    let bad = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_template",
        &json!({
            "byTag": "USA", "components": [ { "type": "unit.engineers", "count": 1 } ],
            "policy": { "category": "equipment.fighter", "allowOlderModels": true },
        }),
        0,
    );
    assert_eq!(bad.unwrap_err().code, "template.policy_not_required");

    // Derived totals match the components: 2 mech + 1 engineers = 1540 personnel, 120 IFV, 12 trucks, 1200 rifles.
    let p = c.projection_value(None);
    let d = &p["templates"][&tid]["derived"]["1"];
    assert_eq!(d["personnel"], 2 * 620 + 300);
    assert_eq!(d["equipment"]["equipment.ifv"], 80);
    assert_eq!(d["equipment"]["equipment.truck"], 12);
    assert_eq!(d["equipment"]["equipment.rifle"], 2 * 480 + 240);

    let fid = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": tid }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Give the formation equipment for the r1 requirement.
    for (model, qty) in [
        ("equipment.bradley", 80),
        ("equipment.hemtt", 12),
        ("equipment.m4_carbine", 1200),
    ] {
        c.state
            .ledger
            .get_mut("USA")
            .unwrap()
            .stockpile
            .insert(model.into(), qty);
        assign_equipment(&mut c.state, &c.defs, "USA", &fid, model, qty).unwrap();
    }
    // Revise to 1 mech + 1 engineers (IFV 40, trucks 12, rifles 720): surplus IFV 40 & rifles 480.
    let rev = dispatch_value(&mut c.state, &c.defs, "revise_template", &json!({
        "template": tid, "label": "lean",
        "components": [ { "type": "unit.mechanized_infantry", "count": 1 }, { "type": "unit.engineers", "count": 1 } ],
        "policy": { "category": "equipment.ifv", "allowOlderModels": true },
    }), 0).unwrap();
    assert_eq!(rev["rev"], 2);
    // The existing formation keeps r1 until the revision is applied.
    assert_eq!(c.state.ledger["USA"].formations[&fid].template_rev, 1);
    // Preview matches apply: surplus bradley 40 and m4 480 returned to the stockpile.
    let preview = dispatch_value(
        &mut c.state,
        &c.defs,
        "preview_revision",
        &json!({ "tag": "USA", "formation": fid, "rev": 2 }),
        0,
    )
    .unwrap();
    let ifv = preview["deltas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["category"] == "equipment.ifv")
        .unwrap();
    assert_eq!(ifv["surplusModelQty"], json!([["equipment.bradley", 40]]));
    assert_eq!(ifv["shortageAfter"], 0);
    let bud_before = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "apply_revision",
        &json!({ "tag": "USA", "formation": fid, "rev": 2 }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.ledger["USA"].formations[&fid].template_rev, 2);
    assert_eq!(
        stock(&c, "USA", "equipment.bradley"),
        40,
        "surplus IFVs return to stockpile"
    );
    assert_eq!(
        stock(&c, "USA", "equipment.m4_carbine"),
        480,
        "surplus rifles return to stockpile"
    );
    assert_eq!(assigned(&c, "USA", &fid, "equipment.ifv"), 40);
    assert_eq!(budget(&c, "USA"), bud_before, "revision is free");
    // New formations use the active revision.
    let fid2 = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": tid }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(c.state.ledger["USA"].formations[&fid2].template_rev, 2);
    // Retire: existing formations keep operating; revisions are refused.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "retire_template",
        &json!({ "template": tid }),
        0,
    )
    .unwrap();
    assert!(c.state.templates[&tid].retired);
    assert!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "create_formation",
            &json!({ "tag": "USA", "template": tid }),
            0
        )
        .is_err()
    );
    // Auto-fill uses the returned reserve to equip the new formation.
    let res = dispatch_value(
        &mut c.state,
        &c.defs,
        "auto_fill",
        &json!({ "tag": "USA", "formation": fid2 }),
        0,
    )
    .unwrap();
    assert!(res["remainingShort"].as_i64().unwrap() >= 40);
    assert_eq!(assigned(&c, "USA", &fid2, "equipment.ifv"), 40);
}

/// Issue #8: exportable design revisions can be listed for a target country and contracted under
/// the equipment market's escrow/shipment/cancellation/embargo rules, with no seller stock
/// reservation: delivery builds the revision model in the buyer's reserve.
#[test]
fn design_export_sale_reservation_delivery_cancellation_and_embargo() {
    let mut c = new_campaign(8);
    let ai = no_ai();
    let design_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
            "modules": {
                "airframe": "module.fighter.airframe.light_4gen",
                "radar": "module.fighter.radar.mech_scan"
            },
            "label": "Export Falcon",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let model = design_model_id(&design_id);
    let price = 2_500_000_000i64;

    // Listing requires an exportable, owned, non-retired revision.
    let not_exportable = dispatch_value(
        &mut c.state,
        &c.defs,
        "list_design_offer",
        &json!({ "tag": "USA", "design": design_id, "buyer": "RUS", "priceCents": price, "quantity": 5 }),
        0,
    )
    .expect_err("design must be marked exportable");
    assert_eq!(not_exportable.code, "design.not_exportable");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_exportable",
        &json!({ "tag": "USA", "design": design_id, "exportable": true }),
        0,
    )
    .unwrap();
    // Seed seller reserve of the revision model to prove design exports never consume it.
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .stockpile
        .insert(model.clone(), 7);

    let offer_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "list_design_offer",
        &json!({ "tag": "USA", "design": design_id, "buyer": "RUS", "priceCents": price, "quantity": 5 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let offer = c.state.design_offers[&offer_id].clone();
    assert_eq!(offer.seller, "USA");
    assert_eq!(offer.buyer_tag.as_deref(), Some("RUS"));
    assert_eq!(offer.design_id.as_deref(), Some(design_id.as_str()));
    assert_eq!(offer.model, model);
    assert_eq!(offer.quantity, 5);
    assert_eq!(offer.unit_price_cents, price);
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "list_design_offer",
            &json!({ "tag": "USA", "design": design_id, "buyer": "RUS", "priceCents": price, "quantity": 5 }),
            0,
        )
        .unwrap_err()
        .code,
        "offer.already_listed"
    );

    // Targeted offer visible only to the buyer; seller reserve is not reserved.
    let rus_view = redline_campaign::market::offer_view(&c.state, &c.defs, "RUS");
    let listed = rus_view
        .iter()
        .find(|o| o["id"] == offer_id.as_str())
        .expect("target buyer sees the design offer");
    assert_eq!(listed["designExport"], true);
    assert_eq!(listed["designId"], design_id.as_str());
    assert_eq!(listed["buyerTag"], "RUS");
    assert_eq!(listed["sellable"], 5);
    assert_eq!(listed["model"], model.as_str());
    assert!(
        redline_campaign::market::offer_view(&c.state, &c.defs, "CHN")
            .iter()
            .all(|o| o["id"] != offer_id.as_str())
    );
    assert_eq!(stock(&c, "USA", &model), 7);
    let wrong_buyer = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "CHN", "offer": offer_id, "qty": 1 }),
        0,
    )
    .expect_err("offer is targeted at RUS");
    assert_eq!(wrong_buyer.code, "contract.wrong_buyer");

    // Reservation: buyer signs 4 of 5 units; escrow moves, offer cap drops to 1, no stock reserved.
    let rus_budget0 = budget(&c, "RUS");
    let cid = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "RUS", "offer": offer_id, "qty": 4 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(budget(&c, "RUS"), rus_budget0 - 4 * price);
    assert_eq!(stock(&c, "USA", &model), 7);
    let after_reserve = redline_campaign::market::offer_view(&c.state, &c.defs, "RUS");
    assert_eq!(
        after_reserve
            .iter()
            .find(|o| o["id"] == offer_id.as_str())
            .unwrap()["remaining"],
        1
    );
    let over = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "RUS", "offer": offer_id, "qty": 2 }),
        0,
    )
    .expect_err("only 1 unit remains on the offer cap");
    assert_eq!(over.code, "contract.offer_exhausted");

    // Delivery: default lead 7 + distance route 3 days / lot 4 builds 4 models in the buyer's reserve.
    tick_day(&mut c, 10, &ai);
    let k = c.state.contracts[&cid].clone();
    assert!(k.design_export);
    assert_eq!(k.status, "completed");
    assert_eq!(k.seller_received_cents, 4 * price);
    assert_eq!(stock(&c, "RUS", &model), 4);
    assert_eq!(stock(&c, "USA", &model), 7, "seller reserve untouched");

    // Cancellation: partial delivery 2, cancel, refund only the undelivered 2; delivered stay.
    let offer_chn = dispatch_live(&mut c, "list_design_offer", json!({ "tag": "USA", "design": design_id, "buyer": "CHN", "priceCents": price, "quantity": 5 }))
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let cid2 = dispatch_live(
        &mut c,
        "sign_contract",
        json!({
            "buyer": "CHN", "offer": offer_chn, "qty": 4,
            "schedule": [ { "qty": 2, "afterDays": 2 }, { "qty": 2, "afterDays": 12 } ],
        }),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 2, &ai);
    assert_eq!(stock(&c, "CHN", &model), 2);
    let cancel = dispatch_live(
        &mut c,
        "cancel_contract",
        json!({ "tag": "CHN", "contract": cid2 }),
    )
    .unwrap();
    assert_eq!(cancel["status"], "cancelled");
    assert_eq!(cancel["refundedCents"], 2 * price);
    let k2 = c.state.contracts[&cid2].clone();
    assert_eq!(
        (
            k2.paid_cents,
            k2.refunded_cents,
            k2.seller_received_cents,
            k2.reserved_qty
        ),
        (4 * price, 2 * price, 2 * price, 0)
    );
    assert_eq!(stock(&c, "CHN", &model), 2, "delivered units stay");
    assert_eq!(stock(&c, "USA", &model), 7, "no reserved stock returned");

    // Embargo interruption: partial delivery then apply_embargo interrupts and refunds pending.
    let offer_tur = dispatch_live(&mut c, "list_design_offer", json!({ "tag": "USA", "design": design_id, "buyer": "TUR", "priceCents": price, "quantity": 4 }))
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let cid3 = dispatch_live(
        &mut c,
        "sign_contract",
        json!({
            "buyer": "TUR", "offer": offer_tur, "qty": 4,
            "schedule": [ { "qty": 2, "afterDays": 2 }, { "qty": 2, "afterDays": 10 } ],
        }),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 2, &ai);
    assert_eq!(stock(&c, "TUR", &model), 2);
    let interrupted = dispatch_live(
        &mut c,
        "apply_embargo",
        json!({ "seller": "USA", "target": "TUR" }),
    )
    .unwrap();
    assert_eq!(interrupted["interrupted"].as_array().unwrap().len(), 1);
    let k3 = c.state.contracts[&cid3].clone();
    assert_eq!(k3.status, "interrupted");
    assert_eq!(k3.refunded_cents, 2 * price);
    assert_eq!(stock(&c, "TUR", &model), 2);
    assert_eq!(stock(&c, "USA", &model), 7);
    // New contracts from USA to TUR are now blocked by the embargo.
    let blocked = dispatch_live(
        &mut c,
        "sign_contract",
        json!({ "buyer": "TUR", "offer": offer_tur, "qty": 1 }),
    )
    .expect_err("embargo blocks new design contracts");
    assert_eq!(blocked.code, "contract.embargoed");
}

/// Issue #8: AI buyers evaluate design-export offers by affordability, strategic reserve,
/// embargoes, diplomatic climate and their own category shortage; AI sellers only list surplus
/// designs (revision produced, enough reserve stock and no own shortage in that category).
#[test]
fn ai_design_export_buyer_evaluation_and_seller_surplus_rule() {
    let mut c = new_campaign(23);
    // Isolate design-export evaluation: remove the static fighter offer so AI procurement does
    // not satisfy RUS's fighter shortage with a YAML equipment offer first.
    c.defs.offers.remove("offer.fra.mirage2000_surplus");
    let design_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "USA", "designer": "designer.usa.lockheed", "platform": "platform.f16",
            "modules": { "airframe": "module.fighter.airframe.light_4gen" },
            "label": "AI Export Falcon",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let model = design_model_id(&design_id);
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_exportable",
        &json!({ "tag": "USA", "design": design_id, "exportable": true }),
        0,
    )
    .unwrap();
    // Give RUS a real fighter shortfall (new air wing formation).
    dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "RUS", "template": "template.air_wing", "name": "Evaluation Wing" }),
        0,
    )
    .unwrap();
    let price = 2_000_000_000i64;
    let offer_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "list_design_offer",
        &json!({ "tag": "USA", "design": design_id, "buyer": "RUS", "priceCents": price, "quantity": 4 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let ai_rus = vec!["RUS".to_string()];
    let mut wf = facts(&c);
    let no_contract = |c: &Campaign, offer_id: &str| -> bool {
        c.state.contracts.values().all(|k| k.offer_id != offer_id)
    };

    // Unaffordable: budget far below unit price (and below the strategic reserve floor).
    c.state.ledger.get_mut("RUS").unwrap().budget_cents = 100_000;
    tick_day(&mut c, 1, &ai_rus);
    assert!(
        no_contract(&c, &offer_id),
        "AI must refuse unaffordable offers"
    );

    // Strategic reserve: budget can cover one unit in gross terms but not after keeping
    // AI_EXPORT_RESERVE_DAYS (30) days of income in reserve.
    {
        let l = c.state.ledger.get_mut("RUS").unwrap();
        let reserve = l.income_per_day * redline_campaign::ai::AI_EXPORT_RESERVE_DAYS;
        l.budget_cents = reserve + price / 2 - l.income_per_day;
    }
    tick_day(&mut c, 1, &ai_rus);
    assert!(
        no_contract(&c, &offer_id),
        "AI must keep its strategic reserve"
    );

    // Embargo: a seller-side embargo blocks the offer even with a large budget.
    c.state.ledger.get_mut("RUS").unwrap().budget_cents = 500_000_000_000;
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .embargoes
        .push("RUS".into());
    tick_day(&mut c, 1, &ai_rus);
    assert!(
        no_contract(&c, &offer_id),
        "AI must refuse embargoed offers"
    );
    c.state.ledger.get_mut("USA").unwrap().embargoes.clear();

    // Diplomatic risk: low seller diplomatic climate blocks; neutral/positive allows.
    wf.diplomacy.insert("USA".into(), 20);
    let from = c.state.last_tick;
    advance_days(&mut c.state, &c.defs, from, from + 1, &wf, &ai_rus);
    assert!(
        no_contract(&c, &offer_id),
        "AI must refuse high diplomatic risk"
    );
    wf.diplomacy.insert("USA".into(), 60);
    let from = c.state.last_tick;
    advance_days(&mut c.state, &c.defs, from, from + 1, &wf, &ai_rus);
    let k = c
        .state
        .contracts
        .values()
        .find(|k| k.offer_id == offer_id)
        .expect("AI buyer signs an affordable, non-embargoed, low-risk offer for a shortage")
        .clone();
    assert_eq!(
        (k.seller_tag.as_str(), k.buyer_tag.as_str()),
        ("USA", "RUS")
    );
    assert!(k.design_export);
    assert_eq!(k.qty, 4);
    assert_eq!(k.model_id, model);
    assert_eq!(k.total_cents, 4 * price);
    tick_day(&mut c, 10, &ai_rus);
    assert_eq!(stock(&c, "RUS", &model), 4);

    // No shortage: CHN has no fighter shortfall, so it refuses the same design offer.
    let offer_chn = dispatch_live(&mut c, "list_design_offer", json!({ "tag": "USA", "design": design_id, "buyer": "CHN", "priceCents": price, "quantity": 2 }))
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.state.ledger.get_mut("CHN").unwrap().budget_cents = 500_000_000_000;
    let ai_chn = vec!["CHN".to_string()];
    let from = c.state.last_tick;
    advance_days(&mut c.state, &c.defs, from, from + 1, &wf, &ai_chn);
    assert!(
        no_contract(&c, &offer_chn),
        "AI only buys into a current shortage category"
    );

    // AI sellers list only surplus designs: CHN armor design with no armory shortfall and
    // enough reserve stock is listed; below threshold or with an own shortfall it is not.
    let chn_design = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "CHN", "designer": "designer.chn.norinco", "platform": "platform.type99",
            "modules": { "chassis": "module.armor.chassis.tracked_heavy" },
            "label": "CHN Export Tank",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let chn_model = design_model_id(&chn_design);
    let chn_line = dispatch_live(
        &mut c,
        "start_production",
        json!({ "tag": "CHN", "design": chn_design, "rate": 1 }),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 7, &no_ai());
    assert_eq!(stock(&c, "CHN", &chn_model), 1);
    let now = c.state.last_tick;
    redline_campaign::ai::ai_sell_design_exports(&mut c.state, &c.defs, "CHN", now);
    assert!(
        c.state.design_offers.values().all(|o| o.seller != "CHN"),
        "one reserve unit is not surplus"
    );
    // Produce more so the revision reserve reaches the surplus threshold.
    dispatch_live(
        &mut c,
        "set_line_rate",
        json!({ "tag": "CHN", "line": chn_line, "rate": 2 }),
    )
    .unwrap();
    tick_day(&mut c, 7, &no_ai());
    assert_eq!(stock(&c, "CHN", &chn_model), 2);
    let now = c.state.last_tick;
    redline_campaign::ai::ai_sell_design_exports(&mut c.state, &c.defs, "CHN", now);
    let offer = c
        .state
        .design_offers
        .values()
        .find(|o| o.seller == "CHN")
        .expect("CHN AI lists its surplus tank design")
        .clone();
    assert_eq!(offer.design_id.as_deref(), Some(chn_design.as_str()));
    assert_eq!(offer.model, chn_model);
    assert_eq!(offer.buyer_tag.as_deref(), Some("BRA"));
    assert_eq!(
        offer.unit_price_cents,
        redline_campaign::state::apply_bps(
            c.state.designs[&chn_design].stats.cost_cents,
            redline_campaign::ai::AI_DESIGN_EXPORT_MARGIN_BPS
        )
    );
    assert!(c.state.designs[&chn_design].exportable);
    // Creating an own armored formation makes the category short, so the listing is pruned.
    dispatch_live(
        &mut c,
        "create_formation",
        json!({ "tag": "CHN", "template": "template.armored_battalion" }),
    )
    .unwrap();
    let now = c.state.last_tick;
    redline_campaign::ai::ai_sell_design_exports(&mut c.state, &c.defs, "CHN", now);
    assert!(
        c.state.design_offers.values().all(|o| o.seller != "CHN"),
        "AI seller withdraws a design that is no longer surplus"
    );
}

/// Roadmap #9: AI designers prototype and produce variants, and AI sellers list surplus stock
/// as dynamic market offers that other countries can buy through the same market rules.
#[test]
fn ai_designers_produce_and_sell_surplus_offers() {
    let mut c = new_campaign(21);
    let ai = all_tags(&c);
    let wf = facts(&c);
    let mut saw_dynamic_offer = false;
    for _ in 0..5 {
        let from = c.state.last_tick;
        advance_days(&mut c.state, &c.defs, from, from + 30, &wf, &ai);
        if !c.state.dynamic_offers.is_empty() {
            saw_dynamic_offer = true;
        }
    }
    let designs: Vec<_> = c.state.designs.values().collect();
    assert!(
        designs.iter().any(|d| d.tag == "USA" && d.produced > 0),
        "USA AI design must produce: {:?}",
        designs
            .iter()
            .map(|d| (&d.tag, &d.label, d.status.clone(), d.produced))
            .collect::<Vec<_>>()
    );
    assert!(
        designs.iter().any(|d| d.tag == "RUS" && d.produced > 0),
        "RUS AI design must produce"
    );
    assert!(
        saw_dynamic_offer && !c.state.dynamic_offers.is_empty(),
        "AI surplus must be listed as dynamic offers"
    );
    // Produced surplus appears on the other country's market with the AI offer name key.
    let offer = c
        .state
        .dynamic_offers
        .values()
        .find(|o| o.seller == "RUS")
        .cloned()
        .expect("RUS lists a surplus offer");
    assert_eq!(offer.name_key, "market.ai_offer");
    let offered_model =
        redline_campaign::design::resolve_equipment(&c.state, &c.defs, &offer.model)
            .expect("dynamic or base offered model resolves");
    assert!(
        offer.unit_price_cents > offered_model.cost_cents,
        "surplus priced at a margin"
    );
    let view = redline_campaign::market::offer_view(&c.state, &c.defs, "USA");
    let listed = view
        .iter()
        .find(|o| o["id"] == offer.id.as_str())
        .expect("offer visible to the other country");
    assert!(listed["sellable"].as_i64().unwrap() >= 1);
    // The buyer purchases one unit through the ordinary market command path.
    let buyer_budget = budget(&c, "USA");
    let model = offer.model.clone();
    let price = offer.unit_price_cents;
    let now = c.state.last_tick;
    let cid = dispatch_value(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "USA", "offer": offer.id, "qty": 1 }),
        now,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    tick_day(&mut c, 7, &ai);
    let k = c.state.contracts.get(&cid).unwrap();
    assert_eq!(
        k.status, "completed",
        "dynamic offer contract delivers on schedule"
    );
    assert_eq!(k.seller_received_cents, price);
    assert_eq!(k.unit_price_cents, price);
    // Budget: paid the offer price; any other AI activity over the 6 days only lowers it further.
    assert!(budget(&c, "USA") <= buyer_budget - price + c.state.ledger["USA"].income_per_day * 7);
    assert_eq!(k.paid_cents, price);
    assert_eq!(k.refunded_cents, 0);
    let buyer_holds = c.state.ledger["USA"]
        .stockpile
        .get(&model)
        .copied()
        .unwrap_or(0)
        >= 1
        || c.state.ledger["USA"].formations.values().any(|f| {
            f.equipment
                .values()
                .any(|m| m.get(&model).copied().unwrap_or(0) > 0)
        });
    // The receiving AI may immediately relist the surplus and sell it on to another AI country
    // (RUS is short of helicopters), which is the AI-to-AI trade loop working through the market.
    let resold = c.state.contracts.values().any(|k| {
        k.seller_tag == "USA"
            && k.buyer_tag == "RUS"
            && k.model_id == model
            && k.id != cid
            && k.status != "cancelled"
            && k.status != "interrupted"
    });
    assert!(
        buyer_holds || resold,
        "delivered unit reaches the buyer or is resold by its AI through a dynamic offer"
    );
    // Determinism: a second identical 150-day AI run matches the first one state-for-state.
    let run = || {
        let mut c2 = new_campaign(21);
        let ai2 = all_tags(&c2);
        let f2 = facts(&c2);
        for _ in 0..5 {
            let from = c2.state.last_tick;
            advance_days(&mut c2.state, &c2.defs, from, from + 30, &f2, &ai2);
        }
        c2.state_json()
    };
    assert_eq!(run(), run());
}

/// Issue #11: mission effects observable in state — infiltration (persistent network + mole),
/// passive collection (two-domain archive), sabotage (stockpile + production efficiency),
/// propaganda (readiness penalty + pending engine stability shock), foreign infiltration and
/// counterintelligence mole detection, plus archive retention with reliability decay.
#[test]
fn intel_depth_missions_effects_archive_and_foreign_ops() {
    let mut c = new_campaign(29);
    let ai = no_ai();
    let usa_aid = c.state.ledger["USA"].agency_id.clone().unwrap();
    let rus_aid = c.state.ledger["RUS"].agency_id.clone().unwrap();
    {
        let a = c.state.intel.get_mut(&usa_aid).unwrap();
        a.funding_level = 3;
        a.security = 10_000;
        a.networks.insert("RUS".into(), 60);
    }
    let usa_agent = dispatch_value(
        &mut c.state,
        &c.defs,
        "recruit_agent",
        &json!({ "tag": "USA" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.state.intel.get_mut(&usa_aid).unwrap().agents[0].skill = 3;

    // Infiltration: persistent network gain + one placed mole.
    run_mission_success(
        &mut c,
        &ai,
        "USA",
        "mission.infiltration",
        &usa_agent,
        Some("RUS"),
    );
    {
        let a = c.state.intel[&usa_aid].clone();
        assert!(
            a.networks["RUS"] > 60,
            "infiltration raises network: {:?}",
            a.networks
        );
        assert_eq!(a.moles.get("RUS").copied(), Some(1));
    }

    // Passive collection: two reports (economy + military) in the archive.
    let reports_before = c.state.intel[&usa_aid].reports.len();
    run_mission_success(
        &mut c,
        &ai,
        "USA",
        "mission.collection.passive",
        &usa_agent,
        Some("RUS"),
    );
    let reports_after = c.state.intel[&usa_aid].reports.len();
    assert_eq!(reports_after, reports_before + 2);
    let archived_id = c.state.intel[&usa_aid].reports[reports_before].id.clone();
    let new_domains: Vec<&str> = c.state.intel[&usa_aid].reports[reports_before..]
        .iter()
        .map(|r| r.domain.as_str())
        .collect();
    assert!(new_domains.contains(&"economy") && new_domains.contains(&"military"));

    // Sabotage: target stockpile shrinks and active line efficiency drops by 30 points.
    let rus_design = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_design",
        &json!({
            "tag": "RUS", "designer": "designer.rus.uvz", "platform": "platform.t90",
            "modules": {}, "label": "Sabotage Target",
        }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let rus_line = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_production",
        &json!({ "tag": "RUS", "design": rus_design, "rate": 1 }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    {
        let l = c.state.lines.get_mut(&rus_line).unwrap();
        l.started_tick = 10_000;
        l.efficiency_bps = 10_000;
    }
    let stock_before: i64 = c.state.ledger["RUS"].stockpile.values().sum();
    run_mission_success(
        &mut c,
        &ai,
        "USA",
        "mission.sabotage",
        &usa_agent,
        Some("RUS"),
    );
    let stock_after: i64 = c.state.ledger["RUS"].stockpile.values().sum();
    assert!(
        stock_after < stock_before,
        "sabotage damages reserve stockpile"
    );
    assert_eq!(c.state.lines[&rus_line].efficiency_bps, 7_000);

    // Propaganda: temporary readiness penalty on the target + pending stability shock.
    run_mission_success(
        &mut c,
        &ai,
        "USA",
        "mission.propaganda",
        &usa_agent,
        Some("RUS"),
    );
    assert!(
        c.state.ledger["RUS"]
            .modifiers
            .iter()
            .any(|m| m.key == "readiness_bonus" && m.value < 0 && m.until_tick > c.state.last_tick)
    );
    assert!(
        c.state
            .pending_world_effects
            .iter()
            .any(|e| e.tag == "RUS" && e.stability_delta_bps < 0)
    );
    let p = campaign_projection(&c, None);
    let r_row = p["intel"][&usa_aid]["reports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == archived_id.as_str())
        .expect("archive keeps the earlier report");
    assert!(r_row["ageDays"].as_i64().unwrap() > 0);
    assert!(r_row["reliability"].as_i64().unwrap() < r_row["confidence"].as_i64().unwrap());
    assert_eq!(p["intel"][&usa_aid]["moles"]["RUS"], 1);

    // Foreign agency (RUS) infiltrates the player (USA) and places a mole; a USA sweep removes it.
    {
        let a = c.state.intel.get_mut(&rus_aid).unwrap();
        a.funding_level = 3;
        a.security = 10_000;
        a.networks.insert("USA".into(), 60);
    }
    let now_tick = c.state.last_tick;
    let rus_agent = dispatch_value(
        &mut c.state,
        &c.defs,
        "recruit_agent",
        &json!({ "tag": "RUS" }),
        now_tick,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.state.intel.get_mut(&rus_aid).unwrap().agents[0].skill = 3;
    run_mission_success(
        &mut c,
        &ai,
        "RUS",
        "mission.infiltration",
        &rus_agent,
        Some("USA"),
    );
    assert_eq!(c.state.intel[&rus_aid].moles.get("USA").copied(), Some(1));
    run_mission_success(
        &mut c,
        &ai,
        "USA",
        "mission.counterintel.sweep",
        &usa_agent,
        None,
    );
    assert_eq!(
        c.state.intel[&rus_aid]
            .moles
            .get("USA")
            .copied()
            .unwrap_or(0),
        0,
        "counterintelligence sweep exposes and removes a foreign mole"
    );
}

/// Issue #11: agency upgrades cost budget and campaign days; compromised agents can be turned
/// into double agents with lower exposure and higher success.
#[test]
fn intel_depth_upgrade_agency_and_turn_double_agent() {
    let mut c = new_campaign(31);
    let ai = no_ai();
    let usa_aid = c.state.ledger["USA"].agency_id.clone().unwrap();
    let initial_security = c.state.intel[&usa_aid].security;
    let budget0 = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "upgrade_agency",
        &json!({ "tag": "USA" }),
        0,
    )
    .unwrap();
    assert_eq!(
        c.state.intel[&usa_aid].upgrade_ends_tick,
        Some(redline_campaign::intel::AGENCY_UPGRADE_DAYS[0])
    );
    assert_eq!(
        budget(&c, "USA"),
        budget0 - redline_campaign::intel::AGENCY_UPGRADE_COSTS[0]
    );
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "upgrade_agency",
        &json!({ "tag": "USA" }),
        0,
    )
    .unwrap_err();
    assert_eq!(again.code, "intel.upgrade_in_progress");
    let p0 = campaign_projection(&c, None);
    assert_eq!(p0["intel"][&usa_aid]["upgradeLevel"], 0);
    assert_eq!(
        p0["intel"][&usa_aid]["nextUpgradeCostCents"],
        redline_campaign::intel::AGENCY_UPGRADE_COSTS[0]
    );
    tick_day(&mut c, 30, &ai);
    let a = c.state.intel[&usa_aid].clone();
    assert_eq!(a.upgrade_level, 1);
    assert_eq!(a.upgrade_ends_tick, None);
    assert_eq!(a.security, initial_security + 8);
    let p1 = campaign_projection(&c, None);
    assert_eq!(p1["intel"][&usa_aid]["upgradeLevel"], 1);
    assert_eq!(p1["intel"][&usa_aid]["upgradeBonusBps"], 400);
    assert_eq!(
        p1["intel"][&usa_aid]["nextUpgradeCostCents"],
        redline_campaign::intel::AGENCY_UPGRADE_COSTS[1]
    );

    // Turn a compromised agent into a double agent (budget cost, lower exposure).
    let tick = c.state.last_tick;
    let agent_id = dispatch_value(
        &mut c.state,
        &c.defs,
        "recruit_agent",
        &json!({ "tag": "USA" }),
        tick,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    {
        let a = c.state.intel.get_mut(&usa_aid).unwrap();
        let agent = a.agents.iter_mut().find(|x| x.id == agent_id).unwrap();
        agent.status = "compromised".into();
        agent.skill = 3;
        a.security = 10_000;
        a.networks.insert("RUS".into(), 50);
    }
    let not_bad = dispatch_value(
        &mut c.state,
        &c.defs,
        "turn_double_agent",
        &json!({ "tag": "USA", "agent": "agent.missing" }),
        tick,
    )
    .unwrap_err();
    assert_eq!(not_bad.code, "intel.unknown_agent");
    let budget_before = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "turn_double_agent",
        &json!({ "tag": "USA", "agent": agent_id }),
        tick,
    )
    .unwrap();
    let agent = c.state.intel[&usa_aid]
        .agents
        .iter()
        .find(|x| x.id == agent_id)
        .unwrap();
    assert_eq!(agent.status, "idle");
    assert!(agent.double_agent);
    assert_eq!(
        budget(&c, "USA"),
        budget_before - redline_campaign::intel::DOUBLE_AGENT_COST_CENTS
    );
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "turn_double_agent",
        &json!({ "tag": "USA", "agent": agent_id }),
        tick,
    )
    .unwrap_err();
    assert_eq!(again.code, "intel.not_compromised");

    // A double agent's next mission has reduced exposure and is projected with doubleAgent=true.
    let task = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_mission",
        &json!({
            "tag": "USA", "mission": "mission.network.build",
            "agent": agent_id, "target": "RUS"
        }),
        tick,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let target_security = c.state.ledger["RUS"]
        .agency_id
        .as_ref()
        .and_then(|id| c.state.intel.get(id))
        .map(|a| a.security)
        .unwrap_or(0);
    let base_exposure = 1_000 + target_security / 2;
    let expected = redline_campaign::state::apply_bps(
        base_exposure,
        redline_campaign::intel::DOUBLE_AGENT_EXPOSURE_BPS,
    );
    let mission = c.state.intel[&usa_aid]
        .missions
        .iter()
        .find(|m| m.id == task)
        .unwrap();
    assert_eq!(mission.exposure_bps, expected);
    let p2 = campaign_projection(&c, None);
    assert_eq!(p2["intel"][&usa_aid]["agents"][0]["doubleAgent"], true);

    // Max-level and insufficient-budget guards.
    c.state.intel.get_mut(&usa_aid).unwrap().upgrade_level =
        redline_campaign::intel::AGENCY_MAX_UPGRADE;
    let max = dispatch_value(
        &mut c.state,
        &c.defs,
        "upgrade_agency",
        &json!({ "tag": "USA" }),
        tick,
    )
    .unwrap_err();
    assert_eq!(max.code, "intel.upgrade_max");
    c.state.intel.get_mut(&usa_aid).unwrap().upgrade_level = 1;
    c.state.ledger.get_mut("USA").unwrap().budget_cents = 0;
    let broke = dispatch_value(
        &mut c.state,
        &c.defs,
        "upgrade_agency",
        &json!({ "tag": "USA" }),
        tick,
    )
    .unwrap_err();
    assert_eq!(broke.code, "budget.insufficient");
}

/// Roadmap #25: when a technology unlocks better modules for an existing AI design, the AI
/// creates a new revision, retires the old one (produced models stay in service) and switches
/// production to the upgraded revision.
#[test]
fn ai_upgrades_designs_when_technologies_unlock() {
    let mut c = new_campaign(33);
    let ai = all_tags(&c);
    let wf = facts(&c);
    let mut first_rev1: Option<String> = None;
    let mut saw_upgrade = false;
    for _ in 0..6 {
        let from = c.state.last_tick;
        advance_days(&mut c.state, &c.defs, from, from + 25, &wf, &ai);
        if first_rev1.is_none() {
            first_rev1 = c
                .state
                .designs
                .values()
                .find(|d| d.tag == "RUS" && d.rev == 1)
                .map(|d| d.id.clone());
        }
        if c.state
            .designs
            .values()
            .any(|d| d.tag == "RUS" && d.rev >= 2)
        {
            saw_upgrade = true;
            break;
        }
    }
    assert!(
        saw_upgrade,
        "RUS AI must upgrade after tech unlock: {:?}",
        c.state
            .designs
            .values()
            .map(|d| (
                d.tag.clone(),
                d.label.clone(),
                d.rev,
                d.status.clone(),
                d.produced
            ))
            .collect::<Vec<_>>()
    );
    let r1_id = first_rev1.expect("RUS rev 1 exists");
    let old = c.state.designs[&r1_id].clone();
    let new = c
        .state
        .designs
        .values()
        .filter(|d| d.tag == "RUS")
        .max_by_key(|d| d.rev)
        .cloned()
        .unwrap();
    assert_eq!(new.rev, 2);
    assert_eq!(old.status, "retired", "superseded revision is retired");
    assert_eq!(new.base_design_id.as_deref(), Some(old.id.as_str()));
    assert_ne!(new.modules, old.modules);
    assert!(
        new.modules
            .values()
            .any(|m| m == "module.heli.sensors.longbow")
            || new
                .modules
                .values()
                .any(|m| m == "module.heli.weapons.hellfire_ii"),
        "new unlocked modules fitted: {:?}",
        new.modules
    );
    assert!(new.stats.cost_cents >= old.stats.cost_cents);
    // Production switches to the new revision while the old produced models remain recorded.
    let from = c.state.last_tick;
    advance_days(&mut c.state, &c.defs, from, from + 45, &wf, &ai);
    let old2 = c.state.designs[&r1_id].clone();
    let new2 = c
        .state
        .designs
        .values()
        .filter(|d| d.tag == "RUS")
        .max_by_key(|d| d.rev)
        .cloned()
        .unwrap();
    assert!(
        old2.produced >= 1 && old2.status == "retired",
        "old revision keeps its produced models"
    );
    assert!(
        new2.produced >= 1 && new2.status == "production",
        "upgraded revision enters production"
    );
    let has_active_new_line = c
        .state
        .lines
        .values()
        .any(|l| l.design_id == new2.id && l.active);
    let has_active_old_line = c
        .state
        .lines
        .values()
        .any(|l| l.design_id == r1_id && l.active);
    assert!(
        has_active_new_line && !has_active_old_line,
        "production line moved to the upgraded design"
    );
    // Determinism across an identical 195-day AI-only run.
    let run = || {
        let mut c2 = new_campaign(33);
        let ai2 = all_tags(&c2);
        let f2 = facts(&c2);
        for _ in 0..6 {
            let f = c2.state.last_tick;
            advance_days(&mut c2.state, &c2.defs, f, f + 25, &f2, &ai2);
        }
        c2.state_json()
    };
    assert_eq!(run(), run());
}

/// Editing the data pack (as YAML would be edited) changes results with no Rust change.
#[test]
fn editing_pack_data_changes_the_game_without_code_changes() {
    let mut pack: Value = serde_json::from_str(PACK).unwrap();
    let files = pack["files"].as_array_mut().unwrap();
    // 1 · raise the BMP-3 offer price by 100M cents in markets/offers.yaml
    for f in files.iter_mut() {
        if f["entry"] == "markets/offers.yaml" {
            for o in f["data"]["offers"].as_array_mut().unwrap() {
                if o["id"] == "offer.rus.bmp3_surplus" {
                    o["unit_price_cents"] = json!(365_000_000);
                }
            }
        }
        // 2 · change the synthetic unit type to require 31 vehicles instead of 30 in templates/unit_types.yaml
        if f["entry"] == "templates/unit_types.yaml" {
            for u in f["data"]["unit_types"].as_array_mut().unwrap() {
                if u["id"] == "unit.synthetic_ifv_company" {
                    u["equipment"][0]["count"] = json!(31);
                }
            }
        }
    }
    let edited = serde_json::to_string(&pack).unwrap();
    let mut c = Campaign::from_pack_json(&edited, 1, 0).expect("edited pack must validate");
    let fid = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let cid = dispatch_value(&mut c.state, &c.defs, "sign_contract", &json!({ "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 10, "destination": fid, "schedule": [ { "qty": 10, "afterDays": 1 } ] }), 0).unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(c.state.contracts[&cid].unit_price_cents, 365_000_000);
    assert_eq!(c.state.contracts[&cid].total_cents, 3_650_000_000);
    let req = redline_campaign::force::formation_required(
        &c.state,
        &c.defs,
        &c.state.ledger["USA"].formations[&fid],
    );
    assert_eq!(
        req["equipment.ifv"], 31,
        "edited unit type requirement flows into the game"
    );
    // And the pristine pack rejects impossible data (e.g. negative inventory).
    let mut broken: Value = serde_json::from_str(PACK).unwrap();
    for f in broken["files"].as_array_mut().unwrap() {
        if f["entry"] == "countries/RUS.yaml" {
            f["data"]["inventory"]["stockpile"]["equipment.bmp3"] = json!(-4);
        }
    }
    let errs = Definitions::from_pack_json(&broken.to_string()).unwrap_err();
    assert!(
        errs.iter().any(|e| e.contains("non-negative")),
        "negative inventory must be rejected: {errs:?}"
    );
}

/// Events and decisions: dated window, once-only resolution, modifier effects and cooldowns.
#[test]
fn events_and_decisions_apply_once_and_respect_cooldowns() {
    let mut c = new_campaign(9);
    let ai = no_ai();
    // Before 1 Feb 2000 the budget review is not yet eligible.
    tick_day(&mut c, 20, &ai);
    assert!(c.state.events_resolved.is_empty());
    tick_day(&mut c, 12, &ai); // tick 32 -> 2000-02-02
    let eligible =
        redline_campaign::events::eligible_events(&c.state, &c.defs, "USA", c.state.last_tick);
    assert!(eligible.contains(&"event.2000.budget_review".to_string()));
    let f = "formation.usa.4th_mech";
    let now = c.state.last_tick;
    let r_before = formation_readiness(&c.state, &c.defs, "USA", f, now);
    let b0 = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_event",
        &json!({ "tag": "USA", "event": "event.2000.budget_review", "choice": "expand" }),
        now,
    )
    .unwrap();
    assert_eq!(budget(&c, "USA"), b0 - 2_000_000_000);
    let r_after = formation_readiness(&c.state, &c.defs, "USA", f, now);
    assert_eq!(r_after.modifier_bonus, r_before.modifier_bonus + 4);
    assert_eq!(r_after.readiness, r_before.readiness + 4);
    // Once resolved, it cannot fire again and no other choice can overwrite it.
    assert!(
        redline_campaign::events::eligible_events(&c.state, &c.defs, "USA", now)
            .iter()
            .all(|e| e != "event.2000.budget_review")
    );
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_event",
        &json!({ "tag": "USA", "event": "event.2000.budget_review", "choice": "defer" }),
        now,
    );
    assert_eq!(again.unwrap_err().code, "event.already_resolved");
    // The modifier expires after its 60-day window.
    let r_later = formation_readiness(&c.state, &c.defs, "USA", f, now + 61);
    assert_eq!(r_later.modifier_bonus, r_before.modifier_bonus);

    // Decisions: cost, cooldown and effect.
    let b1 = budget(&c, "USA");
    let cost = c.defs.decisions["decision.2000.mobilization_exercise"].cost_cents;
    let now = c.state.last_tick;
    dispatch_value(
        &mut c.state,
        &c.defs,
        "use_decision",
        &json!({ "tag": "USA", "decision": "decision.2000.mobilization_exercise" }),
        now,
    )
    .unwrap();
    assert_eq!(budget(&c, "USA"), b1 - cost);
    let blocked = dispatch_value(
        &mut c.state,
        &c.defs,
        "use_decision",
        &json!({ "tag": "USA", "decision": "decision.2000.mobilization_exercise" }),
        now + 10,
    );
    assert_eq!(blocked.unwrap_err().code, "decision.cooldown");
    let second = dispatch_value(
        &mut c.state,
        &c.defs,
        "use_decision",
        &json!({ "tag": "USA", "decision": "decision.2000.mobilization_exercise" }),
        now + 90,
    );
    assert!(second.is_ok(), "usable again after the cooldown");
    // Unknown ids fail cleanly.
    assert!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "use_decision",
            &json!({ "tag": "USA", "decision": "decision.nope" }),
            0
        )
        .is_err()
    );
}

/// Country-specific historical decisions and events stay scoped to their intended power.
#[test]
fn country_specific_decisions_and_events_are_scoped() {
    let mut c = new_campaign(9);
    assert_eq!(c.defs.events.len(), 27);
    assert_eq!(c.defs.decisions.len(), 15);
    let now = c.state.last_tick;
    // A US-only decision is rejected for Russia and available for the United States.
    let wrong = dispatch_value(
        &mut c.state,
        &c.defs,
        "use_decision",
        &json!({ "tag": "RUS", "decision": "decision.2000.usa_missile_defence" }),
        now,
    )
    .unwrap_err();
    assert_eq!(wrong.code, "decision.unavailable");
    let right = dispatch_value(
        &mut c.state,
        &c.defs,
        "use_decision",
        &json!({ "tag": "USA", "decision": "decision.2000.usa_missile_defence" }),
        now,
    );
    assert!(right.is_ok(), "US decision usable by USA");
    // The historical event catalogue carries the country-specific 2000 windows.
    let us_ev = &c.defs.events["event.2000.usa_election_campaign"];
    assert_eq!(us_ev.trigger.countries, vec!["USA".to_string()]);
    assert_eq!(us_ev.trigger.date_from, "2000-09-01");
    let chn_ev = &c.defs.events["event.2000.chn_wto_push"];
    assert_eq!(chn_ev.trigger.countries, vec!["CHN".to_string()]);
}

/// Approval tracks stability/war support, campaign rallies spend budget on a cooldown, and
/// term-end elections apply projected stability shocks and schedule the next four-year term.
#[test]
fn approval_rallies_and_term_end_elections_are_consequential() {
    let mut c = new_campaign(31);
    let ai = no_ai();
    let initial = c.state.politics["USA"].clone();
    assert_eq!(initial.approval_bps, 5_000);
    assert_eq!(initial.next_election_tick, 385, "2000-01-01 to 2001-01-20");
    let b0 = budget(&c, "USA");
    let rally = dispatch_value(
        &mut c.state,
        &c.defs,
        "hold_rally",
        &json!({ "tag": "USA" }),
        0,
    )
    .unwrap();
    assert_eq!(rally["approvalBps"], 5_350);
    assert_eq!(budget(&c, "USA"), b0 - 1_000_000_000);
    let cooldown = dispatch_value(
        &mut c.state,
        &c.defs,
        "hold_rally",
        &json!({ "tag": "USA" }),
        10,
    )
    .unwrap_err();
    assert_eq!(cooldown.code, "politics.rally_cooldown");

    // Incumbent re-election at term end: approval >= 5200 -> stability +400 and next term.
    let tick = c.state.last_tick;
    {
        let p = c.state.politics.get_mut("USA").unwrap();
        p.next_election_tick = tick + 1;
        p.approval_bps = 6_000;
    }
    tick_day(&mut c, 1, &ai);
    let p = &c.state.politics["USA"];
    assert_eq!(p.last_election_tick, Some(tick + 1));
    assert_eq!(p.last_election_outcome.as_deref(), Some("incumbent"));
    assert_eq!(p.last_election_approval_bps, Some(p.approval_bps));
    assert_eq!(p.next_election_tick, tick + 1 + 1_460);
    assert_eq!(p.elections.len(), 1);
    assert_eq!(p.elections[0].stability_delta_bps, 400);
    assert!(
        c.state
            .pending_world_effects
            .iter()
            .any(|e| e.tag == "USA" && e.stability_delta_bps == 400),
        "election shock queued for the engine world"
    );

    // Opposition surge: approval < 4500 -> stability -500, still scheduled four years ahead.
    let tick2 = c.state.last_tick;
    {
        let p = c.state.politics.get_mut("USA").unwrap();
        p.next_election_tick = tick2 + 1;
        p.approval_bps = 4_000;
    }
    tick_day(&mut c, 1, &ai);
    let p = &c.state.politics["USA"];
    assert_eq!(p.last_election_outcome.as_deref(), Some("opposition"));
    assert_eq!(p.next_election_tick, tick2 + 1 + 1_460);
    assert_eq!(p.elections.len(), 2);
    assert_eq!(p.elections[1].stability_delta_bps, -500);
    assert!(
        c.state
            .pending_world_effects
            .iter()
            .any(|e| e.tag == "USA" && e.stability_delta_bps == -500)
    );
    let projection = campaign_projection(&c, None);
    let politics = &projection["countries"]["USA"]["politics"];
    assert_eq!(politics["approvalBps"].as_i64(), Some(p.approval_bps));
    assert_eq!(politics["elections"].as_array().map(Vec::len), Some(2));
    assert_eq!(politics["rallyCostCents"].as_i64(), Some(1_000_000_000));
}

/// Research economy: country slots run in parallel, speed modifiers (ministers, decisions and
/// funding) accelerate progress, year gates block future techs, and unlocks gate templates and
/// equipment models.
#[test]
fn research_economy_slots_speed_years_and_explicit_unlocks() {
    let mut c = new_campaign(41);
    let ai = no_ai();
    assert_eq!(c.defs.countries["USA"].research_slots, 3);
    assert_eq!(c.defs.countries["BRA"].research_slots, 1);

    // Year gate: a 2001 tech is rejected in 2000 and accepted once its year is 2000/current.
    c.defs.techs.get_mut("tech.armor_era").unwrap().year = 2001;
    let early = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "USA", "tech": "tech.armor_era" }),
        0,
    )
    .unwrap_err();
    assert_eq!(early.code, "research.year_locked");
    c.defs.techs.get_mut("tech.armor_era").unwrap().year = 2000;

    // Two projects progress in parallel in two slots.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "USA", "tech": "tech.armor_era" }),
        0,
    )
    .unwrap();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "USA", "tech": "tech.heli_modern" }),
        0,
    )
    .unwrap();
    let p = campaign_projection(&c, None);
    assert_eq!(
        p["countries"]["USA"]["research"]["slots"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        p["countries"]["USA"]["research"]["capacity"].as_i64(),
        Some(3)
    );
    tick_day(&mut c, 5, &ai);
    let led = &c.state.ledger["USA"];
    assert!(led.research.progress["tech.armor_era"] > 0);
    assert!(led.research.progress["tech.heli_modern"] > 0);

    // Decision/event research_pct modifiers increase speed.
    let base_speed =
        redline_campaign::intel::research_speed_bps(&c.state, &c.defs, "USA", c.state.last_tick);
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .modifiers
        .push(redline_campaign::state::ModifierRec {
            key: "research_pct".into(),
            value: 20,
            until_tick: 100,
        });
    let boosted_speed =
        redline_campaign::intel::research_speed_bps(&c.state, &c.defs, "USA", c.state.last_tick);
    assert_eq!(boosted_speed, base_speed + 2_000);
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .modifiers
        .retain(|m| m.key != "research_pct");

    // Funding levels: low slows; boosted costs budget per day and speeds up while affordable.
    let t = c.state.last_tick;
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research_funding",
        &json!({ "tag": "USA", "level": 2 }),
        t,
    )
    .unwrap();
    assert!(
        redline_campaign::intel::research_speed_bps(&c.state, &c.defs, "USA", c.state.last_tick)
            > base_speed
    );
    let b0 = budget(&c, "USA");
    tick_day(&mut c, 1, &ai);
    let income = c.state.ledger["USA"].income_per_day;
    assert!(
        budget(&c, "USA") <= b0 + income - redline_campaign::intel::RESEARCH_BOOST_COST_CENTS,
        "boosted research charges its daily budget cost"
    );
    let t = c.state.last_tick;
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research_funding",
        &json!({ "tag": "USA", "level": 0 }),
        t,
    )
    .unwrap();
    assert!(
        redline_campaign::intel::research_speed_bps(&c.state, &c.defs, "USA", c.state.last_tick)
            < base_speed
    );
    let t = c.state.last_tick;
    let bad_level = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research_funding",
        &json!({ "tag": "USA", "level": 3 }),
        t,
    )
    .unwrap_err();
    assert_eq!(bad_level.code, "research.bad_funding_level");

    // research_progress effects apply to the first active project.
    let first = c.state.ledger["USA"].research.slots[0].clone();
    let before = c.state.ledger["USA"].research.progress[&first];
    redline_campaign::intel::add_research_progress(&mut c.state, &c.defs, "USA", 3);
    assert_eq!(c.state.ledger["USA"].research.progress[&first], before + 3);

    // A one-slot country rejects a second concurrent project.
    let t = c.state.last_tick;
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "BRA", "tech": "tech.fighter_3gen" }),
        t,
    )
    .unwrap();
    let full = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_research",
        &json!({ "tag": "BRA", "tech": "tech.heli_modern" }),
        t,
    )
    .unwrap_err();
    assert_eq!(full.code, "research.slots_full");

    // Explicit unlocks: a unit type and equipment model requiring a missing tech are rejected.
    let tmpl = redline_campaign::force::create_template(
        &mut c.state,
        &c.defs,
        Some("BRA"),
        vec![redline_campaign::defs::ComponentDef {
            r#type: "unit.fighter_squadron".into(),
            count: 1,
        }],
        redline_campaign::defs::EquipmentPolicy {
            category: "equipment.fighter".into(),
            allow_older_models: true,
        },
        None,
    )
    .unwrap_err();
    assert_eq!(tmpl.code, "template.tech_locked");
    c.state
        .ledger
        .get_mut("RUS")
        .unwrap()
        .stockpile
        .insert("equipment.eurofighter_typhoon".into(), 1);
    let eq = redline_campaign::force::assign_equipment(
        &mut c.state,
        &c.defs,
        "RUS",
        "formation.rus.air_regiment",
        "equipment.eurofighter_typhoon",
        1,
    )
    .unwrap_err();
    assert_eq!(eq.code, "equipment.tech_locked");
}

/// Issue #14: transport capacity caps concurrent contracts per seller/buyer and delays extra
/// contracts to the next free slot; offer projections expose route/capacity/risk fields.
#[test]
fn market_transport_capacity_delays_extra_contract_to_free_slot() {
    let mut c = new_campaign(14);
    let ai = no_ai();
    let f = facts(&c);
    assert_eq!(
        redline_campaign::market::transport_capacity_for(&c.state, &c.defs, "POL", Some(&f)),
        1
    );
    assert_eq!(
        redline_campaign::market::transport_capacity_for(&c.state, &c.defs, "RUS", Some(&f)),
        2
    );
    assert!(redline_campaign::market::route_distance_km("RUS", "POL") > 0);

    let id1 = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "POL", "offer": "offer.rus.bmp3_surplus", "qty": 5 }),
        0,
        Some(&f),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let id2 = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "POL", "offer": "offer.rus.bmp3_surplus", "qty": 5 }),
        0,
        Some(&f),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let first = c.state.contracts.get(&id1).unwrap().clone();
    let second = c.state.contracts.get(&id2).unwrap().clone();
    assert_eq!(first.transport_delay_days, 0);
    assert_eq!(first.shipments.len(), 1);
    let first_due = first.shipments[0].due_tick;
    assert_eq!(first_due, 5, "lead 4 + RUS-POL route 1 day");
    assert_eq!(second.transport_delay_days, first_due + 1);
    assert_eq!(second.transport_start_tick, first_due + 1);
    assert_eq!(
        second.shipments[0].due_tick,
        first_due + second.transport_delay_days
    );
    assert_eq!(
        redline_campaign::market::transport_used_at(&c.state, "POL", 0),
        1
    );
    assert_eq!(
        redline_campaign::market::transport_used_at(&c.state, "RUS", 0),
        1,
        "a delayed contract holds its slot from transport_start_tick, not at signing"
    );
    assert_eq!(
        redline_campaign::market::transport_used_at(&c.state, "RUS", first_due + 1),
        1
    );
    let offers = redline_campaign::market::offer_view(&c.state, &c.defs, "POL");
    let view = offers
        .iter()
        .find(|o| o["id"] == "offer.rus.bmp3_surplus")
        .unwrap();
    assert!(view["distanceKm"].as_i64().unwrap() > 0);
    assert_eq!(view["buyerCapacity"].as_i64(), Some(1));
    assert_eq!(view["buyerUsed"].as_i64(), Some(1));

    tick_day(&mut c, first_due, &ai);
    let first = c.state.contracts.get(&id1).unwrap();
    assert_eq!(first.status, "completed");
    assert_eq!(stock(&c, "POL", "equipment.bmp3"), 5);
    let second_pending = c.state.contracts.get(&id2).unwrap();
    assert_eq!(second_pending.status, "active");
    assert_eq!(second_pending.shipments[0].status, "pending");
    tick_day(&mut c, 6, &ai); // tick 11: second slot shipment arrives
    let second = c.state.contracts.get(&id2).unwrap();
    assert_eq!(second.status, "completed");
    assert_eq!(stock(&c, "POL", "equipment.bmp3"), 10);
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
}

/// Issue #14: convoy risk is deterministic from seed/tick/contract/shipment; an insured lost
/// shipment refunds its value through the interruption accounting, is not returned to the
/// seller's stock, and leaves the remaining shipment on schedule. Uninsured losses are not
/// refunded.
#[test]
fn market_convoy_loss_settlement_and_deterministic_roll() {
    use redline_campaign::market::{climate_from_facts, convoy_risk_bps, insurance_premium_cents};
    use redline_campaign::state::roll_text;

    let make_facts = |c: &Campaign| {
        let mut wf = facts(c);
        wf.at_war = vec![("RUS".into(), "POL".into()), ("USA".into(), "DEU".into())];
        wf.sanctioned = vec![("CHN".into(), "RUS".into())];
        wf.tension_bps.insert("RUS".into(), 10_000);
        wf.tension_bps.insert("USA".into(), 10_000);
        wf.world_tension_bps = 10_000;
        wf
    };
    let mut chosen = None;
    for seed in 1..=500u64 {
        let roll0 = roll_text(&format!("convoy:{seed}:contract.1:0"), 2);
        let roll1 = roll_text(&format!("convoy:{seed}:contract.1:1"), 6);
        if roll0 < 1_800 && roll1 >= 1_800 {
            chosen = Some(seed);
            break;
        }
    }
    let seed = chosen.expect("a deterministic seed loses shipment 0 and delivers shipment 1");
    let run = || -> (String, Value) {
        let mut c = new_campaign(seed);
        let wf = make_facts(&c);
        let climate = climate_from_facts(&c.defs, &wf);
        let risk = convoy_risk_bps(&climate, "RUS", "USA");
        assert_eq!(risk, 1_800);
        let price = c.defs.offers["offer.rus.bmp3_surplus"].unit_price_cents;
        let total = 10 * price;
        let premium = insurance_premium_cents(total, risk);
        let id = dispatch_value_with_facts(
            &mut c.state,
            &c.defs,
            "sign_contract",
            &json!({
                "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 10,
                "schedule": [
                    { "qty": 5, "afterDays": 2 },
                    { "qty": 5, "afterDays": 6 }
                ]
            }),
            0,
            Some(&wf),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let k0 = c.state.contracts.get(&id).unwrap().clone();
        assert_eq!(k0.risk_bps, risk);
        assert!(k0.insured);
        assert_eq!(k0.insurance_cents, premium);
        assert_eq!(k0.paid_cents, total + premium);
        assert_eq!(k0.transport_delay_days, 0);
        assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);

        let from = c.state.last_tick;
        advance_days(&mut c.state, &c.defs, from, 2, &wf, &no_ai());
        let k1 = c.state.contracts.get(&id).unwrap().clone();
        assert_eq!(k1.status, "active");
        assert_eq!(k1.shipments[0].status, "lost");
        assert_eq!(k1.shipments[1].status, "pending");
        assert_eq!(k1.lost_qty, 5);
        assert_eq!(k1.lost_value_cents, 5 * price);
        assert_eq!(k1.refunded_cents, 5 * price);
        assert_eq!(k1.reserved_qty, 5);
        assert_eq!(
            stock(&c, "RUS", "equipment.bmp3"),
            5,
            "intercepted goods are not returned to the seller"
        );
        assert_eq!(stock(&c, "USA", "equipment.bmp3"), 0);

        let from = c.state.last_tick;
        advance_days(&mut c.state, &c.defs, from, 6, &wf, &no_ai());
        let k2 = c.state.contracts.get(&id).unwrap().clone();
        assert_eq!(k2.shipments[1].status, "delivered");
        assert_eq!(k2.status, "interrupted");
        assert_eq!(k2.reserved_qty, 0);
        assert_eq!(k2.seller_received_cents, 5 * price);
        assert_eq!(k2.refunded_cents, 5 * price);
        assert_eq!(k2.paid_cents - k2.refunded_cents, 5 * price + premium);
        assert_eq!(stock(&c, "USA", "equipment.bmp3"), 5);
        assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 5);
        (c.state_json(), c.projection_value(None))
    };
    let (json_a, proj_a) = run();
    let (json_b, proj_b) = run();
    assert_eq!(json_a, json_b, "convoy rolls must replay byte-identically");
    assert_eq!(proj_a, proj_b);

    // Uninsured loss: zero premium, no refund, goods still removed from the seller reserve.
    let mut pure_loss = None;
    for seed in 1..=500u64 {
        if roll_text(&format!("convoy:{seed}:contract.1:0"), 1) < 1_800 {
            pure_loss = Some(seed);
            break;
        }
    }
    let seed = pure_loss.expect("a deterministic seed loses a day-1 shipment");
    let mut c = new_campaign(seed);
    let wf = make_facts(&c);
    let price = c.defs.offers["offer.rus.bmp3_surplus"].unit_price_cents;
    let id = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 1,
            "insured": false,
            "schedule": [ { "qty": 1, "afterDays": 1 } ]
        }),
        0,
        Some(&wf),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let k0 = c.state.contracts.get(&id).unwrap().clone();
    assert!(!k0.insured);
    assert_eq!(k0.insurance_cents, 0);
    assert_eq!(k0.paid_cents, price);
    advance_days(&mut c.state, &c.defs, 0, 1, &wf, &no_ai());
    let k1 = c.state.contracts.get(&id).unwrap().clone();
    assert_eq!(k1.shipments[0].status, "lost");
    assert_eq!(k1.status, "interrupted");
    assert_eq!(k1.lost_qty, 1);
    assert_eq!(k1.refunded_cents, 0);
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 14);
}

/// Issue #14: war and engine arms sanctions block new contracts and interrupt active ones;
/// the projected offer reflects embargo/war state and route risk.
#[test]
fn market_war_and_sanctions_block_and_interrupt_contracts() {
    let mut c = new_campaign(17);
    let ai = no_ai();
    let wf_peace = facts(&c);
    let price = c.defs.offers["offer.rus.bmp3_surplus"].unit_price_cents;
    let id = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({
            "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 2,
            "schedule": [ { "qty": 2, "afterDays": 2 } ]
        }),
        0,
        Some(&wf_peace),
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut wf = wf_peace.clone();
    wf.at_war = vec![("RUS".into(), "USA".into())];
    advance_days(&mut c.state, &c.defs, 0, 1, &wf, &ai);
    let k = c.state.contracts.get(&id).unwrap().clone();
    assert_eq!(k.status, "interrupted");
    assert_eq!(k.refunded_cents, 2 * price);
    assert_eq!(stock(&c, "RUS", "equipment.bmp3"), 15);
    let war_err = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 1 }),
        1,
        Some(&wf),
    )
    .unwrap_err();
    assert_eq!(war_err.code, "contract.at_war");

    // Engine arms-sanction pair blocks new contracts and projects embargoed/risk fields.
    wf.at_war.clear();
    wf.sanctioned = vec![("RUS".into(), "USA".into())];
    advance_days(&mut c.state, &c.defs, 1, 2, &wf, &ai);
    let offers = redline_campaign::market::offer_view(&c.state, &c.defs, "USA");
    let view = offers
        .iter()
        .find(|o| o["id"] == "offer.rus.bmp3_surplus")
        .unwrap();
    assert_eq!(view["embargoed"], true);
    let sanction_err = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "sign_contract",
        &json!({ "buyer": "USA", "offer": "offer.rus.bmp3_surplus", "qty": 1 }),
        2,
        Some(&wf),
    )
    .unwrap_err();
    assert_eq!(sanction_err.code, "contract.embargoed");
}

/// Issue #15: national paths enforce tech/flag/budget/date prerequisites, sequential/branching
/// steps, once-only completion effects and dispatch triggering through path flags.
#[test]
fn national_path_prerequisites_branching_once_only_and_dispatch_flags() {
    use redline_campaign::events::eligible_events;
    let mut c = new_campaign(15);
    let ai = no_ai();
    assert_eq!(c.defs.paths.len(), 24);
    for tag in redline_campaign::mapforces::PLAYABLE_TAGS {
        let count = c.defs.paths.values().filter(|p| p.country == tag).count();
        assert_eq!(count, 2, "{tag} must have two national paths");
    }
    let p1 = "path.usa.force_transformation";
    let p2 = "path.usa.technological_edge";
    assert!(
        !eligible_events(&c.state, &c.defs, "USA", 0)
            .contains(&"event.2000.usa.path_dividend".to_string()),
        "path-flag dispatch must not be eligible before its flag is unlocked"
    );
    let b0 = budget(&c, "USA");
    let started = dispatch_value(
        &mut c.state,
        &c.defs,
        "start_path",
        &json!({ "tag": "USA", "path": p1 }),
        0,
    )
    .unwrap();
    assert_eq!(started["step"], format!("{p1}.prepare"));
    assert_eq!(budget(&c, "USA"), b0 - 500_000_000);
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "start_path",
            &json!({ "tag": "USA", "path": p1 }),
            0
        )
        .unwrap_err()
        .code,
        "path.already_started"
    );
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "start_path",
            &json!({ "tag": "USA", "path": p2 }),
            0
        )
        .unwrap_err()
        .code,
        "path.active"
    );
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "start_path",
            &json!({ "tag": "RUS", "path": p1 }),
            0
        )
        .unwrap_err()
        .code,
        "path.wrong_country"
    );
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
            1
        )
        .unwrap_err()
        .code,
        "path.step_active"
    );

    tick_day(&mut c, 5, &ai);
    let ledger = &c.state.ledger["USA"];
    assert!(ledger.flags.iter().any(|f| f == "path_reform_ready"));
    assert_eq!(
        ledger
            .modifiers
            .iter()
            .filter(|m| m.key == "research_pct" && m.value == 2)
            .count(),
        1
    );
    let progress = &c.state.paths[p1];
    assert!(progress.current_step.is_none());
    assert_eq!(progress.completed_steps, vec![format!("{p1}.prepare")]);
    assert!(progress.completed_tick.is_none());
    assert!(
        eligible_events(&c.state, &c.defs, "USA", 5)
            .contains(&"event.2000.usa.path_dividend".to_string()),
        "dispatch with flags_required becomes eligible after the path step sets its flag"
    );
    // Resolve the flag-gated dispatch once; its flag prevents it from becoming eligible again.
    let resolved = dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_event",
        &json!({ "tag": "USA", "event": "event.2000.usa.path_dividend", "choice": "decline" }),
        5,
    );
    assert!(
        resolved.is_ok(),
        "path-unlocked dispatch resolves: {resolved:?}"
    );
    assert!(
        c.state.ledger["USA"]
            .flags
            .iter()
            .any(|f| f == "path_dividend_done")
    );
    assert!(
        !eligible_events(&c.state, &c.defs, "USA", 5)
            .contains(&"event.2000.usa.path_dividend".to_string())
    );

    // Invalid branch rejection.
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.bogus") }),
            5
        )
        .unwrap_err()
        .code,
        "path.invalid_branch"
    );
    // Technology prerequisite.
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .techs
        .retain(|t| t != "tech.armor_3gen");
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
            5
        )
        .unwrap_err()
        .code,
        "path.tech_missing"
    );
    c.state
        .ledger
        .get_mut("USA")
        .unwrap()
        .techs
        .push("tech.armor_3gen".into());
    // Budget prerequisite.
    let saved_budget = budget(&c, "USA");
    c.state.ledger.get_mut("USA").unwrap().budget_cents = 500_000_000;
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
            5
        )
        .unwrap_err()
        .code,
        "budget.insufficient"
    );
    c.state.ledger.get_mut("USA").unwrap().budget_cents = saved_budget;
    // Date prerequisite.
    let old_from = c
        .defs
        .paths
        .get_mut(p1)
        .unwrap()
        .steps
        .iter_mut()
        .find(|s| s.id.ends_with(".deliver"))
        .unwrap()
        .prerequisites
        .available_from
        .clone();
    c.defs
        .paths
        .get_mut(p1)
        .unwrap()
        .steps
        .iter_mut()
        .find(|s| s.id.ends_with(".deliver"))
        .unwrap()
        .prerequisites
        .available_from = Some("2000-02-01".into());
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
            5
        )
        .unwrap_err()
        .code,
        "path.not_available"
    );
    c.defs
        .paths
        .get_mut(p1)
        .unwrap()
        .steps
        .iter_mut()
        .find(|s| s.id.ends_with(".deliver"))
        .unwrap()
        .prerequisites
        .available_from = old_from;

    let b1 = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "choose_path_step",
        &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
        5,
    )
    .unwrap();
    assert_eq!(budget(&c, "USA"), b1 - 750_000_000);
    tick_day(&mut c, 5, &ai);
    let ledger = &c.state.ledger["USA"];
    assert!(ledger.flags.iter().any(|f| f == "path_reform_complete"));
    assert_eq!(c.state.paths[p1].completed_tick, Some(10));
    assert_eq!(
        ledger
            .modifiers
            .iter()
            .filter(|m| m.key == "construction_pct" && m.value == 3)
            .count(),
        1
    );
    // Once-only effects: advancing more days never re-applies completion effects.
    tick_day(&mut c, 10, &ai);
    let ledger = &c.state.ledger["USA"];
    assert_eq!(
        ledger
            .modifiers
            .iter()
            .filter(|m| m.key == "construction_pct" && m.value == 3)
            .count(),
        1,
        "completed step effects apply exactly once"
    );
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p1, "step": format!("{p1}.deliver") }),
            20
        )
        .unwrap_err()
        .code,
        "path.completed"
    );
    assert_eq!(
        dispatch_value(
            &mut c.state,
            &c.defs,
            "start_path",
            &json!({ "tag": "USA", "path": p1 }),
            20
        )
        .unwrap_err()
        .code,
        "path.completed"
    );

    // Branch gating: before path 1 completion the alt-history branch is locked; standard works.
    let mut c2 = new_campaign(16);
    dispatch_value(
        &mut c2.state,
        &c2.defs,
        "start_path",
        &json!({ "tag": "USA", "path": p2 }),
        0,
    )
    .unwrap();
    tick_day(&mut c2, 5, &no_ai());
    let projection = c2.projection_value(None);
    let paths = projection["countries"]["USA"]["paths"]
        .as_array()
        .expect("paths projected");
    let path2_view = paths.iter().find(|p| p["id"] == p2).unwrap();
    assert_eq!(path2_view["status"], "awaiting");
    let alt = path2_view["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"].as_str().unwrap().ends_with(".alternative"))
        .unwrap();
    assert_eq!(alt["blocked"], "path.flag_missing");
    assert_eq!(
        dispatch_value(
            &mut c2.state,
            &c2.defs,
            "choose_path_step",
            &json!({ "tag": "USA", "path": p2, "step": format!("{p2}.alternative") }),
            5
        )
        .unwrap_err()
        .code,
        "path.flag_missing"
    );
    dispatch_value(
        &mut c2.state,
        &c2.defs,
        "choose_path_step",
        &json!({ "tag": "USA", "path": p2, "step": format!("{p2}.standard") }),
        5,
    )
    .unwrap();
    tick_day(&mut c2, 6, &no_ai());
    assert_eq!(c2.state.paths[p2].completed_tick, Some(11));
    assert!(
        c2.state.ledger["USA"]
            .flags
            .iter()
            .any(|f| f == "path_security_normal")
    );
    assert!(
        !c2.state.ledger["USA"]
            .flags
            .iter()
            .any(|f| f == "path_alt_course")
    );

    // In the first campaign path 1 is complete, so the alt-history branch is unlocked and chosen.
    let b2 = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "start_path",
        &json!({ "tag": "USA", "path": p2 }),
        20,
    )
    .unwrap();
    assert_eq!(
        budget(&c, "USA"),
        b2 - 500_000_000,
        "path start pays its step cost"
    );
    tick_day(&mut c, 5, &ai);
    assert_eq!(c.state.paths[p2].current_step, None);
    let start_tick = c.state.last_tick;
    let alt_budget = budget(&c, "USA");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "choose_path_step",
        &json!({ "tag": "USA", "path": p2, "step": format!("{p2}.alternative") }),
        start_tick,
    )
    .unwrap();
    assert_eq!(
        budget(&c, "USA"),
        alt_budget - 900_000_000,
        "chosen branch step pays its cost"
    );
    tick_day(&mut c, 6, &ai);
    assert_eq!(c.state.paths[p2].completed_tick, Some(start_tick + 6));
    assert!(
        c.state.ledger["USA"]
            .flags
            .iter()
            .any(|f| f == "path_alt_course")
    );
    // Save/restore over the additive paths state (no state version bump).
    let state_json = c.state_json();
    let restored = Campaign::from_snapshot(PACK, &state_json).expect("paths snapshot restores");
    assert_eq!(restored.projection_value(None), c.projection_value(None));
}

/// Issue #15: AI countries follow weighted paths deterministically, preferring higher-weight
/// paths and the higher-weight alt branch once unlocked.
#[test]
fn ai_follows_weighted_paths_deterministically() {
    let run = || {
        let mut c = new_campaign(21);
        let ai = all_tags(&c);
        tick_day(&mut c, 30, &ai);
        (c.state_json(), c.projection_value(None))
    };
    let (json_a, proj_a) = run();
    let (json_b, proj_b) = run();
    assert_eq!(
        json_a, json_b,
        "AI path decisions must replay deterministically"
    );
    assert_eq!(proj_a, proj_b);
    let mut c = new_campaign(21);
    let ai = all_tags(&c);
    tick_day(&mut c, 30, &ai);
    assert_eq!(
        c.state.paths.len(),
        24,
        "every AI country runs both national paths"
    );
    for tag in redline_campaign::mapforces::PLAYABLE_TAGS {
        let ledger = &c.state.ledger[tag];
        assert!(
            ledger.flags.iter().any(|f| f == "path_reform_complete"),
            "{tag} completed path 1"
        );
        assert!(
            ledger.flags.iter().any(|f| f == "path_alt_course"),
            "{tag} chose the higher-weight alt branch"
        );
        let mut paths: Vec<_> = c
            .state
            .paths
            .values()
            .filter(|p| c.defs.paths[&p.path_id].country == tag)
            .collect();
        assert_eq!(paths.len(), 2, "{tag} paths");
        paths.sort_by_key(|p| p.started_tick);
        assert!(
            paths[0].started_tick.unwrap() < paths[1].started_tick.unwrap(),
            "{tag} starts the higher-weight path first"
        );
        assert!(
            paths.iter().all(|p| p.completed_tick.is_some()),
            "{tag} completes both paths within 30 days"
        );
    }
}

/// Step invariants: budgets and stockpiles stay non-negative over a longer no-AI run, tick and
/// date track deterministically.
#[test]
fn long_run_invariants_and_dates() {
    let mut c = new_campaign(123);
    let ai = no_ai();
    tick_day(&mut c, 365, &ai);
    assert_eq!(c.state.last_tick, 365);
    let p = c.projection_value(None);
    assert_eq!(p["today"], "2000-12-31");
    assert_eq!(p["tick"], 365);
    for l in c.state.ledger.values() {
        assert!(l.budget_cents > 0);
    }
    // Serialization round-trip keeps the state identical.
    let restored = Campaign::from_snapshot(PACK, &c.state_json()).unwrap();
    assert_eq!(c.projection_value(None), restored.projection_value(None));
    let _ = CampaignState::from_defs(&c.defs, 123);
}

/// Migration C3a: map forces (armies, units, orders) live in the Rust campaign state. Issue a
/// move, advance, queue an attack, save/restore the snapshot and continue identically; also
/// verify projection output, the v1→v2 state migration and determinism across two runs.
#[test]
fn map_forces_orders_advance_save_restore_and_migrate() {
    fn run() -> (String, serde_json::Value) {
        let mut c = new_campaign(42);
        let ai = no_ai();
        let f = facts(&c);
        // Deterministic deployment for all twelve playable powers (Rust-owned defaults).
        assert_eq!(c.state.map.armies.len(), 12);
        assert_eq!(c.state.map.units.len(), 117);
        assert_eq!(c.state.map.armies["army-RUS-1"].unit_ids.len(), 11);
        assert_eq!(c.state.map.armies["army-USA-1"].unit_ids.len(), 12);
        assert_eq!(c.state.map.armies["army-RUS-1"].commander_id, "RUS-general");
        let mbt = &c.state.map.units["RUS-1-mbt"];
        assert_eq!(
            (mbt.strength, mbt.organization, mbt.supply, mbt.experience),
            (83, 79, 87, 54)
        );
        assert_eq!(
            (mbt.x, mbt.y),
            (1_098_600, 169_600),
            "RUS-1-mbt starts at front anchor + grid offset"
        );
        // A short move arrives after one day at the exact target.
        dispatch_value(
            &mut c.state,
            &c.defs,
            "issue_order",
            &json!({
                "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "move",
                "x": 1_100_000, "y": 170_000
            }),
            0,
        )
        .unwrap();
        let o = c.state.map.units["RUS-1-mbt"].order.clone().unwrap();
        assert_eq!(o.kind, "move");
        assert_eq!(o.started_tick, 0);
        assert!(
            (1..=2).contains(&o.eta_ticks),
            "short move ETA: {}",
            o.eta_ticks
        );
        let eta_short = o.eta_ticks;
        assert_eq!(c.state.map.units["RUS-1-mbt"].status, "moving");
        advance_days(&mut c.state, &c.defs, 0, 1, &f, &ai);
        let midway = &c.state.map.units["RUS-1-mbt"];
        assert_eq!(midway.status, "moving");
        assert!(midway.order.as_ref().unwrap().progress_bps > 0);
        advance_days(&mut c.state, &c.defs, 1, eta_short, &f, &ai);
        let arrived = &c.state.map.units["RUS-1-mbt"];
        // Single-unit formation spread: idx 0 is centred in x and nudged -2.2 px in y.
        assert_eq!((arrived.x, arrived.y), (1_100_000, 167_800));
        assert!(arrived.order.is_none() && arrived.status == "idle");
        // Longer move for two units with a queued follow-up order (shift-queue semantics).
        dispatch_value(
            &mut c.state,
            &c.defs,
            "issue_order",
            &json!({
                "tag": "RUS", "unitIds": ["RUS-2-ifv", "RUS-3-ifv"], "kind": "move",
                "x": 1_150_000, "y": 170_000, "targetTag": "RUS", "targetCountryId": 2
            }),
            eta_short,
        )
        .unwrap();
        dispatch_value(
            &mut c.state,
            &c.defs,
            "issue_order",
            &json!({
                "tag": "RUS", "unitIds": ["RUS-2-ifv", "RUS-3-ifv"], "kind": "attack",
                "x": 1_160_000, "y": 172_000, "targetTag": "POL", "frontSlot": 0,
                "queue": true
            }),
            eta_short,
        )
        .unwrap();
        let ifv2 = &c.state.map.units["RUS-2-ifv"];
        assert_eq!(ifv2.order.as_ref().unwrap().kind, "move");
        assert_eq!(ifv2.order_queue.len(), 1);
        assert_eq!(ifv2.order_queue[0].kind, "attack");
        assert_eq!(ifv2.order_queue[0].front_slot, Some(0));
        assert_eq!(c.state.map.units["RUS-3-ifv"].order_queue.len(), 1);
        let eta_move = ifv2.order.as_ref().unwrap().eta_ticks;
        assert!(eta_move > 5, "move takes multiple days: {eta_move}");
        // Advance 10 days: the selected units are still en route with their queued attack pending.
        advance_days(&mut c.state, &c.defs, eta_short, eta_short + 10, &f, &ai);
        let moving = &c.state.map.units["RUS-2-ifv"];
        let ord = moving.order.as_ref().unwrap();
        assert_eq!(moving.status, "moving");
        assert!(ord.progress_bps > 0 && ord.progress_bps < 10_000);
        assert_eq!(ord.progress_bps, (10 * 10_000) / eta_move);
        assert_eq!(moving.order_queue.len(), 1, "queued order not started yet");
        let t0 = eta_short + 10;
        assert!(
            t0 < eta_short + eta_move,
            "move must outlast 10 days: {eta_move}"
        );
        // Attack order with a front slot; the wasm session turns this into setFrontPosture.
        dispatch_value(
            &mut c.state,
            &c.defs,
            "issue_order",
            &json!({
                "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "attack",
                "x": 1_110_000, "y": 180_000, "targetTag": "POL", "frontSlot": 0
            }),
            t0,
        )
        .unwrap();
        let atk = c.state.map.units["RUS-1-mbt"].order.clone().unwrap();
        assert_eq!((atk.kind.as_str(), atk.front_slot), ("attack", Some(0)));
        let projection = c.projection_value(None);
        assert_eq!(projection["map"]["armies"]["army-RUS-1"]["tag"], "RUS");
        assert_eq!(
            projection["map"]["units"]["RUS-1-mbt"]["order"]["kind"],
            "attack"
        );
        assert_eq!(
            projection["map"]["units"]["RUS-1-mbt"]["order"]["frontSlot"],
            0
        );
        assert!(projection["map"]["units"]["RUS-1-mbt"]["x"].is_number());
        // Save/restore the sealed state and advance both copies 10 more days identically.
        let saved = c.state_json();
        let mut restored = Campaign::from_snapshot(PACK, &saved).expect("v2 snapshot restores");
        assert_eq!(restored.state, c.state);
        let t_arrive = eta_short + eta_move; // first move completes on this tick
        advance_days(&mut c.state, &c.defs, t0, t_arrive + 1, &f, &ai);
        advance_days(
            &mut restored.state,
            &restored.defs,
            t0,
            t_arrive + 1,
            &f,
            &ai,
        );
        assert_eq!(restored.state_json(), c.state_json());
        assert_eq!(restored.projection_value(None), c.projection_value(None));
        let after = &c.state.map.units["RUS-2-ifv"];
        assert_eq!(
            after.order.as_ref().map(|o| o.kind.as_str()),
            Some("attack"),
            "queued attack starts once the move finishes: {:?}",
            after.order
        );
        assert_eq!(after.order.as_ref().unwrap().started_tick, t_arrive);
        assert_eq!(after.order_queue.len(), 0);
        assert_eq!(c.state.map.units["RUS-1-mbt"].status, "attacking");
        // Both copies finish the queued attack identically (arrival at the spread target).
        advance_days(&mut c.state, &c.defs, t_arrive + 1, t_arrive + 12, &f, &ai);
        advance_days(
            &mut restored.state,
            &restored.defs,
            t_arrive + 1,
            t_arrive + 12,
            &f,
            &ai,
        );
        assert_eq!(restored.state_json(), c.state_json());
        let done = &c.state.map.units["RUS-2-ifv"];
        assert!(done.order.is_none());
        assert_eq!(done.status, "attacking");
        assert_eq!((done.x, done.y), (1_158_400, 169_600));
        // Version 1 states (without `map`) migrate to version 2 with default deployment.
        let mut v1: Value = serde_json::from_str(&saved).unwrap();
        v1.as_object_mut().unwrap().remove("map");
        v1["version"] = json!(1);
        let migrated = Campaign::from_snapshot(PACK, &v1.to_string()).expect("v1 state migrates");
        assert_eq!(migrated.state.version, 4);
        assert_eq!(migrated.state.map.armies.len(), 12);
        assert_eq!(migrated.state.map.units["USA-11-carrier"].kind, "carrier");
        (c.state_json(), c.projection_value(None))
    }
    let a = run();
    let b = run();
    assert_eq!(a.0, b.0, "identical runs produce identical campaign state");
    assert_eq!(a.1, b.1, "identical runs produce identical projections");
}

/// Armies and commanders: assign a commander (changes movement speed through traits),
/// create a new army from units, reassign units, immediate defend/hold and cancel orders.
#[test]
fn map_armies_commanders_and_order_validation() {
    let mut c = new_campaign(7);
    let ai = no_ai();
    let f = facts(&c);
    // Reassigning the RUS 1st Army commander from the aggressive/logistician general to the
    // organizer/defensive minister slows its units (trait multiplier 1.31 → 0.94).
    let before = c.state.map.units["RUS-1-mbt"].clone();
    let eta_general = dispatch_value(
        &mut c.state,
        &c.defs,
        "issue_order",
        &json!({
            "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "move",
            "x": 1_200_000, "y": 170_000
        }),
        0,
    )
    .unwrap()["eta"]
        .as_i64()
        .unwrap();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "assign_commander",
        &json!({ "tag": "RUS", "armyId": "army-RUS-1", "characterId": "RUS-defence" }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.map.armies["army-RUS-1"].commander_id, "RUS-defence");
    let eta_defence = dispatch_value(
        &mut c.state,
        &c.defs,
        "issue_order",
        &json!({
            "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "move",
            "x": 1_200_000, "y": 170_000
        }),
        0,
    )
    .unwrap()["eta"]
        .as_i64()
        .unwrap();
    assert!(
        eta_defence > eta_general,
        "defensive commander moves slower: {eta_defence} vs {eta_general}"
    );
    assert_eq!(before.x, 1_098_600, "unit has not moved before advance");
    // Foreign character / unknown unit / bad kind are rejected with language-neutral codes.
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "assign_commander",
        &json!({ "tag": "RUS", "armyId": "army-RUS-1", "characterId": "USA-defence" }),
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "army.foreign_character");
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "issue_order",
        &json!({ "tag": "USA", "unitIds": ["RUS-1-mbt"], "kind": "move", "x": 0, "y": 0 }),
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "order.not_your_unit");
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "issue_order",
        &json!({ "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "fly", "x": 0, "y": 0 }),
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "order.bad_kind");
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "issue_order",
        &json!({ "tag": "RUS", "unitIds": [], "kind": "move", "x": 0, "y": 0 }),
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "order.no_selection");
    // Immediate defend / hold orders stay in place; cancel clears them.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "immediate_order",
        &json!({ "tag": "RUS", "unitIds": ["RUS-1-mbt", "RUS-2-ifv"], "kind": "defend" }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.map.units["RUS-1-mbt"].status, "defending");
    let o = c.state.map.units["RUS-1-mbt"].order.as_ref().unwrap();
    assert_eq!((o.kind.as_str(), o.eta_ticks), ("defend", 0));
    dispatch_value(
        &mut c.state,
        &c.defs,
        "cancel_orders",
        &json!({ "tag": "RUS", "unitIds": ["RUS-1-mbt", "RUS-2-ifv"] }),
        0,
    )
    .unwrap();
    assert!(c.state.map.units["RUS-1-mbt"].order.is_none());
    assert_eq!(c.state.map.units["RUS-1-mbt"].status, "idle");
    // Create a new army from two units, reassign one back into the original army, rename it.
    let created = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_army",
        &json!({ "tag": "RUS", "unitIds": ["RUS-4-spg", "RUS-5-sam"], "commanderId": "RUS-defence" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let new_army = &c.state.map.armies[&created];
    assert_eq!(new_army.unit_ids, vec!["RUS-4-spg", "RUS-5-sam"]);
    assert_eq!(new_army.commander_id, "RUS-defence");
    assert_eq!(c.state.map.units["RUS-4-spg"].army_id, created);
    assert!(
        !c.state.map.armies["army-RUS-1"]
            .unit_ids
            .contains(&"RUS-4-spg".to_string())
    );
    dispatch_value(
        &mut c.state,
        &c.defs,
        "assign_units_to_army",
        &json!({ "tag": "RUS", "armyId": "army-RUS-1", "unitIds": ["RUS-5-sam"] }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.map.units["RUS-5-sam"].army_id, "army-RUS-1");
    assert!(
        !c.state.map.armies[&created]
            .unit_ids
            .contains(&"RUS-5-sam".to_string())
    );
    dispatch_value(
        &mut c.state,
        &c.defs,
        "rename_army",
        &json!({ "tag": "RUS", "armyId": created, "nameKey": "army.name.second" }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.map.armies[&created].name_key, "army.name.second");
    // Front supply facts blend into unit supply on the daily step.
    let mut f2 = f;
    f2.front_supply.insert("RUS".to_string(), 20);
    let before_supply = c.state.map.units["RUS-1-mbt"].supply;
    advance_days(&mut c.state, &c.defs, 0, 1, &f2, &ai);
    let expected = redline_campaign::state::div_round(before_supply * 55 + 20 * 45, 100);
    assert_eq!(c.state.map.units["RUS-1-mbt"].supply, expected);
    assert_eq!(c.state.map.armies.len(), 13);
    // `set_player` records the player's selected country in the simulation state.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        0,
    )
    .unwrap();
    assert_eq!(c.state.map.active_tag, "RUS");
}

/// C3b: appointments and their trait effects on construction pricing/duration, real construction
/// queue progress/completion and treasury validation.
#[test]
fn appointments_construction_costs_traits_and_progress() {
    use redline_campaign::constructions::{cost_cents, duration_ticks};
    let mut c = new_campaign(42);
    // Default USA finance minister (economist + technocrat): infrastructure 40M → 34M,
    // factory 60M → 51M; durations 14 → 13 and 21 → 19.
    assert_eq!(
        c.state.appointments["USA"].finance.as_deref(),
        Some("USA-finance")
    );
    assert_eq!(
        cost_cents(&c.defs, &c.state, "USA", "infrastructure"),
        34_000_000
    );
    assert_eq!(
        duration_ticks(&c.defs, &c.state, "USA", "infrastructure"),
        13
    );
    assert_eq!(cost_cents(&c.defs, &c.state, "USA", "factory"), 51_000_000);
    assert_eq!(duration_ticks(&c.defs, &c.state, "USA", "factory"), 19);
    // Appointing a minister without finance traits changes cost/duration (still same country).
    dispatch_value(
        &mut c.state,
        &c.defs,
        "appoint_minister",
        &json!({ "tag": "USA", "role": "finance", "characterId": "USA-defence" }),
        0,
    )
    .unwrap();
    assert_eq!(
        c.state.appointments["USA"].finance.as_deref(),
        Some("USA-defence")
    );
    assert_eq!(
        cost_cents(&c.defs, &c.state, "USA", "infrastructure"),
        40_000_000
    );
    // USA-defence is organiser: duration multiplier 0.94 → factory 21 * 0.94 = 19.74 → 20.
    assert_eq!(duration_ticks(&c.defs, &c.state, "USA", "factory"), 20);
    // Foreign character is rejected.
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "appoint_minister",
        &json!({ "tag": "USA", "role": "finance", "characterId": "RUS-finance" }),
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "appoint.foreign_character");
    // Construction modifier: +5% with organiser (-6%) → cost 40M * 0.975 = 39M,
    // duration 14 * 0.89 = 12.46 → 12.
    c.state.modifiers.construction_speed_bonus = 5;
    assert_eq!(
        cost_cents(&c.defs, &c.state, "USA", "infrastructure"),
        39_000_000
    );
    assert_eq!(
        duration_ticks(&c.defs, &c.state, "USA", "infrastructure"),
        12
    );
    // Negative modifier increases cost (matching the legacy formula) but never duration:
    // 14 * 0.94 = 13.16 → 13.
    c.state.modifiers.construction_speed_bonus = -5;
    assert_eq!(
        cost_cents(&c.defs, &c.state, "USA", "infrastructure"),
        41_000_000
    );
    assert_eq!(
        duration_ticks(&c.defs, &c.state, "USA", "infrastructure"),
        13
    );
    c.state.modifiers.construction_speed_bonus = 0;
    // Start a construction with treasury facts; cost is returned for the AddTreasury enqueue.
    let mut f = facts(&c);
    f.treasury_cents.insert("USA".to_string(), 300_000_000);
    let res = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "start_construction",
        &json!({
            "tag": "USA", "kind": "infrastructure", "x": 630_600, "y": 272_300,
            "territorySlot": 0, "countryId": 0
        }),
        0,
        Some(&f),
    )
    .unwrap();
    let cid = res["id"].as_str().unwrap().to_string();
    assert_eq!(res["costCents"], 40_000_000);
    assert_eq!(res["slot"], 0);
    let rec = &c.state.constructions[&cid];
    assert_eq!(
        (rec.status.as_str(), rec.duration_ticks, rec.progress_bps),
        ("building", 13, 0)
    );
    assert_eq!(rec.tag, "USA");
    // Non-own territory and insufficient treasury are rejected.
    let err = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "start_construction",
        &json!({ "tag": "USA", "kind": "factory", "x": 1_185_600, "y": 169_200, "territorySlot": 2 }),
        0,
        Some(&f),
    )
    .unwrap_err();
    assert_eq!(err.code, "construct.own_territory");
    let mut poor = facts(&c);
    poor.treasury_cents.insert("USA".to_string(), 1_000);
    let err = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "start_construction",
        &json!({ "tag": "USA", "kind": "factory", "x": 630_600, "y": 272_300, "territorySlot": 0 }),
        0,
        Some(&poor),
    )
    .unwrap_err();
    assert_eq!(err.code, "construct.no_funds");
    // Advance the queue: progress tracks elapsed days and reaches complete after duration.
    let ai = no_ai();
    advance_days(&mut c.state, &c.defs, 0, 6, &f, &ai);
    let mid = &c.state.constructions[&cid];
    assert_eq!(mid.status, "building");
    assert_eq!(mid.progress_bps, 6 * 10_000 / 13);
    advance_days(&mut c.state, &c.defs, 6, 14, &f, &ai);
    let done = &c.state.constructions[&cid];
    assert_eq!(
        (done.status.as_str(), done.progress_bps),
        ("complete", 10_000)
    );
    // Cancelling a second project stops its progress.
    let res2 = dispatch_value_with_facts(
        &mut c.state,
        &c.defs,
        "start_construction",
        &json!({ "tag": "USA", "kind": "factory", "x": 632_000, "y": 274_000, "territorySlot": 0 }),
        14,
        Some(&f),
    )
    .unwrap();
    let cid2 = res2["id"].as_str().unwrap().to_string();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "cancel_construction",
        &json!({ "id": cid2 }),
        14,
    )
    .unwrap();
    assert_eq!(c.state.constructions[&cid2].status, "cancelled");
    advance_days(&mut c.state, &c.defs, 14, 20, &f, &ai);
    assert_eq!(c.state.constructions[&cid2].status, "cancelled");
    // Projection carries constructions, construction catalog and appointments.
    let p = c.projection_value(None);
    assert_eq!(p["constructions"][&cid]["status"], "complete");
    assert_eq!(p["appointments"]["USA"]["finance"], "USA-defence");
    let catalog = p["constructionCatalog"]["USA"].as_array().unwrap();
    assert_eq!(catalog.len(), 7);
    assert!(
        catalog
            .iter()
            .any(|row| row["kind"] == "factory" && row["costCents"] == 60_000_000)
    );
    // Appointing a new general hands command of the first army.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "appoint_minister",
        &json!({ "tag": "RUS", "role": "general", "characterId": "RUS-defence" }),
        0,
    )
    .unwrap();
    assert_eq!(
        c.state.appointments["RUS"].general.as_deref(),
        Some("RUS-defence")
    );
    assert_eq!(c.state.map.armies["army-RUS-1"].commander_id, "RUS-defence");
}

/// C3b: operational plans — creation, activation committing army orders, daily progress,
/// defensive attack mapping and cancellation/deletion.
/// Issue #27: plans can be edited as drafts or while paused, paused plans freeze progress
/// without losing elapsed days, and multiple assigned armies distribute targets along the axis.
#[test]
fn plans_edit_pause_resume_and_army_distribution() {
    let mut c = new_campaign(42);
    let ai = no_ai();
    let f = facts(&c);
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        0,
    )
    .unwrap();
    let second = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_army",
        &json!({ "tag": "RUS", "unitIds": ["RUS-4-spg", "RUS-5-sam"], "commanderId": "RUS-defence" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let created = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_plan",
        &json!({
            "tag": "RUS", "kind": "offensive",
            "points": [1_100_000, 172_000, 1_104_000, 178_000, 1_108_000, 184_000],
            "armyIds": ["army-RUS-1", second], "frontSlot": 0
        }),
        0,
    )
    .unwrap();
    let op_id = created["id"].as_str().unwrap().to_string();

    // Draft editing: points and armies can change before activation.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({
            "id": op_id,
            "points": [1_101_000, 171_000, 1_105_000, 177_000, 1_109_000, 183_000]
        }),
        0,
    )
    .unwrap();
    assert_eq!(
        (
            c.state.operations[&op_id].objective_x,
            c.state.operations[&op_id].objective_y
        ),
        (1_109_000, 183_000)
    );
    assert_eq!(c.state.operations[&op_id].army_ids.len(), 2);
    let too_short = dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({ "id": op_id, "points": [1, 2] }),
        0,
    )
    .unwrap_err();
    assert_eq!(too_short.code, "plan.too_short");
    let bad_kind = dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({ "id": op_id, "kind": "siege" }),
        0,
    )
    .unwrap_err();
    assert_eq!(bad_kind.code, "plan.bad_kind");

    // Activating distributes the two armies along the plan axis: first point → objective.
    let act = dispatch_value(
        &mut c.state,
        &c.defs,
        "activate_plan",
        &json!({ "id": op_id }),
        0,
    )
    .unwrap();
    assert_eq!(act["count"], 11);
    let avg_target = |state: &redline_campaign::state::CampaignState, army_id: &str| {
        let orders: Vec<(i64, i64)> = state
            .map
            .units
            .values()
            .filter(|u| u.army_id == army_id)
            .filter_map(|u| u.order.as_ref().map(|o| (o.target_x, o.target_y)))
            .collect();
        assert!(!orders.is_empty(), "army {army_id} has orders");
        let n = orders.len() as i64;
        (
            orders.iter().map(|(x, _)| *x).sum::<i64>() / n,
            orders.iter().map(|(_, y)| *y).sum::<i64>() / n,
        )
    };
    // Each army's units spread slightly around the chosen objective centre.
    let (fx, fy) = avg_target(&c.state, "army-RUS-1");
    assert!((fx - 1_101_000).abs() <= 2_000 && (fy - 171_000).abs() <= 1_000);
    let (sx, sy) = avg_target(&c.state, &second);
    assert!((sx - 1_109_000).abs() <= 2_000 && (sy - 183_000).abs() <= 1_000);
    assert!(
        fx < sx,
        "first army targets the start of the axis, second the objective"
    );

    // An active unpaused plan rejects edits until paused.
    let locked = dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({ "id": op_id, "armyIds": [second] }),
        0,
    )
    .unwrap_err();
    assert_eq!(locked.code, "plan.active_edit");

    // Pause freezes progress and elapsed time, and unlocks editing.
    let paused = dispatch_value(
        &mut c.state,
        &c.defs,
        "pause_plan",
        &json!({ "id": op_id }),
        1,
    )
    .unwrap();
    assert_eq!(
        (paused["changed"].as_bool(), paused["paused"].as_bool()),
        (Some(true), Some(true))
    );
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "pause_plan",
        &json!({ "id": op_id }),
        2,
    )
    .unwrap();
    assert_eq!(again["changed"], false);
    advance_days(&mut c.state, &c.defs, 1, 5, &f, &ai);
    assert_eq!(c.state.operations[&op_id].progress_bps, 0);
    assert_eq!(c.state.operations[&op_id].status, "active");
    assert!(c.state.operations[&op_id].paused);

    // Edit the paused plan to a single army and a new axis, then resume at tick 5.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({
            "id": op_id,
            "points": [1_102_000, 170_000, 1_106_000, 176_000, 1_110_000, 182_000],
            "armyIds": [second]
        }),
        5,
    )
    .unwrap();
    assert_eq!(c.state.operations[&op_id].army_ids, vec![second.clone()]);
    let resumed = dispatch_value(
        &mut c.state,
        &c.defs,
        "resume_plan",
        &json!({ "id": op_id }),
        5,
    )
    .unwrap();
    assert_eq!(resumed["changed"], true);
    assert_eq!(resumed["count"], 2);
    assert_eq!(resumed["posture"], 1);
    assert!(!c.state.operations[&op_id].paused);
    assert_eq!(c.state.operations[&op_id].paused_ticks, 4);
    // The edited single army resumes toward the new objective; previously issued unit orders
    // are left untouched for the player to override or cancel manually (plan/manual coexistence).
    let (rx, ry) = avg_target(&c.state, &second);
    assert!((rx - 1_110_000).abs() <= 2_000 && (ry - 182_000).abs() <= 1_000);
    assert!(
        c.state
            .map
            .units
            .values()
            .filter(|u| u.army_id == "army-RUS-1")
            .any(|u| u.order.is_some())
    );
    // One active day before pause plus one day after resume; the four paused days do not count.
    advance_days(&mut c.state, &c.defs, 5, 6, &f, &ai);
    assert_eq!(c.state.operations[&op_id].progress_bps, 2 * 10_000 / 30);
    // A second resume is a no-op.
    let noop = dispatch_value(
        &mut c.state,
        &c.defs,
        "resume_plan",
        &json!({ "id": op_id }),
        6,
    )
    .unwrap();
    assert_eq!(noop["changed"], false);

    // Pausing/resuming a draft is rejected; non-owners cannot edit.
    let draft_pause = dispatch_value(
        &mut c.state,
        &c.defs,
        "pause_plan",
        &json!({ "id": "op-rus-west-1" }),
        6,
    )
    .unwrap_err();
    assert_eq!(draft_pause.code, "plan.not_active");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "USA" }),
        6,
    )
    .unwrap();
    let not_mine = dispatch_value(
        &mut c.state,
        &c.defs,
        "update_plan",
        &json!({ "id": op_id, "kind": "defensive" }),
        6,
    )
    .unwrap_err();
    assert_eq!(not_mine.code, "plan.not_yours");
    let unknown_army = dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        6,
    )
    .and_then(|_| {
        dispatch_value(
            &mut c.state,
            &c.defs,
            "create_plan",
            &json!({
                "tag": "RUS", "kind": "defensive",
                "points": [1_100_000, 172_000, 1_104_000, 178_000],
                "armyIds": ["army-USA-1"]
            }),
            6,
        )
    })
    .unwrap_err();
    assert_eq!(unknown_army.code, "army.not_yours");
}

#[test]
fn plans_create_activate_progress_and_cancel() {
    let mut c = new_campaign(42);
    let ai = no_ai();
    let f = facts(&c);
    // Default Baltic defensive plan exists in the initial projection.
    let p0 = c.projection_value(None);
    assert_eq!(p0["operations"]["op-rus-west-1"]["kind"], "defensive");
    assert_eq!(p0["operations"]["op-rus-west-1"]["status"], "draft");
    assert_eq!(p0["operations"]["op-rus-west-1"]["objectiveX"], 1094.0);
    // Switch player to RUS, draw an offensive plan on the map and activate it.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        0,
    )
    .unwrap();
    let created = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_plan",
        &json!({
            "tag": "RUS", "kind": "offensive",
            "points": [1_100_000, 172_000, 1_104_000, 178_000, 1_108_000, 184_000],
            "armyIds": ["army-RUS-1"], "frontSlot": 0
        }),
        1,
    )
    .unwrap();
    let op_id = created["id"].as_str().unwrap().to_string();
    let op = &c.state.operations[&op_id];
    assert_eq!(
        (op.status.as_str(), op.name_key.as_str(), op.progress_bps),
        ("draft", "operation.offensive", 0)
    );
    assert_eq!((op.objective_x, op.objective_y), (1_108_000, 184_000));
    // Non-owner cannot activate a RUS plan.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "USA" }),
        1,
    )
    .unwrap();
    let err = dispatch_value(
        &mut c.state,
        &c.defs,
        "activate_plan",
        &json!({ "id": op_id }),
        1,
    )
    .unwrap_err();
    assert_eq!(err.code, "plan.not_yours");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        1,
    )
    .unwrap();
    let act = dispatch_value(
        &mut c.state,
        &c.defs,
        "activate_plan",
        &json!({ "id": op_id }),
        1,
    )
    .unwrap();
    assert_eq!(act["count"], 11);
    assert_eq!(act["frontSlot"], 0);
    assert_eq!(act["posture"], 1);
    let rec = &c.state.operations[&op_id];
    assert_eq!((rec.status.as_str(), rec.created_tick), ("active", 1));
    // The army's units now have attack orders toward the objective.
    let unit = &c.state.map.units["RUS-1-mbt"];
    assert_eq!(unit.status, "moving");
    let order = unit.order.as_ref().unwrap();
    assert_eq!((order.kind.as_str(), order.front_slot), ("attack", Some(0)));
    // Daily step advances the operation: 1 day → 1/30 progress; 30 days → completed.
    advance_days(&mut c.state, &c.defs, 1, 2, &f, &ai);
    assert_eq!(c.state.operations[&op_id].progress_bps, 10_000 / 30);
    advance_days(&mut c.state, &c.defs, 2, 31, &f, &ai);
    assert_eq!(c.state.operations[&op_id].status, "completed");
    assert_eq!(c.state.operations[&op_id].progress_bps, 10_000);
    // Defensive plan: defend orders (no movement) and posture 0, 24-day progress.
    let def = dispatch_value(
        &mut c.state,
        &c.defs,
        "activate_plan",
        &json!({ "id": "op-rus-west-1" }),
        31,
    )
    .unwrap();
    assert_eq!(def["posture"], 0);
    assert_eq!(def["count"], 11);
    assert_eq!(
        c.state.map.units["RUS-1-mbt"].order.as_ref().unwrap().kind,
        "defend"
    );
    assert_eq!(c.state.map.units["RUS-1-mbt"].status, "defending");
    advance_days(&mut c.state, &c.defs, 31, 32, &f, &ai);
    assert_eq!(
        c.state.operations["op-rus-west-1"].progress_bps,
        10_000 / 24
    );
    // Cancel and delete.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "cancel_plan",
        &json!({ "id": "op-rus-west-1" }),
        32,
    )
    .unwrap();
    assert_eq!(c.state.operations["op-rus-west-1"].status, "cancelled");
    dispatch_value(
        &mut c.state,
        &c.defs,
        "delete_plan",
        &json!({ "id": op_id }),
        32,
    )
    .unwrap();
    assert!(!c.state.operations.contains_key(&op_id));
    // Validation errors.
    let too_short = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_plan",
        &json!({ "tag": "RUS", "kind": "offensive", "points": [1, 2], "armyIds": [] }),
        32,
    )
    .unwrap_err();
    assert_eq!(too_short.code, "plan.too_short");
    let bad_kind = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_plan",
        &json!({ "tag": "RUS", "kind": "nope", "points": [1,2,3,4], "armyIds": [] }),
        32,
    )
    .unwrap_err();
    assert_eq!(bad_kind.code, "plan.bad_kind");
    // Projection progress appears as a fraction.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        32,
    )
    .unwrap();
    let p = c.projection_value(None);
    assert_eq!(p["operations"]["op-rus-west-1"]["status"], "cancelled");
}

/// C3b: dispatch generation, choices → modifiers, read state, simulated-news ingestion and
/// archive cap.
#[test]
fn dispatches_generate_resolve_modifiers_and_ingest_news() {
    let mut c = new_campaign(42);
    let ai = no_ai();
    let f = facts(&c);
    dispatch_value(
        &mut c.state,
        &c.defs,
        "set_player",
        &json!({ "tag": "RUS" }),
        0,
    )
    .unwrap();
    advance_days(&mut c.state, &c.defs, 0, 5, &f, &ai);
    assert!(c.state.dispatches.events.is_empty());
    advance_days(&mut c.state, &c.defs, 5, 6, &f, &ai);
    let ev = &c.state.dispatches.events[0];
    assert_eq!(
        (
            ev.id.as_str(),
            ev.tick,
            ev.kind.as_str(),
            ev.title_key.as_str(),
            ev.character_id.as_deref(),
        ),
        (
            "evt-campaign-RUS-1",
            6,
            "decision",
            "event.review.title",
            Some("RUS-defence")
        )
    );
    assert_eq!((ev.x, ev.y), (Some(1_187_600), Some(168_200)));
    assert_eq!(ev.choices.len(), 2);
    assert!(!ev.read && ev.resolved_choice.is_none());
    // Resolve "expand": readiness +6, construction speed -4; read true.
    dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_dispatch",
        &json!({ "event": "evt-campaign-RUS-1", "choice": "expand" }),
        6,
    )
    .unwrap();
    assert_eq!(
        (
            c.state.modifiers.readiness_bonus,
            c.state.modifiers.construction_speed_bonus
        ),
        (6, -4)
    );
    assert_eq!(
        c.state.dispatches.events[0].resolved_choice.as_deref(),
        Some("expand")
    );
    assert!(c.state.dispatches.events[0].read);
    // Resolving again is idempotent; unknown choice is rejected.
    let again = dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_dispatch",
        &json!({ "event": "evt-campaign-RUS-1", "choice": "hold" }),
        6,
    )
    .unwrap();
    assert_eq!(again["changed"], false);
    assert_eq!(c.state.modifiers.readiness_bonus, 6);
    let id2 = dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_dispatch",
        &json!({ "event": "evt-campaign-RUS-2", "choice": "nope" }),
        6,
    )
    .unwrap_err();
    assert_eq!(id2.code, "dispatch.unknown_event");
    // Tick 18 generates the second (diplomatic) dispatch for RUS.
    advance_days(&mut c.state, &c.defs, 6, 18, &f, &ai);
    assert!(
        c.state
            .dispatches
            .events
            .iter()
            .any(|e| e.id == "evt-campaign-RUS-2")
    );
    dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_dispatch",
        &json!({ "event": "evt-campaign-RUS-2", "choice": "backchannel" }),
        18,
    )
    .unwrap();
    assert_eq!(
        (
            c.state.modifiers.diplomacy_bonus,
            c.state.modifiers.influence_bonus
        ),
        (8, 5)
    );
    // Simulated news ingestion: only crisis/template/UN/occupied entries, idempotent.
    let ignored = dispatch_value(
        &mut c.state,
        &c.defs,
        "ingest_news",
        &json!({ "newsId": 7, "tick": 18, "key": "news.advanced" }),
        18,
    )
    .unwrap();
    assert_eq!(ignored["ignored"], true);
    let n1 = dispatch_value(
        &mut c.state,
        &c.defs,
        "ingest_news",
        &json!({ "newsId": 8, "tick": 18, "key": "news.crisis.fired", "labelKey": "crisis.bondMarket", "countryTag": "USA" }),
        18,
    )
    .unwrap();
    assert_eq!(n1["ok"], true);
    let dup = dispatch_value(
        &mut c.state,
        &c.defs,
        "ingest_news",
        &json!({ "newsId": 8, "tick": 18, "key": "news.crisis.fired", "countryTag": "USA" }),
        18,
    )
    .unwrap();
    assert_eq!(dup["duplicate"], true);
    let crisis = c
        .state
        .dispatches
        .events
        .iter()
        .find(|e| e.id == "news-8-news.crisis.fired")
        .unwrap();
    assert_eq!(
        (
            crisis.kind.as_str(),
            crisis.source.as_deref(),
            crisis.character_id.as_deref(),
            crisis.choices.len(),
        ),
        ("decision", Some("sim"), Some("USA-finance"), 3)
    );
    dispatch_value(
        &mut c.state,
        &c.defs,
        "resolve_dispatch",
        &json!({ "event": "news-8-news.crisis.fired", "choice": "stimulus" }),
        18,
    )
    .unwrap();
    assert_eq!(
        (
            c.state.modifiers.readiness_bonus,
            c.state.modifiers.construction_speed_bonus
        ),
        (10, -10)
    );
    let unknown_choice = dispatch_value(
        &mut c.state,
        &c.defs,
        "ingest_news",
        &json!({ "newsId": 9, "tick": 18, "key": "news.template", "countryTag": "RUS" }),
        18,
    )
    .unwrap();
    assert_eq!(unknown_choice["ok"], true);
    let unread = c.state.dispatches.events.iter().filter(|e| !e.read).count();
    dispatch_value(
        &mut c.state,
        &c.defs,
        "mark_dispatch_read",
        &json!({ "event": "news-9-news.template" }),
        18,
    )
    .unwrap();
    assert_eq!(
        c.state.dispatches.events.iter().filter(|e| !e.read).count(),
        unread - 1
    );
    // Projection uses the legacy shape for campaign dispatches before archive rollover.
    let pc = c.projection_value(None);
    let campaign = pc["dispatches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "evt-campaign-RUS-1")
        .unwrap();
    assert_eq!(campaign["x"], 1187.6);
    assert_eq!(campaign["resolvedChoice"], "expand");
    // Archive is capped at 40 entries, keeping the newest.
    for i in 0..45 {
        dispatch_value(
            &mut c.state,
            &c.defs,
            "ingest_news",
            &json!({ "newsId": 100 + i, "tick": 18, "key": "news.un.passed", "labelKey": "diplomacy.motion.law" }),
            18,
        )
        .unwrap();
    }
    assert_eq!(c.state.dispatches.events.len(), 40);
    assert!(
        c.state
            .dispatches
            .events
            .iter()
            .any(|e| e.id == "news-144-news.un.passed")
    );
    assert!(
        !c.state
            .dispatches
            .events
            .iter()
            .any(|e| e.id == "news-100-news.un.passed")
    );
    // Projection for news dispatches omits x/y and carries choices.
    let p = c.projection_value(None);
    let newest = p["dispatches"].as_array().unwrap().last().unwrap();
    assert_eq!(newest["id"], "news-144-news.un.passed");
    assert!(newest.get("x").is_none());
    assert_eq!(newest["kind"], "diplomatic");
    assert_eq!(newest["choices"][0]["labelKey"], "event.choice.acknowledge");
}

/// C3b: v2→v3 snapshot migration and deterministic C3b runs. The legacy TypeScript
/// localStorage import command was retired in issue #21; old `redline.campaign.*` keys are no
/// longer read or written by the web app.
#[test]
fn v2_snapshot_migration_and_deterministic_c3b() {
    let mut c = new_campaign(42);
    // A v2 snapshot (map forces, no C3b fields) migrates to the current state version with
    // defaults attached while keeping its map forces.
    let mut v2: Value = serde_json::from_str(&c.state_json()).unwrap();
    v2["version"] = json!(2);
    for key in [
        "appointments",
        "operations",
        "constructions",
        "dispatches",
        "modifiers",
    ] {
        v2.as_object_mut().unwrap().remove(key);
    }
    let migrated = Campaign::from_snapshot(PACK, &v2.to_string()).unwrap();
    assert_eq!(migrated.state.version, 4);
    assert_eq!(
        migrated.state.appointments["USA"].finance.as_deref(),
        Some("USA-finance")
    );
    assert!(migrated.state.operations.contains_key("op-rus-west-1"));
    assert!(migrated.state.constructions.is_empty());
    assert_eq!(migrated.state.map.armies.len(), 12);

    // The retired import_legacy command is rejected cleanly.
    let retired =
        dispatch_value(&mut c.state, &c.defs, "import_legacy", &json!({}), 0).unwrap_err();
    assert_eq!(retired.code, "reject.unknown_action");

    // Determinism across identical C3b runs (appointments, plans, construction, dispatches).
    let run = || {
        let mut x = new_campaign(7);
        let ai = no_ai();
        let f = facts(&x);
        dispatch_value(
            &mut x.state,
            &x.defs,
            "set_player",
            &json!({ "tag": "RUS" }),
            0,
        )
        .unwrap();
        dispatch_value(
            &mut x.state,
            &x.defs,
            "activate_plan",
            &json!({ "id": "op-rus-west-1" }),
            0,
        )
        .unwrap();
        dispatch_value(
            &mut x.state,
            &x.defs,
            "resolve_dispatch",
            &json!({ "event": "evt-campaign-RUS-1", "choice": "expand" }),
            6,
        )
        .unwrap_or(json!(null));
        advance_days(&mut x.state, &x.defs, 0, 30, &f, &ai);
        x.state_json()
    };
    assert_eq!(run(), run());
}

/// WAR.READINESS campaign side: per-country factor is the average formation readiness in bps;
/// countries without formations default to full readiness, equipment shortfall lowers the
/// factor and returning replacement equipment restores it.
#[test]
fn country_readiness_factor_tracks_shortfall_and_recovery() {
    use redline_campaign::force::{assign_equipment, country_readiness_bps, unassign_equipment};
    let mut c = new_campaign(42);
    // No campaign ledger/formations → full readiness.
    assert_eq!(country_readiness_bps(&c.state, &c.defs, "POL", 0), 10_000);
    // RUS starts with truck + helicopter shortfalls: strictly below full, above 70%.
    let r0 = country_readiness_bps(&c.state, &c.defs, "RUS", 0);
    assert!((7_000..10_000).contains(&r0), "RUS readiness factor {r0}");
    // Halving the MBTs of the 1st armored formation drops the factor further.
    unassign_equipment(
        &mut c.state,
        &c.defs,
        "RUS",
        "formation.rus.2nd_guards",
        "equipment.t90",
        46,
    )
    .unwrap();
    let r1 = country_readiness_bps(&c.state, &c.defs, "RUS", 0);
    assert!(r1 < r0, "shortfall lowers readiness factor: {r1} vs {r0}");
    // The unassigned tanks sit in reserve; assigning them back restores the factor exactly.
    assign_equipment(
        &mut c.state,
        &c.defs,
        "RUS",
        "formation.rus.2nd_guards",
        "equipment.t90",
        46,
    )
    .unwrap();
    assert_eq!(country_readiness_bps(&c.state, &c.defs, "RUS", 0), r0);
    // Modifiers from decisions apply (readiness_bonus modifier on the ledger).
    let ledger = c.state.ledger.get_mut("RUS").unwrap();
    ledger.modifiers.push(redline_campaign::state::ModifierRec {
        key: "readiness_bonus".into(),
        value: 10,
        until_tick: 100,
    });
    let r2 = country_readiness_bps(&c.state, &c.defs, "RUS", 50);
    assert!(
        r2 > r0,
        "positive readiness modifier raises factor: {r2} vs {r0}"
    );
    assert_eq!(
        country_readiness_bps(&c.state, &c.defs, "RUS", 101),
        r0,
        "expired modifier no longer applies"
    );
}

/// Issue #4: time-based formation training (new formations start at 40 and rise ≥70 in 30 days;
/// training grounds and decisions speed it up), supply following state/front supply facts,
/// fuel draining on movement orders and refilling from budget purchases, and readiness causes
/// reflecting the dynamic values.
#[test]
fn formation_dynamics_training_supply_fuel_and_resupply() {
    use redline_campaign::force::{
        FUEL_DRAIN_MOVING_PER_DAY, NEW_FORMATION_TRAINING, RESUPPLY_FUEL_CENTS_PER_POINT,
        RESUPPLY_SUPPLY_CENTS_PER_POINT, SUPPLY_ADJUST_PER_DAY, TRAINING_BASE_PER_DAY,
        formation_readiness, resupply_cost_cents,
    };
    // --- Training: new formation starts at 40, accrues 1/day → 70 after 30 days -----------
    let mut c = new_campaign(42);
    let ai = no_ai();
    let f = facts(&c);
    let fid = dispatch_value(
        &mut c.state,
        &c.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        c.state.ledger["USA"].formations[&fid].training,
        NEW_FORMATION_TRAINING
    );
    assert_eq!(NEW_FORMATION_TRAINING, 40);
    let r0 = formation_readiness(&c.state, &c.defs, "USA", &fid, 0);
    assert!(
        r0.causes
            .iter()
            .any(|k| k.key == "training" && k.value == Some(40)),
        "new formation reports its low training as a readiness cause: {:?}",
        r0.causes
    );
    advance_days(&mut c.state, &c.defs, 0, 30, &f, &ai);
    let f30 = &c.state.ledger["USA"].formations[&fid];
    assert_eq!(f30.training, 70, "40 + 30 × 1 point/day = 70");
    assert!(f30.training >= 70);
    let r30 = formation_readiness(&c.state, &c.defs, "USA", &fid, 30);
    assert!(
        r30.training_penalty < r0.training_penalty,
        "training cause penalty falls as training accrues"
    );
    // Training caps at 100.
    advance_days(&mut c.state, &c.defs, 30, 90, &f, &ai);
    assert_eq!(c.state.ledger["USA"].formations[&fid].training, 100);
    assert!(
        formation_readiness(&c.state, &c.defs, "USA", &fid, 90)
            .causes
            .iter()
            .all(|k| k.key != "training")
    );

    // --- Decisions speed training: mobilization_exercise adds training_bonus +2/day --------
    let mut cd = new_campaign(43);
    let fd = facts(&cd);
    let fid_d = dispatch_value(
        &mut cd.state,
        &cd.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    dispatch_value(
        &mut cd.state,
        &cd.defs,
        "use_decision",
        &json!({ "tag": "USA", "decision": "decision.2000.mobilization_exercise" }),
        1,
    )
    .unwrap();
    advance_days(&mut cd.state, &cd.defs, 1, 11, &fd, &ai); // 10 days at 1 + 2 = 3/day
    assert_eq!(cd.state.ledger["USA"].formations[&fid_d].training, 70);

    // --- Training grounds level from engine facts speeds training ---------------------------
    let mut cg = new_campaign(44);
    let mut fg = facts(&cg);
    fg.training_level.insert("USA".to_string(), 3);
    let fid_g = dispatch_value(
        &mut cg.state,
        &cg.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    advance_days(&mut cg.state, &cg.defs, 0, 10, &fg, &ai); // 1 + 3 = 4/day
    assert_eq!(
        cg.state.ledger["USA"].formations[&fid_g].training,
        40 + 10 * (TRAINING_BASE_PER_DAY + 3)
    );

    // --- Supply follows state/front supply facts --------------------------------------------
    let mut cs = new_campaign(45);
    let mut fs = facts(&cs);
    fs.state_supply.insert("USA".to_string(), 80);
    let fid_s = dispatch_value(
        &mut cs.state,
        &cs.defs,
        "create_formation",
        &json!({ "tag": "USA", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // 100 → 80 at 2/day = 10 days.
    advance_days(&mut cs.state, &cs.defs, 0, 10, &fs, &ai);
    assert_eq!(
        cs.state.ledger["USA"].formations[&fid_s].supply,
        100 - 10 * SUPPLY_ADJUST_PER_DAY
    );
    // Front supply takes precedence over state supply.
    fs.front_supply.insert("USA".to_string(), 40);
    advance_days(&mut cs.state, &cs.defs, 10, 30, &fs, &ai);
    assert_eq!(cs.state.ledger["USA"].formations[&fid_s].supply, 40);
    let low = formation_readiness(&cs.state, &cs.defs, "USA", &fid_s, 30);
    assert!(
        low.supply_penalty > 0
            && low
                .causes
                .iter()
                .any(|k| k.key == "supply" && k.value == Some(40)),
        "low supply propagates to readiness: {:?}",
        low.causes
    );

    // --- Fuel drains with movement orders ---------------------------------------------------
    let mut cf = new_campaign(46);
    let ff = facts(&cf);
    let fid_f = dispatch_value(
        &mut cf.state,
        &cf.defs,
        "create_formation",
        &json!({ "tag": "RUS", "template": "template.synthetic.ifv_company" }),
        0,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    dispatch_value(
        &mut cf.state,
        &cf.defs,
        "issue_order",
        &json!({
            "tag": "RUS", "unitIds": ["RUS-1-mbt"], "kind": "move",
            "x": 1_250_000, "y": 170_000
        }),
        0,
    )
    .unwrap();
    advance_days(&mut cf.state, &cf.defs, 0, 1, &ff, &ai);
    assert_eq!(
        cf.state.ledger["RUS"].formations[&fid_f].fuel,
        100 - FUEL_DRAIN_MOVING_PER_DAY
    );
    let fuel_low = formation_readiness(&cf.state, &cf.defs, "RUS", &fid_f, 1);
    assert!(
        fuel_low
            .causes
            .iter()
            .any(|k| k.key == "fuel" && k.value == Some(95)),
        "fuel drain shows as a readiness cause: {:?}",
        fuel_low.causes
    );
    // A second day drains again while the order is active.
    advance_days(&mut cf.state, &cf.defs, 1, 2, &ff, &ai);
    assert_eq!(
        cf.state.ledger["RUS"].formations[&fid_f].fuel,
        100 - 2 * FUEL_DRAIN_MOVING_PER_DAY
    );

    // --- Resupply from budget purchases restores supply/fuel and readiness ------------------
    let before = formation_readiness(&cf.state, &cf.defs, "RUS", &fid_f, 2);
    let formation_before = cf.state.ledger["RUS"].formations[&fid_f].clone();
    let expected_cost = resupply_cost_cents(&formation_before);
    assert_eq!(
        expected_cost,
        (100 - formation_before.supply) * RESUPPLY_SUPPLY_CENTS_PER_POINT
            + (100 - formation_before.fuel) * RESUPPLY_FUEL_CENTS_PER_POINT
    );
    let budget_before = budget(&cf, "RUS");
    let res = dispatch_value(
        &mut cf.state,
        &cf.defs,
        "resupply_formation",
        &json!({ "tag": "RUS", "formation": fid_f }),
        2,
    )
    .unwrap();
    assert_eq!(res["costCents"], expected_cost);
    assert_eq!(budget(&cf, "RUS"), budget_before - expected_cost);
    let after_form = &cf.state.ledger["RUS"].formations[&fid_f];
    assert_eq!((after_form.supply, after_form.fuel), (100, 100));
    let after = formation_readiness(&cf.state, &cf.defs, "RUS", &fid_f, 2);
    assert_eq!((after.supply_penalty, after.fuel_penalty), (0, 0));
    assert!(after.readiness > before.readiness);
    // Already-full resupply costs nothing; insufficient budget is rejected.
    let free = dispatch_value(
        &mut cf.state,
        &cf.defs,
        "resupply_formation",
        &json!({ "tag": "RUS", "formation": fid_f }),
        2,
    )
    .unwrap();
    assert_eq!(free["costCents"], 0);
    let poor_fid = dispatch_value(
        &mut cf.state,
        &cf.defs,
        "create_formation",
        &json!({ "tag": "RUS", "template": "template.synthetic.ifv_company" }),
        2,
    )
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    cf.state
        .ledger
        .get_mut("RUS")
        .unwrap()
        .formations
        .get_mut(&poor_fid)
        .unwrap()
        .fuel = 10;
    cf.state.ledger.get_mut("RUS").unwrap().budget_cents = 1;
    let err = dispatch_value(
        &mut cf.state,
        &cf.defs,
        "resupply_formation",
        &json!({ "tag": "RUS", "formation": poor_fid }),
        2,
    )
    .unwrap_err();
    assert_eq!(err.code, "resupply.insufficient_budget");
    assert_eq!(cf.state.ledger["RUS"].formations[&poor_fid].fuel, 10);

    // --- v3 → v4 migration clamps legacy values and loads cleanly ---------------------------
    let mut legacy: Value = serde_json::from_str(&cf.state_json()).unwrap();
    legacy["version"] = json!(3);
    {
        let files = legacy.as_object_mut().unwrap();
        // Mutate the first RUS formation in ledger JSON to out-of-range values.
        let rus = files["ledger"]["RUS"].as_object_mut().unwrap();
        let form = rus["formations"]
            .as_object_mut()
            .unwrap()
            .values_mut()
            .next()
            .unwrap();
        form["training"] = json!(140);
        form["supply"] = json!(-5);
        form["fuel"] = json!(250);
    }
    let migrated = Campaign::from_snapshot(PACK, &legacy.to_string()).unwrap();
    assert_eq!(migrated.state.version, 4);
    let first_form = migrated.state.ledger["RUS"]
        .formations
        .values()
        .next()
        .unwrap();
    assert_eq!(
        (first_form.training, first_form.supply, first_form.fuel),
        (100, 0, 100)
    );
    // Projection carries dynamic values and resupply cost for the UI.
    let proj = cf.projection_value(None);
    let form_view = proj["countries"]["RUS"]["formations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == fid_f)
        .unwrap();
    assert_eq!(form_view["training"], 42);
    assert_eq!(form_view["supply"], 100);
    assert_eq!(form_view["fuel"], 100);
    assert_eq!(form_view["resupplyCostCents"], 0);
}

/// Issue #12: dated overlays give later historical starts while 2000 starts never see future-only
/// leaders, techs, offers or events; validators reject impossible overlay dates and unknown ids.
#[test]
fn historical_start_overlays_gate_later_starts_and_validate() {
    fn pack_at(start: &str) -> String {
        let mut v: Value = serde_json::from_str(PACK).unwrap();
        v["start_date"] = Value::String(start.to_string());
        v.to_string()
    }

    let defs2000 = Definitions::from_pack_json(PACK).expect("base pack");
    assert_eq!(defs2000.start_date, "2000-01-01");
    assert_eq!(defs2000.latest_historical_date, "2000-06-30");
    assert_eq!(defs2000.manifest.start_date, "2000-01-01");
    let starts: Vec<&str> = defs2000
        .supported_starts
        .iter()
        .map(|s| s.date.as_str())
        .collect();
    assert_eq!(starts, ["2000-01-01", "2004-01-01", "2008-01-01"]);
    assert_eq!(
        defs2000.supported_starts[1].latest_historical_date,
        "2004-12-31"
    );
    assert_eq!(
        defs2000.supported_starts[2].latest_historical_date,
        "2008-12-31"
    );

    // 2000 start cannot see 2004/2008-only entries.
    assert!(!defs2000.techs.contains_key("tech.network_warfare"));
    assert!(!defs2000.techs.contains_key("tech.precision_strike"));
    assert!(!defs2000.events.contains_key("event.2004.eu_enlargement"));
    assert!(!defs2000.events.contains_key("event.2008.financial_crisis"));
    assert!(!defs2000.offers.contains_key("offer.chn.type96_export_2004"));
    assert!(
        !defs2000
            .offers
            .contains_key("offer.deu.leopard_export_2008")
    );
    assert_eq!(defs2000.countries["USA"].government.leader, "USA-leader");
    assert_eq!(defs2000.offers["offer.usa.bradley_surplus"].quantity, 15);
    assert!(
        !defs2000.countries["USA"]
            .military
            .techs
            .iter()
            .any(|t| t == "tech.network_warfare")
    );

    // 2004 overlay applies exactly the 2004 state and metadata.
    let p2004 = pack_at("2004-01-01");
    let defs2004 = Definitions::from_pack_json(&p2004).expect("2004 pack");
    assert_eq!(defs2004.start_date, "2004-01-01");
    assert_eq!(defs2004.latest_historical_date, "2004-12-31");
    assert_eq!(defs2004.manifest.start_date, "2000-01-01");
    assert!(defs2004.techs.contains_key("tech.network_warfare"));
    assert!(!defs2004.techs.contains_key("tech.precision_strike"));
    assert!(defs2004.events.contains_key("event.2004.eu_enlargement"));
    assert!(!defs2004.events.contains_key("event.2008.financial_crisis"));
    assert!(defs2004.offers.contains_key("offer.chn.type96_export_2004"));
    assert!(
        !defs2004
            .offers
            .contains_key("offer.deu.leopard_export_2008")
    );
    let usa2004 = &defs2004.countries["USA"];
    assert_eq!(usa2004.start_date, "2004-01-01");
    assert_eq!(usa2004.government.leader, "USA-leader-2004");
    assert_eq!(
        usa2004.government.party_key.as_deref(),
        Some("party.usa.republican")
    );
    assert_eq!(usa2004.parties[0].name_key, "party.usa.republican");
    assert_eq!(usa2004.start.population, 293045985);
    assert!(usa2004.start.budget_cents > defs2000.countries["USA"].start.budget_cents);
    assert!(
        usa2004
            .military
            .techs
            .iter()
            .any(|t| t == "tech.network_warfare")
    );
    assert_eq!(defs2004.offers["offer.usa.bradley_surplus"].quantity, 12);
    assert_eq!(defs2004.offers["offer.chn.type96_export_2004"].quantity, 2);
    assert!(
        usa2004
            .sources
            .iter()
            .any(|s| s.r#ref.contains("2004 historical overlay"))
    );
    // The base pack object is untouched by later-start parsing.
    assert_eq!(defs2000.countries["USA"].government.leader, "USA-leader");

    let mut c2000 = Campaign::from_pack_json(PACK, 7, 0).expect("2000 campaign");
    let mut c2004 = Campaign::from_pack_json(&p2004, 7, 1461).expect("2004 campaign");
    let p2004v = c2004.projection_value(None);
    assert_eq!(p2004v["today"], "2004-01-01");
    assert_eq!(p2004v["startDate"], "2004-01-01");
    assert_eq!(p2004v["latestHistoricalDate"], "2004-12-31");
    assert_eq!(p2004v["baseStartDate"], "2000-01-01");
    assert_eq!(p2004v["supportedStarts"].as_array().map(Vec::len), Some(3));
    let fourth = &c2004.state.ledger["USA"].formations["formation.usa.4th_mech"];
    assert_eq!(fourth.training, 100);
    assert_eq!(fourth.supply, 100);
    assert_eq!(fourth.fuel, 100);
    assert_eq!(fourth.equipment["equipment.ifv"]["equipment.bradley"], 96);
    // 2004 start does not re-fire past 2000 events and cannot resolve them.
    let eligible_usa =
        redline_campaign::events::eligible_events(&c2004.state, &c2004.defs, "USA", 1461);
    assert!(!eligible_usa.iter().any(|e| e == "event.2000.budget_review"));
    let err = redline_campaign::events::resolve_event(
        &mut c2004.state,
        &c2004.defs,
        "USA",
        "event.2000.budget_review",
        "defer",
        1461,
    )
    .unwrap_err();
    assert_eq!(err.code, "event.not_eligible");
    // 2004-dated event opens on its historical date and resolves once.
    assert_eq!(
        redline_campaign::defs::date_at(&c2004.defs, 1461 + 121),
        "2004-05-01"
    );
    let eligible_pol =
        redline_campaign::events::eligible_events(&c2004.state, &c2004.defs, "POL", 1461 + 121);
    assert!(
        eligible_pol
            .iter()
            .any(|e| e == "event.2004.eu_enlargement")
    );
    redline_campaign::events::resolve_event(
        &mut c2004.state,
        &c2004.defs,
        "POL",
        "event.2004.eu_enlargement",
        "fund",
        1461 + 121,
    )
    .expect("2004 event resolves in its window");
    assert!(
        c2004
            .state
            .events_resolved
            .contains_key("event.2004.eu_enlargement")
    );
    // Research sees 2004 techs only on a 2004 start; 2000 start gets unknown tech.
    let err = redline_campaign::intel::start_research(
        &mut c2000.state,
        &c2000.defs,
        "USA",
        "tech.network_warfare",
        0,
    )
    .unwrap_err();
    assert_eq!(err.code, "research.unknown_tech");
    redline_campaign::intel::start_research(
        &mut c2004.state,
        &c2004.defs,
        "ZAF",
        "tech.network_warfare",
        1461,
    )
    .expect("2004 start can research a 2004-gated tech it does not already hold");

    // 2008 overlay is self-contained relative to the 2000 base.
    let p2008 = pack_at("2008-01-01");
    let defs2008 = Definitions::from_pack_json(&p2008).expect("2008 pack");
    assert_eq!(defs2008.start_date, "2008-01-01");
    assert_eq!(defs2008.latest_historical_date, "2008-12-31");
    assert!(defs2008.techs.contains_key("tech.network_warfare"));
    assert!(defs2008.techs.contains_key("tech.precision_strike"));
    assert!(defs2008.events.contains_key("event.2008.financial_crisis"));
    assert!(defs2008.events.contains_key("event.2008.beijing_olympics"));
    assert!(!defs2008.events.contains_key("event.2004.eu_enlargement"));
    assert!(
        defs2008
            .offers
            .contains_key("offer.deu.leopard_export_2008")
    );
    assert!(!defs2008.offers.contains_key("offer.chn.type96_export_2004"));
    assert_eq!(
        defs2008.countries["DEU"].government.leader,
        "DEU-leader-2008"
    );
    assert_eq!(
        defs2008.countries["DEU"].parties[0].name_key,
        "party.deu.cdu"
    );
    assert_eq!(
        defs2008.countries["USA"].government.leader,
        "USA-leader-2004"
    );
    assert_eq!(
        defs2008.countries["POL"].government.leader,
        "POL-leader-2008"
    );
    assert!(
        defs2008.countries["USA"]
            .military
            .techs
            .iter()
            .any(|t| t == "tech.precision_strike")
    );
    let c2008 = Campaign::from_pack_json(&p2008, 7, 2922).expect("2008 campaign");
    let p2008v = c2008.projection_value(None);
    assert_eq!(p2008v["today"], "2008-01-01");
    assert_eq!(p2008v["latestHistoricalDate"], "2008-12-31");
    let eligible_pol08 =
        redline_campaign::events::eligible_events(&c2008.state, &c2008.defs, "POL", 2922);
    assert!(
        eligible_pol08
            .iter()
            .all(|e| !e.starts_with("event.2000.") && !e.starts_with("event.2004."))
    );

    // Validation rejects overlays dated before the base and referencing unknown ids.
    let mut bad_date: Value = serde_json::from_str(PACK).unwrap();
    for f in bad_date["files"].as_array_mut().unwrap() {
        if f["entry"] == "overlays/2004.yaml" {
            f["data"]["effective_from"] = Value::String("1999-01-01".into());
        }
    }
    let errs = Definitions::from_pack_json(&bad_date.to_string()).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.contains("overlays/2004.yaml") && e.contains("before the base start_date")),
        "{errs:?}"
    );
    let mut bad_country: Value = serde_json::from_str(PACK).unwrap();
    for f in bad_country["files"].as_array_mut().unwrap() {
        if f["entry"] == "overlays/2004.yaml" {
            f["data"]["countries"]["XXX"] = json!({"start": {"population": 1}});
        }
    }
    let errs = Definitions::from_pack_json(&bad_country.to_string()).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.contains("overlays/2004.yaml") && e.contains("country \"XXX\"")),
        "{errs:?}"
    );
    let mut bad_ref: Value = serde_json::from_str(PACK).unwrap();
    for f in bad_ref["files"].as_array_mut().unwrap() {
        if f["entry"] == "overlays/2004.yaml" {
            f["data"]["offers"][0]["model"] = Value::String("equipment.unknown".into());
        }
    }
    let errs = Definitions::from_pack_json(&bad_ref.to_string()).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.contains("overlays/2004.yaml") && e.contains("unknown equipment")),
        "{errs:?}"
    );
}

/// Issue #19: conventional missile/air-defence production, launch windows, deterministic
/// interception, satellite launch projects and the satellite intel confidence/network bonus.
#[test]
fn strategic_production_launch_interception_and_satellite_bonus() {
    use redline_campaign::strategic;

    let mut c = new_campaign(7);
    let ai = no_ai();
    // Starting inventories from the strategic pack, satellites start at zero.
    assert_eq!(c.state.strategic.air_defence["USA"]["ad.patriot"], 4);
    assert_eq!(c.state.strategic.missiles["USA"]["missile.short_range"], 12);
    assert_eq!(strategic::satellite_count(&c.state, "USA"), 0);
    assert_eq!(
        strategic::interception_chance_bps(&c.state, &c.defs, "USA", "missile.short_range"),
        8_000,
        "layered long-range batteries saturate the 80% interception cap"
    );
    assert_eq!(
        strategic::interception_chance_bps(&c.state, &c.defs, "BRA", "missile.short_range"),
        2_600
    );
    assert_eq!(
        strategic::interception_chance_bps(&c.state, &c.defs, "BRA", "missile.medium_range"),
        1_100,
        "medium-range missiles evade 1 500 bps of interception"
    );

    // Missile production: pay upfront, deliver after build_days × qty, budget never negative.
    let before = budget(&c, "USA");
    let order = dispatch_live(
        &mut c,
        "order_missile",
        json!({ "tag": "USA", "missile": "missile.short_range", "qty": 2 }),
    )
    .expect("missile order accepted");
    assert_eq!(order["dueTick"], 4);
    assert_eq!(budget(&c, "USA"), before - 2 * 250_000_000);
    tick_day(&mut c, 3, &ai);
    assert_eq!(c.state.strategic.missiles["USA"]["missile.short_range"], 12);
    assert_eq!(c.state.strategic.orders.len(), 1);
    tick_day(&mut c, 1, &ai);
    assert_eq!(c.state.strategic.missiles["USA"]["missile.short_range"], 14);
    assert!(c.state.strategic.orders.is_empty());

    // Air-defence production: BRA builds a short battery, completing after its build time.
    let ad_order = dispatch_live(
        &mut c,
        "order_air_defence",
        json!({ "tag": "BRA", "battery": "ad.cactus", "qty": 1 }),
    )
    .expect("air-defence order accepted");
    assert_eq!(ad_order["dueTick"], 34);
    tick_day(&mut c, 30, &ai);
    assert_eq!(c.state.strategic.air_defence["BRA"]["ad.cactus"], 3);
    assert_eq!(
        strategic::interception_chance_bps(&c.state, &c.defs, "BRA", "missile.short_range"),
        3_900
    );

    // Launch window, deterministic interception, stability shock and inventory spend.
    let launched = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "USA", "target": "BRA", "missile": "missile.short_range", "qty": 10 }),
    )
    .expect("strike accepted");
    assert_eq!(launched["interceptionBps"], 3_900);
    assert_eq!(launched["qty"], 10);
    let intercepted = launched["intercepted"].as_i64().unwrap();
    let hits = launched["hits"].as_i64().unwrap();
    assert_eq!(intercepted + hits, 10);
    assert_eq!(
        launched["stabilityDeltaBps"].as_i64().unwrap(),
        -(hits * 300)
    );
    assert_eq!(c.state.strategic.missiles["USA"]["missile.short_range"], 4);
    if hits > 0 {
        assert!(
            c.state
                .pending_world_effects
                .iter()
                .any(|e| { e.tag == "BRA" && e.stability_delta_bps == -(hits * 300) })
        );
    }
    let blocked = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "USA", "target": "BRA", "missile": "missile.short_range", "qty": 1 }),
    )
    .unwrap_err();
    assert_eq!(blocked.code, "strategic.launch_window");
    // Self-target, unknown weapon and insufficient inventory are rejected.
    let self_err = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "USA", "target": "USA", "missile": "missile.short_range", "qty": 1 }),
    )
    .unwrap_err();
    assert_eq!(self_err.code, "strategic.self_target");
    let unknown = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "USA", "target": "BRA", "missile": "missile.unknown", "qty": 1 }),
    )
    .unwrap_err();
    assert_eq!(unknown.code, "strategic.unknown_missile");
    let empty = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "BRA", "target": "USA", "missile": "missile.medium_range", "qty": 1 }),
    )
    .unwrap_err();
    assert_eq!(empty.code, "strategic.insufficient_missiles");
    // Launch window reopens after its configured days and the strike log projects.
    tick_day(&mut c, 2, &ai);
    let again = dispatch_live(
        &mut c,
        "launch_missile",
        json!({ "tag": "USA", "target": "BRA", "missile": "missile.short_range", "qty": 1 }),
    )
    .expect("launch window reopened");
    assert!(again["id"].as_str().unwrap().starts_with("strike."));
    let p = c.projection_value(None);
    let usa_strat = &p["countries"]["USA"]["strategic"];
    assert_eq!(usa_strat["strikes"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        p["catalog"]["strategic"]["missiles"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    // Satellite launch project: in-flight rejection, cost, completion and bonuses.
    let sat_cost = 18_000_000_000;
    let b = budget(&c, "BRA");
    dispatch_live(
        &mut c,
        "launch_satellite",
        json!({ "tag": "BRA", "program": "satellite.recon" }),
    )
    .expect("satellite launch accepted");
    assert_eq!(budget(&c, "BRA"), b - sat_cost);
    let in_flight = dispatch_live(
        &mut c,
        "launch_satellite",
        json!({ "tag": "BRA", "program": "satellite.recon" }),
    )
    .unwrap_err();
    assert_eq!(in_flight.code, "strategic.launch_in_progress");
    tick_day(&mut c, 44, &ai);
    assert_eq!(strategic::satellite_count(&c.state, "BRA"), 0);
    tick_day(&mut c, 1, &ai);
    assert_eq!(strategic::satellite_count(&c.state, "BRA"), 1);
    assert_eq!(strategic::recon_bonus_bps(&c.state, &c.defs, "BRA"), 600);
    assert_eq!(strategic::network_bonus_bps(&c.state, &c.defs, "BRA"), 200);
    assert_eq!(
        strategic::visibility_bonus_bps(&c.state, &c.defs, "BRA"),
        500
    );
    let p = c.projection_value(None);
    let bra_strat = &p["countries"]["BRA"]["strategic"];
    assert_eq!(bra_strat["satelliteCount"], 1);
    assert_eq!(bra_strat["reconBonusBps"], 600);
    assert_eq!(bra_strat["networkBonusBps"], 200);
    assert_eq!(bra_strat["visibilityBonusBps"], 500);
    assert!(
        bra_strat["launches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["status"] == "done")
    );

    // Satellite intel bonus: identical passive missions yield +6 confidence with one satellite.
    fn passive_confidence(with_satellite: bool) -> i64 {
        let mut c = new_campaign(11);
        let aid = "agency.usa.cia";
        c.state.intel.get_mut(aid).unwrap().security = 100;
        let agent = dispatch_live(&mut c, "recruit_agent", json!({ "tag": "USA" })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        if with_satellite {
            dispatch_live(
                &mut c,
                "launch_satellite",
                json!({ "tag": "USA", "program": "satellite.recon" }),
            )
            .expect("USA launch accepted");
        }
        tick_day(&mut c, 45, &no_ai());
        assert_eq!(
            strategic::satellite_count(&c.state, "USA"),
            i64::from(with_satellite)
        );
        let reports_before = c.state.intel[aid].reports.len();
        for _ in 0..10 {
            let tick = c.state.last_tick;
            let start = dispatch_value(
                &mut c.state,
                &c.defs,
                "start_mission",
                &json!({
                    "tag": "USA",
                    "mission": "mission.collection.passive",
                    "agent": agent,
                    "target": "RUS"
                }),
                tick,
            )
            .expect("passive mission starts");
            let task_id = start["id"].as_str().unwrap().to_string();
            let end = c.state.intel[aid]
                .missions
                .iter()
                .find(|m| m.id == task_id)
                .unwrap()
                .end_tick;
            let f = facts(&c);
            let from = c.state.last_tick;
            advance_days(&mut c.state, &c.defs, from, end, &f, &no_ai());
            if c.state.intel[aid].reports.len() > reports_before {
                return c.state.intel[aid].reports.last().unwrap().confidence;
            }
        }
        panic!("passive mission did not produce a report");
    }
    let base_conf = passive_confidence(false);
    let sat_conf = passive_confidence(true);
    assert_eq!(
        sat_conf - base_conf,
        6,
        "one recon satellite adds 600 bps = +6 confidence to passive reports ({base_conf} -> {sat_conf})"
    );

    // AI builds layered AD / missile reserves and fires rare packages at active war opponents.
    let mut ai_campaign = new_campaign(7);
    let tags = all_tags(&ai_campaign);
    let mut war_facts = facts(&ai_campaign);
    war_facts.at_war.push(("RUS".into(), "POL".into()));
    war_facts.at_war.push(("POL".into(), "RUS".into()));
    advance_days(
        &mut ai_campaign.state,
        &ai_campaign.defs,
        0,
        100,
        &war_facts,
        &tags,
    );
    assert!(
        ai_campaign.state.strategic.air_defence["USA"]
            .iter()
            .filter_map(|(id, q)| ai_campaign
                .defs
                .air_defence
                .get(id)
                .filter(|a| a.range_km <= 50)
                .map(|_| *q))
            .sum::<i64>()
            >= 1,
        "AI built a short-range air defence layer for the USA"
    );
    assert!(
        ai_campaign.state.strategic.missiles["BRA"]["missile.short_range"] >= 6,
        "AI replenished its missile reserve"
    );
    assert!(
        ai_campaign
            .state
            .strategic
            .strikes
            .iter()
            .any(|s| s.attacker == "RUS" || s.attacker == "POL"),
        "AI fires rare strike packages only when at war"
    );
    // Strategic state round-trips through the snapshot wrapper.
    let restored = Campaign::from_snapshot(PACK, &ai_campaign.state_json()).unwrap();
    assert_eq!(restored.state.strategic, ai_campaign.state.strategic);
}
