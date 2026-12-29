//! 08 Events — due rows, weekly signal-indexed crisis cards, autonomy expiries and procedural
//! template shocks (six built-in cards on Mondays, per country, via `crate::crisis`).
//!
//! Shard encoding (u32): `0..2^30` = due-row index, `EXPIRY_TAG | index` = autonomy expiry,
//! `CRISIS_TAG | (country_slot << 8) | card` = crisis-card evaluation.
//!
//! No catalog/country scans: crisis shards come from the sparse `crisis_dirty` bitset populated
//! by the inverted signal index (`crate::signals`), and template shocks iterate the derived
//! country stagger bucket for today's day-of-month. L3 event-responder decisions consume the
//! caller's `AiBudget::responder_quota`.

use crate::calendar::RedlineTick;
use dzygar_flow::{MergeOutcome, TickCtx};
use redline_ai::AiBudget;
use redline_ai::responder::{choose_crisis_response, choose_due_event_response};

use crate::crisis::{self, CRISES, CRISIS_COUNT, CrisisEffect, CrisisEvent};
use crate::history;
use crate::signals;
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
    /// Compiled history card evaluation (paper §07): event id, eval kind and pure action.
    History {
        event_id: u32,
        kind: u8,
        action: history::HistoryAction,
    },
}

/// Shards due this tick, in deterministic order: due rows ascending, then expiries ascending,
/// then (on Mondays) signal-dirty crisis cards by country slot and card index, then template
/// shocks on today's country stagger bucket. L3 responder work is capped by `responder_quota`.
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let mut out = Vec::new();
    let budget = AiBudget::for_world(world.country_slots.alive_count());
    let quota = budget.responder_quota() as usize;
    let mut responder_used = 0usize;

    let head = world.due_head.min(world.due_rows.len());
    for (offset, row) in world.due_rows[head..].iter().enumerate() {
        if row.due_tick > cx.tick || responder_used >= quota {
            break;
        }
        out.push((head + offset) as u32);
        responder_used += 1;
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
    if cx.day().is_weekly() && cx.tick >= signals::SIGNAL_EPOCH_TICK {
        'countries: for slot in world.countries.crisis_dirty.iter_ones() {
            let s = slot as usize;
            if s >= world.countries.len() {
                continue;
            }
            let mask = world.countries.crisis_dirty_mask[s] & !world.countries.crisis_resolved[s];
            for (card, def) in CRISES.iter().enumerate() {
                if mask & (1u8 << card) == 0 || cx.tick < def.earliest_tick {
                    continue;
                }
                if responder_used >= quota {
                    break 'countries;
                }
                out.push(CRISIS_TAG | (slot << 8) | card as u32);
                responder_used += 1;
            }
        }
    }
    // Procedural template shocks: monthly, staggered per country on day (slot mod 28) + 1.
    let day = cx.day();
    if (1..=28).contains(&day.day()) {
        for &slot in &world.country_buckets[(day.day() - 1) as usize] {
            for template in 0..TEMPLATE_COUNT {
                out.push(TEMPLATE_TAG | (slot << 8) | template as u32);
            }
        }
    }
    // Compiled history cards: timing-wheel rows due now (skipping rows whose window is fully
    // in the past; merge archives those in one catch-up pass) plus dirty subscribers whose
    // cadence slot is due now. No catalog walk: only subscribed/due event ids are visited.
    let mut history_shards: Vec<u32> = Vec::new();
    let cat = history::catalog();
    let mode = history::mode_profile(world.campaign_mode);
    let sched_head = world
        .history
        .scheduled_head
        .min(world.history.scheduled.len());
    for due in &world.history.scheduled[sched_head..] {
        if due.tick > cx.tick {
            break;
        }
        if let Some(ev) = cat.event(due.event_id) {
            let window = history::padded_window(ev, mode);
            if window.latest < cx.tick || !history::cadence_due(ev, cx.tick) {
                continue;
            }
            history_shards.push(history::encode_history_shard(due.event_id, due.kind));
        }
    }
    for &event_id in &world.history.dirty {
        if let Some(ev) = cat.event(event_id) {
            if let Some(cursor) = world.history.cursor(event_id) {
                if cursor.state == history::HISTORY_DORMANT && history::cadence_due(ev, cx.tick) {
                    history_shards.push(history::encode_history_shard(
                        event_id,
                        history::EVAL_SIGNAL_GATE,
                    ));
                }
            }
        }
    }
    history_shards.sort_unstable();
    history_shards.dedup();
    out.extend(history_shards);
    out
}

pub fn eval(world: &World, shard: u32, cx: &TickCtx) -> EventsPatch {
    if let Some((event_id, kind)) = history::decode_history_shard(shard) {
        let action = history::evaluate(world, event_id, kind, cx.tick, cx.seed);
        EventsPatch::History {
            event_id,
            kind,
            action,
        }
    } else if shard & CRISIS_TAG != 0 {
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

pub fn merge(world: &mut World, patches: Vec<EventsPatch>, cx: &TickCtx) -> MergeOutcome {
    let due_head = world.due_head.min(world.due_rows.len());
    let exp_head = world
        .autonomy_expiry_head
        .min(world.autonomy_expiries.len());
    let mut due_count = 0usize;
    let mut exp_count = 0usize;
    let mut signals = 0u32;

    // Catch-up pass for history timing-wheel rows due at or before this tick. Rows whose
    // padded window already ended before this tick never became shards in `plan`; archive
    // dormant cursors (or route an armed cursor to its alt fallback) here, then drop every
    // due row (current-window rows are handled by the History patches below).
    let h_head = world
        .history
        .scheduled_head
        .min(world.history.scheduled.len());
    let mut h_due_end = h_head;
    while h_due_end < world.history.scheduled.len()
        && world.history.scheduled[h_due_end].tick <= cx.tick
    {
        h_due_end += 1;
    }
    let h_mode = history::mode_profile(world.campaign_mode);
    let h_cat = history::catalog();
    let mut overdue: Vec<u32> = Vec::new();
    let mut reschedule: Vec<history::HistoryDue> = Vec::new();
    {
        let due_rows = world.history.scheduled[h_head..h_due_end].to_vec();
        for due in &due_rows {
            let Some(ev) = h_cat.event(due.event_id) else {
                continue;
            };
            let window = history::padded_window(ev, h_mode);
            if window.latest < cx.tick {
                if !overdue.contains(&due.event_id) {
                    overdue.push(due.event_id);
                }
            } else if !history::cadence_due(ev, cx.tick) {
                reschedule.push(history::HistoryDue {
                    tick: history::next_cadence_tick(ev, cx.tick),
                    event_id: due.event_id,
                    kind: due.kind,
                });
            }
        }
    }
    if h_due_end > h_head {
        world.history.scheduled.drain(h_head..h_due_end);
    }
    world.history.scheduled_head = h_head.min(world.history.scheduled.len());
    for event_id in overdue {
        if history::catch_up_overdue(world, event_id, cx.tick) {
            signals = signals.saturating_add(1);
        }
    }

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
                let cslot = (country & 0x00FF_FFFF) as usize;
                if cslot < world.countries.len() {
                    // L3 responder chooses the due-row response from current country facts.
                    let option = choose_due_event_response(
                        world.countries.stability[cslot].0,
                        world.countries.war_support[cslot].0,
                    );
                    let c = &mut world.countries;
                    if option == 0 {
                        c.pp[cslot] = c.pp[cslot].saturating_add(1).clamp(0, 5_000);
                    } else {
                        c.stability[cslot] = dzygar_core::Bps(
                            c.stability[cslot].0.saturating_add(1).clamp(0, 10_000),
                        );
                    }
                    c.dirty.set(cslot as u32);
                    signals::refresh_country_signals(world, cslot as u32);
                }
                let _ = event_id;
                signals = signals.saturating_add(1);
            }
            EventsPatch::Crisis { slot, card, event } => {
                let s = slot as usize;
                let bit = 1u8 << card;
                match event {
                    CrisisEvent::None => {
                        let resolved_or_armed = world.countries.crisis_resolved[s] & bit != 0
                            || world.countries.crisis_armed[s] & bit != 0;
                        if !resolved_or_armed && cx.tick >= CRISES[card as usize].earliest_tick {
                            signals::clear_crisis_card(world, s, card);
                        }
                    }
                    CrisisEvent::Armed => {
                        world.countries.crisis_armed[s] |= bit;
                        world.countries.dirty.set(slot);
                    }
                    CrisisEvent::Fired(effect) => {
                        let choice = choose_crisis_response(
                            world.countries.stability[s].0,
                            world.countries.war_support[s].0,
                        );
                        let chosen = if choice == 1 {
                            CRISES[card as usize].alt
                        } else {
                            effect
                        };
                        crisis::apply_effect(world, s, &chosen);
                        world.countries.crisis_armed[s] |= bit;
                        world.countries.crisis_resolved[s] |= bit;
                        signals::clear_crisis_card(world, s, card);
                        world.countries.dirty.set(slot);
                        signals = signals.saturating_add(1);
                        signals::refresh_country_signals(world, slot);
                    }
                    CrisisEvent::AltFired(effect) => {
                        crisis::apply_effect(world, s, &effect);
                        world.countries.crisis_alt[s] |= bit;
                        world.countries.crisis_resolved[s] |= bit;
                        signals::clear_crisis_card(world, s, card);
                        world.countries.dirty.set(slot);
                        signals = signals.saturating_add(1);
                        signals::refresh_country_signals(world, slot);
                    }
                    CrisisEvent::Archived => {
                        world.countries.crisis_resolved[s] |= bit;
                        signals::clear_crisis_card(world, s, card);
                        world.countries.dirty.set(slot);
                        signals::refresh_country_signals(world, slot);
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
                    signals::refresh_country_signals(world, slot);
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
            EventsPatch::History {
                event_id,
                kind,
                action,
            } => {
                if history::merge_patch(world, event_id, kind, action, cx.tick) {
                    signals = signals.saturating_add(1);
                }
            }
        }
    }

    world.due_head = due_head.saturating_add(due_count);
    world.autonomy_expiry_head = exp_head.saturating_add(exp_count);
    // Re-arm timing-wheel rows that were due but whose event cadence is not this tick.
    for due in reschedule {
        world.history.schedule(due);
    }
    MergeOutcome { signals }
}
