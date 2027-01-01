//! Tirol ACPI discovery (AZ03).
//!
//! Allocation-free parsing of the firmware tables an Arm64 server or cloud VM
//! hands the kernel instead of a device tree: RSDP, XSDT, MADT (GICv3
//! distributor and redistributors), GTDT (generic timer), SPCR (serial console)
//! and a structural walk of the DSDT/SSDT namespace that is enough to find the
//! Hyper-V VMBus device. Every table is checksummed and bounds-checked before a
//! field is read; every failure is a named [`Error`].
//!
//! The parser reads physical memory only through [`Phys`], so the same code
//! runs in the guest (identity map, MMU off) and on the host over captured
//! table dumps.
#![cfg_attr(not(test), no_std)]

#[cfg(any(test, feature = "std"))]
pub mod acpidump;
pub mod aml;
pub mod loader;
mod parse;
pub mod report;

pub use parse::*;

#[cfg(test)]
mod tests;
