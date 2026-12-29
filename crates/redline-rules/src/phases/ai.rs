//! 05 AI — bounded, deterministic L1 cabinet calls plus L2 front commanders.
//!
//! * Country cabinet shards run on each country's staggered day (`slot mod 28 + 1`), draw a
//!   posture from a keyed substream, refresh its theatre air/naval mission pools and nuclear
//!   deterrence score from the state columns.
//! * L2 front-commander shards run weekly (deterministic cyclic sweep over active fronts) and
//!   daily on signal wakes (sparse `fronts.wake` bitset). Their work is bounded by the
//!   deterministic credit budget (`AiBudget::front_quota`) and the hard cap of 96 active
//!   segments; manual player postures (`manual_order = 1`) are never overwritten.

use crate::calendar::RedlineTick;
use dzygar_core::rng::{PURP_AI_TIEBREAK, substream};
use dzygar_flow::{MergeOutcome, TickCtx};
use redline_ai::AiBudget;
use redline_ai::front::{FrontFacts, decide_order};

use crate::airnav;
use crate::nuclear;
use crate::supply::{self, SUPPLY_FRONT_DEMAND_BPS};
use crate::world::World;

/// High bit tags an L2 front-commander shard (`TAG | front_slot`).
pub const FRONT_SHARD_TAG: u32 = 1 << 31;

/// Six grand-strategy postures (paper §06 L0): SURVIVE..EXPAND.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Posture {
    Survive = 0,
    Retrench = 1,
    Hedge = 2,
    Build = 3,
    Assert = 4,
    Expand = 5,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiPatch {
    /// Country slot for cabinet shards, or `FRONT_SHARD_TAG | front_slot` for L2 orders.
    pub slot: u32,
    pub posture: u8,
}

/// Country cabinet shards for the stagger day, plus L2 front shards (weekly sweep or signal
/// wakes), all capped by the deterministic credit budget.
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let day = cx.day();
    let mut out: Vec<u32> = if (1..=28).contains(&day.day()) {
        world.country_buckets[(day.day() - 1) as usize].clone()
    } else {
        Vec::new()
    };

    let budget = AiBudget::for_world(world.country_slots.alive_count());
    let quota = budget.front_quota() as usize;
    if quota == 0 || world.fronts.is_empty() {
        return out;
    }
    let mut fronts: Vec<u32> = Vec::new();
    // Signal-woken fronts first (sparse bitset; ascending slot order).
    for front in world.fronts.wake.iter_ones() {
        if fronts.len() >= quota {
            break;
        }
        let s = front as usize;
        if s < world.fronts.len()
            && world.front_slots.alive_bits().contains(front)
            && world.fronts.status[s] == 0
            && world.fronts.manual_order[s] == 0
        {
            fronts.push(front);
        }
    }
    // Weekly sweep: deterministic cyclic cursor over active fronts, capped by the quota.
    if day.is_weekly() && fronts.len() < quota {
        let row_count = world.front_slots.row_count() as u32;
        if row_count > 0 {
            let start = world.front_cursor % row_count;
            let mut slot = start;
            let mut scanned = 0u32;
            while scanned < row_count && fronts.len() < quota {
                if world.front_slots.alive_bits().contains(slot) {
                    let s = slot as usize;
                    if s < world.fronts.len()
                        && world.fronts.status[s] == 0
                        && world.fronts.manual_order[s] == 0
                        && !fronts.contains(&slot)
                    {
                        fronts.push(slot);
                    }
                }
                slot += 1;
                if slot >= row_count {
                    slot = 0;
                }
                scanned += 1;
            }
        }
    }
    fronts.sort_unstable();
    fronts.dedup();
    for front in fronts {
        out.push(FRONT_SHARD_TAG | front);
    }
    out
}

pub fn eval(world: &World, shard: u32, cx: &TickCtx) -> AiPatch {
    if shard & FRONT_SHARD_TAG != 0 {
        let front = shard & !FRONT_SHARD_TAG;
        let s = front as usize;
        let f = &world.fronts;
        let target_a =
            supply::network_supply_bps(world, f.state_a[s], f.a[s], SUPPLY_FRONT_DEMAND_BPS);
        let facts = FrontFacts {
            supply_bps: f.supply_a[s].0,
            strength_bps: f.strength_a[s],
            enemy_strength_bps: f.strength_b[s],
            reserves_bps: f.reserves_a[s].clamp(0, 10_000),
            encircled: target_a.0 <= 0,
        };
        return AiPatch {
            slot: shard,
            posture: decide_order(&facts).as_u8(),
        };
    }
    let mut rng = substream(cx.seed, cx.tick, shard, PURP_AI_TIEBREAK);
    let posture = rng.next_below(6) as u8;
    AiPatch {
        slot: shard,
        posture,
    }
}

pub fn merge(world: &mut World, patches: Vec<AiPatch>, cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].slot < w[1].slot));
    let day = cx.day();
    let mut signals = 0u32;
    let mut last_front: Option<u32> = None;
    for p in patches {
        if p.slot & FRONT_SHARD_TAG != 0 {
            let front = p.slot & !FRONT_SHARD_TAG;
            let s = front as usize;
            if s < world.fronts.len()
                && world.front_slots.alive_bits().contains(front)
                && world.fronts.status[s] == 0
                && world.fronts.manual_order[s] == 0
            {
                if p.posture < crate::war::POSTURE_COUNT && world.fronts.posture[s] != p.posture {
                    world.fronts.posture[s] = p.posture;
                    world.fronts.dirty.set(front);
                    signals = signals.saturating_add(1);
                }
                world.fronts.wake.clear(front);
                last_front = Some(front);
            }
            continue;
        }
        debug_assert!(day.is_stagger_day(p.slot));
        let s = p.slot as usize;
        let c = &mut world.countries;
        c.ai_serial[s] = c.ai_serial[s].saturating_add(1);
        c.air_pool_bps[s] =
            airnav::theatre_air_pool_bps(c.war_support[s].0, c.stability[s].0, c.power_rank[s]);
        c.naval_pool_bps[s] = airnav::theatre_naval_pool_bps(c.stability[s].0, c.power_rank[s]);
        c.deterrence_score[s] =
            nuclear::deterrence_score(u32::from(c.warheads[s]), c.survivable_fraction_bps[s])
                as u16;
        c.dirty.set(p.slot);
        let _ = p.posture; // L0 posture chooses policy later; cabinet call is now visible
        signals = signals.saturating_add(1);
    }
    if let Some(last) = last_front {
        let row_count = world.front_slots.row_count() as u32;
        if row_count > 0 {
            world.front_cursor = (last + 1) % row_count;
        }
    }
    MergeOutcome { signals }
}
