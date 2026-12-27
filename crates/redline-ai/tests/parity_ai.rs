//! Parity fixtures for AI L0/L1 (paper §06; provenance rows `AI.*`): posture matrix, bounded
//! width-4/depth-4 beam search over the policy DAG, L1 fiscal rule pb* = (r − g) × d, and the
//! deterministic influence slot allocation.

use redline_ai::Posture;
use redline_ai::planner::{
    FISCAL_MONTHLY_STEP_BPS, FISCAL_PB_MAX_BPS, INFLUENCE_MAX_CANDIDATES, INFLUENCE_MAX_SLOTS,
    INFLUENCE_MIN_SLOTS, INFLUENCE_PP_SHADOW_BPS, InfluenceAllocation, InfluenceCandidate,
    L0_BEAM_DEPTH, L0_BEAM_WIDTH, PolicyNode, StrategicFeatures, allocate_influence,
    beam_search_policy, choose_posture, plan_grand_strategy, score_postures, solve_fiscal,
};

fn fixture_features(
    threat: i32,
    stability: i32,
    debt: i32,
    service: i32,
    growth: i32,
    war: i32,
    opp: i32,
) -> StrategicFeatures {
    StrategicFeatures {
        threat_bps: threat,
        stability_bps: stability,
        debt_ratio_bps: debt,
        service_ratio_bps: service,
        growth_bps: growth,
        war_support_bps: war,
        opportunity_bps: opp,
        pp: 500,
    }
}

#[test]
fn parity_ai_l0_posture_matrix_is_deterministic_and_bounded() {
    let crisis = fixture_features(9_000, 2_000, 8_000, 8_000, -500, 3_000, 2_000);
    let (p, s) = choose_posture(&crisis);
    assert_eq!(p, Posture::Survive, "scores={:?}", score_postures(&crisis));
    assert_eq!(s, 10_000);

    let debt = fixture_features(1_000, 8_000, 15_000, 7_000, -500, 1_000, 1_000);
    let (p, s) = choose_posture(&debt);
    assert_eq!(p, Posture::Retrench, "scores={:?}", score_postures(&debt));
    assert_eq!(s, 8_800);

    let build = fixture_features(1_000, 9_000, 3_000, 3_000, 400, 500, 6_000);
    let (p, _) = choose_posture(&build);
    assert_eq!(p, Posture::Build, "scores={:?}", score_postures(&build));

    for threat in [0, 3_000, 9_000] {
        for stability in [1_000, 5_000, 9_000] {
            for opp in [0, 4_000, 8_000] {
                let f = fixture_features(threat, stability, 5_000, 5_000, 100, 5_000, opp);
                let scores = score_postures(&f);
                let mut max = scores[0].1;
                let mut expected = scores[0].0;
                for (posture, score) in scores {
                    assert!((0..=10_000).contains(&score));
                    if score > max {
                        max = score;
                        expected = posture;
                    }
                }
                let (chosen, score) = choose_posture(&f);
                assert_eq!(chosen, expected);
                assert_eq!(score, max);
            }
        }
    }
}

fn sample_dag() -> (Vec<PolicyNode>, Vec<(u16, i32)>) {
    let nodes = vec![
        PolicyNode {
            id: 1,
            cost_pp: 100,
            requires: vec![],
        },
        PolicyNode {
            id: 2,
            cost_pp: 100,
            requires: vec![],
        },
        PolicyNode {
            id: 3,
            cost_pp: 120,
            requires: vec![1],
        },
        PolicyNode {
            id: 4,
            cost_pp: 200,
            requires: vec![3],
        },
        PolicyNode {
            id: 5,
            cost_pp: 100,
            requires: vec![2],
        },
    ];
    let values = vec![(1, 60), (2, 50), (3, 80), (4, 200), (5, 70)];
    (nodes, values)
}

#[test]
fn parity_ai_l0_beam_search_width_depth_and_dag_order() {
    assert_eq!(L0_BEAM_WIDTH, 4);
    assert_eq!(L0_BEAM_DEPTH, 4);
    let (nodes, values) = sample_dag();
    let plan = beam_search_policy(&nodes, &values, 300);
    assert_eq!(plan.nodes, vec![1, 2, 5]);
    assert_eq!(plan.score_bps, 180);
    assert_eq!(plan.pp_spent, 300);
    let again = beam_search_policy(&nodes, &values, 300);
    assert_eq!(plan, again);
    let small = beam_search_policy(&nodes, &values, 99);
    assert!(small.nodes.is_empty());
    assert_eq!(small.score_bps, 0);
    let root_only = beam_search_policy(&nodes, &values, 100);
    assert_eq!(root_only.nodes, vec![1]);
    assert_eq!(root_only.score_bps, 60);
    let locked = vec![
        PolicyNode {
            id: 1,
            cost_pp: 100,
            requires: vec![2],
        },
        PolicyNode {
            id: 2,
            cost_pp: 100,
            requires: vec![1],
        },
    ];
    let dead = beam_search_policy(&locked, &[(1, 100), (2, 100)], 1_000);
    assert!(dead.nodes.is_empty());
    assert_eq!(dead.expanded, 1);
    let many: Vec<PolicyNode> = (1..=6u16)
        .map(|id| PolicyNode {
            id,
            cost_pp: 10,
            requires: vec![],
        })
        .collect();
    let vals: Vec<(u16, i32)> = (1..=6u16).map(|id| (id, 10)).collect();
    let capped = beam_search_policy(&many, &vals, 1_000);
    assert_eq!(capped.nodes.len(), 4);
    assert_eq!(capped.score_bps, 40);
}

#[test]
fn parity_ai_l0_plan_combines_posture_and_beam() {
    let (nodes, values) = sample_dag();
    let f = fixture_features(9_000, 2_000, 8_000, 8_000, -500, 3_000, 2_000);
    let intent = plan_grand_strategy(&f, &nodes, &values, 300);
    assert_eq!(intent.posture, Posture::Survive);
    assert_eq!(intent.policy_nodes, vec![1, 2, 5]);
    assert_eq!(intent.pp_spent, 300);
    assert_eq!(intent.posture_score_bps, 10_000);
}

#[test]
fn parity_ai_l1_fiscal_rule_exact_fixtures_and_bounds() {
    let p = solve_fiscal(500, 200, 6_000, 1, 500, 5_000);
    assert_eq!(p.primary_balance_target_bps, 180);
    assert_eq!(p.lever_step_bps, FISCAL_MONTHLY_STEP_BPS);
    assert!(!p.restructuring_alert);
    assert!(!solve_fiscal(500, 200, 6_000, 1, 500, 7_499).restructuring_alert);
    assert!(solve_fiscal(500, 200, 6_000, 1, 500, 7_500).restructuring_alert);
    assert_eq!(FISCAL_PB_MAX_BPS, 1_500);
    assert_eq!(
        solve_fiscal(2_000, 0, 20_000, 1, 500, 1_000).primary_balance_target_bps,
        1_500
    );
    assert_eq!(
        solve_fiscal(100, 500, 6_000, 1, 500, 1_000).primary_balance_target_bps,
        -240
    );
    assert_eq!(
        solve_fiscal(0, 2_000, 20_000, 1, 500, 1_000).primary_balance_target_bps,
        -1_500
    );
    assert_eq!(
        solve_fiscal(2_000, 0, 20_000, 1, 500, 1_000).lever_step_bps,
        100
    );
    assert_eq!(
        solve_fiscal(100, 500, 6_000, 1, 500, 1_000).lever_step_bps,
        -100
    );
    assert_eq!(
        solve_fiscal(500, 200, 6_000, 3, 899, 5_000).primary_balance_target_bps,
        0
    );
    assert_eq!(
        solve_fiscal(500, 200, 6_000, 3, 900, 5_000).primary_balance_target_bps,
        180
    );
    assert_eq!(
        solve_fiscal(500, 200, 6_000, 3, 1_201, 5_000).primary_balance_target_bps,
        180
    );
}

#[test]
fn parity_ai_l1_influence_slot_allocation_deterministic_and_bounded() {
    assert_eq!(INFLUENCE_MIN_SLOTS, 3);
    assert_eq!(INFLUENCE_MAX_SLOTS, 7);
    assert_eq!(INFLUENCE_MAX_CANDIDATES, 12);
    assert_eq!(INFLUENCE_PP_SHADOW_BPS, 10);

    let candidates = vec![
        InfluenceCandidate {
            target: 1,
            value_bps: 8_000,
            monthly_drain_pp: 10,
        },
        InfluenceCandidate {
            target: 2,
            value_bps: 7_000,
            monthly_drain_pp: 0,
        },
        InfluenceCandidate {
            target: 3,
            value_bps: 9_000,
            monthly_drain_pp: 500,
        },
        InfluenceCandidate {
            target: 4,
            value_bps: 7_500,
            monthly_drain_pp: 30,
        },
    ];
    let alloc = allocate_influence(&candidates, 3, 60);
    assert_eq!(
        alloc,
        vec![
            InfluenceAllocation {
                target: 1,
                score_bps: 7_900
            },
            InfluenceAllocation {
                target: 2,
                score_bps: 7_000
            },
            InfluenceAllocation {
                target: 4,
                score_bps: 7_200
            },
        ]
    );
    let again = allocate_influence(&candidates, 3, 60);
    assert_eq!(alloc, again);
    let many: Vec<InfluenceCandidate> = (0..20u32)
        .map(|i| InfluenceCandidate {
            target: i,
            value_bps: 5_000 + (i as i32) * 100,
            monthly_drain_pp: 0,
        })
        .collect();
    let tiny = allocate_influence(&many, 1, 100);
    assert_eq!(tiny.len(), 3);
    let wide = allocate_influence(&many, 99, 100);
    assert_eq!(wide.len(), 7);
    assert!(wide.iter().all(|a| a.target >= 8));
    let mut rev = candidates.clone();
    rev.reverse();
    assert_eq!(allocate_influence(&rev, 3, 60), alloc);
}
