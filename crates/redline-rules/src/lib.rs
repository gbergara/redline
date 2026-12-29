//! Redline's rules on top of the Dzygar kernel: the eight phases, SoA arenas, the deterministic
//! synthetic world generator and the canonical state hash.
//!
//! Phase 0: the phase bodies are budgeted stubs — enough to prove the kernel, cadence table and
//! flat-tick curves. Mechanic formulas arrive phase by phase with their parity fixtures.
#![forbid(unsafe_code)]
#![deny(clippy::disallowed_types)]

pub mod airnav;
pub mod arenas;
pub mod bilateral;
pub mod calendar;
pub mod corruption;
pub mod crisis;
pub mod decisions;
pub mod diplomacy;
pub mod economy;
pub mod history;
pub mod ids;
pub mod industry;
pub mod influence;
pub mod nuclear;
pub mod occupation;
pub mod phases;
pub mod policy;
pub mod politics;
pub mod procedural;
pub mod rules;
pub mod sanctions;
pub mod signals;
pub mod snapshot;
pub mod supply;
pub mod tech;
pub mod templates;
pub mod un;
pub mod war;
pub mod world;

pub use arenas::{CountryArena, CountryInit, DueRow, FrontArena, InfluenceArena, StateArena};
pub use calendar::{REDLINE_CALENDAR, REDLINE_PROFILE, RedlineTick, from_ymd};
pub use ids::{CountryId, EdgeId, FrontId, StateId};
pub use rules::{Cmd, PHASE_COUNT, PHASE_KEYS, RULE_VERSION, RedlineRules};
pub use snapshot::{WORLD_SNAPSHOT_MAGIC, WORLD_SNAPSHOT_VERSION, decode_world, encode_world};
pub use world::{BlocRecord, Counts, Rung, STAGGER_BUCKETS, World};

/// Pack hash used by the synthetic harness and Phase 0 smoke tests.
pub const SYNTHETIC_PACK_HASH: [u8; 32] = *b"redline.phase0.synthetic.pack.v1";

/// The synthetic world's tick configuration for a seed.
pub fn synthetic_config(seed: u64) -> dzygar_flow::TickConfig {
    dzygar_flow::TickConfig::new(seed, RULE_VERSION)
        .with_pack_hash(SYNTHETIC_PACK_HASH)
        .with_profile(REDLINE_PROFILE)
}

/// Run `ticks` days of the synthetic world for `rung` and return the final canonical hash.
///
/// This is the exact code path the native bench, the WASM smoke test and the replay CLI share.
pub fn replay_hash(rung: Rung, seed: u64, start_tick: u64, ticks: u32) -> [u8; 16] {
    let counts = rung
        .counts()
        .expect("rung E has no world; use the raw micro bench");
    let mut world = World::synthetic(counts, seed);
    let mut sched = dzygar_flow::Scheduler::new(start_tick);
    let mut cmds = dzygar_flow::CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(seed);
    let mut hash = dzygar_world::write_hash(&world);
    for _ in 0..ticks {
        let report =
            dzygar_flow::advance_tick::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg)
                .expect("synthetic tick cannot fail");
        hash = report.hash;
    }
    hash
}

/// Lower-case hex of a 16-byte state hash.
pub fn hash_hex(hash: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in hash {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
