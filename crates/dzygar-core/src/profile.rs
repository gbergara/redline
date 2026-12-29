//! Game-supplied engine identity: calendar epoch, binary markers and hash domain labels.
//!
//! The kernel ships no game branding or start dates. A game defines its own [`GameProfile`]
//! (for example a historical game with its own calendar epoch, file markers and hash domain labels)
//! and passes it to the crates that encode deltas, snapshots and packs.

use crate::calendar::Calendar;

/// One game's engine profile. All fields are plain values so it can live in a `const`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GameProfile {
    /// Calendar epoch and weekday rules for tick ↔ civil date conversion.
    pub calendar: Calendar,
    /// Magic bytes at the start of an encoded [`crate::proto`]-style world delta.
    pub delta_magic: [u8; 4],
    /// Magic bytes at the start of a binary save manifest.
    pub manifest_magic: [u8; 4],
    /// Magic bytes at the start of a single-file save bundle.
    pub bundle_magic: [u8; 4],
    /// Magic bytes at the start of a compiled content pack.
    pub pack_magic: [u8; 4],
    /// Domain label hashed into the combined content-pack hash.
    pub pack_hash_label: &'static [u8],
    /// Domain label hashed into the locale catalogue hash.
    pub loc_hash_label: &'static [u8],
}

impl GameProfile {
    /// Build a game profile from its settings.
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        calendar: Calendar,
        delta_magic: [u8; 4],
        manifest_magic: [u8; 4],
        bundle_magic: [u8; 4],
        pack_magic: [u8; 4],
        pack_hash_label: &'static [u8],
        loc_hash_label: &'static [u8],
    ) -> Self {
        Self {
            calendar,
            delta_magic,
            manifest_magic,
            bundle_magic,
            pack_magic,
            pack_hash_label,
            loc_hash_label,
        }
    }

    /// Neutral profile used by kernel tests and the demo game. Games should define their own.
    pub const fn dzygar_demo() -> Self {
        Self {
            calendar: Calendar::unix_epoch(),
            delta_magic: *b"DZDL",
            manifest_magic: *b"DZSM",
            bundle_magic: *b"DZSB",
            pack_magic: *b"DZPK",
            pack_hash_label: b"dzygar.demo.packs.v1",
            loc_hash_label: b"dzygar.demo.loc.v1",
        }
    }
}

impl Default for GameProfile {
    fn default() -> Self {
        Self::dzygar_demo()
    }
}

/// Shared neutral profile for kernel tests and the boundary-proof demo.
pub const DZYGAR_DEMO_PROFILE: GameProfile = GameProfile::dzygar_demo();
