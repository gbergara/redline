//! Generational handles: a 24-bit slot plus an 8-bit generation (paper §04).
//!
//! Games declare one zero-sized marker per entity family (`CountryKind`, `StateKind`, ...) and
//! alias `EntityId<CountryKind>`. The kernel never knows what the family means.

use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;

/// Marker trait for an entity family. Implement it on a zero-sized type.
pub trait EntityKind: 'static + Sized {}

/// A generational handle: low 24 bits are the slot, high 8 bits are the generation.
pub struct EntityId<K: EntityKind>(pub u32, PhantomData<fn() -> K>);

impl<K: EntityKind> EntityId<K> {
    pub const SLOT_BITS: u32 = 24;
    pub const MAX_SLOT: u32 = (1 << Self::SLOT_BITS) - 1;
    pub const MAX_GEN: u8 = u8::MAX;

    #[inline]
    pub const fn new(slot: u32, generation: u8) -> Self {
        Self(
            ((generation as u32) << Self::SLOT_BITS) | (slot & Self::MAX_SLOT),
            PhantomData,
        )
    }

    #[inline]
    pub const fn slot(self) -> usize {
        (self.0 & Self::MAX_SLOT) as usize
    }

    #[inline]
    pub const fn generation(self) -> u8 {
        (self.0 >> Self::SLOT_BITS) as u8
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl<K: EntityKind> Copy for EntityId<K> {}
impl<K: EntityKind> Clone for EntityId<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: EntityKind> PartialEq for EntityId<K> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<K: EntityKind> Eq for EntityId<K> {}
impl<K: EntityKind> PartialOrd for EntityId<K> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<K: EntityKind> Ord for EntityId<K> {
    #[inline]
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}
// Hand-written so the hash covers only the raw bits, not the PhantomData.
impl<K: EntityKind> Hash for EntityId<K> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}
impl<K: EntityKind> fmt::Debug for EntityId<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "EntityId(slot={}, gen={})",
            self.slot(),
            self.generation()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    enum ThingKind {}
    impl EntityKind for ThingKind {}
    type ThingId = EntityId<ThingKind>;

    #[test]
    fn packs_slot_and_generation_into_24_plus_8_bits() {
        let id = ThingId::new(0x00AB_CDEF, 0x7E);
        assert_eq!(id.raw(), 0x7EAB_CDEF);
        assert_eq!(id.slot(), 0x00AB_CDEF);
        assert_eq!(id.generation(), 0x7E);
        assert_eq!(id, EntityId::<ThingKind>(0x7EAB_CDEF, PhantomData));
    }

    #[test]
    fn same_slot_different_generation_is_not_equal() {
        let old = ThingId::new(42, 1);
        let new = ThingId::new(42, 2);
        assert_ne!(old, new);
        assert!(old < new);
    }

    #[test]
    fn slot_masks_to_24_bits() {
        let id = ThingId::new(0xFFFF_FFFF, 3);
        assert_eq!(id.slot(), 0x00FF_FFFF);
        assert_eq!(id.generation(), 3);
        assert_eq!(id.raw(), 0x03FF_FFFF);
    }
}
