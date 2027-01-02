//! STUB for EC01 (`kernel/pci`, not yet landed). Replace with EC01's API when it merges.
//!
//! Just enough PCIe to reach one NVMe controller on QEMU virt without firmware: bus 0 of a
//! fixed ECAM window (no ACPI MCFG parsing), BAR0 sizing and assignment from a caller-given
//! 32-bit window, command register enable, and MSI-X table programming with caller-given
//! message addresses. It does not walk bridges, read ACPI, or talk to the GICv3 ITS: EC01 owns
//! all of that. The NVMe driver itself depends only on `regs::Regs` and `nvme::Irq`.
//!
//! Written from the PCI Local Bus 3.0 and PCI Express Base 4.0 register layouts (public).

use core::ptr::{read_volatile, write_volatile};

pub const CLASS_NVME: u32 = 0x01_08_02;

const CMD_MEM: u16 = 1 << 1;
const CMD_MASTER: u16 = 1 << 2;
const CMD_INTX_OFF: u16 = 1 << 10;
const CAP_MSIX: u8 = 0x11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    /// BAR0 is an I/O BAR or reports no size.
    BadBar,
    /// BAR0 does not fit the window given for it.
    WindowFull,
    NoMsix,
    /// The MSI-X table is not in BAR0, or has fewer vectors than asked for.
    MsixLayout,
}

/// One function's 4 KiB configuration space in an ECAM window.
pub struct Function {
    cfg: usize,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub class: u32,
}

impl Function {
    fn r32(&self, off: usize) -> u32 {
        // SAFETY: `scan`'s contract: `cfg` is this function's mapped configuration space.
        unsafe { read_volatile((self.cfg + off) as *const u32) }
    }
    fn w32(&self, off: usize, v: u32) {
        // SAFETY: as for `r32`.
        unsafe { write_volatile((self.cfg + off) as *mut u32, v) }
    }
    fn r16(&self, off: usize) -> u16 {
        (self.r32(off & !3) >> ((off & 2) * 8)) as u16
    }
    fn w16(&self, off: usize, v: u16) {
        let sh = (off & 2) * 8;
        let old = self.r32(off & !3) & !(0xffff << sh);
        self.w32(off & !3, old | (u32::from(v) << sh));
    }

    /// Size BAR0 (32- or 64-bit memory), place it at the first aligned address in
    /// `window = (base, len)`, and return (address, size).
    pub fn assign_bar0(&self, window: (u64, u64)) -> Result<(u64, u64), Error> {
        let cmd = self.r16(0x04);
        self.w16(0x04, cmd & !(CMD_MEM | CMD_MASTER));
        let lo = self.r32(0x10);
        if lo & 1 != 0 {
            return Err(Error::BadBar);
        }
        let is64 = (lo >> 1) & 3 == 2;
        self.w32(0x10, u32::MAX);
        let mut mask = u64::from(self.r32(0x10) & !0xf);
        if is64 {
            self.w32(0x14, u32::MAX);
            mask |= u64::from(self.r32(0x14)) << 32;
        } else {
            mask |= 0xffff_ffff_0000_0000;
        }
        if mask == 0 || mask == 0xffff_ffff_0000_0000 {
            return Err(Error::BadBar);
        }
        let size = (!mask).wrapping_add(1);
        let addr = window.0.div_ceil(size) * size;
        if addr + size > window.0 + window.1 || (!is64 && addr + size > 1 << 32) {
            return Err(Error::WindowFull);
        }
        self.w32(0x10, addr as u32 | (lo & 0xf));
        if is64 {
            self.w32(0x14, (addr >> 32) as u32);
        }
        Ok((addr, size))
    }

    /// Memory decoding and bus mastering on, legacy INTx off.
    pub fn enable(&self) {
        let cmd = self.r16(0x04);
        self.w16(0x04, cmd | CMD_MEM | CMD_MASTER | CMD_INTX_OFF);
    }

    fn find_cap(&self, id: u8) -> Option<usize> {
        if self.r16(0x06) & (1 << 4) == 0 {
            return None;
        }
        let mut p = (self.r32(0x34) & 0xfc) as usize;
        for _ in 0..48 {
            if p < 0x40 {
                return None;
            }
            let h = self.r16(p);
            if h as u8 == id {
                return Some(p);
            }
            p = usize::from(h >> 8) & 0xfc;
        }
        None
    }

    /// Program MSI-X entries `0..msgs.len()` with (address, data), unmasked, then enable
    /// MSI-X. `bar0` is the address `assign_bar0` returned. Returns the table size.
    ///
    /// # Safety
    /// `bar0` must be this function's BAR0, mapped as device memory, and `msgs` addresses
    /// must be safe for the device to write 32-bit values to.
    pub unsafe fn msix(&self, bar0: u64, msgs: &[(u64, u32)]) -> Result<u16, Error> {
        let cap = self.find_cap(CAP_MSIX).ok_or(Error::NoMsix)?;
        let ctl = self.r16(cap + 2);
        let n = (ctl & 0x7ff) + 1;
        let t = self.r32(cap + 4);
        if t & 7 != 0 || usize::from(n) < msgs.len() {
            return Err(Error::MsixLayout);
        }
        // Function mask on while the table is written.
        self.w16(cap + 2, (ctl | (1 << 14)) & !(1 << 15));
        let table = bar0 as usize + (t & !7) as usize;
        for (i, &(addr, data)) in msgs.iter().enumerate() {
            let e = table + 16 * i;
            // SAFETY: caller's contract; entry `i < n` lies inside the table in BAR0.
            unsafe {
                write_volatile(e as *mut u32, addr as u32);
                write_volatile((e + 4) as *mut u32, (addr >> 32) as u32);
                write_volatile((e + 8) as *mut u32, data);
                write_volatile((e + 12) as *mut u32, 0);
            }
        }
        self.w16(cap + 2, (ctl | (1 << 15)) & !(1 << 14));
        Ok(n)
    }
}

/// Find the first function of `class` (class, subclass, prog-if) on bus 0.
///
/// # Safety
/// `ecam` must be a mapped ECAM window covering bus 0 (1 MiB), accessed as device memory and
/// owned by the caller.
pub unsafe fn scan(ecam: usize, class: u32) -> Result<Function, Error> {
    for dev in 0..32u8 {
        for func in 0..8u8 {
            let cfg = ecam + (usize::from(dev) << 15) + (usize::from(func) << 12);
            // SAFETY: caller's contract: inside the bus 0 window.
            let id = unsafe { read_volatile(cfg as *const u32) };
            if id & 0xffff == 0xffff {
                if func == 0 {
                    break;
                }
                continue;
            }
            // SAFETY: as above.
            let cc = unsafe { read_volatile((cfg + 8) as *const u32) } >> 8;
            if cc == class {
                return Ok(Function {
                    cfg,
                    dev,
                    func,
                    vendor: id as u16,
                    device: (id >> 16) as u16,
                    class: cc,
                });
            }
        }
    }
    Err(Error::NotFound)
}
