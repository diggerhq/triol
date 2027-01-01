//! Load-command-only Mach-O reader: file type, LC_ID_DYLIB, the dylib load commands and
//! LC_RPATH. Everything else (segments, fixups, exports) belongs to A12 / L02-1.
//!
//! Every field is read with explicit little-endian (big-endian for the fat header) byte reads
//! after a bounds check; input bytes are never cast to a struct. Nothing here panics on
//! truncated or corrupted input (see the byte-flip test).

use crate::image::{Dep, DepKind, FileKind, ImageInfo};
use crate::version::Version;
use alloc::string::String;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const MH_CIGAM_64: u32 = 0xcffa_edfe;
const MH_MAGIC: u32 = 0xfeed_face;
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const CPU_SUBTYPE_MASK: u32 = 0x00ff_ffff;
const CPU_SUBTYPE_ARM64_ALL: u32 = 0;

const MH_EXECUTE: u32 = 2;
const MH_DYLIB: u32 = 6;
const MH_BUNDLE: u32 = 8;

const LC_REQ_DYLD: u32 = 0x8000_0000;
const LC_LOAD_DYLIB: u32 = 0xc;
const LC_ID_DYLIB: u32 = 0xd;
const LC_LOAD_WEAK_DYLIB: u32 = 0x18 | LC_REQ_DYLD;
const LC_RPATH: u32 = 0x1c | LC_REQ_DYLD;
const LC_REEXPORT_DYLIB: u32 = 0x1f | LC_REQ_DYLD;
const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
const LC_LOAD_UPWARD_DYLIB: u32 = 0x23 | LC_REQ_DYLD;

/// Fixed maxima (contract: fixed maximum sizes, overflow reported).
pub const MAX_LOAD_COMMANDS: u32 = 4096;
pub const MAX_DEPS: usize = 1024;
pub const MAX_RPATHS: usize = 256;
pub const MAX_FAT_ARCHS: u32 = 64;

fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u32_be(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64_be(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_be_bytes(a))
}

/// A NUL-terminated string at `off` inside the load command `cmd`. Must be UTF-8.
fn lc_str(cmd: &[u8], off: u32) -> Option<String> {
    let off = off as usize;
    let rest = cmd.get(off..)?;
    let end = rest.iter().position(|&c| c == 0)?;
    let s = core::str::from_utf8(&rest[..end]).ok()?;
    if s.is_empty() {
        return None;
    }
    Some(String::from(s))
}

/// Reads a file's bytes into the resolver's view of it. Never fails: unusable files get the
/// corresponding `FileKind` so the resolver can report them in its tried list, as dyld does.
pub fn read_image(bytes: &[u8]) -> ImageInfo {
    match u32_be(bytes, 0) {
        Some(FAT_MAGIC) | Some(FAT_MAGIC_64) => read_fat(bytes),
        _ => read_thin(bytes),
    }
}

fn read_fat(bytes: &[u8]) -> ImageInfo {
    let wide = u32_be(bytes, 0) == Some(FAT_MAGIC_64);
    let n = match u32_be(bytes, 4) {
        Some(n) if n <= MAX_FAT_ARCHS => n,
        _ => return ImageInfo::of_kind(FileKind::Malformed),
    };
    let stride = if wide { 32 } else { 20 };
    for i in 0..n as usize {
        let at = 8 + i * stride;
        let (cpu, sub) = match (u32_be(bytes, at), u32_be(bytes, at + 4)) {
            (Some(c), Some(s)) => (c, s),
            _ => return ImageInfo::of_kind(FileKind::Malformed),
        };
        if cpu != CPU_TYPE_ARM64 || sub & CPU_SUBTYPE_MASK != CPU_SUBTYPE_ARM64_ALL {
            continue;
        }
        let (off, size) = if wide {
            match (u64_be(bytes, at + 8), u64_be(bytes, at + 16)) {
                (Some(o), Some(s)) => (o, s),
                _ => return ImageInfo::of_kind(FileKind::Malformed),
            }
        } else {
            match (u32_be(bytes, at + 8), u32_be(bytes, at + 12)) {
                (Some(o), Some(s)) => (o as u64, s as u64),
                _ => return ImageInfo::of_kind(FileKind::Malformed),
            }
        };
        let slice = usize::try_from(off).ok().and_then(|o| {
            let end = o.checked_add(usize::try_from(size).ok()?)?;
            bytes.get(o..end)
        });
        return match slice {
            Some(s) => read_thin(s),
            None => ImageInfo::of_kind(FileKind::Malformed),
        };
    }
    ImageInfo::of_kind(FileKind::WrongArch)
}

fn read_thin(b: &[u8]) -> ImageInfo {
    let magic = match u32_le(b, 0) {
        Some(m) => m,
        None => return ImageInfo::of_kind(FileKind::NotMachO),
    };
    if magic == MH_MAGIC || magic == MH_CIGAM_64 {
        return ImageInfo::of_kind(FileKind::WrongArch);
    }
    if magic != MH_MAGIC_64 {
        return ImageInfo::of_kind(FileKind::NotMachO);
    }
    let (cpu, sub, ftype, ncmds, sizeofcmds) = match (
        u32_le(b, 4),
        u32_le(b, 8),
        u32_le(b, 12),
        u32_le(b, 16),
        u32_le(b, 20),
    ) {
        (Some(a), Some(s), Some(f), Some(n), Some(z)) => (a, s, f, n, z),
        _ => return ImageInfo::of_kind(FileKind::Malformed),
    };
    if cpu != CPU_TYPE_ARM64 || sub & CPU_SUBTYPE_MASK != CPU_SUBTYPE_ARM64_ALL {
        return ImageInfo::of_kind(FileKind::WrongArch);
    }
    let kind = match ftype {
        MH_DYLIB => FileKind::Dylib,
        MH_BUNDLE => FileKind::Bundle,
        MH_EXECUTE => FileKind::Executable,
        _ => FileKind::OtherMachO,
    };
    match read_commands(b, ncmds, sizeofcmds, kind) {
        Some(info) => info,
        None => ImageInfo::of_kind(FileKind::Malformed),
    }
}

fn read_commands(b: &[u8], ncmds: u32, sizeofcmds: u32, kind: FileKind) -> Option<ImageInfo> {
    const HEADER: usize = 32;
    if ncmds > MAX_LOAD_COMMANDS {
        return None;
    }
    let end = HEADER.checked_add(sizeofcmds as usize)?;
    let cmds = b.get(HEADER..end)?;
    let mut info = ImageInfo::of_kind(kind);
    let mut off = 0usize;
    for _ in 0..ncmds {
        let cmd = u32_le(cmds, off)?;
        let size = u32_le(cmds, off + 4)? as usize;
        if size < 8 || size % 8 != 0 {
            return None;
        }
        let body = cmds.get(off..off.checked_add(size)?)?;
        match cmd {
            LC_ID_DYLIB | LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB
            | LC_LOAD_UPWARD_DYLIB | LC_LAZY_LOAD_DYLIB => {
                // dylib_command: cmd, cmdsize, name.offset, timestamp, current, compat
                if size < 24 {
                    return None;
                }
                let name_off = u32_le(body, 8)?;
                if (name_off as usize) < 24 {
                    return None;
                }
                let name = lc_str(body, name_off)?;
                let current = Version(u32_le(body, 16)?);
                let compat = Version(u32_le(body, 20)?);
                if cmd == LC_ID_DYLIB {
                    if info.install_name.is_some() {
                        return None;
                    }
                    info.install_name = Some(name);
                    info.current = current;
                    info.compat = compat;
                } else {
                    if info.deps.len() == MAX_DEPS {
                        return None;
                    }
                    let kind = match cmd {
                        LC_LOAD_WEAK_DYLIB => DepKind::Weak,
                        LC_REEXPORT_DYLIB => DepKind::Reexport,
                        LC_LOAD_UPWARD_DYLIB => DepKind::Upward,
                        // Lazy-load dylibs are obsolete; A12 reports them unsupported. Here
                        // they resolve like a normal dependency.
                        _ => DepKind::Normal,
                    };
                    info.deps.push(Dep {
                        path: name,
                        kind,
                        compat,
                        current,
                    });
                }
            }
            LC_RPATH => {
                if size < 12 {
                    return None;
                }
                let p_off = u32_le(body, 8)?;
                if (p_off as usize) < 12 || info.rpaths.len() == MAX_RPATHS {
                    return None;
                }
                info.rpaths.push(lc_str(body, p_off)?);
            }
            _ => {}
        }
        off += size;
    }
    if kind == FileKind::Dylib && info.install_name.is_none() {
        return None;
    }
    Some(info)
}
