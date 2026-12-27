//! 06 Supply — Phase 0 stub: each active front segment's supply drifts toward full (10_000 bps).
//! State-level depots and corridor flow replace this in Phase 3.

use dzygar_core::Bps;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SupplyPatch {
    pub front: u32,
    pub supply_a_delta: i32,
    pub supply_b_delta: i32,
}

pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.front_slots.iter_alive().collect()
}

pub fn eval(world: &World, front: u32, _cx: &TickCtx) -> SupplyPatch {
    let s = front as usize;
    let f = &world.fronts;
    let supply_a_delta = (10_000 - f.supply_a[s].0).clamp(-100, 100);
    let supply_b_delta = (10_000 - f.supply_b[s].0).clamp(-100, 100);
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
