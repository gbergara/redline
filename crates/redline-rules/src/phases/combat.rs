//! 07 Combat — Phase 0 stub: one keyed roll per active front per day nudges both sides' strength
//! toward the centre. Uses the paper's `substream(seed, tick, front_id, PURP_FRONT_COMBAT)`.

use dzygar_core::EntityId;
use dzygar_core::rng::{PURP_FRONT_COMBAT, substream};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::ids::FrontKind;
use crate::world::World;

/// Front strength bounds (stub; real formation strength arrives with the war pack).
pub const STRENGTH_MIN: i32 = 100;
pub const STRENGTH_MAX: i32 = 9_900;
pub const STRENGTH_CENTRE: i32 = 5_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CombatPatch {
    pub front: u32,
    pub strength_a_delta: i32,
    pub strength_b_delta: i32,
}

pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.front_slots.iter_alive().collect()
}

pub fn eval(world: &World, front: u32, cx: &TickCtx) -> CombatPatch {
    let s = front as usize;
    let f = &world.fronts;
    // Actor key is the full generational handle, exactly like the paper's `front.0`.
    let generation = world.front_slots.generations()[s];
    let raw_id = EntityId::<FrontKind>::new(front, generation).raw();
    let mut rng = substream(cx.seed, cx.tick, raw_id, PURP_FRONT_COMBAT);
    let roll = rng.next_below(10_000) as i32; // fixed-point roll, never f64

    let sa = f.strength_a[s];
    let sb = f.strength_b[s];
    let strength_a_delta = (STRENGTH_CENTRE - sa)
        .clamp(-20, 20)
        .saturating_sub(roll % 5);
    let strength_b_delta = (STRENGTH_CENTRE - sb)
        .clamp(-20, 20)
        .saturating_sub((roll / 5) % 5);
    CombatPatch {
        front,
        strength_a_delta,
        strength_b_delta,
    }
}

pub fn merge(world: &mut World, patches: Vec<CombatPatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].front < w[1].front));
    let f = &mut world.fronts;
    for p in patches {
        let s = p.front as usize;
        f.strength_a[s] = f.strength_a[s]
            .saturating_add(p.strength_a_delta)
            .clamp(STRENGTH_MIN, STRENGTH_MAX);
        f.strength_b[s] = f.strength_b[s]
            .saturating_add(p.strength_b_delta)
            .clamp(STRENGTH_MIN, STRENGTH_MAX);
        f.dirty.set(p.front);
    }
    MergeOutcome::default()
}
