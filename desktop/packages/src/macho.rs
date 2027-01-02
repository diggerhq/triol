//! CPU slice selection. This profile runs thin 64-bit little-endian arm64 executables that
//! are not arm64e (docs/contracts.md). A universal (`fat`) file is checked whole — header,
//! alignment, bounds, overlap, duplicates, and that every slice's own Mach-O header agrees
//! with its fat entry — and then the arm64 slice is returned as a byte range, unchanged.
use crate::bytes::{be32, le32};
use crate::{Error, Result};
use core::ops::Range;

pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;
pub const CPU_SUBTYPE_MASK: u32 = 0xff00_0000;
pub const CPU_SUBTYPE_ARM64_ALL: u32 = 0;
pub const CPU_SUBTYPE_ARM64_V8: u32 = 1;
pub const CPU_SUBTYPE_ARM64E: u32 = 2;
pub const MAX_FAT_ARCHS: usize = 16;
const MH_MAGIC_64: u32 = 0xfeed_facf;
/// Expected Mach-O file type. Selection alone confers no load authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CodeKind {
    Executable = 2,
    Dylib = 6,
    Bundle = 8,
}
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;

/// The selected slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice {
    pub range: Range<usize>,
    pub cputype: u32,
    pub subtype: u32,
    /// Index in the fat table, or None for a thin file.
    pub fat_index: Option<usize>,
}

/// (cputype, subtype) of a 64-bit little-endian Mach-O header, or a refusal.
fn header(b: &[u8]) -> Result<(u32, u32)> {
    if b.len() < 4 {
        return Err(Error::Size("mach-o header"));
    }
    match le32(b, 0)? {
        MH_MAGIC_64 => {}
        0xfeed_face | 0xcefa_edfe => return Err(Error::NoSlice("32-bit mach-o")),
        0xcffa_edfe => return Err(Error::NoSlice("big-endian mach-o")),
        _ => return Err(Error::Malformed("mach-o magic")),
    }
    if b.len() < 32 {
        return Err(Error::Size("mach-o header"));
    }
    Ok((le32(b, 4)?, le32(b, 8)?))
}

fn suitable(cputype: u32, subtype: u32) -> Result<()> {
    if cputype != CPU_TYPE_ARM64 {
        return Err(Error::NoSlice("no arm64 slice"));
    }
    match subtype & !CPU_SUBTYPE_MASK {
        CPU_SUBTYPE_ARM64_ALL | CPU_SUBTYPE_ARM64_V8 => Ok(()),
        CPU_SUBTYPE_ARM64E => Err(Error::NoSlice("arm64e only")),
        _ => Err(Error::NoSlice("arm64 subtype")),
    }
}

/// Final checks on the chosen thin image: the expected file type and load command bounds.
fn check_code(b: &[u8], kind: CodeKind) -> Result<()> {
    if le32(b, 12)? != kind as u32 {
        return Err(Error::Unsupported(if kind == CodeKind::Executable {
            "not an executable"
        } else {
            "unexpected code type"
        }));
    }
    let sizeofcmds = le32(b, 20)? as usize;
    if 32usize.checked_add(sizeofcmds).is_none_or(|e| e > b.len()) {
        return Err(Error::Size("load commands"));
    }
    Ok(())
}

/// Pick the slice this profile can run from a thin or universal executable.
pub fn select(exe: &[u8]) -> Result<Slice> {
    select_code(exe, CodeKind::Executable)
}

/// Select a specific code type for inspection using the same container checks.
pub fn select_code(exe: &[u8], kind: CodeKind) -> Result<Slice> {
    if exe.len() >= 4 {
        let magic = be32(exe, 0)?;
        if magic == FAT_MAGIC || magic == FAT_MAGIC_64 {
            return select_fat(exe, magic == FAT_MAGIC_64, kind);
        }
    }
    let (cputype, subtype) = header(exe)?;
    suitable(cputype, subtype)?;
    check_code(exe, kind)?;
    Ok(Slice {
        range: 0..exe.len(),
        cputype,
        subtype,
        fat_index: None,
    })
}

fn select_fat(exe: &[u8], wide: bool, kind: CodeKind) -> Result<Slice> {
    let n = be32(exe, 4)? as usize;
    if n == 0 {
        return Err(Error::Malformed("empty fat header"));
    }
    if n > MAX_FAT_ARCHS {
        return Err(Error::Unsupported("fat arch count"));
    }
    let entry = if wide { 32 } else { 20 };
    let table_end = 8 + n * entry;
    if table_end > exe.len() {
        return Err(Error::Size("fat table"));
    }
    let mut slices = [(0u32, 0u32, 0usize, 0usize); MAX_FAT_ARCHS];
    for (i, s) in slices.iter_mut().enumerate().take(n) {
        let e = 8 + i * entry;
        let (cputype, subtype) = (be32(exe, e)?, be32(exe, e + 4)?);
        let (off, size, align) = if wide {
            let off = (u64::from(be32(exe, e + 8)?) << 32) | u64::from(be32(exe, e + 12)?);
            let size = (u64::from(be32(exe, e + 16)?) << 32) | u64::from(be32(exe, e + 20)?);
            (off, size, be32(exe, e + 24)?)
        } else {
            (
                u64::from(be32(exe, e + 8)?),
                u64::from(be32(exe, e + 12)?),
                be32(exe, e + 16)?,
            )
        };
        if align > 15 {
            return Err(Error::Malformed("slice alignment"));
        }
        if off % (1u64 << align) != 0 {
            return Err(Error::Malformed("slice alignment"));
        }
        if off < table_end as u64 {
            return Err(Error::Size("slice overlaps fat header"));
        }
        if off
            .checked_add(size)
            .is_none_or(|end| end > exe.len() as u64)
        {
            return Err(Error::Size("slice outside file"));
        }
        let (off, size) = (off as usize, size as usize);
        let (hc, hs) = header(&exe[off..off + size])?;
        if hc != cputype || (hs & !CPU_SUBTYPE_MASK) != (subtype & !CPU_SUBTYPE_MASK) {
            return Err(Error::Malformed("slice header disagrees with fat entry"));
        }
        *s = (cputype, subtype, off, size);
    }
    let slices = &slices[..n];
    for (i, a) in slices.iter().enumerate() {
        for b in &slices[..i] {
            if a.0 == b.0 && (a.1 & !CPU_SUBTYPE_MASK) == (b.1 & !CPU_SUBTYPE_MASK) {
                return Err(Error::Malformed("duplicate slice"));
            }
            if a.2 < b.2 + b.3 && b.2 < a.2 + a.3 {
                return Err(Error::Size("overlapping slices"));
            }
        }
    }
    // The most specific refusal if nothing fits: arm64e beats "no arm64".
    let mut why = Error::NoSlice("no arm64 slice");
    for (i, &(cputype, subtype, off, size)) in slices.iter().enumerate() {
        match suitable(cputype, subtype) {
            Ok(()) => {
                let range = off..off + size;
                check_code(&exe[range.clone()], kind)?;
                return Ok(Slice {
                    range,
                    cputype,
                    subtype,
                    fat_index: Some(i),
                });
            }
            Err(e @ Error::NoSlice("arm64e only")) => why = e,
            Err(_) => {}
        }
    }
    Err(why)
}

#[cfg(test)]
mod inspection_tests {
    use super::*;

    #[test]
    fn explicit_kind_only() {
        let mut image = [0; 32];
        image[..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
        image[4..8].copy_from_slice(&CPU_TYPE_ARM64.to_le_bytes());
        for kind in [CodeKind::Dylib, CodeKind::Bundle] {
            image[12..16].copy_from_slice(&(kind as u32).to_le_bytes());
            assert!(select(&image).is_err());
            assert_eq!(select_code(&image, kind).unwrap().range, 0..image.len());
            let wrong = if kind == CodeKind::Bundle {
                CodeKind::Dylib
            } else {
                CodeKind::Bundle
            };
            assert!(select_code(&image, wrong).is_err());
            let mut fat = [0u8; 112];
            for (i, field) in [
                FAT_MAGIC,
                2,
                CPU_TYPE_ARM64,
                0,
                48,
                32,
                2,
                0x01000007,
                3,
                80,
                32,
                2,
            ]
            .iter()
            .enumerate()
            {
                fat[i * 4..i * 4 + 4].copy_from_slice(&field.to_be_bytes());
            }
            fat[48..80].copy_from_slice(&image);
            fat[80..84].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
            fat[84..88].copy_from_slice(&0x01000007u32.to_le_bytes());
            fat[88..92].copy_from_slice(&3u32.to_le_bytes());
            assert_eq!(select_code(&fat, kind).unwrap().range, 48..80);
            assert!(select(&fat).is_err());
            assert!(select_code(&fat, wrong).is_err());
            // A malformed nonselected slice invalidates the whole file.
            fat[84] ^= 1;
            assert!(select_code(&fat, kind).is_err());
        }
    }
}
