//! A06: bounded, allocation-free model of user memory ownership.
//!
//! Frames come from a [`FrameSource`], bytes are reached through a [`PhysMem`] adapter,
//! and every change visible to translation hardware is reported, in order, to an
//! [`HwSink`]. The crate never touches real page tables itself.
#![no_std]
#![forbid(unsafe_code)]

mod frames;
mod phys;
mod space;

pub use frames::FrameAllocator;
pub use phys::SliceMemory;
pub use space::{Access, AddressSpace, Layout, Probe};

/// Errors distinguished by the v0 A06 contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Address outside the allowed span, unaligned, overflowing, unmapped, a guard page, or overlapping.
    Range,
    /// Permission check failed, W+X requested, above the maximum protection, or an ownership violation.
    Protection,
    /// No free frame, or a fixed-capacity table is full.
    OutOfMemory,
    /// The configuration or request is valid but not supported by this model.
    Unsupported,
}

pub type Result<T> = core::result::Result<T, Error>;

/// Translation granule. Tirol's first profile uses 16 KiB; 4 KiB and 64 KiB are distinct profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Granule {
    shift: u32,
}

impl Granule {
    pub const K16: Granule = Granule { shift: 14 };

    pub fn new(shift: u32) -> Result<Granule> {
        match shift {
            12 | 14 | 16 => Ok(Granule { shift }),
            _ => Err(Error::Unsupported),
        }
    }
    pub fn shift(self) -> u32 {
        self.shift
    }
    pub fn size(self) -> u64 {
        1u64 << self.shift
    }
    pub fn is_aligned(self, x: u64) -> bool {
        x & (self.size() - 1) == 0
    }
    pub fn align_down(self, x: u64) -> u64 {
        x & !(self.size() - 1)
    }
    /// Round up, reporting overflow instead of wrapping.
    pub fn align_up(self, x: u64) -> Result<u64> {
        x.checked_add(self.size() - 1)
            .map(|y| self.align_down(y))
            .ok_or(Error::Range)
    }
    /// Check that `[base, base+len)` is a non-empty, page-aligned, non-wrapping span; return its end.
    pub fn span(self, base: u64, len: u64) -> Result<u64> {
        if len == 0 || !self.is_aligned(base) || !self.is_aligned(len) {
            return Err(Error::Range);
        }
        base.checked_add(len).ok_or(Error::Range)
    }
}

/// User permissions. Write or execute without read is unsupported; write with execute is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Perm(u8);

impl Perm {
    pub const NONE: Perm = Perm(0);
    pub const R: Perm = Perm(1);
    pub const RW: Perm = Perm(3);
    pub const RX: Perm = Perm(5);
    const W: u8 = 2;
    const X: u8 = 4;

    pub fn from_bits(bits: u8) -> Result<Perm> {
        if bits & !7 != 0 {
            return Err(Error::Unsupported);
        }
        let p = Perm(bits);
        p.check()?;
        Ok(p)
    }
    pub fn bits(self) -> u8 {
        self.0
    }
    pub fn read(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn write(self) -> bool {
        self.0 & Self::W != 0
    }
    pub fn exec(self) -> bool {
        self.0 & Self::X != 0
    }
    pub fn within(self, max: Perm) -> bool {
        self.0 & !max.0 == 0
    }
    fn check(self) -> Result<()> {
        if self.write() && self.exec() {
            return Err(Error::Protection);
        }
        if (self.write() || self.exec()) && !self.read() {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
}

/// Address-space identifier. Zero is the kernel and never owns user frames.
pub type Asid = u16;
/// Largest ASID a [`FrameAllocator`] hands out (8-bit ASIDs are the portable minimum).
pub const MAX_ASID: Asid = 255;

/// One ordered step for the hardware adapter. The adapter must apply them in the order given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Install a translation for a previously invalid user page.
    Map {
        asid: Asid,
        va: u64,
        pa: u64,
        perm: Perm,
    },
    /// Change the permission of a live translation.
    Protect { asid: Asid, va: u64, perm: Perm },
    /// Make a translation invalid.
    Unmap { asid: Asid, va: u64 },
    /// Invalidate cached translations for one page.
    InvalidateVa { asid: Asid, va: u64 },
    /// Invalidate every cached translation of the address space.
    InvalidateAsid { asid: Asid },
    /// Clean data and invalidate instruction caches for bytes about to become executable.
    SyncInstructions { asid: Asid, va: u64, len: u64 },
    /// Complete all earlier actions (DSB, ISB) before continuing.
    Barrier,
    /// The frame has no remaining translation and may be reused.
    FrameReleased { pa: u64 },
}

/// Receives hardware actions in program order.
pub trait HwSink {
    fn push(&mut self, action: Action);
}

/// Bounded supply of physical frames with exclusive ownership.
pub trait FrameSource {
    fn granule(&self) -> Granule;
    /// Take one free frame for `owner`. Frames are not zeroed here.
    fn alloc(&mut self, owner: Asid) -> Result<u64>;
    /// Return a frame. Fails with [`Error::Protection`] unless `owner` holds it.
    fn free(&mut self, owner: Asid, pa: u64) -> Result<()>;
    /// Reserve a fresh ASID; fails with [`Error::Protection`] when it is live.
    fn claim_asid(&mut self, asid: Asid) -> Result<()>;
    fn release_asid(&mut self, asid: Asid) -> Result<()>;
}

/// Physical memory access by address. Implementations check bounds.
pub trait PhysMem {
    fn zero(&mut self, pa: u64, len: u64) -> Result<()>;
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()>;
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()>;
}
