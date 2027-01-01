//! Stage-1 descriptors for the 16 KiB granule, 47-bit VA, three-level walk.
//!
//! Level 1 resolves VA bits 46:36, level 2 bits 35:25, level 3 bits 24:14. Every
//! table is one 16 KiB frame of 2048 eight-byte entries. Only table and page
//! descriptors are produced; blocks are never written and are rejected on read.
use tirol_memory::{Error, Result};

pub const SHIFT: u32 = 14;
pub const PAGE: u64 = 1 << SHIFT;
pub const ENTRIES: usize = 2048;
pub const VA_BITS: u32 = 47;
/// T0SZ = T1SZ = 64 - 47.
pub const TSZ: u64 = 64 - VA_BITS as u64;
/// Kernel linear map: KVA = PA + KOFF (the bottom of the TTBR1 range).
pub const KOFF: u64 = 0xFFFF_8000_0000_0000;
/// Output address bits 47:14.
pub const OA_MASK: u64 = 0x0000_FFFF_FFFF_C000;

pub const VALID: u64 = 1 << 0;
/// Bit 1: table at levels 1-2, page at level 3. Clear with VALID set means block.
pub const TABLE: u64 = 1 << 1;
pub const ATTR_SHIFT: u32 = 2;
pub const AP_EL0: u64 = 1 << 6;
pub const AP_RO: u64 = 1 << 7;
pub const SH_INNER: u64 = 3 << 8;
pub const AF: u64 = 1 << 10;
pub const NG: u64 = 1 << 11;
pub const PXN: u64 = 1 << 53;
pub const UXN: u64 = 1 << 54;

/// MAIR_EL1 index 0: normal write-back RA/WA; index 1: Device-nGnRE.
pub const MAIR: u64 = 0xFF | (0x04 << 8);
pub const ATTR_NORMAL: u64 = 0;
pub const ATTR_DEVICE: u64 = 1;

/// Level shifts for levels 1, 2, 3.
pub const LEVEL_SHIFT: [u32; 3] = [36, 25, 14];

pub fn index(va: u64, level: usize) -> usize {
    ((va >> LEVEL_SHIFT[level - 1]) & (ENTRIES as u64 - 1)) as usize
}

/// Requested protection of one page. `user` pages are EL0 accessible and never
/// executable at EL1. Kernel pages are never accessible or executable at EL0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prot {
    pub user: bool,
    pub write: bool,
    pub exec: bool,
    pub device: bool,
}

impl Prot {
    pub const K_R: Prot = Prot {
        user: false,
        write: false,
        exec: false,
        device: false,
    };
    pub const K_RW: Prot = Prot {
        user: false,
        write: true,
        exec: false,
        device: false,
    };
    pub const K_RX: Prot = Prot {
        user: false,
        write: false,
        exec: true,
        device: false,
    };
    pub const K_DEV: Prot = Prot {
        user: false,
        write: true,
        exec: false,
        device: true,
    };
    pub const U_R: Prot = Prot {
        user: true,
        write: false,
        exec: false,
        device: false,
    };
    pub const U_RW: Prot = Prot {
        user: true,
        write: true,
        exec: false,
        device: false,
    };
    pub const U_RX: Prot = Prot {
        user: true,
        write: false,
        exec: true,
        device: false,
    };

    pub fn name(self) -> &'static str {
        match (self.user, self.device, self.write, self.exec) {
            (false, true, _, _) => "k-dev",
            (false, false, false, false) => "k-r",
            (false, false, true, false) => "k-rw",
            (false, false, false, true) => "k-rx",
            (true, false, false, false) => "u-r",
            (true, false, true, false) => "u-rw",
            (true, false, false, true) => "u-rx",
            _ => "invalid",
        }
    }
}

/// Effective access each exception level gets from one leaf, read from the raw bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Access {
    pub el1_w: bool,
    pub el1_x: bool,
    pub el0_r: bool,
    pub el0_w: bool,
    pub el0_x: bool,
}

impl Access {
    pub fn writable(self) -> bool {
        self.el1_w || self.el0_w
    }
    pub fn executable(self) -> bool {
        self.el1_x || self.el0_x
    }
}

/// Encode a level-3 page descriptor. W+X, executable device memory and EL0
/// device memory are refused, so no single leaf can be writable and executable.
pub fn page(pa: u64, prot: Prot, global: bool) -> Result<u64> {
    if pa & !OA_MASK != 0 {
        return Err(Error::Range);
    }
    if prot.write && prot.exec {
        return Err(Error::Protection);
    }
    if prot.device && (prot.exec || prot.user) {
        return Err(Error::Unsupported);
    }
    let attr = if prot.device {
        ATTR_DEVICE
    } else {
        ATTR_NORMAL
    };
    let mut d = pa | VALID | TABLE | AF | (attr << ATTR_SHIFT);
    if !prot.device {
        d |= SH_INNER;
    }
    if !prot.write {
        d |= AP_RO;
    }
    if prot.user {
        // EL0 access; EL1 never executes user memory.
        d |= AP_EL0 | PXN;
        if !prot.exec {
            d |= UXN;
        }
    } else {
        d |= UXN;
        if !prot.exec {
            d |= PXN;
        }
    }
    if !global {
        d |= NG;
    }
    Ok(d)
}

pub fn table(pa: u64) -> Result<u64> {
    if pa & !OA_MASK != 0 {
        return Err(Error::Range);
    }
    Ok(pa | VALID | TABLE)
}

pub fn is_valid(d: u64) -> bool {
    d & VALID != 0
}

/// True for a valid table (levels 1-2) or page (level 3) descriptor.
pub fn is_table_or_page(d: u64) -> bool {
    d & (VALID | TABLE) == VALID | TABLE
}

pub fn oa(d: u64) -> u64 {
    d & OA_MASK
}

/// Effective permissions of a page descriptor (ignoring SCTLR.WXN, which only
/// removes execute rights; the alias check stays conservative).
pub fn access(d: u64) -> Access {
    let el0 = d & AP_EL0 != 0;
    let ro = d & AP_RO != 0;
    Access {
        el1_w: !ro,
        // Arm rule: memory writable at EL0 is never executable at EL1.
        el1_x: d & PXN == 0 && (ro || !el0),
        el0_r: el0,
        el0_w: el0 && !ro,
        el0_x: d & UXN == 0,
    }
}

/// Recover the `Prot` a descriptor was encoded from, if it is one `page` can produce.
pub fn prot_of(d: u64) -> Option<Prot> {
    if !is_table_or_page(d) || d & AF == 0 {
        return None;
    }
    let device = (d >> ATTR_SHIFT) & 7 == ATTR_DEVICE;
    let p = Prot {
        user: d & AP_EL0 != 0,
        write: d & AP_RO == 0,
        exec: if d & AP_EL0 != 0 {
            d & UXN == 0
        } else {
            d & PXN == 0
        },
        device,
    };
    match page(oa(d), p, d & NG == 0) {
        Ok(e) if e == d => Some(p),
        _ => None,
    }
}

/// TCR_EL1 for 16 KiB granules on both halves, 47-bit VA, write-back inner
/// shareable walks, 8-bit ASID taken from TTBR0, IPS from `pa_range` (0..=5).
pub fn tcr(pa_range: u64) -> u64 {
    let ips = pa_range.min(5);
    let walk = (1 << 8) | (1 << 10) | (3 << 12); // IRGN0, ORGN0 WB-WA; SH0 inner
    TSZ | walk | (0b10 << 14) // TG0 = 16 KiB
        | (TSZ << 16) | (walk << 16) | (0b01 << 30) // TG1 = 16 KiB
        | (ips << 32)
}
