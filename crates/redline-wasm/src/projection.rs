//! JSON projections for the UI mirror (language-neutral keys; the UI localises at render time).
//! Nothing here enters the simulation hash or a save: projections are read-only views built on
//! demand from the authoritative world owned by the worker.

use dzygar_bridge::Session;
use redline_rules::policy::{POLICY_COUNT, POLICY_SLOTS, policy_def};
use redline_rules::{
    RedlineRules, World, airnav, crisis, diplomacy, economy, influence, nuclear, occupation,
    politics, supply, un, war,
};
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

/// Stable keys for NATO-style program status columns (0 none, 1 pending, 2 member).
pub const NATO_STATUS_KEYS: [&str; 3] = ["none", "pending", "member"];

/// Stable keys for the UN proposal motions (0..5).
pub const UN_MOTION_KEYS: [&str; 6] = [
    "unscResolution",
    "gaRaidSanctions",
    "gaDevelopment",
    "gaAscension",
    "gaUnscSeat",
    "gaBudgetRate",
];

/// Stable keys for air theatre missions (0..4).
pub const AIR_MISSION_KEYS: [&str; 5] = [
    "supremacy",
    "interdiction",
    "closeSupport",
    "strategicStrike",
    "recon",
];

/// Stable keys for naval theatre missions (0..4).
pub const NAVAL_MISSION_KEYS: [&str; 5] = ["patrol", "strike", "convoyRaid", "escort", "mineLay"];

pub(crate) fn tag_string(tag: &[u8]) -> String {
    let end = tag.iter().position(|b| *b == 0).unwrap_or(tag.len());
    String::from_utf8_lossy(&tag[..end]).into_owned()
}

fn faction_tier_key(tier: politics::FactionTier) -> &'static str {
    match tier {
        politics::FactionTier::Hostile => "hostile",
        politics::FactionTier::Negative => "negative",
        politics::FactionTier::Indifferent => "indifferent",
        politics::FactionTier::Positive => "positive",
        politics::FactionTier::Enthusiastic => "enthusiastic",
    }
}

fn un_motion_key(motion: u8) -> &'static str {
    UN_MOTION_KEYS
        .get(motion as usize)
        .copied()
        .unwrap_or("unscResolution")
}

fn subideology_key(sub: u8) -> &'static str {
    politics::SUBIDEOLOGIES
        .get(sub as usize)
        .map_or("", |d| d.key)
}

fn nato_status_key(status: u8) -> &'static str {
    NATO_STATUS_KEYS
        .get(status as usize)
        .copied()
        .unwrap_or("none")
}

fn subject_tier_key(tier: u8) -> &'static str {
    diplomacy::SUBJECT_TIER_KEYS
        .get(tier as usize)
        .copied()
        .unwrap_or("independent")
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

fn catalogs_json() -> Value {
    let groups: Vec<Value> = politics::IDEOLOGY_GROUPS
        .iter()
        .enumerate()
        .map(|(i, key)| json!({ "id": i, "key": key }))
        .collect();
    let subs: Vec<Value> = politics::SUBIDEOLOGIES
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "key": d.key,
                "group": d.group,
                "groupKey": politics::IDEOLOGY_GROUPS.get(d.group as usize).copied().unwrap_or(""),
            })
        })
        .collect();
    let laws: Vec<Value> = politics::LAWS
        .iter()
        .enumerate()
        .map(|(i, def)| {
            let stances: Vec<Value> = def
                .stances
                .iter()
                .enumerate()
                .map(|(si, st)| {
                    json!({
                        "stance": si,
                        "key": st.key,
                        "stabilityPerMonthBps": st.stability_per_month_bps,
                        "warSupportPerMonthBps": st.war_support_per_month_bps,
                    })
                })
                .collect();
            json!({
                "law": i,
                "key": def.key,
                "allowedGroupMask": def.allowed_group_mask,
                "costPp": def.cost_pp,
                "lockoutDays": def.lockout_days,
                "stances": stances,
            })
        })
        .collect();
    let factions: Vec<Value> = politics::FACTIONS
        .iter()
        .map(|f| {
            json!({
                "id": f.id,
                "key": f.key,
                "preferredGroup": f.preferred_group,
                "preferredGroupKey": politics::IDEOLOGY_GROUPS.get(f.preferred_group as usize).copied().unwrap_or(""),
            })
        })
        .collect();
    let un_motions: Vec<Value> = (0..un::PROPOSAL_MOTION_COUNT)
        .filter_map(|m| un::ProposalMotion::from_u8(m).map(|motion| (m, motion)))
        .map(|(id, motion)| {
            json!({
                "motion": id,
                "key": un_motion_key(id),
                "chamber": match motion.chamber() {
                    un::UnChamber::Unsc => "unsc",
                    un::UnChamber::Ga => "ga",
                },
                "ppCost": motion.pp_cost(),
                "cooldownDays": motion.cooldown_days(),
            })
        })
        .collect();
    let subject_tiers: Vec<Value> = (0..diplomacy::SUBJECT_TIER_COUNT)
        .map(|tier| {
            let tribute = diplomacy::subject_tribute(tier);
            json!({
                "tier": tier,
                "key": subject_tier_key(tier),
                "civilianIndustryBps": tribute.civilian_industry_bps,
                "militaryIndustryBps": tribute.military_industry_bps,
                "extraTradeBps": tribute.extra_trade_bps,
                "tradeCostReductionBps": tribute.trade_cost_reduction_bps,
                "manpowerShareBps": tribute.manpower_share_bps,
                "canDeclareWar": tribute.can_declare_war,
            })
        })
        .collect();
    let power_ranks: Vec<Value> = diplomacy::POWER_RANK_KEYS
        .iter()
        .zip(diplomacy::POWER_RANK_ORDER.iter())
        .map(|(key, rank)| json!({ "rank": rank, "key": key }))
        .collect();
    let war_rules = json!({
        "airMissions": AIR_MISSION_KEYS,
        "navalMissions": NAVAL_MISSION_KEYS,
        "airNav": {
            "missionBudgetMaxBps": airnav::MISSION_BUDGET_MAX_BPS,
            "airAttritionRateBps": airnav::AIR_ATTRITION_RATE_BPS,
            "navalAttritionRateBps": airnav::NAVAL_ATTRITION_RATE_BPS,
        },
        "nuclear": {
            "survivableCapWarheads": nuclear::NUC_SURVIVABLE_CAP_WARHEADS,
            "fractionMaxBps": nuclear::NUC_FRACTION_MAX_BPS,
            "inputWarheadCap": nuclear::NUC_INPUT_WARHEAD_CAP,
        },
        "supply": {
            "fullBps": supply::SUPPLY_FULL_BPS,
            "maxRangeHops": supply::SUPPLY_MAX_RANGE_HOPS,
            "rangeFalloffPerHopBps": supply::SUPPLY_RANGE_FALLOFF_PER_HOP_BPS,
            "depotCapacityBps": supply::SUPPLY_DEPOT_CAPACITY_BPS,
            "corridorBaseBps": supply::SUPPLY_CORRIDOR_BASE_BPS,
            "corridorRailBonusBps": supply::SUPPLY_CORRIDOR_RAIL_BONUS_BPS,
            "frontDemandBps": supply::SUPPLY_FRONT_DEMAND_BPS,
            "cutDrainPerDayBps": supply::SUPPLY_CUT_DRAIN_PER_DAY_BPS,
            "cutStrengthLossPerDay": supply::SUPPLY_CUT_STRENGTH_LOSS_PER_DAY,
            "surplusDecayPerDayBps": supply::SUPPLY_SURPLUS_DECAY_PER_DAY_BPS,
        },
        "occupation": {
            "initialControlBps": occupation::OCC_INITIAL_CONTROL_BPS,
            "initialResistanceBps": occupation::OCC_INITIAL_RESISTANCE_BPS,
            "resistanceGrowthBaseBps": occupation::OCC_RESISTANCE_GROWTH_BASE_BPS,
            "resistanceDecayBps": occupation::OCC_RESISTANCE_DECAY_BPS,
            "controlGainBps": occupation::OCC_CONTROL_GAIN_BPS,
            "controlLossBps": occupation::OCC_CONTROL_LOSS_BPS,
            "garrisonSuppressThresholdBps": occupation::OCC_GARRISON_SUPPRESS_THRESHOLD_BPS,
            "defaultGarrisonBps": occupation::OCC_DEFAULT_GARRISON_BPS,
        },
    });
    json!({
        "ideologyGroups": groups,
        "subideologies": subs,
        "laws": laws,
        "factions": factions,
        "unMotions": un_motions,
        "subjectTiers": subject_tiers,
        "natoStatuses": NATO_STATUS_KEYS,
        "powerRanks": power_ranks,
        "war": war_rules,
    })
}

fn country_slot(raw: u32, country_count: usize) -> u32 {
    let masked = raw & 0x00FF_FFFF;
    if (masked as usize) < country_count {
        masked
    } else {
        raw
    }
}

/// Full UI projection of the current world.
pub fn projection_value(session: &Session<RedlineRules>) -> Value {
    let w: &World = session.world();
    let tick = session.tick();
    let country_count = w.countries.len();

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

        // Phase 2 politics: parties, coalition, faction slots and core laws.
        let ruling_sub = c.subideology[s];
        let mut parties = Vec::new();
        for p in 0..politics::PARTY_SLOTS {
            let seats = c.party_seats_bps[s][p];
            let party_sub = c.party_subideo[s][p];
            let distance = politics::ideology_distance_bps(ruling_sub, party_sub);
            parties.push(json!({
                "slot": p,
                "subideology": party_sub,
                "subideologyKey": subideology_key(party_sub),
                "seatsBps": seats,
                "inCoalition": c.coalition_mask[s] & (1u8 << p) != 0,
                "eligible": seats >= politics::SEAT_THRESHOLD_BPS,
                "distanceBps": distance,
                "inviteCostPp": politics::coalition_invite_cost_pp(seats, distance),
                "costPaidPp": c.coalition_cost_paid[s][p],
            }));
        }
        let mut factions = Vec::new();
        for i in 0..politics::FACTION_SLOTS {
            let id = c.faction_id[s][i];
            if id != 0 {
                let opinion = c.faction_opinion[s][i];
                let def = politics::FACTIONS.get((id - 1) as usize);
                factions.push(json!({
                    "slot": i,
                    "archetype": id,
                    "key": def.map_or("", |d| d.key),
                    "preferredGroup": def.map_or(0, |d| d.preferred_group),
                    "opinion": opinion,
                    "tier": faction_tier_key(politics::faction_tier(opinion)),
                    "electionFunding": politics::faction_election_funding(opinion),
                }));
            }
        }
        let mut laws = Vec::new();
        for (law_i, def) in politics::LAWS.iter().enumerate() {
            let stance = c.law_stance[s][law_i];
            let changed = c.law_changed_tick[s][law_i];
            let (changed_tick, cooldown_until) = if changed == influence::NO_TICK {
                (Value::Null, Value::Null)
            } else {
                (
                    json!(changed),
                    json!(changed.saturating_add(def.lockout_days)),
                )
            };
            laws.push(json!({
                "law": law_i,
                "key": def.key,
                "stance": stance,
                "stanceKey": def.stances.get(stance as usize).map_or("", |st| st.key),
                "costPp": def.cost_pp,
                "lockoutDays": def.lockout_days,
                "unlocked": politics::law_unlocked(w, s, law_i),
                "changedTick": changed_tick,
                "cooldownUntil": cooldown_until,
            }));
        }
        let coalition_seats = politics::coalition_seats_bps(w, s);
        let nato_status = c.nato_status[s];
        let subject_tier = c.subject_tier[s];
        let overlord_raw = c.subject_overlord[s];
        let overlord = if overlord_raw == u32::MAX || (overlord_raw as usize) >= country_count {
            Value::Null
        } else {
            json!(overlord_raw)
        };
        let nato_blacklisted = c.nato_blacklisted[s] != 0;
        let gdp_cents = dzygar_core::div_round(c.gdp_micro[s].0, 10_000).max(1);
        let debt_gdp = redline_rules::economy::debt_to_gdp_q32(c.debt[s].0.max(0), gdp_cents);
        let interest_rate_bps = redline_rules::economy::interest_rate_bps(
            debt_gdp,
            c.policy_rate[s],
            c.threat[s],
            c.tension[s],
        )
        .0;
        let article5_active = diplomacy::article5_active(w, s, tick);
        // No warhead stockpile column exists in the merged Phase 3 slice yet; the deterrence
        // score is the rule module's exact value for the current (zero) stockpile.
        let nuclear_deterrence = nuclear::deterrence_score(0, dzygar_core::Bps(0));

        countries.push(json!({
            "slot": slot,
            "tag": tag_string(&c.tag[s]),
            "treasury": c.treasury[s].0,
            "readinessBps": c.readiness_bps[s].0,
            "trainingLevel": c.training_level[s],
            "debt": c.debt[s].0,
            "gdpMicro": c.gdp_micro[s].0,
            "debtRatioBps": debt_ratio_bps,
            "taxCorpBps": c.tax_corp[s].0,
            "taxPopBps": c.tax_pop[s].0,
            "stabilityBps": c.stability[s].0,
            "warSupportBps": c.war_support[s].0,
            "pp": c.pp[s],
            "powerRank": c.power_rank[s],
            "powerRankKey": diplomacy::power_rank_key(c.power_rank[s]),
            "policyRateBps": c.policy_rate[s].0,
            "interestRateBps": interest_rate_bps,
            "corruptionBps": c.corruption_bps[s].0,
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
            "ideologyGroup": c.ideology_group[s],
            "ideologyGroupKey": politics::IDEOLOGY_GROUPS.get(c.ideology_group[s] as usize).copied().unwrap_or(""),
            "subideology": ruling_sub,
            "subideologyKey": subideology_key(ruling_sub),
            "parties": parties,
            "coalitionMask": c.coalition_mask[s],
            "coalitionSeatsBps": coalition_seats,
            "coalitionGoverns": politics::coalition_governs_seats(coalition_seats),
            "campaignFunding": politics::campaign_funding_total(w, s),
            "factions": factions,
            "laws": laws,
            "natoStatus": nato_status,
            "natoStatusKey": nato_status_key(nato_status),
            "natoAppliedTick": c.nato_applied_tick[s],
            "natoReapplyAfter": c.nato_reapply_after[s],
            "natoBlacklisted": nato_blacklisted,
            "natoArticle5Until": c.nato_article5_until[s],
            "article5Active": article5_active,
            "unMember": c.un_member[s] != 0,
            "unScSeat": c.un_sc_seat[s],
            "unscCooldownUntil": c.unsc_cooldown_until[s],
            "gaCooldownUntil": c.ga_cooldown_until[s],
            "subjectTier": subject_tier,
            "subjectTierKey": subject_tier_key(subject_tier),
            "subjectOverlord": overlord,
            "nuclearDeterrence": nuclear_deterrence,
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
        let state_a = f.state_a[s];
        let state_b = f.state_b[s];
        let (state_supply_a, state_supply_b, network_a, network_b) = if !w.states.is_empty() {
            let sa = (state_a as usize).min(w.states.len() - 1);
            let sb = (state_b as usize).min(w.states.len() - 1);
            (
                w.states.supply_bps[sa].0,
                w.states.supply_bps[sb].0,
                supply::network_supply_bps(w, state_a, f.a[s], supply::SUPPLY_FRONT_DEMAND_BPS).0,
                supply::network_supply_bps(w, state_b, f.b[s], supply::SUPPLY_FRONT_DEMAND_BPS).0,
            )
        } else {
            (0, 0, 0, 0)
        };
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
            "stateA": state_a,
            "stateB": state_b,
            "reservesA": f.reserves_a[s],
            "reservesB": f.reserves_b[s],
            "stateSupplyA": state_supply_a,
            "stateSupplyB": state_supply_b,
            "networkSupplyA": network_a,
            "networkSupplyB": network_b,
        }));
    }

    // State-level supply / occupation view. Large synthetic worlds only expose the states
    // referenced by fronts plus occupied states so projections stay small.
    let include_all_states = w.states.len() <= 128;
    let mut state_slots: Vec<u32> = Vec::new();
    if include_all_states {
        for slot in w.state_slots.iter_alive() {
            state_slots.push(slot);
        }
    } else {
        for fslot in w.front_slots.iter_alive() {
            let s = fslot as usize;
            state_slots.push(w.fronts.state_a[s]);
            state_slots.push(w.fronts.state_b[s]);
        }
        state_slots.extend_from_slice(&w.occupied_states);
        state_slots.sort_unstable();
        state_slots.dedup();
    }
    let mut states = Vec::new();
    for state_slot in state_slots {
        let s = state_slot as usize;
        if s >= w.states.len() {
            continue;
        }
        let st = &w.states;
        let owner = country_slot(st.owner[s], country_count);
        let controller = country_slot(st.controller[s], country_count);
        states.push(json!({
            "slot": state_slot,
            "owner": owner,
            "controller": controller,
            "occupied": controller != owner,
            "supplyBps": st.supply_bps[s].0,
            "controlBps": st.control_bps[s].0,
            "resistanceBps": st.resistance_bps[s].0,
            "garrisonBps": st.garrison_bps[s].0,
            "depotBps": st.depot_bps[s].0,
            "infraBps": st.infra_bps[s].0,
            "unrestBps": st.unrest_bps[s].0,
            "terrain": st.terrain[s],
        }));
    }

    let mut edges = Vec::new();
    for slot in w.edge_slots.iter_alive() {
        let e = slot as usize;
        edges.push(json!({
            "slot": slot,
            "owner": country_slot(w.influence.owner[e], country_count),
            "target": country_slot(w.influence.target[e], country_count),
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

    // UN: at most one active proposal world-wide, plus the last result.
    let un_state = &w.un;
    let un_motion = un_state.motion;
    let un_chamber = un::ProposalMotion::from_u8(un_motion).map_or("ga", |m| match m.chamber() {
        un::UnChamber::Unsc => "unsc",
        un::UnChamber::Ga => "ga",
    });
    let un_json = json!({
        "active": un_state.active,
        "motion": un_motion,
        "motionKey": un_motion_key(un_motion),
        "chamber": un_chamber,
        "proposer": un_state.proposer,
        "target": un_state.target,
        "rateBps": un_state.rate_bps,
        "openedTick": un_state.opened_tick,
        "closesTick": un_state.closes_tick,
        "yes": un_state.yes,
        "no": un_state.no,
        "abstain": un_state.abstain,
        "p5Veto": un_state.p5_veto,
        "seatsTotal": un_state.seats_total,
        "pendingVoters": un_state.pending_voters.len(),
        "lastResultPassed": w.un_last_result_passed != 0,
        "lastResultTick": w.un_last_result_tick,
        "gaMembers": w.un_ga_members,
        "budgetRateBps": w.un_budget_rate_bps,
    });

    let mut nato_members = Vec::new();
    let mut nato_pending = Vec::new();
    let mut nato_blacklisted = Vec::new();
    for slot in w.country_slots.iter_alive() {
        let s = slot as usize;
        match w.countries.nato_status[s] {
            1 => nato_pending.push(slot),
            2 => nato_members.push(slot),
            _ => {}
        }
        if w.countries.nato_blacklisted[s] != 0 {
            nato_blacklisted.push(slot);
        }
    }
    let nato_json = json!({
        "leader": w.nato_leader,
        "members": nato_members,
        "pending": nato_pending,
        "blacklisted": nato_blacklisted,
    });

    json!({
        "tick": tick,
        "rev": session.rev(),
        "seed": session.config().seed,
        "ruleVersion": session.config().rule_version,
        "countries": countries,
        "blocs": blocs,
        "fronts": fronts,
        "states": states,
        "statesTruncated": !include_all_states,
        "occupiedStates": w.occupied_states,
        "influenceEdges": edges,
        "policyCatalog": catalog,
        "un": un_json,
        "nato": nato_json,
        "catalogs": catalogs_json(),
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
            "partySlots": politics::PARTY_SLOTS,
            "seatThresholdBps": politics::SEAT_THRESHOLD_BPS,
            "coalitionMajorityBps": politics::COALITION_MAJORITY_BPS,
            "coalitionRefundBps": politics::COALITION_REFUND_BPS,
            "factionSlots": politics::FACTION_SLOTS,
            "factionSeatPpCost": politics::FACTION_SEAT_PP_COST,
            "factionArchetypeCount": politics::FACTION_ARCHETYPE_COUNT,
            "lawCount": politics::LAW_COUNT,
            "natoApplyPpCost": diplomacy::NATO_APPLY_PP_COST,
            "natoProcessingDays": diplomacy::NATO_PROCESSING_DAYS,
            "natoReapplyCooldownDays": diplomacy::NATO_REAPPLY_COOLDOWN_DAYS,
            "natoLeavePpCost": diplomacy::NATO_LEAVE_PP_COST,
            "natoArticle5Days": diplomacy::NATO_ARTICLE5_DAYS,
            "unVotingWindowDays": un::UN_VOTING_WINDOW_DAYS,
            "unVoteCloseDay": un::UN_VOTE_CLOSE_DAY,
            "unUnscCooldownDays": un::UN_UNSC_COOLDOWN_DAYS,
            "unGaCooldownDays": un::UN_GA_COOLDOWN_DAYS,
            "unBudgetRateMinBps": un::UN_BUDGET_RATE_MIN_BPS,
            "unBudgetRateMaxBps": un::UN_BUDGET_RATE_MAX_BPS,
            "unAscensionEligibilityBps": un::UN_ASCENSION_ELIGIBILITY_BPS,
            "associatedShareGateBps": diplomacy::ASSOCIATED_SHARE_GATE_BPS,
            "makeSatellitePpCost": diplomacy::MAKE_SATELLITE_PP_COST,
            "subjectTierCount": diplomacy::SUBJECT_TIER_COUNT,
            "airMissionCount": airnav::AIR_MISSION_COUNT as u16,
            "navalMissionCount": airnav::NAVAL_MISSION_COUNT as u16,
            "missionBudgetMaxBps": airnav::MISSION_BUDGET_MAX_BPS,
            "airAttritionRateBps": airnav::AIR_ATTRITION_RATE_BPS,
            "navalAttritionRateBps": airnav::NAVAL_ATTRITION_RATE_BPS,
            "nuclearSurvivableCapWarheads": nuclear::NUC_SURVIVABLE_CAP_WARHEADS,
            "nuclearFractionMaxBps": nuclear::NUC_FRACTION_MAX_BPS,
        },
    })
}

/// Engine projection as JSON text (no campaign section); used by projection tests.
#[cfg(test)]
pub fn projection_json(session: &Session<RedlineRules>) -> String {
    projection_value(session).to_string()
}

/// Engine projection with the campaign systems projection attached as `campaign`.
pub fn projection_json_with_campaign(session: &Session<RedlineRules>, campaign: Value) -> String {
    let mut v = projection_value(session);
    if let Some(obj) = v.as_object_mut() {
        obj.insert("campaign".to_string(), campaign);
    }
    v.to_string()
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
    fn projection_exposes_phase2_politics_and_diplomacy_state() {
        let world = World::scenario_s12();
        let session = Session::<RedlineRules>::new(world, synthetic_config(42), [0u8; 32], 0);
        let p: Value = serde_json::from_str(&projection_json(&session)).unwrap();
        let usa = &p["countries"][0];
        assert_eq!(usa["ideologyGroupKey"], "conservative");
        assert_eq!(usa["subideologyKey"], "fiscal_conservative");
        assert_eq!(usa["parties"].as_array().unwrap().len(), 4);
        assert_eq!(usa["parties"][0]["inCoalition"], true);
        assert_eq!(usa["parties"][1]["inCoalition"], false);
        assert_eq!(usa["coalitionGoverns"], true);
        assert_eq!(usa["laws"].as_array().unwrap().len(), 12);
        assert_eq!(usa["laws"][0]["stance"], 1);
        assert_eq!(usa["factions"].as_array().unwrap().len(), 0);
        assert_eq!(usa["natoStatusKey"], "member");
        assert_eq!(usa["unMember"], true);
        assert_eq!(usa["unScSeat"], 1);
        assert_eq!(usa["subjectTierKey"], "independent");
        assert_eq!(usa["subjectOverlord"], Value::Null);
        assert!(usa["nuclearDeterrence"].as_u64().is_some());

        assert_eq!(p["un"]["active"], false);
        assert_eq!(p["un"]["gaMembers"], 12);
        assert_eq!(p["un"]["budgetRateBps"], 5);
        assert_eq!(p["nato"]["leader"], 0);
        assert_eq!(p["nato"]["members"].as_array().unwrap().len(), 6);
        assert_eq!(p["catalogs"]["laws"].as_array().unwrap().len(), 12);
        assert_eq!(p["catalogs"]["factions"].as_array().unwrap().len(), 23);
        assert_eq!(p["catalogs"]["subideologies"].as_array().unwrap().len(), 24);
        assert_eq!(p["catalogs"]["unMotions"].as_array().unwrap().len(), 6);
        assert_eq!(p["catalogs"]["subjectTiers"].as_array().unwrap().len(), 5);
        assert_eq!(p["constants"]["partySlots"], 4);
        assert_eq!(p["constants"]["natoApplyPpCost"], 50);
    }

    #[test]
    fn projection_exposes_phase3_war_supply_occupation_and_rules() {
        let world = World::scenario_s12();
        let session = Session::<RedlineRules>::new(world, synthetic_config(42), [0u8; 32], 0);
        let p: Value = serde_json::from_str(&projection_json(&session)).unwrap();
        let front = &p["fronts"][0];
        assert_eq!(front["stateA"], 14);
        assert_eq!(front["stateB"], 54);
        assert_eq!(front["reservesA"], 2000);
        assert_eq!(front["reservesB"], 2000);
        assert_eq!(front["stateSupplyA"], 9500);
        assert_eq!(p["states"].as_array().unwrap().len(), 60);
        assert_eq!(p["states"][0]["owner"], 0);
        assert_eq!(p["states"][0]["controller"], 0);
        assert_eq!(p["states"][0]["occupied"], false);
        assert_eq!(p["occupiedStates"].as_array().unwrap().len(), 0);
        assert_eq!(p["statesTruncated"], false);
        assert_eq!(
            p["catalogs"]["war"]["airMissions"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert_eq!(
            p["catalogs"]["war"]["navalMissions"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert_eq!(
            p["catalogs"]["war"]["nuclear"]["survivableCapWarheads"],
            500
        );
        assert_eq!(p["catalogs"]["war"]["airNav"]["airAttritionRateBps"], 400);
        assert_eq!(p["constants"]["missionBudgetMaxBps"], 10_000);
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
        assert!(p["states"].as_array().unwrap().len() >= 96);
        assert_eq!(p["statesTruncated"], true);
    }
}
