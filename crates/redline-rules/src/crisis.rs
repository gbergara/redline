//! Dynamic-history crisis cards for the Phase 1 slice: six authored cards evaluated weekly
//! through the `dzygar-events` hazard window (Appendix B card 7).
//!
//! Each card is a data record: earliest/latest window, a closed precondition vocabulary,
//! MTTH modifiers, a fire effect and an alt-history fallback effect. Per country, three masks
//! track the engine state: `crisis_armed` (precondition met at least once), `crisis_resolved`
//! (fired, alt-fired or archived) and `crisis_alt` (alt fallback fired).
//!
//! Weekly evaluation rule: on Mondays, for each country and each unresolved card:
//! * tick before `earliest` → nothing;
//! * inside the window: if the precondition holds, roll
//!   `substream(seed, tick, actor, PURP_EVENT_HAZARD).next_below(10_000) < hazard_bps(mtth_eff)`
//!   with `mtth_eff = base × Π(mod factors)`; hit → fire, miss → mark armed;
//! * after `latest`: armed → alt-history fallback fires; never armed → archived with no effect.

use crate::calendar::from_ymd;
use dzygar_core::rng::{PURP_EVENT_HAZARD, substream};
use dzygar_core::{Bps, div_round};
use dzygar_events::{HazardCadence, effective_mtth_days, hazard_bps};

use crate::economy::CYCLE_RECESSION;
use crate::world::World;

/// Number of built-in crisis cards (one bit per card in the country masks).
pub const CRISIS_COUNT: usize = 6;
/// Bitmask with every built-in card bit set.
pub const ALL_CARDS_MASK: u8 = (1u8 << CRISIS_COUNT) - 1;

/// Fixed-point effects applied to the country when a card fires (or its alt fallback).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CrisisEffect {
    pub stability_bps: i32,
    pub war_support_bps: i32,
    pub treasury_cents: i64,
    pub pp_delta: i32,
    pub policy_rate_bps: i32,
    pub baseline_spend_bps: i32,
}

/// Closed precondition vocabulary for the slice.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CrisisCond {
    StabilityBelow(Bps),
    /// `debt / GDP` ratio expressed in bps of (% × 100): 9_000 = 90% of GDP.
    DebtRatioAbove(Bps),
    InflationAbove(Bps),
    ThreatAbove(Bps),
    /// Exchange-rate factor above a threshold (10_000 = 1.0).
    FxAbove(Bps),
    CycleRecession,
}

/// A conditional MTTH multiplier (`10_000` = ×1, `5_000` = ×0.5).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CrisisMod {
    pub cond: CrisisCond,
    pub factor_bps: i32,
}

/// One authored crisis card.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CrisisDef {
    pub earliest_tick: u64,
    pub latest_tick: u64,
    pub base_mtth_days: u32,
    pub min_mtth_days: u32,
    pub max_mtth_days: u32,
    pub cond: CrisisCond,
    pub mods: &'static [CrisisMod],
    pub fire: CrisisEffect,
    pub alt: CrisisEffect,
}

const fn ymd(y: i32, m: u32, d: u32) -> u64 {
    from_ymd(y, m, d).0
}

const E: CrisisEffect = CrisisEffect {
    stability_bps: 0,
    war_support_bps: 0,
    treasury_cents: 0,
    pp_delta: 0,
    policy_rate_bps: 0,
    baseline_spend_bps: 0,
};

const S: u32 = 45; // default min MTTH days for fast-moving cards
const W2001: u64 = ymd(2001, 1, 1);
const W2010_END: u64 = ymd(2010, 12, 31);
const W2012_END: u64 = ymd(2012, 12, 31);

/// The six built-in crisis cards, indexed 0..5 (bit position in the country masks).
pub const CRISES: [CrisisDef; CRISIS_COUNT] = [
    // 0 · Bond-market stress: high debt makes a market strike likely; it forces austerity-era
    //     costs (stability, cash, a rate hike).
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: ymd(2005, 12, 31),
        base_mtth_days: 240,
        min_mtth_days: 60,
        max_mtth_days: 720,
        cond: CrisisCond::DebtRatioAbove(Bps(9_000)),
        mods: &[
            CrisisMod {
                cond: CrisisCond::StabilityBelow(Bps(5_000)),
                factor_bps: 5_000,
            },
            CrisisMod {
                cond: CrisisCond::ThreatAbove(Bps(3_000)),
                factor_bps: 8_000,
            },
        ],
        fire: CrisisEffect {
            stability_bps: -500,
            treasury_cents: -2_000_000,
            pp_delta: -30,
            policy_rate_bps: 150,
            ..E
        },
        alt: CrisisEffect {
            stability_bps: -150,
            pp_delta: -10,
            ..E
        },
    },
    // 1 · Inflation spike: persistent high prints trigger a tightening shock.
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: W2010_END,
        base_mtth_days: 300,
        min_mtth_days: 60,
        max_mtth_days: 900,
        cond: CrisisCond::InflationAbove(Bps(400)),
        mods: &[CrisisMod {
            cond: CrisisCond::StabilityBelow(Bps(4_500)),
            factor_bps: 7_000,
        }],
        fire: CrisisEffect {
            stability_bps: -300,
            pp_delta: -20,
            policy_rate_bps: 200,
            ..E
        },
        alt: CrisisEffect { pp_delta: -5, ..E },
    },
    // 2 · Recession slump: a quarterly recession print makes a policy crisis likely; the
    //     response eases rates and spends on counter-cyclical support.
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: W2012_END,
        base_mtth_days: 260,
        min_mtth_days: 60,
        max_mtth_days: 780,
        cond: CrisisCond::CycleRecession,
        mods: &[CrisisMod {
            cond: CrisisCond::StabilityBelow(Bps(5_200)),
            factor_bps: 6_000,
        }],
        fire: CrisisEffect {
            stability_bps: -350,
            war_support_bps: -200,
            treasury_cents: -1_500_000,
            pp_delta: -25,
            policy_rate_bps: -150,
            ..E
        },
        alt: CrisisEffect {
            stability_bps: -100,
            ..E
        },
    },
    // 3 · Social unrest: low stability; inflation makes it more likely.
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: W2012_END,
        base_mtth_days: 200,
        min_mtth_days: S,
        max_mtth_days: 600,
        cond: CrisisCond::StabilityBelow(Bps(4_800)),
        mods: &[CrisisMod {
            cond: CrisisCond::InflationAbove(Bps(300)),
            factor_bps: 7_000,
        }],
        fire: CrisisEffect {
            stability_bps: -400,
            pp_delta: -30,
            ..E
        },
        alt: CrisisEffect {
            stability_bps: -120,
            ..E
        },
    },
    // 4 · External security crisis: elevated threat; the government rallies support at a
    //     fiscal and political cost.
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: W2012_END,
        base_mtth_days: 220,
        min_mtth_days: 60,
        max_mtth_days: 660,
        cond: CrisisCond::ThreatAbove(Bps(3_000)),
        mods: &[],
        fire: CrisisEffect {
            war_support_bps: 300,
            stability_bps: -200,
            treasury_cents: -2_500_000,
            pp_delta: -20,
            ..E
        },
        alt: CrisisEffect {
            stability_bps: -80,
            ..E
        },
    },
    // 5 · Currency strain: a weak exchange-rate factor; high inflation makes it more likely.
    CrisisDef {
        earliest_tick: W2001,
        latest_tick: W2012_END,
        base_mtth_days: 280,
        min_mtth_days: 60,
        max_mtth_days: 840,
        cond: CrisisCond::FxAbove(Bps(11_000)),
        mods: &[CrisisMod {
            cond: CrisisCond::InflationAbove(Bps(350)),
            factor_bps: 7_000,
        }],
        fire: CrisisEffect {
            stability_bps: -250,
            pp_delta: -20,
            treasury_cents: -1_000_000,
            policy_rate_bps: 200,
            ..E
        },
        alt: CrisisEffect {
            stability_bps: -100,
            pp_delta: -5,
            ..E
        },
    },
];

/// Evaluate one closed precondition for a country slot.
pub fn cond_met(world: &World, slot: usize, cond: CrisisCond) -> bool {
    let c = &world.countries;
    match cond {
        CrisisCond::StabilityBelow(bps) => c.stability[slot].0 < bps.0,
        CrisisCond::DebtRatioAbove(bps) => {
            let gdp_cents = div_round(c.gdp_micro[slot].0, 10_000).max(1);
            let ratio_bps = div_round(c.debt[slot].0.saturating_mul(10_000), gdp_cents);
            ratio_bps > i64::from(bps.0)
        }
        CrisisCond::InflationAbove(bps) => c.annual_inflation_bps(slot).0 > bps.0,
        CrisisCond::ThreatAbove(bps) => c.threat[slot].0 > bps.0,
        CrisisCond::FxAbove(bps) => c.fx_factor[slot].0 > bps.0,
        CrisisCond::CycleRecession => c.cycle_stage[slot] == CYCLE_RECESSION,
    }
}

/// Effective MTTH in days for this country and card: base × Π(active modifier factors),
/// rounded half away from zero and clamped to `[min, max]`.
pub fn mtth_eff_days(world: &World, slot: usize, card: usize) -> u32 {
    let def = &CRISES[card];
    let mut factors = [0i32; 4];
    let mut n = 0usize;
    for m in def.mods {
        if cond_met(world, slot, m.cond) && n < factors.len() {
            factors[n] = m.factor_bps;
            n += 1;
        }
    }
    effective_mtth_days(
        def.base_mtth_days,
        &factors[..n],
        def.min_mtth_days,
        def.max_mtth_days,
    )
}

/// Weekly hazard roll for one `(card, country)` pair. `actor = card << 20 | slot`.
pub fn weekly_hazard_bps(world: &World, slot: usize, card: usize) -> Bps {
    hazard_bps(mtth_eff_days(world, slot, card), HazardCadence::Weekly)
}

/// Result of one weekly evaluation of a card for a country.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CrisisEvent {
    /// Nothing happens this week.
    None,
    /// Precondition met, hazard roll missed: card becomes (or stays) armed.
    Armed,
    /// Hazard hit: the card fires with its main effect.
    Fired(CrisisEffect),
    /// Window closed after being armed: alt-history fallback fires instead.
    AltFired(CrisisEffect),
    /// Window closed while never armed: archived with no side effect.
    Archived,
}

/// Pure evaluation of one card-week. The caller persists the mask bits.
pub fn eval_week(
    world: &World,
    slot: usize,
    card: usize,
    tick: u64,
    seed: u64,
    armed_so_far: bool,
) -> CrisisEvent {
    let def = &CRISES[card];
    if tick < def.earliest_tick {
        return CrisisEvent::None;
    }
    if tick > def.latest_tick {
        return if armed_so_far {
            CrisisEvent::AltFired(def.alt)
        } else {
            CrisisEvent::Archived
        };
    }
    if !cond_met(world, slot, def.cond) {
        return CrisisEvent::None;
    }
    let p = weekly_hazard_bps(world, slot, card);
    let actor = ((card as u32) << 20) | (slot as u32 & 0x000F_FFFF);
    let roll = substream(seed, tick, actor, PURP_EVENT_HAZARD).next_below(10_000) as i32;
    if roll < p.0 {
        CrisisEvent::Fired(def.fire)
    } else {
        CrisisEvent::Armed
    }
}

/// Apply a card's fire / alt effects to a country row with the usual bounded clamps.
pub fn apply_effect(world: &mut World, slot: usize, e: &CrisisEffect) {
    let c = &mut world.countries;
    if e.stability_bps != 0 {
        c.stability[slot] = Bps(c.stability[slot]
            .0
            .saturating_add(e.stability_bps)
            .clamp(0, 10_000));
    }
    if e.war_support_bps != 0 {
        c.war_support[slot] = Bps(c.war_support[slot]
            .0
            .saturating_add(e.war_support_bps)
            .clamp(0, 10_000));
    }
    if e.pp_delta != 0 {
        c.pp[slot] = c.pp[slot].saturating_add(e.pp_delta).clamp(0, 5_000);
    }
    if e.policy_rate_bps != 0 {
        c.policy_rate[slot] = Bps(c.policy_rate[slot]
            .0
            .saturating_add(e.policy_rate_bps)
            .clamp(0, 5_000));
    }
    if e.baseline_spend_bps != 0 {
        c.baseline_spend[slot] = Bps(c.baseline_spend[slot]
            .0
            .saturating_add(e.baseline_spend_bps)
            .clamp(1_000, 15_000));
    }
    if e.treasury_cents > 0 {
        c.treasury[slot] = c.treasury[slot].saturating_add(dzygar_core::Cents(e.treasury_cents));
    } else if e.treasury_cents < 0 {
        let need = e.treasury_cents.saturating_neg();
        let have = c.treasury[slot].0.max(0);
        if have >= need {
            c.treasury[slot] = dzygar_core::Cents(have - need);
        } else {
            c.treasury[slot] = dzygar_core::Cents(0);
            c.debt[slot] = c.debt[slot].saturating_add(dzygar_core::Cents(need - have));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crisis_table_metadata_is_valid() {
        assert_eq!(CRISES.len(), CRISIS_COUNT);
        for (i, c) in CRISES.iter().enumerate() {
            assert!(c.earliest_tick < c.latest_tick, "card {i}");
            assert!(c.min_mtth_days <= c.base_mtth_days, "card {i}");
            assert!(c.base_mtth_days <= c.max_mtth_days, "card {i}");
            assert!(c.min_mtth_days >= 1, "card {i}");
            assert!(c.fire != E || c.alt != E, "card {i} has no effect");
        }
        // Windows are spread across the first decade of the slice.
        assert_eq!(CRISES[0].earliest_tick, from_ymd(2001, 1, 1).0);
        assert_ne!(CRISES[0].latest_tick, CRISES[1].latest_tick);
    }
}
