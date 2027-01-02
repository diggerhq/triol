//! EC02: a bounded NVMe driver (admin queue, identify, one I/O queue pair, read, write, flush,
//! MSI-X completion signalling), a GPT reader, a read-only FAT32 reader for the EFI system
//! partition, and an import into F01's VFS.
//!
//! The library is `no_std` and host-tested against a model controller (`tests/host.rs`).
//! `src/main.rs` is a private QEMU harness. `src/pci_stub.rs` stands in for EC01's
//! `kernel/pci` until that lands (see README, "Stubs").
#![cfg_attr(not(test), no_std)]

pub mod fat;
pub mod gpt;
pub mod nvme;
pub mod pci_stub;
pub mod regs;
pub mod sha256;
pub mod vfs_import;

/// A logical-block-addressed device. `nvme::Nvme` implements it; tests use memory disks.
pub trait BlockIo {
    /// Bytes per logical block (512 or 4096 on the devices this driver accepts).
    fn block_size(&self) -> usize;
    /// Device length in blocks.
    fn blocks(&self) -> u64;
    /// Read `buf.len()` bytes (a non-zero multiple of the block size) starting at `lba`.
    /// On `Err` the contents of `buf` are unspecified and must not be used as data.
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), nvme::Error>;
    /// Write `buf.len()` bytes (a non-zero multiple of the block size) starting at `lba`.
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), nvme::Error>;
    /// Make completed writes durable.
    fn flush(&mut self) -> Result<(), nvme::Error>;
}
