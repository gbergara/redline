//! L0 Grand Strategist and L1 cabinet solvers (paper §06, DESIGN.md §10), integer-only and
//! deterministic with no wall clock. Every calibrated coefficient lives in `docs/provenance.md`
//! under `AI.*` and is locked by `tests/parity_ai.rs`.

use dzygar_core::{Bps, div_round, mul_bps};

use crate::{Posture, Posture as P};

/// L0 beam search width and depth over the compiled policy DAG.
pub const L0_BEAM_WIDTH: usize = 4;
pub const L0_BEAM_DEPTH: usize = 4;
/// Hard cap on policy nodes inspected by one L0 call (bounded work).
pub const L0_MAX_NODES: usize = 64;

/// One policy-DAG node as seen by the L0 planner (compiled from `core.policy`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyNode {
    pub id: u16,
    pub cost_pp: i32,
    /// Prerequisite node ids that must already be in the selected set.
    pub requires: Vec<u16>,
}

/// Strategic feature vector read from the immutable view (all bps / integer units).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StrategicFeatures {
    pub threat_bps: i32,
    pub stability_bps: i32,
    pub debt_ratio_bps: i32,
    pub service_ratio_bps: i32,
    pub growth_bps: i32,
    pub war_support_bps: i32,
    pub opportunity_bps: i32,
    pub pp: i32,
}

/// Result of the L0 posture choice + beam search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrategicIntent {
    pub posture: Posture,
    pub posture_score_bps: i32,
    pub policy_nodes: Vec<u16>,
    pub plan_score_bps: i32,
    pub pp_spent: i32,
}

/// Deterministic posture scores over the six postures (weights authored and locked).
/// `Survive`/`Retrench` are defensive; `Hedge` balances; `Build`/`Assert`/`Expand` are
/// offensive/developmental.
pub fn score_postures(f: &StrategicFeatures) -> [(Posture, i32); 6] {
    let threat = f.threat_bps.clamp(0, 10_000);
    let stability = f.stability_bps.clamp(0, 10_000);
    let instability = 10_000 - stability;
    let war = f.war_support_bps.clamp(0, 10_000);
    let opportunity = f.opportunity_bps.clamp(0, 10_000);
    let debt_pressure = (f.debt_ratio_bps - 6_000).clamp(0, 10_000);
    let service_pressure = (f.service_ratio_bps - 6_000).clamp(0, 10_000);
    let contraction = (-f.growth_bps).clamp(0, 1_000);
    let low_threat = 10_000 - threat;

    // Weights (bps of score per bps of feature): all fixed integers.
    let survive = i64::from(threat) * 8 / 10
        + i64::from(instability) * 7 / 10
        + i64::from(service_pressure) * 6 / 10
        + i64::from(contraction) * 3 / 10;
    let retrench = i64::from(debt_pressure) * 8 / 10
        + i64::from(instability) * 4 / 10
        + i64::from(contraction) * 8 / 10
        + i64::from(service_pressure) * 4 / 10;
    let hedge = i64::from(threat) * 3 / 10
        + i64::from(war) * 2 / 10
        + i64::from(opportunity) * 3 / 10
        + i64::from(10_000 - instability) * 2 / 10;
    let build = i64::from(stability) * 4 / 10
        + i64::from(low_threat) * 3 / 10
        + i64::from(opportunity) * 4 / 10
        + i64::from(f.growth_bps.clamp(-1000, 1000)) / 10;
    let assert_ = i64::from(war) * 4 / 10
        + i64::from(threat) * 3 / 10
        + i64::from(opportunity) * 4 / 10
        + i64::from(stability) / 10;
    let expand = i64::from(opportunity) * 6 / 10
        + i64::from(war) * 3 / 10
        + i64::from(low_threat) * 3 / 10
        + i64::from(stability) / 10;
    let clamp = |v: i64| v.clamp(0, 10_000) as i32;
    [
        (P::Survive, clamp(survive)),
        (P::Retrench, clamp(retrench)),
        (P::Hedge, clamp(hedge)),
        (P::Build, clamp(build)),
        (P::Assert, clamp(assert_)),
        (P::Expand, clamp(expand)),
    ]
}

/// Choose the posture with the highest score; ties break by posture order Survive..Expand.
pub fn choose_posture(f: &StrategicFeatures) -> (Posture, i32) {
    let mut best = score_postures(f)[0];
    for candidate in score_postures(f).iter().skip(1) {
        if candidate.1 > best.1 {
            best = *candidate;
        }
    }
    best
}

/// Deterministic size of the L0 beam frontier at each depth (bounded by `L0_BEAM_WIDTH`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyPlan {
    pub nodes: Vec<u16>,
    pub score_bps: i32,
    pub pp_spent: i32,
    /// Number of beam states expanded (telemetry, deterministic).
    pub expanded: u32,
}

fn closure_ok(selected: &[u16], reqs: &[u16]) -> bool {
    reqs.iter().all(|r| selected.contains(r))
}

fn plan_score(selected: &[u16], values: &[(u16, i32)]) -> i32 {
    let mut total = 0i32;
    for id in selected {
        if let Some((_, v)) = values.iter().find(|(nid, _)| nid == id) {
            total = total.saturating_add(*v);
        }
    }
    total
}

/// L0 policy beam search: width 4, depth 4 over a policy DAG under a PP budget.
///
/// A beam state is a sorted list of selected node ids. Expansion adds one unselected node
/// whose prerequisites are all selected and whose cost fits the remaining PP. Teams are
/// deduplicated by selected set; ties break by lexicographically smaller node list. The best
/// state at any depth is returned (empty plan allowed with score 0).
pub fn beam_search_policy(
    nodes: &[PolicyNode],
    values: &[(u16, i32)],
    pp_budget: i32,
) -> PolicyPlan {
    let nodes = &nodes[..nodes.len().min(L0_MAX_NODES)];
    let mut beam: Vec<(Vec<u16>, i32, i32)> = vec![(Vec::new(), 0, 0)]; // (nodes, score, pp)
    let mut best = (Vec::new(), 0i32, 0i32);
    let mut expanded = 0u32;

    for _depth in 0..L0_BEAM_DEPTH {
        let mut candidates: Vec<(Vec<u16>, i32, i32)> = Vec::new();
        for (selected, score, spent) in &beam {
            expanded = expanded.saturating_add(1);
            for node in nodes {
                if selected.contains(&node.id) {
                    continue;
                }
                if node.cost_pp < 0 || spent.saturating_add(node.cost_pp) > pp_budget {
                    continue;
                }
                if !closure_ok(selected, &node.requires) {
                    continue;
                }
                let mut next = selected.clone();
                next.push(node.id);
                next.sort_unstable();
                let next_spent = spent.saturating_add(node.cost_pp);
                let next_score = score.saturating_add(
                    values
                        .iter()
                        .find(|(id, _)| *id == node.id)
                        .map_or(0, |(_, v)| *v),
                );
                // Recompute score from the selected set so value lookups are order independent.
                let next_score = plan_score(&next, values).max(next_score);
                candidates.push((next, next_score, next_spent));
            }
        }
        if candidates.is_empty() {
            break;
        }
        // Deduplicate by selected set keeping max score (same set => same score).
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        candidates.dedup_by(|a, b| a.0 == b.0);
        // Sort by score desc, then node list asc for deterministic ties; take beam width.
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        candidates.truncate(L0_BEAM_WIDTH);
        if let Some(first) = candidates.first() {
            if first.1 > best.1 || (first.1 == best.1 && first.0 < best.0) {
                best = first.clone();
            }
        }
        beam = candidates;
    }
    PolicyPlan {
        nodes: best.0,
        score_bps: best.1,
        pp_spent: best.2,
        expanded,
    }
}

/// L0 entry point: posture choice + beam search under the PP envelope.
pub fn plan_grand_strategy(
    features: &StrategicFeatures,
    nodes: &[PolicyNode],
    values: &[(u16, i32)],
    pp_budget: i32,
) -> StrategicIntent {
    let (posture, posture_score_bps) = choose_posture(features);
    let plan = beam_search_policy(nodes, values, pp_budget.max(0));
    StrategicIntent {
        posture,
        posture_score_bps,
        policy_nodes: plan.nodes,
        plan_score_bps: plan.score_bps,
        pp_spent: plan.pp_spent,
    }
}

/// L1 fiscal rule constants (paper §06): primary balance target pb* = (r − g) × d, clamped,
/// and at most 100 bps of GDP of lever movement per month.
pub const FISCAL_PB_MIN_BPS: i32 = -1_500;
pub const FISCAL_PB_MAX_BPS: i32 = 1_500;
pub const FISCAL_MONTHLY_STEP_BPS: i32 = 100;
pub const RECESSION_STABILISER_RATE_BPS: i32 = 900;
pub const HIGH_RATE_CONSOLIDATION_BPS: i32 = 1_200;
pub const RESTRUCTURING_SERVICE_GATE_BPS: i32 = 7_500;

/// L1 budget solver result.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FiscalPlan {
    /// Debt-stabilising primary balance target in bps of GDP.
    pub primary_balance_target_bps: i32,
    /// Lever move this month (bps of GDP, bounded by ±100).
    pub lever_step_bps: i32,
    /// True when service ≥ 75% of revenue (restructuring consideration flag).
    pub restructuring_alert: bool,
}

/// Solve the L1 fiscal rule: `pb* = round((r_bps − g_bps) × debt_ratio_bps / 10_000)`,
/// clamped to `[-1500, 1500]` bps, with a recession stabiliser exception below 900 bps
/// nominal interest and consolidation forced above 1200 bps regardless of cycle. The lever
/// walks at most `FISCAL_MONTHLY_STEP_BPS` per month. `service_ratio_bps` drives the
/// restructuring alert (≥ 7500 bps).
pub fn solve_fiscal(
    r_bps: i32,
    g_bps: i32,
    debt_ratio_bps: i32,
    cycle_stage: u8,
    nominal_rate_bps: i32,
    service_ratio_bps: i32,
) -> FiscalPlan {
    let raw = div_round(
        i64::from(r_bps - g_bps) * i64::from(debt_ratio_bps.max(0)),
        10_000,
    ) as i32;
    let mut target = raw.clamp(FISCAL_PB_MIN_BPS, FISCAL_PB_MAX_BPS);
    // Recession with cheap nominal funding: let automatic stabilisers run.
    if cycle_stage == 3
        && nominal_rate_bps < RECESSION_STABILISER_RATE_BPS
        && nominal_rate_bps <= HIGH_RATE_CONSOLIDATION_BPS
    {
        target = 0;
    }
    let lever = target.clamp(-FISCAL_MONTHLY_STEP_BPS, FISCAL_MONTHLY_STEP_BPS);
    FiscalPlan {
        primary_balance_target_bps: target,
        lever_step_bps: lever,
        restructuring_alert: service_ratio_bps >= RESTRUCTURING_SERVICE_GATE_BPS,
    }
}

/// L1 influence slot allocation constants (paper §06: 3–7 slots, top-12 candidate list,
/// diminishing returns, greedy + 2-swap local search).
pub const INFLUENCE_MIN_SLOTS: u8 = 3;
pub const INFLUENCE_MAX_SLOTS: u8 = 7;
pub const INFLUENCE_MAX_CANDIDATES: usize = 12;
pub const INFLUENCE_PP_SHADOW_BPS: i32 = 10;

/// One candidate target scored by marginal utility of the next share point.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InfluenceCandidate {
    pub target: u32,
    /// Strategic value of the next share point in bps (0..=10 000).
    pub value_bps: i32,
    /// Monthly PP drain of auto-influence on this target.
    pub monthly_drain_pp: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InfluenceAllocation {
    pub target: u32,
    pub score_bps: i32,
}

fn influence_score(c: &InfluenceCandidate) -> i32 {
    let value = c.value_bps.clamp(0, 10_000);
    value.saturating_sub(
        c.monthly_drain_pp
            .max(0)
            .saturating_mul(INFLUENCE_PP_SHADOW_BPS),
    )
}

/// L1 diplomacy allocation: keep the top 12 candidates (by score then target id), pick up to
/// `slots` distinct targets greedily, then run one deterministic 2-swap local-search pass.
/// Bounded: O(12 × 7) work per call. Returns selections sorted by target id.
pub fn allocate_influence(
    candidates: &[InfluenceCandidate],
    slots: u8,
    pp_available: i32,
) -> Vec<InfluenceAllocation> {
    let slot_cap = slots.clamp(INFLUENCE_MIN_SLOTS, INFLUENCE_MAX_SLOTS) as usize;
    let mut ranked: Vec<InfluenceCandidate> = candidates.to_vec();
    ranked.sort_by(|a, b| {
        influence_score(b)
            .cmp(&influence_score(a))
            .then_with(|| a.target.cmp(&b.target))
    });
    ranked.truncate(INFLUENCE_MAX_CANDIDATES);
    let mut selected: Vec<InfluenceAllocation> = Vec::with_capacity(slot_cap);
    let mut budget = pp_available.max(0);
    for c in &ranked {
        if selected.len() >= slot_cap {
            break;
        }
        if c.monthly_drain_pp < 0 || c.monthly_drain_pp > budget {
            continue;
        }
        budget -= c.monthly_drain_pp;
        selected.push(InfluenceAllocation {
            target: c.target,
            score_bps: influence_score(c),
        });
    }
    // One 2-swap pass: try replacing each selected slot with each unselected candidate.
    let mut improved = true;
    let mut pass = 0;
    while improved && pass < 2 {
        improved = false;
        pass += 1;
        for i in 0..selected.len() {
            let mut best_swap: Option<(u32, i32)> = None;
            for c in &ranked {
                if selected.iter().any(|s| s.target == c.target) {
                    continue;
                }
                let new_score = influence_score(c);
                if new_score > selected[i].score_bps
                    && best_swap.is_none_or(|(_, best_score)| new_score > best_score)
                {
                    best_swap = Some((c.target, new_score));
                }
            }
            if let Some((new_target, new_score)) = best_swap {
                // Keep the same PP budget by accepting only swaps whose drain fits.
                let candidate = ranked.iter().find(|c| c.target == new_target).cloned();
                if let Some(c) = candidate {
                    let old_drain = ranked
                        .iter()
                        .find(|x| x.target == selected[i].target)
                        .map_or(0, |x| x.monthly_drain_pp);
                    if c.monthly_drain_pp <= budget + old_drain {
                        budget = budget + old_drain - c.monthly_drain_pp;
                        selected[i] = InfluenceAllocation {
                            target: c.target,
                            score_bps: new_score,
                        };
                        improved = true;
                    }
                }
            }
        }
    }
    selected.sort_by_key(|a| a.target);
    selected
}

/// Bps convenience wrapper to keep arithmetic imports exercised in this module.
#[inline]
pub fn weighted_value(value_bps: Bps, weight_bps: Bps) -> Bps {
    Bps(mul_bps(i64::from(value_bps.0), weight_bps) as i32)
}

// ---------------------------------------------------------------------------------------------
// L1 Politics Minister and Diplomacy/Bloc Agent planners (paper §06 L1).
// ---------------------------------------------------------------------------------------------

/// Utility-per-PP scale (bps of value per 1 PP × 1000).
pub const LAW_UTILITY_SCALE: i64 = 1_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LawCandidate {
    pub law: u8,
    pub stance: u8,
    pub value_bps: i32,
    pub cost_pp: i32,
}

/// Law agenda utility per PP: `round(value_bps × 1000 / cost_pp)`.
pub fn law_agenda_utility(value_bps: i32, cost_pp: i32) -> i32 {
    if cost_pp <= 0 || value_bps <= 0 {
        0
    } else {
        div_round(i64::from(value_bps) * LAW_UTILITY_SCALE, i64::from(cost_pp)) as i32
    }
}

/// Choose the highest utility-per-PP law/stance among affordable candidates; ties break by
/// lower law id then lower stance id. Unaffordable or non-positive-value candidates are skipped.
pub fn choose_law(candidates: &[LawCandidate], pp: i32) -> Option<LawCandidate> {
    let mut best: Option<(i32, LawCandidate)> = None;
    for c in candidates {
        if c.cost_pp < 0 || c.cost_pp > pp || c.value_bps <= 0 {
            continue;
        }
        let utility = law_agenda_utility(c.value_bps, c.cost_pp);
        if utility <= 0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_u, best_c)) => {
                utility > best_u
                    || (utility == best_u && (c.law, c.stance) < (best_c.law, best_c.stance))
            }
        };
        if better {
            best = Some((utility, *c));
        }
    }
    best.map(|(_, c)| c)
}

pub const CAMPAIGN_WINDOW_DAYS: u32 = 120;
pub const CAMPAIGN_PP_CAP_BPS: i32 = 2_500;
pub const CAMPAIGN_MARGINAL_GAIN_DIV: i32 = 10;
pub const COALITION_MAJORITY_BPS: u16 = 5_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CoalitionAction {
    Hold,
    Invite,
    Dismiss,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CoalitionState {
    pub current_seats_bps: u16,
    pub seats_with_partner_bps: u16,
    pub seats_without_partner_bps: u16,
    pub invite_cost_pp: i32,
    pub dismiss_refund_pp: i32,
    pub pp: i32,
}

/// Coalition minister: invite when ending a minority and affordable, dismiss an unneeded
/// partner for a positive refund only while the government still strictly exceeds 50%.
pub fn coalition_minister(state: &CoalitionState) -> CoalitionAction {
    if state.current_seats_bps <= COALITION_MAJORITY_BPS
        && state.seats_with_partner_bps > COALITION_MAJORITY_BPS
        && state.invite_cost_pp > 0
        && state.pp >= state.invite_cost_pp
    {
        CoalitionAction::Invite
    } else if state.current_seats_bps > COALITION_MAJORITY_BPS
        && state.seats_without_partner_bps > COALITION_MAJORITY_BPS
        && state.dismiss_refund_pp > 0
    {
        CoalitionAction::Dismiss
    } else {
        CoalitionAction::Hold
    }
}

/// Campaign spending: only inside the 120-day window and with positive marginal gain; capped
/// at 25% of available PP and `marginal_gain_bps / 10` PP.
pub fn campaign_spend_pp(pp: i32, days_to_election: u32, marginal_gain_bps: i32) -> i32 {
    if days_to_election > CAMPAIGN_WINDOW_DAYS || marginal_gain_bps <= 0 || pp <= 0 {
        return 0;
    }
    let cap = div_round(i64::from(pp) * i64::from(CAMPAIGN_PP_CAP_BPS), 10_000) as i32;
    let desired = div_round(
        i64::from(marginal_gain_bps),
        i64::from(CAMPAIGN_MARGINAL_GAIN_DIV),
    ) as i32;
    cap.min(desired).max(0)
}

pub const BLOC_GOAL_PP_SHADOW_BPS: i32 = 10;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlocGoal {
    pub id: u32,
    pub progress_bps: i32,
    pub weight_bps: i32,
    pub cost_pp: i32,
    pub blocked: bool,
}

/// Collective bloc-goal score: progress × weight minus the PP shadow price; blocked goals
/// score 0.
pub fn bloc_goal_score(goal: &BlocGoal) -> i32 {
    if goal.blocked {
        return 0;
    }
    let progress = goal.progress_bps.clamp(0, 10_000);
    let weight = goal.weight_bps.clamp(0, 10_000);
    let gross = mul_bps(i64::from(progress), Bps(weight)) as i32;
    gross
        .saturating_sub(goal.cost_pp.max(0).saturating_mul(BLOC_GOAL_PP_SHADOW_BPS))
        .max(0)
}

/// Pick the highest scoring unblocked bloc goal; ties break by lower goal id.
pub fn choose_bloc_goal(goals: &[BlocGoal]) -> Option<BlocGoal> {
    let mut best: Option<(i32, BlocGoal)> = None;
    for g in goals {
        let score = bloc_goal_score(g);
        if score <= 0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_score, best_goal)) => {
                score > best_score || (score == best_score && g.id < best_goal.id)
            }
        };
        if better {
            best = Some((score, *g));
        }
    }
    best.map(|(_, g)| g)
}
