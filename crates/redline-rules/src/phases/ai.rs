//! 05 AI — Phase 0 stub: one deterministic cabinet call per country on its staggered day
//! (`slot mod 28 + 1`), drawing a posture from a keyed substream. The real bounded cabinet
//! (dzygar-ai, redline-ai; paper §06) replaces the body in Phase 2 without changing the cadence.

use dzygar_core::rng::{PURP_AI_TIEBREAK, substream};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

/// Six grand-strategy postures (paper §06 L0): SURVIVE..EXPAND.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Posture {
    Survive = 0,
    Retrench = 1,
    Hedge = 2,
    Build = 3,
    Assert = 4,
    Expand = 5,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiPatch {
    pub slot: u32,
    pub posture: u8,
}

/// Countries whose staggered cabinet day is today (≈ 1/28 of the live set per day).
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let day = cx.day();
    if !(1..=28).contains(&day.day()) {
        return Vec::new();
    }
    world
        .country_slots
        .iter_alive()
        .filter(|slot| day.is_stagger_day(*slot))
        .collect()
}

pub fn eval(_world: &World, slot: u32, cx: &TickCtx) -> AiPatch {
    let mut rng = substream(cx.seed, cx.tick, slot, PURP_AI_TIEBREAK);
    let posture = rng.next_below(6) as u8;
    AiPatch { slot, posture }
}

pub fn merge(world: &mut World, patches: Vec<AiPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].slot < w[1].slot));
    let day = cx.day();
    let mut signals = 0u32;
    for p in patches {
        debug_assert!(day.is_stagger_day(p.slot));
        let s = p.slot as usize;
        let c = &mut world.countries;
        c.ai_serial[s] = c.ai_serial[s].saturating_add(1);
        c.dirty.set(p.slot);
        let _ = p.posture; // the chosen posture becomes an order in Phase 2
        signals = signals.saturating_add(1);
    }
    MergeOutcome { signals }
}
