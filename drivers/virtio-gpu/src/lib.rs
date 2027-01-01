//! M01: virtio-gpu driver for the Tirol kernel.
//!
//! 2D scanout and resources, capability sets, context creation for Venus (Vulkan) and
//! cross-domain, guest and host blob resources, and blob mapping into guest tasks through
//! K02's Mach VM interface (stubbed in [`vm`] until K02 merges).
//!
//! Runs on F09's virtio-mmio transport or on virtio-pci ([`transport`]). The library is
//! `no_std` and host-tested; `src/main.rs` is a private QEMU harness.
#![cfg_attr(not(test), no_std)]

pub mod gpu;
pub mod pci;
pub mod proto;
pub mod transport;
pub mod vm;

/// The test pattern the harness scans out; `tools/grade.py` recomputes it independently.
/// Bytes are B, G, R, X (`FORMAT_B8G8R8X8`).
pub fn pattern(x: u32, y: u32) -> [u8; 4] {
    let r = (x & 0xff) as u8;
    let g = (y & 0xff) as u8;
    let b = ((x.wrapping_mul(3) ^ y.wrapping_mul(5)) & 0xff) as u8;
    [b, g, r, 0xff]
}
