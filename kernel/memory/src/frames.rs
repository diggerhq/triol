//! Bounded frame allocator with per-frame ownership and reserved spans.
use crate::{Asid, Error, FrameSource, Granule, Result, MAX_ASID};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Free,
    Reserved,
    Owned(Asid),
}

/// Manages up to `N` frames of one contiguous RAM range. Lowest free frame first, so runs are deterministic.
pub struct FrameAllocator<const N: usize> {
    granule: Granule,
    base: u64,
    count: usize,
    slots: [Slot; N],
    asids: [u64; 4],
}

impl<const N: usize> FrameAllocator<N> {
    /// `reserved` spans are half-open `(base, len)`; parts outside RAM (device ranges) are ignored.
    pub fn new(granule: Granule, base: u64, len: u64, reserved: &[(u64, u64)]) -> Result<Self> {
        granule.span(base, len)?;
        let count = usize::try_from(len >> granule.shift()).map_err(|_| Error::Unsupported)?;
        if count > N {
            return Err(Error::Unsupported);
        }
        let mut a = FrameAllocator {
            granule,
            base,
            count,
            slots: [Slot::Free; N],
            asids: [1, 0, 0, 0], // ASID 0 is the kernel
        };
        for &(b, l) in reserved {
            a.reserve(b, l)?;
        }
        Ok(a)
    }

    /// Exclude `[base, base+len)`, rounded outward to whole frames, from allocation.
    /// Fails with [`Error::Protection`] if a frame in it is owned; nothing changes then.
    pub fn reserve(&mut self, base: u64, len: u64) -> Result<()> {
        if len == 0 {
            return Err(Error::Range);
        }
        let end = base.checked_add(len).ok_or(Error::Range)?;
        let start = self.granule.align_down(base);
        let end = self.granule.align_up(end)?;
        let ram_end = self.base + ((self.count as u64) << self.granule.shift());
        let (start, end) = (start.max(self.base), end.min(ram_end));
        if start >= end {
            return Ok(());
        }
        let (i, j) = (self.index(start)?, self.index(end - 1)? + 1);
        if self.slots[i..j].iter().any(|s| matches!(s, Slot::Owned(_))) {
            return Err(Error::Protection);
        }
        self.slots[i..j].fill(Slot::Reserved);
        Ok(())
    }

    fn index(&self, pa: u64) -> Result<usize> {
        let off = pa.checked_sub(self.base).ok_or(Error::Range)?;
        let i = usize::try_from(off >> self.granule.shift()).map_err(|_| Error::Range)?;
        if i >= self.count {
            return Err(Error::Range);
        }
        Ok(i)
    }

    pub fn free_frames(&self) -> usize {
        self.slots[..self.count]
            .iter()
            .filter(|s| **s == Slot::Free)
            .count()
    }
    pub fn reserved_frames(&self) -> usize {
        self.slots[..self.count]
            .iter()
            .filter(|s| **s == Slot::Reserved)
            .count()
    }
    /// Frames owned by any address space.
    pub fn live_frames(&self) -> usize {
        self.slots[..self.count]
            .iter()
            .filter(|s| matches!(s, Slot::Owned(_)))
            .count()
    }
    pub fn owned_by(&self, asid: Asid) -> usize {
        self.slots[..self.count]
            .iter()
            .filter(|s| **s == Slot::Owned(asid))
            .count()
    }
    pub fn owner(&self, pa: u64) -> Option<Asid> {
        if !self.granule.is_aligned(pa) {
            return None;
        }
        match self.slots[self.index(pa).ok()?] {
            Slot::Owned(a) => Some(a),
            _ => None,
        }
    }
    /// Live ASIDs other than the kernel.
    pub fn live_asids(&self) -> u32 {
        self.asids.iter().map(|w| w.count_ones()).sum::<u32>() - 1
    }
}

impl<const N: usize> FrameSource for FrameAllocator<N> {
    fn granule(&self) -> Granule {
        self.granule
    }
    fn alloc(&mut self, owner: Asid) -> Result<u64> {
        if owner == 0 || owner > MAX_ASID {
            return Err(Error::Protection);
        }
        let i = self.slots[..self.count]
            .iter()
            .position(|s| *s == Slot::Free)
            .ok_or(Error::OutOfMemory)?;
        self.slots[i] = Slot::Owned(owner);
        Ok(self.base + ((i as u64) << self.granule.shift()))
    }
    fn free(&mut self, owner: Asid, pa: u64) -> Result<()> {
        if !self.granule.is_aligned(pa) {
            return Err(Error::Range);
        }
        let i = self.index(pa)?;
        if self.slots[i] != Slot::Owned(owner) {
            return Err(Error::Protection);
        }
        self.slots[i] = Slot::Free;
        Ok(())
    }
    fn claim_asid(&mut self, asid: Asid) -> Result<()> {
        if asid == 0 || asid > MAX_ASID {
            return Err(Error::Range);
        }
        let (w, b) = (usize::from(asid / 64), asid % 64);
        if self.asids[w] & (1 << b) != 0 {
            return Err(Error::Protection);
        }
        self.asids[w] |= 1 << b;
        Ok(())
    }
    fn release_asid(&mut self, asid: Asid) -> Result<()> {
        if asid == 0 || asid > MAX_ASID {
            return Err(Error::Range);
        }
        let (w, b) = (usize::from(asid / 64), asid % 64);
        if self.asids[w] & (1 << b) == 0 || self.owned_by(asid) != 0 {
            return Err(Error::Protection);
        }
        self.asids[w] &= !(1 << b);
        Ok(())
    }
}
