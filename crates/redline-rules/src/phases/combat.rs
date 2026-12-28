//! 07 Combat — daily attrition on active land fronts resolved by
//! [`crate::war::resolve_combat_day`] with a keyed roll
//! `substream(seed, tick, front_raw, PURP_FRONT_COMBAT)`. Encircle posture drains defender
//! supply; Reinforce converts reserves into strength; a breakthrough marks the front broken
//! (status 1), flips the defender anchor state's controller to the attacker and seeds basic
//! occupation/resistance. Broken fronts stop further supply/combat work.

use dzygar_core::EntityId;
use dzygar_core::rng::{PURP_FRONT_COMBAT, substream};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::airnav;
use crate::ids::FrontKind;
use crate::occupation::{OCC_INITIAL_CONTROL_BPS, OCC_INITIAL_RESISTANCE_BPS};
use crate::war::{
    self, POSTURE_REINFORCE, RESERVE_MAX, STRENGTH_MAX, STRENGTH_MIN, reinforce_transfer,
};
use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CombatPatch {
    pub front: u32,
    pub strength_a_delta: i32,
    pub strength_b_delta: i32,
    /// Supply drained from the attacker by the posture this day (negative delta).
    pub supply_a_delta: i32,
    /// Supply drained from the defender by an Encircle posture (negative delta).
    pub supply_b_delta: i32,
    pub reserves_a_delta: i32,
    pub reserves_b_delta: i32,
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
    let country_rows = world.countries.len();
    let slot_of = |raw: u32| (raw & 0x00FF_FFFF) as usize;
    let readiness = |raw: u32| -> i32 {
        let slot = slot_of(raw);
        if slot < country_rows {
            world.countries.readiness_bps[slot].0
        } else {
            war::COMBAT_READINESS_FULL_BPS
        }
    };
    let day = war::resolve_combat_day_coupled(
        f.strength_a[s],
        f.strength_b[s],
        f.supply_a[s].0,
        f.supply_b[s].0,
        readiness(f.a[s]),
        readiness(f.b[s]),
        f.posture[s],
        roll,
    );
    let mut strength_a_delta = -day.loss_a;
    let mut reserves_a_delta = 0;
    if f.posture[s] == POSTURE_REINFORCE {
        let (gain, spent) = reinforce_transfer(f.strength_a[s], f.reserves_a[s]);
        strength_a_delta += gain;
        reserves_a_delta -= spent;
    }
    CombatPatch {
        front,
        strength_a_delta,
        strength_b_delta: -day.loss_b,
        supply_a_delta: -day.drain_a,
        supply_b_delta: -day.drain_b,
        reserves_a_delta,
        reserves_b_delta: 0,
        broken: day.broken,
    }
}

pub fn merge(world: &mut World, patches: Vec<CombatPatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].front < w[1].front));
    let mut captures: Vec<(u32, u32)> = Vec::new(); // (state_b, attacker)
    let mut pool_pairs: Vec<(u32, u32)> = Vec::new(); // (attacker country, defender country)
    let mut signals = 0u32;
    {
        let f = &mut world.fronts;
        for p in patches {
            let s = p.front as usize;
            let old_supply_a = f.supply_a[s].0;
            let old_supply_b = f.supply_b[s].0;
            f.strength_a[s] = f.strength_a[s]
                .saturating_add(p.strength_a_delta)
                .clamp(STRENGTH_MIN, STRENGTH_MAX);
            f.strength_b[s] = f.strength_b[s]
                .saturating_add(p.strength_b_delta)
                .clamp(STRENGTH_MIN, STRENGTH_MAX);
            f.supply_a[s] = f.supply_a[s]
                .saturating_add(dzygar_core::Bps(p.supply_a_delta))
                .clamp(dzygar_core::Bps(0), dzygar_core::Bps(10_000));
            f.supply_b[s] = f.supply_b[s]
                .saturating_add(dzygar_core::Bps(p.supply_b_delta))
                .clamp(dzygar_core::Bps(0), dzygar_core::Bps(10_000));
            f.reserves_a[s] = f.reserves_a[s]
                .saturating_add(p.reserves_a_delta)
                .clamp(0, RESERVE_MAX);
            f.reserves_b[s] = f.reserves_b[s]
                .saturating_add(p.reserves_b_delta)
                .clamp(0, RESERVE_MAX);
            let was_active = f.status[s] == 0;
            if p.broken && was_active {
                f.status[s] = 1;
                f.wake.clear(p.front);
                captures.push((f.state_b[s], f.a[s]));
                signals = signals.saturating_add(1);
            }
            if was_active {
                pool_pairs.push((f.a[s], f.b[s]));
                let crossed = crate::signals::front_supply_crossed(old_supply_a, f.supply_a[s].0)
                    || crate::signals::front_supply_crossed(old_supply_b, f.supply_b[s].0);
                if crossed && f.status[s] == 0 {
                    f.wake.set(p.front);
                }
            }
            f.dirty.set(p.front);
        }
    }
    // Air/naval theatre attrition: active fronts expose each side's pools to the enemy's
    // counter-pressure (deterministic fixed-point loss; zero pools stay unchanged).
    let country_rows = world.countries.len();
    for (raw_a, raw_b) in pool_pairs {
        let a = (raw_a & 0x00FF_FFFF) as usize;
        let b = (raw_b & 0x00FF_FFFF) as usize;
        if a >= country_rows || b >= country_rows || a == b {
            continue;
        }
        let air_a = world.countries.air_pool_bps[a].0;
        let air_b = world.countries.air_pool_bps[b].0;
        let naval_a = world.countries.naval_pool_bps[a].0;
        let naval_b = world.countries.naval_pool_bps[b].0;
        let air_loss_a = airnav::air_attrition_loss_bps(air_a, air_b).0;
        let air_loss_b = airnav::air_attrition_loss_bps(air_b, air_a).0;
        let naval_loss_a = airnav::naval_attrition_loss_bps(naval_a, naval_b).0;
        let naval_loss_b = airnav::naval_attrition_loss_bps(naval_b, naval_a).0;
        let c = &mut world.countries;
        if air_loss_a != 0 {
            c.air_pool_bps[a] = dzygar_core::Bps((air_a - air_loss_a).max(0));
            c.dirty.set(raw_a & 0x00FF_FFFF);
            signals = signals.saturating_add(1);
        }
        if air_loss_b != 0 {
            c.air_pool_bps[b] = dzygar_core::Bps((air_b - air_loss_b).max(0));
            c.dirty.set(raw_b & 0x00FF_FFFF);
            signals = signals.saturating_add(1);
        }
        if naval_loss_a != 0 {
            c.naval_pool_bps[a] = dzygar_core::Bps((naval_a - naval_loss_a).max(0));
            c.dirty.set(raw_a & 0x00FF_FFFF);
            signals = signals.saturating_add(1);
        }
        if naval_loss_b != 0 {
            c.naval_pool_bps[b] = dzygar_core::Bps((naval_b - naval_loss_b).max(0));
            c.dirty.set(raw_b & 0x00FF_FFFF);
            signals = signals.saturating_add(1);
        }
    }
    // Occupation: a broken front hands the defender's anchor state to the attacker.
    for (state_b, attacker) in captures {
        let slot = state_b as usize;
        if slot >= world.states.len() {
            continue;
        }
        let owner = world.states.owner[slot];
        if world.states.controller[slot] != attacker {
            world.states.controller[slot] = attacker;
            world.states.control_bps[slot] = dzygar_core::Bps(OCC_INITIAL_CONTROL_BPS);
            world.states.resistance_bps[slot] = dzygar_core::Bps(OCC_INITIAL_RESISTANCE_BPS);
            world.states.dirty.set(state_b);
            if owner != attacker {
                world.mark_occupied(state_b);
            } else {
                world.clear_occupied(state_b);
            }
            signals = signals.saturating_add(1);
        }
    }
    MergeOutcome { signals }
}
