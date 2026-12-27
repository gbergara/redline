//! Snapshot compression envelope: one codec byte followed by the payload.
//!
//! Codec 0 (raw) is always available, including wasm32 builds without an LLVM toolchain.
//! Codec 1 (Zstd) is compiled in with the `zstd` feature (native/CI).

use crate::SnapshotError;

pub const CODEC_RAW: u8 = 0;
pub const CODEC_ZSTD: u8 = 1;

/// Compress `raw` and prefix the codec byte. Negative `zstd_level` means the zstd default (3).
/// Without the `zstd` feature this always stores raw.
pub fn compress_snapshot(raw: &[u8], zstd_level: i32) -> Result<Vec<u8>, SnapshotError> {
    #[cfg(feature = "zstd")]
    {
        if zstd_level != 0 {
            let level = if zstd_level < 0 { 3 } else { zstd_level };
            let body = zstd::bulk::compress(raw, level)
                .map_err(|_| SnapshotError::Compression("zstd encode"))?;
            let mut out = Vec::with_capacity(body.len() + 1);
            out.push(CODEC_ZSTD);
            out.extend_from_slice(&body);
            return Ok(out);
        }
    }
    let _ = zstd_level;
    let mut out = Vec::with_capacity(raw.len() + 1);
    out.push(CODEC_RAW);
    out.extend_from_slice(raw);
    Ok(out)
}

/// Decompress a snapshot envelope produced by [`compress_snapshot`] (or by a newer native build
/// when this build has the `zstd` feature).
pub fn decompress_snapshot(
    encoded: &[u8],
    expected_raw_len: usize,
) -> Result<Vec<u8>, SnapshotError> {
    let (&codec, body) = encoded.split_first().ok_or(SnapshotError::Truncated)?;
    match codec {
        CODEC_RAW => {
            if body.len() != expected_raw_len {
                return Err(SnapshotError::Mismatch("raw length"));
            }
            Ok(body.to_vec())
        }
        CODEC_ZSTD => decompress_zstd(body, expected_raw_len),
        other => Err(SnapshotError::UnsupportedCodec(other)),
    }
}

#[cfg(feature = "zstd")]
fn decompress_zstd(body: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, SnapshotError> {
    let raw = zstd::bulk::decompress(body, expected_raw_len)
        .map_err(|_| SnapshotError::Compression("zstd decode"))?;
    if raw.len() != expected_raw_len {
        return Err(SnapshotError::Mismatch("zstd raw length"));
    }
    Ok(raw)
}

#[cfg(not(feature = "zstd"))]
fn decompress_zstd(_body: &[u8], _expected_raw_len: usize) -> Result<Vec<u8>, SnapshotError> {
    Err(SnapshotError::UnsupportedCodec(CODEC_ZSTD))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_codec_round_trips_without_zstd() {
        let raw: Vec<u8> = (0..2000u32).map(|i| (i % 251) as u8).collect();
        let enc = compress_snapshot(&raw, 0).unwrap();
        assert_eq!(enc[0], CODEC_RAW);
        assert_eq!(decompress_snapshot(&enc, raw.len()).unwrap(), raw);
        assert_eq!(
            decompress_snapshot(&enc, raw.len() + 1),
            Err(SnapshotError::Mismatch("raw length"))
        );
        let empty: &[u8] = &[];
        assert_eq!(decompress_snapshot(empty, 0), Err(SnapshotError::Truncated));
        assert_eq!(
            decompress_snapshot(&[9, 1, 2], 0),
            Err(SnapshotError::UnsupportedCodec(9))
        );
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn zstd_codec_round_trips_and_compresses_repetitive_data() {
        let raw: Vec<u8> = std::iter::repeat_n(7u8, 4000).collect();
        let enc = compress_snapshot(&raw, 3).unwrap();
        assert_eq!(enc[0], CODEC_ZSTD);
        assert!(
            enc.len() < raw.len() / 4,
            "zstd should shrink repetitive data: {} vs {}",
            enc.len(),
            raw.len()
        );
        assert_eq!(decompress_snapshot(&enc, raw.len()).unwrap(), raw);
    }
}
