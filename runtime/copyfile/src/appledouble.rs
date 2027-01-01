//! AppleDouble ("._name") packing of FinderInfo, extended attributes and the resource fork,
//! in the layout copyfile's PACK writes. Pure: callers do the I/O.
//!
//! Layout (all integers big-endian):
//!
//! ```text
//!   0  u32 magic 0x00051607      4  u32 version 0x00020000     8  16 bytes "Mac OS X        "
//!  24  u16 entry count = 2
//!  26  entry 0: u32 type 9 (FinderInfo), u32 offset 50, u32 length (FinderInfo + attr area)
//!  38  entry 1: u32 type 2 (resource fork), u32 offset, u32 length
//!  50  32 bytes FinderInfo        82  2 bytes pad
//!  84  u32 'ATTR'  u32 debug tag 0  u32 total size  u32 data start  u32 data length
//! 104  3 x u32 reserved   116 u16 flags 0   118 u16 attribute count
//! 120  entries: u32 offset, u32 length, u16 flags 0, u8 name length (with NUL), name, NUL,
//!      zero padding to a multiple of 4
//!      attribute data, back to back, in entry order
//!      resource fork
//! ```

use crate::sys::{err, errno, Result};
use alloc::vec::Vec;

pub const ADH_MAGIC: u32 = 0x0005_1607;
pub const ADH_VERSION: u32 = 0x0002_0000;
pub const ADH_FILLER: &[u8; 16] = b"Mac OS X        ";
pub const AD_FINDERINFO: u32 = 9;
pub const AD_RESOURCE: u32 = 2;
pub const ATTR_MAGIC: u32 = 0x4154_5452; // "ATTR"
pub const FINFO_OFFSET: usize = 50;
pub const FINFO_LEN: usize = 32;
/// Size of the AppleDouble header plus the ATTR header: where the first entry starts.
pub const ATTR_HDR_LEN: usize = 120;
/// Largest header (AppleDouble + ATTR header + entries) copyfile reads or writes.
pub const MAX_HDR: usize = 65536 + 18;
/// Longest name length byte (including the NUL).
pub const MAX_NAMELEN: usize = 128;
/// AppleDouble header length copyfile accepts at minimum (the header without its pad).
const MIN_FILE: usize = 82;

/// Bytes one entry takes, given its name length including the NUL.
pub fn entry_len(namelen: usize) -> usize {
    (11 + namelen + 3) & !3
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

fn get32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn get16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

/// Sorts xattr names the way PACK orders them: `strcmp` order.
pub fn sort_names(names: &mut [Vec<u8>]) {
    #[cfg(not(feature = "no-sort"))]
    names.sort();
    #[cfg(feature = "no-sort")]
    let _ = names;
}

/// Builds an AppleDouble file. `attrs` are (name, value) in the order they are to be written
/// (sorted by the caller with `sort_names`), without FinderInfo and the resource fork.
/// `finfo` is all zeros when the source has none; `rsrc` is the resource fork, if any.
pub fn pack(finfo: &[u8; FINFO_LEN], attrs: &[(Vec<u8>, Vec<u8>)], rsrc: &[u8]) -> Result<Vec<u8>> {
    let mut data_start = ATTR_HDR_LEN;
    for (name, _) in attrs {
        data_start += entry_len((name.len() + 1).min(MAX_NAMELEN));
    }
    if data_start > MAX_HDR {
        return err(errno::EINVAL);
    }
    let data_len: usize = attrs.iter().map(|(_, v)| v.len()).sum();
    let rsrc_off = data_start + data_len;
    if rsrc_off + rsrc.len() > u32::MAX as usize {
        return err(errno::EINVAL);
    }
    let mut b = alloc::vec![0u8; rsrc_off + rsrc.len()];

    put32(&mut b, 0, ADH_MAGIC);
    put32(&mut b, 4, ADH_VERSION);
    b[8..24].copy_from_slice(ADH_FILLER);
    put16(&mut b, 24, 2);
    put32(&mut b, 26, AD_FINDERINFO);
    put32(&mut b, 30, FINFO_OFFSET as u32);
    put32(&mut b, 34, (rsrc_off - FINFO_OFFSET) as u32);
    put32(&mut b, 38, AD_RESOURCE);
    put32(&mut b, 42, rsrc_off as u32);
    put32(&mut b, 46, rsrc.len() as u32);
    b[FINFO_OFFSET..FINFO_OFFSET + FINFO_LEN].copy_from_slice(finfo);

    put32(&mut b, 84, ATTR_MAGIC);
    put32(&mut b, 88, 0);
    put32(&mut b, 92, rsrc_off as u32);
    put32(&mut b, 96, data_start as u32);
    put32(&mut b, 100, data_len as u32);
    put16(&mut b, 116, 0);
    put16(&mut b, 118, attrs.len() as u16);

    let mut at = ATTR_HDR_LEN;
    let mut data_at = data_start;
    for (name, value) in attrs {
        let namelen = (name.len() + 1).min(MAX_NAMELEN);
        // A zero-length value keeps offset and length 0, as copyfile writes it.
        if !value.is_empty() {
            put32(&mut b, at, data_at as u32);
            put32(&mut b, at + 4, value.len() as u32);
            b[data_at..data_at + value.len()].copy_from_slice(value);
            data_at += value.len();
        }
        b[at + 10] = namelen as u8;
        let n = name.len().min(namelen - 1);
        b[at + 11..at + 11 + n].copy_from_slice(&name[..n]);
        at += entry_len(namelen);
    }
    b[rsrc_off..].copy_from_slice(rsrc);
    Ok(b)
}

/// What an AppleDouble file holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unpacked {
    /// (name, value) in entry order, including `com.apple.acl.text` and quarantine if present.
    pub attrs: Vec<(Vec<u8>, Vec<u8>)>,
    /// FinderInfo, when not all zeros.
    pub finfo: Option<[u8; FINFO_LEN]>,
    /// Resource fork, when present and not empty.
    pub rsrc: Option<Vec<u8>>,
}

/// Parses an AppleDouble file with the checks copyfile's UNPACK makes. Malformed input is EINVAL.
pub fn unpack(file: &[u8]) -> Result<Unpacked> {
    let hdr = &file[..file.len().min(MAX_HDR)];
    if hdr.len() < MIN_FILE
        || get32(hdr, 0) != ADH_MAGIC
        || get32(hdr, 4) != ADH_VERSION
        || get16(hdr, 24) != 2
        || get32(hdr, 26) != AD_FINDERINFO
    {
        return err(errno::EINVAL);
    }
    let fi_off = get32(hdr, 30) as usize;
    let fi_len = get32(hdr, 34) as usize;
    let mut out = Unpacked::default();

    if fi_len > FINFO_LEN {
        if hdr.len() < ATTR_HDR_LEN || get32(hdr, 84) != ATTR_MAGIC {
            return err(errno::EINVAL);
        }
        let count = get16(hdr, 118) as usize;
        let mut at = ATTR_HDR_LEN;
        for _ in 0..count {
            // The fixed part plus the first name byte must be inside the header buffer.
            if at + 12 > hdr.len() {
                return err(errno::EINVAL);
            }
            let off = get32(hdr, at) as usize;
            let len = get32(hdr, at + 4) as usize;
            let namelen = hdr[at + 10] as usize;
            if !(2..=MAX_NAMELEN).contains(&namelen)
                || at + 11 + namelen > hdr.len()
                || hdr[at + 11 + namelen - 1] != 0
            {
                return err(errno::EINVAL);
            }
            let name = hdr[at + 11..at + 11 + namelen - 1].to_vec();
            let value = match off.checked_add(len) {
                Some(end) if end <= file.len() => file[off..end].to_vec(),
                _ => return err(errno::EINVAL),
            };
            out.attrs.push((name, value));
            at += entry_len(namelen);
        }
    }

    if fi_off + FINFO_LEN > hdr.len() {
        return err(errno::EINVAL);
    }
    let mut fi = [0u8; FINFO_LEN];
    fi.copy_from_slice(&hdr[fi_off..fi_off + FINFO_LEN]);
    if fi != [0u8; FINFO_LEN] {
        out.finfo = Some(fi);
    }

    let r_type = get32(hdr, 38);
    let r_off = get32(hdr, 42) as usize;
    let r_len = get32(hdr, 46) as usize;
    if r_type == AD_RESOURCE && r_len > 0 {
        match r_off.checked_add(r_len) {
            Some(end) if end <= file.len() => out.rsrc = Some(file[r_off..end].to_vec()),
            _ => return err(errno::EINVAL),
        }
    }
    Ok(out)
}
