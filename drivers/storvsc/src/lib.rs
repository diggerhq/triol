//! Tirol storvsc (ticket AZ06): the Hyper-V synthetic SCSI client over VMBus, a block-device
//! view for F01's VFS, and the read-only GPT and FAT32 code that finds and hashes a file on
//! the OS disk.
//!
//! Layers: `proto` (VSTOR packet and SRB layout), `scsi` (CDBs and sense), `storvsc` (the
//! driver over a `Transport` and a `Dma` bounce buffer), `gpt`, `fat`, `sha256`.
//! Host tests drive the driver against an independent host model in `tests/model`.
#![cfg_attr(not(test), no_std)]

pub mod fat;
pub mod gpt;
pub mod proto;
pub mod scsi;
pub mod sha256;
pub mod storvsc;

pub use storvsc::{Stats, Storvsc};

/// Bound on every poll loop. No loop in the driver is unbounded.
pub const POLL_LIMIT: u32 = 1_000_000;

/// Hyper-V page size: PFNs in GPA ranges are in 4 KiB units whatever the guest page size.
pub const HV_PAGE: usize = 4096;

/// VMBus packet types the driver sends or accepts (VMBus ring descriptor `type`).
pub const PKT_DATA_INBAND: u16 = 6;
pub const PKT_DATA_GPA_DIRECT: u16 = 9;
pub const PKT_COMP: u16 = 11;

/// One packet taken from the channel's inbound ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    pub kind: u16,
    pub trans_id: u64,
    /// Payload bytes copied into the caller's buffer.
    pub len: usize,
}

/// What storvsc needs from an open VMBus channel.
///
/// STUB (AZ05): `tirol-vmbus` (PR #89) has in-band send and receive but no GPA-direct send;
/// the kernel adapter over `Vmbus` + `Channel` is written when that lands. Tests use the
/// host model in `tests/model`.
pub trait Transport {
    /// One in-band packet (type 6) with completion requested.
    fn send_inband(&mut self, trans_id: u64, payload: &[u8]) -> Result<(), Error>;
    /// One GPA-direct packet (type 9) with completion requested and a single range of
    /// `byte_count` bytes starting `byte_offset` bytes into the first page of `pfns`.
    fn send_gpa_direct(
        &mut self,
        trans_id: u64,
        byte_offset: u32,
        byte_count: u32,
        pfns: &[u64],
        payload: &[u8],
    ) -> Result<(), Error>;
    /// Next packet, if any. A packet larger than `buf` is an error.
    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error>;
    /// Called once per iteration of every bounded poll loop.
    fn relax(&mut self) {
        core::hint::spin_loop();
    }
}

/// A bounce buffer the host may read and write: physically contiguous, 4 KiB aligned.
pub trait Dma {
    fn gpa(&self) -> u64;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn read(&self, off: usize, out: &mut [u8]);
    fn write(&self, off: usize, src: &[u8]);
    fn fill(&self, off: usize, len: usize, byte: u8);
}

/// A logical-block-addressed device, as F01's VFS consumes it.
pub trait BlockDevice {
    /// Bytes per logical block.
    fn block_size(&self) -> u32;
    /// Device length in blocks.
    fn blocks(&self) -> u64;
    /// Read `buf.len()` bytes (a multiple of the block size) starting at `lba`.
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error>;
    /// Write `buf.len()` bytes (a multiple of the block size) starting at `lba`.
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), Error>;
    /// Make completed writes durable.
    fn flush(&mut self) -> Result<(), Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The VMBus channel failed (ring broken, full, too small a buffer).
    Transport(&'static str),
    Timeout(&'static str),
    /// The host accepted none of the VSTOR protocol versions offered.
    VersionRejected,
    /// The VSTOR packet status was not zero.
    VstorStatus {
        op: u32,
        status: u32,
    },
    /// A completion whose request id is not the one in flight; dropped and counted.
    BadRequestId {
        want: u64,
        got: u64,
    },
    /// A completion for the request in flight that is too short or of the wrong operation.
    BadCompletion(&'static str),
    /// The SRB or SCSI status was not success. `sense_key` is 0xff without sense data.
    Scsi {
        srb: u8,
        scsi: u8,
        sense_key: u8,
        asc: u8,
        ascq: u8,
    },
    /// The host moved fewer (or more) bytes than requested; no data is returned.
    ShortTransfer {
        want: u32,
        got: u32,
    },
    /// The host removed the device.
    Removed,
    /// LBA range outside the device, or a length that is not a whole number of blocks.
    Range,
    /// A device or disk property outside what this driver supports.
    BadDevice(&'static str),
    /// GPT or FAT structure fails a check.
    Corrupt(&'static str),
    NotFound,
    /// An entry point this ticket does not implement; reported as `T0 UNSUPPORTED <what>`.
    Unsupported(&'static str),
}

impl Error {
    /// Short name for `T0` lines, `[0-9a-z_]{1,32}`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Transport(_) => "transport",
            Error::Timeout(_) => "timeout",
            Error::VersionRejected => "version_rejected",
            Error::VstorStatus { .. } => "vstor_status",
            Error::BadRequestId { .. } => "bad_request_id",
            Error::BadCompletion(_) => "bad_completion",
            Error::Scsi { .. } => "scsi_error",
            Error::ShortTransfer { .. } => "short_transfer",
            Error::Removed => "removed",
            Error::Range => "range",
            Error::BadDevice(_) => "bad_device",
            Error::Corrupt(_) => "corrupt",
            Error::NotFound => "not_found",
            Error::Unsupported(w) => w,
        }
    }
}

/// Little-endian helpers over a message buffer.
pub fn get_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
pub fn get_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
pub fn get_u64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}
pub fn put_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Find the EFI System Partition on `dev`'s GPT and hash the file at `path` in it:
/// returns (size, SHA-256). This is the AZ06 positive check on the OS disk.
pub fn hash_esp_file(dev: &mut dyn BlockDevice, path: &str) -> Result<(u64, [u8; 32]), Error> {
    let g = gpt::read(dev)?;
    let part = g.find(&gpt::ESP_TYPE).ok_or(Error::NotFound)?;
    let mut pd = gpt::PartDev { dev, part };
    let mut fs = fat::Fat32::open(&mut pd)?;
    let e = fs.lookup(path)?;
    let mut h = sha256::Sha256::new();
    let n = fs.read_file(&e, &mut |b| h.update(b))?;
    Ok((n, h.finish()))
}
