//! Redline's engine profile: its calendar epoch, binary markers and hash domain labels.
//!
//! The Dzygar kernel takes these settings from the game; Redline lives in the 1 January 2000
//! campaign era and keeps its existing `RL*` container markers and `redline.*` hash labels so
//! replay hashes and existing saves remain byte-identical.

use dzygar_core::{Calendar, GameProfile};

/// Redline's campaign calendar epoch: tick 0 is 1 January 2000.
pub const REDLINE_CALENDAR: Calendar = Calendar::new(2000, 1, 1);

/// Redline's engine profile supplied to Dzygar deltas, snapshots, packs and schedulers.
pub const REDLINE_PROFILE: GameProfile = GameProfile::new(
    REDLINE_CALENDAR,
    *b"RLDL",
    *b"RLSM",
    *b"RLSB",
    *b"RLPK",
    b"redline.packs.v1",
    b"redline.loc.v1",
);
