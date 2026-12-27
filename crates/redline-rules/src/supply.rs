//! State-level supply network (paper §02 "Supply & logistics", §12 weeks 21–30).
//!
//! Pure deterministic fixed-point formulas, locked by `tests/parity_war_supply.rs` and
//! provenance rows `SUPPLY.*`:
//!
//! * depots sit on controlled states with a throughput capacity (`SUPPLY_DEPOT_CAPACITY_BPS`);
//! * corridors follow state adjacency; each corridor has a rail level that maps to a throughput
//!   cap (`corridor_throughput_bps`);
//! * delivery falls off with hop distance from the depot (`range_falloff_bps`), is capped by the
//!   corridor bottleneck and the front's demand (`clamp_throughput_bps`);
//! * supply only flows through states controlled by the supplying country: a cut corridor or an
//!   encircled front loses connection, drains supply and bleeds strength, and reconnects when the
//!   corridor is restored.

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::{Bps, mul_bps};
use dzygar_world::CanonicalState;

use crate::world::World;

/// Full supply / depot capacity in bps (100%).
pub const SUPPLY_FULL_BPS: i32 = 10_000;
/// Maximum hop distance a depot can push supply through state adjacency.
pub const SUPPLY_MAX_RANGE_HOPS: u32 = 6;
/// Range falloff per hop in bps: 100% at the depot, 85% at 1 hop, … 10% at 6 hops.
pub const SUPPLY_RANGE_FALLOFF_PER_HOP_BPS: i32 = 1_500;
/// Depot throughput capacity (bps).
pub const SUPPLY_DEPOT_CAPACITY_BPS: i32 = SUPPLY_FULL_BPS;
/// Corridor throughput at rail level 0 (30%).
pub const SUPPLY_CORRIDOR_BASE_BPS: i32 = 3_000;
/// Extra corridor throughput at rail level 10 000 (total 100%).
pub const SUPPLY_CORRIDOR_RAIL_BONUS_BPS: i32 = 7_000;
/// Default front demand at full supply (bps).
pub const SUPPLY_FRONT_DEMAND_BPS: i32 = SUPPLY_FULL_BPS;
/// Supply lost per day by an active front whose corridor is cut (bps).
pub const SUPPLY_CUT_DRAIN_PER_DAY_BPS: i32 = 500;
/// Strength lost per day by an active front whose corridor is cut.
pub const SUPPLY_CUT_STRENGTH_LOSS_PER_DAY: i32 = 25;
/// Excess supply above the network target drains slowly (`SUPPLY_SURPLUS_DECAY_PER_DAY_BPS`).
pub const SUPPLY_SURPLUS_DECAY_PER_DAY_BPS: i32 = 100;
/// Hard cap on states visited by one bounded supply path search (deterministic safety bound).
pub const SUPPLY_SEARCH_NODE_CAP: usize = 256;

/// SUPPLY.RANGE — delivery fraction by hop distance from a depot (bps).
#[inline]
pub const fn range_falloff_bps(hops: u32) -> Bps {
    if hops > SUPPLY_MAX_RANGE_HOPS {
        return Bps(0);
    }
    Bps(SUPPLY_FULL_BPS - hops as i32 * SUPPLY_RANGE_FALLOFF_PER_HOP_BPS)
}

/// SUPPLY.CORRIDOR — throughput cap of one corridor from its rail level (bps).
#[inline]
pub fn corridor_throughput_bps(rail_bps: Bps) -> Bps {
    let rail = rail_bps.0.clamp(0, SUPPLY_FULL_BPS);
    let bonus = mul_bps(i64::from(SUPPLY_CORRIDOR_RAIL_BONUS_BPS), Bps(rail)) as i32;
    Bps((SUPPLY_CORRIDOR_BASE_BPS + bonus).clamp(0, SUPPLY_FULL_BPS))
}

/// SUPPLY.CLAMP — delivered supply is capped by demand and by available capacity (bps).
#[inline]
pub fn clamp_throughput_bps(available_bps: i32, demand_bps: i32) -> Bps {
    Bps(available_bps
        .clamp(0, SUPPLY_FULL_BPS)
        .min(demand_bps.clamp(0, SUPPLY_FULL_BPS)))
}

/// SUPPLY.DELIVER — supply delivered to a front/state at `hops` from a depot:
///
/// `min(depot_capacity, corridor_throughput(bottleneck_rail)) × range_falloff(hops)`, clamped to
/// the front's demand.
#[inline]
pub fn deliverable_supply_bps(
    depot_capacity_bps: Bps,
    bottleneck_rail_bps: Bps,
    hops: u32,
    demand_bps: i32,
) -> Bps {
    let capacity = depot_capacity_bps.0.clamp(0, SUPPLY_FULL_BPS);
    let corridor = corridor_throughput_bps(bottleneck_rail_bps).0;
    let path_cap = capacity.min(corridor);
    let ranged = mul_bps(i64::from(path_cap), range_falloff_bps(hops)) as i32;
    clamp_throughput_bps(ranged, demand_bps)
}

/// SUPPLY.FRONT_DELTA — daily supply change of one front side given its network target.
pub fn front_supply_delta_bps(current_bps: i32, target_bps: i32) -> i32 {
    let cur = current_bps.clamp(0, SUPPLY_FULL_BPS);
    let target = target_bps.clamp(0, SUPPLY_FULL_BPS);
    if target == 0 {
        -SUPPLY_CUT_DRAIN_PER_DAY_BPS
    } else if cur < target {
        (target - cur).min(crate::war::SUPPLY_RECOVERY_PER_DAY_BPS)
    } else if cur > target {
        -(cur - target).min(SUPPLY_SURPLUS_DECAY_PER_DAY_BPS)
    } else {
        0
    }
}

/// SUPPLY.FRONT_DELTA — daily strength change of one front side whose corridor is cut.
#[inline]
pub const fn front_cut_strength_loss(target_bps: i32) -> i32 {
    if target_bps <= 0 {
        SUPPLY_CUT_STRENGTH_LOSS_PER_DAY
    } else {
        0
    }
}

/// Directed adjacency of the state graph (symmetric corridors, sorted by neighbour slot).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateNetwork {
    /// CSR offsets, length = state rows + 1.
    pub offsets: Vec<u32>,
    /// Neighbour state slots, sorted ascending per state.
    pub neighbors: Vec<u32>,
    /// Rail level of each directed corridor arc (bps).
    pub rail_bps: Vec<Bps>,
}

impl StateNetwork {
    /// Build a symmetric network from undirected `(a, b, rail_bps)` edges. Duplicate edges keep
    /// the highest rail level; self-loops are ignored; neighbour lists are sorted ascending.
    pub fn from_undirected(state_count: usize, edges: &[(u32, u32, Bps)]) -> Self {
        let mut adj: Vec<Vec<(u32, Bps)>> = vec![Vec::new(); state_count];
        for &(a, b, rail) in edges {
            if a == b {
                continue;
            }
            let (a_i, b_i) = (a as usize, b as usize);
            if a_i >= state_count || b_i >= state_count {
                continue;
            }
            adj[a_i].push((b, rail));
            adj[b_i].push((a, rail));
        }
        let mut offsets = Vec::with_capacity(state_count + 1);
        let mut neighbors = Vec::new();
        let mut rail_bps = Vec::new();
        offsets.push(0);
        for list in &mut adj {
            list.sort_unstable_by_key(|&(n, _)| n);
            // Deduplicate by neighbour keeping the strongest rail level.
            let mut i = 0;
            while i < list.len() {
                let mut best = list[i];
                let mut j = i + 1;
                while j < list.len() && list[j].0 == best.0 {
                    if list[j].1.0 > best.1.0 {
                        best.1 = list[j].1;
                    }
                    j += 1;
                }
                neighbors.push(best.0);
                rail_bps.push(best.1);
                i = j;
            }
            offsets.push(neighbors.len() as u32);
        }
        Self {
            offsets,
            neighbors,
            rail_bps,
        }
    }

    #[inline]
    pub fn state_count(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    #[inline]
    pub fn neighbors_of(&self, state: u32) -> &[u32] {
        let i = state as usize;
        if i + 1 >= self.offsets.len() {
            return &[];
        }
        let lo = self.offsets[i] as usize;
        let hi = self.offsets[i + 1] as usize;
        &self.neighbors[lo..hi]
    }

    #[inline]
    pub fn rails_of(&self, state: u32) -> &[Bps] {
        let i = state as usize;
        if i + 1 >= self.offsets.len() {
            return &[];
        }
        let lo = self.offsets[i] as usize;
        let hi = self.offsets[i + 1] as usize;
        &self.rail_bps[lo..hi]
    }

    pub fn heap_bytes(&self) -> usize {
        core::mem::size_of_val(self.offsets.as_slice())
            + core::mem::size_of_val(self.neighbors.as_slice())
            + core::mem::size_of_val(self.rail_bps.as_slice())
    }

    pub fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.offsets.write_canonical(w);
        self.neighbors.write_canonical(w);
        self.rail_bps.write_canonical(w);
    }
}

/// Best network supply delivered to `anchor_state` for `controller` (raw country id).
///
/// Breadth-first bounded search over friendly-controlled states (controller == `controller`),
/// up to `SUPPLY_MAX_RANGE_HOPS`, tracking the corridor rail bottleneck. Deterministic: neighbour
/// lists are sorted and the frontier is processed in ascending order, capped at
/// `SUPPLY_SEARCH_NODE_CAP` states.
pub fn network_supply_bps(
    world: &World,
    anchor_state: u32,
    controller: u32,
    demand_bps: i32,
) -> Bps {
    let states = &world.states;
    let state_count = states.len();
    if anchor_state as usize >= state_count {
        return Bps(0);
    }
    let anchor = anchor_state as usize;
    if states.controller[anchor] != controller {
        return Bps(0);
    }
    let demand = demand_bps.clamp(0, SUPPLY_FULL_BPS);
    if demand == 0 {
        return Bps(0);
    }

    // Frontier entries: (state, hops, bottleneck_rail_bps).
    let mut frontier: Vec<(u32, u32, i32)> = Vec::with_capacity(16);
    let mut visited: Vec<(u32, u32, i32)> = Vec::with_capacity(32);
    frontier.push((anchor_state, 0, SUPPLY_FULL_BPS));
    visited.push((anchor_state, 0, SUPPLY_FULL_BPS));
    let mut head = 0usize;
    let mut best = 0i32;

    while head < frontier.len() {
        let (state, hops, bottleneck) = frontier[head];
        head += 1;
        let s = state as usize;
        let depot = states.depot_bps[s];
        if depot.0 > 0 {
            let delivered = deliverable_supply_bps(depot, Bps(bottleneck), hops, demand).0;
            if delivered > best {
                best = delivered;
                if best >= demand {
                    return Bps(best);
                }
            }
        }
        if hops >= SUPPLY_MAX_RANGE_HOPS {
            continue;
        }
        // Any deeper path has at least hops + 1 and at most full throughput; prune when its
        // ceiling cannot beat the best already found.
        let next_falloff = range_falloff_bps(hops + 1).0;
        if mul_bps(i64::from(SUPPLY_FULL_BPS), Bps(next_falloff)) as i32 <= best {
            continue;
        }
        // Copy neighbor arcs without borrowing across the mutation of frontier/visited.
        let neighbors = world.network.neighbors_of(state);
        let rails = world.network.rails_of(state);
        for idx in 0..neighbors.len() {
            let next = neighbors[idx];
            let n = next as usize;
            if n >= state_count || states.controller[n] != controller {
                continue;
            }
            let new_hops = hops + 1;
            let new_bottleneck = bottleneck.min(rails[idx].0);
            // Dominance: skip if an equal-or-shorter path reached this state with >= bottleneck.
            let dominated = visited
                .iter()
                .any(|&(v, h, b)| v == next && h <= new_hops && b >= new_bottleneck);
            if dominated || visited.len() >= SUPPLY_SEARCH_NODE_CAP {
                continue;
            }
            visited.push((next, new_hops, new_bottleneck));
            frontier.push((next, new_hops, new_bottleneck));
        }
    }
    Bps(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_falloff_boundaries() {
        assert_eq!(range_falloff_bps(0), Bps(10_000));
        assert_eq!(range_falloff_bps(1), Bps(8_500));
        assert_eq!(range_falloff_bps(6), Bps(1_000));
        assert_eq!(range_falloff_bps(7), Bps(0));
        assert_eq!(range_falloff_bps(100), Bps(0));
    }

    #[test]
    fn corridor_throughput_maps_rail_level() {
        assert_eq!(corridor_throughput_bps(Bps(0)), Bps(3_000));
        assert_eq!(corridor_throughput_bps(Bps(5_000)), Bps(6_500));
        assert_eq!(corridor_throughput_bps(Bps(10_000)), Bps(10_000));
        assert_eq!(corridor_throughput_bps(Bps(-500)), Bps(3_000));
        assert_eq!(corridor_throughput_bps(Bps(99_999)), Bps(10_000));
    }

    #[test]
    fn network_build_sorts_dedups_and_caps_nodes() {
        let net = StateNetwork::from_undirected(
            4,
            &[
                (0, 1, Bps(4_000)),
                (2, 0, Bps(5_000)),
                (0, 1, Bps(9_000)),
                (0, 0, Bps(10_000)),
                (9, 1, Bps(10_000)),
            ],
        );
        assert_eq!(net.state_count(), 4);
        assert_eq!(net.neighbors_of(0), &[1, 2]);
        assert_eq!(net.rails_of(0), &[Bps(9_000), Bps(5_000)]);
        assert_eq!(net.neighbors_of(1), &[0]);
        assert_eq!(net.neighbors_of(3), &[] as &[u32]);
    }
}
