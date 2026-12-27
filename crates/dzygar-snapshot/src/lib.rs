//! Дзиґар snapshot format: little-endian byte helpers, chunked saves with a manifest, blake3
//! verification, optional Zstd compression and migration hooks (paper §05, DESIGN.md §7).
//!
//! The kernel owns the envelope — bytes, chunks, hashes, manifest fields, codecs. Games implement
//! the snapshot body on top of [`ByteWriter`] / [`ByteReader`] and plug it into their RuleSet.
#![forbid(unsafe_code)]

pub mod bytes;
pub mod codec;
pub mod manifest;
pub mod save;

pub use bytes::{ByteReader, ByteWriter};
pub use codec::{CODEC_RAW, CODEC_ZSTD, compress_snapshot, decompress_snapshot};
pub use manifest::{ChunkRef, MANIFEST_MAGIC, SNAPSHOT_SCHEMA, SaveManifest};
pub use save::{
    BUNDLE_MAGIC, CHUNK_SIZE, SnapshotMeta, decode_bundle, decode_snapshot, encode_bundle,
    encode_snapshot,
};

use core::fmt;

/// Language-neutral snapshot/save errors. The UI formats these keys at its own boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// Ran past the end of the byte stream.
    Truncated,
    /// Magic bytes did not match the expected container.
    BadMagic,
    /// A length field exceeded the remaining bytes or `u32`/`usize` limits.
    BadLength,
    /// The codec byte is unknown or the codec is not compiled into this build.
    UnsupportedCodec(u8),
    /// The compressor/decompressor rejected the payload.
    Compression(&'static str),
    /// A chunk or the raw snapshot failed blake3 verification.
    ChecksumMismatch,
    /// The save was written by a newer schema than this build understands.
    NewerSchema(u16),
    /// The save uses an older schema with no registered migration path.
    UnsupportedSchema(u16),
    /// A manifest field disagreed with the chunks or the caller's build.
    Mismatch(&'static str),
    /// The snapshot body itself was malformed.
    Corrupt(&'static str),
}

impl SnapshotError {
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Truncated => "snapshot.truncated",
            Self::BadMagic => "snapshot.badMagic",
            Self::BadLength => "snapshot.badLength",
            Self::UnsupportedCodec(_) => "snapshot.unsupportedCodec",
            Self::Compression(_) => "snapshot.compression",
            Self::ChecksumMismatch => "snapshot.checksumMismatch",
            Self::NewerSchema(_) => "snapshot.newerSchema",
            Self::UnsupportedSchema(_) => "snapshot.unsupportedSchema",
            Self::Mismatch(_) => "snapshot.mismatch",
            Self::Corrupt(_) => "snapshot.corrupt",
        }
    }
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCodec(c) => write!(f, "{}: codec {c}", self.key()),
            Self::NewerSchema(s) => write!(f, "{}: schema {s}", self.key()),
            Self::UnsupportedSchema(s) => write!(f, "{}: schema {s}", self.key()),
            Self::Mismatch(what) => write!(f, "{}: {what}", self.key()),
            Self::Compression(what) => write!(f, "{}: {what}", self.key()),
            Self::Corrupt(what) => write!(f, "{}: {what}", self.key()),
            other => f.write_str(other.key()),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl From<SnapshotError> for String {
    fn from(e: SnapshotError) -> Self {
        e.to_string()
    }
}
