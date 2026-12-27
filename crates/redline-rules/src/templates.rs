//! Three generic procedural shock templates for minor / regional powers (Phase 1 slice).
//!
//! Unlike the six authored crisis cards (fixed windows, one-shot per country), templates are
//! repeatable monthly hazard rolls evaluated on each country's staggered day. Magnitudes are
//! drawn from a keyed substream, so a schedule never depends on another actor's draws.
//! Provenance rows `TEMPLATE.*` in `docs/provenance.md`.

use dzygar_core::rng::substream;
use dzygar_events::{HazardCadence, hazard_bps};

use crate::crisis::CrisisEffect;
use crate::influence::{RANK_LARGE, RANK_REGIONAL};
use crate::world::World;

/// Number of built-in generic templates.
pub const TEMPLATE_COUNT: usize = 3;
/// Local RNG purpose: monthly template fire roll.
pub const PURP_TEMPLATE: u16 = 7;
/// Local RNG purpose: procedural magnitude draws.
pub const PURP_TEMPLATE_MAG: u16 = 8;

/// Eligibility test for a template.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TemplateTrigger {
    /// Eligible when the country's power rank is at or below `rank` (larger number = weaker).
    RankAtLeast(u8),
    /// Eligible while stability is below the threshold.
    StabilityBelow(dzygar_core::Bps),
}

/// One authored template definition.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TemplateDef {
    pub trigger: TemplateTrigger,
    pub base_mtth_days: u32,
}

/// The three templates, indexed 0..2:
/// 0 · Commodity swing (regional / minor economies): treasury ±(300 000 + 1 500 × draw) cents.
/// 1 · Natural disaster (stability below 70%): stability −(200 + draw/5), treasury
///     −(1 000 000 + 1 500 × draw) cents.
/// 2 · Political scandal (large power and below): stability −(150 + draw/6), PP −(10 + draw/50).
pub const TEMPLATES: [TemplateDef; TEMPLATE_COUNT] = [
    TemplateDef {
        trigger: TemplateTrigger::RankAtLeast(RANK_REGIONAL),
        base_mtth_days: 180,
    },
    TemplateDef {
        trigger: TemplateTrigger::StabilityBelow(dzygar_core::Bps(7_000)),
        base_mtth_days: 480,
    },
    TemplateDef {
        trigger: TemplateTrigger::RankAtLeast(RANK_LARGE),
        base_mtth_days: 360,
    },
];

const ZERO: CrisisEffect = CrisisEffect {
    stability_bps: 0,
    war_support_bps: 0,
    treasury_cents: 0,
    pp_delta: 0,
    policy_rate_bps: 0,
    baseline_spend_bps: 0,
};

/// Actor key for a `(template, country slot)` pair: distinct high nibble so template streams
/// never collide with crisis cards or other purposes.
#[inline]
pub const fn actor_key(template: usize, slot: u32) -> u32 {
    ((template as u32) << 24) | 0x0080_0000 | (slot & 0x007F_FFFF)
}

/// Is the template eligible for this country right now?
pub fn eligible(world: &World, slot: usize, template: usize) -> bool {
    let def = &TEMPLATES[template];
    match def.trigger {
        TemplateTrigger::RankAtLeast(rank) => world.countries.power_rank[slot] >= rank,
        TemplateTrigger::StabilityBelow(threshold) => {
            world.countries.stability[slot].0 < threshold.0
        }
    }
}

/// Evaluate the monthly template roll for a country. `None` when ineligible or the hazard roll
/// misses; `Some(effect)` when it fires, with magnitudes from the keyed substream.
pub fn evaluate(
    world: &World,
    slot: usize,
    template: usize,
    tick: u64,
    seed: u64,
) -> Option<CrisisEffect> {
    if template >= TEMPLATE_COUNT || !eligible(world, slot, template) {
        return None;
    }
    let def = &TEMPLATES[template];
    let p = hazard_bps(def.base_mtth_days, HazardCadence::Monthly);
    let actor = actor_key(template, slot as u32);
    let roll = substream(seed, tick, actor, PURP_TEMPLATE).next_below(10_000) as i32;
    if roll >= p.0 {
        return None;
    }
    let mut mag = substream(seed, tick, actor, PURP_TEMPLATE_MAG);
    let a = mag.next_below(1_000) as i64;
    let b = mag.next_below(1_000) as i64;
    Some(match template {
        0 => {
            let amount = 300_000 + 1_500 * a;
            let sign = if b % 2 == 0 { 1 } else { -1 };
            CrisisEffect {
                treasury_cents: sign * amount,
                ..ZERO
            }
        }
        1 => CrisisEffect {
            stability_bps: -(200 + (a / 5) as i32),
            treasury_cents: -(1_000_000 + 1_500 * b),
            ..ZERO
        },
        2 => CrisisEffect {
            stability_bps: -(150 + (a / 6) as i32),
            pp_delta: -(10 + (b / 50) as i32),
            ..ZERO
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_templates_are_defined_with_valid_mtth() {
        assert_eq!(TEMPLATES.len(), TEMPLATE_COUNT);
        for (i, t) in TEMPLATES.iter().enumerate() {
            assert!(t.base_mtth_days >= 60, "template {i}");
            // Monthly hazard never hits the 90% cap for these MTTHs.
            assert!(hazard_bps(t.base_mtth_days, HazardCadence::Monthly).0 <= 1_667);
        }
        // Distinct actor high nibbles.
        assert_ne!(actor_key(0, 0), actor_key(1, 0));
        assert_ne!(actor_key(0, 0), actor_key(0, 1));
    }
}
