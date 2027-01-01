//! NVMe controller registers (BAR0), NVM Express Base Specification 2.0, section 3.1.
//!
//! Every access is 32 bits wide; 64-bit registers are written low half first, which the
//! specification permits for CAP, ASQ and ACQ.

pub const CAP: usize = 0x00;
pub const VS: usize = 0x08;
pub const INTMS: usize = 0x0c;
pub const CC: usize = 0x14;
pub const CSTS: usize = 0x1c;
pub const AQA: usize = 0x24;
pub const ASQ: usize = 0x28;
pub const ACQ: usize = 0x30;
/// First doorbell. SQ y tail is at `DOORBELL + 2y * stride`, CQ y head at `(2y + 1) * stride`,
/// where `stride = 4 << CAP.DSTRD`.
pub const DOORBELL: usize = 0x1000;

pub const CC_EN: u32 = 1;
/// I/O submission queue entry size 2^6 = 64 bytes.
pub const CC_IOSQES: u32 = 6 << 16;
/// I/O completion queue entry size 2^4 = 16 bytes.
pub const CC_IOCQES: u32 = 4 << 20;
pub const CSTS_RDY: u32 = 1;
pub const CSTS_CFS: u32 = 2;

/// 32-bit register access to a controller's BAR0. Offsets are bytes from the BAR base.
pub trait Regs {
    fn read32(&mut self, off: usize) -> u32;
    fn write32(&mut self, off: usize, value: u32);

    fn read64(&mut self, off: usize) -> u64 {
        let lo = self.read32(off);
        let hi = self.read32(off + 4);
        u64::from(lo) | (u64::from(hi) << 32)
    }
    fn write64(&mut self, off: usize, value: u64) {
        self.write32(off, value as u32);
        self.write32(off + 4, (value >> 32) as u32);
    }
}

/// A real, memory-mapped BAR0.
pub struct Mmio {
    base: usize,
    len: usize,
}

impl Mmio {
    /// # Safety
    /// `base..base + len` must be the controller's mapped BAR0, accessed as device memory and
    /// owned by the returned value alone for its whole life.
    pub const unsafe fn new(base: usize, len: usize) -> Self {
        Self { base, len }
    }
}

impl Regs for Mmio {
    fn read32(&mut self, off: usize) -> u32 {
        assert!(
            off % 4 == 0 && off + 4 <= self.len,
            "register offset outside BAR0"
        );
        // SAFETY: `new`'s contract; offset checked to be aligned and inside the BAR.
        unsafe { core::ptr::read_volatile((self.base + off) as *const u32) }
    }
    fn write32(&mut self, off: usize, value: u32) {
        assert!(
            off % 4 == 0 && off + 4 <= self.len,
            "register offset outside BAR0"
        );
        // SAFETY: as for `read32`.
        unsafe { core::ptr::write_volatile((self.base + off) as *mut u32, value) }
    }
}
