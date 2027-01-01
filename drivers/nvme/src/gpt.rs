//! GUID Partition Table reader (UEFI Specification 2.10, section 5.3), read-only.
//!
//! Checks the protective MBR, the primary header (signature, revision, size, CRC32, its own
//! LBA, usable range, backup header inside the disk) and the entry array CRC32, then returns
//! the partition whose type GUID matches.

use crate::nvme::Error as IoError;
use crate::BlockIo;

/// EFI system partition type GUID C12A7328-F81F-11D2-BA4B-00A0C93EC93B, on-disk byte order.
pub const ESP: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

const MAX_ENTRIES: u32 = 256;
const BUF: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Io(IoError),
    /// Block size is not 512 or 4096.
    BlockSize,
    /// No 0x55AA signature or no 0xEE protective partition.
    NoProtectiveMbr,
    BadSignature,
    BadHeaderSize,
    BadHeaderCrc,
    /// MyLBA is not 1.
    BadMyLba,
    /// Usable range, entry array or backup header lies outside the disk: a truncated image.
    OutsideDisk,
    BadEntrySize,
    TooManyEntries,
    BadEntriesCrc,
    /// A partition's LBA range is inverted or outside the usable range.
    BadPartition,
    NotFound,
}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        Error::Io(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partition {
    pub index: u32,
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first_lba: u64,
    pub last_lba: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub disk_guid: [u8; 16],
    pub alternate_lba: u64,
    pub first_usable: u64,
    pub last_usable: u64,
    pub entries_lba: u64,
    pub entries: u32,
    pub entry_size: u32,
}

/// IEEE 802.3 CRC-32 (reflected, polynomial 0xEDB88320), as UEFI uses.
pub fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    crc = !crc;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn le64(b: &[u8], o: usize) -> u64 {
    u64::from(le32(b, o)) | (u64::from(le32(b, o + 4)) << 32)
}

/// Read and validate the primary header.
pub fn header<D: BlockIo>(d: &mut D) -> Result<Header, Error> {
    let bs = d.block_size();
    if bs != 512 && bs != 4096 {
        return Err(Error::BlockSize);
    }
    let disk = d.blocks();
    let mut b = [0u8; BUF];
    d.read(0, &mut b[..bs])?;
    let mbr_ok = b[510] == 0x55 && b[511] == 0xaa && (0..4).any(|i| b[446 + 16 * i + 4] == 0xee);
    if !mbr_ok {
        return Err(Error::NoProtectiveMbr);
    }
    d.read(1, &mut b[..bs])?;
    if &b[0..8] != b"EFI PART" {
        return Err(Error::BadSignature);
    }
    let hsize = le32(&b, 12) as usize;
    if le32(&b, 8) != 0x0001_0000 || hsize < 92 || hsize > bs {
        return Err(Error::BadHeaderSize);
    }
    let want = le32(&b, 16);
    let mut h = [0u8; BUF];
    h[..hsize].copy_from_slice(&b[..hsize]);
    h[16..20].fill(0);
    if crc32(&h[..hsize]) != want {
        return Err(Error::BadHeaderCrc);
    }
    if le64(&b, 24) != 1 {
        return Err(Error::BadMyLba);
    }
    let mut disk_guid = [0u8; 16];
    disk_guid.copy_from_slice(&b[56..72]);
    let hdr = Header {
        disk_guid,
        alternate_lba: le64(&b, 32),
        first_usable: le64(&b, 40),
        last_usable: le64(&b, 48),
        entries_lba: le64(&b, 72),
        entries: le32(&b, 80),
        entry_size: le32(&b, 84),
    };
    if hdr.entry_size < 128 || !hdr.entry_size.is_power_of_two() || hdr.entry_size as usize > bs {
        return Err(Error::BadEntrySize);
    }
    if hdr.entries > MAX_ENTRIES {
        return Err(Error::TooManyEntries);
    }
    let array_blocks = (u64::from(hdr.entries) * u64::from(hdr.entry_size)).div_ceil(bs as u64);
    let inside = hdr.alternate_lba < disk
        && hdr.alternate_lba > 1
        && hdr.first_usable <= hdr.last_usable
        && hdr.last_usable < disk
        && hdr.entries_lba >= 2
        && hdr.entries_lba + array_blocks <= hdr.first_usable;
    if !inside {
        return Err(Error::OutsideDisk);
    }
    Ok(hdr)
}

/// Check the entry array CRC and find the first used entry of type `type_guid`.
pub fn find<D: BlockIo>(d: &mut D, hdr: &Header, type_guid: &[u8; 16]) -> Result<Partition, Error> {
    let bs = d.block_size();
    let es = hdr.entry_size as usize;
    let per_block = bs / es;
    let mut crc = 0u32;
    let mut found = None;
    let mut b = [0u8; BUF];
    let mut index = 0u32;
    let mut lba = hdr.entries_lba;
    while index < hdr.entries {
        d.read(lba, &mut b[..bs])?;
        for i in 0..per_block {
            if index == hdr.entries {
                break;
            }
            let e = &b[i * es..(i + 1) * es];
            crc = crc32_update(crc, e);
            let used = e[0..16].iter().any(|&x| x != 0);
            if used {
                let first = le64(e, 32);
                let last = le64(e, 40);
                if first > last || first < hdr.first_usable || last > hdr.last_usable {
                    return Err(Error::BadPartition);
                }
                if found.is_none() && &e[0..16] == type_guid {
                    let mut t = [0u8; 16];
                    t.copy_from_slice(&e[0..16]);
                    let mut u = [0u8; 16];
                    u.copy_from_slice(&e[16..32]);
                    found = Some(Partition {
                        index,
                        type_guid: t,
                        unique_guid: u,
                        first_lba: first,
                        last_lba: last,
                    });
                }
            }
            index += 1;
        }
        lba += 1;
    }
    // The CRC covers entries * entry_size bytes, which is what was fed above.
    let mut h = [0u8; BUF];
    d.read(1, &mut h[..bs])?;
    if crc != le32(&h, 88) {
        return Err(Error::BadEntriesCrc);
    }
    found.ok_or(Error::NotFound)
}

/// A partition seen as a block device of its own, bounded to its LBA range.
pub struct PartDev<'a, D: BlockIo> {
    pub dev: &'a mut D,
    pub first: u64,
    pub blocks: u64,
}

impl<'a, D: BlockIo> PartDev<'a, D> {
    pub fn new(dev: &'a mut D, p: &Partition) -> Self {
        Self {
            dev,
            first: p.first_lba,
            blocks: p.last_lba - p.first_lba + 1,
        }
    }
}

impl<D: BlockIo> BlockIo for PartDev<'_, D> {
    fn block_size(&self) -> usize {
        self.dev.block_size()
    }
    fn blocks(&self) -> u64 {
        self.blocks
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), IoError> {
        let n = (buf.len() / self.block_size()) as u64;
        if lba.checked_add(n).is_none_or(|e| e > self.blocks) {
            return Err(IoError::Range);
        }
        self.dev.read(self.first + lba, buf)
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), IoError> {
        let n = (buf.len() / self.block_size()) as u64;
        if lba.checked_add(n).is_none_or(|e| e > self.blocks) {
            return Err(IoError::Range);
        }
        self.dev.write(self.first + lba, buf)
    }
    fn flush(&mut self) -> Result<(), IoError> {
        self.dev.flush()
    }
}
