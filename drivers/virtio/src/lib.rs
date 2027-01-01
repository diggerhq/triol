//! F09: one bounded virtio-blk transport (virtio-mmio v2, split queue, polled), the Tirol
//! work volume format and the guest side of the host-mediated job I/O protocol.
//!
//! The library is `no_std` and host-tested. `src/main.rs` is a private QEMU harness.
#![cfg_attr(not(test), no_std)]

pub mod blk;
pub mod job;
pub mod mmio;
pub mod sha256;
pub mod volume;

/// Bytes per virtio-blk sector. The volume format uses the same unit.
pub const SECTOR: usize = 512;

/// A sector-addressed block device. `Blk` implements it over virtio; tests use memory disks.
pub trait BlockIo {
    /// Device length in sectors.
    fn sectors(&self) -> u64;
    /// True if the device refuses writes.
    fn read_only(&self) -> bool;
    /// Read `buf.len()` bytes (a multiple of [`SECTOR`]) starting at `sector`.
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), blk::Error>;
    /// Write `buf.len()` bytes (a multiple of [`SECTOR`]) starting at `sector`.
    fn write(&mut self, sector: u64, buf: &[u8]) -> Result<(), blk::Error>;
    /// Make completed writes durable.
    fn flush(&mut self) -> Result<(), blk::Error>;
}

/// Fault-injection hooks the job harness uses to exercise recovery on a real device.
pub trait Diag: BlockIo {
    /// Post a write and reset the device before it completes. Leaves the device needing `recover`.
    fn reset_during_write(&mut self, sector: u64, buf: &[u8]) -> Result<(), blk::Error>;
    /// Reset and re-initialise the device.
    fn recover(&mut self) -> Result<(), blk::Error>;
    /// Read without the driver's capacity check.
    fn read_unchecked(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), blk::Error>;
    /// Write without the driver's capacity and read-only checks.
    fn write_unchecked(&mut self, sector: u64, buf: &[u8]) -> Result<(), blk::Error>;
}

impl<R: mmio::Regs> Diag for blk::Blk<R> {
    fn reset_during_write(&mut self, sector: u64, buf: &[u8]) -> Result<(), blk::Error> {
        self.diag_reset_during_write(sector, buf)
    }
    fn recover(&mut self) -> Result<(), blk::Error> {
        blk::Blk::recover(self)
    }
    fn read_unchecked(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), blk::Error> {
        self.diag_read_unchecked(sector, buf)
    }
    fn write_unchecked(&mut self, sector: u64, buf: &[u8]) -> Result<(), blk::Error> {
        self.diag_write_unchecked(sector, buf)
    }
}
