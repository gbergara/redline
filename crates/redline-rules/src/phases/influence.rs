//! 04 Influence — Phase 0 stub: sparse influence edges drift by ±2 bps on their staggered day,
//! read from the day's bucket so the daily cost is `edges / 28`, never the whole edge table.

use crate::calendar::RedlineTick;
use dzygar_core::Bps;
use dzygar_core::rng::substream;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::world::World;

/// Local RNG purpose: daily influence edge drift.
pub const PURP_INFLUENCE_DRIFT: u16 = 5;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InfluencePatch {
    pub edge: u32,
    pub target: u32,
    pub share_delta: Bps,
}

/// Today's slice of the sparse edge table: bucket `(day_of_month - 1)` for days 1..=28.
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let day = cx.day().day() as usize;
    if !(1..=28).contains(&day) {
        return Vec::new();
    }
    world.influence_buckets[day - 1].clone()
}

pub fn eval(world: &World, edge: u32, cx: &TickCtx) -> InfluencePatch {
    let mut rng = substream(cx.seed, cx.tick, edge, PURP_INFLUENCE_DRIFT);
    let delta = rng.next_below(5) as i32 - 2; // -2..=+2 bps
    InfluencePatch {
        edge,
        target: world.influence.target[edge as usize],
        share_delta: Bps(delta),
    }
}

pub fn merge(world: &mut World, patches: Vec<InfluencePatch>, _cx: &TickCtx) -> MergeOutcome {
    debug_assert!(patches.windows(2).all(|w| w[0].edge < w[1].edge));
    let inf = &mut world.influence;
    let mut signals = 0u32;
    for p in patches {
        let e = p.edge as usize;
        let next = inf.share_bps[e].saturating_add(p.share_delta);
        inf.share_bps[e] = next.clamp(Bps(0), Bps(10_000));
        inf.dirty.set(p.edge);
        let target_slot = (p.target & 0x00FF_FFFF) as usize;
        if target_slot < world.countries.len() {
            world.countries.dirty.set(target_slot as u32);
        }
        if p.share_delta.0 != 0 {
            signals = signals.saturating_add(1);
        }
    }
    MergeOutcome { signals }
}
