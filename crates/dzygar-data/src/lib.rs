//! Дзиґар content IR (paper §07, §11): the closed typed vocabulary a TOML pack compiles into.
//!
//! Nothing here interprets strings or evaluates expressions at runtime. Predicates and effects
//! are Rust enums; adding a variant is a code review, never a content-authoring accident.
//! Compilation of TOML sources into these types lands with the content pipeline (Phase 2).
#![forbid(unsafe_code)]

pub mod cond;
pub mod effect;
pub mod mode;
pub mod pack;

pub use cond::{Cond, MAX_PREDICATE_DEPTH, TagId, predicate_depth, validate_predicate};
pub use effect::{Effect, TaxKind};
pub use mode::{GateTier, HazardCurve, ModeProfile};
pub use pack::{LocKey, ModuleRef, PackId, PackManifest, PackSet};
