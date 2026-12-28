//! One land front model (Phase 1 slice): attacker posture, effective power from strength ×
//! supply, daily attrition and a breakthrough threshold. Pure fixed-point formulas, locked by
//! `tests/parity_war.rs`; provenance rows under `WAR.*` in `docs/provenance.md`.

use dzygar_core::{Bps, div_round, mul_bps};

/// Attacker postures (paper §06 L2 vocabulary: Hold / Push / Encircle / Withdraw / Reinforce).
pub const POSTURE_HOLD: u8 = 0;
pub const POSTURE_PUSH: u8 = 1;
pub const POSTURE_ENCIRCLE: u8 = 2;
pub const POSTURE_WITHDRAW: u8 = 3;
pub const POSTURE_REINFORCE: u8 = 4;
pub const POSTURE_COUNT: u8 = 5;

/// Defender entrenchment bonus (+10% effective power).
pub const DEFENDER_BONUS_BPS: i32 = 1_000;
/// Full combat readiness factor (10 000 bps = 100%).
pub const COMBAT_READINESS_FULL_BPS: i32 = 10_000;
/// Strength bounds (bps-like 0..=10_000 scale, floor 100 keeps a broken army on the map).
pub const STRENGTH_MIN: i32 = 100;
pub const STRENGTH_MAX: i32 = 9_900;
/// Attacker loss divisor against defender effective power; defender loss divisor against
/// attacker effective power (defender suffers ~25% more attrition per point of enemy power).
pub const ATTRITION_DIV_ATTACKER: i64 = 250;
pub const ATTRITION_DIV_DEFENDER: i64 = 200;
/// Supply recovery per day in the supply phase (bps toward full supply).
pub const SUPPLY_RECOVERY_PER_DAY_BPS: i32 = 150;
/// Encircle posture drains this much extra defender supply per combat day (bps).
pub const ENCIRCLE_DEFENDER_DRAIN_BPS: i32 = 100;
/// Reinforce posture converts up to this much reserve into strength per day.
pub const REINFORCE_STRENGTH_GAIN_PER_DAY: i32 = 100;
/// Initial reserves on a generated front side (bps-like points).
pub const RESERVE_INITIAL: i32 = 2_000;
/// Reserve ceiling per front side.
pub const RESERVE_MAX: i32 = 4_000;

/// WAR.POSTURE — effective-power modifier applied to the attacker's strength × supply.
#[inline]
pub const fn posture_modifier_bps(posture: u8) -> i32 {
    match posture {
        POSTURE_HOLD => 1_000,
        POSTURE_PUSH => 2_000,
        POSTURE_ENCIRCLE => 1_500,
        POSTURE_WITHDRAW => -2_000,
        POSTURE_REINFORCE => 0,
        _ => 0,
    }
}

/// WAR.POSTURE — supply drain per combat day caused by the attacker's posture.
#[inline]
pub const fn posture_supply_drain_bps(posture: u8) -> i32 {
    match posture {
        POSTURE_HOLD => 50,
        POSTURE_PUSH => 200,
        POSTURE_ENCIRCLE => 150,
        POSTURE_WITHDRAW => 25,
        POSTURE_REINFORCE => 0,
        _ => 50,
    }
}

/// WAR.COMBAT_DAY — deterministic outcome of one day of fighting on a front segment.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CombatDay {
    /// Effective power of attacker and defender (in strength-bps units).
    pub eff_a: i32,
    pub eff_b: i32,
    /// Strength lost this day (bps points removed in the merge step).
    pub loss_a: i32,
    pub loss_b: i32,
    /// Supply drained from the attacker this day (bps).
    pub drain_a: i32,
    /// Extra supply drained from the defender by an Encircle posture (bps).
    pub drain_b: i32,
    /// True when the defender collapses to the floor while the attacker is stronger.
    pub broken: bool,
}

/// WAR.COMBAT_DAY / WAR.READINESS — resolve one day with explicit readiness factors:
///
/// * `eff_a = strength_a × supply_a × (1 + posture_mod) × readiness_a`
/// * `eff_b = strength_b × supply_b × 1.10 × readiness_b` (defender entrenchment)
/// * `loss_a = round(eff_b / 250) + (roll / 3) % 3`
/// * `loss_b = round(eff_a / 200) + roll % 3`
/// * broken when `strength_b − loss_b ≤ 100` and `eff_a > eff_b`
///
/// Readiness factors are clamped to 0..=10_000 bps; 10 000 is full readiness (identity).
#[allow(clippy::too_many_arguments)]
pub fn resolve_combat_day_coupled(
    strength_a: i32,
    strength_b: i32,
    supply_a: i32,
    supply_b: i32,
    readiness_a: i32,
    readiness_b: i32,
    posture: u8,
    roll: i32,
) -> CombatDay {
    let sa = strength_a.clamp(0, STRENGTH_MAX);
    let sb = strength_b.clamp(0, STRENGTH_MAX);
    let sup_a = supply_a.clamp(0, 10_000);
    let sup_b = supply_b.clamp(0, 10_000);
    let ready_a = readiness_a.clamp(0, COMBAT_READINESS_FULL_BPS);
    let ready_b = readiness_b.clamp(0, COMBAT_READINESS_FULL_BPS);
    let att_mod = Bps(10_000 + posture_modifier_bps(posture));
    let eff_a = mul_bps(
        mul_bps(mul_bps(i64::from(sa), Bps(sup_a)), att_mod),
        Bps(ready_a),
    ) as i32;
    let eff_b = mul_bps(
        mul_bps(
            mul_bps(i64::from(sb), Bps(sup_b)),
            Bps(10_000 + DEFENDER_BONUS_BPS),
        ),
        Bps(ready_b),
    ) as i32;
    let roll = roll.rem_euclid(10_000);
    let loss_a = div_round(i64::from(eff_b), ATTRITION_DIV_ATTACKER) as i32 + (roll / 3) % 3;
    let loss_b = div_round(i64::from(eff_a), ATTRITION_DIV_DEFENDER) as i32 + roll % 3;
    let broken = sb - loss_b <= STRENGTH_MIN && eff_a > eff_b;
    let drain_b = if posture == POSTURE_ENCIRCLE {
        ENCIRCLE_DEFENDER_DRAIN_BPS
    } else {
        0
    };
    CombatDay {
        eff_a,
        eff_b,
        loss_a,
        loss_b,
        drain_a: posture_supply_drain_bps(posture),
        drain_b,
        broken,
    }
}

/// WAR.COMBAT_DAY — resolve one day at full readiness for both sides.
pub fn resolve_combat_day(
    strength_a: i32,
    strength_b: i32,
    supply_a: i32,
    supply_b: i32,
    posture: u8,
    roll: i32,
) -> CombatDay {
    resolve_combat_day_coupled(
        strength_a,
        strength_b,
        supply_a,
        supply_b,
        COMBAT_READINESS_FULL_BPS,
        COMBAT_READINESS_FULL_BPS,
        posture,
        roll,
    )
}

/// WAR.REINFORCE — daily strength gained and reserve spent by a Reinforce order.
///
/// Transfers at most `REINFORCE_STRENGTH_GAIN_PER_DAY`, limited by the room to `STRENGTH_MAX`
/// and by the reserves on hand. Returns `(strength_gain, reserve_spent)`.
pub fn reinforce_transfer(strength: i32, reserves: i32) -> (i32, i32) {
    if reserves <= 0 || strength >= STRENGTH_MAX {
        return (0, 0);
    }
    let room = (STRENGTH_MAX - strength).max(0);
    let gain = room.min(reserves).clamp(0, REINFORCE_STRENGTH_GAIN_PER_DAY);
    (gain, gain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posture_tables_cover_all_five_orders() {
        assert_eq!(POSTURE_COUNT, 5);
        assert_eq!(posture_modifier_bps(POSTURE_HOLD), 1_000);
        assert_eq!(posture_modifier_bps(POSTURE_PUSH), 2_000);
        assert_eq!(posture_modifier_bps(POSTURE_ENCIRCLE), 1_500);
        assert_eq!(posture_modifier_bps(POSTURE_WITHDRAW), -2_000);
        assert_eq!(posture_modifier_bps(POSTURE_REINFORCE), 0);
        assert_eq!(posture_supply_drain_bps(POSTURE_PUSH), 200);
        assert_eq!(posture_supply_drain_bps(POSTURE_REINFORCE), 0);
        assert_eq!(posture_supply_drain_bps(POSTURE_HOLD), 50);
    }
}
