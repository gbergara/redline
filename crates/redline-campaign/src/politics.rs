//! Campaign-level approval and election pressure. Approval responds to engine stability,
//! war support and inflation and can be lifted by a funded campaign rally. When a country's
//! historical term-end tick arrives, a projected election result applies a mandate shock to
//! engine stability and schedules the next four-year term. Parliament seat shares remain the
//! engine's scenario projection (see docs/research/data-coverage.md).

use crate::defs::{Definitions, date_at};
use crate::intel::WorldFacts;
use crate::state::{CampaignState, CmdError, ElectionRec, PoliticsRec};
use serde_json::{Value, json};

pub const APPROVAL_START_BPS: i64 = 5_000;
pub const APPROVAL_DAILY_STEP_BPS: i64 = 25;
pub const ELECTION_TERM_DAYS: i64 = 1_460;
pub const ELECTION_INCUMBENT_BPS: i64 = 5_200;
pub const ELECTION_COALITION_BPS: i64 = 4_500;
pub const RALLY_COST_CENTS: i64 = 1_000_000_000;
pub const RALLY_COOLDOWN_DAYS: i64 = 30;
pub const RALLY_APPROVAL_BPS: i64 = 350;
pub const ELECTION_INCUMBENT_STABILITY_BPS: i64 = 400;
pub const ELECTION_COALITION_STABILITY_BPS: i64 = 100;
pub const ELECTION_OPPOSITION_STABILITY_BPS: i64 = -500;

/// Projected daily approval target from engine stability/war support minus an inflation drag.
pub fn approval_target_bps(stability_bps: i64, war_support_bps: i64, inflation_bps: i64) -> i64 {
    let base = (stability_bps
        .saturating_mul(55)
        .saturating_add(war_support_bps.saturating_mul(25)))
        / 80
        + 300;
    let inflation_penalty = (inflation_bps - 250).clamp(0, 2_500);
    (base - inflation_penalty).clamp(0, 10_000)
}

/// Initialise politics records for old saves that predate the field.
pub fn ensure_politics(state: &mut CampaignState, defs: &Definitions) {
    for c in defs.countries.values() {
        if state.politics.contains_key(&c.tag) {
            continue;
        }
        let next_election_tick = c
            .government
            .term_end
            .as_deref()
            .and_then(|d| crate::defs::tick_at_date(defs, d))
            .unwrap_or(ELECTION_TERM_DAYS);
        state.politics.insert(
            c.tag.clone(),
            PoliticsRec {
                approval_bps: APPROVAL_START_BPS,
                next_election_tick,
                ..PoliticsRec::default()
            },
        );
    }
}

/// Daily approval drift and term-end election resolution.
pub fn step_politics(state: &mut CampaignState, defs: &Definitions, tick: i64, facts: &WorldFacts) {
    if state.politics.len() != defs.countries.len() {
        ensure_politics(state, defs);
    }
    let tags: Vec<String> = state.politics.keys().cloned().collect();
    let mut elections: Vec<(String, String, i64, i64)> = Vec::new();
    for tag in tags {
        let stability = facts.stability_bps.get(&tag).copied().unwrap_or(5_000);
        let war_support = facts.war_support_bps.get(&tag).copied().unwrap_or(4_000);
        let inflation = facts.inflation_bps.get(&tag).copied().unwrap_or(250);
        let target = approval_target_bps(stability, war_support, inflation);
        let Some(p) = state.politics.get_mut(&tag) else {
            continue;
        };
        p.approval_bps = (p.approval_bps
            + (target - p.approval_bps).clamp(-APPROVAL_DAILY_STEP_BPS, APPROVAL_DAILY_STEP_BPS))
        .clamp(0, 10_000);
        if p.next_election_tick > 0 && tick >= p.next_election_tick {
            let (outcome, delta) = if p.approval_bps >= ELECTION_INCUMBENT_BPS {
                ("incumbent", ELECTION_INCUMBENT_STABILITY_BPS)
            } else if p.approval_bps >= ELECTION_COALITION_BPS {
                ("coalition", ELECTION_COALITION_STABILITY_BPS)
            } else {
                ("opposition", ELECTION_OPPOSITION_STABILITY_BPS)
            };
            let approval = p.approval_bps;
            p.last_election_tick = Some(tick);
            p.last_election_outcome = Some(outcome.to_string());
            p.last_election_approval_bps = Some(approval);
            p.elections.push(ElectionRec {
                tick,
                approval_bps: approval,
                outcome: outcome.to_string(),
                stability_delta_bps: delta,
            });
            if p.elections.len() > 8 {
                p.elections.remove(0);
            }
            p.next_election_tick = tick + ELECTION_TERM_DAYS;
            elections.push((tag, outcome.to_string(), approval, delta));
        }
    }
    for (tag, outcome, approval, delta) in elections {
        state
            .pending_world_effects
            .push(crate::state::PendingWorldEffect {
                tag: tag.clone(),
                stability_delta_bps: delta,
            });
        state.push_log(
            tick,
            Some(&tag),
            "election.held",
            &[
                ("outcome", outcome),
                ("approvalBps", approval.to_string()),
                ("stabilityDeltaBps", delta.to_string()),
            ],
        );
    }
}

/// Fund a national campaign rally: spend campaign budget for +350 approval bps (30-day cooldown).
pub fn hold_rally(
    state: &mut CampaignState,
    _defs: &Definitions,
    tag: &str,
    tick: i64,
) -> Result<Value, CmdError> {
    let Some(ledger) = state.ledger.get(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    if let Some(p) = state.politics.get(tag) {
        if let Some(last) = p.last_rally_tick {
            if tick < last + RALLY_COOLDOWN_DAYS {
                return Err(CmdError::new("politics.rally_cooldown", tag));
            }
        }
    }
    if ledger.budget_cents < RALLY_COST_CENTS {
        return Err(CmdError::new("budget.insufficient", "campaign rally"));
    }
    let Some(ledger) = state.ledger.get_mut(tag) else {
        return Err(CmdError::new("country.unknown", tag));
    };
    ledger.budget_cents -= RALLY_COST_CENTS;
    let approval = if let Some(p) = state.politics.get_mut(tag) {
        p.approval_bps = (p.approval_bps + RALLY_APPROVAL_BPS).clamp(0, 10_000);
        p.last_rally_tick = Some(tick);
        p.approval_bps
    } else {
        APPROVAL_START_BPS
    };
    state.push_log(
        tick,
        Some(tag),
        "politics.rally",
        &[("approvalBps", approval.to_string())],
    );
    Ok(json!({ "ok": true, "approvalBps": approval }))
}

/// Projected approval/election view for one country.
pub fn projection(state: &CampaignState, defs: &Definitions, tag: &str) -> Value {
    let p = state.politics.get(tag);
    let next_tick = p.map(|x| x.next_election_tick).unwrap_or(0);
    let elections: Vec<Value> = p
        .map(|x| {
            x.elections
                .iter()
                .map(|e| {
                    json!({
                        "tick": e.tick, "date": date_at(defs, e.tick), "approvalBps": e.approval_bps,
                        "outcome": e.outcome, "stabilityDeltaBps": e.stability_delta_bps,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "approvalBps": p.map(|x| x.approval_bps).unwrap_or(APPROVAL_START_BPS),
        "nextElectionTick": next_tick,
        "nextElectionDate": if next_tick > 0 { date_at(defs, next_tick) } else { String::new() },
        "lastElectionTick": p.and_then(|x| x.last_election_tick),
        "lastElectionOutcome": p.and_then(|x| x.last_election_outcome.clone()),
        "lastElectionApprovalBps": p.and_then(|x| x.last_election_approval_bps),
        "lastRallyTick": p.and_then(|x| x.last_rally_tick),
        "rallyCostCents": RALLY_COST_CENTS,
        "rallyCooldownDays": RALLY_COOLDOWN_DAYS,
        "rallyCooldownRemaining": p
            .and_then(|x| x.last_rally_tick)
            .map(|last| (last + RALLY_COOLDOWN_DAYS - state.last_tick).max(0))
            .unwrap_or(0),
        "rallyApprovalBps": RALLY_APPROVAL_BPS,
        "elections": elections,
    })
}
