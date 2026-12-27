//! Дзиґар flow: cadence scheduling, fork-join phase barriers, deterministic merge, the
//! revision-fenced command queue and the [`advance_tick`] driver.
//!
//! The phase list and the phase bodies belong to the game's [`RuleSet`]; this crate only owns
//! the mechanics of *when* work runs and *how* its patches are merged.
#![forbid(unsafe_code)]

pub mod cadence;
pub mod command;
pub mod driver;
pub mod rule;
pub mod scheduler;
pub mod time;

pub use cadence::{Cadence, PhaseMask};
pub use command::{Command, CommandQueue, IntakeReport};
pub use driver::{advance_tick, advance_tick_with_delta, advance_ticks, run_phase};
pub use rule::{
    MAX_PHASES, MergeOutcome, PhaseCost, PhaseWrites, RejectCode, RuleSet, SimError, TickBudget,
    TickConfig, TickCtx, TickReport,
};
pub use scheduler::Scheduler;
