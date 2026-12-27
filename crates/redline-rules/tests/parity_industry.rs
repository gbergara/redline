//! Parity fixtures for Phase 2 Round-2 statecraft mechanics (provenance `TECH.*`,
//! `INDUSTRY.*`, `CORRUPTION.*`, `SANCTION.*`, `DECISION.*`): compiled tech/equipment/doctrine
//! catalogs, research slots/year gates/unlocks, production lines + stockpiles + resource
//! constraints, corruption leak/drift/anti-corruption drive, sanctions edges and decisions.

use dzygar_core::{Bps, Cents, Micro, Tick, div_round};
use dzygar_flow::{CommandQueue, Scheduler, advance_tick};
use redline_rules::corruption::{
    ANTI_CORRUPTION_PP_COST, ANTI_CORRUPTION_REDUCTION_BPS, ANTI_CORRUPTION_STABILITY_BPS,
    CORRUPTION_DRIFT_STEP_BPS, anti_corruption_drive, collection_efficiency_bps,
    corruption_monthly_step, corruption_target_bps,
};
use redline_rules::decisions::{
    catalog as decision_catalog, cooldown_until, decision_by_key, take_decision,
};
use redline_rules::industry::{
    PRODUCTION_BASE_EFFICIENCY_BPS, PRODUCTION_EFFICIENCY_GAIN_PER_DAY_BPS,
    PRODUCTION_EFFICIENCY_MAX_BPS, RESOURCE_START_UNITS, advance_production_day, building_id,
    daily_production, econ_catalog, set_production_line,
};
use redline_rules::sanctions::{
    SANCTION_DEFAULT_COMPLIANCE_BPS, SANCTION_KIND_ARMS_EMBARGO, SANCTION_KIND_ASSET_FREEZE,
    SANCTION_KIND_PAYMENT_CUT, SANCTION_KIND_RESEARCH, SANCTION_KIND_TRADE_CAP, SANCTION_PP_COST,
    SANCTION_RESEARCH_PENALTY_CAP_BPS, SANCTION_RESEARCH_PENALTY_PER_EDGE_BPS,
    SANCTION_TRADE_CAP_FLOOR_BPS, SANCTION_TRADE_CAP_PER_EDGE_BPS, arms_embargoed,
    asset_freeze_penalty_bps, expire, impose_sanction, payment_cut_penalty_bps,
    research_penalty_bps, trade_cap_bps,
};
use redline_rules::tech::{
    EQUIPMENT_SLOTS, TECH_SLOTS, TRAINING_LEVEL_PP_COST, advance_doctrine_month,
    advance_research_day, building_unlocked, catalog as tech_catalog, complete_tech,
    equipment_unlocked, law_unlocked, research_daily_gain_bps, set_doctrine, set_training_level,
    start_research, tech_unlocked, variant_stats,
};
use redline_rules::{
    Cmd, CountryId, RedlineRules, World, decode_world, encode_world, synthetic_config,
};

fn usa() -> CountryId {
    CountryId::new(0, 0)
}
fn chn() -> CountryId {
    CountryId::new(1, 0)
}
fn deu() -> CountryId {
    CountryId::new(3, 0)
}

fn tiny_world() -> World {
    let mut w = World::synthetic(
        redline_rules::Counts {
            nations: 2,
            states: 2,
            fronts: 1,
            event_cards: 1,
            influence_edges: 0,
        },
        7,
    );
    w.due_rows.clear();
    w.due_head = 0;
    w.dormant_cards = 0;
    w
}

#[test]
fn parity_tech_catalog_research_year_gate_slots_and_unlocks() {
    let cat = tech_catalog();
    assert_eq!(cat.techs.len(), 24);
    assert_eq!(cat.equipment.len(), 6);
    assert_eq!(cat.doctrines.len(), 7);
    assert_eq!(cat.training.len(), 4);
    assert_eq!(TECH_SLOTS, 3);
    assert_eq!(EQUIPMENT_SLOTS, 8);
    // Equipment archetypes/variants from content/tech.
    let mbt = cat.equipment(1).unwrap();
    assert_eq!(mbt.key.as_ref(), "mbt");
    assert_eq!(
        (mbt.firepower, mbt.protection, mbt.mobility),
        (800, 900, 450)
    );
    assert_eq!(variant_stats(1, 0), Some((815, 910, 455)));
    assert_eq!(variant_stats(1, 1), Some((830, 920, 460)));
    assert_eq!(variant_stats(99, 0), None);
    let mfg = cat.equipment_id("manufacturing");
    assert_eq!(mfg, None);
    assert_eq!(cat.equipment_id("ifv"), Some(2));
    assert_eq!(building_id("farm"), Some(1));
    assert_eq!(econ_catalog().commodities.len(), 12);
    assert_eq!(econ_catalog().buildings.len(), 8);

    // Tech 1 = energy_0: year 2000, 180 slot days, requires none, unlocks equipment `mbt`.
    let tech1 = cat.tech(1).unwrap();
    assert_eq!(
        research_daily_gain_bps(tech1),
        div_round(10_000, 180) as u16
    );
    assert_eq!(research_daily_gain_bps(tech1), 56);

    let mut w = World::scenario_s12();
    let tick2000 = Tick::from_ymd(2000, 1, 1).0;
    assert_eq!(start_research(&mut w, usa(), 1, tick2000), Ok(()));
    assert_eq!(
        start_research(&mut w, usa(), 1, tick2000),
        Err(dzygar_flow::RejectCode::AlreadyActive)
    );
    assert_eq!(w.countries.research_tech[0][0], 1);
    assert_eq!(w.countries.research_progress_bps[0][0], 0);
    assert_eq!(advance_research_day(&mut w, 0, tick2000), 0);
    assert_eq!(w.countries.research_progress_bps[0][0], 56);
    // 178 total days = 9968 bps; the 179th day completes and unlocks mbt (equipment id 1).
    for _ in 1..178 {
        assert_eq!(advance_research_day(&mut w, 0, tick2000), 0);
    }
    assert_eq!(w.countries.research_progress_bps[0][0], 9_968);
    assert_eq!(advance_research_day(&mut w, 0, tick2000), 1);
    assert!(tech_unlocked(&w, 0, 1));
    assert!(equipment_unlocked(&w, 0, 1));
    assert_eq!(w.countries.research_tech[0][0], 0);

    // Year gate and prerequisite gate: tech 2 = energy_1 year 2008 requires tech 1.
    let y2007 = Tick::from_ymd(2007, 12, 31).0;
    let y2008 = Tick::from_ymd(2008, 1, 1).0;
    let mut w2 = World::scenario_s12();
    assert_eq!(
        start_research(&mut w2, usa(), 2, y2008),
        Err(dzygar_flow::RejectCode::GateClosed),
        "missing prerequisite tech 1"
    );
    complete_tech(&mut w2, 0, 1);
    assert_eq!(
        start_research(&mut w2, usa(), 2, y2007),
        Err(dzygar_flow::RejectCode::GateClosed),
        "year gate 2008 not yet reached"
    );
    assert_eq!(start_research(&mut w2, usa(), 2, y2008), Ok(()));
    // Slots cap 3: fill with three roots, fourth refused.
    let mut w3 = World::scenario_s12();
    let t = Tick::from_ymd(2008, 6, 1).0;
    assert_eq!(start_research(&mut w3, usa(), 1, t), Ok(()));
    assert_eq!(start_research(&mut w3, usa(), 5, t), Ok(()));
    assert_eq!(start_research(&mut w3, usa(), 9, t), Ok(()));
    assert_eq!(
        start_research(&mut w3, usa(), 13, t),
        Err(dzygar_flow::RejectCode::SlotsFull)
    );
    assert_eq!(
        start_research(&mut w3, usa(), 999, t),
        Err(dzygar_flow::RejectCode::UnknownPolicy)
    );

    // Unlock kinds: tech 1.. equipment, building/law unlock paths via complete_tech.
    let mut w4 = World::scenario_s12();
    let applied = complete_tech(&mut w4, 0, 1);
    assert!(applied >= 1);
    assert!(equipment_unlocked(&w4, 0, 1));
    // Building/law unlock bits start empty and can be set through compile-complete paths.
    assert!(!building_unlocked(&w4, 0, 1));
    assert!(!law_unlocked(&w4, 0, 0));
    let _ = (
        PRODUCTION_BASE_EFFICIENCY_BPS,
        PRODUCTION_EFFICIENCY_MAX_BPS,
        RESOURCE_START_UNITS,
    );
}

#[test]
fn parity_tech_sanctions_research_penalty_applies_exactly() {
    let mut w = World::scenario_s12();
    let t = Tick::from_ymd(2000, 1, 1).0;
    w.countries.pp[1] = 40;
    assert_eq!(
        impose_sanction(&mut w, chn(), usa(), SANCTION_KIND_RESEARCH, 30, t),
        Ok(())
    );
    assert_eq!(start_research(&mut w, usa(), 1, t), Ok(()));
    // Base 56 bps × (1 − 500/10000) = 53.2 → 53.
    assert_eq!(advance_research_day(&mut w, 0, t), 0);
    assert_eq!(w.countries.research_progress_bps[0][0], 53);
    assert_eq!(research_penalty_bps(&w, 0, t), 500);
    // Edge expires at tick+30 and penalty returns to zero.
    assert_eq!(research_penalty_bps(&w, 0, t + 29), 500);
    assert_eq!(research_penalty_bps(&w, 0, t + 30), 0);
}

#[test]
fn parity_industry_production_lines_stockpiles_and_resource_hard_input() {
    // Atomic daily_production fixtures.
    assert_eq!(daily_production(10_000, 5_000, 10_000), (50, 10));
    assert_eq!(daily_production(5_000, 5_000, 10_000), (25, 5));
    assert_eq!(daily_production(10_000, 5_000, 5), (25, 5));
    assert_eq!(daily_production(10_000, 5_000, 0), (0, 0));
    assert_eq!(daily_production(0, 5_000, 10_000), (0, 0));
    assert_eq!(daily_production(10_000, 10_000, 10_000), (100, 10));

    let mut w = World::scenario_s12();
    // Locked equipment cannot be assigned.
    assert_eq!(
        set_production_line(&mut w, usa(), 0, 1, 10_000),
        Err(dzygar_flow::RejectCode::GateClosed)
    );
    complete_tech(&mut w, 0, 1); // unlocks mbt (equipment id 1)
    assert_eq!(set_production_line(&mut w, usa(), 0, 1, 10_000), Ok(()));
    assert_eq!(w.countries.line_equipment[0][0], 1);
    assert_eq!(w.countries.line_capacity_bps[0][0], 10_000);
    assert_eq!(
        w.countries.line_efficiency_bps[0][0],
        PRODUCTION_BASE_EFFICIENCY_BPS
    );
    assert_eq!(
        set_production_line(&mut w, usa(), 4, 1, 1_000),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    assert_eq!(
        set_production_line(&mut w, usa(), 0, 99, 1_000),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    // Day 1: full resources 10 000 → consume 10, output 50, efficiency +25.
    advance_production_day(&mut w, 0);
    assert_eq!(w.countries.stockpiles[0][0], 50);
    assert_eq!(w.countries.resources[0][0], 9_990);
    assert_eq!(
        w.countries.line_efficiency_bps[0][0],
        PRODUCTION_BASE_EFFICIENCY_BPS + PRODUCTION_EFFICIENCY_GAIN_PER_DAY_BPS
    );
    // Hard input constraint: 5 resource units → consume 5 and scale 50 → 25.
    w.countries.resources[0][0] = 5;
    advance_production_day(&mut w, 0);
    assert_eq!(w.countries.resources[0][0], 0);
    assert_eq!(w.countries.stockpiles[0][0], 75);
    // Next day no resource → zero output, efficiency still grows but stockpile unchanged.
    advance_production_day(&mut w, 0);
    assert_eq!(w.countries.stockpiles[0][0], 75);
    assert_eq!(
        w.countries.line_efficiency_bps[0][0],
        PRODUCTION_BASE_EFFICIENCY_BPS + 3 * PRODUCTION_EFFICIENCY_GAIN_PER_DAY_BPS
    );
    // Clearing the line:
    assert_eq!(set_production_line(&mut w, usa(), 0, 0, 0), Ok(()));
    assert_eq!(w.countries.line_equipment[0][0], 0);
    assert_eq!(w.countries.line_capacity_bps[0][0], 0);
}

#[test]
fn parity_tech_doctrines_and_training_thresholds() {
    let mut w = World::scenario_s12();
    assert_eq!(w.countries.training_level[0], 0);
    w.countries.doctrine_xp[0][0] = 119;
    assert_eq!(
        set_doctrine(&mut w, usa(), 0, 1),
        Err(dzygar_flow::RejectCode::GateClosed)
    );
    w.countries.doctrine_xp[0][0] = 120;
    assert_eq!(set_doctrine(&mut w, usa(), 0, 1), Ok(()));
    assert_eq!(w.countries.doctrine_axis[0][0], 1);
    assert_eq!(
        set_doctrine(&mut w, usa(), 0, 1),
        Err(dzygar_flow::RejectCode::AlreadyActive)
    );
    assert_eq!(
        set_doctrine(&mut w, usa(), 3, 0),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    assert_eq!(
        set_doctrine(&mut w, usa(), 0, 9),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    // Training level PP boundary: 19 refused, 20 accepted; invalid level refused.
    w.countries.pp[0] = 19;
    assert_eq!(
        set_training_level(&mut w, usa(), 2),
        Err(dzygar_flow::RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = TRAINING_LEVEL_PP_COST;
    assert_eq!(set_training_level(&mut w, usa(), 2), Ok(()));
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(w.countries.training_level[0], 2);
    assert_eq!(
        set_training_level(&mut w, usa(), 2),
        Err(dzygar_flow::RejectCode::AlreadyActive)
    );
    assert_eq!(
        set_training_level(&mut w, usa(), 9),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    // Monthly doctrine XP: level 2 standard = 50 xp/month to all three axes.
    let before_axis1 = w.countries.doctrine_xp[0][1];
    advance_doctrine_month(&mut w, 0);
    assert_eq!(w.countries.doctrine_xp[0][0], 170);
    assert_eq!(w.countries.doctrine_xp[0][1], before_axis1 + 50);
}

#[test]
fn parity_corruption_collection_drift_and_anti_corruption_drive() {
    assert_eq!(collection_efficiency_bps(0), 10_000);
    assert_eq!(collection_efficiency_bps(2_500), 7_500);
    assert_eq!(collection_efficiency_bps(10_000), 0);
    assert_eq!(collection_efficiency_bps(12_000), 0);
    // Target formula: (4500 − stability)/2 + max(tension − 3000, 0)/4, clamped 0..10 000.
    assert_eq!(corruption_target_bps(6_000, 0), 0);
    assert_eq!(corruption_target_bps(4_500, 3_000), 0);
    assert_eq!(corruption_target_bps(4_000, 3_200), 300);
    assert_eq!(corruption_target_bps(2_000, 4_000), 1_500);
    assert_eq!(corruption_target_bps(0, 10_000), 4_000);
    // Monthly drift step cap ±100 bps.
    assert_eq!(CORRUPTION_DRIFT_STEP_BPS, 100);
    assert_eq!(corruption_monthly_step(0, 300), 100);
    assert_eq!(corruption_monthly_step(100, 300), 200);
    assert_eq!(corruption_monthly_step(1_000, 0), 900);
    // Anti-corruption drive: 60 PP -> −500 corruption, +50 stability.
    let mut w = World::scenario_s12();
    w.countries.corruption_bps[0] = Bps(1_200);
    w.countries.pp[0] = 59;
    assert_eq!(
        anti_corruption_drive(&mut w, usa()),
        Err(dzygar_flow::RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = ANTI_CORRUPTION_PP_COST;
    let stab0 = w.countries.stability[0];
    assert_eq!(anti_corruption_drive(&mut w, usa()), Ok(()));
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(
        w.countries.corruption_bps[0],
        Bps(1_200 - ANTI_CORRUPTION_REDUCTION_BPS)
    );
    assert_eq!(
        w.countries.stability[0],
        Bps(stab0.0 + ANTI_CORRUPTION_STABILITY_BPS)
    );

    // Economy integration: 10% corruption leaks 10% of monthly revenue on the budget close.
    let arm = |corruption: i32| {
        let mut w = tiny_world();
        let c = &mut w.countries;
        c.gdp_micro[0] = Micro(10_000_000_000); // gdp_cents = 1_000_000
        c.debt[0] = Cents(0);
        c.treasury[0] = Cents(5_000);
        c.tax_corp[0] = Bps(2_000);
        c.tax_pop[0] = Bps(1_000);
        c.baseline_spend[0] = Bps(9_000);
        c.stability[0] = Bps(7_500);
        c.power_rank[0] = 0;
        c.pp[0] = 200;
        c.last_balance_bps[0] = Bps(1_000);
        c.last_spread_tick[0] = redline_rules::influence::NO_TICK;
        c.corruption_bps[0] = Bps(corruption);
        let tick = Tick::from_ymd(2024, 2, 1).0; // Thursday day 1: slot 0 monthly close
        let mut sched = Scheduler::new(tick);
        let mut q = CommandQueue::<Cmd>::new();
        let cfg = synthetic_config(42);
        advance_tick::<RedlineRules>(&mut w, &mut sched, &mut q, &cfg).unwrap();
        w
    };
    let clean = arm(0);
    assert_eq!(clean.countries.treasury[0], Cents(7_500));
    let corrupt = arm(1_000);
    // Revenue 25 000 × 0.90 = 22 500; spending 90% = 20 250; surplus = 2 250 → treasury 7 250.
    assert_eq!(corrupt.countries.treasury[0], Cents(7_250));
    assert_eq!(corrupt.countries.last_balance_bps[0], Bps(1_000));
}

#[test]
fn parity_sanction_edges_costs_duration_and_effects() {
    let mut w = World::scenario_s12();
    w.countries.pp[0] = 39;
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 30, 100),
        Err(dzygar_flow::RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = SANCTION_PP_COST;
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 0, 100),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), 5, 30, 100),
        Err(dzygar_flow::RejectCode::OutOfRange)
    );
    assert_eq!(
        impose_sanction(&mut w, usa(), usa(), 0, 30, 100),
        Err(dzygar_flow::RejectCode::InvalidTarget)
    );
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 30, 100),
        Ok(())
    );
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(w.sanctions.len(), 1);
    assert_eq!(
        w.sanctions[0].compliance_bps,
        SANCTION_DEFAULT_COMPLIANCE_BPS
    );
    assert_eq!(w.sanctions[0].until_tick, 130);
    assert_eq!(trade_cap_bps(&w, 1, 129), Bps(8_000));
    assert_eq!(trade_cap_bps(&w, 1, 130), Bps(10_000));
    assert_eq!(expire(&mut w, 129), 0);
    assert_eq!(expire(&mut w, 130), 1);
    assert!(w.sanctions.is_empty());

    // Refresh extends the latest expiry; cap/floor and research penalty caps are exact.
    let mut w = World::scenario_s12();
    for pp in w.countries.pp.iter_mut().take(12) {
        *pp = 500;
    }
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 30, 100),
        Ok(())
    );
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 60, 110),
        Ok(())
    );
    assert_eq!(w.sanctions.len(), 1);
    assert_eq!(w.sanctions[0].until_tick, 170);
    for s in 2..6u32 {
        let from = CountryId::new(s, 0);
        assert_eq!(
            impose_sanction(&mut w, from, chn(), SANCTION_KIND_TRADE_CAP, 30, 100),
            Ok(())
        );
    }
    // 5 trade-cap senders: 10 000 − 5×2 000 = 0 → floor 2 000.
    assert_eq!(trade_cap_bps(&w, 1, 100), Bps(SANCTION_TRADE_CAP_FLOOR_BPS));
    assert_eq!(SANCTION_TRADE_CAP_PER_EDGE_BPS, 2_000);
    for s in [0u32, 1, 2, 4, 5, 6, 7, 8, 9, 10] {
        let from = CountryId::new(s, 0);
        assert_eq!(
            impose_sanction(&mut w, from, deu(), SANCTION_KIND_RESEARCH, 30, 100),
            Ok(())
        );
    }
    // 10 research senders × 500 = 5 000 cap.
    assert_eq!(research_penalty_bps(&w, 3, 100), 5_000);
    assert_eq!(SANCTION_RESEARCH_PENALTY_CAP_BPS, 5_000);
    assert_eq!(SANCTION_RESEARCH_PENALTY_PER_EDGE_BPS, 500);
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_ARMS_EMBARGO, 30, 100),
        Ok(())
    );
    assert!(arms_embargoed(&w, 1, 100));
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_ASSET_FREEZE, 30, 100),
        Ok(())
    );
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_PAYMENT_CUT, 30, 100),
        Ok(())
    );
    assert_eq!(asset_freeze_penalty_bps(&w, 1, 100), 500);
    assert_eq!(payment_cut_penalty_bps(&w, 1, 100), 1_000);
}

#[test]
fn parity_decisions_catalog_ownership_visibility_pp_cooldown_and_effects() {
    let cat = decision_catalog();
    assert_eq!(cat.len(), 28);
    assert_eq!(
        decision_by_key("global_anti_corruption_drive").unwrap().id,
        28
    );
    let major = decision_by_key("usa_decision_rearm_program").unwrap();
    assert_eq!(major.cost_pp, 40);
    assert_eq!(major.cooldown_days, 60);
    let mut w = World::scenario_s12();
    // Major ownership gate: CHN cannot take the USA decision.
    w.countries.pp[1] = 500;
    assert_eq!(
        take_decision(&mut w, chn(), major.id, 100),
        Err(dzygar_flow::RejectCode::GateClosed)
    );
    // Visibility Cond: USA stability 2999 fails, 3000 passes.
    w.countries.stability[0] = Bps(2_999);
    assert_eq!(
        take_decision(&mut w, usa(), major.id, 100),
        Err(dzygar_flow::RejectCode::GateClosed)
    );
    w.countries.stability[0] = Bps(3_000);
    // PP boundary: cost−1 refused, cost accepted.
    w.countries.pp[0] = major.cost_pp - 1;
    assert_eq!(
        take_decision(&mut w, usa(), major.id, 100),
        Err(dzygar_flow::RejectCode::InsufficientPp)
    );
    w.countries.pp[0] = major.cost_pp;
    let ws0 = w.countries.war_support[0];
    let debt0 = w.countries.debt[0];
    w.countries.treasury[0] = Cents(0);
    assert_eq!(take_decision(&mut w, usa(), major.id, 100), Ok(()));
    assert_eq!(w.countries.pp[0], 0);
    assert_eq!(w.countries.war_support[0], Bps(ws0.0 + 120));
    assert_eq!(w.countries.debt[0], Cents(debt0.0 + 1_000_000));
    assert_eq!(cooldown_until(&w, 0, major.id), 100 + 60);
    // Cooldown boundary: 159 cooldown active, 160 open.
    w.countries.pp[0] = major.cost_pp;
    assert_eq!(
        take_decision(&mut w, usa(), major.id, 159),
        Err(dzygar_flow::RejectCode::CooldownActive)
    );
    assert_eq!(take_decision(&mut w, usa(), major.id, 160), Ok(()));
    assert_eq!(cooldown_until(&w, 0, major.id), 160 + 60);

    // Global decision (no major owner) visible Always: any country may take it.
    let global = decision_by_key("global_anti_corruption_drive").unwrap();
    w.countries.pp[1] = global.cost_pp;
    let stab_bra = w.countries.stability[8];
    assert_eq!(take_decision(&mut w, chn(), global.id, 10), Ok(()));
    assert_eq!(w.countries.stability[8], Bps(stab_bra.0 + 80));
    assert_eq!(
        take_decision(&mut w, chn(), 999, 10),
        Err(dzygar_flow::RejectCode::UnknownPolicy)
    );
}

#[test]
fn parity_statecraft_snapshot_round_trip_includes_new_columns() {
    let mut w = World::scenario_s12();
    complete_tech(&mut w, 0, 1);
    assert_eq!(
        start_research(&mut w, usa(), 2, Tick::from_ymd(2008, 1, 1).0),
        Ok(())
    );
    assert_eq!(set_production_line(&mut w, usa(), 0, 1, 10_000), Ok(()));
    advance_production_day(&mut w, 0);
    w.countries.corruption_bps[0] = Bps(1_234);
    w.countries.doctrine_axis[0][0] = 1;
    w.countries.doctrine_xp[0][0] = 250;
    w.countries.training_level[0] = 2;
    w.countries.pp[0] = 500;
    assert_eq!(
        impose_sanction(&mut w, usa(), chn(), SANCTION_KIND_TRADE_CAP, 30, 100),
        Ok(())
    );
    w.countries.pp[0] = 500;
    let dec = decision_by_key("usa_decision_rearm_program").unwrap();
    assert_eq!(take_decision(&mut w, usa(), dec.id, 50), Ok(()));
    // Advance a history cursor to exercise the runtime field too.
    w.history.cursor_mut(1).unwrap().state = 1;
    let bytes = encode_world(&w);
    let back = decode_world(&bytes).unwrap();
    assert_eq!(
        dzygar_world::write_hash(&w),
        dzygar_world::write_hash(&back)
    );
    assert!(equipment_unlocked(&back, 0, 1));
    assert_eq!(back.countries.research_tech[0][0], 2);
    assert_eq!(back.countries.line_equipment[0][0], 1);
    assert_eq!(back.countries.stockpiles[0][0], 50);
    assert_eq!(back.countries.corruption_bps[0], Bps(1_234));
    assert_eq!(back.countries.doctrine_xp[0][0], 250);
    assert_eq!(back.countries.training_level[0], 2);
    assert_eq!(back.sanctions.len(), 1);
    assert_eq!(back.decision_cooldowns.len(), 1);
    assert_eq!(back.history.cursor(1).unwrap().state, 1);
    let _ = deu();
}
