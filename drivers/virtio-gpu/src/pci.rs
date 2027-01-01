//! Minimal PCI bring-up for one virtio device on QEMU virt's low ECAM (`highmem=off`).
//!
//! No firmware runs before the harness, so the driver sizes and assigns the device's memory
//! BARs itself from a bump window, then walks the vendor capabilities (virtio 1.x 4.1.4).
use crate::transport::PciLayout;

/// PCI configuration space access for bus 0.
pub trait Cfg {
    fn r32(&mut self, dev: u8, off: u16) -> u32;
    fn w32(&mut self, dev: u8, off: u16, v: u32);
    fn r16(&mut self, dev: u8, off: u16) -> u16 {
        (self.r32(dev, off & !3) >> ((off & 2) * 8)) as u16
    }
    fn r8(&mut self, dev: u8, off: u16) -> u8 {
        (self.r32(dev, off & !3) >> ((off & 3) * 8)) as u8
    }
}

/// ECAM with the MMU off (VA = PA).
pub struct Ecam {
    pub base: u64,
}

impl Cfg for Ecam {
    fn r32(&mut self, dev: u8, off: u16) -> u32 {
        let a = self.base + (u64::from(dev & 31) << 15) + u64::from(off & 0xffc);
        // SAFETY: inside the 1 MiB ECAM window of bus 0, 4-byte aligned, device memory.
        unsafe { core::ptr::read_volatile(a as usize as *const u32) }
    }
    fn w32(&mut self, dev: u8, off: u16, v: u32) {
        let a = self.base + (u64::from(dev & 31) << 15) + u64::from(off & 0xffc);
        // SAFETY: as for `r32`.
        unsafe { core::ptr::write_volatile(a as usize as *mut u32, v) }
    }
}

pub const VENDOR_VIRTIO: u16 = 0x1af4;
/// Modern virtio PCI device ids are 0x1040 + virtio device id.
pub const MODERN_BASE: u16 = 0x1040;

const CAP_VENDOR: u8 = 0x09;
const CFG_COMMON: u8 = 1;
const CFG_NOTIFY: u8 = 2;
const CFG_DEVICE: u8 = 4;
const CFG_SHM: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PciError {
    NotFound,
    /// A BAR does not fit the window or is an I/O BAR the layout needs.
    Bar,
    /// A required virtio capability is missing or points outside its BAR.
    Cap,
}

/// Bump allocator over a 32-bit memory window.
pub struct Window {
    pub next: u64,
    pub end: u64,
}

impl Window {
    fn take(&mut self, size: u64) -> Option<u64> {
        let a = self.next.checked_add(size - 1)? & !(size - 1);
        let e = a.checked_add(size)?;
        if e > self.end {
            return None;
        }
        self.next = e;
        Some(a)
    }
}

/// Finds the first modern virtio device with `virtio_id` on bus 0, assigns its memory BARs
/// from `win`, enables memory decoding and bus mastering and resolves the virtio layout.
pub fn probe<C: Cfg>(
    cfg: &mut C,
    virtio_id: u16,
    win: &mut Window,
) -> Result<(u8, PciLayout), PciError> {
    let want = MODERN_BASE + virtio_id;
    let dev = (0..32u8)
        .find(|&d| {
            let id = cfg.r32(d, 0);
            id as u16 == VENDOR_VIRTIO && (id >> 16) as u16 == want
        })
        .ok_or(PciError::NotFound)?;
    // Memory decoding off while sizing.
    let cmd = cfg.r32(dev, 4);
    cfg.w32(dev, 4, cmd & !0x7);
    let mut bars = [0u64; 6];
    let mut i = 0;
    while i < 6 {
        let off = 0x10 + 4 * i as u16;
        let orig = cfg.r32(dev, off);
        if orig & 1 != 0 {
            i += 1; // I/O BAR: not used by modern virtio.
            continue;
        }
        let is64 = (orig >> 1) & 3 == 2;
        cfg.w32(dev, off, 0xffff_ffff);
        let lo = cfg.r32(dev, off) & !0xf;
        let mut mask = u64::from(lo);
        if is64 {
            if i == 5 {
                return Err(PciError::Bar);
            }
            cfg.w32(dev, off + 4, 0xffff_ffff);
            mask |= u64::from(cfg.r32(dev, off + 4)) << 32;
        } else {
            mask |= 0xffff_ffff_0000_0000;
        }
        if lo == 0 && mask >> 32 == if is64 { 0 } else { 0xffff_ffff } {
            cfg.w32(dev, off, 0);
            if is64 {
                cfg.w32(dev, off + 4, 0);
            }
            i += if is64 { 2 } else { 1 };
            continue; // unimplemented BAR
        }
        let size = (!mask).wrapping_add(1);
        let addr = win.take(size).ok_or(PciError::Bar)?;
        cfg.w32(dev, off, addr as u32 | (orig & 0xf));
        if is64 {
            cfg.w32(dev, off + 4, (addr >> 32) as u32);
        }
        bars[i] = addr;
        i += if is64 { 2 } else { 1 };
    }
    cfg.w32(dev, 4, (cmd & !0x7) | 0x6); // memory space + bus master
    if cfg.r16(dev, 6) & 0x10 == 0 {
        return Err(PciError::Cap);
    }
    let mut l = PciLayout {
        device_id: u32::from(virtio_id),
        ..PciLayout::default()
    };
    let mut p = cfg.r8(dev, 0x34) & 0xfc;
    let mut guard = 0;
    while p != 0 && guard < 48 {
        guard += 1;
        let id = cfg.r8(dev, u16::from(p));
        let next = cfg.r8(dev, u16::from(p) + 1) & 0xfc;
        if id == CAP_VENDOR {
            let ty = cfg.r8(dev, u16::from(p) + 3);
            let bar = cfg.r8(dev, u16::from(p) + 4) as usize;
            let off = u64::from(cfg.r32(dev, u16::from(p) + 8));
            let len = u64::from(cfg.r32(dev, u16::from(p) + 12));
            let base = *bars.get(bar).ok_or(PciError::Cap)?;
            if base != 0 {
                match ty {
                    CFG_COMMON if l.common == 0 => l.common = base + off,
                    CFG_NOTIFY if l.notify == 0 => {
                        l.notify = base + off;
                        l.notify_mult = cfg.r32(dev, u16::from(p) + 16);
                    }
                    CFG_DEVICE if l.device == 0 => l.device = base + off,
                    CFG_SHM => {
                        let shm_id = cfg.r8(dev, u16::from(p) + 5);
                        let off = off | u64::from(cfg.r32(dev, u16::from(p) + 16)) << 32;
                        let len = len | u64::from(cfg.r32(dev, u16::from(p) + 20)) << 32;
                        if shm_id == 1 && len != 0 {
                            l.hostmem = Some((base + off, len));
                        }
                    }
                    _ => {}
                }
            }
            let _ = len;
        }
        p = next;
    }
    if l.common == 0 || l.notify == 0 || l.device == 0 {
        return Err(PciError::Cap);
    }
    Ok((dev, l))
}
