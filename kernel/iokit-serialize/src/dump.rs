//! A one-line typed rendering of a tree, used to compare decoded values across formats:
//! `{"key"=value,…}`, `[…]`, `set[…]`, `"string"` (strings and symbols alike), `<hex>`,
//! `n32:0x2a`, `true`, `false`. References are followed, so a binary blob and its XML
//! form render the same.
use crate::*;

/// Render the document into `out`; returns the length.
pub fn typed(doc: &Doc, out: &mut [u8]) -> Result<usize, Error> {
    let root = doc.root().ok_or(bad("empty document"))?;
    let mut w = Out { buf: out, len: 0 };
    emit(doc, &mut w, root, 0)?;
    Ok(w.len)
}

fn quoted(w: &mut Out, s: &[u8]) -> Result<(), Error> {
    w.put(b"\"")?;
    for &c in s {
        if c == b'"' || c == b'\\' || !(0x20..0x7f).contains(&c) {
            const H: &[u8; 16] = b"0123456789abcdef";
            w.put(&[b'\\', b'x', H[(c >> 4) as usize], H[(c & 15) as usize]])?;
        } else {
            w.put(&[c])?;
        }
    }
    w.put(b"\"")
}

fn emit(doc: &Doc, w: &mut Out, id: NodeId, depth: usize) -> Result<(), Error> {
    if depth > MAX_DEPTH_CAP {
        return Err(bad("nested deeper than MAX_DEPTH_CAP"));
    }
    let id = doc.resolve(id);
    let n = *doc.node(id).ok_or(bad("dangling node"))?;
    const H: &[u8; 16] = b"0123456789abcdef";
    match n.kind {
        Kind::Dict | Kind::Array | Kind::Set => {
            let (open, close): (&[u8], &[u8]) = match n.kind {
                Kind::Dict => (b"{", b"}"),
                Kind::Array => (b"[", b"]"),
                _ => (b"set[", b"]"),
            };
            w.put(open)?;
            let mut c = n.first;
            let mut i = 0;
            while c != NONE {
                if i > 0 {
                    w.put(if n.kind == Kind::Dict && i % 2 == 1 {
                        b"="
                    } else {
                        b","
                    })?;
                }
                if n.kind == Kind::Dict && i % 2 == 0 {
                    quoted(w, doc.bytes(c).unwrap_or(&[]))?;
                } else {
                    emit(doc, w, c, depth + 1)?;
                }
                i += 1;
                c = doc.nodes[c as usize].next;
            }
            w.put(close)
        }
        Kind::String | Kind::Symbol => quoted(w, doc.bytes(id).unwrap_or(&[])),
        Kind::Data => {
            w.put(b"<")?;
            for &c in doc.bytes(id).unwrap_or(&[]) {
                w.put(&[H[(c >> 4) as usize], H[(c & 15) as usize]])?;
            }
            w.put(b">")
        }
        Kind::Number => {
            w.put(b"n")?;
            let mut d = [0u8; 2];
            let k = if n.bits >= 10 {
                d = [b'0' + n.bits / 10, b'0' + n.bits % 10];
                2
            } else {
                d[0] = b'0' + n.bits;
                1
            };
            w.put(&d[..k])?;
            w.put(b":0x")?;
            let mut started = false;
            for s in (0..16).rev() {
                let nib = (n.num >> (s * 4)) & 15;
                if nib != 0 || started || s == 0 {
                    started = true;
                    w.put(&[H[nib as usize]])?;
                }
            }
            Ok(())
        }
        Kind::Boolean => w.put(if n.num != 0 { b"true" } else { b"false" }),
        Kind::Ref => Err(bad("reference to a reference")),
    }
}
