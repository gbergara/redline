//! Influence mechanics from Appendix B card 4: pool / slots / gates / manual spread / autonomy
//! helpers and the tick-boundary actions [`spread_influence`] and [`attempt_coup`].
//!
//! Constants and formulas are recorded in `docs/provenance.md` under `INFL.*` FormulaIds and
//! locked by `tests/parity_influence.rs`.

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::{CountryId, EdgeKind};
use crate::world::World;

/// INFL.POOL — every recipient's pool is 10,000 bps: domestic share + Σ foreign shares.
pub const INFLUENCE_POOL_BPS: i32 = 10_000;
/// INFL.SPREAD — manual spread costs 50 PP.
pub const MANUAL_SPREAD_PP_COST: i32 = 50;
/// INFL.SPREAD — 30-day cooldown per sender.
pub const MANUAL_SPREAD_COOLDOWN_DAYS: u64 = 30;
/// INFL.SPREAD — base +150 bps before rank modifiers.
pub const MANUAL_SPREAD_BASE_BPS: i32 = 150;
/// INFL.AUTONOMY — reduce-autonomy action cost / cooldown / duration / step.
pub const REDUCE_AUTONOMY_PP_COST: i32 = 50;
pub const REDUCE_AUTONOMY_COOLDOWN_DAYS: u64 = 15;
pub const REDUCE_AUTONOMY_DURATION_DAYS: u64 = 30;
pub const REDUCE_AUTONOMY_STEP_BPS: i32 = 1_200; // −12% per action
pub const REDUCE_AUTONOMY_GATE_BPS: i32 = 500; // requires ≥ 5% share
/// INFL.GATES — coup unlocks at ≥ 50%, satellite at ≥ 81%.
pub const COUP_GATE_BPS: i32 = 5_000;
pub const SATELLITE_GATE_BPS: i32 = 8_100;
/// Influence edge weight applied at the tick boundary when a coup succeeds.
pub const COUP_STABILITY_HIT_BPS: i32 = 2_000;
pub const COUP_WAR_SUPPORT_HIT_BPS: i32 = 1_000;

/// Sentinel for "never happened" tick columns (cooldowns start open).
pub const NO_TICK: u64 = u64::MAX;

/// Power rank stored in `CountryArena::power_rank` (0 = strongest).
pub const RANK_SUPERPOWER: u8 = 0;
pub const RANK_GREAT: u8 = 1;
pub const RANK_LARGE: u8 = 2;
pub const RANK_REGIONAL: u8 = 3;
pub const RANK_MINOR: u8 = 4;

/// INFL.SLOTS — base 3 + rank bonus: superpower 7, great 6, large 5, regional 4, minor 3.
#[inline]
pub const fn power_rank_slots(rank: u8) -> u8 {
    match rank {
        RANK_SUPERPOWER => 7,
        RANK_GREAT => 6,
        RANK_LARGE => 5,
        RANK_REGIONAL => 4,
        _ => 3,
    }
}

/// INFL.RANK_MODIFIER — power-rank influence modifier: +50% superpower down to −25% minor.
#[inline]
pub const fn rank_influence_modifier(rank: u8) -> Bps {
    match rank {
        RANK_SUPERPOWER => Bps(5_000),
        RANK_GREAT => Bps(2_500),
        RANK_LARGE => Bps(0),
        RANK_REGIONAL => Bps(-1_000),
        _ => Bps(-2_500),
    }
}

/// INFL.SPREAD — bps added by one manual spread: `150 × (1 + rank_modifier)`.
#[inline]
pub fn manual_spread_bps(rank: u8) -> Bps {
    let mult = 10_000i64 + i64::from(rank_influence_modifier(rank).0);
    Bps(dzygar_core::mul_bps(i64::from(MANUAL_SPREAD_BASE_BPS), Bps(mult as i32)) as i32)
}

/// INFL.GATES — coup unlocked at share ≥ 50%.
#[inline]
pub const fn coup_unlocked(share_bps: Bps) -> bool {
    share_bps.0 >= COUP_GATE_BPS
}

/// INFL.GATES — satellite unlocked at share ≥ 81%.
#[inline]
pub const fn satellite_unlocked(share_bps: Bps) -> bool {
    share_bps.0 >= SATELLITE_GATE_BPS
}

/// INFL.AUTONOMY — reduce autonomy requires ≥ 5% share.
#[inline]
pub const fn can_reduce_autonomy(share_bps: Bps) -> bool {
    share_bps.0 >= REDUCE_AUTONOMY_GATE_BPS
}

/// INFL.AUTONOMY — one action multiplies autonomy by `(10_000 − 1_200) / 10_000` (−12%).
#[inline]
pub fn reduce_autonomy_step(autonomy_bps: Bps) -> Bps {
    Bps(dzygar_core::mul_bps(
        i64::from(autonomy_bps.0),
        Bps(10_000 - REDUCE_AUTONOMY_STEP_BPS),
    ) as i32)
}

/// Domestic share of a recipient's pool once foreign shares are counted (clamped to 0..=10_000).
#[inline]
pub fn domestic_share(foreign_total_bps: Bps) -> Bps {
    Bps((INFLUENCE_POOL_BPS - foreign_total_bps.0.max(0)).clamp(0, INFLUENCE_POOL_BPS))
}

/// Index of the `(owner → target)` edge, if it exists (rows scanned in slot order).
pub fn find_edge(world: &World, owner_raw: u32, target_raw: u32) -> Option<usize> {
    let inf = &world.influence;
    (0..inf.owner.len()).find(|&e| inf.owner[e] == owner_raw && inf.target[e] == target_raw)
}

/// Share an owner currently holds in a target (`Bps(0)` when there is no edge).
pub fn edge_share(world: &World, owner_raw: u32, target_raw: u32) -> Bps {
    find_edge(world, owner_raw, target_raw).map_or(Bps(0), |e| world.influence.share_bps[e])
}

/// Sum of all foreign shares an owner holds across targets.
pub fn foreign_share_total(world: &World, owner_raw: u32) -> Bps {
    let inf = &world.influence;
    let mut total: i64 = 0;
    for e in 0..inf.owner.len() {
        if inf.owner[e] == owner_raw {
            total = total.saturating_add(i64::from(inf.share_bps[e].0));
        }
    }
    Bps(total.clamp(0, i64::from(i32::MAX)) as i32)
}

/// Number of distinct targets with a positive share from this owner (slots in use).
pub fn slots_used(world: &World, owner_raw: u32) -> u8 {
    let inf = &world.influence;
    let mut used = 0u8;
    for e in 0..inf.owner.len() {
        if inf.owner[e] == owner_raw && inf.share_bps[e].0 > 0 {
            used = used.saturating_add(1);
        }
    }
    used
}

/// INFL.SPREAD — the tick-boundary manual spread action. Validates in a fixed order:
/// targets → PP (50) → 30-day cooldown → slot availability → pool headroom (10,000 bps).
/// On success deducts PP, updates/creates the edge, stamps the cooldown and marks dirty rows.
pub fn spread_influence(
    world: &mut World,
    from: CountryId,
    to: CountryId,
    tick: u64,
) -> Result<Bps, RejectCode> {
    if !world.country_slots.is_valid(from) || !world.country_slots.is_valid(to) || from == to {
        return Err(RejectCode::InvalidTarget);
    }
    let from_slot = from.slot();
    let from_raw = from.raw();
    let to_raw = to.raw();
    let rank = world.countries.power_rank[from_slot];
    let amount = manual_spread_bps(rank);

    if world.countries.pp[from_slot] < MANUAL_SPREAD_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let last = world.countries.last_spread_tick[from_slot];
    if last != NO_TICK && tick < last.saturating_add(MANUAL_SPREAD_COOLDOWN_DAYS) {
        return Err(RejectCode::CooldownActive);
    }
    let existing = find_edge(world, from_raw, to_raw);
    if existing.is_none() && slots_used(world, from_raw) >= power_rank_slots(rank) {
        return Err(RejectCode::SlotsFull);
    }
    let used_pool = foreign_share_total(world, from_raw);
    if used_pool.0.saturating_add(amount.0) > INFLUENCE_POOL_BPS {
        return Err(RejectCode::PoolExhausted);
    }

    // All validations passed: mutate.
    world.countries.pp[from_slot] =
        world.countries.pp[from_slot].saturating_sub(MANUAL_SPREAD_PP_COST);
    world.countries.last_spread_tick[from_slot] = tick;
    match existing {
        Some(e) => {
            let next = world.influence.share_bps[e].saturating_add(amount);
            world.influence.share_bps[e] = next.clamp(Bps(0), Bps(INFLUENCE_POOL_BPS));
            world.influence.dirty.set(e as u32);
        }
        None => {
            let id = world.edge_slots.alloc::<EdgeKind>();
            let slot = id.slot();
            debug_assert_eq!(slot, world.influence.len());
            world.influence.push(from_raw, to_raw, amount);
            world.influence.dirty.set(slot as u32);
            world.rebuild_influence_buckets();
        }
    }
    world.countries.dirty.set(from_slot as u32);
    world.countries.dirty.set(to.slot() as u32);
    Ok(amount)
}

/// INFL.AUTONOMY — the tick-boundary reduce-autonomy action: requires ≥ 5% share, 50 PP and a
/// 15-day cooldown per target; multiplies the target's autonomy by 0.88 for 30 days (the
/// original value is restored by an Events-phase expiry entry; repeated actions inside the
/// window stack the step and extend the expiry).
pub fn reduce_autonomy(
    world: &mut World,
    from: CountryId,
    to: CountryId,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(from) || !world.country_slots.is_valid(to) || from == to {
        return Err(RejectCode::InvalidTarget);
    }
    let share = edge_share(world, from.raw(), to.raw());
    if !can_reduce_autonomy(share) {
        return Err(RejectCode::GateClosed);
    }
    let fs = from.slot();
    let ts = to.slot();
    if world.countries.pp[fs] < REDUCE_AUTONOMY_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let last = world.countries.last_autonomy_tick[ts];
    if last != NO_TICK && tick < last.saturating_add(REDUCE_AUTONOMY_COOLDOWN_DAYS) {
        return Err(RejectCode::CooldownActive);
    }
    let c = &mut world.countries;
    if c.autonomy_until[ts] == 0 {
        c.autonomy_restore_bps[ts] = c.autonomy_bps[ts];
    }
    c.autonomy_bps[ts] = reduce_autonomy_step(c.autonomy_bps[ts]);
    c.autonomy_until[ts] = tick.saturating_add(REDUCE_AUTONOMY_DURATION_DAYS);
    c.last_autonomy_tick[ts] = tick;
    c.pp[fs] = c.pp[fs].saturating_sub(REDUCE_AUTONOMY_PP_COST);
    c.dirty.set(fs as u32);
    c.dirty.set(ts as u32);
    let expiry = (
        tick.saturating_add(REDUCE_AUTONOMY_DURATION_DAYS),
        ts as u32,
    );
    let pos = world
        .autonomy_expiries
        .binary_search(&expiry)
        .unwrap_or_else(|e| e);
    world.autonomy_expiries.insert(pos, expiry);
    crate::diplomacy::advance_subject_tier(world, ts);
    Ok(())
}

/// INFL.GATES — the tick-boundary coup action. Refused with `GateClosed` below 50% share.
/// A successful coup shakes the target's stability and war support.
pub fn attempt_coup(world: &mut World, from: CountryId, to: CountryId) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(from) || !world.country_slots.is_valid(to) || from == to {
        return Err(RejectCode::InvalidTarget);
    }
    let share = edge_share(world, from.raw(), to.raw());
    if !coup_unlocked(share) {
        return Err(RejectCode::GateClosed);
    }
    let tslot = to.slot();
    let c = &mut world.countries;
    let stab = c.stability[tslot].0.saturating_sub(COUP_STABILITY_HIT_BPS);
    c.stability[tslot] = Bps(stab.clamp(0, 10_000));
    let ws = c.war_support[tslot]
        .0
        .saturating_sub(COUP_WAR_SUPPORT_HIT_BPS);
    c.war_support[tslot] = Bps(ws.clamp(0, 10_000));
    c.dirty.set(tslot as u32);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_tables_match_card_4() {
        for (rank, slots, spread) in [
            (RANK_SUPERPOWER, 7, 225),
            (RANK_GREAT, 6, 188),
            (RANK_LARGE, 5, 150),
            (RANK_REGIONAL, 4, 135),
            (RANK_MINOR, 3, 113),
        ] {
            assert_eq!(power_rank_slots(rank), slots, "rank {rank}");
            assert_eq!(manual_spread_bps(rank), Bps(spread), "rank {rank}");
        }
    }

    #[test]
    fn gates_and_autonomy_step_match_card_4() {
        assert!(!coup_unlocked(Bps(4_999)));
        assert!(coup_unlocked(Bps(5_000)));
        assert!(!satellite_unlocked(Bps(8_099)));
        assert!(satellite_unlocked(Bps(8_100)));
        assert!(!can_reduce_autonomy(Bps(499)));
        assert!(can_reduce_autonomy(Bps(500)));
        assert_eq!(reduce_autonomy_step(Bps(10_000)), Bps(8_800));
        assert_eq!(reduce_autonomy_step(Bps(8_800)), Bps(7_744));
        assert_eq!(domestic_share(Bps(3_000)), Bps(7_000));
        assert_eq!(domestic_share(Bps(12_000)), Bps(0));
    }
}
