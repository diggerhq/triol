//! The kernel's XML property text.
//!
//! The writer produces what `OSSerialize` does: `<dict ID="0">`, `<key>`, `<string ID=…>`,
//! `<data ID=…>` (base64 with `=` padding, no line breaks), `<integer size="32" ID=…>0x2a`
//! (lowercase hex), `<true/>`, `<false/>`, `<reference IDREF="n"/>` for an object seen
//! before, only `&lt; &gt; &amp;` escaped, and a NUL at the end. `ID`s number the objects
//! that carry one (not keys, booleans or references) in document order.
//!
//! The reader follows `OSUnserializeXML`: it takes that text and also CF-style plists
//! (`<?xml?>`, `<!DOCTYPE>`, comments, `<plist>`, indentation, decimal and negative
//! integers, `format="hex"` data, lenient base64). It is iterative, so nesting costs no
//! stack, and it is stricter in three places: anything but whitespace, comments or
//! `</plist>` after the top-level object is refused, the input must contain exactly one
//! NUL (its last byte), and `IDREF` may only name an `ID` already closed.
use crate::builder::Builder;
use crate::*;

/// Longest tag name, attribute name or attribute value the kernel reader takes.
const NAME_MAX: usize = 30;
/// Most attributes on one tag.
const ATTRS_MAX: usize = 31;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ty {
    Start,
    End,
    Empty,
    Ignore,
}

struct Tag<'a> {
    ty: Ty,
    name: &'a [u8],
    id: Option<u32>,
    idref: Option<i64>,
    size: Option<u64>,
    hex: bool,
}

struct Lexer<'a> {
    s: &'a [u8],
    p: usize,
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-'
}

/// `strtol(…, 0)`: optional sign, `0x` hex, leading-zero octal or decimal; stops at the
/// first byte that does not fit. Saturates instead of overflowing.
fn strtol(v: &[u8]) -> i64 {
    let mut i = v.iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    let neg = match v.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut base = 10;
    if v.get(i) == Some(&b'0') {
        if matches!(v.get(i + 1), Some(b'x' | b'X'))
            && v.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit())
        {
            base = 16;
            i += 2;
        } else {
            base = 8;
        }
    }
    let mut n: i64 = 0;
    for &c in &v[i..] {
        let d = match (c as char).to_digit(base) {
            Some(d) => d as i64,
            None => break,
        };
        n = n.saturating_mul(base as i64).saturating_add(d);
    }
    if neg {
        -n
    } else {
        n
    }
}

impl<'a> Lexer<'a> {
    fn at(&self) -> u8 {
        // The input ends with its only NUL, so reading stops there.
        self.s.get(self.p).copied().unwrap_or(0)
    }

    fn err(&self, why: &'static str) -> Error {
        Error::BadArgument { at: self.p, why }
    }

    fn skip_space(&mut self) {
        while matches!(self.at(), b' ' | b'\t' | b'\n') {
            self.p += 1;
        }
    }

    fn skip_inline_space(&mut self) {
        while matches!(self.at(), b' ' | b'\t') {
            self.p += 1;
        }
    }

    fn name(&mut self) -> Result<&'a [u8], Error> {
        let start = self.p;
        while is_name(self.at()) {
            self.p += 1;
            if self.p - start > NAME_MAX {
                return Err(self.err("name too long"));
            }
        }
        Ok(&self.s[start..self.p])
    }

    /// `<!-- … -->`, `<!DECL … >` or `<? … ?>`, with the `<` already consumed.
    fn skip_markup(&mut self) -> Result<(), Error> {
        let c = self.at();
        if c == b'?' {
            while self.at() != 0 {
                if self.at() == b'?' && self.s.get(self.p + 1) == Some(&b'>') {
                    self.p += 2;
                    return Ok(());
                }
                self.p += 1;
            }
            return Err(self.err("unterminated processing instruction"));
        }
        // c == '!'
        self.p += 1;
        if self.s[self.p..].starts_with(b"--") {
            self.p += 2;
            while self.at() != 0 {
                if self.s[self.p..].starts_with(b"-->") {
                    self.p += 3;
                    return Ok(());
                }
                self.p += 1;
            }
            return Err(self.err("unterminated comment"));
        }
        if !self.at().is_ascii_alphabetic() {
            return Err(self.err("bad declaration"));
        }
        while self.at() != 0 {
            self.p += 1;
            if self.s[self.p - 1] == b'>' {
                return Ok(());
            }
        }
        Err(self.err("unterminated declaration"))
    }

    fn tag(&mut self) -> Result<Tag<'a>, Error> {
        let mut t = Tag {
            ty: Ty::Start,
            name: b"",
            id: None,
            idref: None,
            size: None,
            hex: false,
        };
        if self.at() != b'<' {
            return Err(self.err("text outside an element"));
        }
        self.p += 1;
        if matches!(self.at(), b'!' | b'?') {
            self.skip_markup()?;
            t.ty = Ty::Ignore;
            return Ok(t);
        }
        if self.at() == b'/' {
            self.p += 1;
            t.ty = Ty::End;
        }
        if !self.at().is_ascii_alphabetic() {
            return Err(self.err("bad tag name"));
        }
        t.name = self.name()?;
        let mut attrs = 0;
        while !matches!(self.at(), b'>' | b'/') {
            self.skip_inline_space();
            let an = self.name()?;
            self.skip_inline_space();
            if an.is_empty() || self.at() != b'=' {
                return Err(self.err("bad attribute"));
            }
            self.p += 1;
            self.skip_inline_space();
            if self.at() != b'"' {
                return Err(self.err("attribute value not quoted"));
            }
            self.p += 1;
            let vs = self.p;
            while self.at() != b'"' {
                if self.at() == 0 {
                    return Err(self.err("unterminated attribute value"));
                }
                self.p += 1;
                if self.p - vs > NAME_MAX {
                    return Err(self.err("attribute value too long"));
                }
            }
            let v = &self.s[vs..self.p];
            self.p += 1;
            attrs += 1;
            if attrs > ATTRS_MAX {
                return Err(self.err("too many attributes"));
            }
            match an {
                b"IDREF" => t.idref = Some(strtol(v)),
                // A negative or huge ID names nothing, as in the kernel reader.
                b"ID" => t.id = u32::try_from(strtol(v)).ok().filter(|&x| x != NONE),
                _ if an.starts_with(b"ID") => return Err(self.err("unknown ID attribute")),
                b"size" => t.size = Some(strtol(v) as u64),
                b"format" => t.hex = v == b"hex",
                _ => {}
            }
        }
        if self.at() == b'/' {
            self.p += 1;
            if t.ty == Ty::End {
                return Err(self.err("bad end tag"));
            }
            t.ty = Ty::Empty;
        }
        if self.at() != b'>' {
            return Err(self.err("bad tag"));
        }
        self.p += 1;
        Ok(t)
    }

    /// Text up to the next `<`.
    fn text(&mut self) -> Result<&'a [u8], Error> {
        let start = self.p;
        while self.at() != b'<' {
            if self.at() == 0 {
                return Err(self.err("unterminated element"));
            }
            self.p += 1;
        }
        Ok(&self.s[start..self.p])
    }

    fn close(&mut self, name: &[u8]) -> Result<(), Error> {
        let t = self.tag()?;
        if t.ty != Ty::End || t.name != name {
            return Err(self.err("mismatched end tag"));
        }
        Ok(())
    }
}

fn unescape(src: &[u8], dst: &mut [u8]) -> Result<usize, Error> {
    let (mut i, mut n) = (0, 0);
    while i < src.len() {
        let (c, used) = if src[i] != b'&' {
            (src[i], 1)
        } else if src[i..].starts_with(b"&lt;") {
            (b'<', 4)
        } else if src[i..].starts_with(b"&gt;") {
            (b'>', 4)
        } else if src[i..].starts_with(b"&amp;") {
            (b'&', 5)
        } else {
            return Err(bad("unknown entity"));
        };
        *dst.get_mut(n).ok_or(Error::NoMemory)? = c;
        n += 1;
        i += used;
    }
    Ok(n)
}

fn hex_data(src: &[u8], dst: &mut [u8]) -> Result<usize, Error> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        _ => Err(bad("bad hex data")),
    };
    let mut it = src
        .iter()
        .copied()
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n'));
    let mut n = 0;
    while let Some(hi) = it.next() {
        let lo = it.next().ok_or(bad("odd hex data"))?;
        *dst.get_mut(n).ok_or(Error::NoMemory)? = digit(hi)? << 4 | digit(lo)?;
        n += 1;
    }
    Ok(n)
}

/// `0x…` lowercase hex or optionally negative decimal; wraps like the kernel reader.
fn number(t: &[u8]) -> Result<u64, Error> {
    let (digits, base, neg) = if let Some(h) = t.strip_prefix(b"0x") {
        (h, 16, false)
    } else if let Some(d) = t.strip_prefix(b"-") {
        (d, 10, true)
    } else {
        (t, 10, false)
    };
    let mut n: u64 = 0;
    for &c in digits {
        let d = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' if base == 16 => c - b'a' + 10,
            _ => return Err(bad("bad integer")),
        };
        n = n.wrapping_mul(base).wrapping_add(d as u64);
    }
    Ok(if neg { n.wrapping_neg() } else { n })
}

/// Decode NUL-terminated XML into `doc`. On error `doc` is left empty.
pub fn decode(input: &[u8], lim: &Limits, doc: &mut Doc) -> Result<NodeId, Error> {
    let r = decode_in(input, lim, doc);
    if r.is_err() {
        doc.clear();
    }
    r
}

fn collection(name: &[u8]) -> Option<Kind> {
    match name {
        b"dict" => Some(Kind::Dict),
        b"array" => Some(Kind::Array),
        b"set" => Some(Kind::Set),
        _ => None,
    }
}

fn decode_in(input: &[u8], lim: &Limits, doc: &mut Doc) -> Result<NodeId, Error> {
    doc.clear();
    if input.len() > lim.max_input {
        return Err(bad("input larger than max_input"));
    }
    match input.iter().position(|&c| c == 0) {
        None => return Err(bad("XML without its NUL")),
        Some(i) if i + 1 != input.len() => {
            return Err(Error::BadArgument {
                at: i,
                why: "NUL inside XML",
            })
        }
        _ => {}
    }
    let mut lx = Lexer { s: input, p: 0 };
    // Keys are OSSymbols and booleans are singletons in the kernel, so repeats become
    // references, as they would in the kernel's binary form of the same tree.
    let mut b = Builder::new(doc, *lim).kernel_like();
    let mut done = false;
    loop {
        lx.skip_space();
        if lx.at() == 0 {
            break;
        }
        let at = lx.p;
        let t = lx.tag()?;
        if t.ty == Ty::Ignore || t.name == b"plist" {
            continue;
        }
        if done {
            return Err(Error::BadArgument {
                at,
                why: "content after the top-level object",
            });
        }
        let r = element(&mut lx, &mut b, &t);
        r.map_err(|e| e.at(at))?;
        done = b.depth() == 0;
    }
    b.finish().map_err(|e| e.at(input.len()))
}

fn element(lx: &mut Lexer, b: &mut Builder, t: &Tag) -> Result<(), Error> {
    if let Some(r) = t.idref {
        if t.ty != Ty::Empty {
            return Err(bad("IDREF on a non-empty tag"));
        }
        if b.wants_key() {
            return Err(bad("reference in a key position"));
        }
        let r = u32::try_from(r).map_err(|_| bad("IDREF to an unknown or unfinished ID"))?;
        return b.reference_xid(r).map(|_| ());
    }
    if t.ty == Ty::End {
        if collection(t.name).is_none() || collection(t.name) != b.open_kind() {
            return Err(bad("mismatched end tag"));
        }
        return b.end().map(|_| ());
    }
    let key = b.wants_key();
    if key != (t.name == b"key") {
        return Err(bad(if key {
            "dictionary entry without a key"
        } else {
            "key outside a dictionary"
        }));
    }
    if !key {
        b.set_next_xid(t.id);
    }
    let empty = t.ty == Ty::Empty;
    let r = match t.name {
        b"key" | b"string" => {
            if empty {
                if key {
                    return Err(bad("empty key tag"));
                }
                b.string(b"")
            } else {
                let text = lx.text()?;
                let n = unescape(text, b.heap_tail())?;
                lx.close(t.name)?;
                b.heap_node(if key { Kind::Symbol } else { Kind::String }, n)
            }
        }
        b"data" => {
            if empty {
                b.data(b"")
            } else {
                let text = lx.text()?;
                let n = if t.hex {
                    hex_data(text, b.heap_tail())?
                } else {
                    base64::decode(text, b.heap_tail()).ok_or(Error::NoMemory)?
                };
                lx.close(b"data")?;
                b.heap_node(Kind::Data, n)
            }
        }
        b"integer" => {
            let bits = t.size.unwrap_or(64);
            if bits == 0 || bits > 64 {
                return Err(bad("integer size outside 1..=64"));
            }
            let v = if empty {
                0
            } else {
                let v = number(lx.text()?)?;
                lx.close(b"integer")?;
                v
            };
            let mask = if bits == 64 {
                u64::MAX
            } else {
                (1 << bits) - 1
            };
            b.number(bits as u8, v & mask)
        }
        b"true" | b"false" => {
            if !empty {
                return Err(bad("boolean must be an empty tag"));
            }
            b.boolean(t.name == b"true")
        }
        name => match collection(name) {
            Some(k) if empty => b.empty(k),
            Some(k) => b.begin(k, None),
            None => Err(bad("unknown element")),
        },
    };
    b.set_next_xid(None);
    r.map(|_| ())
}

/// Encode `doc` as the kernel's XML, NUL included; returns the length (counting the NUL).
pub fn encode(doc: &Doc, out: &mut [u8]) -> Result<usize, Error> {
    let root = doc.root().ok_or(bad("empty document"))?;
    let mut w = Out { buf: out, len: 0 };
    emit(doc, &mut w, root)?;
    w.put(&[0])?;
    Ok(w.len)
}

fn put_dec(w: &mut Out, mut v: u64) -> Result<(), Error> {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    w.put(&buf[i..])
}

fn put_hex(w: &mut Out, v: u64) -> Result<(), Error> {
    let mut buf = [0u8; 16];
    let mut i = buf.len();
    let mut v = v;
    loop {
        i -= 1;
        buf[i] = b"0123456789abcdef"[(v & 15) as usize];
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    w.put(b"0x")?;
    w.put(&buf[i..])
}

fn put_escaped(w: &mut Out, s: &[u8]) -> Result<(), Error> {
    for c in s {
        match c {
            b'<' => w.put(b"&lt;")?,
            b'>' => w.put(b"&gt;")?,
            b'&' => w.put(b"&amp;")?,
            c => w.put(core::slice::from_ref(c))?,
        }
    }
    Ok(())
}

fn start(w: &mut Out, name: &[u8], tag: u32) -> Result<(), Error> {
    w.put(b"<")?;
    w.put(name)?;
    w.put(b" ID=\"")?;
    put_dec(w, tag as u64)?;
    w.put(b"\">")
}

fn end(w: &mut Out, name: &[u8]) -> Result<(), Error> {
    w.put(b"</")?;
    w.put(name)?;
    w.put(b">")
}

fn emit(doc: &Doc, w: &mut Out, id: NodeId) -> Result<(), Error> {
    let n = *doc.node(id).ok_or(bad("dangling node"))?;
    match n.kind {
        Kind::Dict | Kind::Array | Kind::Set => {
            let name: &[u8] = match n.kind {
                Kind::Dict => b"dict",
                Kind::Array => b"array",
                _ => b"set",
            };
            start(w, name, n.tag)?;
            let mut c = n.first;
            let mut is_key = n.kind == Kind::Dict;
            while c != NONE {
                if is_key {
                    w.put(b"<key>")?;
                    put_escaped(w, doc.bytes(c).unwrap_or(&[]))?;
                    w.put(b"</key>")?;
                } else {
                    emit(doc, w, c)?;
                }
                if n.kind == Kind::Dict {
                    is_key = !is_key;
                }
                c = doc.nodes[c as usize].next;
            }
            end(w, name)
        }
        Kind::String | Kind::Symbol => {
            start(w, b"string", n.tag)?;
            put_escaped(w, doc.bytes(id).unwrap_or(&[]))?;
            end(w, b"string")
        }
        Kind::Data => {
            start(w, b"data", n.tag)?;
            let s = doc.bytes(id).unwrap_or(&[]);
            // Encode in 48-byte slices through a small buffer.
            let mut tmp = [0u8; 64];
            for chunk in s.chunks(48) {
                let k = base64::encoded_len(chunk.len()).unwrap_or(0);
                base64::encode(chunk, &mut tmp[..k]);
                w.put(&tmp[..k])?;
            }
            end(w, b"data")
        }
        Kind::Number => {
            w.put(b"<integer size=\"")?;
            put_dec(w, n.bits as u64)?;
            w.put(b"\" ID=\"")?;
            put_dec(w, n.tag as u64)?;
            w.put(b"\">")?;
            put_hex(w, n.num)?;
            end(w, b"integer")
        }
        Kind::Boolean => w.put(if n.num != 0 { b"<true/>" } else { b"<false/>" }),
        Kind::Ref => {
            let t = doc.node(n.num as u32).ok_or(bad("dangling reference"))?;
            if t.kind == Kind::Boolean {
                return emit(doc, w, n.num as u32);
            }
            if t.tag == NONE {
                // The kernel never tags dictionary keys, so it cannot refer to one.
                return Err(Error::Unsupported("xml_reference_to_key"));
            }
            w.put(b"<reference IDREF=\"")?;
            put_dec(w, t.tag as u64)?;
            w.put(b"\"/>")
        }
    }
}
