//! 06 Supply — Phase 1 slice: active land fronts recover supply toward full (10_000 bps) at
//! `SUPPLY_RECOVERY_PER_DAY_BPS` per day; the Combat phase drains the attacker's supply by the
//! posture's daily cost. Broken fronts no longer recover or fight.

use dzygar_core::Bps;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::war::SUPPLY_RECOVERY_PER_DAY_BPS;
use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SupplyPatch {
    pub front: u32,
    pub supply_a_delta: i32,
    pub supply_b_delta: i32,
}

/// Active fronts only (status == 0), ascending slot.
pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world
        .front_slots
        .iter_alive()
        .filter(|front| world.fronts.status[*front as usize] == 0)
        .collect()
}

pub fn eval(world: &World, front: u32, _cx: &TickCtx) -> SupplyPatch {
    let s = front as usize;
    let f = &world.fronts;
    let supply_a_delta = (10_000 - f.supply_a[s].0).clamp(0, SUPPLY_RECOVERY_PER_DAY_BPS);
    let supply_b_delta = (10_000 - f.supply_b[s].0).clamp(0, SUPPLY_RECOVERY_PER_DAY_BPS);
    SupplyPatch {
        front,
        supply_a_delta,
        supply_b_delta,
    }
}

pub fn merge(world: &mut World, patches: Vec<SupplyPatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].front < w[1].front));
    let f = &mut world.fronts;
    for p in patches {
        let s = p.front as usize;
        f.supply_a[s] = f.supply_a[s]
            .saturating_add(Bps(p.supply_a_delta))
            .clamp(Bps(0), Bps(10_000));
        f.supply_b[s] = f.supply_b[s]
            .saturating_add(Bps(p.supply_b_delta))
            .clamp(Bps(0), Bps(10_000));
        f.dirty.set(p.front);
    }
    MergeOutcome::default()
}
