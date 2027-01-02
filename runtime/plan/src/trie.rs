//! Export trie walker. Bounded: node count, depth, name length; each node visited once.

use crate::read::*;
use crate::{Malformed, Unsupported};
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

pub const EXPORT_SYMBOL_FLAGS_KIND_MASK: u64 = 0x3;
pub const KIND_REGULAR: u64 = 0;
pub const KIND_THREAD_LOCAL: u64 = 1;
pub const KIND_ABSOLUTE: u64 = 2;
pub const FLAG_WEAK_DEFINITION: u64 = 0x4;
pub const FLAG_REEXPORT: u64 = 0x8;
pub const FLAG_STUB_AND_RESOLVER: u64 = 0x10;

// Large Swift libraries exceed the old 16K limit. Keep a fixed per-image
// budget and logarithmic offset lookups even for a wide export trie.
const MAX_NODES: usize = 1 << 15;
// ARM64 JavaScriptCore uses 33,819 nodes. Allow one extra block.
const LARGE_DYLIB_NODES: usize = MAX_NODES + 4096;
const MAX_DEPTH: usize = 128;
const MAX_NAME: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub name: String,
    /// Offset from the image's Mach header (or absolute value).
    pub offset: u64,
    pub absolute: bool,
    pub weak_def: bool,
    pub(crate) thread_local: bool,
    /// Only produced in the explicit alias profile. Ordinal and optional rename.
    pub(crate) alias: Option<(usize, String)>,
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
    walk(t, base_off, false, false)
}

pub(crate) fn walk(
    t: &[u8],
    base_off: u64,
    extended: bool,
    large_dylib: bool,
) -> Result<Vec<Export>, TrieError> {
    walk_bounded(t, base_off, extended, large_dylib, None)
}

// Stripped WebCore has 120,366 nodes and a longest name of 1,572 bytes.
const HOST_NODES: usize = 122_880;
const HOST_NAME: usize = 2048;

pub(crate) fn walk_bounded(
    t: &[u8],
    base_off: u64,
    extended: bool,
    large_dylib: bool,
    host_bytes: Option<usize>,
) -> Result<Vec<Export>, TrieError> {
    let wide = large_dylib && host_bytes.is_some_and(|n| n > crate::macho::MAX_IMAGE_BYTES);
    let name_limit = if wide { HOST_NAME } else { MAX_NAME };
    let limit = if wide {
        HOST_NODES
    } else if large_dylib && host_bytes.is_some() {
        // WebKit uses 44,861 nodes but fits the ordinary byte and name limits.
        45_056
    } else if large_dylib {
        LARGE_DYLIB_NODES
    } else {
        MAX_NODES
    };
    let mut out = Vec::new();
    if t.is_empty() {
        return Ok(out);
    }
    let mut seen = BTreeSet::new();
    // stack of (node offset, name prefix, depth)
    let mut stack: Vec<(usize, String, usize)> = alloc::vec![(0, String::new(), 0)];
    let bad = |what: &'static str, at: usize| {
        TrieError::Malformed(Malformed {
            what,
            at: base_off + at as u64,
        })
    };
    while let Some((node, name, depth)) = stack.pop() {
        if !seen.insert(node) {
            return Err(bad("export trie node reached twice", node));
        }
        if seen.len() > limit {
            return Err(bad("export trie too large", node));
        }
        let mut p = node;
        let term = uleb(t, &mut p, "export trie")? as usize;
        let children_at = p
            .checked_add(term)
            .filter(|&e| e <= t.len())
            .ok_or(bad("export terminal size", node))?;
        if term != 0 {
            let flags = uleb(t, &mut p, "export flags")?;
            if flags & FLAG_REEXPORT != 0 {
                if !extended || flags != FLAG_REEXPORT {
                    return Err(TrieError::Unsupported(Unsupported::ExportReexport));
                }
                let ordinal = uleb(t, &mut p, "re-export ordinal")? as usize;
                let rename = stream_cstr(t, &mut p, "re-export name")?;
                if ordinal == 0 || rename.len() > name_limit || name.is_empty() || p != children_at
                {
                    return Err(bad("invalid re-export terminal", node));
                }
                out.push(Export {
                    name: name.clone(),
                    offset: 0,
                    absolute: false,
                    thread_local: false,
                    weak_def: false,
                    alias: Some((ordinal, String::from(rename))),
                });
            } else {
                if flags & FLAG_STUB_AND_RESOLVER != 0 {
                    return Err(TrieError::Unsupported(Unsupported::ExportResolver));
                }
                let kind = flags & EXPORT_SYMBOL_FLAGS_KIND_MASK;
                if kind == KIND_THREAD_LOCAL
                    && (!extended || flags & !FLAG_WEAK_DEFINITION != KIND_THREAD_LOCAL)
                {
                    return Err(TrieError::Unsupported(Unsupported::TlvExport));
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
                    thread_local: kind == KIND_THREAD_LOCAL,
                    weak_def: flags & FLAG_WEAK_DEFINITION != 0,
                    alias: None,
                });
            }
        }
        p = children_at;
        let n = *t.get(p).ok_or(bad("export child count", p))?;
        p += 1;
        if n > 0 && depth >= MAX_DEPTH {
            return Err(bad("export trie too deep", node));
        }
        for index in 0..n {
            let edge = stream_cstr(t, &mut p, "export edge")?;
            if edge.is_empty()
                && (!extended || term != 0 || name.is_empty() || n < 2 || index + 1 != n)
            {
                return Err(bad("empty export edge", p));
            }
            let child = uleb(t, &mut p, "export child")? as usize;
            if child == 0 || child >= t.len() {
                return Err(bad("export child offset", p));
            }
            // ld64 may encode a prefix symbol as a final empty edge
            // to a terminal child rather than on its branching parent.
            let mut terminal = child;
            if edge.is_empty() && uleb(t, &mut terminal, "export terminal size")? == 0 {
                return Err(bad("empty nonterminal edge", child));
            }
            if edge.len() > name_limit - name.len() {
                return Err(bad("export name too long", p));
            }
            let mut nm = name.clone();
            nm.push_str(edge);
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
    fn prefix_terminal_requires_a_final_empty_edge_to_a_terminal() {
        // Prefix _a and longer _ab.
        let t = [
            0, 1, b'_', b'a', 0, 6, 0, 2, b'b', 0, 13, 0, 17, 2, 0, 2, 0, 2, 0, 1, 0,
        ];
        assert!(exports(&t, 0).is_err());
        let out = walk(&t, 0, true, false).unwrap();
        assert_eq!((out[0].name.as_str(), out[0].offset), ("_a", 1));
        assert_eq!((out[1].name.as_str(), out[1].offset), ("_ab", 2));
        let mut zero = t[..17].to_vec();
        zero.extend_from_slice(&[0x80, 0, 0]);
        assert!(walk(&zero, 0, true, false).is_err());
        for (i, v) in [(17, 0), (8, 0), (12, 13), (12, 6), (12, 21)] {
            let mut bad = t;
            bad[i] = v;
            assert!(walk(&bad, 0, true, false).is_err());
        }
    }

    // Breadth-first binary trie. Fixed spacing keeps child offsets independent
    // of the length of the ULEB that encodes them.
    fn binary_trie(nodes: usize) -> Vec<u8> {
        let mut t = Vec::new();
        for i in 0..nodes {
            let first = 2 * i + 1;
            let children = nodes.saturating_sub(first).min(2);
            if children == 0 {
                t.extend_from_slice(&[2, 0, 1, 0]);
            } else {
                t.extend_from_slice(&[0, children as u8]);
                for j in 0..children {
                    t.extend_from_slice(&[b'a' + j as u8, 0]);
                    let mut offset = (first + j) * 16;
                    while offset >= 128 {
                        t.push((offset as u8 & 127) | 128);
                        offset >>= 7;
                    }
                    t.push(offset as u8);
                }
            }
            t.resize((i + 1) * 16, 0);
        }
        t
    }

    #[test]
    fn large_export_trie_is_bounded() {
        let nodes = 32_768;
        let out = exports(&binary_trie(nodes), 0).unwrap();
        assert_eq!(out.len(), nodes / 2);
        assert_eq!(out[0].name, "aaaaaaaaaaaaaaa");
        assert_eq!(out.last().unwrap().name, "bbbbbbbbbbbbbb");
        assert!(matches!(
            walk(&binary_trie(nodes + 1), 0, true, false),
            Err(TrieError::Malformed(Malformed {
                what: "export trie too large",
                ..
            }))
        ));
    }

    #[test]
    fn signed_large_dylib_trie_is_bounded() {
        let nodes = 36_864;
        let out = walk(&binary_trie(nodes), 0, true, true).unwrap();
        assert_eq!(out.len(), nodes / 2);
        assert_eq!(out[0].name, "a".repeat(15));
        assert_eq!(out.last().unwrap().name, "b".repeat(14));
        assert!(matches!(
            walk(&binary_trie(nodes + 1), 0, true, true),
            Err(TrieError::Malformed(Malformed {
                what: "export trie too large",
                ..
            }))
        ));
    }

    #[test]
    fn large_trie_retains_name_and_repeated_node_checks() {
        let mut t = alloc::vec![0, 1];
        t.extend_from_slice(&[b'x'; MAX_NAME]);
        // Child starts at 1029 (ULEB 0x85 0x08).
        t.extend_from_slice(&[0, 0x85, 8, 2, 0, 1, 0]);
        assert_eq!(walk(&t, 0, true, true).unwrap()[0].name.len(), MAX_NAME);
        t.insert(2, b'x');
        t[MAX_NAME + 4] = 0x86;
        assert!(matches!(
            walk(&t, 0, true, true),
            Err(TrieError::Malformed(Malformed {
                what: "export name too long",
                ..
            }))
        ));
        let cycle = [0, 1, b'_', 0, 5, 0, 1, b'a', 0, 5];
        assert!(matches!(
            walk(&cycle, 0, true, true),
            Err(TrieError::Malformed(Malformed {
                what: "export trie node reached twice",
                ..
            }))
        ));
    }

    #[test]
    fn host_limits_and_malformed_edges() {
        let webkit = |t: &[u8]| walk_bounded(t, 0, true, true, Some(t.len()));
        assert!(webkit(&binary_trie(45_056)).is_ok());
        assert!(webkit(&binary_trie(45_057)).is_err());
        let host = |t: &[u8]| walk_bounded(t, 0, true, true, Some(67_215_008));
        assert_eq!(
            host(&binary_trie(HOST_NODES)).unwrap().len(),
            HOST_NODES / 2
        );
        assert!(matches!(
            host(&binary_trie(HOST_NODES + 1)),
            Err(TrieError::Malformed(Malformed {
                what: "export trie too large",
                ..
            }))
        ));
        for n in [1572, HOST_NAME, HOST_NAME + 1] {
            let mut t = alloc::vec![0, 1];
            t.resize(2 + n, b'x');
            let child = n + 5;
            t.extend_from_slice(&[0, 128 | (child as u8 & 127), (child >> 7) as u8, 2, 0, 1, 0]);
            assert!(walk(&t, 0, true, true).is_err());
            assert!(walk_bounded(&t, 0, true, false, Some(67_215_008)).is_err());
            if n <= HOST_NAME {
                assert_eq!(host(&t).unwrap()[0].name.len(), n);
            } else {
                assert!(matches!(
                    host(&t),
                    Err(TrieError::Malformed(Malformed {
                        what: "export name too long",
                        ..
                    }))
                ));
            }
        }
        assert!(host(&[0, 1, b'_', 0, 5, 0, 1, b'a', 0, 5]).is_err());
        assert!(host(&[0, 1, b'_', 0, 99]).is_err());
    }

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
                alias: None,
                thread_local: false,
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
