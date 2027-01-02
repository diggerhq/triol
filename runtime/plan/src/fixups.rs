//! Decoding of rebase/bind opcode streams (LC_DYLD_INFO[_ONLY]) and chained fixups
//! (LC_DYLD_CHAINED_FIXUPS) into one list of raw fixups. Locations are checked here
//! against the image's own segments; symbol resolution happens in `plan`.

use crate::macho::{Blob, Image, Kind, VM_PROT_WRITE};
use crate::read::*;
use crate::{Malformed, Unsupported};
use alloc::vec::Vec;

pub(crate) const HOST_DYLIB_FIXUPS: usize = 55 * 4096;
pub const MAX_FIXUPS: usize = 1 << 16;
/// Signed AppKit requires 67,303 actions. Keep one extra block of 4,096.
pub const LARGE_DYLIB_FIXUPS: usize = MAX_FIXUPS + 4096;
const PTR: u64 = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawKind<'a> {
    /// Unslid target VA.
    Rebase { target: u64 },
    Bind {
        ordinal: i64,
        symbol: &'a str,
        weak_import: bool,
        addend: i64,
        lazy: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawFixup<'a> {
    pub segment: usize,
    pub offset: u64,
    pub kind: RawKind<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FixupError {
    Malformed(Malformed),
    Unsupported(Unsupported),
    /// Location outside a writable segment, misaligned, or not file-backed (rebase).
    Bounds {
        segment: u64,
        offset: u64,
        why: &'static str,
    },
    TooMany,
}

impl From<Malformed> for FixupError {
    fn from(m: Malformed) -> Self {
        FixupError::Malformed(m)
    }
}

type FR<T> = Result<T, FixupError>;

fn blob<'a>(img: &Image<'a>, b: Blob) -> &'a [u8] {
    // bounds were checked at parse time
    &img.bytes[b.off as usize..(b.off as usize + b.size as usize)]
}

/// Check that an 8-byte location is inside a writable segment. Returns the file offset of
/// the location when it is file-backed.
pub fn check_location(img: &Image<'_>, segment: u64, offset: u64) -> FR<Option<u64>> {
    let seg = img
        .segments
        .get(segment as usize)
        .ok_or(FixupError::Bounds {
            segment,
            offset,
            why: "segment index out of range",
        })?;
    if seg.maxprot & VM_PROT_WRITE == 0 {
        return Err(FixupError::Bounds {
            segment,
            offset,
            why: "segment is not writable",
        });
    }
    if offset % PTR != 0 {
        return Err(FixupError::Bounds {
            segment,
            offset,
            why: "misaligned pointer",
        });
    }
    let end = offset.checked_add(PTR).ok_or(FixupError::Bounds {
        segment,
        offset,
        why: "offset overflow",
    })?;
    if end > seg.vmsize {
        return Err(FixupError::Bounds {
            segment,
            offset,
            why: "past end of segment",
        });
    }
    Ok(if end <= seg.filesize {
        Some(seg.fileoff + offset)
    } else {
        None
    })
}

fn push<'a>(out: &mut Vec<RawFixup<'a>>, limit: usize, f: RawFixup<'a>) -> FR<()> {
    if out.len() >= limit {
        return Err(FixupError::TooMany);
    }
    out.push(f);
    Ok(())
}

fn rebase_at<'a>(
    img: &Image<'a>,
    out: &mut Vec<RawFixup<'a>>,
    seg: u64,
    off: u64,
    limit: usize,
) -> FR<()> {
    let file = check_location(img, seg, off)?.ok_or(FixupError::Bounds {
        segment: seg,
        offset: off,
        why: "rebase location is not file-backed",
    })?;
    let target = u64_at(img.bytes, file, "rebase pointer")?;
    push(
        out,
        limit,
        RawFixup {
            segment: seg as usize,
            offset: off,
            kind: RawKind::Rebase { target },
        },
    )
}

pub fn decode_rebase<'a>(img: &Image<'a>, b: Blob, out: &mut Vec<RawFixup<'a>>) -> FR<()> {
    rebase_stream(img, b, out, MAX_FIXUPS)
}

fn rebase_stream<'a>(
    img: &Image<'a>,
    b: Blob,
    out: &mut Vec<RawFixup<'a>>,
    limit: usize,
) -> FR<()> {
    let s = blob(img, b);
    let mut p = 0usize;
    let (mut seg, mut off): (Option<u64>, u64) = (None, 0);
    let w = "rebase opcodes";
    let need = |seg: Option<u64>| {
        seg.ok_or(FixupError::Malformed(Malformed {
            what: "rebase before segment set",
            at: b.off as u64,
        }))
    };
    while p < s.len() {
        let byte = s[p];
        p += 1;
        let (op, imm) = (byte & 0xf0, (byte & 0x0f) as u64);
        match op {
            0x00 => return Ok(()),
            0x10 => {
                if imm != 1 {
                    return Err(FixupError::Unsupported(Unsupported::RebaseType(imm as u8)));
                }
            }
            0x20 => {
                seg = Some(imm);
                off = uleb(s, &mut p, w)?;
            }
            0x30 => off = off.wrapping_add(uleb(s, &mut p, w)?),
            0x40 => off = off.wrapping_add(imm * PTR),
            0x50 => {
                let sg = need(seg)?;
                for _ in 0..imm {
                    rebase_at(img, out, sg, off, limit)?;
                    off = off.wrapping_add(PTR);
                }
            }
            0x60 | 0x80 => {
                let sg = need(seg)?;
                let n = uleb(s, &mut p, w)?;
                let skip = if op == 0x80 { uleb(s, &mut p, w)? } else { 0 };
                for _ in 0..n {
                    rebase_at(img, out, sg, off, limit)?;
                    off = off.wrapping_add(PTR).wrapping_add(skip);
                }
            }
            0x70 => {
                let sg = need(seg)?;
                rebase_at(img, out, sg, off, limit)?;
                off = off.wrapping_add(PTR).wrapping_add(uleb(s, &mut p, w)?);
            }
            _ => {
                return Err(FixupError::Malformed(Malformed {
                    what: "unknown rebase opcode",
                    at: b.off as u64 + p as u64 - 1,
                }))
            }
        }
    }
    Ok(())
}

pub fn decode_bind<'a>(
    img: &Image<'a>,
    b: Blob,
    lazy: bool,
    out: &mut Vec<RawFixup<'a>>,
) -> FR<()> {
    bind_stream(img, b, lazy, false, false, out, MAX_FIXUPS)
}

pub(crate) fn decode_weak<'a>(
    img: &Image<'a>,
    b: Blob,
    remaining: Option<usize>,
) -> FR<Vec<RawFixup<'a>>> {
    let mut out = Vec::new();
    bind_stream(
        img,
        b,
        false,
        true,
        false,
        &mut out,
        MAX_FIXUPS.min(remaining.unwrap_or(usize::MAX)),
    )?;
    Ok(out)
}

fn bind_stream<'a>(
    img: &Image<'a>,
    b: Blob,
    lazy: bool,
    coalescing: bool,
    sized: bool,
    out: &mut Vec<RawFixup<'a>>,
    limit: usize,
) -> FR<()> {
    let s = blob(img, b);
    // In the opt-in profile, a zero-length ordinary stream has no records.
    // LC_DYLD_INFO has already validated the full file range.
    if sized && img.kind == crate::macho::Kind::Dylib && s.is_empty() {
        return Ok(());
    }
    let w = "bind opcodes";
    let mut p = 0usize;
    let mut seg: Option<u64> = None;
    let mut off = 0u64;
    let mut ordinal = 0i64;
    let mut symbol: Option<&'a str> = None;
    let mut weak = false;
    let mut addend = 0i64;
    while p < s.len() {
        let at = b.off as u64 + p as u64;
        let byte = s[p];
        p += 1;
        let (op, imm) = (byte & 0xf0, byte & 0x0f);
        // Classic pointer overlays only. No dylib ordinal, import flags,
        // non-weak definition markers, addends or threaded binding.
        if coalescing
            && !matches!(byte, 0 | 0x40 | 0x51 | 0x70..=0x7f | 0x80 | 0x90 | 0xa0 | 0xb0..=0xbf | 0xc0)
        {
            return Err(FixupError::Unsupported(Unsupported::WeakCoalescing));
        }
        let bind_here = |seg: Option<u64>, off: u64, out: &mut Vec<RawFixup<'a>>| -> FR<()> {
            let sg = seg.ok_or(FixupError::Malformed(Malformed {
                what: "bind before segment set",
                at,
            }))?;
            let sym = symbol.ok_or(FixupError::Malformed(Malformed {
                what: "bind before symbol set",
                at,
            }))?;
            check_location(img, sg, off)?;
            push(
                out,
                limit,
                RawFixup {
                    segment: sg as usize,
                    offset: off,
                    kind: RawKind::Bind {
                        ordinal,
                        symbol: sym,
                        weak_import: weak,
                        addend,
                        lazy,
                    },
                },
            )
        };
        match op {
            0x00 => {
                if coalescing && (s[p..].iter().any(|&x| x != 0) || out.is_empty()) {
                    return Err(FixupError::Malformed(Malformed {
                        what: "invalid weak bind stream",
                        at,
                    }));
                }
                if !lazy {
                    return Ok(());
                }
                // lazy entries are separated by DONE; state does not carry over
                seg = None;
                off = 0;
                symbol = None;
                weak = false;
                addend = 0;
                ordinal = 0;
            }
            0x10 => ordinal = imm as i64,
            0x20 => ordinal = uleb(s, &mut p, w)? as i64,
            0x30 => {
                ordinal = if imm == 0 {
                    0
                } else {
                    (imm | 0xf0) as i8 as i64
                }
            }
            0x40 => {
                if imm & 0x8 != 0 {
                    return Err(FixupError::Unsupported(Unsupported::WeakCoalescing));
                }
                weak = imm & 0x1 != 0;
                symbol = Some(stream_cstr(s, &mut p, w)?);
            }
            0x50 => {
                if imm != 1 {
                    return Err(FixupError::Unsupported(Unsupported::BindType(imm)));
                }
            }
            0x60 => addend = sleb(s, &mut p, w)?,
            0x70 => {
                seg = Some(imm as u64);
                off = uleb(s, &mut p, w)?;
            }
            0x80 => off = off.wrapping_add(uleb(s, &mut p, w)?),
            0x90 => {
                bind_here(seg, off, out)?;
                // Some ld64 streams end exactly at a complete DO_BIND.
                // Check the decoded opcode, never just the last raw byte.
                if sized && byte == 0x90 && p == s.len() && p % 8 == 0 {
                    return Ok(());
                }
                off = off.wrapping_add(PTR);
            }
            0xa0 => {
                bind_here(seg, off, out)?;
                off = off.wrapping_add(PTR).wrapping_add(uleb(s, &mut p, w)?);
            }
            0xb0 => {
                bind_here(seg, off, out)?;
                off = off.wrapping_add(PTR).wrapping_add(imm as u64 * PTR);
            }
            0xc0 => {
                let n = uleb(s, &mut p, w)?;
                let skip = uleb(s, &mut p, w)?;
                for _ in 0..n {
                    bind_here(seg, off, out)?;
                    off = off.wrapping_add(PTR).wrapping_add(skip);
                }
            }
            0xd0 => return Err(FixupError::Unsupported(Unsupported::ThreadedBind)),
            _ => {
                return Err(FixupError::Malformed(Malformed {
                    what: "unknown bind opcode",
                    at,
                }))
            }
        }
    }
    if lazy {
        Ok(())
    } else {
        Err(FixupError::Malformed(Malformed {
            what: "bind stream without DONE",
            at: b.off as u64,
        }))
    }
}

pub const DYLD_CHAINED_PTR_64: u16 = 2;
pub const DYLD_CHAINED_PTR_64_OFFSET: u16 = 6;
pub const DYLD_CHAINED_IMPORT: u32 = 1;
const PAGE_START_NONE: u16 = 0xffff;
const PAGE_START_MULTI: u16 = 0x8000;

pub fn decode_chained<'a>(img: &Image<'a>, b: Blob, out: &mut Vec<RawFixup<'a>>) -> FR<()> {
    chained(img, b, out, false, MAX_FIXUPS)
}

fn chained<'a>(
    img: &Image<'a>,
    b: Blob,
    out: &mut Vec<RawFixup<'a>>,
    aliases: bool,
    limit: usize,
) -> FR<()> {
    let s = blob(img, b);
    let w = "chained fixups";
    let version = u32_at(s, 0, w)?;
    let starts_off = u32_at(s, 4, w)? as u64;
    let imports_off = u32_at(s, 8, w)? as u64;
    let symbols_off = u32_at(s, 12, w)? as u64;
    let imports_count = u32_at(s, 16, w)? as u64;
    let imports_format = u32_at(s, 20, w)?;
    let symbols_format = u32_at(s, 24, w)?;
    if version != 0 {
        return Err(FixupError::Unsupported(Unsupported::ChainedVersion(
            version,
        )));
    }
    if imports_format != DYLD_CHAINED_IMPORT {
        return Err(FixupError::Unsupported(Unsupported::ChainedImportFormat(
            imports_format,
        )));
    }
    if symbols_format != 0 {
        return Err(FixupError::Unsupported(Unsupported::ChainedSymbolsFormat(
            symbols_format,
        )));
    }
    let imports_end = imports_off
        .checked_add(
            imports_count
                .checked_mul(4)
                .ok_or(Malformed { what: w, at: 16 })?,
        )
        .ok_or(Malformed { what: w, at: 16 })?;
    if imports_end > symbols_off || symbols_off > s.len() as u64 {
        return Err(FixupError::Malformed(Malformed {
            what: "chained imports table bounds",
            at: b.off as u64 + 8,
        }));
    }
    let mut imports: Vec<(i64, bool, &'a str)> = Vec::new();
    for i in 0..imports_count {
        let v = u32_at(s, imports_off + 4 * i, w)?;
        let ord = (v & 0xff) as u8;
        let ordinal = if ord >= 0xf0 {
            ord as i8 as i64
        } else {
            ord as i64
        };
        let name = cstr(
            s,
            symbols_off + (v >> 9) as u64,
            s.len() as u64,
            "chained import name",
        )?;
        imports.push((ordinal, (v >> 8) & 1 != 0, name));
    }
    let seg_count = u32_at(s, starts_off, w)? as u64;
    if seg_count != img.segments.len() as u64 {
        return Err(FixupError::Malformed(Malformed {
            what: "chained seg_count mismatch",
            at: b.off as u64 + starts_off,
        }));
    }
    let base = img.base();
    for si in 0..seg_count {
        let so = u32_at(s, starts_off + 4 + 4 * si, w)? as u64;
        if so == 0 {
            continue;
        }
        let q = starts_off
            .checked_add(so)
            .ok_or(Malformed { what: w, at: 0 })?;
        let page_size = u16_at(s, q + 4, w)? as u64;
        let format = u16_at(s, q + 6, w)?;
        let page_count = u16_at(s, q + 20, w)? as u64;
        if format != DYLD_CHAINED_PTR_64 && format != DYLD_CHAINED_PTR_64_OFFSET {
            return Err(FixupError::Unsupported(Unsupported::ChainedPointerFormat(
                format,
            )));
        }
        if page_size == 0 || page_size % PTR != 0 {
            return Err(FixupError::Malformed(Malformed {
                what: "chained page size",
                at: b.off as u64 + q,
            }));
        }
        for pg in 0..page_count {
            let start = u16_at(s, q + 22 + 2 * pg, w)?;
            if start == PAGE_START_NONE {
                continue;
            }
            if start & PAGE_START_MULTI != 0 {
                return Err(FixupError::Unsupported(Unsupported::ChainedMultiStart));
            }
            let mut off = pg
                .checked_mul(page_size)
                .and_then(|x| x.checked_add(start as u64))
                .ok_or(Malformed { what: w, at: q })?;
            loop {
                let file = check_location(img, si, off)?.ok_or(FixupError::Bounds {
                    segment: si,
                    offset: off,
                    why: "chained location is not file-backed",
                })?;
                let v = u64_at(img.bytes, file, "chained pointer")?;
                let next = (v >> 51) & 0xfff;
                let kind = if v >> 63 == 1 {
                    let idx = v & 0xff_ffff;
                    let addend = ((v >> 24) & 0xff) as i64;
                    if (v >> 32) & 0x7_ffff != 0 {
                        return Err(FixupError::Malformed(Malformed {
                            what: "chained bind reserved bits",
                            at: file,
                        }));
                    }
                    let &(ordinal, weak_import, symbol) =
                        imports
                            .get(idx as usize)
                            .ok_or(FixupError::Malformed(Malformed {
                                what: "chained import index",
                                at: file,
                            }))?;
                    RawKind::Bind {
                        ordinal,
                        symbol,
                        weak_import,
                        addend,
                        lazy: false,
                    }
                } else {
                    let t = v & 0xf_ffff_ffff;
                    if (v >> 44) & 0x7f != 0 {
                        return Err(FixupError::Malformed(Malformed {
                            what: "chained rebase reserved bits",
                            at: file,
                        }));
                    }
                    let high = (v >> 36) & 0xff;
                    if high != 0
                        && !(aliases
                            && high == 0x80
                            && !img.is_flat()
                            // Dylib records still need the planner's RTTI checks.
                            && matches!(
                                (img.kind, format),
                                (Kind::Executable, DYLD_CHAINED_PTR_64_OFFSET)
                                    | (Kind::Dylib, DYLD_CHAINED_PTR_64)
                            ))
                    {
                        return Err(FixupError::Unsupported(Unsupported::ChainedHigh8));
                    }
                    let target = if format == DYLD_CHAINED_PTR_64_OFFSET {
                        base.checked_add(t).ok_or(Malformed { what: w, at: file })?
                    } else {
                        t
                    };
                    RawKind::Rebase {
                        target: target | (high << 56),
                    }
                };
                push(
                    out,
                    limit,
                    RawFixup {
                        segment: si as usize,
                        offset: off,
                        kind,
                    },
                )?;
                if next == 0 {
                    break;
                }
                let nxt = off + next * 4;
                if nxt / page_size != off / page_size {
                    return Err(FixupError::Bounds {
                        segment: si,
                        offset: nxt,
                        why: "chain leaves its page",
                    });
                }
                off = nxt;
            }
        }
    }
    Ok(())
}

/// All raw fixups of an image, in stream order (rebases, binds, lazy binds) or chain order.
pub fn decode<'a>(img: &Image<'a>) -> FR<Vec<RawFixup<'a>>> {
    decode_profile(img, false, false, None)
}

pub(crate) fn decode_profile<'a>(
    img: &Image<'a>,
    aliases: bool,
    large: bool,
    host_remaining: Option<usize>,
) -> FR<Vec<RawFixup<'a>>> {
    let limit = if img.large_dylib(aliases, large) {
        // WebCore-x contains 160,674 rebases and 58,635 binds.
        if host_remaining.is_some() && img.bytes.len() > crate::macho::MAX_IMAGE_BYTES {
            HOST_DYLIB_FIXUPS
        } else {
            LARGE_DYLIB_FIXUPS
        }
    } else {
        MAX_FIXUPS
    };
    let limit = limit.min(host_remaining.unwrap_or(usize::MAX));
    let mut out = Vec::new();
    if let Some(d) = img.dyld_info {
        rebase_stream(img, d.rebase, &mut out, limit)?;
        bind_stream(img, d.bind, false, false, aliases, &mut out, limit)?;
        bind_stream(img, d.lazy_bind, true, false, false, &mut out, limit)?;
    } else if let Some(c) = img.chained {
        chained(img, c, &mut out, aliases, limit)?;
    }
    Ok(out)
}
