//! Export trie walker. Bounded: node count, depth, name length; each node visited once.

use crate::read::*;
use crate::{Malformed, Unsupported};
use alloc::string::String;
use alloc::vec::Vec;

pub const EXPORT_SYMBOL_FLAGS_KIND_MASK: u64 = 0x3;
pub const KIND_REGULAR: u64 = 0;
pub const KIND_THREAD_LOCAL: u64 = 1;
pub const KIND_ABSOLUTE: u64 = 2;
pub const FLAG_WEAK_DEFINITION: u64 = 0x4;
pub const FLAG_REEXPORT: u64 = 0x8;
pub const FLAG_STUB_AND_RESOLVER: u64 = 0x10;

const MAX_NODES: usize = 1 << 14;
const MAX_DEPTH: usize = 128;
const MAX_NAME: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub name: String,
    /// Offset from the image's Mach header (or absolute value).
    pub offset: u64,
    pub absolute: bool,
    pub weak_def: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TrieError {
    Malformed(Malformed),
    Unsupported(Unsupported),
}

impl From<Malformed> for TrieError {
    fn from(m: Malformed) -> Self {
        TrieError::Malformed(m)
    }
}

/// Walk the whole trie. Exports come back sorted by name.
pub fn exports(t: &[u8], base_off: u64) -> Result<Vec<Export>, TrieError> {
    let mut out = Vec::new();
    if t.is_empty() {
        return Ok(out);
    }
    let mut seen: Vec<usize> = Vec::new();
    // stack of (node offset, name prefix, depth)
    let mut stack: Vec<(usize, String, usize)> = alloc::vec![(0, String::new(), 0)];
    let bad = |what: &'static str, at: usize| {
        TrieError::Malformed(Malformed {
            what,
            at: base_off + at as u64,
        })
    };
    while let Some((node, name, depth)) = stack.pop() {
        if seen.contains(&node) {
            return Err(bad("export trie node reached twice", node));
        }
        if seen.len() >= MAX_NODES {
            return Err(bad("export trie too large", node));
        }
        seen.push(node);
        let mut p = node;
        let term = uleb(t, &mut p, "export trie")? as usize;
        let children_at = p
            .checked_add(term)
            .filter(|&e| e <= t.len())
            .ok_or(bad("export terminal size", node))?;
        if term != 0 {
            let flags = uleb(t, &mut p, "export flags")?;
            if flags & FLAG_REEXPORT != 0 {
                return Err(TrieError::Unsupported(Unsupported::ExportReexport));
            }
            if flags & FLAG_STUB_AND_RESOLVER != 0 {
                return Err(TrieError::Unsupported(Unsupported::ExportResolver));
            }
            let kind = flags & EXPORT_SYMBOL_FLAGS_KIND_MASK;
            if kind == KIND_THREAD_LOCAL {
                return Err(TrieError::Unsupported(Unsupported::ThreadLocalVariables));
            }
            if kind == 3 || flags & !0x1f != 0 {
                return Err(TrieError::Unsupported(Unsupported::ExportFlags(flags)));
            }
            let offset = uleb(t, &mut p, "export offset")?;
            if p != children_at {
                return Err(bad("export terminal size mismatch", node));
            }
            out.push(Export {
                name: name.clone(),
                offset,
                absolute: kind == KIND_ABSOLUTE,
                weak_def: flags & FLAG_WEAK_DEFINITION != 0,
            });
        }
        p = children_at;
        let n = *t.get(p).ok_or(bad("export child count", p))?;
        p += 1;
        if n > 0 && depth >= MAX_DEPTH {
            return Err(bad("export trie too deep", node));
        }
        for _ in 0..n {
            let edge = stream_cstr(t, &mut p, "export edge")?;
            if edge.is_empty() {
                return Err(bad("empty export edge", p));
            }
            let child = uleb(t, &mut p, "export child")? as usize;
            if child == 0 || child >= t.len() {
                return Err(bad("export child offset", p));
            }
            let mut nm = name.clone();
            nm.push_str(edge);
            if nm.len() > MAX_NAME {
                return Err(bad("export name too long", p));
            }
            stack.push((child, nm, depth + 1));
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    for w in out.windows(2) {
        if w[0].name == w[1].name {
            return Err(bad("duplicate export", 0));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_export() {
        // root: no terminal, 1 child "_a" -> node at 6; node: terminal {flags 0, off 0x10}, 0 children
        let t = [0, 1, b'_', b'a', 0, 6, 2, 0, 0x10, 0];
        let e = exports(&t, 0).unwrap();
        assert_eq!(
            e,
            alloc::vec![Export {
                name: "_a".into(),
                offset: 0x10,
                absolute: false,
                weak_def: false
            }]
        );
    }

    #[test]
    fn loop_is_rejected() {
        // child edge points back to itself through a second node
        let t = [0, 1, b'_', 0, 5, 0, 1, b'a', 0, 5];
        assert!(matches!(exports(&t, 0), Err(TrieError::Malformed(_))));
    }

    #[test]
    fn child_out_of_range_and_truncation() {
        assert!(exports(&[0, 1, b'_', 0, 0x40], 0).is_err());
        assert!(exports(&[5, 0], 0).is_err());
        assert!(exports(&[0, 1, b'_'], 0).is_err());
    }

    #[test]
    fn reexport_and_resolver_unsupported() {
        let re = [0, 1, b'_', 0, 5, 3, 0x08, 1, 0, 0];
        assert_eq!(
            exports(&re, 0),
            Err(TrieError::Unsupported(Unsupported::ExportReexport))
        );
        let st = [0, 1, b'_', 0, 5, 3, 0x10, 1, 2, 0];
        assert_eq!(
            exports(&st, 0),
            Err(TrieError::Unsupported(Unsupported::ExportResolver))
        );
    }
}
