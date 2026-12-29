//! `WorldDelta`: the rows that changed during one committed tick, encoded as section-kind +
//! bitset. The UI mirror applies it; nobody ever posts the world.

use dzygar_core::GameProfile;
use dzygar_world::BitSet;

pub const KIND_COUNTRIES: u16 = 1;
pub const KIND_STATES: u16 = 2;
pub const KIND_FRONTS: u16 = 3;
pub const KIND_EDGES: u16 = 4;

/// A malformed delta frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaError {
    Truncated,
    BadMagic,
    TooManySections,
    TrailingBytes,
}

impl DeltaError {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Truncated => "delta.truncated",
            Self::BadMagic => "delta.badMagic",
            Self::TooManySections => "delta.tooManySections",
            Self::TrailingBytes => "delta.trailingBytes",
        }
    }
}

impl core::fmt::Display for DeltaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for DeltaError {}

/// One entity family's changed-row bitmap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeltaSection {
    pub kind: u16,
    pub rows: BitSet,
}

/// Frame written for one committed tick. `rev_after` is the revision the UI may now request.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorldDelta {
    pub rev_before: u32,
    pub rev_after: u32,
    pub tick: u64,
    pub sections: Vec<DeltaSection>,
}

impl WorldDelta {
    /// Start a frame for the tick committing `rev_before → rev_before + 1`.
    pub fn for_tick(rev_before: u32, tick: u64) -> Self {
        Self {
            rev_before,
            rev_after: rev_before.saturating_add(1),
            tick,
            sections: Vec::new(),
        }
    }

    /// Attach one entity family's changed rows (copies the bitset).
    pub fn push_rows(&mut self, kind: u16, rows: &BitSet) {
        self.sections.push(DeltaSection {
            kind,
            rows: rows.clone(),
        });
    }

    /// Look up a section by kind.
    pub fn section(&self, kind: u16) -> Option<&BitSet> {
        self.sections
            .iter()
            .find(|s| s.kind == kind)
            .map(|s| &s.rows)
    }

    /// Total number of changed rows across all sections.
    pub fn changed_rows(&self) -> u32 {
        self.sections.iter().map(|s| s.rows.count_ones()).sum()
    }

    /// Binary encoding: profile magic, `rev_before` u32, `rev_after` u32, `tick` u64, section count u16,
    /// then per section: kind u16, logical bit length u32, word count u32, words u64 LE.
    pub fn encode(&self, profile: &GameProfile) -> Vec<u8> {
        let words: usize = self.sections.iter().map(|s| s.rows.words().len()).sum();
        let mut out = Vec::with_capacity(22 + self.sections.len() * 10 + words * 8);
        out.extend_from_slice(&profile.delta_magic);
        out.extend_from_slice(&self.rev_before.to_le_bytes());
        out.extend_from_slice(&self.rev_after.to_le_bytes());
        out.extend_from_slice(&self.tick.to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u16).to_le_bytes());
        for s in &self.sections {
            out.extend_from_slice(&s.kind.to_le_bytes());
            out.extend_from_slice(&s.rows.len().to_le_bytes());
            out.extend_from_slice(&(s.rows.words().len() as u32).to_le_bytes());
            for w in s.rows.words() {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        out
    }

    /// Decode a frame, rejecting bad magic, truncation and trailing garbage.
    pub fn decode(bytes: &[u8], profile: &GameProfile) -> Result<Self, DeltaError> {
        let mut pos = 0usize;
        let take = |pos: &mut usize, n: usize| -> Result<&[u8], DeltaError> {
            let end = pos.checked_add(n).ok_or(DeltaError::Truncated)?;
            let s = bytes.get(*pos..end).ok_or(DeltaError::Truncated)?;
            *pos = end;
            Ok(s)
        };
        if take(&mut pos, 4)? != profile.delta_magic {
            return Err(DeltaError::BadMagic);
        }
        let rev_before = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap());
        let rev_after = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap());
        let tick = u64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap());
        let count = u16::from_le_bytes(take(&mut pos, 2)?.try_into().unwrap()) as usize;
        if count > 64 {
            return Err(DeltaError::TooManySections);
        }
        let mut sections = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = u16::from_le_bytes(take(&mut pos, 2)?.try_into().unwrap());
            let len = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap());
            let word_count = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap()) as usize;
            if word_count.saturating_mul(8) > bytes.len().saturating_sub(pos) {
                return Err(DeltaError::Truncated);
            }
            let mut words = Vec::with_capacity(word_count);
            for _ in 0..word_count {
                words.push(u64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap()));
            }
            sections.push(DeltaSection {
                kind,
                rows: BitSet::from_words(words, len),
            });
        }
        if pos != bytes.len() {
            return Err(DeltaError::TrailingBytes);
        }
        Ok(Self {
            rev_before,
            rev_after,
            tick,
            sections,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dzygar_core::DZYGAR_DEMO_PROFILE;

    #[test]
    fn round_trips_with_changed_rows() {
        let mut countries = BitSet::new();
        countries.set(0);
        countries.set(5);
        countries.set(192);
        let mut edges = BitSet::new();
        edges.set(4_631);
        let mut d = WorldDelta::for_tick(10, 1_000);
        d.push_rows(KIND_COUNTRIES, &countries);
        d.push_rows(KIND_EDGES, &edges);
        assert_eq!(d.rev_after, 11);
        assert_eq!(d.changed_rows(), 4);
        assert_eq!(d.section(KIND_COUNTRIES), Some(&countries));

        let bytes = d.encode(&DZYGAR_DEMO_PROFILE);
        let back = WorldDelta::decode(&bytes, &DZYGAR_DEMO_PROFILE).unwrap();
        assert_eq!(back, d);
        assert_eq!(
            back.section(KIND_EDGES)
                .unwrap()
                .iter_ones()
                .collect::<Vec<_>>(),
            vec![4_631]
        );
        assert!(back.section(KIND_FRONTS).is_none());
    }

    #[test]
    fn rung_s_frame_stays_under_the_4kb_delta_budget() {
        let mut countries = BitSet::new();
        for i in 0..193 {
            countries.set(i);
        }
        let mut states = BitSet::new();
        for i in 0..1_268 {
            states.set(i);
        }
        let mut fronts = BitSet::new();
        for i in 0..96 {
            fronts.set(i);
        }
        let mut edges = BitSet::new();
        for i in 0..4_632u32 {
            if i % 28 == 0 {
                edges.set(i);
            }
        }
        let mut d = WorldDelta::for_tick(0, 0);
        d.push_rows(KIND_COUNTRIES, &countries);
        d.push_rows(KIND_STATES, &states);
        d.push_rows(KIND_FRONTS, &fronts);
        d.push_rows(KIND_EDGES, &edges);
        // Worst case for S: every edge byte present (4,632 bits = 73 words = 584 bytes) plus
        // 193+1,268+96 bits (24 words = 192 bytes) plus ~60 bytes of framing.
        assert!(
            d.encode(&DZYGAR_DEMO_PROFILE).len() <= 4 * 1024,
            "delta was {} bytes",
            d.encode(&DZYGAR_DEMO_PROFILE).len()
        );
        assert_eq!(
            WorldDelta::decode(&d.encode(&DZYGAR_DEMO_PROFILE), &DZYGAR_DEMO_PROFILE).unwrap(),
            d
        );
    }

    #[test]
    fn rejects_damaged_frames() {
        let mut d = WorldDelta::for_tick(0, 0);
        d.push_rows(KIND_FRONTS, &BitSet::new());
        let mut bytes = d.encode(&DZYGAR_DEMO_PROFILE);
        assert_eq!(
            WorldDelta::decode(&bytes[..bytes.len() - 1], &DZYGAR_DEMO_PROFILE),
            Err(DeltaError::Truncated)
        );
        bytes[0] ^= 0xFF;
        assert_eq!(
            WorldDelta::decode(&bytes, &DZYGAR_DEMO_PROFILE),
            Err(DeltaError::BadMagic)
        );
        let mut trailing = d.encode(&DZYGAR_DEMO_PROFILE);
        trailing.push(1);
        assert_eq!(
            WorldDelta::decode(&trailing, &DZYGAR_DEMO_PROFILE),
            Err(DeltaError::TrailingBytes)
        );
    }
}
