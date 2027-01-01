//! Stub of the EC01 PCIe function API (kernel/pci), as far as EC03 needs it.
//!
//! EC01 is not merged; this trait is the contract EC03 assumes. When EC01 lands, its
//! function handle implements this trait (or an adapter does) and nothing in `dev` changes.
//!
//! Ordering requirements on an implementation:
//! - `write32` to BAR0 is ordered after every earlier `dma_write` (a `dsb st` or
//!   equivalent before the store), so a doorbell never overtakes its descriptor.
//! - `dma_read` observes device writes that completed before the read (`dsb ld`/`dmb`
//!   after the phase-bit read is the implementation's job).
//! - DMA memory is device-coherent (or mapped non-cacheable) and physically contiguous
//!   per allocation.

use core::fmt;

/// Identity and resources of one PCIe function, as EC01 reports them.
pub trait Platform {
    /// Vendor and device id from config space.
    fn pci_ids(&self) -> (u16, u16);
    /// Enable memory decoding and bus mastering for the function.
    fn pci_enable(&mut self);
    /// Enable MSI-X with `vectors` vectors; returns how many were granted.
    fn msix_enable(&mut self, vectors: u16) -> Result<u16, PlatformError>;

    /// 32-bit read from BAR0 at byte offset `off`.
    fn read32(&mut self, off: u32) -> u32;
    /// 32-bit write to BAR0 at byte offset `off` (ordered after earlier DMA writes).
    fn write32(&mut self, off: u32, val: u32);

    /// Allocate zeroed, physically contiguous DMA memory; returns its bus address.
    fn dma_alloc(&mut self, len: usize, align: usize) -> Result<u64, PlatformError>;
    /// Copy from DMA memory at bus address `addr`.
    fn dma_read(&mut self, addr: u64, buf: &mut [u8]);
    /// Copy into DMA memory at bus address `addr`.
    fn dma_write(&mut self, addr: u64, data: &[u8]);

    /// Busy-wait (or yield) for about `us` microseconds.
    fn delay_us(&mut self, us: u32);
    /// Write one line to the serial console.
    fn log(&mut self, args: fmt::Arguments<'_>);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformError {
    NoMemory,
    NoMsix,
}
