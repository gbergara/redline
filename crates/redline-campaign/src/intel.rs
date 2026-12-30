//! Research queue and intelligence agencies: funding, agents, networks, abstract missions,
//! counterintelligence, time-stamped reports with confidence and decaying reliability.
//! Mission outcomes use keyed integer hashes — deterministic from seed, tick and task id.

use crate::defs::{Definitions, date_at, is_date};
use crate::state::{
    CampaignState, CmdError, IntelAgent, IntelMission, IntelReport, ModifierRec,
    PendingWorldEffect, apply_bps, clamp_i64, roll_bps, roll_text,
};
use std::collections::BTreeMap;

/// Public facts the world can provide for intelligence estimates (no hidden state is stored in
/// reports; estimates are numeric bands with confidence).
#[derive(Clone, Debug, Default)]
pub struct WorldFacts {
    pub economy: BTreeMap<String, i64>,
    pub military: BTreeMap<String, i64>,
    pub diplomacy: BTreeMap<String, i64>,
    /// Front supply per belligerent country tag (0..=100), injected from the engine world.
    pub front_supply: BTreeMap<String, i64>,
    /// Engine treasury per country tag in cents (for construction affordability checks).
    pub treasury_cents: BTreeMap<String, i64>,
    /// Average state supply per country tag (0..=100) from the engine state network.
    pub state_supply: BTreeMap<String, i64>,
    /// Engine national training-ground level per country tag (0..=3).
    pub training_level: BTreeMap<String, i64>,
    /// Engine stability (bps) per country tag, mirrored for campaign approval.
    pub stability_bps: BTreeMap<String, i64>,
    /// Engine war support (bps) per country tag.
    pub war_support_bps: BTreeMap<String, i64>,
    /// Engine annual inflation (bps) per country tag.
    pub inflation_bps: BTreeMap<String, i64>,
    /// Engine theatre naval mission pool (bps, 0..=10 000) per country tag; drives transport capacity.
    pub naval_pool_bps: BTreeMap<String, i64>,
    /// Engine country tension (bps) per country tag, used as a risk surcharge during conflict.
    pub tension_bps: BTreeMap<String, i64>,
    /// Engine world tension (bps).
    pub world_tension_bps: i64,
    /// Belligerent pairs (sorted tag pairs, both directions) from active engine fronts.
    pub at_war: Vec<(String, String)>,
    /// Active engine arms-sanction pairs (seller, target).
    pub sanctioned: Vec<(String, String)>,
}

impl WorldFacts {
    /// Deterministic fallback facts derived from the pack (used by tests and when the caller has
    /// no richer source): economy = start GDP (M USD), military = initial assigned equipment,
    /// diplomacy = 50 neutral index.
    pub fn from_defs(defs: &Definitions) -> WorldFacts {
        let mut f = WorldFacts::default();
        for c in defs.countries.values() {
            f.economy.insert(c.tag.clone(), c.start.gdp_musd);
            let mut mil = 0i64;
            for form in &c.formations {
                for models in form.equipment.values() {
                    mil += models.values().sum::<i64>();
                }
            }
            f.military.insert(c.tag.clone(), mil);
            f.diplomacy.insert(c.tag.clone(), 50);
            f.stability_bps.insert(c.tag.clone(), 5_000);
            f.war_support_bps.insert(c.tag.clone(), 4_000);
            f.inflation_bps.insert(c.tag.clone(), 250);
            // Stable fallback pool derived from the pack's ports and naval bases; the engine
            // updates this from the theatre naval pool during play.
            let ports: i64 = c.regions.iter().map(|r| r.ports).sum();
            let bases: i64 = c.regions.iter().map(|r| r.naval_bases).sum();
            f.naval_pool_bps.insert(
                c.tag.clone(),
                (1_500 + ports * 60 + bases * 100).clamp(0, 10_000),
            );
            f.tension_bps.insert(c.tag.clone(), 0);
        }
        f
    }

    pub fn value(&self, target: &str, domain: &str) -> Option<i64> {
        match domain {
            "economy" => self.economy.get(target).copied(),
            "military" => self.military.get(target).copied(),
            "diplomacy" => self.diplomacy.get(target).copied(),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Research
// ---------------------------------------------------------------------------------------------

/// Daily budget cost of boosted research funding (level 2): 50,000,000 cents = $500,000.
pub const RESEARCH_BOOST_COST_CENTS: i64 = 50_000_000;
pub const RESEARCH_SPEED_BASE_BPS: i64 = 10_000;
pub const RESEARCH_LOW_FUNDING_BPS: i64 = -2_500;
pub const RESEARCH_BOOST_FUNDING_BPS: i64 = 2_500;
pub const RESEARCH_MINISTER_BPS: i64 = 1_000;
pub const RESEARCH_INTELLECT_BPS: i64 = 500;

/// Sync legacy `current` and ensure old saves have a slot list.
fn ensure_research(ledger: &mut crate::state::CountryLedger) {
    if ledger.research.slots.is_empty() {
        if let Some(current) = ledger.research.current.clone() {
            if !current.is_empty() {
                ledger.research.slots.push(current);
            }
        }
    }
    ledger.research.current = ledger.research.slots.first().cloned();
}

fn research_slot_capacity(defs: &Definitions, tag: &str) -> usize {
    defs.countries
        .get(tag)
        .map(|c| c.research_slots.clamp(1, 3) as usize)
        .unwrap_or(1)
}

/// Current campaign year from the manifest start date and tick.
pub fn campaign_year(defs: &Definitions, tick: i64) -> i64 {
    let date = date_at(defs, tick);
    date[0..4].parse().unwrap_or(2000)
}

/// Daily research speed in basis points (10,000 = 100%):
/// base 100% + research_pct modifiers (events/decisions) + finance technocrat (+10%) +
/// foreign intellect (+5%) + funding level (-25% / 0 / +25% while the daily cost is affordable).
pub fn research_speed_bps(state: &CampaignState, defs: &Definitions, tag: &str, tick: i64) -> i64 {
    let Some(ledger) = state.ledger.get(tag) else {
        return RESEARCH_SPEED_BASE_BPS;
    };
    let mut speed = RESEARCH_SPEED_BASE_BPS;
    speed = speed.saturating_add(
        crate::events::modifier_total(state, tag, "research_pct", tick).saturating_mul(100),
    );
    if crate::appointments::has_trait(defs, state, tag, "finance", "technocrat") {
        speed = speed.saturating_add(RESEARCH_MINISTER_BPS);
    }
    if crate::appointments::has_trait(defs, state, tag, "foreign", "intellect") {
        speed = speed.saturating_add(RESEARCH_INTELLECT_BPS);
    }
    match ledger.research.funding_level {
        0 => speed = speed.saturating_add(RESEARCH_LOW_FUNDING_BPS),
        2 if ledger.budget_cents >= RESEARCH_BOOST_COST_CENTS => {
            speed = speed.saturating_add(RESEARCH_BOOST_FUNDING_BPS)
        }
        _ => {}
    }
    speed.clamp(2_500, 20_000)
}

pub fn set_research_funding(
    state: &mut CampaignState,
    _defs: &Definitions,
    tag: &str,
    level: i64,
) -> Result<serde_json::Value, CmdError> {
    if !(0..=2).contains(&level) {
        return Err(CmdError::new("research.bad_funding_level", tag));
    }
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    ledger.research.funding_level = level;
    state.push_log(
        state.last_tick,
        Some(tag),
        "research.funding",
        &[("level", level.to_string())],
    );
    Ok(serde_json::json!({ "ok": true, "fundingLevel": level }))
}

pub fn start_research(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    tech_id: &str,
    tick: i64,
) -> Result<(), CmdError> {
    let Some(tech) = defs.techs.get(tech_id) else {
        return Err(CmdError::new("research.unknown_tech", tech_id));
    };
    let Some(ledger) = state.ledger.get(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    if ledger.techs.iter().any(|t| t == tech_id) {
        return Err(CmdError::new("research.already_completed", tech_id));
    }
    if tech.year > campaign_year(defs, tick) {
        return Err(CmdError::new("research.year_locked", tech_id));
    }
    for p in &tech.prerequisites {
        if !ledger.techs.iter().any(|t| t == p) {
            return Err(CmdError::new("research.prerequisite_missing", p));
        }
    }
    let cap = research_slot_capacity(defs, tag);
    let ledger = state.ledger.get_mut(tag).expect("checked");
    ensure_research(ledger);
    if ledger.research.slots.iter().any(|t| t == tech_id) {
        return Err(CmdError::new("research.already_active", tech_id));
    }
    if ledger.research.slots.len() >= cap {
        return Err(CmdError::new("research.slots_full", tech_id));
    }
    ledger.research.slots.push(tech_id.to_string());
    ledger
        .research
        .progress
        .entry(tech_id.to_string())
        .or_insert(0);
    ledger
        .research
        .credit_bps
        .entry(tech_id.to_string())
        .or_insert(0);
    ledger.research.current = ledger.research.slots.first().cloned();
    state.push_log(
        tick,
        Some(tag),
        "research.started",
        &[("tech", tech_id.to_string())],
    );
    Ok(())
}

pub fn research_progress(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    tech_id: &str,
) -> Result<(), CmdError> {
    if !defs.techs.contains_key(tech_id) {
        return Err(CmdError::new("research.unknown_tech", tech_id));
    }
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    ledger
        .research
        .progress
        .entry(tech_id.to_string())
        .or_insert(0);
    Ok(())
}

/// Apply `research_progress` effects (events/decisions) to the first active project.
pub fn add_research_progress(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    bonus_days: i64,
) {
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return;
    };
    ensure_research(ledger);
    let Some(current) = ledger.research.slots.first().cloned() else {
        return;
    };
    let Some(tech) = defs.techs.get(&current) else {
        return;
    };
    let entry = ledger.research.progress.entry(current.clone()).or_insert(0);
    *entry += bonus_days.max(0);
    if *entry >= tech.days {
        finish_research(ledger, &current);
    }
}

fn finish_research(ledger: &mut crate::state::CountryLedger, tech_id: &str) {
    if !ledger.techs.iter().any(|t| t == tech_id) {
        ledger.techs.push(tech_id.to_string());
    }
    ledger.research.slots.retain(|t| t != tech_id);
    ledger.research.credit_bps.remove(tech_id);
    ledger.research.current = ledger.research.slots.first().cloned();
}

/// Advance one day of research in every active slot for every country (sorted by tag).
pub fn step_research(state: &mut CampaignState, defs: &Definitions, tick: i64) {
    let tags: Vec<String> = state.ledger.keys().cloned().collect();
    for tag in tags {
        let speed = research_speed_bps(state, defs, &tag, tick);
        let pay_boost = state
            .ledger
            .get(&tag)
            .map(|l| l.research.funding_level == 2 && l.budget_cents >= RESEARCH_BOOST_COST_CENTS)
            .unwrap_or(false);
        let Some(ledger) = state.ledger.get_mut(&tag) else {
            continue;
        };
        if pay_boost {
            ledger.budget_cents = ledger
                .budget_cents
                .saturating_sub(RESEARCH_BOOST_COST_CENTS);
        }
        ensure_research(ledger);
        let slots = ledger.research.slots.clone();
        let mut completed: Vec<String> = Vec::new();
        for tech_id in slots {
            let Some(tech) = defs.techs.get(&tech_id) else {
                completed.push(tech_id);
                continue;
            };
            let credit = ledger
                .research
                .credit_bps
                .entry(tech_id.clone())
                .or_insert(0);
            *credit = credit.saturating_add(speed);
            let progress = ledger.research.progress.entry(tech_id.clone()).or_insert(0);
            while *credit >= 10_000 && *progress < tech.days {
                *credit -= 10_000;
                *progress += 1;
            }
            if *progress >= tech.days {
                completed.push(tech_id);
            }
        }
        for tech_id in completed {
            finish_research(ledger, &tech_id);
        }
        ledger.research.current = ledger.research.slots.first().cloned();
    }
}

// ---------------------------------------------------------------------------------------------
// Intelligence
// ---------------------------------------------------------------------------------------------

// Intelligence depth constants (issue #11). FormulaIds:
// `CAMPAIGN.INTEL_MISSIONS`, `CAMPAIGN.INTEL_UPGRADE`.
pub const INFILTRATION_BASE_NETWORK: i64 = 12;
pub const MOLE_NETWORK_BONUS: i64 = 5;
pub const MOLE_MAX_PER_TARGET: i64 = 3;
pub const SABOTAGE_EFFICIENCY_LOSS_BPS: i64 = 3_000;
pub const SABOTAGE_EFFICIENCY_FLOOR_BPS: i64 = 1_000;
pub const SABOTAGE_STOCKPILE_BASE: i64 = 3;
pub const PROPAGANDA_STABILITY_BASE_BPS: i64 = 300;
pub const PROPAGANDA_READINESS_BASE: i64 = 6;
pub const PROPAGANDA_DAYS: i64 = 14;
pub const PASSIVE_CONFIDENCE_PENALTY: i64 = 5;

pub const AGENCY_MAX_UPGRADE: i64 = 3;
pub const AGENCY_UPGRADE_COSTS: [i64; 3] = [800_000_000, 1_600_000_000, 2_600_000_000];
pub const AGENCY_UPGRADE_DAYS: [i64; 3] = [30, 45, 60];
pub const AGENCY_UPGRADE_SUCCESS_BONUS_BPS: [i64; 3] = [400, 800, 1_200];
pub const AGENCY_UPGRADE_SECURITY_BONUS: i64 = 8;
pub const DOUBLE_AGENT_COST_CENTS: i64 = 100_000_000;
pub const DOUBLE_AGENT_SUCCESS_BONUS_BPS: i64 = 800;
pub const DOUBLE_AGENT_EXPOSURE_BPS: i64 = 6_000;

pub fn upgrade_cost_cents(level: i64) -> Option<i64> {
    if (0..AGENCY_MAX_UPGRADE).contains(&level) {
        Some(AGENCY_UPGRADE_COSTS[level as usize])
    } else {
        None
    }
}

pub fn upgrade_days(level: i64) -> Option<i64> {
    if (0..AGENCY_MAX_UPGRADE).contains(&level) {
        Some(AGENCY_UPGRADE_DAYS[level as usize])
    } else {
        None
    }
}

pub fn upgrade_bonus_bps(level: i64) -> i64 {
    if level <= 0 {
        0
    } else if level > AGENCY_MAX_UPGRADE {
        AGENCY_UPGRADE_SUCCESS_BONUS_BPS[AGENCY_MAX_UPGRADE as usize - 1]
    } else {
        AGENCY_UPGRADE_SUCCESS_BONUS_BPS[level as usize - 1]
    }
}

/// `upgrade_agency` — pay budget and wait campaign days for the next agency upgrade level.
/// FormulaId: `CAMPAIGN.INTEL_UPGRADE`.
pub fn upgrade_agency(state: &mut CampaignState, tag: &str, tick: i64) -> Result<(), CmdError> {
    let (level, cost, days) = {
        let (agency, ledger) = agency_country(state, tag)?;
        if agency.upgrade_ends_tick.is_some() {
            return Err(CmdError::new("intel.upgrade_in_progress", &agency.id));
        }
        let level = agency.upgrade_level;
        let Some(cost) = upgrade_cost_cents(level) else {
            return Err(CmdError::new("intel.upgrade_max", tag));
        };
        if ledger.budget_cents < cost {
            return Err(CmdError::new(
                "budget.insufficient",
                &format!("need {cost}, have {}", ledger.budget_cents),
            ));
        }
        let days = upgrade_days(level).unwrap_or(30);
        ledger.budget_cents -= cost;
        agency.upgrade_ends_tick = Some(tick + days);
        (level, cost, days)
    };
    state.push_log(
        tick,
        Some(tag),
        "intel.upgrade_started",
        &[
            ("level", (level + 1).to_string()),
            ("cost", cost.to_string()),
            ("days", days.to_string()),
        ],
    );
    Ok(())
}

/// `turn_double_agent` — recruit a compromised agent back as a double agent for 1M cents: the
/// agent becomes idle with lower exposure and higher success on future missions.
pub fn turn_double_agent(
    state: &mut CampaignState,
    tag: &str,
    agent_id: &str,
    tick: i64,
) -> Result<(), CmdError> {
    {
        let (agency, ledger) = agency_country(state, tag)?;
        let Some(agent) = agency.agents.iter_mut().find(|a| a.id == agent_id) else {
            return Err(CmdError::new("intel.unknown_agent", agent_id));
        };
        if agent.status != "compromised" {
            return Err(CmdError::new("intel.not_compromised", agent_id));
        }
        if ledger.budget_cents < DOUBLE_AGENT_COST_CENTS {
            return Err(CmdError::new(
                "budget.insufficient",
                &format!(
                    "need {DOUBLE_AGENT_COST_CENTS}, have {}",
                    ledger.budget_cents
                ),
            ));
        }
        ledger.budget_cents -= DOUBLE_AGENT_COST_CENTS;
        agent.status = "idle".into();
        agent.mission_id = None;
        agent.double_agent = true;
    }
    state.push_log(
        tick,
        Some(tag),
        "intel.double_agent",
        &[("agent", agent_id.to_string())],
    );
    Ok(())
}

fn agency_country<'a>(
    state: &'a mut CampaignState,
    tag: &str,
) -> Result<
    (
        &'a mut crate::state::AgencyState,
        &'a mut crate::state::CountryLedger,
    ),
    CmdError,
> {
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    let Some(aid) = ledger.agency_id.clone() else {
        return Err(CmdError::new("intel.no_agency", tag));
    };
    let Some(agency) = state.intel.get_mut(&aid) else {
        return Err(CmdError::new("intel.no_agency", &aid));
    };
    Ok((agency, ledger))
}

pub fn set_funding(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    level: i64,
) -> Result<(), CmdError> {
    if !defs.funding.iter().any(|f| f.level == level) {
        return Err(CmdError::new(
            "intel.unknown_funding_level",
            &level.to_string(),
        ));
    }
    let (agency, _ledger) = agency_country(state, tag)?;
    agency.funding_level = level;
    Ok(())
}

/// Recruit an agent: 1.5M cents, max 6 agents, skill 1..3 derived deterministically from the code.
pub fn recruit_agent(state: &mut CampaignState, tag: &str, tick: i64) -> Result<String, CmdError> {
    const RECRUIT_COST_CENTS: i64 = 150_000_000;
    let (agency, ledger) = agency_country(state, tag)?;
    if agency.agents.len() >= 6 {
        return Err(CmdError::new("intel.agent_limit", ""));
    }
    if ledger.budget_cents < RECRUIT_COST_CENTS {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {RECRUIT_COST_CENTS}, have {}", ledger.budget_cents),
        ));
    }
    ledger.budget_cents -= RECRUIT_COST_CENTS;
    agency.seq += 1;
    let id = format!("agent.{}", agency.seq);
    let code = format!("A-{:02}", agency.seq);
    let skill = 1 + roll_text(&format!("{}:{id}", agency.id), 11) % 3;
    agency.agents.push(IntelAgent {
        id: id.clone(),
        code,
        skill,
        status: "idle".into(),
        mission_id: None,
        double_agent: false,
    });
    state.push_log(tick, Some(tag), "intel.recruited", &[("agent", id.clone())]);
    Ok(id)
}

pub fn start_mission(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    mission_id: &str,
    agent_id: Option<String>,
    target_tag: Option<String>,
    tick: i64,
) -> Result<String, CmdError> {
    let Some(mission) = defs.missions.get(mission_id) else {
        return Err(CmdError::new("intel.unknown_mission", mission_id));
    };
    let target = match mission.domain.as_str() {
        "counterintel" => tag.to_string(),
        _ => target_tag.ok_or_else(|| CmdError::new("intel.target_required", ""))?,
    };
    if !defs.countries.contains_key(&target) {
        return Err(CmdError::new("country.unknown", &target));
    }
    if mission.domain != "counterintel" && target == tag {
        return Err(CmdError::new("intel.target_self", &target));
    }
    let target_security = state
        .ledger
        .get(&target)
        .and_then(|l| l.agency_id.clone())
        .and_then(|aid| state.intel.get(&aid))
        .map(|a| a.security)
        .unwrap_or(0);
    let (agency, ledger) = agency_country(state, tag)?;
    if ledger.budget_cents < mission.cost_cents {
        return Err(CmdError::new(
            "budget.insufficient",
            &format!("need {}, have {}", mission.cost_cents, ledger.budget_cents),
        ));
    }
    let agent_index = match agent_id {
        Some(id) => agency
            .agents
            .iter()
            .position(|a| a.id == id)
            .ok_or_else(|| CmdError::new("intel.unknown_agent", &id))?,
        None => agency
            .agents
            .iter()
            .position(|a| a.status == "idle")
            .ok_or_else(|| CmdError::new("intel.no_idle_agent", ""))?,
    };
    if agency.agents[agent_index].status != "idle" {
        return Err(CmdError::new(
            "intel.agent_busy",
            &agency.agents[agent_index].id,
        ));
    }
    let double_agent = agency.agents[agent_index].double_agent;
    ledger.budget_cents -= mission.cost_cents;
    agency.seq += 1;
    let task_id = format!("task.{}", agency.seq);
    let base_exposure = clamp_i64(
        mission.exposure_bps
            + if mission.domain == "counterintel" {
                0
            } else {
                target_security / 2
            },
        0,
        9_500,
    );
    let exposure = if double_agent {
        clamp_i64(
            apply_bps(base_exposure, DOUBLE_AGENT_EXPOSURE_BPS),
            0,
            9_500,
        )
    } else {
        base_exposure
    };
    agency.agents[agent_index].status = "assigned".into();
    agency.agents[agent_index].mission_id = Some(task_id.clone());
    agency.missions.push(IntelMission {
        id: task_id.clone(),
        mission_id: mission.id.clone(),
        agent_id: agency.agents[agent_index].id.clone(),
        target_tag: target.clone(),
        start_tick: tick,
        end_tick: tick + mission.duration_days.max(1),
        status: "active".into(),
        exposure_bps: exposure,
        outcome: None,
        report_id: None,
    });
    if agency.missions.len() > 48 {
        let drop = agency.missions.len() - 48;
        agency.missions.drain(0..drop);
    }
    state.push_log(
        tick,
        Some(tag),
        "intel.mission_started",
        &[("mission", mission.id.clone()), ("target", target.clone())],
    );
    Ok(task_id)
}

/// Reliability of a report at `tick`: decays linearly to 10% of its confidence after 90 days
/// (never below 5). Older reports are less trustworthy.
pub fn report_reliability(report: &IntelReport, tick: i64) -> i64 {
    let age = (tick - report.tick).max(0);
    if age >= 90 {
        return (report.confidence / 10).max(5);
    }
    clamp_i64(report.confidence * (90 - age) / 90, 5, 100)
}

/// Confidence and estimate band width both improve with network strength, agent skill, funding
/// and security. `truth` is the hidden value and is never stored in the report.
pub fn estimate_band(truth: i64, confidence: i64) -> (i64, i64) {
    let err = (truth.abs() * (100 - confidence) * 6) / 1000 + 1;
    (truth - err, truth + err)
}

pub fn confidence_for(network: i64, skill: i64, funding_level: i64, security: i64) -> i64 {
    clamp_i64(
        30 + network / 3 + skill * 8 + funding_level * 5 + security / 5,
        10,
        95,
    )
}

/// Resolve missions whose end day has arrived, settle exposure/counterintelligence, and pay
/// agency running costs. Deterministic given (seed, tick, agency/agent/mission ids, facts).
pub fn step_intel(state: &mut CampaignState, defs: &Definitions, tick: i64, facts: &WorldFacts) {
    let agency_ids: Vec<String> = state.intel.keys().cloned().collect();
    for aid in agency_ids {
        // Daily funding cost.
        let (funding_level, tag) = match state.intel.get(&aid) {
            Some(a) => (a.funding_level, a.tag.clone()),
            None => continue,
        };
        if let Some(fl) = defs.funding.iter().find(|f| f.level == funding_level) {
            if fl.daily_cost_cents > 0 {
                let budget = state.ledger.get(&tag).map(|l| l.budget_cents).unwrap_or(0);
                if budget >= fl.daily_cost_cents {
                    if let Some(ledger) = state.ledger.get_mut(&tag) {
                        ledger.budget_cents -= fl.daily_cost_cents;
                    }
                } else if let Some(agency) = state.intel.get_mut(&aid) {
                    agency.funding_level = 0;
                }
            }
        }
        // Complete a funded agency upgrade when its days have elapsed.
        let upgrade_due = state
            .intel
            .get(&aid)
            .and_then(|a| a.upgrade_ends_tick)
            .is_some_and(|end| end <= tick);
        if upgrade_due {
            let mut new_level = 0i64;
            if let Some(a) = state.intel.get_mut(&aid) {
                a.upgrade_ends_tick = None;
                a.upgrade_level = (a.upgrade_level + 1).min(AGENCY_MAX_UPGRADE);
                a.security = (a.security + AGENCY_UPGRADE_SECURITY_BONUS).min(100);
                new_level = a.upgrade_level;
            }
            state.push_log(
                tick,
                Some(&tag),
                "intel.upgraded",
                &[("level", new_level.to_string())],
            );
        }
        // Resolve due missions (stable order by id).
        let due: Vec<String> = state
            .intel
            .get(&aid)
            .map(|a| {
                a.missions
                    .iter()
                    .filter(|m| m.status == "active" && m.end_tick <= tick)
                    .map(|m| m.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for task_id in due {
            resolve_mission(state, defs, &aid, &task_id, tick, facts);
        }
    }
}

fn resolve_mission(
    state: &mut CampaignState,
    defs: &Definitions,
    agency_id: &str,
    task_id: &str,
    tick: i64,
    facts: &WorldFacts,
) {
    let Some(agency) = state.intel.get(agency_id).cloned() else {
        return;
    };
    let Some(task) = agency.missions.iter().find(|m| m.id == task_id).cloned() else {
        return;
    };
    let Some(mission) = defs.missions.get(&task.mission_id).cloned() else {
        return;
    };
    let Some(agent_index) = agency.agents.iter().position(|a| a.id == task.agent_id) else {
        return;
    };
    let agent = agency.agents[agent_index].clone();
    let recon_bonus = crate::strategic::recon_bonus_bps(state, defs, &agency.tag);
    let network_bonus = crate::strategic::network_bonus_bps(state, defs, &agency.tag);
    let seed = state.seed as i64;
    let task_num: i64 = task_id.trim_start_matches("task.").parse().unwrap_or(0);
    let funding_bonus = defs
        .funding
        .iter()
        .find(|f| f.level == agency.funding_level)
        .map(|f| f.success_bonus_bps)
        .unwrap_or(0);
    let raw_network = agency.networks.get(&task.target_tag).copied().unwrap_or(0);
    let moles = agency
        .moles
        .get(&task.target_tag)
        .copied()
        .unwrap_or(0)
        .min(MOLE_MAX_PER_TARGET);
    let network = (raw_network + moles * MOLE_NETWORK_BONUS).min(100);
    let target_security = if task.target_tag == agency.tag {
        0
    } else {
        state
            .ledger
            .get(&task.target_tag)
            .and_then(|l| l.agency_id.clone())
            .and_then(|id| state.intel.get(&id))
            .map(|a| a.security)
            .unwrap_or(0)
    };
    let double_bonus = if agent.double_agent {
        DOUBLE_AGENT_SUCCESS_BONUS_BPS
    } else {
        0
    };
    let chance = clamp_i64(
        5_500
            + agent.skill * 800
            + funding_bonus
            + upgrade_bonus_bps(agency.upgrade_level)
            + double_bonus
            + network / 4
            + recon_bonus
            - target_security / 3
            + agency.security,
        500,
        9_500,
    );
    let success_roll = roll_bps(&[seed, tick, task_num, 17]);
    let detect_roll = roll_bps(&[seed, tick, task_num, 53]);
    let caught_chance = clamp_i64(task.exposure_bps / 2 - agency.security, 0, 6_000);
    let caught = detect_roll < caught_chance;

    let mut report_id: Option<String> = None;
    let outcome;
    if caught {
        outcome = "compromised".to_string();
        if let Some(a) = state.intel.get_mut(agency_id) {
            if let Some(ag) = a.agents.get_mut(agent_index) {
                ag.status = "compromised".into();
                ag.mission_id = None;
                ag.double_agent = false;
            }
        }
    } else if success_roll < chance {
        outcome = "success".to_string();
        match mission.domain.as_str() {
            "network" => {
                let gain = 8 + agent.skill * 2 + (success_roll % 5);
                let gain = if network_bonus > 0 {
                    apply_bps(gain, 10_000 + network_bonus)
                } else {
                    gain
                };
                if let Some(a) = state.intel.get_mut(agency_id) {
                    let cur = a.networks.get(&task.target_tag).copied().unwrap_or(0);
                    a.networks
                        .insert(task.target_tag.clone(), (cur + gain).min(100));
                }
            }
            "infiltration" => {
                // Persistent network boost plus a placed mole (capped per target). Moles add
                // +5 effective network on that target and can be swept by counterintelligence.
                let gain = INFILTRATION_BASE_NETWORK + agent.skill * 3 + (success_roll % 5);
                let gain = if network_bonus > 0 {
                    apply_bps(gain, 10_000 + network_bonus)
                } else {
                    gain
                };
                if let Some(a) = state.intel.get_mut(agency_id) {
                    let cur = a.networks.get(&task.target_tag).copied().unwrap_or(0);
                    a.networks
                        .insert(task.target_tag.clone(), (cur + gain).min(100));
                    let current_moles = a.moles.get(&task.target_tag).copied().unwrap_or(0);
                    if current_moles < MOLE_MAX_PER_TARGET {
                        a.moles.insert(task.target_tag.clone(), current_moles + 1);
                    }
                }
            }
            "counterintel" => {
                let gain = 8 + agent.skill * 2 + agency.upgrade_level * 2;
                let sweep_roll = roll_bps(&[seed, tick, task_num, 91]);
                if let Some(a) = state.intel.get_mut(agency_id) {
                    a.security = (a.security + gain).min(100);
                    // A sweep can expose one compromised agent; burning them removes their exposure.
                    if sweep_roll % 2 == 0 {
                        if let Some(target) =
                            a.agents.iter_mut().find(|x| x.status == "compromised")
                        {
                            target.status = "burned".into();
                        }
                    }
                }
                // A successful sweep detects and removes one foreign mole placed in our country.
                let own_tag = agency.tag.clone();
                let foreign_ids: Vec<String> = state.intel.keys().cloned().collect();
                let mut exposed_owner: Option<String> = None;
                for other_id in foreign_ids {
                    if other_id == agency_id {
                        continue;
                    }
                    let has_mole = state
                        .intel
                        .get(&other_id)
                        .and_then(|a| a.moles.get(&own_tag))
                        .copied()
                        .unwrap_or(0)
                        > 0;
                    if has_mole {
                        if let Some(other) = state.intel.get_mut(&other_id) {
                            let cur = other.moles.get(&own_tag).copied().unwrap_or(0);
                            if cur <= 1 {
                                other.moles.remove(&own_tag);
                            } else {
                                other.moles.insert(own_tag.clone(), cur - 1);
                            }
                        }
                        exposed_owner = Some(other_id);
                        break;
                    }
                }
                if let Some(owner) = exposed_owner {
                    state.push_log(
                        tick,
                        Some(&agency.tag),
                        "intel.mole_exposed",
                        &[("agency", owner)],
                    );
                }
            }
            "sabotage" => {
                let damage = SABOTAGE_STOCKPILE_BASE + agent.skill + (success_roll % 4);
                let mut removed = 0i64;
                let mut model_hit = String::new();
                if let Some(target_ledger) = state.ledger.get_mut(&task.target_tag) {
                    if let Some((model, qty)) =
                        target_ledger.stockpile.iter_mut().find(|(_, q)| **q > 0)
                    {
                        let take = (*qty).min(damage);
                        *qty -= take;
                        removed = take;
                        model_hit = model.clone();
                    }
                }
                let mut lines_hit = 0i64;
                for line in state.lines.values_mut() {
                    if line.tag == task.target_tag && line.active {
                        let next = (line.efficiency_bps - SABOTAGE_EFFICIENCY_LOSS_BPS)
                            .max(SABOTAGE_EFFICIENCY_FLOOR_BPS);
                        if next < line.efficiency_bps {
                            line.efficiency_bps = next;
                            lines_hit += 1;
                        }
                    }
                }
                state.push_log(
                    tick,
                    Some(&agency.tag),
                    "intel.sabotage",
                    &[
                        ("target", task.target_tag.clone()),
                        ("model", model_hit),
                        ("qty", removed.to_string()),
                        ("lines", lines_hit.to_string()),
                    ],
                );
            }
            "propaganda" => {
                // Real engine stability shock (drained by the wasm tick loop) plus a temporary
                // campaign readiness penalty representing the war-support hit.
                let stability_delta = -(PROPAGANDA_STABILITY_BASE_BPS + agent.skill * 100);
                let readiness_penalty = -(PROPAGANDA_READINESS_BASE + agent.skill * 2);
                if let Some(target_ledger) = state.ledger.get_mut(&task.target_tag) {
                    target_ledger.modifiers.push(ModifierRec {
                        key: "readiness_bonus".into(),
                        value: readiness_penalty,
                        until_tick: tick + PROPAGANDA_DAYS,
                    });
                }
                state.pending_world_effects.push(PendingWorldEffect {
                    tag: task.target_tag.clone(),
                    stability_delta_bps: stability_delta,
                });
                state.push_log(
                    tick,
                    Some(&agency.tag),
                    "intel.propaganda",
                    &[
                        ("target", task.target_tag.clone()),
                        ("stability", stability_delta.to_string()),
                    ],
                );
            }
            "passive" => {
                // Low-risk standing collection yields both economic and military estimates.
                for domain in ["economy", "military"] {
                    if let Some(truth) = facts.value(&task.target_tag, domain) {
                        let confidence = (confidence_for(
                            network,
                            agent.skill,
                            agency.funding_level,
                            agency.security,
                        ) + recon_bonus / 100
                            - PASSIVE_CONFIDENCE_PENALTY)
                            .clamp(10, 95);
                        let (low, high) = estimate_band(truth, confidence);
                        let seq = state.seq + 1;
                        state.seq = seq;
                        let rid = format!("report.{seq}");
                        let report = IntelReport {
                            id: rid.clone(),
                            target_tag: task.target_tag.clone(),
                            domain: domain.to_string(),
                            tick,
                            low,
                            high,
                            confidence,
                            unit: if domain == "economy" {
                                "musd".into()
                            } else {
                                "index".into()
                            },
                        };
                        if let Some(a) = state.intel.get_mut(agency_id) {
                            a.reports.push(report);
                            if a.reports.len() > 80 {
                                let drop = a.reports.len() - 80;
                                a.reports.drain(0..drop);
                            }
                        }
                        if report_id.is_none() {
                            report_id = Some(rid);
                        }
                    }
                }
            }
            _ => {
                // Gather: build a time-stamped estimate band from the true value (never stored).
                if let Some(truth) = facts.value(&task.target_tag, &mission.domain) {
                    let confidence = (confidence_for(
                        network,
                        agent.skill,
                        agency.funding_level,
                        agency.security,
                    ) + recon_bonus / 100)
                        .min(95);
                    let (low, high) = estimate_band(truth, confidence);
                    let seq = state.seq + 1;
                    state.seq = seq;
                    let rid = format!("report.{seq}");
                    let report = IntelReport {
                        id: rid.clone(),
                        target_tag: task.target_tag.clone(),
                        domain: mission.domain.clone(),
                        tick,
                        low,
                        high,
                        confidence,
                        unit: if mission.domain == "economy" {
                            "musd".into()
                        } else {
                            "index".into()
                        },
                    };
                    if let Some(a) = state.intel.get_mut(agency_id) {
                        a.reports.push(report);
                        if a.reports.len() > 80 {
                            let drop = a.reports.len() - 80;
                            a.reports.drain(0..drop);
                        }
                    }
                    report_id = Some(rid);
                }
            }
        }
        if let Some(a) = state.intel.get_mut(agency_id) {
            if let Some(ag) = a.agents.get_mut(agent_index) {
                ag.status = "idle".into();
                ag.mission_id = None;
            }
        }
    } else {
        outcome = "failure".to_string();
        if let Some(a) = state.intel.get_mut(agency_id) {
            if let Some(ag) = a.agents.get_mut(agent_index) {
                ag.status = "idle".into();
                ag.mission_id = None;
            }
        }
    }
    if let Some(a) = state.intel.get_mut(agency_id) {
        if let Some(m) = a.missions.iter_mut().find(|m| m.id == task_id) {
            m.status = if outcome == "compromised" {
                "failed".into()
            } else if outcome == "success" {
                "done".into()
            } else {
                "failed".into()
            };
            m.outcome = Some(outcome.clone());
            m.report_id = report_id;
        }
    }
    state.push_log(
        tick,
        Some(&agency.tag),
        "intel.mission_resolved",
        &[("mission", mission.id.clone()), ("outcome", outcome)],
    );
}

/// Protocol helpers for projections.
pub fn funding_costs(defs: &Definitions) -> BTreeMap<i64, i64> {
    defs.funding
        .iter()
        .map(|f| (f.level, f.daily_cost_cents))
        .collect()
}

/// True if the ISO date is on or before the pack's latest historical date (used by coverage notes).
pub fn is_historical(defs: &Definitions, tick: i64) -> bool {
    let d = date_at(defs, tick);
    is_date(&d) && d.as_str() <= defs.manifest.latest_historical_date.as_str()
}
