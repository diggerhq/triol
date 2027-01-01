//! OSSerializeBinary.
//!
//! A stream is the signature `d3 00 00 00` followed by objects. Each object is a 32-bit
//! little-endian key, `END | type | length`, then its payload padded with zeros to four
//! bytes. `END` marks the last object of its enclosing collection; the top-level object
//! carries it too. Collections give their entry count (a dictionary counts pairs) and are
//! followed by their members, keys and values alternating. A number has `length` = its
//! width in bits and an 8-byte payload; a symbol counts and carries its NUL, a string does
//! not; a boolean has no payload and `length` 1 for true. `OBJECT | k` refers to the
//! `k`-th object in the stream (references themselves are not counted).
//!
//! The decoder accepts exactly what the kernel's writer emits, so every accepted stream
//! re-encodes to the same bytes. It is stricter than xnu's reader where that reader is
//! lenient: see the README for the list.
use crate::builder::Builder;
use crate::*;

pub const SIGNATURE: [u8; 4] = [0xd3, 0, 0, 0];
/// First byte of the indexed variant (not supported).
pub const INDEXED_SIGNATURE: u8 = 0xd4;

pub const DICTIONARY: u32 = 0x0100_0000;
pub const ARRAY: u32 = 0x0200_0000;
pub const SET: u32 = 0x0300_0000;
pub const NUMBER: u32 = 0x0400_0000;
pub const SYMBOL: u32 = 0x0800_0000;
pub const STRING: u32 = 0x0900_0000;
pub const DATA: u32 = 0x0a00_0000;
pub const BOOLEAN: u32 = 0x0b00_0000;
pub const OBJECT: u32 = 0x0c00_0000;
pub const TYPE_MASK: u32 = 0x7f00_0000;
pub const DATA_MASK: u32 = 0x00ff_ffff;
pub const END: u32 = 0x8000_0000;

fn word(b: &[u8], pos: usize) -> Option<u32> {
    let w = b.get(pos..pos.checked_add(4)?)?;
    Some(u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// The payload at `pos`, checking that its padding is present and zero.
fn payload(b: &[u8], pos: usize, len: usize) -> Result<(&[u8], usize), Error> {
    let padded = (len + 3) & !3;
    let end = pos.checked_add(padded).ok_or(bad("truncated"))?;
    let all = b.get(pos..end).ok_or(bad("truncated"))?;
    if all[len..].iter().any(|&x| x != 0) {
        return Err(bad("nonzero padding"));
    }
    Ok((&all[..len], end))
}

/// Decode a binary stream into `doc`. On error `doc` is left empty.
pub fn decode(input: &[u8], lim: &Limits, doc: &mut Doc) -> Result<NodeId, Error> {
    let r = decode_in(input, lim, doc);
    if r.is_err() {
        doc.clear();
    }
    r
}

fn decode_in(input: &[u8], lim: &Limits, doc: &mut Doc) -> Result<NodeId, Error> {
    doc.clear();
    if input.len() > lim.max_input {
        return Err(bad("input larger than max_input"));
    }
    if input.len() < 4 {
        return Err(bad("truncated signature"));
    }
    if input[0] == INDEXED_SIGNATURE {
        return Err(Error::Unsupported("indexed_binary"));
    }
    if input[..4] != SIGNATURE {
        return Err(bad("not a binary serialization"));
    }
    if input.len() % 4 != 0 {
        return Err(Error::BadArgument {
            at: input.len(),
            why: "length not a multiple of four",
        });
    }
    let mut b = Builder::new(doc, *lim);
    // closes[d]: the collection open at depth d carried END, so closing it closes its parent.
    let mut closes = [false; MAX_DEPTH_CAP];
    let mut pos = 4;
    'objects: loop {
        let at = pos;
        let key = word(input, pos).ok_or(Error::BadArgument {
            at,
            why: "truncated",
        })?;
        pos += 4;
        let len = key & DATA_MASK;
        let end = key & END != 0;
        let mut opened = false;
        let r = match key & TYPE_MASK {
            t @ (DICTIONARY | ARRAY | SET) => {
                let kind = match t {
                    DICTIONARY => Kind::Dict,
                    ARRAY => Kind::Array,
                    _ => Kind::Set,
                };
                if len == 0 {
                    b.empty(kind)
                } else {
                    opened = true;
                    b.begin(kind, Some(len))
                }
            }
            NUMBER => {
                let (p, next) = payload(input, pos, 8).map_err(|e| e.at(at))?;
                pos = next;
                let v = u64::from_le_bytes([p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]]);
                match len {
                    31 | 63 => Err(Error::Unsupported("floating_point_number")),
                    1..=64 => b.number(len as u8, v),
                    _ => Err(bad("number size outside 1..=64")),
                }
            }
            t @ (SYMBOL | STRING | DATA) => {
                let (p, next) = payload(input, pos, len as usize).map_err(|e| e.at(at))?;
                pos = next;
                match t {
                    SYMBOL => match p.split_last() {
                        Some((0, s)) => b.symbol(s),
                        _ => Err(bad("symbol without its NUL")),
                    },
                    STRING => b.string(p),
                    _ => b.data(p),
                }
            }
            BOOLEAN => match len {
                0 | 1 => b.boolean(len == 1),
                _ => Err(bad("boolean length not 0 or 1")),
            },
            OBJECT => b.reference_index(len),
            _ => Err(bad("unknown object type")),
        };
        r.map_err(|e| e.at(at))?;
        if opened {
            closes[b.depth() - 1] = end;
            continue;
        }
        if !end {
            if b.depth() == 0 {
                return Err(Error::BadArgument {
                    at,
                    why: "top-level object without END",
                });
            }
            continue;
        }
        // This object ends its collection; close it and every ancestor it ends too.
        while b.depth() > 0 {
            let ends_parent = closes[b.depth() - 1];
            b.end().map_err(|e| e.at(at))?;
            if b.depth() == 0 && !ends_parent {
                return Err(Error::BadArgument {
                    at,
                    why: "top-level object without END",
                });
            }
            if !ends_parent {
                continue 'objects;
            }
        }
        break;
    }
    if pos != input.len() {
        return Err(Error::BadArgument {
            at: pos,
            why: "bytes after the top-level object",
        });
    }
    b.finish()
}

/// Encode `doc` (as decoded or built) into `out`; returns the length.
pub fn encode(doc: &Doc, out: &mut [u8]) -> Result<usize, Error> {
    let root = doc.root().ok_or(bad("empty document"))?;
    let mut w = Out { buf: out, len: 0 };
    w.put(&SIGNATURE)?;
    emit(doc, &mut w, root, true)?;
    Ok(w.len)
}

fn put_key(w: &mut Out, ty: u32, len: usize, end: bool) -> Result<(), Error> {
    if len > DATA_MASK as usize {
        return Err(Error::Unsupported("length_over_24_bits"));
    }
    let k = ty | len as u32 | if end { END } else { 0 };
    w.put(&k.to_le_bytes())
}

fn put_padded(w: &mut Out, b: &[u8], extra_nul: bool) -> Result<(), Error> {
    w.put(b)?;
    let n = b.len() + extra_nul as usize;
    let pad = ((n + 3) & !3) - b.len();
    w.put(&[0u8; 4][..pad])
}

fn emit(doc: &Doc, w: &mut Out, id: NodeId, end: bool) -> Result<(), Error> {
    let n = *doc.node(id).ok_or(bad("dangling node"))?;
    match n.kind {
        Kind::Dict | Kind::Array | Kind::Set => {
            let ty = match n.kind {
                Kind::Dict => DICTIONARY,
                Kind::Array => ARRAY,
                _ => SET,
            };
            put_key(w, ty, n.count as usize, end)?;
            let mut c = n.first;
            while c != NONE {
                let next = doc.nodes[c as usize].next;
                emit(doc, w, c, next == NONE)?;
                c = next;
            }
            Ok(())
        }
        Kind::Number => {
            put_key(w, NUMBER, n.bits as usize, end)?;
            w.put(&n.num.to_le_bytes())
        }
        Kind::Symbol => {
            let s = doc.bytes(id).unwrap_or(&[]);
            put_key(w, SYMBOL, s.len() + 1, end)?;
            put_padded(w, s, true)
        }
        Kind::String | Kind::Data => {
            let s = doc.bytes(id).unwrap_or(&[]);
            let ty = if n.kind == Kind::String { STRING } else { DATA };
            put_key(w, ty, s.len(), end)?;
            put_padded(w, s, false)
        }
        Kind::Boolean => put_key(w, BOOLEAN, n.num as usize, end),
        Kind::Ref => {
            let t = doc.node(n.num as u32).ok_or(bad("dangling reference"))?;
            put_key(w, OBJECT, t.obj as usize, end)
        }
    }
}
