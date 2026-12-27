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

#[test]
fn parity_ai_l1_politics_minister_laws_coalition_and_campaign() {
    use redline_ai::planner::{
        BlocGoal, CAMPAIGN_WINDOW_DAYS, CoalitionAction, CoalitionState, LawCandidate,
        bloc_goal_score, campaign_spend_pp, choose_bloc_goal, choose_law, coalition_minister,
        law_agenda_utility,
    };
    // Utility per PP: 800 bps value at 80 PP => 10 000 (×1000 scaling); 500 at 100 => 5 000.
    assert_eq!(law_agenda_utility(800, 80), 10_000);
    assert_eq!(law_agenda_utility(500, 100), 5_000);
    assert_eq!(law_agenda_utility(500, 0), 0);
    let candidates = [
        LawCandidate {
            law: 2,
            stance: 0,
            value_bps: 500,
            cost_pp: 100,
        },
        LawCandidate {
            law: 1,
            stance: 2,
            value_bps: 800,
            cost_pp: 80,
        },
        LawCandidate {
            law: 1,
            stance: 1,
            value_bps: 800,
            cost_pp: 80,
        },
        LawCandidate {
            law: 3,
            stance: 0,
            value_bps: 9_000,
            cost_pp: 200,
        },
    ];
    assert_eq!(
        choose_law(&candidates, 100),
        Some(LawCandidate {
            law: 1,
            stance: 1,
            value_bps: 800,
            cost_pp: 80
        })
    );
    assert_eq!(choose_law(&candidates, 79), None);
    // Coalition minister boundaries.
    let minority = CoalitionState {
        current_seats_bps: 5_000,
        seats_with_partner_bps: 5_001,
        seats_without_partner_bps: 5_000,
        invite_cost_pp: 200,
        dismiss_refund_pp: 0,
        pp: 200,
    };
    assert_eq!(coalition_minister(&minority), CoalitionAction::Invite);
    let mut poor = minority;
    poor.pp = 199;
    assert_eq!(coalition_minister(&poor), CoalitionAction::Hold);
    let dismiss = CoalitionState {
        current_seats_bps: 6_000,
        seats_with_partner_bps: 6_000,
        seats_without_partner_bps: 5_001,
        invite_cost_pp: 0,
        dismiss_refund_pp: 150,
        pp: 10,
    };
    assert_eq!(coalition_minister(&dismiss), CoalitionAction::Dismiss);
    let mut tied = dismiss;
    tied.seats_without_partner_bps = 5_000;
    assert_eq!(coalition_minister(&tied), CoalitionAction::Hold);
    // Campaign spending: 121 days left = 0; 120 days with gain 2000 (200 PP desire) and pp 400
    // cap = 100 PP => 100.
    assert_eq!(CAMPAIGN_WINDOW_DAYS, 120);
    assert_eq!(campaign_spend_pp(400, 121, 2_000), 0);
    assert_eq!(campaign_spend_pp(400, 120, 2_000), 100);
    assert_eq!(campaign_spend_pp(400, 120, 500), 50);
    assert_eq!(campaign_spend_pp(400, 120, 0), 0);
    // Bloc goal agent: score = progress × weight / 10 000 − cost × 10, blocked = 0.
    let g1 = BlocGoal {
        id: 1,
        progress_bps: 5_000,
        weight_bps: 8_000,
        cost_pp: 10,
        blocked: false,
    };
    assert_eq!(bloc_goal_score(&g1), 3_900); // 4000 - 100
    let g1b = BlocGoal {
        blocked: true,
        ..g1
    };
    assert_eq!(bloc_goal_score(&g1b), 0);
    let g2 = BlocGoal {
        id: 2,
        progress_bps: 9_000,
        weight_bps: 6_000,
        cost_pp: 5,
        blocked: false,
    };
    assert_eq!(bloc_goal_score(&g2), 5_350); // 5400 - 50
    assert_eq!(choose_bloc_goal(&[g1, g2]), Some(g2));
    assert_eq!(choose_bloc_goal(&[g1b]), None);
}
