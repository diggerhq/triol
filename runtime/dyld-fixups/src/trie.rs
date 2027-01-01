//! Export trie (LC_DYLD_EXPORTS_TRIE, or the export range of LC_DYLD_INFO).
//!
//! Node: uleb terminal_size; terminal info of that many bytes (uleb flags, then
//! re-export: uleb ordinal + cstring import name; stub-and-resolver: uleb stub offset +
//! uleb resolver offset; otherwise uleb address); u8 child count; per child a cstring
//! edge label and a uleb node offset from the start of the trie.
//! Flags: kind in bits 0-1 (0 regular, 1 thread-local, 2 absolute), 0x04 weak
//! definition, 0x08 re-export, 0x10 stub-and-resolver.

use crate::read::Cursor;
use crate::{Error, Export, ExportKind, ExportValue, Ordinal, MAX_EXPORTS, MAX_NAME};
use alloc::vec;
use alloc::vec::Vec;

const KIND_MASK: u64 = 0x03;
const WEAK: u64 = 0x04;
const REEXPORT: u64 = 0x08;
const STUB_AND_RESOLVER: u64 = 0x10;
const KNOWN: u64 = KIND_MASK | WEAK | REEXPORT | STUB_AND_RESOLVER;

pub(crate) fn decode(t: &[u8], dylibs: usize) -> Result<Vec<Export>, Error> {
    let mut out = Vec::new();
    if t.is_empty() {
        return Ok(out);
    }
    // Every node is visited at most once: a trie is a tree, so a second visit is a
    // loop or a shared subtree, both malformed.
    let mut seen = vec![0u8; t.len().div_ceil(8)];
    // (node offset, name so far).
    let mut stack: Vec<(usize, Vec<u8>)> = vec![(0, Vec::new())];
    while let Some((node, name)) = stack.pop() {
        let plen = name.len();
        let bad = |why| Error::Trie { at: node, why };
        if node >= t.len() {
            return Err(bad("node offset outside trie"));
        }
        if seen[node / 8] & (1 << (node % 8)) != 0 {
            return Err(bad("node reached twice"));
        }
        seen[node / 8] |= 1 << (node % 8);
        let mut c = Cursor::new(t, node, "export trie");
        let term = c.uleb()?;
        let body = c.pos;
        let term = usize::try_from(term).map_err(|_| bad("terminal size"))?;
        let end = body
            .checked_add(term)
            .filter(|&e| e <= t.len())
            .ok_or(bad("terminal size"))?;
        if term != 0 {
            let mut e = Cursor::new(&t[..end], body, "export terminal");
            let flags = e.uleb()?;
            if flags & !KNOWN != 0 || flags & KIND_MASK == 3 {
                return Err(bad("unknown flags"));
            }
            if flags & REEXPORT != 0 && flags & STUB_AND_RESOLVER != 0 {
                return Err(bad("re-export with resolver"));
            }
            let kind = match flags & KIND_MASK {
                0 => ExportKind::Regular,
                1 => ExportKind::ThreadLocal,
                _ => ExportKind::Absolute,
            };
            let value = if flags & REEXPORT != 0 {
                let raw = e.uleb()?;
                let ordinal = Ordinal::from_raw(i64::try_from(raw).unwrap_or(i64::MAX), dylibs)?;
                if !matches!(ordinal, Ordinal::Dylib(_)) {
                    return Err(Error::OrdinalOutOfRange {
                        ordinal: raw as i64,
                        dylibs,
                    });
                }
                ExportValue::Reexport {
                    ordinal,
                    name: e.cstr(MAX_NAME)?.to_vec(),
                }
            } else if flags & STUB_AND_RESOLVER != 0 {
                let stub = e.uleb()?;
                ExportValue::StubAndResolver {
                    stub,
                    resolver: e.uleb()?,
                }
            } else if kind == ExportKind::Absolute {
                ExportValue::Absolute(e.uleb()?)
            } else {
                ExportValue::Offset(e.uleb()?)
            };
            if out.len() == MAX_EXPORTS {
                return Err(Error::TooMany { what: "exports" });
            }
            out.push(Export {
                name: name.clone(),
                kind,
                weak: flags & WEAK != 0,
                value,
            });
        }
        let mut c = Cursor::new(t, end, "export trie");
        let n = c.byte()?;
        if term == 0 && n == 0 && node != 0 {
            return Err(bad("empty non-root node"));
        }
        let mut kids = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let edge = c.cstr(MAX_NAME)?;
            if edge.is_empty() {
                return Err(bad("empty edge label"));
            }
            let child = usize::try_from(c.uleb()?).map_err(|_| bad("child offset"))?;
            let len = plen + edge.len();
            if len > MAX_NAME {
                return Err(Error::TooMany {
                    what: "export name",
                });
            }
            kids.push((child, edge));
        }
        // Depth-first in edge order: push in reverse, each with its full name.
        for &(child, edge) in kids.iter().rev() {
            let mut full = name.clone();
            full.extend_from_slice(edge);
            stack.push((child, full));
        }
    }
    Ok(out)
}
