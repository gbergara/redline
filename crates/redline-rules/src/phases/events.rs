//! 08 Events — drains the live due-row prefix (synthetic Scale-Lab worlds), weekly crisis-card
//! evaluation (six built-in cards on Mondays, per country, via `crate::crisis`), and due
//! autonomy-expiry entries. Dormant cards stay in the static pack and are never scanned.
//!
//! Shard encoding (u32): `0..2^30` = due-row index, `EXPIRY_TAG | index` = autonomy expiry,
//! `CRISIS_TAG | (country_slot << 8) | card` = crisis-card evaluation.

use dzygar_flow::{MergeOutcome, TickCtx};

use crate::crisis::{self, CRISIS_COUNT, CrisisEffect, CrisisEvent};
use crate::templates::{self, TEMPLATE_COUNT};
use crate::world::World;

/// Tag bit for crisis-card evaluation shards.
pub const CRISIS_TAG: u32 = 1 << 31;
/// Tag bit for autonomy-expiry shards.
pub const EXPIRY_TAG: u32 = 1 << 30;
/// Tag bit for procedural template shock shards.
pub const TEMPLATE_TAG: u32 = 1 << 29;
const INDEX_MASK: u32 = EXPIRY_TAG - 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsPatch {
    DueRow {
        row_index: u32,
        event_id: u32,
        country: u32,
    },
    Crisis {
        slot: u32,
        card: u8,
        event: CrisisEvent,
    },
    AutonomyExpiry {
        slot: u32,
        index: u32,
    },
    Template {
        slot: u32,
        template: u8,
        effect: Option<CrisisEffect>,
    },
}

/// Shards due this tick, in deterministic order: due rows ascending, then expiries ascending,
/// then (on Mondays) unresolved crisis cards by country slot and card index.
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let mut out = Vec::new();
    let head = world.due_head.min(world.due_rows.len());
    for (offset, row) in world.due_rows[head..].iter().enumerate() {
        if row.due_tick > cx.tick {
            break;
        }
        out.push((head + offset) as u32);
    }
    let exp_head = world
        .autonomy_expiry_head
        .min(world.autonomy_expiries.len());
    for (offset, (tick, _slot)) in world.autonomy_expiries[exp_head..].iter().enumerate() {
        if *tick > cx.tick {
            break;
        }
        out.push(EXPIRY_TAG | (exp_head + offset) as u32);
    }
    if cx.day().is_weekly() {
        for slot in world.country_slots.iter_alive() {
            let resolved = world.countries.crisis_resolved[slot as usize];
            for card in 0..CRISIS_COUNT {
                if resolved & (1u8 << card) == 0 {
                    out.push(CRISIS_TAG | (slot << 8) | card as u32);
                }
            }
        }
    }
    // Procedural template shocks: monthly, staggered per country on day (slot mod 28) + 1.
    for slot in world.country_slots.iter_alive() {
        if cx.day().is_stagger_day(slot) {
            for template in 0..TEMPLATE_COUNT {
                out.push(TEMPLATE_TAG | (slot << 8) | template as u32);
            }
        }
    }
    out
}

pub fn eval(world: &World, shard: u32, cx: &TickCtx) -> EventsPatch {
    if shard & CRISIS_TAG != 0 {
        let slot = (shard & !CRISIS_TAG) >> 8;
        let card = (shard & 0xFF) as usize;
        debug_assert!(card < CRISIS_COUNT);
        let armed = world.countries.crisis_armed[slot as usize] & (1u8 << card) != 0;
        let event = crisis::eval_week(world, slot as usize, card, cx.tick, cx.seed, armed);
        EventsPatch::Crisis {
            slot,
            card: card as u8,
            event,
        }
    } else if shard & TEMPLATE_TAG != 0 {
        let slot = (shard & !TEMPLATE_TAG) >> 8;
        let template = (shard & 0xFF) as usize;
        let effect = templates::evaluate(world, slot as usize, template, cx.tick, cx.seed);
        EventsPatch::Template {
            slot,
            template: template as u8,
            effect,
        }
    } else if shard & EXPIRY_TAG != 0 {
        let index = shard & INDEX_MASK;
        let (_tick, slot) = world.autonomy_expiries[index as usize];
        EventsPatch::AutonomyExpiry { slot, index }
    } else {
        let row = world.due_rows[shard as usize];
        EventsPatch::DueRow {
            row_index: shard,
            event_id: row.event_id,
            country: row.country,
        }
    }
}

pub fn merge(world: &mut World, patches: Vec<EventsPatch>, _cx: &TickCtx) -> MergeOutcome {
    let due_head = world.due_head.min(world.due_rows.len());
    let exp_head = world
        .autonomy_expiry_head
        .min(world.autonomy_expiries.len());
    let mut due_count = 0usize;
    let mut exp_count = 0usize;
    let mut signals = 0u32;

    for p in patches {
        match p {
            EventsPatch::DueRow {
                row_index,
                event_id,
                country,
            } => {
                debug_assert_eq!(
                    row_index as usize,
                    due_head + due_count,
                    "events must consume the due-row prefix in order"
                );
                due_count += 1;
                // Stub effect for synthetic due rows: the event grants one political power.
                let cslot = (country & 0x00FF_FFFF) as usize;
                if cslot < world.countries.len() {
                    let c = &mut world.countries;
                    c.pp[cslot] = c.pp[cslot].saturating_add(1).clamp(0, 5_000);
                    c.dirty.set(cslot as u32);
                }
                let _ = event_id;
                signals = signals.saturating_add(1);
            }
            EventsPatch::Crisis { slot, card, event } => {
                let s = slot as usize;
                let bit = 1u8 << card;
                match event {
                    CrisisEvent::None => {}
                    CrisisEvent::Armed => {
                        world.countries.crisis_armed[s] |= bit;
                        world.countries.dirty.set(slot);
                    }
                    CrisisEvent::Fired(effect) => {
                        crisis::apply_effect(world, s, &effect);
                        world.countries.crisis_armed[s] |= bit;
                        world.countries.crisis_resolved[s] |= bit;
                        world.countries.dirty.set(slot);
                        signals = signals.saturating_add(1);
                    }
                    CrisisEvent::AltFired(effect) => {
                        crisis::apply_effect(world, s, &effect);
                        world.countries.crisis_alt[s] |= bit;
                        world.countries.crisis_resolved[s] |= bit;
                        world.countries.dirty.set(slot);
                        signals = signals.saturating_add(1);
                    }
                    CrisisEvent::Archived => {
                        world.countries.crisis_resolved[s] |= bit;
                        world.countries.dirty.set(slot);
                    }
                }
            }
            EventsPatch::Template {
                slot,
                template,
                effect,
            } => {
                if let Some(effect) = effect {
                    debug_assert!((template as usize) < TEMPLATE_COUNT);
                    crisis::apply_effect(world, slot as usize, &effect);
                    world.countries.dirty.set(slot);
                    signals = signals.saturating_add(1);
                }
            }
            EventsPatch::AutonomyExpiry { slot, index } => {
                debug_assert_eq!(
                    index as usize,
                    exp_head + exp_count,
                    "expiries must be consumed as a prefix"
                );
                exp_count += 1;
                let (expiry_tick, _) = world.autonomy_expiries[index as usize];
                let s = slot as usize;
                let c = &mut world.countries;
                // A stale expiry (superseded by a later reduce-autonomy action) is ignored.
                if expiry_tick != 0 && c.autonomy_until[s] == expiry_tick {
                    c.autonomy_bps[s] = c.autonomy_restore_bps[s];
                    c.autonomy_until[s] = 0;
                    c.dirty.set(slot);
                    signals = signals.saturating_add(1);
                }
            }
        }
    }

    world.due_head = due_head.saturating_add(due_count);
    world.autonomy_expiry_head = exp_head.saturating_add(exp_count);
    MergeOutcome { signals }
}
