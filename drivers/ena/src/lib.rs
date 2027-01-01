//! Tirol EC03: Elastic Network Adapter (ENA) driver.
//!
//! `no_std`, no allocation, no external crates. The driver talks to hardware only through
//! [`platform::Platform`], a stub of the PCIe function API that EC01 will provide (BAR0
//! MMIO, DMA memory, MSI-X, delays). The host model in `tests/model` implements the same
//! trait, which is how the driver is tested without an EC2 instance.
//!
//! Layout: `regs` (register and descriptor layouts), `dev` (reset, admin queue, AENQ,
//! one TX/RX queue pair, MSI-X), `net` (a minimal Ethernet/ARP/IPv4/UDP/DHCP/TCP client
//! over the [`net::Nic`] trait, independent of ENA).
#![no_std]
#![forbid(unsafe_code)]

pub mod dev;
pub mod net;
pub mod platform;
pub mod regs;

pub use dev::{Ena, EnaError, Stats};
pub use platform::Platform;
