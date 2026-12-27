//! 01 Economy — Phase 0 stub. Daily fiscal drift, staggered monthly budget close, staggered
//! quarterly GDP revision. Real Appendix-B formulas (interest, inflation ring, growth) arrive in
//! Phase 1 with their parity fixtures.

use dzygar_core::rng::substream;
use dzygar_core::{Bps, Cents, Micro, div_round, mul_bps};
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

/// Local RNG purpose: quarterly GDP revision per country.
pub const PURP_ECONOMY_GROWTH: u16 = 6;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EconomyPatch {
    pub slot: u32,
    pub treasury_delta: Cents,
    pub pp_delta: i32,
    pub gdp_delta_micro: Micro,
}

/// Active countries: every alive slot (the economy runs for the whole live set).
pub fn plan(world: &World, _cx: &TickCtx) -> Vec<u32> {
    world.country_slots.iter_alive().collect()
}

pub fn eval(world: &World, slot: u32, cx: &TickCtx) -> EconomyPatch {
    let s = slot as usize;
    let day = cx.day();
    let c = &world.countries;

    // Daily fiscal drift in cents: tax take on one day of GDP minus 90% of it spent.
    let gdp = c.gdp_micro[s].0;
    let gdp_cents = div_round(gdp, 10_000); // 1 cent = 10_000 micro
    let daily = div_round(gdp_cents, 365);
    let rate = Bps(c.tax_corp[s].0.saturating_add(c.tax_pop[s].0));
    let income = mul_bps(daily, rate);
    let spending = mul_bps(income, Bps(9_000));
    let treasury_delta = Cents(income.saturating_sub(spending));

    // Monthly budget close, staggered: political capital from stability (0..=10 per month).
    let pp_delta = if day.is_stagger_day(slot) {
        c.stability[s].0 / 1_000
    } else {
        0
    };

    // Quarterly GDP revision, staggered inside Mar/Jun/Sep/Dec: bounded -30..=+79 bps.
    let gdp_delta_micro = if day.is_quarter_slot_day(slot) {
        let mut rng = substream(cx.seed, cx.tick, slot, PURP_ECONOMY_GROWTH);
        let growth_bps = rng.next_below(110) as i32 - 30;
        Micro(mul_bps(gdp, Bps(growth_bps)))
    } else {
        Micro(0)
    };

    EconomyPatch {
        slot,
        treasury_delta,
        pp_delta,
        gdp_delta_micro,
    }
}

pub fn merge(world: &mut World, patches: Vec<EconomyPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(
        patches.windows(2).all(|w| w[0].slot < w[1].slot),
        "economy patches must merge in ascending slot order"
    );
    let day = cx.day();
    let c = &mut world.countries;
    let mut signals = 0u32;
    for p in patches {
        let s = p.slot as usize;
        c.treasury[s] = c.treasury[s].saturating_add(p.treasury_delta);
        c.gdp_micro[s] = c.gdp_micro[s].saturating_add(p.gdp_delta_micro);
        if p.pp_delta != 0 {
            c.pp[s] = c.pp[s].saturating_add(p.pp_delta).clamp(0, 5_000);
            if day.is_stagger_day(p.slot) {
                signals = signals.saturating_add(1);
            }
        }
        c.dirty.set(p.slot);
    }
    MergeOutcome { signals }
}
