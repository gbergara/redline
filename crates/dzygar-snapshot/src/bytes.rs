//! Little-endian byte writer/reader shared by manifests and game snapshot bodies.

use crate::SnapshotError;

/// Append-only little-endian writer.
#[derive(Clone, Debug, Default)]
pub struct ByteWriter {
    buf: Vec<u8>,
}

impl ByteWriter {
    #[inline]
    pub const fn new() -> Self {
        Self { buf: Vec::new() }
    }

    #[inline]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    #[inline]
    pub fn into_vec(self) -> Vec<u8> {
        self.buf
    }

    #[inline]
    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    #[inline]
    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_raw(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// `u32` length prefix followed by the bytes.
    pub fn write_blob(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let len = u32::try_from(bytes.len()).map_err(|_| SnapshotError::BadLength)?;
        self.write_u32(len);
        self.write_raw(bytes);
        Ok(())
    }

    /// Write a slice of integers with a `u32` length prefix.
    pub fn write_u8_slice(&mut self, v: &[u8]) -> Result<(), SnapshotError> {
        self.write_blob(v)
    }

    pub fn write_u32_slice(&mut self, v: &[u32]) -> Result<(), SnapshotError> {
        let len = u32::try_from(v.len()).map_err(|_| SnapshotError::BadLength)?;
        self.write_u32(len);
        for x in v {
            self.write_u32(*x);
        }
        Ok(())
    }

    pub fn write_i32_slice(&mut self, v: &[i32]) -> Result<(), SnapshotError> {
        let len = u32::try_from(v.len()).map_err(|_| SnapshotError::BadLength)?;
        self.write_u32(len);
        for x in v {
            self.write_i32(*x);
        }
        Ok(())
    }

    pub fn write_i64_slice(&mut self, v: &[i64]) -> Result<(), SnapshotError> {
        let len = u32::try_from(v.len()).map_err(|_| SnapshotError::BadLength)?;
        self.write_u32(len);
        for x in v {
            self.write_i64(*x);
        }
        Ok(())
    }

    pub fn write_u64_slice(&mut self, v: &[u64]) -> Result<(), SnapshotError> {
        let len = u32::try_from(v.len()).map_err(|_| SnapshotError::BadLength)?;
        self.write_u32(len);
        for x in v {
            self.write_u64(*x);
        }
        Ok(())
    }
}

/// Bounds-checked little-endian reader.
pub struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    pub fn position(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    #[inline]
    pub fn read_raw(&mut self, n: usize) -> Result<&'a [u8], SnapshotError> {
        let end = self.pos.checked_add(n).ok_or(SnapshotError::BadLength)?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(SnapshotError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    pub fn read_u8(&mut self) -> Result<u8, SnapshotError> {
        Ok(self.read_raw(1)?[0])
    }

    pub fn read_u16(&mut self) -> Result<u16, SnapshotError> {
        let b = self.read_raw(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn read_u32(&mut self) -> Result<u32, SnapshotError> {
        let b = self.read_raw(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_u64(&mut self) -> Result<u64, SnapshotError> {
        let b = self.read_raw(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    pub fn read_i32(&mut self) -> Result<i32, SnapshotError> {
        Ok(self.read_u32()? as i32)
    }

    pub fn read_i64(&mut self) -> Result<i64, SnapshotError> {
        Ok(self.read_u64()? as i64)
    }

    pub fn read_blob(&mut self) -> Result<&'a [u8], SnapshotError> {
        let len = self.read_u32()? as usize;
        self.read_raw(len)
    }

    pub fn read_u32_vec(&mut self) -> Result<Vec<u32>, SnapshotError> {
        let len = self.read_u32()? as usize;
        if len.saturating_mul(4) > self.remaining() {
            return Err(SnapshotError::Truncated);
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_u32()?);
        }
        Ok(out)
    }

    pub fn read_i32_vec(&mut self) -> Result<Vec<i32>, SnapshotError> {
        let len = self.read_u32()? as usize;
        if len.saturating_mul(4) > self.remaining() {
            return Err(SnapshotError::Truncated);
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_i32()?);
        }
        Ok(out)
    }

    pub fn read_i64_vec(&mut self) -> Result<Vec<i64>, SnapshotError> {
        let len = self.read_u32()? as usize;
        if len.saturating_mul(8) > self.remaining() {
            return Err(SnapshotError::Truncated);
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_i64()?);
        }
        Ok(out)
    }

    pub fn read_u64_vec(&mut self) -> Result<Vec<u64>, SnapshotError> {
        let len = self.read_u32()? as usize;
        if len.saturating_mul(8) > self.remaining() {
            return Err(SnapshotError::Truncated);
        }
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_u64()?);
        }
        Ok(out)
    }

    pub fn expect_end(&self) -> Result<(), SnapshotError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(SnapshotError::Corrupt("trailing bytes"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_primitive() {
        let mut w = ByteWriter::new();
        w.write_u8(7);
        w.write_u16(0xBEEF);
        w.write_u32(0xDEAD_BEEF);
        w.write_u64(42);
        w.write_i32(-5);
        w.write_i64(-9_000_000_000);
        w.write_blob(b"redline").unwrap();
        w.write_u32_slice(&[1, 2, 3]).unwrap();

        let bytes = w.into_vec();
        let mut r = ByteReader::new(&bytes);
        assert_eq!(r.read_u8().unwrap(), 7);
        assert_eq!(r.read_u16().unwrap(), 0xBEEF);
        assert_eq!(r.read_u32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(r.read_u64().unwrap(), 42);
        assert_eq!(r.read_i32().unwrap(), -5);
        assert_eq!(r.read_i64().unwrap(), -9_000_000_000);
        assert_eq!(r.read_blob().unwrap(), b"redline");
        assert_eq!(r.read_u32_vec().unwrap(), vec![1, 2, 3]);
        r.expect_end().unwrap();
    }

    #[test]
    fn truncation_and_bad_lengths_are_errors() {
        let mut r = ByteReader::new(&[1, 2]);
        assert_eq!(r.read_u32(), Err(SnapshotError::Truncated));
        // A huge declared length must not allocate; it fails up front.
        let bytes = u32::MAX.to_le_bytes();
        let mut r = ByteReader::new(&bytes);
        assert_eq!(r.read_u32_vec(), Err(SnapshotError::Truncated));
    }
}
