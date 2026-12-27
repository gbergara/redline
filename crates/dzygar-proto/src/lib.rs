//! Wire types for the revision-fenced worker protocol (paper §05): commands travel in, tick
//! reports and compact row-bitmap deltas travel out. Binary, little-endian, pinned by magic bytes.
#![forbid(unsafe_code)]

pub mod delta;
pub mod protocol;

pub use delta::{
    DELTA_MAGIC, DeltaError, DeltaSection, KIND_COUNTRIES, KIND_EDGES, KIND_FRONTS, KIND_STATES,
    WorldDelta,
};
pub use protocol::{CommandEnvelope, TickSummary, WorldHeader};
