//! 02 Politics — Phase 0 stub: bounded stability / war-support drift toward neutral, with a
//! stronger monthly correction on each country's staggered day. Seats, factions and laws land in
//! Phase 2.

use crate::calendar::RedlineTick;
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
        // Monthly faction confidence / decay tick plus active-policy social effects, law
        // stances, the UN membership bonus (+1% stability) and a minority-government drag.
        war_support_delta = war_support_delta.saturating_add((4_000 - war_support).clamp(-8, 8));
        let modifiers = crate::policy::policy_modifiers(world, s, cx.tick);
        let (law_stab, law_ws) = crate::politics::law_monthly_effects(world, s);
        let un_stab = crate::un::stability_bonus_bps(world.countries.un_member[s] != 0);
        let gov_pen = if crate::politics::coalition_governs(world, s) {
            0
        } else {
            crate::politics::NON_GOVERNING_STABILITY_PENALTY_BPS
        };
        stability_delta = stability_delta
            .saturating_add(modifiers.stability_per_month_bps)
            .saturating_add(law_stab)
            .saturating_add(un_stab)
            .saturating_sub(gov_pen);
        war_support_delta = war_support_delta.saturating_add(law_ws);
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
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        {
            let c = &mut world.countries;
            let stab = Bps(c.stability[s].0.saturating_add(p.stability_delta));
            c.stability[s] = stab.clamp(Bps(0), Bps(10_000));
            let ws = Bps(c.war_support[s].0.saturating_add(p.war_support_delta));
            c.war_support[s] = ws.clamp(Bps(0), Bps(10_000));
        }
        if day.is_stagger_day(p.slot) {
            crate::politics::drift_faction_opinions(world, s);
            crate::tech::advance_doctrine_month(world, s);
            crate::corruption::advance_monthly(world, s);
            signals = signals.saturating_add(1);
        }
        crate::tech::advance_research_day(world, s, cx.tick);
        world.countries.dirty.set(p.slot);
    }
    MergeOutcome { signals }
}
