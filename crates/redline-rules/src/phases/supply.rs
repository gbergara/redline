//! 06 Supply — state-level supply network + active land fronts.
//!
//! Daily (active fronts only): each front side's network target is derived from the state
//! adjacency graph (depots → corridors → anchor state, range falloff, throughput clamp, only
//! through states controlled by that country). Supplied fronts recover toward the target at
//! `SUPPLY_RECOVERY_PER_DAY_BPS`; a cut/encircled side drains supply and bleeds strength.
//!
//! Monthly (staggered per occupied state): control and resistance drift for occupied states
//! (`crate::occupation`). The occupied set is sparse and sorted, so cost scales with active
//! occupation, never all states.

use crate::calendar::RedlineTick;
use dzygar_core::Bps;
use dzygar_flow::{MergeOutcome, TickCtx};

use crate::occupation;
use crate::supply::{self, SUPPLY_FRONT_DEMAND_BPS};
use crate::war::{STRENGTH_MAX, STRENGTH_MIN};
use crate::world::World;

/// High bit tags an occupation-state shard (`TAG | state_slot`); front shards are plain slots.
pub const STATE_SHARD_TAG: u32 = 1 << 31;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupplyPatch {
    Front {
        front: u32,
        supply_a_delta: i32,
        supply_b_delta: i32,
        strength_a_delta: i32,
        strength_b_delta: i32,
        state_a: u32,
        state_b: u32,
        state_a_supply: Bps,
        state_b_supply: Bps,
    },
    Occupation {
        state: u32,
        control_delta: i32,
        resistance_delta: i32,
    },
}

/// Active fronts (status == 0), ascending slot, plus due occupied states on their monthly
/// staggered day (tagged high bit, ascending slot).
pub fn plan(world: &World, cx: &TickCtx) -> Vec<u32> {
    let mut out: Vec<u32> = world
        .front_slots
        .iter_alive()
        .filter(|front| world.fronts.status[*front as usize] == 0)
        .collect();
    let day = cx.day();
    if (1..=28).contains(&day.day()) {
        let state_count = world.states.len();
        for &state in &world.occupied_states {
            if (state as usize) < state_count && day.is_stagger_day(state) {
                out.push(STATE_SHARD_TAG | state);
            }
        }
    }
    out
}

pub fn eval(world: &World, shard: u32, _cx: &TickCtx) -> SupplyPatch {
    if shard & STATE_SHARD_TAG != 0 {
        let state = shard & !STATE_SHARD_TAG;
        let s = state as usize;
        let st = &world.states;
        let occupied = st.controller[s] != st.owner[s];
        let control_delta = occupation::control_drift_bps(occupied, st.garrison_bps[s].0);
        let resistance_delta =
            occupation::resistance_drift_bps(occupied, st.control_bps[s].0, st.garrison_bps[s].0);
        return SupplyPatch::Occupation {
            state,
            control_delta,
            resistance_delta,
        };
    }

    let front = shard;
    let s = front as usize;
    let f = &world.fronts;
    let state_a = f.state_a[s];
    let state_b = f.state_b[s];
    let target_a = supply::network_supply_bps(world, state_a, f.a[s], SUPPLY_FRONT_DEMAND_BPS);
    let target_b = supply::network_supply_bps(world, state_b, f.b[s], SUPPLY_FRONT_DEMAND_BPS);
    let supply_a_delta = supply::front_supply_delta_bps(f.supply_a[s].0, target_a.0);
    let supply_b_delta = supply::front_supply_delta_bps(f.supply_b[s].0, target_b.0);
    let strength_a_delta = -supply::front_cut_strength_loss(target_a.0);
    let strength_b_delta = -supply::front_cut_strength_loss(target_b.0);
    SupplyPatch::Front {
        front,
        supply_a_delta,
        supply_b_delta,
        strength_a_delta,
        strength_b_delta,
        state_a,
        state_b,
        state_a_supply: target_a,
        state_b_supply: target_b,
    }
}

pub fn merge(world: &mut World, patches: Vec<SupplyPatch>, _cx: &TickCtx) -> MergeOutcome {
    let mut signals = 0u32;
    for p in patches {
        match p {
            SupplyPatch::Front {
                front,
                supply_a_delta,
                supply_b_delta,
                strength_a_delta,
                strength_b_delta,
                state_a,
                state_b,
                state_a_supply,
                state_b_supply,
            } => {
                {
                    let f = &mut world.fronts;
                    let s = front as usize;
                    let old_supply_a = f.supply_a[s].0;
                    let old_supply_b = f.supply_b[s].0;
                    if supply_a_delta != 0 {
                        f.supply_a[s] = f.supply_a[s]
                            .saturating_add(Bps(supply_a_delta))
                            .clamp(Bps(0), Bps(10_000));
                        signals = signals.saturating_add(1);
                    }
                    if supply_b_delta != 0 {
                        f.supply_b[s] = f.supply_b[s]
                            .saturating_add(Bps(supply_b_delta))
                            .clamp(Bps(0), Bps(10_000));
                        signals = signals.saturating_add(1);
                    }
                    if strength_a_delta != 0 {
                        f.strength_a[s] = f.strength_a[s]
                            .saturating_add(strength_a_delta)
                            .clamp(STRENGTH_MIN, STRENGTH_MAX);
                        signals = signals.saturating_add(1);
                    }
                    if strength_b_delta != 0 {
                        f.strength_b[s] = f.strength_b[s]
                            .saturating_add(strength_b_delta)
                            .clamp(STRENGTH_MIN, STRENGTH_MAX);
                        signals = signals.saturating_add(1);
                    }
                    if supply_a_delta != 0
                        || supply_b_delta != 0
                        || strength_a_delta != 0
                        || strength_b_delta != 0
                    {
                        f.dirty.set(front);
                    }
                    // Signals (paper §06): supply break / encirclement risk / cut transitions
                    // (enter or restore); strength thresholds are picked up by the weekly sweep.
                    let cut_a = state_a_supply.0 <= 0;
                    let cut_b = state_b_supply.0 <= 0;
                    let cut_changed = (f.cut_a[s] != 0) != cut_a || (f.cut_b[s] != 0) != cut_b;
                    f.cut_a[s] = u8::from(cut_a);
                    f.cut_b[s] = u8::from(cut_b);
                    let crossed = cut_changed
                        || crate::signals::front_supply_crossed(old_supply_a, f.supply_a[s].0)
                        || crate::signals::front_supply_crossed(old_supply_b, f.supply_b[s].0);
                    if crossed {
                        f.wake.set(front);
                    }
                }
                let state_count = world.states.len();
                for (state, value) in [(state_a, state_a_supply), (state_b, state_b_supply)] {
                    if (state as usize) < state_count {
                        let st = &mut world.states;
                        let slot = state as usize;
                        if st.supply_bps[slot] != value {
                            st.supply_bps[slot] = value;
                            st.dirty.set(state);
                            signals = signals.saturating_add(1);
                        }
                    }
                }
            }
            SupplyPatch::Occupation {
                state,
                control_delta,
                resistance_delta,
            } => {
                let st = &mut world.states;
                let slot = state as usize;
                if slot < st.len() {
                    let next_control = st.control_bps[slot]
                        .saturating_add(Bps(control_delta))
                        .clamp(Bps(0), Bps(10_000));
                    let next_resistance = st.resistance_bps[slot]
                        .saturating_add(Bps(resistance_delta))
                        .clamp(Bps(0), Bps(10_000));
                    if next_control != st.control_bps[slot]
                        || next_resistance != st.resistance_bps[slot]
                    {
                        st.control_bps[slot] = next_control;
                        st.resistance_bps[slot] = next_resistance;
                        st.dirty.set(state);
                        signals = signals.saturating_add(1);
                    }
                }
            }
        }
    }
    MergeOutcome { signals }
}
