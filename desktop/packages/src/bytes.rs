//! Checked big- and little-endian field reads. Input bytes are never cast to structs.
use crate::{Error, Result};

/// `buf[off..off + n]`, or `Size(what)` if it does not fit.
pub fn field<'a>(buf: &'a [u8], off: usize, n: usize, what: &'static str) -> Result<&'a [u8]> {
    let end = off.checked_add(n).ok_or(Error::Size(what))?;
    buf.get(off..end).ok_or(Error::Size(what))
}

pub fn be16(buf: &[u8], off: usize) -> Result<u16> {
    let b = field(buf, off, 2, "field")?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

pub fn be32(buf: &[u8], off: usize) -> Result<u32> {
    let b = field(buf, off, 4, "field")?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn be64(buf: &[u8], off: usize) -> Result<u64> {
    Ok((u64::from(be32(buf, off)?) << 32) | u64::from(be32(buf, off + 4)?))
}

pub fn le32(buf: &[u8], off: usize) -> Result<u32> {
    let b = field(buf, off, 4, "field")?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Read access to a byte source (a disk image in memory, a partition inside it).
pub trait Source {
    fn len(&self) -> u64;
    /// Fill `buf` from `off`. Fails with `Size` if the range leaves the source.
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<()>;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Source for [u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        let off = usize::try_from(off).map_err(|_| Error::Size("read"))?;
        buf.copy_from_slice(field(self, off, buf.len(), "read")?);
        Ok(())
    }
}

/// IEEE CRC-32 (reflected, polynomial 0xEDB88320), the UDIF checksum type 2.
#[derive(Clone, Copy)]
pub struct Crc32(u32);

impl Crc32 {
    pub const fn new() -> Self {
        Crc32(0xffff_ffff)
    }
    pub fn update(&mut self, data: &[u8]) {
        let mut c = self.0;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0xedb8_8320
                } else {
                    c >> 1
                };
            }
        }
        self.0 = c;
    }
    pub fn finish(self) -> u32 {
        !self.0
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crc32_check_value() {
        let mut c = Crc32::new();
        c.update(b"123456789");
        assert_eq!(c.finish(), 0xcbf4_3926);
    }
}
