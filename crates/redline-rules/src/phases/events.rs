//! 08 Events — Phase 0 stub: drain the live due-row prefix (`due_tick <= today`) in sorted order
//! and apply a small effect. Dormant cards stay in the static pack and are never scanned, so the
//! phase costs O(due rows), independent of the 50,000-card catalog.

use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EventsPatch {
    pub row_index: u32,
    pub event_id: u32,
    pub country: u32,
}

/// Indices of the due prefix, ascending (the table is sorted by `(due_tick, event_id, country)`).
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let head = world.due_head.min(world.due_rows.len());
    let mut out = Vec::new();
    for (offset, row) in world.due_rows[head..].iter().enumerate() {
        if row.due_tick > cx.tick {
            break;
        }
        out.push((head + offset) as u32);
    }
    out
}

pub fn eval(world: &World, row_index: u32, _cx: &TickCtx) -> EventsPatch {
    let row = world.due_rows[row_index as usize];
    EventsPatch {
        row_index,
        event_id: row.event_id,
        country: row.country,
    }
}

pub fn merge(world: &mut World, patches: Vec<EventsPatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(
        patches
            .windows(2)
            .all(|w| w[0].row_index + 1 == w[1].row_index)
    );
    let head = world.due_head.min(world.due_rows.len());
    debug_assert!(
        patches.is_empty() || patches[0].row_index as usize == head,
        "events must consume the due-row prefix in order"
    );
    let count = patches.len();
    let mut signals = 0u32;
    for p in patches {
        // Stub effect: the event grants one political power to its country.
        let country = (p.country & 0x00FF_FFFF) as usize;
        if country < world.countries.len() {
            world.countries.pp[country] = world.countries.pp[country]
                .saturating_add(1)
                .clamp(0, 5_000);
            world.countries.dirty.set(country as u32);
        }
        let _ = p.event_id;
        signals = signals.saturating_add(1);
    }
    world.due_head = head.saturating_add(count);
    MergeOutcome { signals }
}
