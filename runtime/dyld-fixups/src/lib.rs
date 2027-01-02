//! L02-1: decode the fixup and export metadata of one thin arm64 (non-arm64e) Mach-O image
//! into a portable [`FixupPlan`] (v=0).
//!
//! Three inputs are understood:
//!
//! - `LC_DYLD_CHAINED_FIXUPS`: the chained-fixups header, starts-in-image and
//!   starts-in-segment tables, the three import table formats, and the arm64 userland
//!   pointer formats `DYLD_CHAINED_PTR_64` (2) and `DYLD_CHAINED_PTR_64_OFFSET` (6).
//!   Every arm64e format and every 32-bit format is refused as
//!   [`Error::UnsupportedPointerFormat`].
//! - `LC_DYLD_EXPORTS_TRIE`, or the export range of `LC_DYLD_INFO(_ONLY)`: regular,
//!   weak, thread-local and absolute entries, re-exports and stub-and-resolver entries.
//! - The classic rebase, bind, weak-bind and lazy-bind opcode streams of
//!   `LC_DYLD_INFO(_ONLY)`.
//!
//! The library only reads. It never maps memory, resolves a symbol or trusts an offset:
//! every location, chain link, ordinal and name is checked, and the first bad one ends
//! decoding with a named [`Error`] so that no partial plan exists to apply. [`apply`] writes
//! a checked plan into a caller's image buffer, all or nothing.
//!
//! `no_std` + `alloc`, `forbid(unsafe_code)`, no external crates.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod chained;
mod json;
mod opcodes;
mod read;
mod trie;

use alloc::vec::Vec;
use core::fmt;
use read::{cstr, u32_at, u64_at};

pub use json::to_json;

/// Fixed maxima. Exceeding one is [`Error::TooMany`], never a silent truncation.
pub const MAX_SEGMENTS: usize = 64;
pub const MAX_SECTIONS: usize = 1024;
pub const MAX_DYLIBS: usize = 4095;
pub const MAX_IMPORTS: usize = 1 << 20;
pub const MAX_FIXUPS: usize = 1 << 22;
pub const MAX_EXPORTS: usize = 1 << 20;
pub const MAX_NAME: usize = 4096;
/// Pointer size of the only supported profile.
pub const PTR: u64 = 8;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const CPU_SUBTYPE_ARM64E: u32 = 2;
const LC_SEGMENT_64: u32 = 0x19;
const LC_LOAD_DYLIB: u32 = 0xc;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;
const LC_REEXPORT_DYLIB: u32 = 0x8000_001f;
const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
const LC_LOAD_UPWARD_DYLIB: u32 = 0x8000_0023;
const LC_DYLD_INFO: u32 = 0x22;
const LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
const LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
const LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;
const VM_PROT_WRITE: u32 = 2;

/// Every way decoding can fail. [`Error::name`] is the stable snake_case class used in
/// vectors; the fields are diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A read ran past the end of the file or of a table.
    Truncated {
        what: &'static str,
    },
    /// A fixed maximum was exceeded.
    TooMany {
        what: &'static str,
    },
    /// Not a 64-bit little-endian Mach-O (fat files are the caller's job).
    BadMagic {
        magic: u32,
    },
    /// Not thin arm64, or arm64e.
    UnsupportedCpu {
        cputype: u32,
        subtype: u32,
    },
    /// Only MH_EXECUTE, MH_DYLIB and MH_BUNDLE carry the metadata this crate decodes.
    UnsupportedFiletype {
        filetype: u32,
    },
    /// A load command that is malformed (size, alignment, overlap, duplicate).
    LoadCommand {
        index: u32,
        why: &'static str,
    },
    /// A segment outside the file or with an impossible shape.
    Segment {
        index: usize,
        why: &'static str,
    },
    /// The image has both chained fixups and classic opcodes.
    BothFixupForms,
    /// A LEB128 value that does not fit 64 bits.
    Leb {
        what: &'static str,
        at: usize,
    },
    /// Chained fixups header or starts tables are malformed.
    ChainedHeader {
        why: &'static str,
    },
    UnsupportedFixupsVersion {
        version: u32,
    },
    UnsupportedImportsFormat {
        format: u32,
    },
    /// Compressed (zlib) symbol names.
    UnsupportedSymbolsFormat {
        format: u32,
    },
    /// arm64e, 32-bit or kernel-cache pointer formats.
    UnsupportedPointerFormat {
        segment: usize,
        format: u16,
    },
    /// A page start (or DYLD_CHAINED_PTR_START_MULTI) outside the page.
    ChainPageStart {
        segment: usize,
        page: usize,
        start: u16,
    },
    /// A chain's next offset leaves its page or the segment's file bytes.
    ChainNextOutOfBounds {
        vmaddr: u64,
        next: u64,
    },
    /// A chained pointer with reserved bits set.
    ChainReservedBits {
        vmaddr: u64,
        raw: u64,
    },
    /// A chained bind names an import index past the import table.
    ImportOutOfRange {
        vmaddr: u64,
        index: u32,
        count: u32,
    },
    /// A library ordinal (chained import, bind opcode or re-export) that names no
    /// dependent library and no special lookup.
    OrdinalOutOfRange {
        ordinal: i64,
        dylibs: usize,
    },
    /// A rebase target outside the image's mapped segments.
    RebaseTargetOutOfRange {
        vmaddr: u64,
        target: u64,
    },
    /// An opcode that does not exist, or is only for arm64e (threaded binds).
    BadOpcode {
        stream: Stream,
        at: usize,
        byte: u8,
    },
    /// Rebase or bind type other than pointer.
    UnsupportedFixupType {
        stream: Stream,
        kind: u8,
    },
    /// A bind opcode acted before naming a symbol, or a rebase/bind before a segment.
    OpcodeState {
        stream: Stream,
        at: usize,
        why: &'static str,
    },
    /// A fixup location outside its segment's bytes, misaligned, or not writable.
    FixupLocation {
        vmaddr: u64,
        why: &'static str,
    },
    /// The export trie is malformed (offset, loop, flags, terminal size).
    Trie {
        at: usize,
        why: &'static str,
    },
}

impl Error {
    /// Stable snake_case class, used in vectors and by the dump tool.
    pub fn name(&self) -> &'static str {
        match self {
            Error::Truncated { .. } => "truncated",
            Error::TooMany { .. } => "too_many",
            Error::BadMagic { .. } => "bad_magic",
            Error::UnsupportedCpu { .. } => "unsupported_cpu",
            Error::UnsupportedFiletype { .. } => "unsupported_filetype",
            Error::LoadCommand { .. } => "load_command",
            Error::Segment { .. } => "segment",
            Error::BothFixupForms => "both_fixup_forms",
            Error::Leb { .. } => "leb128",
            Error::ChainedHeader { .. } => "chained_header",
            Error::UnsupportedFixupsVersion { .. } => "unsupported_fixups_version",
            Error::UnsupportedImportsFormat { .. } => "unsupported_imports_format",
            Error::UnsupportedSymbolsFormat { .. } => "unsupported_symbols_format",
            Error::UnsupportedPointerFormat { .. } => "unsupported_pointer_format",
            Error::ChainPageStart { .. } => "chain_page_start",
            Error::ChainNextOutOfBounds { .. } => "chain_next_out_of_bounds",
            Error::ChainReservedBits { .. } => "chain_reserved_bits",
            Error::ImportOutOfRange { .. } => "import_out_of_range",
            Error::OrdinalOutOfRange { .. } => "ordinal_out_of_range",
            Error::RebaseTargetOutOfRange { .. } => "rebase_target_out_of_range",
            Error::BadOpcode { .. } => "bad_opcode",
            Error::UnsupportedFixupType { .. } => "unsupported_fixup_type",
            Error::OpcodeState { .. } => "opcode_state",
            Error::FixupLocation { .. } => "fixup_location",
            Error::Trie { .. } => "trie",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:?}", self.name(), self)
    }
}

/// Which classic opcode stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Rebase,
    Bind,
    WeakBind,
    LazyBind,
}

impl Stream {
    pub fn name(self) -> &'static str {
        match self {
            Stream::Rebase => "rebase",
            Stream::Bind => "bind",
            Stream::WeakBind => "weak_bind",
            Stream::LazyBind => "lazy_bind",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    Execute,
    Dylib,
    Bundle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: Vec<u8>,
    pub addr: u64,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub name: Vec<u8>,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub maxprot: u32,
    pub initprot: u32,
    pub sections: Vec<Section>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DylibKind {
    Load,
    Weak,
    Reexport,
    Lazy,
    Upward,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dylib {
    pub name: Vec<u8>,
    pub kind: DylibKind,
}

/// Where a bound symbol is looked up (two-level namespace ordinal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ordinal {
    /// 0: this image.
    SelfImage,
    /// -1: the main executable (bundles and plugins).
    MainExecutable,
    /// -2: flat namespace, every image in load order.
    FlatLookup,
    /// -3: the weak-definition coalescing lookup.
    WeakLookup,
    /// 1-based index into [`FixupPlan::dylibs`].
    Dylib(u16),
}

impl Ordinal {
    /// Check a raw, already sign-extended ordinal against the image's dylib count.
    pub fn from_raw(raw: i64, dylibs: usize) -> Result<Ordinal, Error> {
        match raw {
            0 => Ok(Ordinal::SelfImage),
            -1 => Ok(Ordinal::MainExecutable),
            -2 => Ok(Ordinal::FlatLookup),
            -3 => Ok(Ordinal::WeakLookup),
            n if n >= 1 && (n as u64) <= dylibs as u64 => Ok(Ordinal::Dylib(n as u16)),
            n => Err(Error::OrdinalOutOfRange { ordinal: n, dylibs }),
        }
    }

    pub fn raw(self) -> i64 {
        match self {
            Ordinal::SelfImage => 0,
            Ordinal::MainExecutable => -1,
            Ordinal::FlatLookup => -2,
            Ordinal::WeakLookup => -3,
            Ordinal::Dylib(n) => i64::from(n),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub ordinal: Ordinal,
    pub name: Vec<u8>,
    /// Missing at run time is allowed and binds 0.
    pub weak_import: bool,
}

/// How a bind reached the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindClass {
    /// Chained bind or the classic bind stream.
    Normal,
    /// Classic lazy-bind stream (Tirol binds these at launch like the others).
    Lazy,
    /// Classic weak-bind stream: coalesce to the first weak or strong definition.
    Weak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Write `(high8 << 56) | (target + slide)`. `target` is an unslid vmaddr.
    Rebase { target: u64, high8: u8 },
    /// Write `address_of(imports[import]) + addend` (0 for a missing weak import).
    Bind {
        import: u32,
        addend: i64,
        class: BindClass,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fixup {
    /// Unslid address of the 8-byte location.
    pub vmaddr: u64,
    /// Index into [`FixupPlan::segments`].
    pub segment: u8,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Regular,
    ThreadLocal,
    Absolute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportValue {
    /// Offset from the image base (mach header). For thread-locals, the TLV descriptor.
    Offset(u64),
    /// Absolute value, not slid.
    Absolute(u64),
    /// Defined by dependent library `ordinal` under `name` (empty: same name).
    Reexport { ordinal: Ordinal, name: Vec<u8> },
    /// Offsets of the lazy stub and of the resolver function.
    StubAndResolver { stub: u64, resolver: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub name: Vec<u8>,
    pub kind: ExportKind,
    pub weak: bool,
    pub value: ExportValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixupSource {
    None,
    Chained { pointer_format: u16 },
    Opcodes,
}

/// The portable fixup plan, version 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixupPlan {
    pub v: u32,
    pub filetype: FileType,
    /// Unslid vmaddr of the mach header (the segment mapping file offset 0).
    pub base: u64,
    pub segments: Vec<Segment>,
    /// Dependent libraries in ordinal order (ordinal 1 is index 0).
    pub dylibs: Vec<Dylib>,
    pub source: FixupSource,
    pub imports: Vec<Import>,
    /// In stream or chain order: chained by segment, page, then link; classic in
    /// rebase, bind, weak-bind, lazy-bind order.
    pub fixups: Vec<Fixup>,
    /// Names the weak-bind stream marks as strong (non-weak) definitions in this image.
    pub strong_overrides: Vec<Vec<u8>>,
    /// Export trie entries in depth-first edge order.
    pub exports: Vec<Export>,
}

impl FixupPlan {
    /// Segment and section names for an unslid address, for reports.
    pub fn section_of(&self, vmaddr: u64) -> Option<(&[u8], &[u8])> {
        for s in &self.segments {
            if vmaddr >= s.vmaddr && vmaddr - s.vmaddr < s.vmsize {
                for c in &s.sections {
                    if vmaddr >= c.addr && vmaddr - c.addr < c.size {
                        return Some((&s.name, &c.name));
                    }
                }
                return Some((&s.name, b""));
            }
        }
        None
    }
}

/// Load-command level view used while decoding.
pub(crate) struct Image<'a> {
    pub bytes: &'a [u8],
    pub filetype: FileType,
    pub base: u64,
    pub segments: Vec<Segment>,
    pub dylibs: Vec<Dylib>,
    pub chained: Option<(u32, u32)>,
    pub exports_trie: Option<(u32, u32)>,
    /// rebase, bind, weak, lazy, export (offset, size) pairs.
    pub dyld_info: Option<[(u32, u32); 5]>,
    /// Half-open mapped range of non-reserved segments, for rebase target checks.
    pub span: (u64, u64),
}

impl Image<'_> {
    /// Check a fixup location: inside a segment with room for a pointer, 4-byte
    /// aligned (chained stride), in a writable segment. Returns the segment index.
    pub fn check_location(&self, seg: usize, vmaddr: u64) -> Result<usize, Error> {
        let s = self.segments.get(seg).ok_or(Error::FixupLocation {
            vmaddr,
            why: "segment index",
        })?;
        let off = vmaddr.wrapping_sub(s.vmaddr);
        if vmaddr < s.vmaddr || off >= s.vmsize || s.vmsize - off < PTR {
            return Err(Error::FixupLocation {
                vmaddr,
                why: "outside segment",
            });
        }
        if vmaddr % 4 != 0 {
            return Err(Error::FixupLocation {
                vmaddr,
                why: "misaligned",
            });
        }
        if s.initprot & VM_PROT_WRITE == 0 && s.maxprot & VM_PROT_WRITE == 0 {
            return Err(Error::FixupLocation {
                vmaddr,
                why: "segment not writable",
            });
        }
        Ok(seg)
    }

    /// The 8 file bytes at `vmaddr` in segment `seg`, if the segment has file bytes there.
    pub fn file_u64(&self, seg: usize, vmaddr: u64) -> Result<u64, Error> {
        let s = &self.segments[seg];
        let off = vmaddr - s.vmaddr;
        if off >= s.filesize || s.filesize - off < PTR {
            return Err(Error::FixupLocation {
                vmaddr,
                why: "no file bytes",
            });
        }
        let at = s.fileoff + off;
        let at = usize::try_from(at).map_err(|_| Error::Truncated {
            what: "segment bytes",
        })?;
        u64_at(self.bytes, at, "segment bytes")
    }

    pub fn check_rebase_target(&self, vmaddr: u64, target: u64) -> Result<(), Error> {
        if target < self.span.0 || target > self.span.1 {
            return Err(Error::RebaseTargetOutOfRange { vmaddr, target });
        }
        Ok(())
    }
}

fn parse_image(bytes: &[u8]) -> Result<Image<'_>, Error> {
    let magic = u32_at(bytes, 0, "mach header")?;
    if magic != MH_MAGIC_64 {
        return Err(Error::BadMagic { magic });
    }
    let cputype = u32_at(bytes, 4, "mach header")?;
    let subtype = u32_at(bytes, 8, "mach header")?;
    if cputype != CPU_TYPE_ARM64 || subtype & 0x00ff_ffff == CPU_SUBTYPE_ARM64E {
        return Err(Error::UnsupportedCpu { cputype, subtype });
    }
    let filetype = match u32_at(bytes, 12, "mach header")? {
        2 => FileType::Execute,
        6 => FileType::Dylib,
        8 => FileType::Bundle,
        other => return Err(Error::UnsupportedFiletype { filetype: other }),
    };
    let ncmds = u32_at(bytes, 16, "mach header")?;
    let sizeofcmds = u32_at(bytes, 20, "mach header")? as usize;
    let cmds_end = 32usize
        .checked_add(sizeofcmds)
        .filter(|&e| e <= bytes.len())
        .ok_or(Error::Truncated {
            what: "load commands",
        })?;

    let mut img = Image {
        bytes,
        filetype,
        base: 0,
        segments: Vec::new(),
        dylibs: Vec::new(),
        chained: None,
        exports_trie: None,
        dyld_info: None,
        span: (0, 0),
    };
    let mut sections = 0usize;
    let mut at = 32usize;
    for index in 0..ncmds {
        let lc = |why| Error::LoadCommand { index, why };
        if cmds_end - at < 8 {
            return Err(lc("past sizeofcmds"));
        }
        let cmd = u32_at(bytes, at, "load command")?;
        let size = u32_at(bytes, at + 4, "load command")? as usize;
        if size < 8 || size % 8 != 0 || size > cmds_end - at {
            return Err(lc("cmdsize"));
        }
        let body = &bytes[at..at + size];
        match cmd {
            LC_SEGMENT_64 => {
                if size < 72 {
                    return Err(lc("segment size"));
                }
                let nsects = u32_at(body, 64, "segment")? as usize;
                if nsects.checked_mul(80).and_then(|n| n.checked_add(72)) != Some(size) {
                    return Err(lc("segment nsects"));
                }
                if img.segments.len() == MAX_SEGMENTS {
                    return Err(Error::TooMany { what: "segments" });
                }
                sections += nsects;
                if sections > MAX_SECTIONS {
                    return Err(Error::TooMany { what: "sections" });
                }
                let mut seg = Segment {
                    name: name16(&body[8..24]),
                    vmaddr: u64_at(body, 24, "segment")?,
                    vmsize: u64_at(body, 32, "segment")?,
                    fileoff: u64_at(body, 40, "segment")?,
                    filesize: u64_at(body, 48, "segment")?,
                    maxprot: u32_at(body, 56, "segment")?,
                    initprot: u32_at(body, 60, "segment")?,
                    sections: Vec::new(),
                };
                let index = img.segments.len();
                let bad = |why| Error::Segment { index, why };
                if seg.vmaddr.checked_add(seg.vmsize).is_none() {
                    return Err(bad("vm range overflows"));
                }
                match seg.fileoff.checked_add(seg.filesize) {
                    Some(end) if end <= bytes.len() as u64 => {}
                    _ => return Err(bad("file range outside file")),
                }
                if seg.filesize > seg.vmsize {
                    return Err(bad("filesize > vmsize"));
                }
                for k in 0..nsects {
                    let s = &body[72 + 80 * k..72 + 80 * (k + 1)];
                    seg.sections.push(Section {
                        name: name16(&s[0..16]),
                        addr: u64_at(s, 32, "section")?,
                        size: u64_at(s, 40, "section")?,
                    });
                }
                img.segments.push(seg);
            }
            LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB | LC_LAZY_LOAD_DYLIB
            | LC_LOAD_UPWARD_DYLIB => {
                if size < 24 {
                    return Err(lc("dylib size"));
                }
                let off = u32_at(body, 8, "dylib")? as usize;
                if !(24..size).contains(&off) {
                    return Err(lc("dylib name offset"));
                }
                let name = cstr(body, off, MAX_NAME, "dylib name")?.to_vec();
                if img.dylibs.len() == MAX_DYLIBS {
                    return Err(Error::TooMany { what: "dylibs" });
                }
                let kind = match cmd {
                    LC_LOAD_DYLIB => DylibKind::Load,
                    LC_LOAD_WEAK_DYLIB => DylibKind::Weak,
                    LC_REEXPORT_DYLIB => DylibKind::Reexport,
                    LC_LAZY_LOAD_DYLIB => DylibKind::Lazy,
                    _ => DylibKind::Upward,
                };
                img.dylibs.push(Dylib { name, kind });
            }
            LC_DYLD_INFO | LC_DYLD_INFO_ONLY => {
                if size != 48 {
                    return Err(lc("dyld info size"));
                }
                if img.dyld_info.is_some() {
                    return Err(lc("duplicate dyld info"));
                }
                let mut r = [(0u32, 0u32); 5];
                for (k, p) in r.iter_mut().enumerate() {
                    *p = (
                        u32_at(body, 8 + 8 * k, "dyld info")?,
                        u32_at(body, 12 + 8 * k, "dyld info")?,
                    );
                    linkedit(bytes, *p).map_err(|_| lc("dyld info range outside file"))?;
                }
                img.dyld_info = Some(r);
            }
            LC_DYLD_EXPORTS_TRIE | LC_DYLD_CHAINED_FIXUPS => {
                if size != 16 {
                    return Err(lc("linkedit data size"));
                }
                let p = (
                    u32_at(body, 8, "linkedit data")?,
                    u32_at(body, 12, "linkedit data")?,
                );
                linkedit(bytes, p).map_err(|_| lc("linkedit data outside file"))?;
                let slot = if cmd == LC_DYLD_CHAINED_FIXUPS {
                    &mut img.chained
                } else {
                    &mut img.exports_trie
                };
                if slot.is_some() {
                    return Err(lc("duplicate linkedit data command"));
                }
                *slot = Some(p);
            }
            _ => {}
        }
        at += size;
    }

    let head = img
        .segments
        .iter()
        .find(|s| s.fileoff == 0 && s.filesize > 0)
        .ok_or(Error::Segment {
            index: 0,
            why: "no segment maps the mach header",
        })?;
    img.base = head.vmaddr;
    let mapped = img
        .segments
        .iter()
        .filter(|s| s.initprot != 0 || s.maxprot != 0);
    let lo = mapped.clone().map(|s| s.vmaddr).min().unwrap_or(0);
    let hi = mapped.map(|s| s.vmaddr + s.vmsize).max().unwrap_or(0);
    img.span = (lo, hi);
    Ok(img)
}

fn name16(b: &[u8]) -> Vec<u8> {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b[..n].to_vec()
}

/// File bytes of a (offset, size) linkedit range.
pub(crate) fn linkedit(bytes: &[u8], (off, size): (u32, u32)) -> Result<&[u8], Error> {
    read::range(bytes, u64::from(off), u64::from(size), "linkedit range")
}

/// Decode one image into a [`FixupPlan`]. Any malformed or unsupported input is an
/// [`Error`]; there is no partial plan.
pub fn decode(bytes: &[u8]) -> Result<FixupPlan, Error> {
    let img = parse_image(bytes)?;
    let mut plan = FixupPlan {
        v: 0,
        filetype: img.filetype,
        base: img.base,
        segments: Vec::new(),
        dylibs: Vec::new(),
        source: FixupSource::None,
        imports: Vec::new(),
        fixups: Vec::new(),
        strong_overrides: Vec::new(),
        exports: Vec::new(),
    };
    let info = img.dyld_info;
    let has_opcodes = info.is_some_and(|r| r[..4].iter().any(|&(_, n)| n != 0));
    if let Some(c) = img.chained {
        if has_opcodes {
            return Err(Error::BothFixupForms);
        }
        plan.source = chained::decode(&img, linkedit(bytes, c)?, &mut plan)?;
    } else if let Some(r) = info {
        if has_opcodes {
            plan.source = FixupSource::Opcodes;
            opcodes::decode(&img, r, &mut plan)?;
        }
    }
    let trie = match (img.exports_trie, info) {
        (Some(t), _) => Some(t),
        (None, Some(r)) if r[4].1 != 0 => Some(r[4]),
        _ => None,
    };
    if let Some(t) = trie {
        plan.exports = trie::decode(linkedit(bytes, t)?, img.dylibs.len())?;
    }
    plan.segments = img.segments;
    plan.dylibs = img.dylibs;
    Ok(plan)
}

/// Why [`apply`] refused to write anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// `resolved` has the wrong length.
    Resolved { expected: usize, got: usize },
    /// A bind to a non-weak import with no address.
    Unresolved { import: u32 },
    /// A fixup location outside the caller's image buffer.
    Location { vmaddr: u64 },
}

/// Apply a plan to `image`, the image laid out by vm offset from `plan.base` (byte 0 is
/// the mach header) and loaded at `plan.base + slide`. `resolved[i]` is the run-time
/// address of `plan.imports[i]`, or `None` if it was not found. Everything is checked
/// before the first write, so on error `image` is unchanged.
pub fn apply(
    plan: &FixupPlan,
    image: &mut [u8],
    slide: u64,
    resolved: &[Option<u64>],
) -> Result<(), ApplyError> {
    if resolved.len() != plan.imports.len() {
        return Err(ApplyError::Resolved {
            expected: plan.imports.len(),
            got: resolved.len(),
        });
    }
    let len = image.len();
    let at = |f: &Fixup| -> Result<usize, ApplyError> {
        let off = f
            .vmaddr
            .checked_sub(plan.base)
            .ok_or(ApplyError::Location { vmaddr: f.vmaddr })?;
        let off = usize::try_from(off).map_err(|_| ApplyError::Location { vmaddr: f.vmaddr })?;
        match off.checked_add(PTR as usize) {
            Some(end) if end <= len => Ok(off),
            _ => Err(ApplyError::Location { vmaddr: f.vmaddr }),
        }
    };
    let value = |f: &Fixup| -> Result<u64, ApplyError> {
        Ok(match f.action {
            Action::Rebase { target, high8 } => {
                (u64::from(high8) << 56) | target.wrapping_add(slide)
            }
            Action::Bind { import, addend, .. } => {
                let i = &plan.imports[import as usize];
                match resolved[import as usize] {
                    Some(a) => a.wrapping_add(addend as u64),
                    None if i.weak_import => 0,
                    None => return Err(ApplyError::Unresolved { import }),
                }
            }
        })
    };
    for f in &plan.fixups {
        at(f)?;
        value(f)?;
    }
    for f in &plan.fixups {
        let o = at(f)?;
        image[o..o + 8].copy_from_slice(&value(f)?.to_le_bytes());
    }
    Ok(())
}
