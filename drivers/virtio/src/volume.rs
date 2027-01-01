//! Tirol work volume (TWV1): the on-disk format of base, input and scratch volumes.
//!
//! Sector 0 is the header; `tools/twv.py` is an independent Python implementation.
//!
//! | Bytes | Field |
//! |---|---|
//! | 0..8 | magic `TIROLVOL` |
//! | 8..12 | version, le32 = 1 |
//! | 12..16 | kind, le32: 1 base, 2 input, 3 scratch |
//! | 16..32 | id: first 16 bytes of the payload digest (base, input) or the run nonce (scratch) |
//! | 32..40 | volume length in sectors including the header, le64 |
//! | 40..44 | entry count, le32 (0 for scratch) |
//! | 48..80 | SHA-256 of sectors 1..length (zero for scratch) |
//! | 480..512 | SHA-256 of bytes 0..480 |
//!
//! Entries (64 bytes each) start at sector 1: name (40 bytes, NUL padded, 1..=39 bytes of
//! `[a-z0-9._-]` other than `.` and `..`, strictly ascending), byte offset le64 (sector aligned), length le64, 8 zero
//! bytes. File data follows the table in entry order, each file starting on a sector.

use crate::blk::Error as IoErr;
use crate::sha256::{digest, Sha256};
use crate::{BlockIo, SECTOR};

pub const MAGIC: &[u8; 8] = b"TIROLVOL";
pub const VERSION: u32 = 1;
pub const ENTRY: usize = 64;
pub const NAME_MAX: usize = 39;
pub const MAX_ENTRIES: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Base = 1,
    Input = 2,
    Scratch = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolError {
    Io(IoErr),
    Magic,
    Version(u32),
    HeaderDigest,
    Kind(u32),
    /// The header claims more sectors than the device has (a truncated image).
    Truncated {
        claims: u64,
        device: u64,
    },
    Entries,
    Name,
    Layout,
    PayloadDigest,
    Id,
}

impl From<IoErr> for VolError {
    fn from(e: IoErr) -> Self {
        VolError::Io(e)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Volume {
    pub kind: Kind,
    pub id: [u8; 16],
    pub sectors: u64,
    pub entries: u32,
    pub payload: [u8; 32],
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub name: [u8; 40],
    pub name_len: usize,
    pub offset: u64,
    pub len: u64,
}

impl Entry {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn le64(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[..8]);
    u64::from_le_bytes(a)
}

pub fn valid_name(n: &[u8]) -> bool {
    !n.is_empty()
        && n != b"."
        && n != b".."
        && n.len() <= NAME_MAX
        && n.iter()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

fn table_sectors(entries: u32) -> u64 {
    (entries as u64 * ENTRY as u64).div_ceil(SECTOR as u64)
}

/// Build a scratch header for a run nonce (the host normally writes it; tests use this).
pub fn scratch_header(nonce: &[u8; 16], sectors: u64) -> [u8; SECTOR] {
    let mut h = [0u8; SECTOR];
    h[0..8].copy_from_slice(MAGIC);
    h[8..12].copy_from_slice(&VERSION.to_le_bytes());
    h[12..16].copy_from_slice(&(Kind::Scratch as u32).to_le_bytes());
    h[16..32].copy_from_slice(nonce);
    h[32..40].copy_from_slice(&sectors.to_le_bytes());
    let d = digest(&h[..480]);
    h[480..].copy_from_slice(&d);
    h
}

/// Parse and check sector 0. With `verify`, also hash the whole payload and check the table.
pub fn open<D: BlockIo>(dev: &mut D, verify: bool) -> Result<Volume, VolError> {
    let mut h = [0u8; SECTOR];
    dev.read(0, &mut h)?;
    if &h[0..8] != MAGIC {
        return Err(VolError::Magic);
    }
    if digest(&h[..480]) != h[480..512] {
        return Err(VolError::HeaderDigest);
    }
    let v = le32(&h[8..]);
    if v != VERSION {
        return Err(VolError::Version(v));
    }
    let kind = match le32(&h[12..]) {
        1 => Kind::Base,
        2 => Kind::Input,
        3 => Kind::Scratch,
        k => return Err(VolError::Kind(k)),
    };
    let mut id = [0u8; 16];
    id.copy_from_slice(&h[16..32]);
    let sectors = le64(&h[32..]);
    let entries = le32(&h[40..]);
    let mut payload = [0u8; 32];
    payload.copy_from_slice(&h[48..80]);
    if h[44..48] != [0; 4] || h[80..480].iter().any(|&b| b != 0) {
        return Err(VolError::Layout);
    }
    if sectors > dev.sectors() {
        return Err(VolError::Truncated {
            claims: sectors,
            device: dev.sectors(),
        });
    }
    if sectors < 2 {
        return Err(VolError::Layout);
    }
    let vol = Volume {
        kind,
        id,
        sectors,
        entries,
        payload,
    };
    if kind == Kind::Scratch {
        if entries != 0 || payload != [0; 32] {
            return Err(VolError::Layout);
        }
        return Ok(vol);
    }
    if entries > MAX_ENTRIES || 1 + table_sectors(entries) > sectors {
        return Err(VolError::Entries);
    }
    if payload[..16] != id {
        return Err(VolError::Id);
    }
    if verify {
        let mut s = Sha256::new();
        let mut buf = [0u8; SECTOR];
        for sec in 1..sectors {
            dev.read(sec, &mut buf)?;
            s.update(&buf);
        }
        if s.finish() != payload {
            return Err(VolError::PayloadDigest);
        }
        let mut next = (1 + table_sectors(entries)) * SECTOR as u64;
        let mut prev: Option<Entry> = None;
        for i in 0..entries {
            let e = entry(dev, &vol, i)?;
            if let Some(p) = prev {
                if p.name() >= e.name() {
                    return Err(VolError::Name);
                }
            }
            if e.offset != next || e.offset % SECTOR as u64 != 0 {
                return Err(VolError::Layout);
            }
            next = e.offset + e.len.div_ceil(SECTOR as u64) * SECTOR as u64;
            if next > sectors * SECTOR as u64 {
                return Err(VolError::Layout);
            }
            prev = Some(e);
        }
        if next != sectors * SECTOR as u64 {
            return Err(VolError::Layout);
        }
    }
    Ok(vol)
}

pub fn entry<D: BlockIo>(dev: &mut D, vol: &Volume, i: u32) -> Result<Entry, VolError> {
    if i >= vol.entries {
        return Err(VolError::Entries);
    }
    let off = i as usize * ENTRY;
    let mut buf = [0u8; SECTOR];
    dev.read(1 + (off / SECTOR) as u64, &mut buf)?;
    let r = &buf[off % SECTOR..off % SECTOR + ENTRY];
    let name_len = r[..40].iter().position(|&b| b == 0).ok_or(VolError::Name)?;
    if !valid_name(&r[..name_len]) || r[name_len..40].iter().any(|&b| b != 0) || r[56..64] != [0; 8]
    {
        return Err(VolError::Name);
    }
    let mut name = [0u8; 40];
    name.copy_from_slice(&r[..40]);
    let (offset, len) = (le64(&r[40..]), le64(&r[48..]));
    let end = offset.checked_add(len).ok_or(VolError::Layout)?;
    if end > vol.sectors * SECTOR as u64
        || offset < (1 + table_sectors(vol.entries)) * SECTOR as u64
    {
        return Err(VolError::Layout);
    }
    Ok(Entry {
        name,
        name_len,
        offset,
        len,
    })
}

pub fn find<D: BlockIo>(dev: &mut D, vol: &Volume, name: &[u8]) -> Result<Option<Entry>, VolError> {
    for i in 0..vol.entries {
        let e = entry(dev, vol, i)?;
        if e.name() == name {
            return Ok(Some(e));
        }
    }
    Ok(None)
}

/// Read `buf.len()` bytes of a file starting at byte `pos`; the range must lie inside it.
pub fn read_at<D: BlockIo>(
    dev: &mut D,
    e: &Entry,
    pos: u64,
    buf: &mut [u8],
) -> Result<(), VolError> {
    let end = pos.checked_add(buf.len() as u64).ok_or(VolError::Layout)?;
    if end > e.len {
        return Err(VolError::Layout);
    }
    let mut sec = [0u8; SECTOR];
    let mut done = 0usize;
    while done < buf.len() {
        let abs = e.offset + pos + done as u64;
        let within = (abs % SECTOR as u64) as usize;
        dev.read(abs / SECTOR as u64, &mut sec)?;
        let n = (SECTOR - within).min(buf.len() - done);
        buf[done..done + n].copy_from_slice(&sec[within..within + n]);
        done += n;
    }
    Ok(())
}
