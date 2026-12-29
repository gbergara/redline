//! What a save is: the manifest records schema, rule_version, pack/wasm hashes, seeds, counters,
//! compression sizes, the raw blake3 and one `ChunkRef` per chunk ([`crate::CHUNK_SIZE`]).

use dzygar_core::GameProfile;

use crate::SnapshotError;
use crate::bytes::{ByteReader, ByteWriter};

/// Snapshot layout version stored in every save. Bump with a migration when the layout changes.
pub const SNAPSHOT_SCHEMA: u16 = 1;

/// Reference to one stored chunk: its index, byte offset inside the encoded snapshot blob,
/// length and blake3 hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkRef {
    pub index: u32,
    pub offset: u64,
    pub len: u32,
    pub blake3: [u8; 32],
}

/// Everything needed to decide whether a save may be loaded and how its chunks are laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveManifest {
    pub save_id: [u8; 16],
    /// Snapshot layout version (see [`SNAPSHOT_SCHEMA`]).
    pub schema: u16,
    /// Gameplay-rule semantics version.
    pub rule_version: u16,
    /// The exact build that produced the save (blake3 / build hash).
    pub wasm_hash: [u8; 32],
    /// Content packs in use.
    pub pack_hash: [u8; 32],
    pub seed: u64,
    pub tick: u64,
    pub rev: u32,
    pub scenario: u16,
    pub mode: u16,
    pub raw_len: u32,
    pub zstd_len: u32,
    /// blake3 over the raw (uncompressed) snapshot bytes.
    pub blake3: [u8; 32],
    pub chunks: Box<[ChunkRef]>,
    pub created_at: u64,
    pub updated_at: u64,
    /// Rollback chain: previous revision kept until the next commit (DESIGN.md §7).
    pub parent_rev: Option<u32>,
}

impl SaveManifest {
    /// Binary encoding (little-endian, magic-prefixed with the game profile's manifest marker).
    pub fn encode(&self, profile: &GameProfile) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(256 + self.chunks.len() * 60);
        w.write_raw(&profile.manifest_magic);
        w.write_u16(self.schema);
        w.write_u16(self.rule_version);
        w.write_raw(&self.wasm_hash);
        w.write_raw(&self.pack_hash);
        w.write_u64(self.seed);
        w.write_u64(self.tick);
        w.write_u32(self.rev);
        w.write_u16(self.scenario);
        w.write_u16(self.mode);
        w.write_u32(self.raw_len);
        w.write_u32(self.zstd_len);
        w.write_raw(&self.blake3);
        w.write_u32(self.chunks.len() as u32);
        for c in &self.chunks {
            w.write_u32(c.index);
            w.write_u64(c.offset);
            w.write_u32(c.len);
            w.write_raw(&c.blake3);
        }
        w.write_u64(self.created_at);
        w.write_u64(self.updated_at);
        match self.parent_rev {
            Some(rev) => {
                w.write_u8(1);
                w.write_u32(rev);
            }
            None => w.write_u8(0),
        }
        w.write_raw(&self.save_id);
        w.into_vec()
    }

    /// Decode a manifest, rejecting bad magic, truncation and trailing bytes.
    pub fn decode(bytes: &[u8], profile: &GameProfile) -> Result<Self, SnapshotError> {
        let mut r = ByteReader::new(bytes);
        if r.read_raw(4)? != profile.manifest_magic {
            return Err(SnapshotError::BadMagic);
        }
        let schema = r.read_u16()?;
        if schema > SNAPSHOT_SCHEMA {
            return Err(SnapshotError::NewerSchema(schema));
        }
        let rule_version = r.read_u16()?;
        let wasm_hash = read_hash(&mut r)?;
        let pack_hash = read_hash(&mut r)?;
        let seed = r.read_u64()?;
        let tick = r.read_u64()?;
        let rev = r.read_u32()?;
        let scenario = r.read_u16()?;
        let mode = r.read_u16()?;
        let raw_len = r.read_u32()?;
        let zstd_len = r.read_u32()?;
        let blake3 = read_hash(&mut r)?;
        let chunk_count = r.read_u32()? as usize;
        if chunk_count.saturating_mul(48) > r.remaining() {
            return Err(SnapshotError::Truncated);
        }
        let mut chunks = Vec::with_capacity(chunk_count);
        for _ in 0..chunk_count {
            chunks.push(ChunkRef {
                index: r.read_u32()?,
                offset: r.read_u64()?,
                len: r.read_u32()?,
                blake3: read_hash(&mut r)?,
            });
        }
        let created_at = r.read_u64()?;
        let updated_at = r.read_u64()?;
        let parent_rev = match r.read_u8()? {
            0 => None,
            1 => Some(r.read_u32()?),
            _ => return Err(SnapshotError::Corrupt("parent_rev flag")),
        };
        let save_id = read_hash16(&mut r)?;
        r.expect_end()?;
        Ok(Self {
            save_id,
            schema,
            rule_version,
            wasm_hash,
            pack_hash,
            seed,
            tick,
            rev,
            scenario,
            mode,
            raw_len,
            zstd_len,
            blake3,
            chunks: chunks.into_boxed_slice(),
            created_at,
            updated_at,
            parent_rev,
        })
    }

    /// Check the fields a build must agree with before restoring (D10: the exact binary, packs
    /// and rules must match; a different build refuses silent replay).
    pub fn check_compatible(
        &self,
        schema: u16,
        rule_version: u16,
        pack_hash: &[u8; 32],
        wasm_hash: Option<&[u8; 32]>,
    ) -> Result<(), SnapshotError> {
        if self.schema > schema {
            return Err(SnapshotError::NewerSchema(self.schema));
        }
        if self.schema < schema {
            return Err(SnapshotError::UnsupportedSchema(self.schema));
        }
        if self.rule_version != rule_version {
            return Err(SnapshotError::Mismatch("rule_version"));
        }
        if &self.pack_hash != pack_hash {
            return Err(SnapshotError::Mismatch("pack_hash"));
        }
        if let Some(wasm) = wasm_hash {
            if &self.wasm_hash != wasm {
                return Err(SnapshotError::Mismatch("wasm_hash"));
            }
        }
        Ok(())
    }
}

fn read_hash(r: &mut ByteReader<'_>) -> Result<[u8; 32], SnapshotError> {
    let b = r.read_raw(32)?;
    let mut out = [0u8; 32];
    out.copy_from_slice(b);
    Ok(out)
}

fn read_hash16(r: &mut ByteReader<'_>) -> Result<[u8; 16], SnapshotError> {
    let b = r.read_raw(16)?;
    let mut out = [0u8; 16];
    out.copy_from_slice(b);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dzygar_core::DZYGAR_DEMO_PROFILE;

    fn sample() -> SaveManifest {
        SaveManifest {
            save_id: [1; 16],
            schema: SNAPSHOT_SCHEMA,
            rule_version: 1,
            wasm_hash: [2; 32],
            pack_hash: [3; 32],
            seed: 42,
            tick: 7_300,
            rev: 7_300,
            scenario: 1,
            mode: 2,
            raw_len: 1234,
            zstd_len: 567,
            blake3: [4; 32],
            chunks: vec![
                ChunkRef {
                    index: 0,
                    offset: 0,
                    len: 567,
                    blake3: [5; 32],
                },
                ChunkRef {
                    index: 1,
                    offset: 567,
                    len: 0,
                    blake3: [6; 32],
                },
            ]
            .into_boxed_slice(),
            created_at: 100,
            updated_at: 200,
            parent_rev: Some(9),
        }
    }

    #[test]
    fn manifest_round_trips_and_rejects_bad_input() {
        let m = sample();
        let bytes = m.encode(&DZYGAR_DEMO_PROFILE);
        assert_eq!(
            SaveManifest::decode(&bytes, &DZYGAR_DEMO_PROFILE).unwrap(),
            m
        );
        let mut no_parent = m.clone();
        no_parent.parent_rev = None;
        let bytes = no_parent.encode(&DZYGAR_DEMO_PROFILE);
        assert_eq!(
            SaveManifest::decode(&bytes, &DZYGAR_DEMO_PROFILE).unwrap(),
            no_parent
        );

        let mut bad_magic = m.encode(&DZYGAR_DEMO_PROFILE);
        bad_magic[0] ^= 0xFF;
        assert_eq!(
            SaveManifest::decode(&bad_magic, &DZYGAR_DEMO_PROFILE),
            Err(SnapshotError::BadMagic)
        );
        assert_eq!(
            SaveManifest::decode(&bytes[..bytes.len() - 1], &DZYGAR_DEMO_PROFILE),
            Err(SnapshotError::Truncated)
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            SaveManifest::decode(&trailing, &DZYGAR_DEMO_PROFILE),
            Err(SnapshotError::Corrupt("trailing bytes"))
        );
        let mut newer = m.clone();
        newer.schema = SNAPSHOT_SCHEMA + 1;
        assert_eq!(
            SaveManifest::decode(&newer.encode(&DZYGAR_DEMO_PROFILE), &DZYGAR_DEMO_PROFILE),
            Err(SnapshotError::NewerSchema(SNAPSHOT_SCHEMA + 1))
        );
    }

    #[test]
    fn compatibility_checks_build_pin() {
        let m = sample();
        assert!(
            m.check_compatible(SNAPSHOT_SCHEMA, 1, &[3; 32], Some(&[2; 32]))
                .is_ok()
        );
        assert_eq!(
            m.check_compatible(SNAPSHOT_SCHEMA, 2, &[3; 32], None),
            Err(SnapshotError::Mismatch("rule_version"))
        );
        assert_eq!(
            m.check_compatible(SNAPSHOT_SCHEMA, 1, &[9; 32], None),
            Err(SnapshotError::Mismatch("pack_hash"))
        );
        assert_eq!(
            m.check_compatible(SNAPSHOT_SCHEMA, 1, &[3; 32], Some(&[8; 32])),
            Err(SnapshotError::Mismatch("wasm_hash"))
        );
    }
}
