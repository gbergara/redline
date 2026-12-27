//! L2 front commander — GOAP-lite preconditions + fixed-point utility (paper §06).
//!
//! Actions: Hold, Push, Encircle, Withdraw, Reinforce (paper §06 L2 vocabulary). Preconditions
//! follow the paper's front-commander facts (Push needs supply ≥ 6000 bps and strength ≥ 4000;
//! Encircle needs supply ≥ 5000 and strength ≥ 7000; Reinforce needs reserves and strength
//! below 7000; an encircled/cut front only withdraws). Every number is integer bps and the
//! decision is a pure function of [`FrontFacts`], so replays are identical.

use dzygar_ai::{UtilityTable, score_weighted};
use dzygar_core::Bps;

pub const FRONT_ORDER_COUNT: u8 = 5;
pub const FRONT_FEATURE_COUNT: usize = 8;
/// Push precondition (paper §06): supply ≥ 6000 bps.
pub const PUSH_MIN_SUPPLY_BPS: i32 = 6_000;
/// Push precondition: strength ≥ 4000 bps.
pub const PUSH_MIN_STRENGTH_BPS: i32 = 4_000;
/// Encircle precondition (paper §06): supply ≥ 5000 bps.
pub const ENCIRCLE_MIN_SUPPLY_BPS: i32 = 5_000;
/// Encircle precondition (paper §06): strength ≥ 7000 bps.
pub const ENCIRCLE_MIN_STRENGTH_BPS: i32 = 7_000;
/// Reinforce is chosen below this strength threshold when reserves exist.
pub const REINFORCE_BELOW_STRENGTH_BPS: i32 = 7_000;
/// Hold/Push/Encircle/Reinforce are blocked at or above this encirclement risk (cut supply).
pub const ENCIRCLED_RISK_BPS: i32 = 10_000;
/// Push/Encircle/Reinforce go below zero strength gate.
pub const FRONT_ORDER_GATE_BPS: i32 = 10_000;

/// L2 front orders in the same numeric order as Redline's `war::POSTURE_*` constants.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum FrontOrder {
    Hold = 0,
    Push = 1,
    Encircle = 2,
    Withdraw = 3,
    Reinforce = 4,
}

impl FrontOrder {
    pub const ALL: [FrontOrder; 5] = [
        FrontOrder::Hold,
        FrontOrder::Push,
        FrontOrder::Encircle,
        FrontOrder::Withdraw,
        FrontOrder::Reinforce,
    ];

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Fog-correct facts a front commander reads for one segment (all 0..=10 000 bps).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FrontFacts {
    pub supply_bps: i32,
    pub strength_bps: i32,
    pub enemy_strength_bps: i32,
    pub reserves_bps: i32,
    pub encircled: bool,
}

impl Default for FrontFacts {
    fn default() -> Self {
        Self {
            supply_bps: 10_000,
            strength_bps: 10_000,
            enemy_strength_bps: 5_000,
            reserves_bps: 0,
            encircled: false,
        }
    }
}

fn clamp_bps(v: i32) -> i32 {
    v.clamp(0, 10_000)
}

/// Feature vector in a fixed order:
/// `[supply, strength, enemy, reserves, opportunity, need, distress, ready]`.
fn features(facts: &FrontFacts) -> [i32; FRONT_FEATURE_COUNT] {
    let supply = clamp_bps(facts.supply_bps);
    let strength = clamp_bps(facts.strength_bps);
    let enemy = clamp_bps(facts.enemy_strength_bps);
    let reserves = clamp_bps(facts.reserves_bps);
    let opportunity = 10_000 - enemy;
    let need = 10_000 - strength;
    let distress = if facts.encircled {
        10_000
    } else {
        let supply_deficit = if supply < 3_000 {
            ((3_000 - supply) as i64 * 10_000 / 3_000) as i32
        } else {
            0
        };
        let strength_deficit = if strength < 2_500 {
            ((2_500 - strength) as i64 * 10_000 / 2_500) as i32
        } else {
            0
        };
        supply_deficit.max(strength_deficit)
    };
    let ready = if facts.encircled { 0 } else { 10_000 };
    [
        supply,
        strength,
        enemy,
        reserves,
        opportunity,
        need,
        distress,
        ready,
    ]
}

const W_HOLD: [Bps; FRONT_FEATURE_COUNT] = [
    Bps(1_200),
    Bps(1_500),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(400),
];
const W_PUSH: [Bps; FRONT_FEATURE_COUNT] = [
    Bps(1_000),
    Bps(1_400),
    Bps(0),
    Bps(0),
    Bps(2_000),
    Bps(0),
    Bps(0),
    Bps(300),
];
const W_ENCIRCLE: [Bps; FRONT_FEATURE_COUNT] = [
    Bps(1_000),
    Bps(1_500),
    Bps(2_000),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(300),
];
const W_WITHDRAW: [Bps; FRONT_FEATURE_COUNT] = [
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(0),
    Bps(2_500),
    Bps(0),
];
const W_REINFORCE: [Bps; FRONT_FEATURE_COUNT] = [
    Bps(1_000),
    Bps(1_000),
    Bps(0),
    Bps(2_000),
    Bps(0),
    Bps(1_200),
    Bps(0),
    Bps(300),
];

/// Precondition gate (0 = blocked, 10 000 = open) for one order.
fn gate(order: FrontOrder, facts: &FrontFacts) -> i32 {
    let supply = facts.supply_bps;
    let strength = facts.strength_bps;
    let not_encircled = !facts.encircled;
    let open = match order {
        FrontOrder::Hold => not_encircled,
        FrontOrder::Push => {
            not_encircled && supply >= PUSH_MIN_SUPPLY_BPS && strength >= PUSH_MIN_STRENGTH_BPS
        }
        FrontOrder::Encircle => {
            not_encircled
                && supply >= ENCIRCLE_MIN_SUPPLY_BPS
                && strength >= ENCIRCLE_MIN_STRENGTH_BPS
        }
        FrontOrder::Withdraw => true,
        FrontOrder::Reinforce => {
            not_encircled && facts.reserves_bps > 0 && strength < REINFORCE_BELOW_STRENGTH_BPS
        }
    };
    if open { FRONT_ORDER_GATE_BPS } else { 0 }
}

fn weights_for(order: FrontOrder) -> &'static [Bps; FRONT_FEATURE_COUNT] {
    match order {
        FrontOrder::Hold => &W_HOLD,
        FrontOrder::Push => &W_PUSH,
        FrontOrder::Encircle => &W_ENCIRCLE,
        FrontOrder::Withdraw => &W_WITHDRAW,
        FrontOrder::Reinforce => &W_REINFORCE,
    }
}

/// Score every order and return `(order, score)` in fixed order; ties pick the lower order id.
pub fn decide_order_scored(facts: &FrontFacts) -> (FrontOrder, Bps) {
    let f = features(facts);
    let mut best_order = FrontOrder::Hold;
    let mut best_score = Bps(-1);
    for order in FrontOrder::ALL {
        let g = gate(order, facts);
        let s = if g <= 0 {
            Bps(0)
        } else {
            score_weighted(weights_for(order), &f, Bps(g), Bps(0))
        };
        if s.0 > best_score.0 {
            best_score = s;
            best_order = order;
        }
    }
    (best_order, best_score.max(Bps(0)))
}

/// GOAP-lite front decision: preconditions filter orders, utility picks among them.
#[inline]
pub fn decide_order(facts: &FrontFacts) -> FrontOrder {
    decide_order_scored(facts).0
}

/// L2 logistics priority in bps (higher = more urgent resupply/reinforcement task).
pub fn logistics_priority_bps(facts: &FrontFacts) -> i32 {
    let supply = clamp_bps(facts.supply_bps);
    let strength = clamp_bps(facts.strength_bps);
    let reserves = clamp_bps(facts.reserves_bps);
    let supply_deficit = 10_000 - supply;
    let strength_deficit = (6_000 - strength).max(0);
    let reserve_deficit = (1_000 - reserves).max(0) / 2;
    (supply_deficit + strength_deficit + reserve_deficit).clamp(0, 10_000)
}

/// Build a one-row utility table for callers that want to compare a custom order's weights
/// through the shared `dzygar-ai` toolkit (kept here as a helper for tests/tools).
pub fn weighted_order_table(weights: &[Bps]) -> UtilityTable {
    let mut table = UtilityTable::new();
    for w in weights {
        table.push_weight(*w);
    }
    table.push_action(&[Bps(10_000)], Bps(0));
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(supply: i32, strength: i32, enemy: i32, reserves: i32, encircled: bool) -> FrontFacts {
        FrontFacts {
            supply_bps: supply,
            strength_bps: strength,
            enemy_strength_bps: enemy,
            reserves_bps: reserves,
            encircled,
        }
    }

    #[test]
    fn all_five_orders_are_reachable() {
        assert_eq!(
            decide_order(&facts(9_000, 3_500, 5_000, 0, false)),
            FrontOrder::Hold
        );
        assert_eq!(
            decide_order(&facts(8_000, 8_000, 2_000, 0, false)),
            FrontOrder::Push
        );
        assert_eq!(
            decide_order(&facts(8_000, 8_000, 8_000, 0, false)),
            FrontOrder::Encircle
        );
        assert_eq!(
            decide_order(&facts(500, 8_000, 5_000, 1_000, false)),
            FrontOrder::Withdraw
        );
        assert_eq!(
            decide_order(&facts(0, 8_000, 5_000, 1_000, true)),
            FrontOrder::Withdraw
        );
        assert_eq!(
            decide_order(&facts(8_000, 3_000, 5_000, 2_000, false)),
            FrontOrder::Reinforce
        );
        assert_eq!(FRONT_ORDER_COUNT, 5);
        assert_eq!(FrontOrder::ALL.map(|o| o.as_u8()), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn preconditions_block_invalid_orders() {
        // Push blocked below supply 6000 and below strength 4000.
        assert_ne!(
            decide_order(&facts(5_999, 8_000, 2_000, 0, false)),
            FrontOrder::Push
        );
        assert_ne!(
            decide_order(&facts(8_000, 3_999, 2_000, 0, false)),
            FrontOrder::Push
        );
        // Encircle blocked below strength 7000 / supply 5000.
        assert_ne!(
            decide_order(&facts(8_000, 6_999, 9_000, 0, false)),
            FrontOrder::Encircle
        );
        assert_ne!(
            decide_order(&facts(4_999, 8_000, 9_000, 0, false)),
            FrontOrder::Encircle
        );
        // Reinforce blocked with zero reserves or at/above threshold.
        assert_ne!(
            decide_order(&facts(8_000, 3_000, 5_000, 0, false)),
            FrontOrder::Reinforce
        );
        assert_ne!(
            decide_order(&facts(8_000, 7_000, 5_000, 2_000, false)),
            FrontOrder::Reinforce
        );
        // Encircled front cannot Hold/Push/Encircle/Reinforce.
        let encircled = facts(8_000, 8_000, 2_000, 2_000, true);
        assert_eq!(decide_order(&encircled), FrontOrder::Withdraw);
    }

    #[test]
    fn decisions_are_deterministic_and_logistics_is_bounded() {
        let f = facts(4_000, 5_000, 6_000, 500, false);
        let a = decide_order_scored(&f);
        for _ in 0..100 {
            assert_eq!(decide_order_scored(&f), a);
        }
        assert_eq!(
            logistics_priority_bps(&facts(10_000, 10_000, 0, 1_000, false)),
            0
        );
        assert!(logistics_priority_bps(&facts(0, 0, 10_000, 0, true)) <= 10_000);
        assert_eq!(
            logistics_priority_bps(&facts(8_000, 5_000, 5_000, 500, false)),
            2_000 + 1_000 + 250
        );
        // The helper table scores through the shared toolkit.
        let table = weighted_order_table(&[Bps(10_000)]);
        let id = dzygar_ai::ActionId(0);
        assert_eq!(dzygar_ai::score(&table, &[4_000], id), Bps(4_000));
    }
}
