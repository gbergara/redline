//! 03 Diplomacy — weekly political-power gain (with the UN +10% membership bonus), NATO
//! pending-application processing (30-day gate) and the weekly UN vote/step + subject-tier
//! refresh. Bloc and UN structures live in `crate::diplomacy` / `crate::un`.

use crate::calendar::RedlineTick;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

/// Base weekly political-power gain before the UN membership bonus.
pub const WEEKLY_PP_BASE: i32 = 10;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DiplomacyPatch {
    pub slot: u32,
    pub pp_delta: i32,
    /// True when a pending NATO application reaches its 30-day processing day.
    pub nato_process: bool,
}

pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.country_slots.iter_alive().collect()
}

pub fn eval(world: &World, slot: u32, cx: &TickCtx) -> DiplomacyPatch {
    let s = slot as usize;
    let pp_delta = if cx.day().is_weekly() {
        crate::un::pp_gain_with_bonus(WEEKLY_PP_BASE, world.countries.un_member[s] != 0)
    } else {
        0
    };
    let nato_process = world.countries.nato_status[s] == crate::diplomacy::NATO_PENDING
        && cx.tick
            >= world.countries.nato_applied_tick[s]
                .saturating_add(crate::diplomacy::NATO_PROCESSING_DAYS);
    DiplomacyPatch {
        slot,
        pp_delta,
        nato_process,
    }
}

pub fn merge(world: &mut World, patches: Vec<DiplomacyPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].slot < w[1].slot));
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        if p.pp_delta != 0 {
            world.countries.pp[s] = world.countries.pp[s]
                .saturating_add(p.pp_delta)
                .clamp(0, 5_000);
        }
        if p.nato_process && crate::diplomacy::process_nato_application(world, s, cx.tick) {
            signals = signals.saturating_add(1);
        }
        world.countries.dirty.set(p.slot);
        if cx.day().is_weekly() {
            signals = signals.saturating_add(1);
        }
    }
    if cx.day().is_weekly() {
        let cast = crate::un::step(world, cx.tick, cx.seed);
        signals = signals.saturating_add(cast);
        let tier_changes = crate::diplomacy::refresh_subject_tiers(world);
        signals = signals.saturating_add(tier_changes);
        let expired = crate::sanctions::expire(world, cx.tick);
        signals = signals.saturating_add(expired);
    }
    MergeOutcome { signals }
}
