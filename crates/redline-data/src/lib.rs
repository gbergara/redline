//! Дзиґар content IR (paper §07, §11): the closed typed vocabulary a TOML pack compiles into.
//!
//! Nothing here interprets strings or evaluates expressions at runtime. Predicates and effects
//! are Rust enums; adding a variant is a code review, never a content-authoring accident.
//! Compilation of TOML sources into these types lands with the content pipeline (Phase 2).
#![forbid(unsafe_code)]

#[cfg(feature = "compiler")]
pub mod compile;
pub mod compiled;
pub mod cond;
pub mod effect;
pub mod mapgen;
pub mod mode;
pub mod pack;
pub mod profile;
#[cfg(feature = "compiler")]
pub mod raw;

#[cfg(feature = "compiler")]
pub use compile::{build_dir, compile_dir, repo_content_dir};
pub use compiled::{
    BlocDef, BuildingDef, CommodityDef, CompiledAlt, CompiledChoice, CompiledContent,
    CompiledDecision, CompiledEvent, CompiledMtthMod, CompiledPack, CompiledPolicy, DoctrineDef,
    EconDef, EquipmentDef, FactionArchetypeDef, LawDefCompiled, NamedDef, PackKind, PoliticsDef,
    StateDef, SubideologyDef, TechDef, TechPackDef, TrainingDef, UnlockDef, VariantDef, WorldDef,
};
pub use cond::{Cond, MAX_PREDICATE_DEPTH, TagId, predicate_depth, validate_predicate};
pub use effect::{Effect, TaxKind};
pub use mode::{GateTier, HazardCurve, ModeProfile};
pub use pack::{LocKey, ModuleRef, PackId, PackManifest, PackSet};
pub use profile::{REDLINE_CALENDAR, REDLINE_PROFILE};
