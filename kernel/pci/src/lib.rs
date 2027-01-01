//! Tirol PCIe host bridge discovery and enumeration (EC01).
//!
//! Finds the PCIe host bridge from ACPI (MCFG for the ECAM window, the host
//! bridge device's `_CRS` in the DSDT for the bus range and the memory and
//! I/O windows), walks ECAM config space across bridges, numbers the buses,
//! sizes every BAR, places BARs and bridge windows inside the host windows,
//! and reads each function's MSI-X capability. Drivers (EC02 NVMe, EC03 ENA)
//! take a [`Function`] from the [`Topology`] and program MSI-X through
//! [`msix`].
//!
//! No allocation, no unsafe: config space is reached only through the
//! [`Config`] trait and firmware tables only through [`tables::Phys`], so the
//! same code runs in the guest (ECAM, MMU off) and in host tests (a model).
#![cfg_attr(not(test), no_std)]

pub mod aml;
pub mod config;
pub mod crs;
pub mod enumerate;
mod error;
pub mod gic;
pub mod host;
pub mod irq;
pub mod msix;
pub mod report;
pub mod tables;

pub use config::{Bdf, Config};
pub use enumerate::{enumerate, Bar, BarKind, Bridge, Function, Topology, Window};
pub use error::{Error, Kind};
pub use host::{host_bridge, HostBridge, Mcfg};

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
