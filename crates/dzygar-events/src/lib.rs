//! Дзиґар events: the game-agnostic half of the dynamic history engine (paper §07, Appendix B
//! card 7) — MTTH hazard math, tick windows, event cursors and the signal subscription index.
//!
//! Nothing here polls a catalog: a phase wakes only the events whose signal keys were published
//! or whose cadence slot (weekly / staggered monthly) is due.
#![forbid(unsafe_code)]

pub mod cursor;
pub mod hazard;
pub mod window;

pub use cursor::{EvState, EventCursor, SignalIndex};
pub use hazard::{
    HAZARD_CAP_BPS, HazardCadence, MONTHLY_NUMERATOR, WEEKLY_NUMERATOR, damp_factor,
    effective_mtth_days, hazard_bps, roll_fires,
};
pub use window::TickWindow;
