//! STUB for B01 (`kernel/mmu`), owned by B03 until B01 lands.
//!
//! The smallest stage-1 EL1&0 translation setup that lets the B03 harness
//! prove EL0 protections under QEMU: 16 KiB granule, 36-bit VA (T0SZ = 28,
//! walk starts at level 2), TTBR1 walks disabled. Kernel RAM and the PL011 are
//! identity-mapped with 32 MiB level-2 blocks, privileged only and
//! user-execute-never. User pages live in one level-3 table at [`USER_BASE`].
//!
//! Descriptor encoding is plain arithmetic, host-tested here. The bare-metal
//! part (`arch`) only writes system registers.
//!
//! Source: Arm Architecture Reference Manual for A-profile (DDI 0487), D8
//! "The AArch64 Virtual Memory System Architecture": VMSAv8-64 descriptor
//! formats, AP[2:1], PXN/UXN, AttrIndx, TCR_EL1, MAIR_EL1, SCTLR_EL1 and
//! ID_AA64MMFR0_EL1.TGran16. Original code.
#![cfg_attr(not(test), no_std)]

pub const PAGE_SHIFT: u32 = 14;
pub const PAGE: u64 = 1 << PAGE_SHIFT;
pub const BLOCK_SHIFT: u32 = 25;
pub const BLOCK: u64 = 1 << BLOCK_SHIFT;
pub const VA_BITS: u32 = 36;
/// Entries in one 16 KiB table (8-byte descriptors).
pub const ENTRIES: usize = 2048;
/// Output addresses must fit the IPS programmed in TCR_EL1 (36 bits).
pub const PA_BITS: u32 = 36;

/// User window: one level-3 table, so 2048 pages (32 MiB) from here.
pub const USER_BASE: u64 = 0x1_0000_0000;

// Descriptor fields (DDI 0487, D8.3).
const VALID: u64 = 1 << 0;
const TABLE_OR_PAGE: u64 = 1 << 1;
const ATTR_SHIFT: u32 = 2;
const AP_SHIFT: u32 = 6;
const SH_INNER: u64 = 0b11 << 8;
const AF: u64 = 1 << 10;
pub const PXN: u64 = 1 << 53;
pub const UXN: u64 = 1 << 54;

/// MAIR_EL1 index 0 = Device-nGnRnE, index 1 = Normal inner/outer WB RW-allocate.
pub const MAIR: u64 = 0x00 | 0xff << 8;
const ATTR_DEVICE: u64 = 0;
const ATTR_NORMAL: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mem {
    Device,
    Normal,
}

/// AP[2:1] choices. EL1 can always read; EL0 access only where named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// AP=00: EL1 read/write, no EL0 access.
    KernelRw,
    /// AP=01: EL1 and EL0 read/write.
    UserRw,
    /// AP=11: EL1 and EL0 read-only.
    UserRo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Perm {
    pub access: Access,
    pub user_exec: bool,
    pub kernel_exec: bool,
}

impl Perm {
    pub const KERNEL_RWX: Self = Self {
        access: Access::KernelRw,
        user_exec: false,
        kernel_exec: true,
    };
    pub const KERNEL_RW: Self = Self {
        access: Access::KernelRw,
        user_exec: false,
        kernel_exec: false,
    };
    pub const USER_RX: Self = Self {
        access: Access::UserRo,
        user_exec: true,
        kernel_exec: false,
    };
    pub const USER_R: Self = Self {
        access: Access::UserRo,
        user_exec: false,
        kernel_exec: false,
    };
    pub const USER_RW: Self = Self {
        access: Access::UserRw,
        user_exec: false,
        kernel_exec: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Output address not aligned to the mapping size or beyond PA_BITS.
    Range,
    /// User-writable and user-executable, or kernel-executable user page.
    Protection,
}

const fn attrs(mem: Mem, perm: Perm) -> u64 {
    let attr = match mem {
        Mem::Device => ATTR_DEVICE,
        Mem::Normal => ATTR_NORMAL,
    };
    let ap = match perm.access {
        Access::KernelRw => 0b00,
        Access::UserRw => 0b01,
        Access::UserRo => 0b11,
    };
    let mut d = AF | attr << ATTR_SHIFT | ap << AP_SHIFT;
    if let Mem::Normal = mem {
        d |= SH_INNER;
    }
    if !perm.user_exec {
        d |= UXN;
    }
    if !perm.kernel_exec {
        d |= PXN;
    }
    d
}

const fn check(pa: u64, align: u64, mem: Mem, perm: Perm) -> Result<(), Error> {
    if pa % align != 0 || pa >> PA_BITS != 0 {
        return Err(Error::Range);
    }
    let user = !matches!(perm.access, Access::KernelRw);
    if user && perm.kernel_exec {
        // The kernel never executes a user-visible mapping.
        return Err(Error::Protection);
    }
    if matches!(perm.access, Access::UserRw) && perm.user_exec {
        return Err(Error::Protection);
    }
    if matches!(mem, Mem::Device) && (perm.user_exec || perm.kernel_exec) {
        return Err(Error::Protection);
    }
    Ok(())
}

/// Level-2 block descriptor (32 MiB).
pub const fn block(pa: u64, mem: Mem, perm: Perm) -> Result<u64, Error> {
    match check(pa, BLOCK, mem, perm) {
        Ok(()) => Ok(pa | attrs(mem, perm) | VALID),
        Err(e) => Err(e),
    }
}

/// Level-3 page descriptor (16 KiB).
pub const fn page(pa: u64, mem: Mem, perm: Perm) -> Result<u64, Error> {
    match check(pa, PAGE, mem, perm) {
        Ok(()) => Ok(pa | attrs(mem, perm) | TABLE_OR_PAGE | VALID),
        Err(e) => Err(e),
    }
}

/// Level-2 table descriptor pointing at a 16 KiB-aligned level-3 table.
pub const fn table(pa: u64) -> Result<u64, Error> {
    if pa % PAGE != 0 || pa >> PA_BITS != 0 {
        return Err(Error::Range);
    }
    Ok(pa | TABLE_OR_PAGE | VALID)
}

pub const fn l2_index(va: u64) -> Option<usize> {
    if va >> VA_BITS != 0 {
        return None;
    }
    Some(((va >> BLOCK_SHIFT) & (ENTRIES as u64 - 1)) as usize)
}

pub const fn l3_index(va: u64) -> usize {
    ((va >> PAGE_SHIFT) & (ENTRIES as u64 - 1)) as usize
}

/// TCR_EL1: T0SZ=28, 16 KiB TG0, inner-shareable WBWA walks, EPD1 (no TTBR1
/// walks, TG1 still set to a valid 16 KiB encoding), IPS=36 bits.
pub const TCR: u64 = (64 - VA_BITS as u64) // T0SZ
    | 0b01 << 8 // IRGN0 WBWA
    | 0b01 << 10 // ORGN0 WBWA
    | 0b11 << 12 // SH0 inner
    | 0b10 << 14 // TG0 16 KiB
    | (64 - VA_BITS as u64) << 16 // T1SZ
    | 1 << 23 // EPD1
    | 0b01 << 30 // TG1 16 KiB
    | 0b001 << 32; // IPS 36 bits

/// SCTLR_EL1: the ARMv8.0 RES1 bits (11, 20, 22, 23, 28, 29; bit 23 SPAN=1
/// keeps PSTATE.PAN unchanged on entry), M, C, SA, SA0, I. WXN stays clear:
/// the stub keeps kernel RAM as one RWX block (B01 must split it).
pub const SCTLR: u64 = 0x30d0_0800 | 1 << 0 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 12;

/// ID_AA64MMFR0_EL1.TGran16 (bits 23:20): 0 means 16 KiB is not supported.
pub const fn granule16_supported(mmfr0: u64) -> bool {
    (mmfr0 >> 20) & 0xf != 0
}

/// ID_AA64MMFR0_EL1.PARange (bits 3:0) must be at least 36 bits (0b0001).
pub const fn pa_range_ok(mmfr0: u64) -> bool {
    mmfr0 & 0xf >= 1
}

#[cfg(all(target_arch = "aarch64", target_os = "none"))]
pub mod arch {
    //! Unsafe rationale: single vCPU at EL1, called once before any EL0 entry
    //! with interrupts masked. The caller owns the tables for the rest of the
    //! boot and never edits them afterwards (no TLB maintenance needed later).
    use core::arch::asm;

    pub fn mmfr0() -> u64 {
        let v: u64;
        // SAFETY: read-only ID register.
        unsafe { asm!("mrs {}, id_aa64mmfr0_el1", out(reg) v, options(nomem, nostack)) };
        v
    }

    /// Program MAIR/TCR/TTBR0, invalidate the TLB and turn the MMU on.
    ///
    /// # Safety
    /// EL1, MMU off, `l2_pa` is a complete level-2 table that identity-maps
    /// the running code, its stack and the console.
    pub unsafe fn enable(l2_pa: u64) {
        // SAFETY: see above; the sequence follows DDI 0487 D8 (tables visible
        // to the walker before the DSB, context sync before enabling).
        unsafe {
            asm!(
                "dsb ish",
                "msr mair_el1, {mair}",
                "msr tcr_el1, {tcr}",
                "msr ttbr0_el1, {ttbr}",
                "isb",
                "tlbi vmalle1",
                "dsb ish",
                "isb",
                "msr sctlr_el1, {sctlr}",
                "isb",
                mair = in(reg) super::MAIR,
                tcr = in(reg) super::TCR,
                ttbr = in(reg) l2_pa,
                sctlr = in(reg) super::SCTLR,
                options(nostack),
            )
        }
    }

    /// Make `len` bytes written as data at `addr` visible to instruction fetch.
    ///
    /// # Safety
    /// `addr..addr+len` must be mapped (Normal memory) at EL1.
    pub unsafe fn sync_icache(addr: u64, len: u64) {
        let ctr: u64;
        // SAFETY: read-only ID register.
        unsafe { asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack)) };
        let dline = 4u64 << ((ctr >> 16) & 0xf);
        let iline = 4u64 << (ctr & 0xf);
        let end = addr + len;
        let mut a = addr & !(dline - 1);
        while a < end {
            // SAFETY: cache maintenance by VA on mapped memory.
            unsafe { asm!("dc cvau, {}", in(reg) a, options(nostack)) };
            a += dline;
        }
        // SAFETY: barrier only.
        unsafe { asm!("dsb ish", options(nostack)) };
        let mut a = addr & !(iline - 1);
        while a < end {
            // SAFETY: cache maintenance by VA on mapped memory.
            unsafe { asm!("ic ivau, {}", in(reg) a, options(nostack)) };
            a += iline;
        }
        // SAFETY: barriers only.
        unsafe { asm!("dsb ish", "isb", options(nostack)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_rx_page() {
        let d = page(0x4030_0000 + PAGE, Mem::Normal, Perm::USER_RX).unwrap();
        assert_eq!(d & 0b11, 0b11);
        assert_eq!((d >> 6) & 0b11, 0b11, "AP EL0 RO");
        assert_eq!(d & UXN, 0);
        assert_ne!(d & PXN, 0);
        assert_ne!(d & AF, 0);
        assert_eq!((d >> 2) & 7, 1, "Normal");
        assert_eq!(d & 0x0000_ffff_ffff_c000, 0x4030_4000);
    }

    #[test]
    fn user_rw_is_xn_both_ways() {
        let d = page(0x4030_0000, Mem::Normal, Perm::USER_RW).unwrap();
        assert_eq!((d >> 6) & 0b11, 0b01);
        assert_ne!(d & UXN, 0);
        assert_ne!(d & PXN, 0);
    }

    #[test]
    fn kernel_block_is_privileged_and_uxn() {
        let d = block(0x4000_0000, Mem::Normal, Perm::KERNEL_RWX).unwrap();
        assert_eq!(d & 0b11, 0b01, "block");
        assert_eq!((d >> 6) & 0b11, 0b00);
        assert_ne!(d & UXN, 0);
        assert_eq!(d & PXN, 0);
        let dev = block(0x0800_0000, Mem::Device, Perm::KERNEL_RW).unwrap();
        assert_eq!((dev >> 2) & 7, 0, "Device");
        assert_ne!(dev & UXN, 0);
        assert_ne!(dev & PXN, 0);
        assert_eq!(dev & SH_INNER, 0);
    }

    #[test]
    fn rejects_writable_executable_and_bad_ranges() {
        let wx = Perm {
            access: Access::UserRw,
            user_exec: true,
            kernel_exec: false,
        };
        assert_eq!(page(0x4030_0000, Mem::Normal, wx), Err(Error::Protection));
        let kx = Perm {
            access: Access::UserRo,
            user_exec: false,
            kernel_exec: true,
        };
        assert_eq!(page(0x4030_0000, Mem::Normal, kx), Err(Error::Protection));
        let dx = Perm {
            access: Access::KernelRw,
            user_exec: false,
            kernel_exec: true,
        };
        assert_eq!(block(0x0800_0000, Mem::Device, dx), Err(Error::Protection));
        assert_eq!(
            page(0x4030_0001, Mem::Normal, Perm::USER_R),
            Err(Error::Range)
        );
        assert_eq!(page(1 << 36, Mem::Normal, Perm::USER_R), Err(Error::Range));
        assert_eq!(
            block(0x4100_0000, Mem::Normal, Perm::KERNEL_RW),
            Err(Error::Range)
        );
        assert_eq!(table(0x4030_2000), Err(Error::Range));
    }

    #[test]
    fn indices_and_window() {
        assert_eq!(l2_index(USER_BASE), Some(128));
        assert_eq!(l2_index(0x4000_0000), Some(32));
        assert_eq!(l2_index(0x0900_0000), Some(4));
        assert_eq!(l2_index(1 << 36), None);
        assert_eq!(l3_index(USER_BASE + 3 * PAGE + 5), 3);
        assert_eq!(l3_index(USER_BASE + 2047 * PAGE), 2047);
    }

    #[test]
    fn tcr_fields() {
        assert_eq!(TCR & 0x3f, 28);
        assert_eq!((TCR >> 14) & 3, 0b10, "TG0 16K");
        assert_eq!((TCR >> 30) & 3, 0b01, "TG1 16K");
        assert_ne!(TCR & 1 << 23, 0, "EPD1");
        assert_eq!((TCR >> 32) & 7, 1);
    }

    #[test]
    fn granule_probe() {
        assert!(!granule16_supported(0x0000_0000_0000_1122 & !(0xf << 20)));
        assert!(granule16_supported(1 << 20));
        assert!(granule16_supported(2 << 20));
        assert!(!pa_range_ok(0));
        assert!(pa_range_ok(5));
    }
}
