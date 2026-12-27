//! A dense growable bitset over slot indices: alive sets, dirty sets, shard masks.

/// Dense bitset indexed by slot (`u32`). Words are stored little-endian in memory and serialised
/// as `u64` LE words in canonical order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitSet {
    words: Vec<u64>,
    len: u32, // logical bit capacity (highest set bit + 1, or explicit reserve)
}

impl BitSet {
    #[inline]
    pub const fn new() -> Self {
        Self {
            words: Vec::new(),
            len: 0,
        }
    }

    #[inline]
    pub fn with_capacity(bits: u32) -> Self {
        let words = (bits as usize).div_ceil(64);
        Self {
            words: Vec::with_capacity(words),
            len: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> u32 {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn words(&self) -> &[u64] {
        &self.words
    }

    /// Rebuild from raw little-endian words (e.g. a decoded delta frame) without touching bits.
    /// Sets beyond `len` are the caller's responsibility to keep clear; `contains` still works.
    #[inline]
    pub fn from_words(words: Vec<u64>, len: u32) -> Self {
        Self { words, len }
    }

    #[inline]
    fn ensure(&mut self, bit: u32) {
        let word = bit as usize / 64;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        if bit + 1 > self.len {
            self.len = bit + 1;
        }
    }

    #[inline]
    pub fn set(&mut self, bit: u32) {
        self.ensure(bit);
        self.words[bit as usize / 64] |= 1u64 << (bit % 64);
    }

    #[inline]
    pub fn clear(&mut self, bit: u32) {
        let word = bit as usize / 64;
        if word < self.words.len() {
            self.words[word] &= !(1u64 << (bit % 64));
        }
    }

    #[inline]
    pub fn contains(&self, bit: u32) -> bool {
        let word = bit as usize / 64;
        word < self.words.len() && (self.words[word] >> (bit % 64)) & 1 == 1
    }

    /// Clears every bit but keeps the allocation (used at commit boundaries).
    pub fn clear_all(&mut self) {
        self.words.fill(0);
        self.len = 0;
    }

    /// Clears every bit and releases capacity.
    pub fn reset(&mut self) {
        self.words.clear();
        self.len = 0;
    }

    pub fn count_ones(&self) -> u32 {
        self.words.iter().map(|w| w.count_ones()).sum()
    }

    /// Iterate set bits in ascending slot order.
    pub fn iter_ones(&self) -> BitSetIter<'_> {
        BitSetIter {
            words: &self.words,
            word_idx: 0,
            current: self.words.first().copied().unwrap_or(0),
        }
    }

    /// OR another bitset into this one.
    pub fn union_with(&mut self, other: &BitSet) {
        if other.words.len() > self.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (i, w) in other.words.iter().enumerate() {
            self.words[i] |= *w;
        }
        self.len = self.len.max(other.len);
    }

    /// `self &= other`.
    pub fn intersect_with(&mut self, other: &BitSet) {
        let n = self.words.len().min(other.words.len());
        for i in 0..n {
            self.words[i] &= other.words[i];
        }
        for w in self.words.iter_mut().skip(n) {
            *w = 0;
        }
        self.len = self.len.min(other.len);
    }
}

/// Ascending iterator over the set bits of a [`BitSet`].
pub struct BitSetIter<'a> {
    words: &'a [u64],
    word_idx: usize,
    current: u64,
}

impl Iterator for BitSetIter<'_> {
    type Item = u32;

    #[inline]
    fn next(&mut self) -> Option<u32> {
        while self.current == 0 {
            self.word_idx += 1;
            self.current = *self.words.get(self.word_idx)?;
        }
        let bit = self.current.trailing_zeros();
        self.current &= self.current - 1;
        Some((self.word_idx as u32) * 64 + bit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_contains_clear_across_word_boundaries() {
        let mut b = BitSet::new();
        for bit in [0u32, 1, 63, 64, 65, 127, 128, 1_000] {
            b.set(bit);
            assert!(b.contains(bit));
        }
        assert_eq!(b.count_ones(), 8);
        assert_eq!(
            b.iter_ones().collect::<Vec<_>>(),
            vec![0, 1, 63, 64, 65, 127, 128, 1_000]
        );
        b.clear(64);
        b.clear(999); // absent bit: no-op
        assert!(!b.contains(64));
        assert_eq!(b.count_ones(), 7);
        assert_eq!(b.iter_ones().count(), 7);
    }

    #[test]
    fn clear_all_and_union_intersect() {
        let mut a = BitSet::new();
        let mut b = BitSet::new();
        for bit in [1u32, 5, 70, 200] {
            a.set(bit);
        }
        for bit in [5u32, 6, 200, 300] {
            b.set(bit);
        }
        let mut u = a.clone();
        u.union_with(&b);
        assert_eq!(
            u.iter_ones().collect::<Vec<_>>(),
            vec![1, 5, 6, 70, 200, 300]
        );
        let mut i = a.clone();
        i.intersect_with(&b);
        assert_eq!(i.iter_ones().collect::<Vec<_>>(), vec![5, 200]);
        a.clear_all();
        assert_eq!(a.count_ones(), 0);
        assert_eq!(a.iter_ones().next(), None);
        assert!(a.is_empty());
    }

    #[test]
    fn iterating_empty_bitset_is_empty() {
        let b = BitSet::new();
        assert_eq!(b.iter_ones().next(), None);
        assert_eq!(b.count_ones(), 0);
    }
}
