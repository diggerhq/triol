//! A12-1: thread-local variables (`__thread`) in the link plan.
//!
//! An image with `__thread` variables carries three kinds of section:
//!
//! - `S_THREAD_LOCAL_VARIABLES` (0x13, `__thread_vars`): descriptors of 24 bytes,
//!   `{thunk, key, offset}`. The thunk is a bind to `__tlv_bootstrap`; key and offset are file
//!   bytes, key 0 and offset the variable's place in the per-thread block.
//! - `S_THREAD_LOCAL_REGULAR` (0x11, `__thread_data`): the initial bytes of the block.
//! - `S_THREAD_LOCAL_ZEROFILL` (0x12, `__thread_bss`): the zeroed rest of the block.
//!
//! The template is one range, from the lowest data or zerofill section to the end of the
//! highest. Its first `init_size` bytes (up to the end of the last data section) are copied
//! into each new thread's block and the rest is zeroed. This module records the ranges, the
//! descriptors and their thunk binds, so that C03 can map them and C05 can call L01's
//! `tirol_tlv_register(init, init_size, size, align_log2, descs, count)` once per image,
//! after binding and before initializers. It decides nothing at run time.
//!
//! Written from public Mach-O format facts (section types, the 24-byte descriptor,
//! `MH_HAS_TLV_DESCRIPTORS`, the `__tlv_bootstrap` import); see README.md.

use crate::macho::{
    Image, Section, MH_HAS_TLV_DESCRIPTORS, S_THREAD_LOCAL_REGULAR, S_THREAD_LOCAL_VARIABLES,
    S_THREAD_LOCAL_ZEROFILL, VM_PROT_WRITE,
};
use crate::plan::{Action, FixupAction};
use crate::read::u64_at;
use crate::{ErrorKind, Unsupported};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// `{thunk, key, offset}`, three little-endian u64.
pub const DESCRIPTOR_SIZE: u64 = 24;
/// The import every descriptor's thunk binds to in an untouched image.
pub const BOOTSTRAP: &str = "__tlv_bootstrap";
/// Largest template alignment L01's runtime accepts (2^12, one 4 KiB page).
pub const MAX_ALIGN_LOG2: u32 = 12;

/// One thread-local section, slid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlvRange {
    /// `SEGMENT,section`
    pub section: String,
    pub va: u64,
    pub size: u64,
}

/// The per-thread block's initial image: `tirol_tlv_register`'s init, init_size, size and
/// align_log2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlvTemplate {
    /// Slid address of the first template byte, inside this image's mapping.
    pub va: u64,
    /// Bytes copied from `va` into each new block (through the end of the last data section).
    pub init_size: u64,
    /// Block size; bytes past `init_size` are zeroed.
    pub total_size: u64,
    pub align_log2: u32,
}

/// The bind in a descriptor's first word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlvThunk {
    /// Always `__tlv_bootstrap`.
    pub symbol: String,
    /// Index into `LinkPlan::images` of the image that exports it.
    pub from: usize,
    /// Its slid address: the value the bind stores before registration replaces it.
    pub value: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlvDescriptor {
    /// Slid address of the descriptor (its thunk word).
    pub addr: u64,
    /// The descriptor's offset word: the variable's place in the block.
    pub offset: u64,
    pub thunk: TlvThunk,
}

/// Everything C03 and C05 need for one image's `__thread` variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedTlv {
    /// `S_THREAD_LOCAL_VARIABLES` sections (`__thread_vars`), in load-command order.
    pub vars: Vec<TlvRange>,
    /// `S_THREAD_LOCAL_REGULAR` sections (`__thread_data`).
    pub data: Vec<TlvRange>,
    /// `S_THREAD_LOCAL_ZEROFILL` sections (`__thread_bss`).
    pub bss: Vec<TlvRange>,
    /// None when the image has no data or zerofill section (and so no descriptor).
    pub template: Option<TlvTemplate>,
    /// Every descriptor, in address order. `descriptors.len()` is the count to register.
    pub descriptors: Vec<TlvDescriptor>,
}

type R<T> = Result<T, (ErrorKind, String)>;

fn bad(why: &'static str, detail: String) -> (ErrorKind, String) {
    (ErrorKind::Tlv { why }, detail)
}

/// File offset of `n` bytes at unslid `va` in section `s`; they must be file-backed.
fn file_of(img: &Image<'_>, s: &Section, va: u64, n: u64) -> Option<u64> {
    let seg = &img.segments[s.segment];
    let rel = va.checked_sub(seg.vmaddr)?;
    let end = rel.checked_add(n)?;
    (end <= seg.filesize).then(|| seg.fileoff + rel)
}

/// Plans one image's TLV. `actions` are this image's sorted fixup actions (slid addresses),
/// `addend_addrs` the slid addresses of binds with a nonzero addend. Ok(None) when the image
/// has neither TLV sections nor MH_HAS_TLV_DESCRIPTORS.
pub fn plan_image(
    img: &Image<'_>,
    slide: u64,
    actions: &[FixupAction],
    addend_addrs: &[u64],
) -> R<Option<PlannedTlv>> {
    let flag = img.flags & MH_HAS_TLV_DESCRIPTORS != 0;
    let of = |ty| img.sections.iter().filter(move |s| s.ty == ty);
    let vars: Vec<&Section> = of(S_THREAD_LOCAL_VARIABLES).collect();
    let mut tmpl: Vec<&Section> = img
        .sections
        .iter()
        .filter(|s| s.ty == S_THREAD_LOCAL_REGULAR || s.ty == S_THREAD_LOCAL_ZEROFILL)
        .collect();
    if !flag && vars.is_empty() && tmpl.is_empty() {
        return Ok(None);
    }
    let range = |s: &Section| TlvRange {
        section: s.name(),
        va: s.addr + slide,
        size: s.size,
    };
    if flag && !vars.iter().any(|s| s.size != 0) {
        return Err(bad(
            "MH_HAS_TLV_DESCRIPTORS without descriptors",
            String::new(),
        ));
    }
    if !vars.is_empty() && !flag {
        return Err(bad(
            "descriptors without MH_HAS_TLV_DESCRIPTORS",
            vars[0].name(),
        ));
    }

    // Template: one range over the data and zerofill sections, all in one segment.
    let template = if tmpl.is_empty() {
        None
    } else {
        tmpl.sort_by_key(|s| s.addr);
        let start = tmpl[0].addr;
        let mut end = start;
        let mut init_end = start;
        let mut align = 0;
        for (k, s) in tmpl.iter().enumerate() {
            if s.align > MAX_ALIGN_LOG2 {
                return Err((
                    ErrorKind::Unsupported(Unsupported::TlvAlignment(s.align)),
                    s.name(),
                ));
            }
            if s.addr % (1u64 << s.align) != 0 {
                return Err(bad("template section misaligned", s.name()));
            }
            if s.segment != tmpl[0].segment {
                return Err(bad("template spans segments", s.name()));
            }
            if k > 0 && s.addr < end {
                return Err(bad("template sections overlap", s.name()));
            }
            align = align.max(s.align);
            end = s.addr + s.size;
            if s.ty == S_THREAD_LOCAL_REGULAR && s.size != 0 {
                if file_of(img, s, s.addr, s.size).is_none() {
                    return Err(bad("template data not in the file", s.name()));
                }
                init_end = end;
            }
        }
        // Rebases and binds may land in the initial bytes (C03 applies them before any
        // thread copies the template), never in the zeroed tail.
        let (lo, hi) = (init_end + slide, end + slide);
        if let Some(f) = actions.iter().find(|f| f.addr + 8 > lo && f.addr < hi) {
            return Err(bad("fixup in zerofill template", format!("{:#x}", f.addr)));
        }
        Some(TlvTemplate {
            va: start + slide,
            init_size: init_end - start,
            total_size: end - start,
            align_log2: align,
        })
    };
    let total = template.as_ref().map_or(0, |t| t.total_size);

    let fix_at = |a: u64| {
        actions
            .binary_search_by_key(&a, |f| f.addr)
            .ok()
            .map(|i| &actions[i])
    };
    let mut descriptors = Vec::new();
    for s in &vars {
        if s.size % DESCRIPTOR_SIZE != 0 {
            return Err(bad(
                "descriptor section size",
                format!("{} {:#x}", s.name(), s.size),
            ));
        }
        if s.addr % 8 != 0 {
            return Err(bad("descriptor section misaligned", s.name()));
        }
        if img.segments[s.segment].initprot & VM_PROT_WRITE == 0 {
            return Err(bad("descriptor section not writable", s.name()));
        }
        for k in 0..s.size / DESCRIPTOR_SIZE {
            let a = s.addr + k * DESCRIPTOR_SIZE;
            let sa = a + slide;
            let fo = file_of(img, s, a, DESCRIPTOR_SIZE)
                .ok_or_else(|| bad("descriptor not in the file", format!("{sa:#x}")))?;
            if fix_at(sa + 8).is_some() || fix_at(sa + 16).is_some() {
                return Err(bad("fixup on descriptor key or offset", format!("{sa:#x}")));
            }
            let rd = |o| {
                u64_at(img.bytes, o, "descriptor").map_err(|m| (ErrorKind::Malformed(m), s.name()))
            };
            let key = rd(fo + 8)?;
            let offset = rd(fo + 16)?;
            if key != 0 {
                return Err(bad("descriptor key not 0", format!("{sa:#x} {key:#x}")));
            }
            if offset >= total {
                return Err(bad(
                    "descriptor offset past template",
                    format!("{sa:#x} {offset:#x} size {total:#x}"),
                ));
            }
            let thunk = match fix_at(sa).map(|f| &f.action) {
                Some(Action::Bind {
                    symbol,
                    from: Some(from),
                    resolved: true,
                    value,
                    ..
                }) if symbol == BOOTSTRAP && !addend_addrs.contains(&sa) => TlvThunk {
                    symbol: symbol.to_string(),
                    from: *from,
                    value: *value,
                },
                Some(Action::Bind { symbol, .. }) => {
                    return Err(bad(
                        "thunk not bound to __tlv_bootstrap",
                        format!("{sa:#x} {symbol}"),
                    ))
                }
                _ => return Err(bad("thunk not bound", format!("{sa:#x}"))),
            };
            descriptors.push(TlvDescriptor {
                addr: sa,
                offset,
                thunk,
            });
        }
    }
    descriptors.sort_by_key(|d| d.addr);
    Ok(Some(PlannedTlv {
        vars: vars.iter().map(|s| range(s)).collect(),
        data: of(S_THREAD_LOCAL_REGULAR).map(range).collect(),
        bss: of(S_THREAD_LOCAL_ZEROFILL).map(range).collect(),
        template,
        descriptors,
    }))
}
