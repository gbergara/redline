//! 07 Combat — Phase 1 land front model: daily attrition on active fronts resolved by
//! [`crate::war::resolve_combat_day`] with a keyed roll
//! `substream(seed, tick, front_raw, PURP_FRONT_COMBAT)`. A breakthrough marks the front
//! broken (status 1) and stops further supply/combat work on it.

use dzygar_core::EntityId;
use dzygar_core::rng::{PURP_FRONT_COMBAT, substream};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::ids::FrontKind;
use crate::war::{self, STRENGTH_MAX, STRENGTH_MIN};
use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CombatPatch {
    pub front: u32,
    pub strength_a_delta: i32,
    pub strength_b_delta: i32,
    /// Supply drained from the attacker by the posture this day (negative delta).
    pub supply_a_delta: i32,
    pub broken: bool,
}

/// Active fronts only (status == 0), ascending slot.
pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world
        .front_slots
        .iter_alive()
        .filter(|front| world.fronts.status[*front as usize] == 0)
        .collect()
}

pub fn eval(world: &World, front: u32, cx: &TickCtx) -> CombatPatch {
    let s = front as usize;
    let f = &world.fronts;
    // Actor key is the full generational handle, exactly like the paper's `front.0`.
    let generation = world.front_slots.generations()[s];
    let raw_id = EntityId::<FrontKind>::new(front, generation).raw();
    let roll = substream(cx.seed, cx.tick, raw_id, PURP_FRONT_COMBAT).next_below(10_000) as i32;
    let day = war::resolve_combat_day(
        f.strength_a[s],
        f.strength_b[s],
        f.supply_a[s].0,
        f.supply_b[s].0,
        f.posture[s],
        roll,
    );
    CombatPatch {
        front,
        strength_a_delta: -day.loss_a,
        strength_b_delta: -day.loss_b,
        supply_a_delta: -day.drain_a,
        broken: day.broken,
    }
}

pub fn merge(world: &mut World, patches: Vec<CombatPatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].front < w[1].front));
    let f = &mut world.fronts;
    let mut signals = 0u32;
    for p in patches {
        let s = p.front as usize;
        f.strength_a[s] = f.strength_a[s]
            .saturating_add(p.strength_a_delta)
            .clamp(STRENGTH_MIN, STRENGTH_MAX);
        f.strength_b[s] = f.strength_b[s]
            .saturating_add(p.strength_b_delta)
            .clamp(STRENGTH_MIN, STRENGTH_MAX);
        f.supply_a[s] = f.supply_a[s]
            .saturating_add(dzygar_core::Bps(p.supply_a_delta))
            .clamp(dzygar_core::Bps(0), dzygar_core::Bps(10_000));
        if p.broken && f.status[s] == 0 {
            f.status[s] = 1;
            signals = signals.saturating_add(1);
        }
        f.dirty.set(p.front);
    }
    MergeOutcome { signals }
}
