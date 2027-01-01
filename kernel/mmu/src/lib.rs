#![no_std]
//! B01: 16 KiB stage-1 translation for Tirol on QEMU virt.
//!
//! Host-testable core: descriptor encoding (`desc`), a table walker/editor
//! (`table`), the EL1 map derived from A01's BootInfo (`kmap`), the A06
//! hardware adapter (`machine`) and a W^X alias checker (`alias`). The guest
//! harness in `main.rs` supplies the real `Memory` and `Arch`.

pub mod alias;
pub mod desc;
pub mod kmap;
pub mod machine;
pub mod table;

pub use machine::{Arch, Counts, Hw, Machine, Mmu, Phys};
pub use table::{Memory, Walk};

/// ESR_EL1 fields used by the probes.
pub mod esr {
    pub const EC_SVC64: u64 = 0x15;
    pub const EC_IABT_LOWER: u64 = 0x20;
    pub const EC_DABT_LOWER: u64 = 0x24;
    pub fn ec(esr: u64) -> u64 {
        (esr >> 26) & 0x3f
    }
    /// Fault status code (DFSC/IFSC).
    pub fn fsc(esr: u64) -> u64 {
        esr & 0x3f
    }
    pub fn wnr(esr: u64) -> bool {
        esr & (1 << 6) != 0
    }
    pub const fn translation(level: u64) -> u64 {
        0x04 | level
    }
    pub const fn permission(level: u64) -> u64 {
        0x0c | level
    }
}

/// PAR_EL1 after an AT instruction.
pub mod par {
    pub fn fault(par: u64) -> bool {
        par & 1 != 0
    }
    /// Fault status (same encoding as an ESR FSC) when `fault`.
    pub fn fst(par: u64) -> u64 {
        (par >> 1) & 0x3f
    }
    /// Output address bits 47:12 when not `fault`.
    pub fn pa(par: u64) -> u64 {
        par & 0x0000_FFFF_FFFF_F000
    }
    pub fn attr(par: u64) -> u64 {
        par >> 56
    }
}
