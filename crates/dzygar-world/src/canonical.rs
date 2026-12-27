//! Canonical state encoding (contract D7): every column is written in a fixed order with its
//! length first, values little-endian, so two equal worlds always produce one hash.

use dzygar_core::hash::{CanonicalHasher, StateHash};
use dzygar_core::ids::{EntityId, EntityKind};

use crate::bitset::BitSet;
use crate::slots::Slots;

/// A value that writes itself into the canonical byte stream.
pub trait CanonicalState {
    fn write_canonical(&self, w: &mut CanonicalHasher);
}

/// Hash a whole value implementing [`CanonicalState`].
#[inline]
pub fn write_hash<T: CanonicalState + ?Sized>(value: &T) -> StateHash {
    let mut h = CanonicalHasher::new();
    value.write_canonical(&mut h);
    h.finish()
}

macro_rules! impl_int_column {
    ($($t:ty),*) => {$(
        impl CanonicalState for $t {
            #[inline]
            fn write_canonical(&self, w: &mut CanonicalHasher) {
                w.update(&self.to_le_bytes());
            }
        }
    )*};
}
impl_int_column!(u8, u16, u32, u64, i32, i64);

impl CanonicalState for [u8; 3] {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.update(self);
    }
}

impl CanonicalState for dzygar_core::Cents {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_i64(self.0);
    }
}

impl CanonicalState for dzygar_core::Micro {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_i64(self.0);
    }
}

impl CanonicalState for dzygar_core::Bps {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_i32(self.0);
    }
}

impl CanonicalState for Vec<[u8; 3]> {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u64(self.len() as u64);
        for v in self {
            w.update(v);
        }
    }
}

// Compact packed forms for the hot primitive columns: length once, then raw LE bytes.
macro_rules! impl_packed_vec {
    ($($t:ty),*) => {$(
        impl CanonicalState for Vec<$t> {
            #[inline]
            fn write_canonical(&self, w: &mut CanonicalHasher) {
                w.write_u64(self.len() as u64);
                for v in self {
                    w.update(&v.to_le_bytes());
                }
            }
        }
    )*};
}
impl_packed_vec!(u8, u16, u32, u64, i32, i64);

macro_rules! impl_packed_newtype_vec {
    ($($t:ty),*) => {$(
        impl CanonicalState for Vec<$t> {
            #[inline]
            fn write_canonical(&self, w: &mut CanonicalHasher) {
                w.write_u64(self.len() as u64);
                for v in self {
                    v.write_canonical(w);
                }
            }
        }
    )*};
}
impl_packed_newtype_vec!(dzygar_core::Cents, dzygar_core::Micro, dzygar_core::Bps);

impl CanonicalState for BitSet {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u32(self.len());
        w.write_u64(self.words().len() as u64);
        for word in self.words() {
            w.write_u64(*word);
        }
    }
}

impl CanonicalState for Slots {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u64(self.generations().len() as u64);
        w.update(self.generations());
        self.alive_bits().write_canonical(w);
        w.write_u64(self.free_stack().len() as u64);
        for slot in self.free_stack() {
            w.write_u32(*slot);
        }
    }
}

impl<K: EntityKind> CanonicalState for EntityId<K> {
    #[inline]
    fn write_canonical(&self, w: &mut CanonicalHasher) {
        w.write_u32(self.raw());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_columns_hash_equal() {
        let a: Vec<i64> = vec![1, -2, 3];
        let b: Vec<i64> = vec![1, -2, 3];
        assert_eq!(write_hash(&a), write_hash(&b));
    }

    #[test]
    fn column_length_is_part_of_the_hash() {
        let a: Vec<i64> = vec![1, -2];
        let b: Vec<i64> = vec![1, -2, 0];
        assert_ne!(write_hash(&a), write_hash(&b));
    }

    #[test]
    fn bitset_words_and_len_are_hashed() {
        let mut a = BitSet::new();
        a.set(3);
        let mut b = BitSet::new();
        b.set(3);
        b.set(64); // grows word vector
        b.clear(64);
        assert_ne!(write_hash(&a), write_hash(&b));
        assert_eq!(write_hash(&a), write_hash(&a.clone()));
    }

    #[test]
    fn slots_record_generation_and_free_stack() {
        enum K {}
        impl EntityKind for K {}
        let mut a = Slots::new();
        let x = a.alloc::<K>();
        let mut b = a.clone();
        assert_eq!(write_hash(&a), write_hash(&b));
        a.free::<K>(x);
        assert_ne!(write_hash(&a), write_hash(&b));
        let _ = b.alloc::<K>();
        assert_ne!(write_hash(&a), write_hash(&b));
    }
}
