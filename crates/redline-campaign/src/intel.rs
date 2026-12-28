//! Research queue and intelligence agencies: funding, agents, networks, abstract missions,
//! counterintelligence, time-stamped reports with confidence and decaying reliability.
//! Mission outcomes use keyed integer hashes — deterministic from seed, tick and task id.

use crate::defs::{Definitions, date_at, is_date};
use crate::state::{
    CampaignState, CmdError, IntelAgent, IntelMission, IntelReport, clamp_i64, roll_bps, roll_text,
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

pub fn start_research(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    tech_id: &str,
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
    for p in &tech.prerequisites {
        if !ledger.techs.iter().any(|t| t == p) {
            return Err(CmdError::new("research.prerequisite_missing", p));
        }
    }
    let ledger = state.ledger.get_mut(tag).expect("checked");
    ledger.research.current = Some(tech_id.to_string());
    ledger
        .research
        .progress
        .entry(tech_id.to_string())
        .or_insert(0);
    state.push_log(
        state.last_tick,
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

pub fn add_research_progress(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    bonus_days: i64,
) {
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return;
    };
    let Some(current) = ledger.research.current.clone() else {
        return;
    };
    let Some(tech) = defs.techs.get(&current) else {
        return;
    };
    let entry = ledger.research.progress.entry(current.clone()).or_insert(0);
    *entry += bonus_days.max(0);
    if *entry >= tech.days {
        finish_research(ledger, tech.id.clone());
    }
}

fn finish_research(ledger: &mut crate::state::CountryLedger, tech_id: String) {
    if !ledger.techs.iter().any(|t| t == &tech_id) {
        ledger.techs.push(tech_id.clone());
    }
    if ledger.research.current.as_deref() == Some(tech_id.as_str()) {
        ledger.research.current = None;
    }
}

/// Advance one day of research for every country (sorted by tag).
pub fn step_research(state: &mut CampaignState, defs: &Definitions) {
    let tags: Vec<String> = state.ledger.keys().cloned().collect();
    for tag in tags {
        let Some(ledger) = state.ledger.get_mut(&tag) else {
            continue;
        };
        let Some(current) = ledger.research.current.clone() else {
            continue;
        };
        let Some(tech) = defs.techs.get(&current) else {
            continue;
        };
        let entry = ledger.research.progress.entry(current.clone()).or_insert(0);
        *entry += 1;
        if *entry >= tech.days {
            finish_research(ledger, current);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Intelligence
// ---------------------------------------------------------------------------------------------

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
    ledger.budget_cents -= mission.cost_cents;
    agency.seq += 1;
    let task_id = format!("task.{}", agency.seq);
    let exposure = clamp_i64(
        mission.exposure_bps
            + if mission.domain == "counterintel" {
                0
            } else {
                target_security / 2
            },
        0,
        9_500,
    );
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
    let seed = state.seed as i64;
    let task_num: i64 = task_id.trim_start_matches("task.").parse().unwrap_or(0);
    let funding_bonus = defs
        .funding
        .iter()
        .find(|f| f.level == agency.funding_level)
        .map(|f| f.success_bonus_bps)
        .unwrap_or(0);
    let network = agency.networks.get(&task.target_tag).copied().unwrap_or(0);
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
    let chance = clamp_i64(
        5_500 + agent.skill * 800 + funding_bonus + network / 4 - target_security / 3
            + agency.security,
        500,
        9_500,
    );
    let success_roll = roll_bps(&[seed, tick, task_num, 17]);
    let detect_roll = roll_bps(&[seed, tick, task_num, 53]);
    let caught_chance = clamp_i64(task.exposure_bps / 2 - agency.security, 0, 6_000);
    let caught = detect_roll < caught_chance;

    let mut report_id: Option<String> = None;
    let mut outcome;
    if caught {
        outcome = "compromised".to_string();
        if let Some(a) = state.intel.get_mut(agency_id) {
            if let Some(ag) = a.agents.get_mut(agent_index) {
                ag.status = "compromised".into();
                ag.mission_id = None;
            }
        }
    } else if success_roll < chance {
        outcome = "success".to_string();
        match mission.domain.as_str() {
            "network" => {
                let gain = 8 + agent.skill * 2 + (success_roll % 5);
                if let Some(a) = state.intel.get_mut(agency_id) {
                    let cur = a.networks.get(&task.target_tag).copied().unwrap_or(0);
                    a.networks
                        .insert(task.target_tag.clone(), (cur + gain).min(100));
                }
            }
            "counterintel" => {
                let gain = 8 + agent.skill * 2;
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
            }
            _ => {
                // Gather: build a time-stamped estimate band from the true value (never stored).
                if let Some(truth) = facts.value(&task.target_tag, &mission.domain) {
                    let confidence =
                        confidence_for(network, agent.skill, agency.funding_level, agency.security);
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
    // Keep the variable mutable for future outcome variants without warnings.
    let _ = &mut outcome;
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
