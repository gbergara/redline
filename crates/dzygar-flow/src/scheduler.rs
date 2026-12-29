//! Cadence scheduler: decides which phases are due on the next tick, collects per-phase
//! telemetry and advances the world revision at commit.

use dzygar_core::hash::StateHash;
use dzygar_core::{Calendar, Tick};

use crate::cadence::PhaseMask;
use crate::rule::{MAX_PHASES, PhaseCost, RuleSet, TickCtx};

/// Holds the next tick number, the committed revision and the last tick's telemetry.
///
/// `rev` is bumped once per committed tick. The canonical hash of the tick that is finishing is
/// taken with the pre-commit `rev`; the report carries that same `rev`.
#[derive(Clone, Debug)]
pub struct Scheduler {
    tick: u64,
    rev: u32,
    costs: [PhaseCost; MAX_PHASES],
}

impl Scheduler {
    /// Start a campaign at `start_tick` (0 = the game calendar epoch) with revision 0.
    pub const fn new(start_tick: u64) -> Self {
        Self {
            tick: start_tick,
            rev: 0,
            costs: [PhaseCost { nanos: 0, units: 0 }; MAX_PHASES],
        }
    }

    /// Resume a restored session at an exact `(tick, rev)` position (snapshot/restore equality).
    pub const fn from_state(tick: u64, rev: u32) -> Self {
        Self {
            tick,
            rev,
            costs: [PhaseCost { nanos: 0, units: 0 }; MAX_PHASES],
        }
    }

    #[inline]
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    #[inline]
    pub const fn rev(&self) -> u32 {
        self.rev
    }

    #[inline]
    pub const fn costs(&self) -> &[PhaseCost; MAX_PHASES] {
        &self.costs
    }

    /// Phases due on the current tick, in ascending order (cadence wheel for this day).
    pub fn plan<R: RuleSet>(&self, calendar: &Calendar) -> PhaseMask {
        debug_assert!(R::PHASES <= MAX_PHASES);
        let day = Tick(self.tick);
        let mut mask = PhaseMask::EMPTY;
        for phase in 0..R::PHASES.min(MAX_PHASES) {
            if R::phase_cadence(phase).is_due(day, calendar) {
                mask.insert(phase);
            }
        }
        mask
    }

    pub(crate) fn reset_costs(&mut self) {
        self.costs = [PhaseCost { nanos: 0, units: 0 }; MAX_PHASES];
    }

    pub(crate) fn set_cost(&mut self, phase: usize, cost: PhaseCost) {
        if phase < MAX_PHASES {
            self.costs[phase] = cost;
        }
    }

    /// Commit boundary: let the game clear dirty state, bump rev and rotate to the next day.
    pub(crate) fn commit<R: RuleSet>(
        &mut self,
        world: &mut R::World,
        cx: &TickCtx,
        _hash: StateHash,
    ) {
        R::on_commit(world, cx);
        self.rev = self.rev.saturating_add(1);
        self.tick = self.tick.saturating_add(1);
    }

    /// The context for the next tick without advancing anything.
    pub fn ctx(&self, cfg: &crate::rule::TickConfig) -> TickCtx {
        TickCtx {
            tick: self.tick,
            rev: self.rev,
            seed: cfg.seed,
            pack_hash: cfg.pack_hash,
            rule_version: cfg.rule_version,
            budget: cfg.budget,
            calendar: cfg.profile.calendar,
        }
    }
}
