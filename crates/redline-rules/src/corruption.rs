//! Corruption stock (paper §02 Economy v1.0 Corruption row; provenance `CORRUPTION.*`).
//! Stock is 0..=10 000 bps (0–100%). Monthly drift moves up to 100 bps toward a structural
//! target driven by low stability and high tension; the stock leaks monthly revenue bps
//! (collection efficiency = 10 000 − corruption) and slows economic capacity. The
//! anti-corruption drive spends PP to cut the stock and buys a small stability gain.

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

pub const CORRUPTION_MAX_BPS: i32 = 10_000;
pub const CORRUPTION_DRIFT_STEP_BPS: i32 = 100;
pub const CORRUPTION_STABILITY_PIVOT_BPS: i32 = 4_500;
pub const CORRUPTION_TENSION_PIVOT_BPS: i32 = 3_000;
pub const ANTI_CORRUPTION_PP_COST: i32 = 60;
pub const ANTI_CORRUPTION_REDUCTION_BPS: i32 = 500;
pub const ANTI_CORRUPTION_STABILITY_BPS: i32 = 50;

/// Revenue collection efficiency in bps: `10 000 − corruption` (0..=10 000).
#[inline]
pub fn collection_efficiency_bps(corruption_bps: i32) -> i32 {
    10_000 - corruption_bps.clamp(0, CORRUPTION_MAX_BPS)
}

/// Structural corruption target:
/// `clamp((4500 − stability)/2 + max(tension − 3000, 0)/4, 0, 10_000)`.
#[inline]
pub fn corruption_target_bps(stability_bps: i32, tension_bps: i32) -> i32 {
    let stab_term = (CORRUPTION_STABILITY_PIVOT_BPS - stability_bps) / 2;
    let tension_term = (tension_bps - CORRUPTION_TENSION_PIVOT_BPS).max(0) / 4;
    (stab_term + tension_term).clamp(0, CORRUPTION_MAX_BPS)
}

/// One monthly drift step toward the target, capped at ±100 bps.
#[inline]
pub fn corruption_monthly_step(current_bps: i32, target_bps: i32) -> i32 {
    let delta =
        (target_bps - current_bps).clamp(-CORRUPTION_DRIFT_STEP_BPS, CORRUPTION_DRIFT_STEP_BPS);
    (current_bps + delta).clamp(0, CORRUPTION_MAX_BPS)
}

/// Monthly corruption drift on the country's staggered politics day.
pub fn advance_monthly(world: &mut World, slot: usize) -> i32 {
    let stability = world.countries.stability[slot].0;
    let tension = world.countries.tension[slot].0;
    let current = world.countries.corruption_bps[slot].0;
    let target = corruption_target_bps(stability, tension);
    let next = corruption_monthly_step(current, target);
    world.countries.corruption_bps[slot] = Bps(next);
    next
}

/// Anti-corruption drive: 60 PP → corruption −500 bps, stability +50 bps.
pub fn anti_corruption_drive(world: &mut World, country: CountryId) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(country) {
        return Err(RejectCode::InvalidTarget);
    }
    let slot = country.slot();
    if world.countries.pp[slot] < ANTI_CORRUPTION_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let c = &mut world.countries;
    c.pp[slot] = c.pp[slot].saturating_sub(ANTI_CORRUPTION_PP_COST);
    c.corruption_bps[slot] = Bps(c.corruption_bps[slot]
        .0
        .saturating_sub(ANTI_CORRUPTION_REDUCTION_BPS)
        .clamp(0, CORRUPTION_MAX_BPS));
    c.stability[slot] = Bps(c.stability[slot]
        .0
        .saturating_add(ANTI_CORRUPTION_STABILITY_BPS)
        .clamp(0, 10_000));
    c.dirty.set(slot as u32);
    Ok(())
}
