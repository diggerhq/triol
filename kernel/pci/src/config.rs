//! Config space access. The guest implements [`Config`] over ECAM MMIO; host
//! tests implement it over a model of QEMU's topology. Only aligned 32-bit
//! accesses are used, which every ECAM supports.

use core::fmt;

/// Bus, device, function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Bdf {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
}

impl Bdf {
    pub const fn new(bus: u8, dev: u8, func: u8) -> Self {
        Bdf { bus, dev, func }
    }
    /// The byte offset of this function's 4 KiB in an ECAM whose bus 0 is at 0.
    pub fn ecam_offset(&self) -> u64 {
        (self.bus as u64) << 20 | (self.dev as u64) << 15 | (self.func as u64) << 12
    }
    /// PCI requester id (also the GICv3 ITS DeviceID for a single segment).
    pub fn rid(&self) -> u16 {
        (self.bus as u16) << 8 | (self.dev as u16) << 3 | self.func as u16
    }
}

impl fmt::Display for Bdf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}:{:02x}.{:x}", self.bus, self.dev, self.func)
    }
}

pub trait Config {
    /// The dword at `off` (4-aligned, < 4096). Absent functions read all ones.
    fn read32(&mut self, f: Bdf, off: u16) -> u32;
    fn write32(&mut self, f: Bdf, off: u16, v: u32);

    fn read16(&mut self, f: Bdf, off: u16) -> u16 {
        (self.read32(f, off & !3) >> ((off & 2) * 8)) as u16
    }
    fn read8(&mut self, f: Bdf, off: u16) -> u8 {
        (self.read32(f, off & !3) >> ((off & 3) * 8)) as u8
    }
    /// Write the 16-bit register at `off` with a read-modify-write of its
    /// dword. The other half is written as read, except for the Status
    /// register (dword 0x04, high half), whose bits are write-1-to-clear and
    /// are written as zero.
    fn write16(&mut self, f: Bdf, off: u16, v: u16) {
        let d = off & !3;
        let mut cur = self.read32(f, d);
        if d == 0x04 {
            cur &= 0xffff;
        }
        let sh = (off & 2) * 8;
        let new = (cur & !(0xffff << sh)) | (v as u32) << sh;
        self.write32(f, d, new);
    }
}

// Type 0/1 header offsets (PCI Local Bus 3.0 / PCIe Base 6.0 chapter 7).
pub const VENDOR: u16 = 0x00;
pub const COMMAND: u16 = 0x04;
pub const CLASS_REV: u16 = 0x08;
pub const HEADER: u16 = 0x0c;
pub const BAR0: u16 = 0x10;
pub const BUS_NUMBERS: u16 = 0x18;
pub const IO_BASE: u16 = 0x1c;
pub const MEM_BASE: u16 = 0x20;
pub const PREF_BASE: u16 = 0x24;
pub const PREF_BASE_UPPER: u16 = 0x28;
pub const PREF_LIMIT_UPPER: u16 = 0x2c;
pub const IO_UPPER: u16 = 0x30;
pub const ROM0: u16 = 0x30;
pub const CAP_PTR: u16 = 0x34;
pub const ROM1: u16 = 0x38;
pub const INTERRUPT: u16 = 0x3c;

pub const CMD_IO: u16 = 1 << 0;
pub const CMD_MEM: u16 = 1 << 1;
pub const CMD_MASTER: u16 = 1 << 2;
pub const CMD_INTX_DISABLE: u16 = 1 << 10;

pub const CAP_PCIE: u8 = 0x10;
pub const CAP_MSI: u8 = 0x05;
pub const CAP_MSIX: u8 = 0x11;
