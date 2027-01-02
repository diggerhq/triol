//! Classic LC_DYLD_INFO rebase, bind, weak-bind and lazy-bind opcode streams.
//!
//! Each byte is `opcode (high nibble) | immediate (low nibble)`. Public encodings:
//! rebase 0x00 done, 0x10 set type, 0x20 set segment+uleb offset, 0x30 add uleb,
//! 0x40 add imm*8, 0x50 do imm times, 0x60 do uleb times, 0x70 do then add uleb,
//! 0x80 do uleb times skipping uleb.
//! bind 0x00 done, 0x10 ordinal imm, 0x20 ordinal uleb, 0x30 special ordinal imm,
//! 0x40 symbol + flags, 0x50 type, 0x60 addend sleb, 0x70 set segment+uleb offset,
//! 0x80 add uleb, 0x90 do, 0xa0 do then add uleb, 0xb0 do then add imm*8,
//! 0xc0 do uleb times skipping uleb, 0xd0 threaded (arm64e only, refused).

use crate::read::Cursor;
use crate::{
    linkedit, Action, BindClass, Error, Fixup, FixupPlan, Image, Import, Ordinal, Stream,
    MAX_FIXUPS, MAX_IMPORTS, MAX_NAME, PTR,
};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

const TYPE_POINTER: u8 = 1;
const FLAG_WEAK_IMPORT: u8 = 1;
const FLAG_NON_WEAK_DEFINITION: u8 = 8;

pub(crate) fn decode(img: &Image, r: [(u32, u32); 5], plan: &mut FixupPlan) -> Result<(), Error> {
    rebase(img, linkedit(img.bytes, r[0])?, plan)?;
    let mut imports = Imports::default();
    for (k, stream) in [
        (1, Stream::Bind),
        (2, Stream::WeakBind),
        (3, Stream::LazyBind),
    ] {
        bind(img, linkedit(img.bytes, r[k])?, stream, plan, &mut imports)?;
    }
    Ok(())
}

fn push(plan: &mut FixupPlan, f: Fixup) -> Result<(), Error> {
    if plan.fixups.len() == MAX_FIXUPS {
        return Err(Error::TooMany { what: "fixups" });
    }
    plan.fixups.push(f);
    Ok(())
}

fn location(
    img: &Image,
    stream: Stream,
    at: usize,
    seg: Option<usize>,
    off: u64,
) -> Result<(usize, u64), Error> {
    let seg = seg.ok_or(Error::OpcodeState {
        stream,
        at,
        why: "no segment set",
    })?;
    let s = img.segments.get(seg).ok_or(Error::OpcodeState {
        stream,
        at,
        why: "segment index past segments",
    })?;
    let vmaddr = s.vmaddr.wrapping_add(off);
    if off >= s.vmsize || s.vmsize - off < PTR {
        return Err(Error::FixupLocation {
            vmaddr,
            why: "outside segment",
        });
    }
    if vmaddr % PTR != 0 {
        return Err(Error::FixupLocation {
            vmaddr,
            why: "misaligned",
        });
    }
    img.check_location(seg, vmaddr)?;
    Ok((seg, vmaddr))
}

fn rebase(img: &Image, s: &[u8], plan: &mut FixupPlan) -> Result<(), Error> {
    let st = Stream::Rebase;
    let mut c = Cursor::new(s, 0, "rebase opcodes");
    let mut seg = None;
    let mut off: u64 = 0;
    let mut kind = TYPE_POINTER;
    let emit = |plan: &mut FixupPlan,
                at: usize,
                seg: Option<usize>,
                off: u64,
                kind: u8|
     -> Result<(), Error> {
        if kind != TYPE_POINTER {
            return Err(Error::UnsupportedFixupType { stream: st, kind });
        }
        let (seg, vmaddr) = location(img, st, at, seg, off)?;
        let target = img.file_u64(seg, vmaddr)?;
        img.check_rebase_target(vmaddr, target)?;
        push(
            plan,
            Fixup {
                vmaddr,
                segment: seg as u8,
                action: Action::Rebase { target, high8: 0 },
            },
        )
    };
    while !c.done() {
        let at = c.pos;
        let b = c.byte()?;
        let imm = b & 0x0f;
        match b & 0xf0 {
            0x00 => break,
            0x10 => kind = imm,
            0x20 => {
                seg = Some(usize::from(imm));
                off = c.uleb()?;
            }
            0x30 => off = off.wrapping_add(c.uleb()?),
            0x40 => off = off.wrapping_add(u64::from(imm) * PTR),
            0x50 | 0x60 => {
                let n = if b & 0xf0 == 0x50 {
                    u64::from(imm)
                } else {
                    c.uleb()?
                };
                for _ in 0..bounded(n, plan)? {
                    emit(plan, at, seg, off, kind)?;
                    off = off.wrapping_add(PTR);
                }
            }
            0x70 => {
                emit(plan, at, seg, off, kind)?;
                off = off.wrapping_add(c.uleb()?).wrapping_add(PTR);
            }
            0x80 => {
                let n = c.uleb()?;
                let skip = c.uleb()?;
                for _ in 0..bounded(n, plan)? {
                    emit(plan, at, seg, off, kind)?;
                    off = off.wrapping_add(skip).wrapping_add(PTR);
                }
            }
            _ => {
                return Err(Error::BadOpcode {
                    stream: st,
                    at,
                    byte: b,
                })
            }
        }
    }
    Ok(())
}

/// A repeat count that would exceed the fixup maximum is refused before looping.
fn bounded(n: u64, plan: &FixupPlan) -> Result<u64, Error> {
    if n > (MAX_FIXUPS - plan.fixups.len()) as u64 {
        return Err(Error::TooMany { what: "fixups" });
    }
    Ok(n)
}

/// Import table shared by the three bind streams, deduplicated by (ordinal, name, weak).
#[derive(Default)]
struct Imports {
    seen: BTreeMap<(Ordinal, Vec<u8>, bool), u32>,
}

impl Imports {
    fn index(
        &mut self,
        plan: &mut FixupPlan,
        ordinal: Ordinal,
        name: &[u8],
        weak: bool,
    ) -> Result<u32, Error> {
        let key = (ordinal, name.to_vec(), weak);
        if let Some(&i) = self.seen.get(&key) {
            return Ok(i);
        }
        if plan.imports.len() == MAX_IMPORTS {
            return Err(Error::TooMany { what: "imports" });
        }
        let i = plan.imports.len() as u32;
        plan.imports.push(Import {
            ordinal,
            name: name.to_vec(),
            weak_import: weak,
        });
        self.seen.insert(key, i);
        Ok(i)
    }
}

fn bind(
    img: &Image,
    s: &[u8],
    st: Stream,
    plan: &mut FixupPlan,
    imports: &mut Imports,
) -> Result<(), Error> {
    let dylibs = img.dylibs.len();
    let mut c = Cursor::new(s, 0, st.name());
    let mut seg = None;
    let mut off: u64 = 0;
    let mut kind = TYPE_POINTER;
    let mut ordinal = if st == Stream::WeakBind {
        Some(Ordinal::WeakLookup)
    } else {
        None
    };
    let mut name: Option<&[u8]> = None;
    let mut weak = false;
    let mut addend: i64 = 0;
    let class = match st {
        Stream::LazyBind => BindClass::Lazy,
        Stream::WeakBind => BindClass::Weak,
        _ => BindClass::Normal,
    };
    macro_rules! emit {
        ($at:expr) => {{
            if kind != TYPE_POINTER {
                return Err(Error::UnsupportedFixupType { stream: st, kind });
            }
            let sym = name.ok_or(Error::OpcodeState {
                stream: st,
                at: $at,
                why: "bind before symbol",
            })?;
            let ord = ordinal.ok_or(Error::OpcodeState {
                stream: st,
                at: $at,
                why: "bind before ordinal",
            })?;
            let (sg, vmaddr) = location(img, st, $at, seg, off)?;
            let import = imports.index(plan, ord, sym, weak)?;
            push(
                plan,
                Fixup {
                    vmaddr,
                    segment: sg as u8,
                    action: Action::Bind {
                        import,
                        addend,
                        class,
                    },
                },
            )?;
        }};
    }
    while !c.done() {
        let at = c.pos;
        let b = c.byte()?;
        let imm = b & 0x0f;
        match b & 0xf0 {
            // Lazy entries each end in DONE; the stream continues to its end.
            0x00 if st == Stream::LazyBind => {}
            0x00 => break,
            0x10 => ordinal = Some(Ordinal::from_raw(i64::from(imm), dylibs)?),
            0x20 => {
                let v = c.uleb()?;
                ordinal = Some(Ordinal::from_raw(
                    i64::try_from(v).unwrap_or(i64::MAX),
                    dylibs,
                )?);
            }
            0x30 => {
                let raw = if imm == 0 { 0 } else { i64::from(imm) - 16 };
                ordinal = Some(Ordinal::from_raw(raw, dylibs)?);
            }
            0x40 => {
                name = Some(c.cstr(MAX_NAME)?);
                weak = imm & FLAG_WEAK_IMPORT != 0;
                if st == Stream::WeakBind && imm & FLAG_NON_WEAK_DEFINITION != 0 {
                    // A strong definition in this image: no location, no bind.
                    if plan.strong_overrides.len() == MAX_IMPORTS {
                        return Err(Error::TooMany {
                            what: "strong overrides",
                        });
                    }
                    plan.strong_overrides
                        .push(name.unwrap_or_default().to_vec());
                }
            }
            0x50 => kind = imm,
            0x60 => addend = c.sleb()?,
            0x70 => {
                seg = Some(usize::from(imm));
                off = c.uleb()?;
            }
            0x80 => off = off.wrapping_add(c.uleb()?),
            0x90 => {
                emit!(at);
                off = off.wrapping_add(PTR);
            }
            0xa0 => {
                emit!(at);
                off = off.wrapping_add(c.uleb()?).wrapping_add(PTR);
            }
            0xb0 => {
                emit!(at);
                off = off.wrapping_add(u64::from(imm) * PTR).wrapping_add(PTR);
            }
            0xc0 => {
                let n = c.uleb()?;
                let skip = c.uleb()?;
                for _ in 0..bounded(n, plan)? {
                    emit!(at);
                    off = off.wrapping_add(skip).wrapping_add(PTR);
                }
            }
            _ => {
                return Err(Error::BadOpcode {
                    stream: st,
                    at,
                    byte: b,
                })
            }
        }
    }
    Ok(())
}
