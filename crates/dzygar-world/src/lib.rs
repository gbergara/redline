//! Дзиґар world primitives: bitsets, generational slot tables, and canonical state encoding.
//!
//! This crate is game-agnostic. Games compose their own SoA arenas and implement
//! [`CanonicalState`] over them; the kernel supplies the containers and the byte order.
#![forbid(unsafe_code)]

pub mod bitset;
pub mod canonical;
pub mod slots;

pub use bitset::BitSet;
pub use canonical::{CanonicalState, write_hash};
pub use slots::Slots;
