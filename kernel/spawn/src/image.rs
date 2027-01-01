//! Which image activator claims a file, from its first bytes.
//!
//! Follows the order and rules of xnu's `execsw` (`exec_mach_imgact`, `exec_fat_imgact`,
//! `exec_shell_imgact` in `bsd/kern/kern_exec.c`, xnu-12377.1.9, APSL-2.0; rules restated,
//! no code copied). The file head is what xnu reads into `ip_vdata`: the first page,
//! zero-filled past the end of the file. This crate reads `HEAD` bytes, enough for a Mach-O
//! header and the whole `#!` line.

use crate::errno::{Errno, Error, Result};

/// `IMG_SHSIZE`: the `#!` line, terminator included, must end within these bytes.
pub const IMG_SHSIZE: usize = 512;
/// Bytes of a file the activators look at.
pub const HEAD: usize = IMG_SHSIZE;
/// Interpreter tokens (the interpreter and its arguments) a `#!` line may carry here.
pub const MAX_SH_ARGS: usize = 16;

pub const MH_MAGIC: u32 = 0xfeed_face;
pub const MH_CIGAM: u32 = 0xcefa_edfe;
pub const MH_MAGIC_64: u32 = 0xfeed_facf;
pub const MH_CIGAM_64: u32 = 0xcffa_edfe;
/// `FAT_MAGIC` and `FAT_MAGIC_64` as the little-endian u32 of their big-endian bytes.
pub const FAT_MAGIC_LE: u32 = 0xbeba_feca;
pub const FAT_MAGIC_64_LE: u32 = 0xbfba_feca;
pub const MH_EXECUTE: u32 = 2;
pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;
pub const CPU_SUBTYPE_MASK: u32 = 0xff00_0000;
pub const CPU_SUBTYPE_ARM64_ALL: u32 = 0;
pub const CPU_SUBTYPE_ARM64_V8: u32 = 1;
pub const CPU_SUBTYPE_ARM64E: u32 = 2;

/// What claimed the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A thin arm64 `MH_EXECUTE` of the target profile.
    MachO,
    /// `#!`: the interpreter line, without `#!`, leading blanks, trailing blanks and the
    /// terminator (`line` is a range of the head).
    Script { start: usize, end: usize },
}

fn le32(b: &[u8], off: usize) -> u32 {
    let mut w = [0u8; 4];
    w.copy_from_slice(&b[off..off + 4]);
    u32::from_le_bytes(w)
}

fn blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// `IS_EOL`: xnu ends the `#!` line at a newline or at `#`.
fn eol(c: u8) -> bool {
    c == b'\n' || c == b'#'
}

/// Classifies a file from its head. `head` holds the bytes read (it may be shorter than
/// `HEAD` for a short file; missing bytes count as zero, as in xnu). `interpreted` says
/// this file is already a script's interpreter: a second `#!` is not claimed (ENOEXEC).
pub fn classify(head: &[u8], interpreted: bool) -> Result<Kind> {
    let mut page = [0u8; HEAD];
    let n = head.len().min(HEAD);
    page[..n].copy_from_slice(&head[..n]);
    let magic = le32(&page, 0);
    // exec_mach_imgact: byte-swapped Mach-O is EBADARCH; 32-bit or another CPU is
    // EBADARCH; a Mach-O that is not MH_EXECUTE is not claimed.
    if magic == MH_CIGAM || magic == MH_CIGAM_64 {
        return Err(Errno::EBADARCH.into());
    }
    if magic == MH_MAGIC || magic == MH_MAGIC_64 {
        if le32(&page, 12) != MH_EXECUTE {
            return Err(Errno::ENOEXEC.into());
        }
        if magic == MH_MAGIC || le32(&page, 4) != CPU_TYPE_ARM64 {
            return Err(Errno::EBADARCH.into());
        }
        return match le32(&page, 8) & !CPU_SUBTYPE_MASK {
            CPU_SUBTYPE_ARM64_ALL | CPU_SUBTYPE_ARM64_V8 => Ok(Kind::MachO),
            // A Mac runs arm64e; the target profile is thin non-arm64e (contracts v0).
            CPU_SUBTYPE_ARM64E => Err(Error::Unsupported("exec_arm64e")),
            _ => Err(Errno::EBADARCH.into()),
        };
    }
    if magic == FAT_MAGIC_LE || magic == FAT_MAGIC_64_LE {
        return Err(Error::Unsupported("exec_fat"));
    }
    if page[0] != b'#' || page[1] != b'!' || interpreted {
        return Err(Errno::ENOEXEC.into());
    }
    // exec_shell_imgact: skip blanks; the line must end (newline or '#') within
    // IMG_SHSIZE; an empty interpreter is ENOEXEC; trailing blanks are dropped.
    let mut i = 2;
    while i < IMG_SHSIZE && blank(page[i]) {
        i += 1;
    }
    if i == IMG_SHSIZE || eol(page[i]) {
        return Err(Errno::ENOEXEC.into());
    }
    let start = i;
    while i < IMG_SHSIZE && !eol(page[i]) {
        i += 1;
    }
    if i == IMG_SHSIZE {
        return Err(Errno::ENOEXEC.into());
    }
    let mut end = i;
    while end > start && blank(page[end - 1]) {
        end -= 1;
    }
    Ok(Kind::Script { start, end })
}

/// Splits an interpreter line into tokens at runs of blanks (xnu `exec_extract_strings`:
/// every blank-separated word is its own argument, unlike Linux which passes the rest of
/// the line as one). Returns the number of tokens; more than `out.len()` is
/// `Unsupported("exec_sh_args")`.
pub fn split<'a>(line: &'a [u8], out: &mut [&'a [u8]]) -> Result<usize> {
    let mut n = 0;
    for tok in line.split(|c| blank(*c)).filter(|t| !t.is_empty()) {
        if n == out.len() {
            return Err(Error::Unsupported("exec_sh_args"));
        }
        out[n] = tok;
        n += 1;
    }
    Ok(n)
}
