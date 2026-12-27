//! 03 Diplomacy — Phase 0 stub: the weekly vote tally bumps political power for every active
//! country. Bloc shards, treaties and UN/NATO machinery arrive with the statecraft pack.

use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DiplomacyPatch {
    pub slot: u32,
    pub pp_delta: i32,
}

pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.country_slots.iter_alive().collect()
}

pub fn eval(_world: &World, slot: u32, cx: &TickCtx) -> DiplomacyPatch {
    let pp_delta = if cx.day().is_weekly() { 1 } else { 0 };
    DiplomacyPatch { slot, pp_delta }
}

pub fn merge(world: &mut World, patches: Vec<DiplomacyPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].slot < w[1].slot));
    let c = &mut world.countries;
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        if p.pp_delta != 0 {
            c.pp[s] = c.pp[s].saturating_add(p.pp_delta).clamp(0, 5_000);
        }
        c.dirty.set(p.slot);
        if cx.day().is_weekly() {
            signals = signals.saturating_add(1);
        }
    }
    MergeOutcome { signals }
}
