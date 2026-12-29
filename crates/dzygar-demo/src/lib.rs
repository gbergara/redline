//! The engine-boundary proof (paper §04): a sample game that runs entirely on the Dzygar crates
//! with zero imports outside `dzygar-*`. One entity type (a reactor with an energy column), two phases
//! (`produce` daily, `inspect` weekly) and one event card that drains energy every Monday.
//!
//! If a feature of this demo ever needs an engine change, the boundary is wrong.
#![forbid(unsafe_code)]

use dzygar_core::hash::CanonicalHasher;
use dzygar_core::{Bps, Calendar, EntityKind, GameProfile};
use dzygar_flow::{
    Cadence, Command, CommandQueue, MergeOutcome, RejectCode, RuleSet, Scheduler, TickConfig,
    TickCtx, advance_tick,
};
use dzygar_world::{CanonicalState, Slots};

/// The demo supplies its own engine profile: 2024-01-01 epoch and demo markers/labels.
pub const DEMO_CALENDAR: Calendar = Calendar::new(2024, 1, 1);
pub const DEMO_PROFILE: GameProfile = GameProfile::new(
    DEMO_CALENDAR,
    *b"DZDL",
    *b"DZSM",
    *b"DZSB",
    *b"DZPK",
    b"dzygar.demo.packs.v1",
    b"dzygar.demo.loc.v1",
);

enum ReactorKind {}
impl EntityKind for ReactorKind {}

/// Demo world: an SoA column plus its slot table.
#[derive(Clone, Debug)]
pub struct DemoWorld {
    pub energy: Vec<i64>,
    pub slots: Slots,
}

impl DemoWorld {
    pub fn new(reactors: u32) -> Self {
        let mut slots = Slots::with_capacity(reactors);
        let mut energy = Vec::with_capacity(reactors as usize);
        for i in 0..reactors {
            let _ = slots.alloc::<ReactorKind>();
            energy.push(100 + i64::from(i));
        }
        Self { energy, slots }
    }
}

impl CanonicalState for DemoWorld {
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        self.slots.write_canonical(w);
        w.write_u64(self.energy.len() as u64);
        for e in &self.energy {
            w.write_i64(*e);
        }
    }
}

/// Demo commands: `AddEnergy(delta)` bumps reactor 0 (or the first live reactor).
pub type DemoCmd = i64;

/// The two-phase demo RuleSet: phase 0 produces daily (+1), phase 1 is the weekly event card
/// that drains 2 (an `inspect` order).
pub struct DemoRules;

impl RuleSet for DemoRules {
    type World = DemoWorld;
    type Shard = u32;
    type Patch = i64;
    type Cmd = DemoCmd;
    const PHASES: usize = 2;

    fn phase_key(phase: usize) -> &'static str {
        match phase {
            0 => "demo.produce",
            _ => "demo.inspect",
        }
    }

    fn phase_cadence(phase: usize) -> Cadence {
        match phase {
            0 => Cadence::D,
            _ => Cadence::W,
        }
    }

    fn plan_phase(world: &Self::World, _phase: usize, _cx: &TickCtx) -> Vec<u32> {
        world.slots.iter_alive().collect()
    }

    fn eval_shard(_world: &Self::World, phase: usize, _shard: &u32, _cx: &TickCtx) -> i64 {
        if phase == 0 { 1 } else { -2 }
    }

    fn merge_phase(
        world: &mut Self::World,
        _phase: usize,
        patches: Vec<i64>,
        _cx: &TickCtx,
    ) -> MergeOutcome {
        for (slot, delta) in patches.into_iter().enumerate() {
            let v = world.energy[slot].saturating_add(delta);
            world.energy[slot] = v.max(0);
        }
        MergeOutcome { signals: 1 }
    }

    fn apply_command(
        world: &mut Self::World,
        cmd: &Command<DemoCmd>,
        _cx: &TickCtx,
    ) -> Result<(), RejectCode> {
        let target = world
            .slots
            .iter_alive()
            .next()
            .ok_or(RejectCode::InvalidTarget)?;
        world.energy[target as usize] = world.energy[target as usize].saturating_add(cmd.action);
        Ok(())
    }
}

/// Run the demo campaign for `ticks` days and return the final report hash.
pub fn replay(reactors: u32, ticks: u32) -> [u8; 16] {
    let mut world = DemoWorld::new(reactors);
    let mut sched = Scheduler::new(0);
    let mut cmds = CommandQueue::<DemoCmd>::new();
    let cfg = TickConfig::new(1, 1).with_profile(DEMO_PROFILE);
    let mut hash = dzygar_world::write_hash(&world);
    for _ in 0..ticks {
        hash = advance_tick::<DemoRules>(&mut world, &mut sched, &mut cmds, &cfg)
            .expect("demo tick")
            .hash;
    }
    hash
}

/// Unused import guard: `Bps` stays exported for downstream demos/apps that mirror this shape.
pub const DEMO_RATE: Bps = Bps::FULL;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_runs_on_dzygar_alone_and_is_deterministic() {
        assert_eq!(replay(4, 30), replay(4, 30));
        assert_ne!(replay(4, 30), replay(5, 30));
        let mut world = DemoWorld::new(3);
        let mut sched = Scheduler::new(0);
        let mut cmds = CommandQueue::<DemoCmd>::new();
        let cfg = TickConfig::new(1, 1).with_profile(DEMO_PROFILE);
        let mut report: dzygar_flow::TickReport =
            advance_tick::<DemoRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
        // tick 0 = Monday 2024-01-01: produce +1 and weekly inspect −2 both run.
        assert_eq!(world.energy, vec![99, 100, 101]);
        assert_eq!(report.phases[0].units, 3);
        assert_eq!(report.phases[1].units, 3);
        // tick 1 = Tuesday: produce only; tick 2 = Wednesday: produce only.
        report = advance_tick::<DemoRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
        assert_eq!(report.phases[1].units, 0);
        report = advance_tick::<DemoRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
        assert_eq!(report.phases[1].units, 0);
        assert_eq!(world.energy, vec![101, 102, 103]); // +1 daily ×3, −2 weekly on Monday
    }

    #[test]
    fn demo_commands_are_ordered_and_revision_fenced() {
        let run = |seat_a_first: bool| {
            let mut world = DemoWorld::new(2);
            let mut sched = Scheduler::new(0);
            let mut cmds = CommandQueue::<DemoCmd>::new();
            // Two different seats, same seq (both valid); arrivals in either order.
            let a = Command::new(0, 1, 0, 10);
            let b = Command::new(1, 1, 0, 5);
            if seat_a_first {
                cmds.push(a);
                cmds.push(b);
            } else {
                cmds.push(b);
                cmds.push(a);
            }
            let cfg = TickConfig::new(1, 1).with_profile(DEMO_PROFILE);
            let r = advance_tick::<DemoRules>(&mut world, &mut sched, &mut cmds, &cfg).unwrap();
            (world.energy[0], r.hash)
        };
        assert_eq!(run(true), run(false));
        assert_eq!(run(true).0, 100 + 15 + 1 - 2); // command + daily produce − Monday inspect
    }
}
