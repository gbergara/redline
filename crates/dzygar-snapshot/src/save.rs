//! Snapshot save/restore: compress the raw snapshot bytes, split into fixed-size chunks, verify
//! every chunk and the whole raw snapshot with blake3, and carry it all in a manifest.
//!
//! Write order on disk/IndexedDB is chunks first, manifest last (DESIGN.md §7); the envelope
//! built here is host-agnostic — IndexedDB, OPFS, a `.redsave` file or a test buffer.

use dzygar_core::GameProfile;

use crate::SnapshotError;
use crate::bytes::{ByteReader, ByteWriter};
use crate::codec::{compress_snapshot, decompress_snapshot};
use crate::manifest::{ChunkRef, SNAPSHOT_SCHEMA, SaveManifest};

/// Default chunk size for stored saves (64 KiB of encoded snapshot per chunk; typical S-rung
/// snapshots fit in one chunk).
pub const CHUNK_SIZE: usize = 64 * 1024;

/// Caller-supplied metadata for a new snapshot. Build pins are part of the contract (D10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotMeta {
    pub save_id: [u8; 16],
    pub rule_version: u16,
    pub wasm_hash: [u8; 32],
    pub pack_hash: [u8; 32],
    pub seed: u64,
    pub tick: u64,
    pub rev: u32,
    pub scenario: u16,
    pub mode: u16,
    pub created_at: u64,
    pub updated_at: u64,
    pub parent_rev: Option<u32>,
}

impl SnapshotMeta {
    /// Minimal metadata for tests and the synthetic harness (zero wasm hash, save id from seed).
    pub fn synthetic(
        rule_version: u16,
        pack_hash: [u8; 32],
        seed: u64,
        tick: u64,
        rev: u32,
    ) -> Self {
        let mut key = Vec::with_capacity(20);
        key.extend_from_slice(&seed.to_le_bytes());
        key.extend_from_slice(&tick.to_le_bytes());
        key.extend_from_slice(&rev.to_le_bytes());
        let h = blake3::hash(&key);
        let mut save_id = [0u8; 16];
        save_id.copy_from_slice(&h.as_bytes()[..16]);
        Self {
            save_id,
            rule_version,
            wasm_hash: [0u8; 32],
            pack_hash,
            seed,
            tick,
            rev,
            scenario: 0,
            mode: 0,
            created_at: 0,
            updated_at: 0,
            parent_rev: None,
        }
    }
}

/// Compress and chunk a raw snapshot. Returns the manifest (to be written last) and the chunk
/// payloads in index order (to be written first). `zstd_level`: 0 = raw codec, <0 = default.
pub fn encode_snapshot(
    raw: &[u8],
    meta: &SnapshotMeta,
    zstd_level: i32,
) -> Result<(SaveManifest, Vec<Vec<u8>>), SnapshotError> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| SnapshotError::BadLength)?;
    let raw_hash = *blake3::hash(raw).as_bytes();
    let encoded = compress_snapshot(raw, zstd_level)?;
    let zstd_len = u32::try_from(encoded.len()).map_err(|_| SnapshotError::BadLength)?;

    let mut chunks = Vec::new();
    let mut refs = Vec::new();
    let mut offset: u64 = 0;
    for (index, part) in encoded.chunks(CHUNK_SIZE).enumerate() {
        let index = u32::try_from(index).map_err(|_| SnapshotError::BadLength)?;
        let len = u32::try_from(part.len()).map_err(|_| SnapshotError::BadLength)?;
        let hash = *blake3::hash(part).as_bytes();
        refs.push(ChunkRef {
            index,
            offset,
            len,
            blake3: hash,
        });
        chunks.push(part.to_vec());
        offset = offset
            .checked_add(len as u64)
            .ok_or(SnapshotError::BadLength)?;
    }
    if chunks.is_empty() {
        // Never produce a zero-chunk save: an empty snapshot still has the codec byte.
        unreachable!("compress_snapshot always returns at least one byte");
    }

    let manifest = SaveManifest {
        save_id: meta.save_id,
        schema: SNAPSHOT_SCHEMA,
        rule_version: meta.rule_version,
        wasm_hash: meta.wasm_hash,
        pack_hash: meta.pack_hash,
        seed: meta.seed,
        tick: meta.tick,
        rev: meta.rev,
        scenario: meta.scenario,
        mode: meta.mode,
        raw_len,
        zstd_len,
        blake3: raw_hash,
        chunks: refs.into_boxed_slice(),
        created_at: meta.created_at,
        updated_at: meta.updated_at,
        parent_rev: meta.parent_rev,
    };
    Ok((manifest, chunks))
}

/// Verify every chunk (count, order, length, blake3), reassemble, decompress and check the raw
/// snapshot against `raw_len` and `blake3`.
pub fn decode_snapshot(
    manifest: &SaveManifest,
    chunks: &[Vec<u8>],
) -> Result<Vec<u8>, SnapshotError> {
    if manifest.schema > SNAPSHOT_SCHEMA {
        return Err(SnapshotError::NewerSchema(manifest.schema));
    }
    if manifest.schema < SNAPSHOT_SCHEMA {
        return Err(SnapshotError::UnsupportedSchema(manifest.schema));
    }
    if chunks.len() != manifest.chunks.len() {
        return Err(SnapshotError::Mismatch("chunk count"));
    }
    let mut encoded = Vec::with_capacity(manifest.zstd_len as usize);
    for (i, (cref, data)) in manifest.chunks.iter().zip(chunks.iter()).enumerate() {
        if cref.index as usize != i {
            return Err(SnapshotError::Corrupt("chunk index"));
        }
        if cref.len as usize != data.len() {
            return Err(SnapshotError::Mismatch("chunk length"));
        }
        if *blake3::hash(data).as_bytes() != cref.blake3 {
            return Err(SnapshotError::ChecksumMismatch);
        }
        encoded.extend_from_slice(data);
    }
    if encoded.len() != manifest.zstd_len as usize {
        return Err(SnapshotError::Mismatch("zstd_len"));
    }
    let raw = decompress_snapshot(&encoded, manifest.raw_len as usize)?;
    if raw.len() != manifest.raw_len as usize {
        return Err(SnapshotError::Mismatch("raw_len"));
    }
    if blake3::hash(&raw).as_bytes() != &manifest.blake3 {
        return Err(SnapshotError::ChecksumMismatch);
    }
    Ok(raw)
}

/// Encode a single-file bundle: magic + manifest length + manifest bytes + chunk count + chunks.
pub fn encode_bundle(
    manifest: &SaveManifest,
    chunks: &[Vec<u8>],
    profile: &GameProfile,
) -> Result<Vec<u8>, SnapshotError> {
    let manifest_bytes = manifest.encode(profile);
    let mut w = ByteWriter::with_capacity(
        16 + manifest_bytes.len() + chunks.iter().map(Vec::len).sum::<usize>(),
    );
    w.write_raw(&profile.bundle_magic);
    w.write_blob(&manifest_bytes)?;
    let count = u32::try_from(chunks.len()).map_err(|_| SnapshotError::BadLength)?;
    w.write_u32(count);
    for chunk in chunks {
        w.write_blob(chunk)?;
    }
    Ok(w.into_vec())
}

/// Decode a single-file bundle produced by [`encode_bundle`].
pub fn decode_bundle(
    bytes: &[u8],
    profile: &GameProfile,
) -> Result<(SaveManifest, Vec<Vec<u8>>), SnapshotError> {
    let mut r = ByteReader::new(bytes);
    if r.read_raw(4)? != profile.bundle_magic {
        return Err(SnapshotError::BadMagic);
    }
    let manifest_bytes = r.read_blob()?;
    let manifest = SaveManifest::decode(manifest_bytes, profile)?;
    let count = r.read_u32()? as usize;
    if count != manifest.chunks.len() {
        return Err(SnapshotError::Mismatch("chunk count"));
    }
    if count.saturating_mul(4) > r.remaining() {
        return Err(SnapshotError::Truncated);
    }
    let mut chunks = Vec::with_capacity(count);
    for _ in 0..count {
        chunks.push(r.read_blob()?.to_vec());
    }
    r.expect_end()?;
    Ok((manifest, chunks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dzygar_core::DZYGAR_DEMO_PROFILE;

    fn meta() -> SnapshotMeta {
        SnapshotMeta::synthetic(1, [9; 32], 42, 1_000, 999)
    }

    fn sample_raw(len: usize) -> Vec<u8> {
        // Weakly compressible + repetitive so zstd and raw paths differ in size.
        (0..len).map(|i| ((i / 7) % 13) as u8).collect()
    }

    #[test]
    fn raw_snapshot_round_trips_with_integrity_checks() {
        let raw = sample_raw(10_000);
        let (manifest, chunks) = encode_snapshot(&raw, &meta(), 0).unwrap();
        assert_eq!(manifest.raw_len, raw.len() as u32);
        assert_eq!(manifest.blake3, *blake3::hash(&raw).as_bytes());
        assert!(!manifest.chunks.is_empty());
        assert_eq!(decode_snapshot(&manifest, &chunks).unwrap(), raw);
    }

    #[test]
    fn multi_chunk_save_round_trips_and_detects_corruption() {
        let raw = sample_raw(CHUNK_SIZE * 2 + 123);
        let (manifest, chunks) = encode_snapshot(&raw, &meta(), 0).unwrap();
        assert_eq!(chunks.len(), 3);
        assert_eq!(manifest.chunks[1].offset, CHUNK_SIZE as u64);
        assert_eq!(decode_snapshot(&manifest, &chunks).unwrap(), raw);

        // Flip one byte in a chunk → checksum mismatch.
        let mut bad = chunks.clone();
        bad[1][10] ^= 0x55;
        assert_eq!(
            decode_snapshot(&manifest, &bad),
            Err(SnapshotError::ChecksumMismatch)
        );
        // Drop a chunk → count mismatch, never a panic.
        assert_eq!(
            decode_snapshot(&manifest, &chunks[..2]),
            Err(SnapshotError::Mismatch("chunk count"))
        );
        // Manifest raw hash mismatch.
        let mut bad_manifest = manifest.clone();
        bad_manifest.blake3[0] ^= 1;
        assert_eq!(
            decode_snapshot(&bad_manifest, &chunks),
            Err(SnapshotError::ChecksumMismatch)
        );
    }

    #[test]
    fn bundle_round_trips_and_rejects_damage() {
        let raw = sample_raw(5_000);
        let (manifest, chunks) = encode_snapshot(&raw, &meta(), 0).unwrap();
        let bundle = encode_bundle(&manifest, &chunks, &DZYGAR_DEMO_PROFILE).unwrap();
        let (m2, c2) = decode_bundle(&bundle, &DZYGAR_DEMO_PROFILE).unwrap();
        assert_eq!(m2, manifest);
        assert_eq!(c2, chunks);
        assert_eq!(decode_snapshot(&m2, &c2).unwrap(), raw);

        let mut bad = bundle.clone();
        bad[0] ^= 0xFF;
        assert_eq!(
            decode_bundle(&bad, &DZYGAR_DEMO_PROFILE).err(),
            Some(SnapshotError::BadMagic)
        );
        assert_eq!(
            decode_bundle(&bundle[..bundle.len() - 1], &DZYGAR_DEMO_PROFILE).err(),
            Some(SnapshotError::Truncated)
        );
        let mut trailing = bundle.clone();
        trailing.push(0);
        assert_eq!(
            decode_bundle(&trailing, &DZYGAR_DEMO_PROFILE).err(),
            Some(SnapshotError::Corrupt("trailing bytes"))
        );
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn zstd_snapshot_is_smaller_than_raw() {
        let raw = sample_raw(200_000);
        let (m_raw, _) = encode_snapshot(&raw, &meta(), 0).unwrap();
        let (m_zstd, chunks) = encode_snapshot(&raw, &meta(), 6).unwrap();
        assert!(
            m_zstd.zstd_len < m_raw.zstd_len,
            "zstd {} vs raw {}",
            m_zstd.zstd_len,
            m_raw.zstd_len
        );
        assert_eq!(decode_snapshot(&m_zstd, &chunks).unwrap(), raw);
    }

    #[test]
    fn empty_snapshot_is_still_valid() {
        let raw: Vec<u8> = Vec::new();
        let (manifest, chunks) = encode_snapshot(&raw, &meta(), 0).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(decode_snapshot(&manifest, &chunks).unwrap(), raw);
    }
}
