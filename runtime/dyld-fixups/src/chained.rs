//! LC_DYLD_CHAINED_FIXUPS for the arm64 userland pointer formats.
//!
//! Layout facts used (public Mach-O format, little-endian):
//! - header: fixups_version, starts_offset, imports_offset, symbols_offset,
//!   imports_count, imports_format, symbols_format (7 x u32).
//! - starts in image: seg_count u32, then seg_count u32 offsets (from this table) of
//!   starts-in-segment records, 0 meaning none.
//! - starts in segment: size u32, page_size u16, pointer_format u16, segment_offset u64,
//!   max_valid_pointer u32, page_count u16, page_start[page_count] u16.
//! - pointer formats 2 (64) and 6 (64_OFFSET), stride 4:
//!   rebase: target:36 high8:8 reserved:7 next:12 bind:1
//!   bind:   ordinal:24 addend:8 reserved:19 next:12 bind:1

use crate::read::{cstr, slice, u16_at, u32_at, u64_at};
use crate::{
    Action, BindClass, Error, Fixup, FixupPlan, FixupSource, Image, Import, Ordinal, MAX_FIXUPS,
    MAX_IMPORTS, MAX_NAME, PTR,
};

pub const PTR_64: u16 = 2;
pub const PTR_64_OFFSET: u16 = 6;
const START_NONE: u16 = 0xffff;
const START_MULTI: u16 = 0x8000;
const STRIDE: u64 = 4;

pub(crate) fn decode(img: &Image, blob: &[u8], plan: &mut FixupPlan) -> Result<FixupSource, Error> {
    let hdr = |off| u32_at(blob, off, "chained fixups header");
    let version = hdr(0)?;
    if version != 0 {
        return Err(Error::UnsupportedFixupsVersion { version });
    }
    let starts_off = hdr(4)? as usize;
    let imports_off = hdr(8)? as usize;
    let symbols_off = hdr(12)? as usize;
    let imports_count = hdr(16)?;
    let imports_format = hdr(20)?;
    let symbols_format = hdr(24)?;
    if symbols_format != 0 {
        return Err(Error::UnsupportedSymbolsFormat {
            format: symbols_format,
        });
    }
    let entry = match imports_format {
        1 => 4,
        2 => 8,
        3 => 16,
        format => return Err(Error::UnsupportedImportsFormat { format }),
    };
    if imports_count as usize > MAX_IMPORTS {
        return Err(Error::TooMany { what: "imports" });
    }
    if symbols_off > blob.len() {
        return Err(Error::ChainedHeader {
            why: "symbols offset",
        });
    }
    let symbols = &blob[symbols_off..];
    let table = slice(
        blob,
        imports_off,
        imports_count as usize * entry,
        "chained imports",
    )
    .map_err(|_| Error::ChainedHeader {
        why: "imports table outside blob",
    })?;
    let dylibs = img.dylibs.len();
    // Chained imports carry their addend; binds add their own inline addend on top.
    let mut import_addend = alloc::vec::Vec::with_capacity(imports_count as usize);
    for k in 0..imports_count as usize {
        let e = &table[k * entry..(k + 1) * entry];
        let (raw_ord, weak, name_off, addend) = match imports_format {
            1 | 2 => {
                let w = u32_at(e, 0, "import")?;
                let ord = i64::from(sign_ordinal(u64::from(w & 0xff), 8));
                let addend = if imports_format == 2 {
                    i64::from(u32_at(e, 4, "import")? as i32)
                } else {
                    0
                };
                (ord, w & 0x100 != 0, (w >> 9) as usize, addend)
            }
            _ => {
                let w = u64_at(e, 0, "import")?;
                let ord = i64::from(sign_ordinal(w & 0xffff, 16));
                if (w >> 17) & 0x7fff != 0 {
                    return Err(Error::ChainedHeader {
                        why: "import reserved bits",
                    });
                }
                (
                    ord,
                    w & 0x1_0000 != 0,
                    (w >> 32) as usize,
                    u64_at(e, 8, "import")? as i64,
                )
            }
        };
        let ordinal = Ordinal::from_raw(raw_ord, dylibs)?;
        let name = cstr(symbols, name_off, MAX_NAME, "chained import name")?.to_vec();
        plan.imports.push(Import {
            ordinal,
            name,
            weak_import: weak,
        });
        import_addend.push(addend);
    }

    let count = u32_at(blob, starts_off, "chained starts in image")? as usize;
    if count > img.segments.len() {
        return Err(Error::ChainedHeader {
            why: "seg_count exceeds segments",
        });
    }
    let mut format = None;
    for seg in 0..count {
        let rel = u32_at(blob, starts_off + 4 + 4 * seg, "chained starts in image")? as usize;
        if rel == 0 {
            continue;
        }
        let at = starts_off.checked_add(rel).ok_or(Error::ChainedHeader {
            why: "segment starts offset",
        })?;
        let pf = walk_segment(img, blob, at, seg, imports_count, &import_addend, plan)?;
        if *format.get_or_insert(pf) != pf {
            return Err(Error::ChainedHeader {
                why: "mixed pointer formats",
            });
        }
    }
    Ok(match format {
        Some(pointer_format) => FixupSource::Chained { pointer_format },
        None => FixupSource::None,
    })
}

/// Sign-extend the special ordinals stored in the top of an n-bit field
/// (0xff / 0xfe / 0xfd for 8 bits: main executable, flat lookup, weak lookup).
fn sign_ordinal(v: u64, bits: u32) -> i32 {
    let top = (1u64 << bits) - 1;
    if v > top - 16 {
        -((top - v + 1) as i32)
    } else {
        v as i32
    }
}

fn walk_segment(
    img: &Image,
    blob: &[u8],
    at: usize,
    seg: usize,
    imports_count: u32,
    import_addend: &[i64],
    plan: &mut FixupPlan,
) -> Result<u16, Error> {
    let bad = |why| Error::ChainedHeader { why };
    let size = u32_at(blob, at, "chained starts in segment")? as usize;
    let page_size = u64::from(u16_at(blob, at + 4, "chained starts in segment")?);
    let format = u16_at(blob, at + 6, "chained starts in segment")?;
    let seg_offset = u64_at(blob, at + 8, "chained starts in segment")?;
    let page_count = u16_at(blob, at + 20, "chained starts in segment")? as usize;
    if size < 22 + 2 * page_count || slice(blob, at, size, "chained starts in segment").is_err() {
        return Err(bad("starts in segment size"));
    }
    if format != PTR_64 && format != PTR_64_OFFSET {
        return Err(Error::UnsupportedPointerFormat {
            segment: seg,
            format,
        });
    }
    if page_size != 0x1000 && page_size != 0x4000 {
        return Err(bad("page size"));
    }
    let s = &img.segments[seg];
    if s.vmaddr.checked_sub(img.base) != Some(seg_offset) {
        return Err(bad("segment offset does not match segment"));
    }
    if page_count as u64 > s.vmsize.div_ceil(page_size) {
        return Err(bad("page count exceeds segment"));
    }
    for page in 0..page_count {
        let start = u16_at(blob, at + 22 + 2 * page, "page starts")?;
        if start == START_NONE {
            continue;
        }
        if start & START_MULTI != 0 || u64::from(start) >= page_size {
            // MULTI is only defined for 32-bit formats.
            return Err(Error::ChainPageStart {
                segment: seg,
                page,
                start,
            });
        }
        let page_lo = page as u64 * page_size;
        // A chain may not leave its page, nor the segment's file bytes.
        let page_hi = (page_lo + page_size).min(s.filesize);
        let mut off = page_lo + u64::from(start);
        loop {
            let vmaddr = s.vmaddr + off;
            if off + PTR > page_hi {
                return Err(Error::ChainNextOutOfBounds {
                    vmaddr,
                    next: off - page_lo,
                });
            }
            img.check_location(seg, vmaddr)?;
            let raw = img.file_u64(seg, vmaddr)?;
            let next = (raw >> 51) & 0xfff;
            let action = if raw >> 63 == 1 {
                if (raw >> 32) & 0x7_ffff != 0 {
                    return Err(Error::ChainReservedBits { vmaddr, raw });
                }
                let index = (raw & 0xff_ffff) as u32;
                if index >= imports_count {
                    return Err(Error::ImportOutOfRange {
                        vmaddr,
                        index,
                        count: imports_count,
                    });
                }
                let addend =
                    import_addend[index as usize].wrapping_add(((raw >> 24) & 0xff) as i64);
                Action::Bind {
                    import: index,
                    addend,
                    class: BindClass::Normal,
                }
            } else {
                if (raw >> 44) & 0x7f != 0 {
                    return Err(Error::ChainReservedBits { vmaddr, raw });
                }
                let t = raw & 0xf_ffff_ffff;
                let target = if format == PTR_64_OFFSET {
                    img.base.wrapping_add(t)
                } else {
                    t
                };
                img.check_rebase_target(vmaddr, target)?;
                Action::Rebase {
                    target,
                    high8: ((raw >> 36) & 0xff) as u8,
                }
            };
            if plan.fixups.len() == MAX_FIXUPS {
                return Err(Error::TooMany { what: "fixups" });
            }
            plan.fixups.push(Fixup {
                vmaddr,
                segment: seg as u8,
                action,
            });
            if next == 0 {
                break;
            }
            off += next * STRIDE;
        }
    }
    Ok(format)
}

#[cfg(test)]
mod tests {
    use super::sign_ordinal;

    #[test]
    fn special_ordinals() {
        assert_eq!(sign_ordinal(0xff, 8), -1);
        assert_eq!(sign_ordinal(0xfe, 8), -2);
        assert_eq!(sign_ordinal(0xfd, 8), -3);
        assert_eq!(sign_ordinal(0xf0, 8), -16);
        assert_eq!(sign_ordinal(0xef, 8), 0xef);
        assert_eq!(sign_ordinal(0xfffe, 16), -2);
        assert_eq!(sign_ordinal(3, 16), 3);
    }
}
