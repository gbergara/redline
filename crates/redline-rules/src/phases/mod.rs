//! Phase 0 budgeted stubs of Redline's eight phases (paper §04, Fig. 2).
//!
//! Each module owns its shard type (an entity slot) and its patch type. The rules dispatcher in
//! [`crate::rules`] plans, evaluates and merges them in the fixed order:
//! Economy → Politics → Diplomacy → Influence → AI → Supply → Combat → Events.
//!
//! These stubs exist to prove the kernel, the cadence table and the flat-tick curves. The real
//! economy formulas (Appendix B) land in Phase 1 with their parity fixtures.

pub mod ai;
pub mod combat;
pub mod diplomacy;
pub mod economy;
pub mod events;
pub mod influence;
pub mod politics;
pub mod supply;

/// One patch per phase family. Patches only carry deltas/sets for the shard that produced them;
/// the single-writer merge applies them in ascending shard order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Patch {
    Economy(economy::EconomyPatch),
    Politics(politics::PoliticsPatch),
    Diplomacy(diplomacy::DiplomacyPatch),
    Influence(influence::InfluencePatch),
    Ai(ai::AiPatch),
    Supply(supply::SupplyPatch),
    Combat(combat::CombatPatch),
    Events(events::EventsPatch),
}
