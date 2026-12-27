//! Generational slot table: hands out 24-bit slot + 8-bit generation handles and rejects stale
//! handles after a slot is freed and reused ([`crate::BitSet`] for liveness).
//!
//! Determinism: free slots are reused LIFO from a dense `free` stack, so allocation order depends
//! only on the sequence of alloc/free calls — never on a hash map iteration.

use crate::BitSet;
use dzygar_core::{EntityId, EntityKind};

/// Allocator for one entity family. Column storage lives in the game's arena, indexed by slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slots {
    gens: Vec<u8>,
    alive: BitSet,
    free: Vec<u32>,
}

impl Slots {
    #[inline]
    pub const fn new() -> Self {
        Self {
            gens: Vec::new(),
            alive: BitSet::new(),
            free: Vec::new(),
        }
    }

    #[inline]
    pub fn with_capacity(rows: u32) -> Self {
        Self {
            gens: Vec::with_capacity(rows as usize),
            alive: BitSet::with_capacity(rows),
            free: Vec::new(),
        }
    }

    /// Number of slots ever created (rows needed in every parallel column).
    #[inline]
    pub fn row_count(&self) -> usize {
        self.gens.len()
    }

    #[inline]
    pub fn alive_count(&self) -> u32 {
        self.alive.count_ones()
    }

    #[inline]
    pub fn generations(&self) -> &[u8] {
        &self.gens
    }

    #[inline]
    pub fn alive_bits(&self) -> &BitSet {
        &self.alive
    }

    #[inline]
    pub fn free_stack(&self) -> &[u32] {
        &self.free
    }

    /// Allocate a new handle: reuse a freed slot (its generation was bumped on free) or append.
    pub fn alloc<K: EntityKind>(&mut self) -> EntityId<K> {
        if let Some(slot) = self.free.pop() {
            debug_assert!(!self.alive.contains(slot));
            self.alive.set(slot);
            EntityId::new(slot, self.gens[slot as usize])
        } else {
            let slot = self.gens.len() as u32;
            assert!(
                slot <= EntityId::<K>::MAX_SLOT,
                "generational slot space exhausted"
            );
            self.gens.push(0);
            self.alive.set(slot);
            EntityId::new(slot, 0)
        }
    }

    /// True when `id` refers to a live row with the current generation.
    #[inline]
    pub fn is_valid<K: EntityKind>(&self, id: EntityId<K>) -> bool {
        let slot = id.slot();
        slot < self.gens.len()
            && self.alive.contains(slot as u32)
            && self.gens[slot] == id.generation()
    }

    /// Free a live handle. Its generation is bumped, so stale copies of the handle stop validating.
    pub fn free<K: EntityKind>(&mut self, id: EntityId<K>) -> bool {
        if !self.is_valid(id) {
            return false;
        }
        let slot = id.slot();
        self.alive.clear(slot as u32);
        // 8-bit generation wraps; after 256 reuses the slot is retired instead of aliasing.
        let next = self.gens[slot].wrapping_add(1);
        if next == 0 {
            // Retire: leave it out of the free list and mark generation 0 with alive=false forever.
            self.gens[slot] = 0;
            return true;
        }
        self.gens[slot] = next;
        self.free.push(slot as u32);
        true
    }

    /// Live slots in ascending order (the only iteration order phases are allowed to use).
    pub fn iter_alive(&self) -> impl Iterator<Item = u32> + '_ {
        self.alive.iter_ones()
    }

    /// Rebuild a slot table from decoded snapshot parts. Keeps the snapshot layout exact:
    /// generations, alive bitset and free stack are all restored.
    pub fn from_parts(gens: Vec<u8>, alive: BitSet, free: Vec<u32>) -> Self {
        debug_assert!(free.iter().all(|slot| (*slot as usize) < gens.len()));
        Self { gens, alive, free }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    enum RowKind {}
    impl EntityKind for RowKind {}

    #[test]
    fn alloc_free_reuse_bumps_generation_and_rejects_stale() {
        let mut slots = Slots::new();
        let a = slots.alloc::<RowKind>();
        let b = slots.alloc::<RowKind>();
        assert_eq!((a.slot(), a.generation()), (0, 0));
        assert_eq!((b.slot(), b.generation()), (1, 0));
        assert_eq!(slots.alive_count(), 2);
        assert!(slots.free::<RowKind>(a));
        assert!(!slots.is_valid(a));
        assert!(!slots.free::<RowKind>(a)); // double free is a no-op
        let c = slots.alloc::<RowKind>();
        assert_eq!(c.slot(), a.slot()); // LIFO reuse
        assert_eq!(c.generation(), 1);
        assert!(!slots.is_valid(a)); // stale handle still rejected
        assert!(slots.is_valid(c));
        assert!(slots.is_valid(b));
        assert_eq!(slots.iter_alive().collect::<Vec<_>>(), vec![0, 1]);
    }

    #[test]
    fn generation_wraps_by_retiring_the_slot() {
        let mut slots = Slots::new();
        let mut id = slots.alloc::<RowKind>();
        for expected_gen in 1..=255u8 {
            assert!(slots.free::<RowKind>(id));
            id = slots.alloc::<RowKind>();
            assert_eq!(id.generation(), expected_gen);
        }
        // Freeing generation 255 retires the slot rather than aliasing generation 0.
        assert!(slots.free::<RowKind>(id));
        let fresh = slots.alloc::<RowKind>();
        assert_eq!(fresh.slot(), 1);
        assert_eq!(fresh.generation(), 0);
        assert_eq!(slots.row_count(), 2);
    }

    #[test]
    fn free_stack_is_recorded_for_canonical_state() {
        let mut slots = Slots::new();
        let a = slots.alloc::<RowKind>();
        let b = slots.alloc::<RowKind>();
        slots.free::<RowKind>(a);
        slots.free::<RowKind>(b);
        assert_eq!(slots.free_stack(), &[0, 1]); // b pushed, then a
        assert_eq!(slots.generations(), &[1, 1]);
    }
}
