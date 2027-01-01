//! L01 host side: a pure thread-local-variable plan for one arm64 Mach-O image.
//!
//! Given the bytes of an image, this finds everything a loader needs to make `__thread`
//! variables work, and nothing else:
//!
//! - the **template**: the `S_THREAD_LOCAL_REGULAR` and `S_THREAD_LOCAL_ZEROFILL` sections, as
//!   one range (start, size, the prefix that holds initial bytes, alignment);
//! - the **descriptors** in `S_THREAD_LOCAL_VARIABLES` sections, 24 bytes each
//!   (`thunk`, `key`, `offset`), with the fixup that binds each thunk;
//! - the count of `S_THREAD_LOCAL_VARIABLE_POINTERS` slots.
//!
//! It maps and executes nothing. Problems are typed errors (`fail` for a malformed or
//! inconsistent image, `unsupported` for a mechanism Tirol does not handle yet); the planner
//! never guesses. Original code written from public Mach-O format facts (see README.md).
#![no_std]
extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const MH_MAGIC_64: u32 = 0xfeed_facf;
pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;
pub const MH_EXECUTE: u32 = 2;
pub const MH_DYLIB: u32 = 6;
pub const MH_HAS_TLV_DESCRIPTORS: u32 = 0x80_0000;

pub const LC_REQ_DYLD: u32 = 0x8000_0000;
pub const LC_SEGMENT_64: u32 = 0x19;
pub const LC_LOAD_DYLIB: u32 = 0xc;
pub const LC_LOAD_WEAK_DYLIB: u32 = 0x18 | LC_REQ_DYLD;
pub const LC_REEXPORT_DYLIB: u32 = 0x1f | LC_REQ_DYLD;
pub const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
pub const LC_LOAD_UPWARD_DYLIB: u32 = 0x23 | LC_REQ_DYLD;
pub const LC_DYLD_INFO: u32 = 0x22;
pub const LC_DYLD_INFO_ONLY: u32 = 0x22 | LC_REQ_DYLD;
pub const LC_DYLD_CHAINED_FIXUPS: u32 = 0x34 | LC_REQ_DYLD;

pub const S_ZEROFILL: u32 = 0x1;
pub const S_THREAD_LOCAL_REGULAR: u32 = 0x11;
pub const S_THREAD_LOCAL_ZEROFILL: u32 = 0x12;
pub const S_THREAD_LOCAL_VARIABLES: u32 = 0x13;
pub const S_THREAD_LOCAL_VARIABLE_POINTERS: u32 = 0x14;
pub const S_THREAD_LOCAL_INIT_FUNCTION_POINTERS: u32 = 0x15;

pub const VM_PROT_WRITE: u32 = 0x2;

/// One descriptor: `void *(*thunk)(desc *)`, `u64 key`, `u64 offset`.
pub const DESCRIPTOR_SIZE: u64 = 24;
/// The import every descriptor thunk must bind to in an untouched image.
pub const BOOTSTRAP: &str = "__tlv_bootstrap";
/// Largest template alignment the guest runtime accepts (one 4 KiB page, 2^12).
pub const MAX_ALIGN_LOG2: u32 = 12;

pub const DYLD_CHAINED_PTR_64: u16 = 2;
pub const DYLD_CHAINED_PTR_64_OFFSET: u16 = 6;
pub const DYLD_CHAINED_PTR_START_NONE: u16 = 0xffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The image is malformed or inconsistent.
    Fail,
    /// A real mechanism Tirol does not handle yet.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub reason: &'static str,
    pub detail: String,
}

fn fail(reason: &'static str, detail: String) -> Error {
    Error {
        kind: Kind::Fail,
        reason,
        detail,
    }
}
fn unsupported(reason: &'static str, detail: String) -> Error {
    Error {
        kind: Kind::Unsupported,
        reason,
        detail,
    }
}

pub type R<T> = Result<T, Error>;

#[derive(Clone, Debug)]
pub struct Segment {
    pub name: String,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub initprot: u32,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub segname: String,
    pub sectname: String,
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
    pub align: u32,
    pub flags: u32,
    pub segment: usize,
}

impl Section {
    pub fn kind(&self) -> u32 {
        self.flags & 0xff
    }
    fn name(&self) -> String {
        format!("{},{}", self.segname, self.sectname)
    }
}

/// How the thunk word of a descriptor is fixed up at load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thunk {
    /// Bound to an imported symbol. `dylib` is the install name, or a special ordinal
    /// spelled `self`, `main`, `flat` or `weak`.
    Bind {
        symbol: String,
        dylib: String,
        addend: i64,
    },
    /// Rebased to an address inside the image (unslid target).
    Rebase { target: u64 },
    /// No fixup: the word is a raw value.
    Raw { value: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub vmaddr: u64,
    pub offset: u64,
    pub thunk: Thunk,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// Unslid address of the first thread-local section; descriptor offsets count from here.
    pub vmaddr: u64,
    /// Bytes each thread gets.
    pub size: u64,
    /// Leading bytes copied from the (fixed-up) image; the rest is zeroed.
    pub init_size: u64,
    /// Block alignment, log2.
    pub align_log2: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub flag: bool,
    pub template: Option<Template>,
    pub descriptors: Vec<Descriptor>,
    pub variable_pointers: u64,
    /// Fixups inside the template's initial bytes. The loader applies them to the image
    /// before any thread copies the template, so copies hold slid pointers.
    pub template_fixups: u64,
    /// Thread-local sections in load-command order, as (segment,section, kind, addr, size).
    pub sections: Vec<(String, u32, u64, u64)>,
}

// ---------------------------------------------------------------------------------------
// Reading

struct Rd<'a> {
    b: &'a [u8],
}

impl<'a> Rd<'a> {
    fn u8(&self, o: u64) -> R<u8> {
        self.b
            .get(o as usize)
            .copied()
            .ok_or_else(|| fail("truncated", format!("byte at {o:#x}")))
    }
    fn bytes(&self, o: u64, n: u64) -> R<&'a [u8]> {
        let end = o
            .checked_add(n)
            .ok_or_else(|| fail("truncated", format!("{o:#x}+{n:#x}")))?;
        if end > self.b.len() as u64 {
            return Err(fail(
                "truncated",
                format!("{o:#x}+{n:#x} beyond {:#x}", self.b.len()),
            ));
        }
        Ok(&self.b[o as usize..end as usize])
    }
    fn u16(&self, o: u64) -> R<u16> {
        let s = self.bytes(o, 2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&self, o: u64) -> R<u32> {
        let s = self.bytes(o, 4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&self, o: u64) -> R<u64> {
        let s = self.bytes(o, 8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Ok(u64::from_le_bytes(a))
    }
    fn name16(&self, o: u64) -> R<String> {
        let s = self.bytes(o, 16)?;
        let n = s.iter().position(|&c| c == 0).unwrap_or(16);
        Ok(String::from_utf8_lossy(&s[..n]).into())
    }
    fn cstr(&self, o: u64, limit: u64) -> R<String> {
        let mut out = Vec::new();
        let mut i = o;
        while i < limit {
            let c = self.u8(i)?;
            if c == 0 {
                return Ok(String::from_utf8_lossy(&out).into());
            }
            out.push(c);
            i += 1;
        }
        Err(fail("truncated", format!("unterminated string at {o:#x}")))
    }
}

pub struct Image<'a> {
    rd: Rd<'a>,
    pub filetype: u32,
    pub flags: u32,
    pub segments: Vec<Segment>,
    pub sections: Vec<Section>,
    pub dylibs: Vec<String>,
    chained: Option<(u64, u64)>,
    dyld_info: bool,
}

pub fn parse(bytes: &[u8]) -> R<Image<'_>> {
    let rd = Rd { b: bytes };
    if rd.u32(0)? != MH_MAGIC_64 {
        return Err(fail("bad_magic", String::new()));
    }
    let cpu = rd.u32(4)?;
    if cpu != CPU_TYPE_ARM64 {
        return Err(fail("bad_cpu", format!("{cpu:#x}")));
    }
    let filetype = rd.u32(12)?;
    if filetype != MH_EXECUTE && filetype != MH_DYLIB {
        return Err(unsupported("file_type", format!("{filetype}")));
    }
    let ncmds = rd.u32(16)? as u64;
    let sizeofcmds = rd.u32(20)? as u64;
    let flags = rd.u32(24)?;
    let end = 32 + sizeofcmds;
    rd.bytes(32, sizeofcmds)?;
    let mut img = Image {
        rd,
        filetype,
        flags,
        segments: Vec::new(),
        sections: Vec::new(),
        dylibs: Vec::new(),
        chained: None,
        dyld_info: false,
    };
    let mut o = 32u64;
    for i in 0..ncmds {
        if o + 8 > end {
            return Err(fail("truncated", format!("load command {i}")));
        }
        let cmd = img.rd.u32(o)?;
        let size = img.rd.u32(o + 4)? as u64;
        if size < 8 || size % 8 != 0 || o + size > end {
            return Err(fail("bad_load_command", format!("{i} size {size:#x}")));
        }
        match cmd {
            LC_SEGMENT_64 => img.segment(o, size)?,
            LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB | LC_LAZY_LOAD_DYLIB
            | LC_LOAD_UPWARD_DYLIB => {
                let noff = img.rd.u32(o + 8)? as u64;
                if noff < 24 || noff >= size {
                    return Err(fail("bad_load_command", format!("{i} dylib name")));
                }
                let n = img.rd.cstr(o + noff, o + size)?;
                img.dylibs.push(n);
            }
            LC_DYLD_CHAINED_FIXUPS => {
                let off = img.rd.u32(o + 8)? as u64;
                let sz = img.rd.u32(o + 12)? as u64;
                img.rd.bytes(off, sz)?;
                img.chained = Some((off, sz));
            }
            LC_DYLD_INFO | LC_DYLD_INFO_ONLY => {
                // Only bind/rebase opcode streams matter for descriptors.
                let rebase = img.rd.u32(o + 12)?;
                let bind = img.rd.u32(o + 20)?;
                let weak = img.rd.u32(o + 28)?;
                let lazy = img.rd.u32(o + 36)?;
                img.dyld_info = rebase | bind | weak | lazy != 0;
            }
            _ => {}
        }
        o += size;
    }
    Ok(img)
}

impl<'a> Image<'a> {
    fn segment(&mut self, o: u64, size: u64) -> R<()> {
        let rd = &self.rd;
        let nsects = rd.u32(o + 64)? as u64;
        if 72 + nsects * 80 > size {
            return Err(fail("bad_load_command", format!("segment at {o:#x}")));
        }
        let seg = Segment {
            name: rd.name16(o + 8)?,
            vmaddr: rd.u64(o + 24)?,
            vmsize: rd.u64(o + 32)?,
            fileoff: rd.u64(o + 40)?,
            filesize: rd.u64(o + 48)?,
            initprot: rd.u32(o + 60)?,
        };
        if seg.filesize > seg.vmsize
            || seg.vmaddr.checked_add(seg.vmsize).is_none()
            || seg
                .fileoff
                .checked_add(seg.filesize)
                .map_or(true, |e| e > rd.b.len() as u64)
        {
            return Err(fail("segment_bounds", seg.name.clone()));
        }
        let si = self.segments.len();
        for k in 0..nsects {
            let s = o + 72 + k * 80;
            let sec = Section {
                sectname: rd.name16(s)?,
                segname: rd.name16(s + 16)?,
                addr: rd.u64(s + 32)?,
                size: rd.u64(s + 40)?,
                offset: rd.u32(s + 48)?,
                align: rd.u32(s + 52)?,
                flags: rd.u32(s + 64)?,
                segment: si,
            };
            let send = sec.addr.checked_add(sec.size);
            if sec.addr < seg.vmaddr || send.map_or(true, |e| e > seg.vmaddr + seg.vmsize) {
                return Err(fail("section_bounds", sec.name()));
            }
            self.sections.push(sec);
        }
        self.segments.push(seg);
        Ok(())
    }

    /// File offset of an unslid address that has file backing.
    fn file_of(&self, vmaddr: u64, n: u64) -> R<u64> {
        for s in &self.segments {
            if vmaddr >= s.vmaddr && vmaddr + n <= s.vmaddr + s.filesize {
                return Ok(s.fileoff + (vmaddr - s.vmaddr));
            }
        }
        Err(fail("no_file_backing", format!("{vmaddr:#x}")))
    }

    fn dylib_name(&self, ordinal: i64) -> R<String> {
        Ok(match ordinal {
            0 => "self".into(),
            -1 => "main".into(),
            -2 => "flat".into(),
            -3 => "weak".into(),
            n if n >= 1 && (n as usize) <= self.dylibs.len() => self.dylibs[n as usize - 1].clone(),
            n => return Err(fail("bad_ordinal", format!("{n}"))),
        })
    }

    /// Decode every chained fixup into (unslid address, thunk-like meaning).
    fn chained_fixups(&self) -> R<Vec<(u64, Thunk)>> {
        let (base, size) = match self.chained {
            Some(c) => c,
            None => return Ok(Vec::new()),
        };
        let rd = &self.rd;
        let lim = base + size;
        let version = rd.u32(base)?;
        if version != 0 {
            return Err(unsupported("chained_version", format!("{version}")));
        }
        let starts = base + rd.u32(base + 4)? as u64;
        let imports = base + rd.u32(base + 8)? as u64;
        let symbols = base + rd.u32(base + 12)? as u64;
        let count = rd.u32(base + 16)? as u64;
        let ifmt = rd.u32(base + 20)?;
        let sfmt = rd.u32(base + 24)?;
        if sfmt != 0 {
            return Err(unsupported("chained_symbols_format", format!("{sfmt}")));
        }
        let isize = match ifmt {
            1 => 4,
            2 => 8,
            3 => 16,
            _ => return Err(unsupported("chained_imports_format", format!("{ifmt}"))),
        };
        if imports + count * isize > lim {
            return Err(fail("truncated", "chained imports".into()));
        }
        let import = |i: u64| -> R<(String, String, i64)> {
            if i >= count {
                return Err(fail("bad_import", format!("{i}")));
            }
            let p = imports + i * isize;
            let (ord, name_off, addend) = match ifmt {
                1 | 2 => {
                    let w = rd.u32(p)?;
                    let add = if ifmt == 2 {
                        rd.u32(p + 4)? as i32 as i64
                    } else {
                        0
                    };
                    ((w & 0xff) as u8 as i8 as i64, (w >> 9) as u64, add)
                }
                _ => {
                    let w = rd.u64(p)?;
                    let ord = (w & 0xffff) as u16 as i16 as i64;
                    (ord, w >> 32, rd.u64(p + 8)? as i64)
                }
            };
            let name = rd.cstr(symbols + name_off, lim)?;
            Ok((name, self.dylib_name(ord)?, addend))
        };
        let nseg = rd.u32(starts)? as u64;
        let mut out = Vec::new();
        for si in 0..nseg {
            let so = rd.u32(starts + 4 + si * 4)? as u64;
            if so == 0 {
                continue;
            }
            let sp = starts + so;
            let page_size = rd.u16(sp + 4)? as u64;
            let fmt = rd.u16(sp + 6)?;
            let pages = rd.u16(sp + 20)? as u64;
            if fmt != DYLD_CHAINED_PTR_64 && fmt != DYLD_CHAINED_PTR_64_OFFSET {
                return Err(unsupported("chained_pointer_format", format!("{fmt}")));
            }
            let seg = self
                .segments
                .get(si as usize)
                .ok_or_else(|| fail("bad_chained_segment", format!("{si}")))?;
            for p in 0..pages {
                let start = rd.u16(sp + 22 + p * 2)?;
                if start == DYLD_CHAINED_PTR_START_NONE {
                    continue;
                }
                let mut addr = seg.vmaddr + p * page_size + start as u64;
                let mut guard = 0u64;
                loop {
                    guard += 1;
                    if guard > (1 << 20) {
                        return Err(fail("chain_loop", format!("{addr:#x}")));
                    }
                    let fo = self.file_of(addr, 8)?;
                    let v = rd.u64(fo)?;
                    let next = (v >> 51) & 0xfff;
                    let t = if v >> 63 == 1 {
                        let (symbol, dylib, add) = import(v & 0xff_ffff)?;
                        let add8 = ((v >> 24) & 0xff) as i64;
                        Thunk::Bind {
                            symbol,
                            dylib,
                            addend: add + add8,
                        }
                    } else {
                        let target = v & 0xf_ffff_ffff;
                        let high8 = (v >> 36) & 0xff;
                        let t = if fmt == DYLD_CHAINED_PTR_64_OFFSET {
                            target + self.preferred_base()
                        } else {
                            target
                        };
                        Thunk::Rebase {
                            target: t | (high8 << 56),
                        }
                    };
                    out.push((addr, t));
                    if next == 0 {
                        break;
                    }
                    addr += next * 4;
                }
            }
        }
        out.sort_by_key(|(a, _)| *a);
        Ok(out)
    }

    fn preferred_base(&self) -> u64 {
        self.segments
            .iter()
            .find(|s| s.fileoff == 0 && s.filesize != 0)
            .map(|s| s.vmaddr)
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------
// Planning

pub fn plan(bytes: &[u8]) -> R<Plan> {
    let img = parse(bytes)?;
    plan_image(&img)
}

pub fn plan_image(img: &Image<'_>) -> R<Plan> {
    let flag = img.flags & MH_HAS_TLV_DESCRIPTORS != 0;
    let mut sections = Vec::new();
    let mut tmpl: Vec<&Section> = Vec::new();
    let mut descs: Vec<&Section> = Vec::new();
    let mut variable_pointers = 0;
    for s in &img.sections {
        match s.kind() {
            S_THREAD_LOCAL_REGULAR | S_THREAD_LOCAL_ZEROFILL => tmpl.push(s),
            S_THREAD_LOCAL_VARIABLES => descs.push(s),
            S_THREAD_LOCAL_VARIABLE_POINTERS => {
                if s.size % 8 != 0 {
                    return Err(fail("pointer_section_size", s.name()));
                }
                variable_pointers += s.size / 8;
            }
            S_THREAD_LOCAL_INIT_FUNCTION_POINTERS => {
                return Err(unsupported("tlv_init_functions", s.name()));
            }
            _ => continue,
        }
        sections.push((s.name(), s.kind(), s.addr, s.size));
    }
    if !descs.is_empty() && !flag {
        return Err(fail("tlv_flag_missing", descs[0].name()));
    }

    // Template: one range from the first to the last thread-local data section.
    let template = if tmpl.is_empty() {
        None
    } else {
        let start = tmpl.iter().map(|s| s.addr).min().unwrap();
        let end = tmpl.iter().map(|s| s.addr + s.size).max().unwrap();
        let mut init_end = start;
        let mut align = 0;
        for s in &tmpl {
            if s.align > MAX_ALIGN_LOG2 {
                return Err(unsupported(
                    "tlv_alignment",
                    format!("{} 2^{}", s.name(), s.align),
                ));
            }
            align = align.max(s.align);
            if s.addr % (1u64 << s.align) != 0 {
                return Err(fail("section_alignment", s.name()));
            }
            if s.kind() == S_THREAD_LOCAL_REGULAR && s.size != 0 {
                if s.offset == 0 {
                    return Err(fail("no_file_backing", s.name()));
                }
                img.file_of(s.addr, s.size)?;
                init_end = init_end.max(s.addr + s.size);
            }
        }
        // The data sections must not overlap each other.
        let mut sorted: Vec<&&Section> = tmpl.iter().collect();
        sorted.sort_by_key(|s| s.addr);
        for w in sorted.windows(2) {
            if w[0].addr + w[0].size > w[1].addr {
                return Err(fail(
                    "section_overlap",
                    format!("{} {}", w[0].name(), w[1].name()),
                ));
            }
        }
        Some(Template {
            vmaddr: start,
            size: end - start,
            init_size: init_end - start,
            align_log2: align,
        })
    };

    let fixups = if descs.is_empty() && template.is_none() {
        Vec::new()
    } else {
        img.chained_fixups()?
    };
    if (!descs.is_empty() || template.is_some()) && img.dyld_info {
        return Err(unsupported(
            "opcode_fixups",
            "LC_DYLD_INFO bind/rebase streams".into(),
        ));
    }
    let fix_at = |a: u64| -> Option<&Thunk> {
        fixups
            .binary_search_by_key(&a, |(x, _)| *x)
            .ok()
            .map(|i| &fixups[i].1)
    };

    let mut descriptors = Vec::new();
    for s in &descs {
        if s.size % DESCRIPTOR_SIZE != 0 {
            return Err(fail(
                "descriptor_section_size",
                format!("{} {:#x}", s.name(), s.size),
            ));
        }
        if s.addr % 8 != 0 {
            return Err(fail("section_alignment", s.name()));
        }
        if img.segments[s.segment].initprot & VM_PROT_WRITE == 0 {
            return Err(fail("descriptor_not_writable", s.name()));
        }
        let tsize = template.as_ref().map(|t| t.size).unwrap_or(0);
        for k in 0..s.size / DESCRIPTOR_SIZE {
            let a = s.addr + k * DESCRIPTOR_SIZE;
            let fo = img.file_of(a, DESCRIPTOR_SIZE)?;
            if fix_at(a + 8).is_some() || fix_at(a + 16).is_some() {
                return Err(fail("descriptor_field_fixup", format!("{a:#x}")));
            }
            let key = img.rd.u64(fo + 8)?;
            let offset = img.rd.u64(fo + 16)?;
            if key != 0 {
                return Err(fail("descriptor_key", format!("{a:#x} key {key:#x}")));
            }
            if offset >= tsize {
                return Err(fail(
                    "descriptor_offset",
                    format!("{a:#x} offset {offset:#x} size {tsize:#x}"),
                ));
            }
            let thunk = match fix_at(a) {
                Some(t) => t.clone(),
                None => Thunk::Raw {
                    value: img.rd.u64(fo)?,
                },
            };
            match &thunk {
                Thunk::Bind { symbol, addend, .. } if symbol == BOOTSTRAP && *addend == 0 => {}
                Thunk::Bind { symbol, .. } => {
                    return Err(fail("thunk_target", format!("{a:#x} {symbol}")));
                }
                _ => return Err(fail("thunk_not_bound", format!("{a:#x}"))),
            }
            descriptors.push(Descriptor {
                vmaddr: a,
                offset,
                thunk,
            });
        }
    }
    let mut template_fixups = 0;
    if let Some(t) = &template {
        for (a, _) in &fixups {
            if *a >= t.vmaddr && *a < t.vmaddr + t.size {
                if *a + 8 > t.vmaddr + t.init_size {
                    return Err(fail("fixup_in_zerofill", format!("{a:#x}")));
                }
                template_fixups += 1;
            }
        }
    }
    Ok(Plan {
        flag,
        template,
        descriptors,
        variable_pointers,
        template_fixups,
        sections,
    })
}

// ---------------------------------------------------------------------------------------
// Output

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

pub fn plan_json(p: &Plan) -> String {
    let mut o = String::from("{\"v\":0,\"status\":\"ok\"");
    o += &format!(",\"flag\":{}", p.flag);
    match &p.template {
        Some(t) => {
            o += &format!(
                ",\"template\":{{\"vmaddr\":\"{:#x}\",\"size\":\"{:#x}\",\"init_size\":\"{:#x}\",\"align_log2\":{}}}",
                t.vmaddr, t.size, t.init_size, t.align_log2
            )
        }
        None => o += ",\"template\":null",
    }
    o += ",\"sections\":[";
    for (i, (n, k, a, s)) in p.sections.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o += &format!(
            "{{\"name\":\"{}\",\"type\":\"{:#x}\",\"addr\":\"{:#x}\",\"size\":\"{:#x}\"}}",
            esc(n),
            k,
            a,
            s
        );
    }
    o += "],\"descriptors\":[";
    for (i, d) in p.descriptors.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let t = match &d.thunk {
            Thunk::Bind {
                symbol,
                dylib,
                addend,
            } => format!(
                "{{\"bind\":\"{}\",\"dylib\":\"{}\",\"addend\":{}}}",
                esc(symbol),
                esc(dylib),
                addend
            ),
            Thunk::Rebase { target } => format!("{{\"rebase\":\"{target:#x}\"}}"),
            Thunk::Raw { value } => format!("{{\"raw\":\"{value:#x}\"}}"),
        };
        o += &format!(
            "{{\"vmaddr\":\"{:#x}\",\"offset\":\"{:#x}\",\"thunk\":{}}}",
            d.vmaddr, d.offset, t
        );
    }
    o += &format!(
        "],\"variable_pointers\":{},\"template_fixups\":{}}}",
        p.variable_pointers, p.template_fixups
    );
    o
}

pub fn error_json(e: &Error) -> String {
    let st = match e.kind {
        Kind::Fail => "fail",
        Kind::Unsupported => "unsupported",
    };
    format!(
        "{{\"v\":0,\"status\":\"{}\",\"reason\":\"{}\",\"detail\":\"{}\"}}",
        st,
        e.reason,
        esc(&e.detail)
    )
}

// ---------------------------------------------------------------------------------------
// Guest registration blob (TLVB v0)
//
// The harness's stand-in for what C05's interpreter will hand the guest runtime for one
// image: the template's initial bytes and the descriptor words exactly as they are in the
// file. Layout, all little-endian u64 unless noted:
//
//   0  magic "TLVB\0\0\0\0"    8  version (0)      16 template size
//   24 init_size               32 align_log2       40 descriptor count
//   48 init bytes, padded to 8; then count * 24 descriptor bytes (thunk word zeroed: the
//   guest binds it to its own __tlv_bootstrap, as a loader would for a chained bind).

pub const BLOB_MAGIC: &[u8; 8] = b"TLVB\0\0\0\0";

pub fn blob(bytes: &[u8], p: &Plan) -> R<Vec<u8>> {
    let img = parse(bytes)?;
    let t = p
        .template
        .as_ref()
        .ok_or_else(|| fail("no_template", String::new()))?;
    if p.template_fixups != 0 {
        // The blob carries file bytes; slid pointers need the real loader (C03/C05).
        return Err(unsupported(
            "blob_template_fixups",
            format!("{}", p.template_fixups),
        ));
    }
    let mut o = Vec::new();
    o.extend_from_slice(BLOB_MAGIC);
    for v in [
        0,
        t.size,
        t.init_size,
        t.align_log2 as u64,
        p.descriptors.len() as u64,
    ] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    if t.init_size != 0 {
        // Initial bytes come from the file; zerofill gaps inside the prefix read as zero.
        let mut init = alloc::vec![0u8; t.init_size as usize];
        for s in img
            .sections
            .iter()
            .filter(|s| s.kind() == S_THREAD_LOCAL_REGULAR)
        {
            let fo = img.file_of(s.addr, s.size)?;
            let at = (s.addr - t.vmaddr) as usize;
            init[at..at + s.size as usize].copy_from_slice(img.rd.bytes(fo, s.size)?);
        }
        o.extend_from_slice(&init);
        while o.len() % 8 != 0 {
            o.push(0);
        }
    }
    for d in &p.descriptors {
        let fo = img.file_of(d.vmaddr, DESCRIPTOR_SIZE)?;
        o.extend_from_slice(&[0u8; 8]);
        o.extend_from_slice(img.rd.bytes(fo + 8, 16)?);
    }
    Ok(o)
}
