//! Host-backed physical memory: a borrowed byte slice standing in for RAM at `base`.
use crate::{Error, PhysMem, Result};

pub struct SliceMemory<'a> {
    base: u64,
    bytes: &'a mut [u8],
}

impl<'a> SliceMemory<'a> {
    pub fn new(base: u64, bytes: &'a mut [u8]) -> Result<Self> {
        base.checked_add(bytes.len() as u64).ok_or(Error::Range)?;
        Ok(SliceMemory { base, bytes })
    }

    fn index(&self, pa: u64, len: usize) -> Result<core::ops::Range<usize>> {
        let off = pa.checked_sub(self.base).ok_or(Error::Range)?;
        let off = usize::try_from(off).map_err(|_| Error::Range)?;
        let end = off.checked_add(len).ok_or(Error::Range)?;
        if end > self.bytes.len() {
            return Err(Error::Range);
        }
        Ok(off..end)
    }
}

impl PhysMem for SliceMemory<'_> {
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        let len = usize::try_from(len).map_err(|_| Error::Range)?;
        let r = self.index(pa, len)?;
        self.bytes[r].fill(0);
        Ok(())
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        let r = self.index(pa, buf.len())?;
        buf.copy_from_slice(&self.bytes[r]);
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        let r = self.index(pa, data.len())?;
        self.bytes[r].copy_from_slice(data);
        Ok(())
    }
}
