//! Canonical hashing (contract D7): xxh3-128 over fixed-width little-endian bytes.
//!
//! Nothing here is serde-derived: the stream is written field by field in a fixed, documented
//! order, every variable-length value is length-prefixed, and no padding or pointer bytes ever
//! enter the hash.

use xxhash_rust::xxh3::{Xxh3, xxh3_128};

/// State hash: 128-bit xxh3, serialised little-endian.
pub type StateHash = [u8; 16];

/// One-shot xxh3-128 over a byte slice.
#[inline]
pub fn hash_128(bytes: &[u8]) -> StateHash {
    xxh3_128(bytes).to_le_bytes()
}

/// Streaming canonical hasher. Feed values in a fixed order, then [`finish`](Self::finish).
#[derive(Clone, Default)]
pub struct CanonicalHasher {
    inner: Xxh3,
}

impl CanonicalHasher {
    #[inline]
    pub fn new() -> Self {
        Self { inner: Xxh3::new() }
    }

    #[inline]
    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    #[inline]
    pub fn write_u8(&mut self, v: u8) {
        self.inner.update(&[v]);
    }

    #[inline]
    pub fn write_u16(&mut self, v: u16) {
        self.inner.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.inner.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        self.inner.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i32(&mut self, v: i32) {
        self.inner.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i64(&mut self, v: i64) {
        self.inner.update(&v.to_le_bytes());
    }

    /// Length-prefixed byte string: `u64` LE length, then the raw bytes.
    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_u64(bytes.len() as u64);
        self.update(bytes);
    }

    #[inline]
    pub fn finish(self) -> StateHash {
        self.inner.digest128().to_le_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(h: &StateHash) -> String {
        h.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn golden_vectors_are_locked() {
        // Locked regression vectors (xxh3-128, little-endian). Any change breaks every replay.
        assert_eq!(hex(&hash_128(b"")), "7f498d4624c30160d8984701d306aa99");
        assert_eq!(
            hex(&hash_128(b"redline")),
            "bd221aaf4ff6bb80c5d1c8ad830624cb"
        );
    }

    #[test]
    fn streaming_matches_one_shot() {
        let mut h = CanonicalHasher::new();
        h.write_u64(42);
        h.write_u32(7);
        h.write_bytes(b"redline");
        let mut raw = Vec::new();
        raw.extend_from_slice(&42u64.to_le_bytes());
        raw.extend_from_slice(&7u32.to_le_bytes());
        raw.extend_from_slice(&7u64.to_le_bytes());
        raw.extend_from_slice(b"redline");
        assert_eq!(h.finish(), hash_128(&raw));
    }

    #[test]
    fn length_prefix_distinguishes_boundaries() {
        let mut a = CanonicalHasher::new();
        a.write_bytes(b"ab");
        a.write_bytes(b"c");
        let mut b = CanonicalHasher::new();
        b.write_bytes(b"a");
        b.write_bytes(b"bc");
        assert_ne!(a.finish(), b.finish());
    }

    #[test]
    fn field_order_matters() {
        let mut a = CanonicalHasher::new();
        a.write_u32(1);
        a.write_u32(2);
        let mut b = CanonicalHasher::new();
        b.write_u32(2);
        b.write_u32(1);
        assert_ne!(a.finish(), b.finish());
    }
}
