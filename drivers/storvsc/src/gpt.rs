//! Read-only GPT (UEFI 2.10 §5.3): primary header at LBA 1 and its entry array, both CRC32
//! checked, every LBA checked against the device. The backup header is not read.

use crate::{get_u32, get_u64, BlockDevice, Error};

pub const SIGNATURE: &[u8; 8] = b"EFI PART";
pub const MAX_PARTS: usize = 128;
/// Largest block the GPT code handles.
pub const MAX_BLOCK: usize = 4096;

/// EFI System Partition type GUID C12A7328-F81F-11D2-BA4B-00A0C93EC93B in wire order.
pub const ESP_TYPE: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

/// CRC-32 (IEEE 802.3, reflected, init and final xor 0xffffffff), bitwise.
pub fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

pub fn crc32(data: &[u8]) -> u32 {
    !crc32_update(!0, data)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partition {
    pub index: u32,
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    /// Inclusive LBA range, as GPT stores it.
    pub first_lba: u64,
    pub last_lba: u64,
    pub attrs: u64,
}

impl Partition {
    pub fn blocks(&self) -> u64 {
        self.last_lba - self.first_lba + 1
    }
}

#[derive(Clone, Debug)]
pub struct Gpt {
    pub disk_guid: [u8; 16],
    pub first_usable: u64,
    pub last_usable: u64,
    pub parts: [Option<Partition>; MAX_PARTS],
}

impl Gpt {
    pub fn find(&self, type_guid: &[u8; 16]) -> Option<Partition> {
        self.parts
            .iter()
            .flatten()
            .find(|p| &p.type_guid == type_guid)
            .copied()
    }
}

/// Read and check the primary GPT of `dev`.
pub fn read(dev: &mut dyn BlockDevice) -> Result<Gpt, Error> {
    let bs = dev.block_size() as usize;
    if !(512..=MAX_BLOCK).contains(&bs) || !bs.is_power_of_two() {
        return Err(Error::Unsupported("gpt_block_size"));
    }
    let blocks = dev.blocks();
    if blocks < 3 {
        return Err(Error::Corrupt("gpt: disk too small"));
    }
    let mut b = [0u8; MAX_BLOCK];
    let blk = &mut b[..bs];
    dev.read(1, blk)?;
    if &blk[0..8] != SIGNATURE {
        return Err(Error::Corrupt("gpt: no signature"));
    }
    let hsize = get_u32(blk, 12) as usize;
    if hsize < 92 || hsize > bs {
        return Err(Error::Corrupt("gpt: header size"));
    }
    let want = get_u32(blk, 16);
    let mut h = [0u8; MAX_BLOCK];
    h[..hsize].copy_from_slice(&blk[..hsize]);
    h[16..20].fill(0);
    if crc32(&h[..hsize]) != want {
        return Err(Error::Corrupt("gpt: header crc"));
    }
    if get_u64(blk, 24) != 1 {
        return Err(Error::Corrupt("gpt: my_lba"));
    }
    let first_usable = get_u64(blk, 40);
    let last_usable = get_u64(blk, 48);
    if first_usable > last_usable || last_usable >= blocks {
        return Err(Error::Corrupt("gpt: usable range"));
    }
    let mut disk_guid = [0u8; 16];
    disk_guid.copy_from_slice(&blk[56..72]);
    let entries_lba = get_u64(blk, 72);
    let count = get_u32(blk, 80) as usize;
    let esize = get_u32(blk, 84) as usize;
    let ecrc = get_u32(blk, 88);
    if esize < 128 || !esize.is_power_of_two() || esize > bs {
        return Err(Error::Corrupt("gpt: entry size"));
    }
    if count > MAX_PARTS {
        return Err(Error::Unsupported("gpt_too_many_entries"));
    }
    let bytes = count * esize;
    let eblocks = bytes.div_ceil(bs) as u64;
    match entries_lba.checked_add(eblocks) {
        Some(end) if entries_lba >= 2 && end <= blocks => {}
        _ => return Err(Error::Corrupt("gpt: entry array range")),
    }
    let mut parts = [None; MAX_PARTS];
    let mut crc = !0u32;
    let mut idx = 0usize;
    for k in 0..eblocks {
        dev.read(entries_lba + k, blk)?;
        let mut off = 0;
        while off + esize <= bs && idx < count {
            let e = &blk[off..off + esize];
            crc = crc32_update(crc, e);
            let mut t = [0u8; 16];
            t.copy_from_slice(&e[0..16]);
            if t != [0u8; 16] {
                let mut u = [0u8; 16];
                u.copy_from_slice(&e[16..32]);
                let first = get_u64(e, 32);
                let last = get_u64(e, 40);
                if first > last || first < first_usable || last > last_usable {
                    return Err(Error::Corrupt("gpt: partition range"));
                }
                parts[idx] = Some(Partition {
                    index: idx as u32,
                    type_guid: t,
                    unique_guid: u,
                    first_lba: first,
                    last_lba: last,
                    attrs: get_u64(e, 48),
                });
            }
            idx += 1;
            off += esize;
        }
    }
    if !crc != ecrc {
        return Err(Error::Corrupt("gpt: entry array crc"));
    }
    Ok(Gpt {
        disk_guid,
        first_usable,
        last_usable,
        parts,
    })
}

/// A partition as a block device of its own (LBAs relative to its start).
pub struct PartDev<'a> {
    pub dev: &'a mut dyn BlockDevice,
    pub part: Partition,
}

impl BlockDevice for PartDev<'_> {
    fn block_size(&self) -> u32 {
        self.dev.block_size()
    }
    fn blocks(&self) -> u64 {
        self.part.blocks()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        let n = buf.len() as u64 / self.dev.block_size() as u64;
        match lba.checked_add(n) {
            Some(e) if e <= self.part.blocks() => self.dev.read(self.part.first_lba + lba, buf),
            _ => Err(Error::Range),
        }
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), Error> {
        let n = buf.len() as u64 / self.dev.block_size() as u64;
        match lba.checked_add(n) {
            Some(e) if e <= self.part.blocks() => self.dev.write(self.part.first_lba + lba, buf),
            _ => Err(Error::Range),
        }
    }
    fn flush(&mut self) -> Result<(), Error> {
        self.dev.flush()
    }
}
