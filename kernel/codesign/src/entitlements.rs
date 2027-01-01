//! Entitlements: the XML property-list blob (slot 5) and the DER blob (slot 7). Only what
//! the kernel needs: a full structural check at exec, and top-level lookup by key.

const MAX_DEPTH: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Value<'a> {
    Bool(bool),
    /// Raw string bytes (XML: undecoded character data; DER: UTF8String contents).
    String(&'a [u8]),
    Integer,
    Array,
    Dict,
    Data,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Malformed;

// ---------------------------------------------------------------- DER

/// One DER TLV: tag byte, contents, and the rest after it.
fn tlv(b: &[u8]) -> Result<(u8, &[u8], &[u8]), Malformed> {
    let (&tag, rest) = b.split_first().ok_or(Malformed)?;
    if tag & 0x1f == 0x1f {
        return Err(Malformed); // multi-byte tags are not used by entitlements
    }
    let (&l0, rest) = rest.split_first().ok_or(Malformed)?;
    let (len, rest) = if l0 < 0x80 {
        (l0 as usize, rest)
    } else {
        let n = (l0 & 0x7f) as usize;
        if n == 0 || n > 4 || rest.len() < n {
            return Err(Malformed);
        }
        let mut len = 0usize;
        for &x in &rest[..n] {
            len = (len << 8) | x as usize;
        }
        if len < 0x80 || rest[0] == 0 {
            return Err(Malformed); // not minimal
        }
        (len, &rest[n..])
    };
    if rest.len() < len {
        return Err(Malformed);
    }
    Ok((tag, &rest[..len], &rest[len..]))
}

const DER_BOOLEAN: u8 = 0x01;
const DER_INTEGER: u8 = 0x02;
const DER_OCTETS: u8 = 0x04;
const DER_UTF8: u8 = 0x0c;
const DER_SEQUENCE: u8 = 0x30;
const DER_DICT: u8 = 0xb0; // [CONTEXT 16] constructed
const DER_OUTER: u8 = 0x70; // [APPLICATION 16] constructed

fn der_value(tag: u8, body: &[u8], depth: usize) -> Result<Value<'_>, Malformed> {
    if depth > MAX_DEPTH {
        return Err(Malformed);
    }
    Ok(match tag {
        DER_BOOLEAN => match body {
            [0x00] => Value::Bool(false),
            [0xff] => Value::Bool(true),
            _ => return Err(Malformed),
        },
        DER_INTEGER if !body.is_empty() => Value::Integer,
        DER_UTF8 => Value::String(
            core::str::from_utf8(body)
                .map_err(|_| Malformed)?
                .as_bytes(),
        ),
        DER_OCTETS => Value::Data,
        DER_SEQUENCE => {
            let mut r = body;
            while !r.is_empty() {
                let (t, b, rest) = tlv(r)?;
                der_value(t, b, depth + 1)?;
                r = rest;
            }
            Value::Array
        }
        DER_DICT => {
            der_dict(body, depth + 1, |_, _| ())?;
            Value::Dict
        }
        _ => return Err(Malformed),
    })
}

/// Walks a dictionary body: SEQUENCE { UTF8String key, value } entries.
fn der_dict<'a>(
    mut r: &'a [u8],
    depth: usize,
    mut f: impl FnMut(&'a [u8], Value<'a>),
) -> Result<(), Malformed> {
    while !r.is_empty() {
        let (t, entry, rest) = tlv(r)?;
        if t != DER_SEQUENCE {
            return Err(Malformed);
        }
        let (kt, key, after) = tlv(entry)?;
        if kt != DER_UTF8 || core::str::from_utf8(key).is_err() {
            return Err(Malformed);
        }
        let (vt, vb, tail) = tlv(after)?;
        if !tail.is_empty() {
            return Err(Malformed);
        }
        f(key, der_value(vt, vb, depth)?);
        r = rest;
    }
    Ok(())
}

/// DER entitlements: `[APPLICATION 16] { INTEGER 1, [CONTEXT 16] dict }`.
#[derive(Clone, Copy, Debug)]
pub struct Der<'a> {
    dict: &'a [u8],
}

impl<'a> Der<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Der<'a>, Malformed> {
        let (t, body, rest) = tlv(b)?;
        if t != DER_OUTER || !rest.is_empty() {
            return Err(Malformed);
        }
        let (vt, v, rest) = tlv(body)?;
        if vt != DER_INTEGER || v != [1] {
            return Err(Malformed);
        }
        let (dt, dict, rest) = tlv(rest)?;
        if dt != DER_DICT || !rest.is_empty() {
            return Err(Malformed);
        }
        der_dict(dict, 1, |_, _| ())?;
        Ok(Der { dict })
    }

    pub fn get(&self, key: &str) -> Option<Value<'a>> {
        let mut out = None;
        let _ = der_dict(self.dict, 1, |k, v| {
            if k == key.as_bytes() && out.is_none() {
                out = Some(v);
            }
        });
        out
    }

    pub fn len(&self) -> usize {
        let mut n = 0;
        let _ = der_dict(self.dict, 1, |_, _| n += 1);
        n
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---------------------------------------------------------------- XML

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok<'a> {
    Open(&'a [u8]),
    Close(&'a [u8]),
    Empty(&'a [u8]),
    Text(&'a [u8]),
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

impl<'a> Lexer<'a> {
    /// Next token, skipping prolog, doctype, comments and whitespace-only text.
    fn next(&mut self) -> Result<Option<Tok<'a>>, Malformed> {
        loop {
            let rest = &self.b[self.i..];
            if rest.is_empty() {
                return Ok(None);
            }
            if rest[0] != b'<' {
                let n = rest.iter().position(|&c| c == b'<').unwrap_or(rest.len());
                let text = &rest[..n];
                self.i += n;
                if text.iter().all(|&c| is_ws(c)) {
                    continue;
                }
                return Ok(Some(Tok::Text(text)));
            }
            let (skip, end) = if rest.starts_with(b"<?") {
                (true, b"?>" as &[u8])
            } else if rest.starts_with(b"<!--") {
                (true, b"-->" as &[u8])
            } else if rest.starts_with(b"<!") {
                (true, b">" as &[u8])
            } else {
                (false, b">" as &[u8])
            };
            let close = find(rest, end).ok_or(Malformed)?;
            let inner = &rest[1..close];
            self.i += close + end.len();
            if skip {
                continue;
            }
            let name_of = |s: &'a [u8]| -> Result<&'a [u8], Malformed> {
                let n = s
                    .iter()
                    .position(|&c| is_ws(c) || c == b'/')
                    .unwrap_or(s.len());
                if n == 0 || !s[..n].iter().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(Malformed);
                }
                Ok(&s[..n])
            };
            return Ok(Some(if let Some(n) = inner.strip_prefix(b"/") {
                Tok::Close(name_of(n)?)
            } else if inner.ends_with(b"/") {
                Tok::Empty(name_of(&inner[..inner.len() - 1])?)
            } else {
                Tok::Open(name_of(inner)?)
            }));
        }
    }
}

/// Parses one value whose first token is `t`; leaves the lexer after it.
fn xml_value<'a>(lx: &mut Lexer<'a>, t: Tok<'a>, depth: usize) -> Result<Value<'a>, Malformed> {
    if depth > MAX_DEPTH {
        return Err(Malformed);
    }
    let scalar = |lx: &mut Lexer<'a>, name: &[u8]| -> Result<&'a [u8], Malformed> {
        match lx.next()? {
            Some(Tok::Close(n)) if n == name => Ok(&[]),
            Some(Tok::Text(s)) => match lx.next()? {
                Some(Tok::Close(n)) if n == name => Ok(s),
                _ => Err(Malformed),
            },
            _ => Err(Malformed),
        }
    };
    Ok(match t {
        Tok::Empty(b"true") => Value::Bool(true),
        Tok::Empty(b"false") => Value::Bool(false),
        Tok::Empty(b"string") => Value::String(&[]),
        Tok::Empty(b"array") => Value::Array,
        Tok::Empty(b"dict") => Value::Dict,
        Tok::Empty(b"data") => Value::Data,
        Tok::Open(b"string") => Value::String(scalar(lx, b"string")?),
        Tok::Open(b"integer") => {
            let s = scalar(lx, b"integer")?;
            let s = s.strip_prefix(b"-").unwrap_or(s);
            if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
                return Err(Malformed);
            }
            Value::Integer
        }
        Tok::Open(b"data") => {
            scalar(lx, b"data")?;
            Value::Data
        }
        Tok::Open(b"array") => {
            loop {
                match lx.next()?.ok_or(Malformed)? {
                    Tok::Close(b"array") => break,
                    t => {
                        xml_value(lx, t, depth + 1)?;
                    }
                }
            }
            Value::Array
        }
        Tok::Open(b"dict") => {
            xml_dict(lx, depth + 1, |_, _| ())?;
            Value::Dict
        }
        _ => return Err(Malformed),
    })
}

/// Reads `<key>k</key> value` pairs up to `</dict>`.
fn xml_dict<'a>(
    lx: &mut Lexer<'a>,
    depth: usize,
    mut f: impl FnMut(&'a [u8], Value<'a>),
) -> Result<(), Malformed> {
    loop {
        let key = match lx.next()?.ok_or(Malformed)? {
            Tok::Close(b"dict") => return Ok(()),
            Tok::Open(b"key") => match lx.next()? {
                Some(Tok::Text(k)) => {
                    if lx.next()? != Some(Tok::Close(b"key")) {
                        return Err(Malformed);
                    }
                    k
                }
                _ => return Err(Malformed),
            },
            _ => return Err(Malformed),
        };
        let t = lx.next()?.ok_or(Malformed)?;
        f(key, xml_value(lx, t, depth)?);
    }
}

/// XML entitlements: `<plist><dict>…</dict></plist>`. A trailing NUL is tolerated.
#[derive(Clone, Copy, Debug)]
pub struct Xml<'a> {
    body: &'a [u8],
}

impl<'a> Xml<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Xml<'a>, Malformed> {
        let b = b.strip_suffix(b"\0").unwrap_or(b);
        let x = Xml { body: b };
        x.walk(|_, _| ())?;
        Ok(x)
    }

    fn walk(&self, f: impl FnMut(&'a [u8], Value<'a>)) -> Result<(), Malformed> {
        let mut lx = Lexer { b: self.body, i: 0 };
        if lx.next()? != Some(Tok::Open(b"plist")) {
            return Err(Malformed);
        }
        match lx.next()? {
            Some(Tok::Open(b"dict")) => xml_dict(&mut lx, 1, f)?,
            Some(Tok::Empty(b"dict")) => {}
            _ => return Err(Malformed),
        }
        if lx.next()? != Some(Tok::Close(b"plist")) || lx.next()?.is_some() {
            return Err(Malformed);
        }
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<Value<'a>> {
        let mut out = None;
        let _ = self.walk(|k, v| {
            if k == key.as_bytes() && out.is_none() {
                out = Some(v);
            }
        });
        out
    }

    pub fn len(&self) -> usize {
        let mut n = 0;
        let _ = self.walk(|_, _| n += 1);
        n
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
