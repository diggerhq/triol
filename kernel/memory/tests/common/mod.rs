//! Host-only test doubles. None of these are part of the library.
#![allow(dead_code)]
use tirol_memory::*;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 32;
pub const LAYOUT: Layout = Layout {
    lo: PAGE,
    hi: 1 << 47,
};

#[derive(Default)]
pub struct Rec(pub Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

pub fn ram() -> Vec<u8> {
    vec![0xAA; FRAMES * PAGE as usize]
}

pub fn frames() -> FrameAllocator<FRAMES> {
    FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap()
}

/// Fails the `fail_at`-th allocation (0-based) with OutOfMemory.
pub struct FailingFrames<F> {
    pub inner: F,
    pub calls: usize,
    pub fail_at: usize,
}
impl<F: FrameSource> FrameSource for FailingFrames<F> {
    fn granule(&self) -> Granule {
        self.inner.granule()
    }
    fn alloc(&mut self, owner: Asid) -> Result<u64> {
        let n = self.calls;
        self.calls += 1;
        if n == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        self.inner.alloc(owner)
    }
    fn free(&mut self, owner: Asid, pa: u64) -> Result<()> {
        self.inner.free(owner, pa)
    }
    fn claim_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.claim_asid(a)
    }
    fn release_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.release_asid(a)
    }
}

/// Fails the `fail_at`-th zero-fill (0-based) with Range.
pub struct FailingZero<'a, M> {
    pub inner: &'a mut M,
    pub calls: usize,
    pub fail_at: usize,
}
impl<M: PhysMem> PhysMem for FailingZero<'_, M> {
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        let n = self.calls;
        self.calls += 1;
        if n == self.fail_at {
            return Err(Error::Range);
        }
        self.inner.zero(pa, len)
    }
    fn read(&self, pa: u64, b: &mut [u8]) -> Result<()> {
        self.inner.read(pa, b)
    }
    fn write(&mut self, pa: u64, d: &[u8]) -> Result<()> {
        self.inner.write(pa, d)
    }
}
