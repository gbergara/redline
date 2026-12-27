//! 02 Politics — Phase 0 stub: bounded stability / war-support drift toward neutral, with a
//! stronger monthly correction on each country's staggered day. Seats, factions and laws land in
//! Phase 2.

use dzygar_core::Bps;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PoliticsPatch {
    pub slot: u32,
    pub stability_delta: i32,
    pub war_support_delta: i32,
}

pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.country_slots.iter_alive().collect()
}

pub fn eval(world: &World, slot: u32, cx: &TickCtx) -> PoliticsPatch {
    let s = slot as usize;
    let c = &world.countries;
    let stability = c.stability[s].0;
    let war_support = c.war_support[s].0;

    let mut stability_delta = (5_000 - stability).clamp(-2, 2);
    let mut war_support_delta = (4_000 - war_support).clamp(-2, 2);
    if cx.day().is_stagger_day(slot) {
        // Monthly faction confidence / decay tick plus active-policy social effects.
        war_support_delta = war_support_delta.saturating_add((4_000 - war_support).clamp(-8, 8));
        let modifiers = crate::policy::policy_modifiers(world, s, cx.tick);
        stability_delta = stability_delta.saturating_add(modifiers.stability_per_month_bps);
    }
    PoliticsPatch {
        slot,
        stability_delta,
        war_support_delta,
    }
}

pub fn merge(world: &mut World, patches: Vec<PoliticsPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(
        patches.windows(2).all(|w| w[0].slot < w[1].slot),
        "politics patches must merge in ascending slot order"
    );
    let day = cx.day();
    let c = &mut world.countries;
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        let stab = Bps(c.stability[s].0.saturating_add(p.stability_delta));
        c.stability[s] = stab.clamp(Bps(0), Bps(10_000));
        let ws = Bps(c.war_support[s].0.saturating_add(p.war_support_delta));
        c.war_support[s] = ws.clamp(Bps(0), Bps(10_000));
        c.dirty.set(p.slot);
        if day.is_stagger_day(p.slot) {
            signals = signals.saturating_add(1);
        }
    }
    MergeOutcome { signals }
}
