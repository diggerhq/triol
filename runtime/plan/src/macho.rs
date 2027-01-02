//! Bounded parser for the A12 dynamic subset of thin arm64 Mach-O images.
//!
//! Constants and field widths are public Mach-O layout facts (see README sources).
//! The parser never stops at the first unsupported mechanism: it records each one in
//! `Image::unsupported` so a survey can list them all; `plan` reports the first.

use crate::read::*;
use crate::{Malformed, Unsupported};
use alloc::vec::Vec;

pub const MH_MAGIC_64: u32 = 0xfeed_facf;
pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;
pub const CPU_SUBTYPE_ARM64_ALL: u32 = 0;
pub const MH_EXECUTE: u32 = 2;
pub const MH_DYLIB: u32 = 6;

pub const MH_NOUNDEFS: u32 = 0x1;
pub const MH_DYLDLINK: u32 = 0x4;
pub const MH_TWOLEVEL: u32 = 0x80;
pub const MH_WEAK_DEFINES: u32 = 0x8000;
pub const MH_BINDS_TO_WEAK: u32 = 0x1_0000;
pub const MH_PIE: u32 = 0x20_0000;
pub const MH_NO_REEXPORTED_DYLIBS: u32 = 0x10_0000;
pub const MH_HAS_TLV_DESCRIPTORS: u32 = 0x80_0000;
pub const MH_APP_EXTENSION_SAFE: u32 = 0x200_0000;
pub const MH_SIM_SUPPORT: u32 = 0x800_0000;
/// Flags this plan accepts. MH_HAS_TLV_DESCRIPTORS is checked against the TLV sections
/// when the plan is built (A12-1).
const KNOWN_FLAGS: u32 = MH_NOUNDEFS
    | MH_HAS_TLV_DESCRIPTORS
    | MH_DYLDLINK
    | MH_TWOLEVEL
    | MH_PIE
    | MH_NO_REEXPORTED_DYLIBS
    | MH_APP_EXTENSION_SAFE
    | MH_SIM_SUPPORT
    | MH_WEAK_DEFINES;

pub const LC_REQ_DYLD: u32 = 0x8000_0000;
pub const LC_SYMTAB: u32 = 0x2;
pub const LC_UNIXTHREAD: u32 = 0x5;
pub const LC_DYSYMTAB: u32 = 0xb;
pub const LC_LOAD_DYLIB: u32 = 0xc;
pub const LC_ID_DYLIB: u32 = 0xd;
pub const LC_LOAD_DYLINKER: u32 = 0xe;
pub const LC_SUB_FRAMEWORK: u32 = 0x12;
pub const LC_SUB_CLIENT: u32 = 0x14;
pub const LC_SEGMENT_64: u32 = 0x19;
pub const LC_ROUTINES_64: u32 = 0x1a;
pub const LC_UUID: u32 = 0x1b;
pub const LC_CODE_SIGNATURE: u32 = 0x1d;
pub const LC_SEGMENT_SPLIT_INFO: u32 = 0x1e;
pub const LC_LOAD_WEAK_DYLIB: u32 = 0x18 | LC_REQ_DYLD;
pub const LC_RPATH: u32 = 0x1c | LC_REQ_DYLD;
pub const LC_REEXPORT_DYLIB: u32 = 0x1f | LC_REQ_DYLD;
pub const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
pub const LC_ENCRYPTION_INFO_64: u32 = 0x2c;
pub const LC_DYLD_INFO: u32 = 0x22;
pub const LC_DYLD_INFO_ONLY: u32 = 0x22 | LC_REQ_DYLD;
pub const LC_LOAD_UPWARD_DYLIB: u32 = 0x23 | LC_REQ_DYLD;
pub const LC_VERSION_MIN_MACOSX: u32 = 0x24;
pub const LC_FUNCTION_STARTS: u32 = 0x26;
pub const LC_MAIN: u32 = 0x28 | LC_REQ_DYLD;
pub const LC_DATA_IN_CODE: u32 = 0x29;
pub const LC_SOURCE_VERSION: u32 = 0x2a;
pub const LC_BUILD_VERSION: u32 = 0x32;
pub const LC_DYLD_EXPORTS_TRIE: u32 = 0x33 | LC_REQ_DYLD;
pub const LC_DYLD_CHAINED_FIXUPS: u32 = 0x34 | LC_REQ_DYLD;

pub const SECTION_TYPE: u32 = 0xff;
pub const S_REGULAR: u32 = 0x0;
pub const S_ZEROFILL: u32 = 0x1;
pub const S_MOD_INIT_FUNC_POINTERS: u32 = 0x9;
pub const S_MOD_TERM_FUNC_POINTERS: u32 = 0xa;
pub const S_THREAD_LOCAL_REGULAR: u32 = 0x11;
pub const S_THREAD_LOCAL_ZEROFILL: u32 = 0x12;
pub const S_THREAD_LOCAL_VARIABLES: u32 = 0x13;
pub const S_THREAD_LOCAL_VARIABLE_POINTERS: u32 = 0x14;
pub const S_THREAD_LOCAL_INIT_FUNCTION_POINTERS: u32 = 0x15;
pub const S_INIT_FUNC_OFFSETS: u32 = 0x16;

pub const VM_PROT_READ: u32 = 1;
pub const VM_PROT_WRITE: u32 = 2;
pub const VM_PROT_EXECUTE: u32 = 4;

/// Project limits (conservative; overflow is reported, never truncated).
pub const MAX_CMDS: u32 = 128;
pub const MAX_SEGMENTS: usize = 16;
pub const MAX_SECTIONS: usize = 64;
pub const MAX_DEPS: usize = 64;
pub const MAX_IMAGE_BYTES: usize = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Executable,
    Dylib,
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub name: [u8; 16],
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub maxprot: u32,
    pub initprot: u32,
}

impl Segment {
    /// Present in the file but not in memory: vmsize 0, filesize > 0, no access.
    pub fn is_file_only(&self) -> bool {
        self.vmsize == 0 && self.filesize != 0 && (self.initprot | self.maxprot) & 7 == 0
    }

    pub fn name(&self) -> &str {
        let n = self.name.iter().position(|&c| c == 0).unwrap_or(16);
        core::str::from_utf8(&self.name[..n]).unwrap_or("?")
    }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub segment: usize,
    pub segname: [u8; 16],
    pub sectname: [u8; 16],
    pub addr: u64,
    pub size: u64,
    /// log2 of the section alignment.
    pub align: u32,
    pub ty: u32,
}

impl Section {
    /// `SEGMENT,section`, as llvm-objdump and ld print it.
    pub fn name(&self) -> alloc::string::String {
        let n = |b: &[u8; 16]| {
            let e = b.iter().position(|&c| c == 0).unwrap_or(16);
            alloc::string::String::from(core::str::from_utf8(&b[..e]).unwrap_or("?"))
        };
        alloc::format!("{},{}", n(&self.segname), n(&self.sectname))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepKind {
    Normal,
    Weak,
    Reexport,
    Upward,
    Lazy,
}

impl DepKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DepKind::Normal => "normal",
            DepKind::Weak => "weak",
            DepKind::Reexport => "reexport",
            DepKind::Upward => "upward",
            DepKind::Lazy => "lazy",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Dep<'a> {
    pub kind: DepKind,
    pub path: &'a str,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Blob {
    pub off: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DyldInfo {
    pub rebase: Blob,
    pub bind: Blob,
    pub weak_bind: Blob,
    pub lazy_bind: Blob,
    pub export: Blob,
}

#[derive(Debug)]
pub struct Image<'a> {
    pub bytes: &'a [u8],
    pub kind: Kind,
    pub flags: u32,
    pub segments: Vec<Segment>,
    pub sections: Vec<Section>,
    /// LC_MAIN (entryoff, stacksize)
    pub main: Option<(u64, u64)>,
    /// Unslid virtual address of a dylib LC_ROUTINES_64 initializer.
    pub routine: Option<u64>,
    pub dylinker: Option<&'a str>,
    pub id: Option<&'a str>,
    pub deps: Vec<Dep<'a>>,
    pub rpaths: Vec<&'a str>,
    pub dyld_info: Option<DyldInfo>,
    pub chained: Option<Blob>,
    pub exports_trie: Option<Blob>,
    /// Every unsupported mechanism found, in load-command order.
    pub unsupported: Vec<Unsupported>,
    /// Commands accepted but deliberately not acted on (signature, symbols, ...).
    pub ignored: Vec<u32>,
}

impl<'a> Image<'a> {
    // A command selects a parsing budget only. C03 checks the signature
    // and repeats the plan before mapping.
    pub(crate) fn large_dylib(&self, aliases: bool, large_store: bool) -> bool {
        aliases
            && large_store
            && self.kind == Kind::Dylib
            && self.ignored.contains(&LC_CODE_SIGNATURE)
    }

    /// Address of the Mach header (the segment mapping file offset 0), unslid.
    pub fn base(&self) -> u64 {
        self.segments
            .iter()
            .find(|s| s.fileoff == 0 && s.filesize != 0 && s.vmsize != 0)
            .map(|s| s.vmaddr)
            .unwrap_or(0)
    }

    /// No MH_TWOLEVEL: binds are resolved by searching every loaded image in load order.
    pub fn is_flat(&self) -> bool {
        self.flags & MH_TWOLEVEL == 0
    }

    pub fn is_pie(&self) -> bool {
        self.kind == Kind::Dylib || self.flags & MH_PIE != 0
    }

    pub fn segment_of_va(&self, va: u64) -> Option<usize> {
        self.segments
            .iter()
            .position(|s| va >= s.vmaddr && va - s.vmaddr < s.vmsize)
    }
}

pub fn is_relative(path: &str) -> bool {
    path.starts_with('@')
        || !path.starts_with('/')
        || path.split('/').any(|c| c == ".." || c == ".")
}

fn blob_in_file(len: usize, b: Blob, at: u64, what: &'static str) -> Result<Blob, Malformed> {
    let end = (b.off as u64) + (b.size as u64);
    if end > len as u64 {
        return Err(Malformed { what, at });
    }
    Ok(b)
}

pub fn parse(bytes: &[u8]) -> Result<Image<'_>, Malformed> {
    parse_dependency(bytes, false)
}

pub const HOST_DYLIB_BYTES: usize = 65 << 20;

/// Select the widened dependency parser only for explicit CPU or host planning.
/// The caller must still verify any signature before mapping.
pub fn parse_dependency(bytes: &[u8], host: bool) -> Result<Image<'_>, Malformed> {
    let oversized = bytes.len() > MAX_IMAGE_BYTES;
    if oversized && (!host || bytes.len() > HOST_DYLIB_BYTES) {
        return Err(Malformed {
            what: "image too large",
            at: 0,
        });
    }
    let magic = u32_at(bytes, 0, "header")?;
    if magic != MH_MAGIC_64 {
        return Err(Malformed {
            what: "not a thin 64-bit little-endian Mach-O",
            at: 0,
        });
    }
    let cpu = u32_at(bytes, 4, "header")?;
    let sub = u32_at(bytes, 8, "header")?;
    let filetype = u32_at(bytes, 12, "header")?;
    let ncmds = u32_at(bytes, 16, "header")?;
    let sizeofcmds = u32_at(bytes, 20, "header")? as u64;
    let flags = u32_at(bytes, 24, "header")?;
    let mut unsupported = Vec::new();
    if cpu != CPU_TYPE_ARM64 {
        return Err(Malformed {
            what: "cpu type is not arm64",
            at: 4,
        });
    }
    if sub & 0x00ff_ffff != CPU_SUBTYPE_ARM64_ALL {
        unsupported.push(Unsupported::CpuSubtype(sub));
    }
    let kind = match filetype {
        MH_EXECUTE => Kind::Executable,
        MH_DYLIB => Kind::Dylib,
        other => {
            unsupported.push(Unsupported::FileType(other));
            Kind::Dylib
        }
    };
    if flags & MH_BINDS_TO_WEAK != 0 {
        unsupported.push(Unsupported::WeakCoalescing);
    }
    if flags & !(KNOWN_FLAGS | MH_BINDS_TO_WEAK) != 0 {
        unsupported.push(Unsupported::HeaderFlags(
            flags & !(KNOWN_FLAGS | MH_BINDS_TO_WEAK),
        ));
    }
    if ncmds > MAX_CMDS {
        return Err(Malformed {
            what: "too many load commands",
            at: 16,
        });
    }
    let cmds_end = 32u64.checked_add(sizeofcmds).ok_or(Malformed {
        what: "sizeofcmds",
        at: 20,
    })?;
    if cmds_end > bytes.len() as u64 {
        return Err(Malformed {
            what: "load commands past end of file",
            at: 20,
        });
    }

    let mut img = Image {
        bytes,
        kind,
        flags,
        segments: Vec::new(),
        sections: Vec::new(),
        main: None,
        routine: None,
        dylinker: None,
        id: None,
        deps: Vec::new(),
        rpaths: Vec::new(),
        dyld_info: None,
        chained: None,
        exports_trie: None,
        unsupported,
        ignored: Vec::new(),
    };

    let mut encryption_seen = false;
    let mut p = 32u64;
    for _ in 0..ncmds {
        let cmd = u32_at(bytes, p, "load command")?;
        let size = u32_at(bytes, p + 4, "load command")? as u64;
        if size < 8 || size % 8 != 0 || p + size > cmds_end {
            return Err(Malformed {
                what: "load command size",
                at: p,
            });
        }
        let end = p + size;
        match cmd {
            LC_SEGMENT_64 => {
                if size < 72 {
                    return Err(Malformed {
                        what: "segment command size",
                        at: p,
                    });
                }
                let nsects = u32_at(bytes, p + 64, "segment")? as u64;
                if 72 + 80 * nsects != size {
                    return Err(Malformed {
                        what: "segment section count",
                        at: p,
                    });
                }
                if img.segments.len() >= MAX_SEGMENTS {
                    return Err(Malformed {
                        what: "too many segments",
                        at: p,
                    });
                }
                let seg = Segment {
                    name: name16(bytes, p + 8, "segment")?,
                    vmaddr: u64_at(bytes, p + 24, "segment")?,
                    vmsize: u64_at(bytes, p + 32, "segment")?,
                    fileoff: u64_at(bytes, p + 40, "segment")?,
                    filesize: u64_at(bytes, p + 48, "segment")?,
                    maxprot: u32_at(bytes, p + 56, "segment")?,
                    initprot: u32_at(bytes, p + 60, "segment")?,
                };
                let at = p;
                // A file-only segment (vmsize 0, filesize > 0, no access, e.g. Go's
                // __DWARF) is validated against the file and never mapped. Any other
                // segment must fit its file bytes inside its VM range.
                let file_only = seg.is_file_only();
                if seg.vmaddr.checked_add(seg.vmsize).is_none()
                    || seg
                        .fileoff
                        .checked_add(seg.filesize)
                        .map_or(true, |e| e > bytes.len() as u64)
                    || (seg.filesize > seg.vmsize && !file_only)
                    || (seg.vmsize == 0
                        && seg.filesize != 0
                        && (seg.initprot | seg.maxprot) & 7 != 0)
                    || seg.initprot & !seg.maxprot & 7 != 0
                {
                    return Err(Malformed {
                        what: "segment bounds",
                        at,
                    });
                }
                let si = img.segments.len();
                for s in 0..nsects {
                    let q = p + 72 + 80 * s;
                    let sec = Section {
                        segment: si,
                        sectname: name16(bytes, q, "section")?,
                        segname: name16(bytes, q + 16, "section")?,
                        addr: u64_at(bytes, q + 32, "section")?,
                        size: u64_at(bytes, q + 40, "section")?,
                        align: u32_at(bytes, q + 52, "section")?,
                        ty: u32_at(bytes, q + 64, "section")? & SECTION_TYPE,
                    };
                    if file_only {
                        // Never mapped: its sections' addresses mean nothing here, so
                        // their bytes must lie in the segment's file range instead, and
                        // only plain data can live there.
                        let off = u32_at(bytes, q + 48, "section")? as u64;
                        let inside = off >= seg.fileoff
                            && off
                                .checked_add(sec.size)
                                .map_or(false, |e| e <= seg.fileoff + seg.filesize);
                        if !inside || sec.ty != S_REGULAR {
                            return Err(Malformed {
                                what: "section in file-only segment",
                                at: q,
                            });
                        }
                        continue;
                    }
                    let inside = sec.addr >= seg.vmaddr
                        && sec
                            .addr
                            .checked_add(sec.size)
                            .map_or(false, |e| e <= seg.vmaddr + seg.vmsize);
                    if !inside {
                        return Err(Malformed {
                            what: "section outside its segment",
                            at: q,
                        });
                    }
                    match sec.ty {
                        // 0x11-0x13 (template data, zerofill, descriptors) are planned by
                        // tlv.rs; the aliases planner checks imported pointer slots.
                        S_THREAD_LOCAL_VARIABLE_POINTERS => {
                            if Some(u32_at(bytes, q + 48, "TLV pointer offset")? as u64)
                                != seg.fileoff.checked_add(sec.addr - seg.vmaddr)
                            {
                                return Err(Malformed {
                                    what: "TLV pointer file offset",
                                    at: q,
                                });
                            }
                            img.unsupported.push(Unsupported::TlvVariablePointers)
                        }
                        S_THREAD_LOCAL_INIT_FUNCTION_POINTERS => {
                            img.unsupported.push(Unsupported::TlvInitFunctions)
                        }
                        S_INIT_FUNC_OFFSETS => {
                            if Some(u32_at(bytes, q + 48, "initializer offset")? as u64)
                                != seg.fileoff.checked_add(sec.addr - seg.vmaddr)
                            {
                                return Err(Malformed {
                                    what: "initializer section file offset",
                                    at: q,
                                });
                            }
                            img.unsupported.push(Unsupported::InitFuncOffsets)
                        }
                        S_MOD_TERM_FUNC_POINTERS => img.unsupported.push(Unsupported::TermFuncs),
                        _ => {}
                    }
                    if img.sections.len() >= MAX_SECTIONS {
                        return Err(Malformed {
                            what: "too many sections",
                            at: q,
                        });
                    }
                    img.sections.push(sec);
                }
                img.segments.push(seg);
            }
            LC_MAIN => {
                if size != 24 || img.main.is_some() {
                    return Err(Malformed {
                        what: "LC_MAIN",
                        at: p,
                    });
                }
                img.main = Some((
                    u64_at(bytes, p + 8, "LC_MAIN")?,
                    u64_at(bytes, p + 16, "LC_MAIN")?,
                ));
            }
            LC_SUB_FRAMEWORK | LC_SUB_CLIENT if host && filetype == MH_DYLIB => {
                // Link-time umbrella and allowable-client names. Neither
                // loads a library nor consumes a two-level bind ordinal.
                let what = "sub-framework or client metadata";
                if !(16..=1040).contains(&size)
                    || u32_at(bytes, p + 8, what)? != 12
                    || (cmd == LC_SUB_FRAMEWORK && img.ignored.contains(&cmd))
                {
                    return Err(Malformed { what, at: p });
                }
                let name = cstr(bytes, p + 12, end, what)?;
                let used = 12 + name.len() as u64;
                if name.is_empty()
                    || name.len() > 1024
                    || name.contains('/')
                    || name.chars().any(char::is_control)
                    || (used + 1).next_multiple_of(8) != size
                    || slice(bytes, p + used, size - used, what)?
                        .iter()
                        .any(|&b| b != 0)
                {
                    return Err(Malformed { what, at: p });
                }
                img.ignored.push(cmd);
            }
            LC_LOAD_DYLINKER => {
                let off = u32_at(bytes, p + 8, "LC_LOAD_DYLINKER")? as u64;
                if off < 12 || off >= size || img.dylinker.is_some() {
                    return Err(Malformed {
                        what: "LC_LOAD_DYLINKER",
                        at: p,
                    });
                }
                img.dylinker = Some(cstr(bytes, p + off, end, "LC_LOAD_DYLINKER")?);
            }
            LC_ID_DYLIB | LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB
            | LC_LOAD_UPWARD_DYLIB | LC_LAZY_LOAD_DYLIB => {
                let off = u32_at(bytes, p + 8, "dylib command")? as u64;
                if size < 24 || off < 24 || off >= size {
                    return Err(Malformed {
                        what: "dylib command",
                        at: p,
                    });
                }
                let path = cstr(bytes, p + off, end, "dylib path")?;
                if cmd == LC_ID_DYLIB {
                    if img.id.is_some() {
                        return Err(Malformed {
                            what: "duplicate LC_ID_DYLIB",
                            at: p,
                        });
                    }
                    img.id = Some(path);
                } else {
                    let kind = match cmd {
                        LC_LOAD_DYLIB => DepKind::Normal,
                        LC_LOAD_WEAK_DYLIB => DepKind::Weak,
                        LC_REEXPORT_DYLIB => DepKind::Reexport,
                        LC_LOAD_UPWARD_DYLIB => DepKind::Upward,
                        _ => DepKind::Lazy,
                    };
                    match kind {
                        DepKind::Reexport => img.unsupported.push(Unsupported::ReexportDylib),
                        DepKind::Upward => img.unsupported.push(Unsupported::UpwardDylib),
                        DepKind::Lazy => img.unsupported.push(Unsupported::LazyLoadDylib),
                        _ => {}
                    }
                    if is_relative(path) {
                        img.unsupported.push(Unsupported::RelativeDylibPath);
                    }
                    if img.deps.len() >= MAX_DEPS {
                        return Err(Malformed {
                            what: "too many dependencies",
                            at: p,
                        });
                    }
                    img.deps.push(Dep { kind, path });
                }
            }
            LC_DYLD_INFO | LC_DYLD_INFO_ONLY => {
                if size != 48 || img.dyld_info.is_some() {
                    return Err(Malformed {
                        what: "LC_DYLD_INFO",
                        at: p,
                    });
                }
                let mut w = [Blob::default(); 5];
                for (i, b) in w.iter_mut().enumerate() {
                    let q = p + 8 + 8 * i as u64;
                    *b = blob_in_file(
                        bytes.len(),
                        Blob {
                            off: u32_at(bytes, q, "LC_DYLD_INFO")?,
                            size: u32_at(bytes, q + 4, "LC_DYLD_INFO")?,
                        },
                        q,
                        "LC_DYLD_INFO blob outside file",
                    )?;
                }
                img.dyld_info = Some(DyldInfo {
                    rebase: w[0],
                    bind: w[1],
                    weak_bind: w[2],
                    lazy_bind: w[3],
                    export: w[4],
                });
                if w[2].size != 0 {
                    img.unsupported.push(Unsupported::WeakCoalescing);
                }
            }
            LC_DYLD_CHAINED_FIXUPS | LC_DYLD_EXPORTS_TRIE => {
                if size != 16 {
                    return Err(Malformed {
                        what: "linkedit data command",
                        at: p,
                    });
                }
                let b = blob_in_file(
                    bytes.len(),
                    Blob {
                        off: u32_at(bytes, p + 8, "linkedit")?,
                        size: u32_at(bytes, p + 12, "linkedit")?,
                    },
                    p,
                    "linkedit blob outside file",
                )?;
                let slot = if cmd == LC_DYLD_CHAINED_FIXUPS {
                    &mut img.chained
                } else {
                    &mut img.exports_trie
                };
                if slot.is_some() {
                    return Err(Malformed {
                        what: "duplicate linkedit data command",
                        at: p,
                    });
                }
                *slot = Some(b);
            }
            // Only the executable profile consumes run paths. Keep dylib commands opaque.
            LC_RPATH if img.kind != Kind::Executable => img.unsupported.push(Unsupported::Rpath),
            LC_RPATH => {
                let off = u32_at(bytes, p + 8, "LC_RPATH")? as u64;
                if size < 12 || off < 12 || off >= size {
                    return Err(Malformed {
                        what: "LC_RPATH",
                        at: p,
                    });
                }
                img.rpaths.push(cstr(bytes, p + off, end, "LC_RPATH")?);
                img.unsupported.push(Unsupported::Rpath);
            }
            LC_ROUTINES_64 if kind == Kind::Dylib => {
                let what = "LC_ROUTINES_64";
                if img.routine.is_some()
                    || size != 72
                    || slice(bytes, p + 16, 56, what)?.iter().any(|&b| b != 0)
                {
                    return Err(Malformed { what, at: p });
                }
                img.routine = Some(u64_at(bytes, p + 8, what)?);
                img.unsupported.push(Unsupported::LoadCommand(cmd));
            }
            LC_UNIXTHREAD => img.unsupported.push(Unsupported::UnixThreadEntry),
            LC_ENCRYPTION_INFO_64 => {
                let what = "LC_ENCRYPTION_INFO_64";
                if encryption_seen || size != 24 {
                    return Err(Malformed { what, at: p });
                }
                encryption_seen = true;
                let off = u64::from(u32_at(bytes, p + 8, what)?);
                let len = u64::from(u32_at(bytes, p + 12, what)?);
                slice(bytes, off, len, what)?;
                if u32_at(bytes, p + 20, what)? != 0 {
                    return Err(Malformed { what, at: p + 20 });
                }
                if u32_at(bytes, p + 16, what)? != 0 {
                    img.unsupported.push(Unsupported::Encryption);
                }
            }
            LC_SYMTAB
            | LC_DYSYMTAB
            | LC_UUID
            | LC_CODE_SIGNATURE
            | LC_SEGMENT_SPLIT_INFO
            | LC_FUNCTION_STARTS
            | LC_DATA_IN_CODE
            | LC_SOURCE_VERSION
            | LC_BUILD_VERSION
            | LC_VERSION_MIN_MACOSX => img.ignored.push(cmd),
            other => img.unsupported.push(Unsupported::LoadCommand(other)),
        }
        p = end;
    }
    if p != cmds_end {
        return Err(Malformed {
            what: "sizeofcmds does not match commands",
            at: 20,
        });
    }
    if img.dyld_info.is_some() && (img.chained.is_some() || img.exports_trie.is_some()) {
        img.unsupported.push(Unsupported::MixedFixupFormats);
    }
    match img.kind {
        Kind::Executable => {
            if img.main.is_none() && !img.unsupported.contains(&Unsupported::UnixThreadEntry) {
                return Err(Malformed {
                    what: "executable without LC_MAIN",
                    at: 0,
                });
            }
            if img.id.is_some() {
                return Err(Malformed {
                    what: "executable with LC_ID_DYLIB",
                    at: 0,
                });
            }
        }
        Kind::Dylib => {
            if img.id.is_none() && filetype == MH_DYLIB {
                return Err(Malformed {
                    what: "dylib without LC_ID_DYLIB",
                    at: 0,
                });
            }
            if img.main.is_some() {
                return Err(Malformed {
                    what: "dylib with LC_MAIN",
                    at: 0,
                });
            }
        }
    }
    // Segments must not overlap in VM and the header must be mapped.
    for (i, a) in img.segments.iter().enumerate() {
        for b in &img.segments[i + 1..] {
            if a.vmsize != 0
                && b.vmsize != 0
                && a.vmaddr < b.vmaddr + b.vmsize
                && b.vmaddr < a.vmaddr + a.vmsize
            {
                return Err(Malformed {
                    what: "overlapping segments",
                    at: 0,
                });
            }
        }
    }
    if !img
        .segments
        .iter()
        .any(|s| s.fileoff == 0 && s.vmsize != 0 && s.filesize >= cmds_end)
    {
        return Err(Malformed {
            what: "header not covered by a segment",
            at: 0,
        });
    }
    if !img.ignored.contains(&LC_CODE_SIGNATURE) {
        for &cmd in &img.ignored {
            if matches!(cmd, LC_SUB_FRAMEWORK | LC_SUB_CLIENT) {
                img.unsupported.push(Unsupported::LoadCommand(cmd));
            }
        }
    }
    if oversized && !img.large_dylib(true, true) {
        return Err(Malformed {
            what: "image too large",
            at: 0,
        });
    }
    Ok(img)
}
