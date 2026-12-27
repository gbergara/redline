//! Дзиґар (Dzygar) — the reusable, game-agnostic simulation kernel under Redline.
//!
//! This crate knows nothing about countries, euros or divisions. It owns the only arithmetic the
//! simulation is allowed to use (fixed point, rules O1–O5), generational entity handles, keyed
//! RNG substreams, calendar math with no timezone input, and canonical state hashing.
#![forbid(unsafe_code)]

pub mod calendar;
pub mod fixed;
pub mod hash;
pub mod ids;
pub mod rng;

pub use calendar::Tick;
pub use fixed::{Bps, Cents, Micro, Q32, div_round, mul_bps, mul_micro, mul_q32};
pub use ids::{EntityId, EntityKind};
pub use rng::StreamRng;
