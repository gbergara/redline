//! Sanctions & embargo edges (paper §02 Economy v1.0 row; provenance `SANCTION.*`):
//! typed sparse edges with sender/target/kind/duration/compliance. Kinds:
//! 0 trade cap, 1 research penalty, 2 arms embargo, 3 asset freeze, 4 payment cut.

use dzygar_core::Bps;
use dzygar_flow::RejectCode;

use crate::ids::CountryId;
use crate::world::World;

pub const SANCTION_KIND_TRADE_CAP: u8 = 0;
pub const SANCTION_KIND_RESEARCH: u8 = 1;
pub const SANCTION_KIND_ARMS_EMBARGO: u8 = 2;
pub const SANCTION_KIND_ASSET_FREEZE: u8 = 3;
pub const SANCTION_KIND_PAYMENT_CUT: u8 = 4;
pub const SANCTION_KIND_COUNT: u8 = 5;

pub const SANCTION_PP_COST: i32 = 40;
pub const SANCTION_DEFAULT_COMPLIANCE_BPS: u16 = 8_000;
pub const SANCTION_TRADE_CAP_PER_EDGE_BPS: i32 = 2_000;
pub const SANCTION_TRADE_CAP_FLOOR_BPS: i32 = 2_000;
pub const SANCTION_RESEARCH_PENALTY_PER_EDGE_BPS: i32 = 500;
pub const SANCTION_RESEARCH_PENALTY_CAP_BPS: i32 = 5_000;
pub const SANCTION_ASSET_FREEZE_BPS: i32 = 500;
pub const SANCTION_PAYMENT_CUT_BPS: i32 = 1_000;

/// One sparse sanction edge. Sorted in `World::sanctions` by `(target, sender, kind)`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SanctionEdge {
    pub target: u32,
    pub sender: u32,
    pub kind: u8,
    pub until_tick: u64,
    pub compliance_bps: u16,
}

impl SanctionEdge {
    pub const fn active_at(&self, tick: u64) -> bool {
        tick < self.until_tick
    }
}

/// Impose or refresh a sanction edge: valid endpoints → kind range → days → PP cost → upsert.
pub fn impose_sanction(
    world: &mut World,
    from: CountryId,
    to: CountryId,
    kind: u8,
    days: u16,
    tick: u64,
) -> Result<(), RejectCode> {
    if !world.country_slots.is_valid(from) || !world.country_slots.is_valid(to) || from == to {
        return Err(RejectCode::InvalidTarget);
    }
    if kind >= SANCTION_KIND_COUNT || days == 0 || days > 3_650 {
        return Err(RejectCode::OutOfRange);
    }
    let fslot = from.slot();
    if world.countries.pp[fslot] < SANCTION_PP_COST {
        return Err(RejectCode::InsufficientPp);
    }
    let tslot = to.slot();
    let until = if days == u16::MAX {
        u64::MAX
    } else {
        tick.saturating_add(u64::from(days))
    };
    let edge = SanctionEdge {
        target: tslot as u32,
        sender: fslot as u32,
        kind,
        until_tick: until,
        compliance_bps: SANCTION_DEFAULT_COMPLIANCE_BPS,
    };
    world.countries.pp[fslot] = world.countries.pp[fslot].saturating_sub(SANCTION_PP_COST);
    match world
        .sanctions
        .binary_search_by_key(&(edge.target, edge.sender, edge.kind), |e| {
            (e.target, e.sender, e.kind)
        }) {
        Ok(pos) => {
            if world.sanctions[pos].until_tick < until {
                world.sanctions[pos].until_tick = until;
            }
            world.sanctions[pos].compliance_bps = SANCTION_DEFAULT_COMPLIANCE_BPS;
        }
        Err(pos) => world.sanctions.insert(pos, edge),
    }
    world.countries.dirty.set(fslot as u32);
    world.countries.dirty.set(tslot as u32);
    Ok(())
}

/// Drop expired edges (`until_tick <= tick`) and return how many were removed.
pub fn expire(world: &mut World, tick: u64) -> u32 {
    let before = world.sanctions.len();
    world.sanctions.retain(|e| tick < e.until_tick);
    (before - world.sanctions.len()) as u32
}

fn active_count(world: &World, target_slot: u32, kind: u8, tick: u64) -> i32 {
    world
        .sanctions
        .iter()
        .filter(|e| e.target == target_slot && e.kind == kind && e.active_at(tick))
        .count() as i32
}

#[inline]
pub fn active_sanctions(world: &World, target_slot: u32, tick: u64) -> i32 {
    world
        .sanctions
        .iter()
        .filter(|e| e.target == target_slot && e.active_at(tick))
        .count() as i32
}

/// Trade cap in bps for a target: 10 000 down 2 000 per active trade-cap sender, floor 2 000.
pub fn trade_cap_bps(world: &World, target_slot: u32, tick: u64) -> Bps {
    let n = active_count(world, target_slot, SANCTION_KIND_TRADE_CAP, tick);
    Bps((10_000 - n * SANCTION_TRADE_CAP_PER_EDGE_BPS).max(SANCTION_TRADE_CAP_FLOOR_BPS))
}

/// Research penalty in bps for a target: 500 per active research sanction sender, cap 5 000.
pub fn research_penalty_bps(world: &World, target_slot: u32, tick: u64) -> i32 {
    let n = active_count(world, target_slot, SANCTION_KIND_RESEARCH, tick);
    (n * SANCTION_RESEARCH_PENALTY_PER_EDGE_BPS).clamp(0, SANCTION_RESEARCH_PENALTY_CAP_BPS)
}

#[inline]
pub fn arms_embargoed(world: &World, target_slot: u32, tick: u64) -> bool {
    active_count(world, target_slot, SANCTION_KIND_ARMS_EMBARGO, tick) > 0
}

#[inline]
pub fn asset_freeze_penalty_bps(world: &World, target_slot: u32, tick: u64) -> i32 {
    active_count(world, target_slot, SANCTION_KIND_ASSET_FREEZE, tick) * SANCTION_ASSET_FREEZE_BPS
}

#[inline]
pub fn payment_cut_penalty_bps(world: &World, target_slot: u32, tick: u64) -> i32 {
    active_count(world, target_slot, SANCTION_KIND_PAYMENT_CUT, tick) * SANCTION_PAYMENT_CUT_BPS
}
