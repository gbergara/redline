//! Inverted signal index and sparse wake queues (paper §07 "subscriptions, not polling").
//!
//! Crisis cards subscribe to bucketed country signals once; phases publish only when a
//! touched country's signal bit flips. Publishing walks `SignalIndex::subscribers(key)` (small,
//! sorted) and sets the country's `crisis_dirty_mask` bit, never the card catalog or all
//! countries. Front wake-ups are a sparse per-front bitset: supply/combat merges set only the
//! affected front slot; the AI phase reads that bitset directly.

use crate::calendar::from_ymd;
use dzygar_core::{Bps, div_round};
use dzygar_events::SignalIndex;

use crate::crisis::{CRISES, CRISIS_COUNT};
use crate::economy::CYCLE_RECESSION;
use crate::war::STRENGTH_MIN;
use crate::world::World;

/// Crisis signal keys (stable numeric ids; the compiler-facing key space starts at 1).
pub const SIG_DEBT_HIGH: u32 = 1;
pub const SIG_INFLATION_HIGH: u32 = 2;
pub const SIG_RECESSION: u32 = 3;
pub const SIG_STABILITY_LOW: u32 = 4;
pub const SIG_THREAT_HIGH: u32 = 5;
pub const SIG_FX_HIGH: u32 = 6;

/// Signal keys in ascending order.
pub const CRISIS_SIGNAL_KEYS: [u32; 6] = [
    SIG_DEBT_HIGH,
    SIG_INFLATION_HIGH,
    SIG_RECESSION,
    SIG_STABILITY_LOW,
    SIG_THREAT_HIGH,
    SIG_FX_HIGH,
];

/// Fraction signal thresholds (matching the authored base preconditions in `crisis.rs`).
pub const SIG_DEBT_RATIO_BPS: i32 = 9_000;
pub const SIG_INFLATION_BPS: i32 = 400;
pub const SIG_STABILITY_BPS: i32 = 4_800;
pub const SIG_THREAT_BPS: i32 = 3_000;
pub const SIG_FX_BPS: i32 = 11_000;

/// Earliest tick any built-in crisis card window opens (2001-01-01). Before it, signal
/// publication and crisis evaluation are skipped entirely.
pub const SIGNAL_EPOCH_TICK: u64 = from_ymd(2001, 1, 1).0;

/// Front wake thresholds: crossing these publishes a front wake for daily L2 reaction.
pub const FRONT_WAKE_SUPPLY_RISK_BPS: i32 = 3_000;
pub const FRONT_WAKE_STRENGTH_RISK_BPS: i32 = 4_000;

/// Map a crisis card index to its subscribed signal key.
pub const fn card_signal_key(card: usize) -> u32 {
    match card {
        0 => SIG_DEBT_HIGH,
        1 => SIG_INFLATION_HIGH,
        2 => SIG_RECESSION,
        3 => SIG_STABILITY_LOW,
        4 => SIG_THREAT_HIGH,
        5 => SIG_FX_HIGH,
        _ => 0,
    }
}

/// Bit position inside a country's `crisis_signal_state` / `crisis_dirty_mask`.
#[inline]
pub const fn signal_bit(key: u32) -> u8 {
    if key >= 1 && key <= 8 {
        1u8 << (key - 1)
    } else {
        0
    }
}

/// Build the inverted signal index for the built-in crisis cards: `signal key -> card ids`.
pub fn crisis_signal_index() -> SignalIndex {
    let mut index = SignalIndex::new();
    for card in 0..CRISIS_COUNT {
        let key = card_signal_key(card);
        if key != 0 {
            index.subscribe(key, card as u32);
        }
    }
    index
}

/// Current bucketed signal mask for one country (bits from [`signal_bit`]).
pub fn country_signal_mask(world: &World, slot: usize) -> u8 {
    let c = &world.countries;
    let mut mask = 0u8;
    let gdp_cents = div_round(c.gdp_micro[slot].0, 10_000).max(1);
    let debt_ratio_bps = div_round(c.debt[slot].0.saturating_mul(10_000), gdp_cents);
    if debt_ratio_bps > i64::from(SIG_DEBT_RATIO_BPS) {
        mask |= signal_bit(SIG_DEBT_HIGH);
    }
    if c.annual_inflation_bps(slot).0 > SIG_INFLATION_BPS {
        mask |= signal_bit(SIG_INFLATION_HIGH);
    }
    if c.cycle_stage[slot] == CYCLE_RECESSION {
        mask |= signal_bit(SIG_RECESSION);
    }
    if c.stability[slot].0 < SIG_STABILITY_BPS {
        mask |= signal_bit(SIG_STABILITY_LOW);
    }
    if c.threat[slot].0 > SIG_THREAT_BPS {
        mask |= signal_bit(SIG_THREAT_HIGH);
    }
    if c.fx_factor[slot].0 > SIG_FX_BPS {
        mask |= signal_bit(SIG_FX_HIGH);
    }
    mask
}

/// Seed the per-country signal state at world generation (one pass at load, not per tick).
pub fn init_country_signals(world: &mut World) {
    for slot in world.country_slots.iter_alive() {
        let s = slot as usize;
        let mask = country_signal_mask(world, s);
        world.countries.crisis_signal_state[s] = mask;
    }
}

/// Publish signal crossings for one touched country: diff the bucket mask and wake only the
/// cards subscribed to changed keys through the inverted index.
pub fn refresh_country_signals(world: &mut World, slot: u32) {
    let s = slot as usize;
    if s >= world.countries.len() {
        return;
    }
    let new_state = country_signal_mask(world, s);
    let old_state = world.countries.crisis_signal_state[s];
    let changed = new_state ^ old_state;
    if changed == 0 {
        return;
    }
    world.countries.crisis_signal_state[s] = new_state;
    let resolved = world.countries.crisis_resolved[s];
    let mut newly_dirty = 0u8;
    for &key in &CRISIS_SIGNAL_KEYS {
        if changed & signal_bit(key) == 0 {
            continue;
        }
        for &card in world.crisis_signal_index.subscribers(key) {
            let bit = 1u8 << card;
            if resolved & bit == 0 && world.countries.crisis_dirty_mask[s] & bit == 0 {
                newly_dirty |= bit;
            }
        }
    }
    if newly_dirty != 0 {
        world.countries.crisis_dirty_mask[s] |= newly_dirty;
        world.countries.crisis_dirty.set(slot);
    }
}

/// Clear one card's dirty bit for a country; drop the country from the sparse queue when no
/// dirty card remains.
pub fn clear_crisis_card(world: &mut World, slot: usize, card: u8) {
    if slot >= world.countries.len() {
        return;
    }
    let mask = world.countries.crisis_dirty_mask[slot] & !(1u8 << card);
    world.countries.crisis_dirty_mask[slot] = mask;
    if mask == 0 {
        world.countries.crisis_dirty.clear(slot as u32);
    }
}

/// Publish a wake for one front (sparse bitset set; O(1), no scanning).
#[inline]
pub fn publish_front_wake(world: &mut World, front: u32) {
    if (front as usize) < world.fronts.len() {
        world.fronts.wake.set(front);
    }
}

/// True when a front side's supply or strength crossed a risk threshold (or hit zero).
#[inline]
pub fn front_supply_crossed(old_bps: i32, new_bps: i32) -> bool {
    (old_bps >= FRONT_WAKE_SUPPLY_RISK_BPS) != (new_bps >= FRONT_WAKE_SUPPLY_RISK_BPS)
        || (old_bps > 0) != (new_bps > 0)
}

/// True when a front side's strength crossed the low-strength risk threshold.
#[inline]
pub fn front_strength_crossed(old_strength: i32, new_strength: i32) -> bool {
    (old_strength > FRONT_WAKE_STRENGTH_RISK_BPS) != (new_strength > FRONT_WAKE_STRENGTH_RISK_BPS)
        || (old_strength > STRENGTH_MIN) != (new_strength > STRENGTH_MIN)
}

/// Helper used by tests and tools: the authored base condition threshold of a card, if any.
pub fn card_base_threshold_bps(card: usize) -> Option<Bps> {
    let def = CRISES.get(card)?;
    Some(match def.cond {
        crate::crisis::CrisisCond::StabilityBelow(b)
        | crate::crisis::CrisisCond::DebtRatioAbove(b)
        | crate::crisis::CrisisCond::InflationAbove(b)
        | crate::crisis::CrisisCond::ThreatAbove(b)
        | crate::crisis::CrisisCond::FxAbove(b) => b,
        crate::crisis::CrisisCond::CycleRecession => Bps(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crisis_index_subscribes_each_card_to_a_distinct_key() {
        let index = crisis_signal_index();
        assert_eq!(index.signal_count(), CRISIS_COUNT);
        for card in 0..CRISIS_COUNT {
            assert_eq!(index.subscribers(card_signal_key(card)), &[card as u32]);
        }
        assert!(index.subscribers(99).is_empty());
    }

    #[test]
    fn signal_bits_and_thresholds_are_stable() {
        assert_eq!(signal_bit(SIG_DEBT_HIGH), 1);
        assert_eq!(signal_bit(SIG_FX_HIGH), 32);
        assert_eq!(signal_bit(0), 0);
        assert_eq!(signal_bit(99), 0);
        for card in 0..CRISIS_COUNT {
            assert!(card_base_threshold_bps(card).is_some());
        }
        assert!(card_base_threshold_bps(CRISIS_COUNT).is_none());
        assert!(!front_supply_crossed(5_000, 4_000));
        assert!(front_supply_crossed(3_100, 2_900));
        assert!(front_supply_crossed(100, 0));
        assert!(!front_strength_crossed(5_000, 4_500));
        assert!(front_strength_crossed(4_100, 3_900));
    }
}
