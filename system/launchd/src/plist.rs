//! Property lists: XML (`<plist version="1.0">`) and binary (`bplist00`), the two forms
//! launchd reads from LaunchDaemons, LaunchAgents and bundle Info.plist files.
//!
//! Original code written from the public format descriptions (launchd.plist(5), the
//! Apple plist DTD and the `bplist00` layout as documented in CoreFoundation's
//! open-source CFBinaryPList.c comments). Both parsers are total over any byte slice:
//! they return `Err` with a short reason and never panic. Sizes, nesting and object
//! counts are bounded so hostile input cannot exhaust memory or recurse without end.
use alloc::string::String;
use alloc::vec::Vec;

/// Deepest nesting accepted (dict/array levels).
pub const MAX_DEPTH: usize = 32;
/// Largest plist accepted.
pub const MAX_BYTES: usize = 1 << 20;
/// Most objects in one binary plist.
pub const MAX_OBJECTS: u64 = 1 << 16;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Dict(Vec<(String, Value)>),
    Array(Vec<Value>),
    String(String),
    Integer(i64),
    Real(f64),
    Bool(bool),
    Data(Vec<u8>),
    /// Seconds since 2001-01-01T00:00:00Z (XML dates are kept as text: see `DateText`).
    Date(f64),
    DateText(String),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_dict(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Dict(d) => Some(d),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }
}

/// Parse either form, chosen by the `bplist00` magic.
pub fn parse(b: &[u8]) -> Result<Value, &'static str> {
    if b.len() > MAX_BYTES {
        return Err("too_large");
    }
    if b.starts_with(b"bplist") {
        if !b.starts_with(b"bplist00") {
            return Err("bplist_version");
        }
        return parse_binary(b);
    }
    parse_xml(b)
}

// ---------------------------------------------------------------- XML

struct X<'a> {
    b: &'a [u8],
    i: usize,
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

impl<'a> X<'a> {
    fn skip_space(&mut self) {
        while self.i < self.b.len() && is_space(self.b[self.i]) {
            self.i += 1;
        }
    }
    fn starts(&self, s: &[u8]) -> bool {
        self.b[self.i..].starts_with(s)
    }
    /// Skip past the next occurrence of `end`.
    fn skip_to(&mut self, end: &[u8]) -> Result<(), &'static str> {
        let rest = &self.b[self.i..];
        let n = rest
            .windows(end.len())
            .position(|w| w == end)
            .ok_or("xml_unterminated")?;
        self.i += n + end.len();
        Ok(())
    }
    /// Skip whitespace, comments, processing instructions and the DOCTYPE.
    fn skip_misc(&mut self) -> Result<(), &'static str> {
        loop {
            self.skip_space();
            if self.starts(b"<!--") {
                self.skip_to(b"-->")?;
            } else if self.starts(b"<?") {
                self.skip_to(b"?>")?;
            } else if self.starts(b"<!DOCTYPE") {
                self.skip_to(b">")?;
            } else {
                return Ok(());
            }
        }
    }
    /// Read a tag `<name attrs>` / `</name>` / `<name/>`. Returns (name, closing, empty).
    fn tag(&mut self) -> Result<(&'a [u8], bool, bool), &'static str> {
        self.skip_misc()?;
        if self.i >= self.b.len() || self.b[self.i] != b'<' {
            return Err("xml_expected_tag");
        }
        self.i += 1;
        let closing = self.i < self.b.len() && self.b[self.i] == b'/';
        if closing {
            self.i += 1;
        }
        let start = self.i;
        while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric()) {
            self.i += 1;
        }
        let name = &self.b[start..self.i];
        if name.is_empty() {
            return Err("xml_bad_tag");
        }
        // Attributes are skipped (only <plist version=...> carries any).
        let mut quote = 0u8;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            self.i += 1;
        }
        if self.i >= self.b.len() {
            return Err("xml_unterminated");
        }
        let empty = self.b[self.i - 1] == b'/' && quote == 0;
        self.i += 1;
        if closing && empty {
            return Err("xml_bad_tag");
        }
        Ok((name, closing, empty))
    }
    /// Text up to the next `<`, entity-decoded.
    fn text(&mut self) -> Result<String, &'static str> {
        let start = self.i;
        while self.i < self.b.len() && self.b[self.i] != b'<' {
            self.i += 1;
        }
        decode_entities(&self.b[start..self.i])
    }
    fn close(&mut self, name: &[u8]) -> Result<(), &'static str> {
        let (n, closing, _) = self.tag()?;
        if !closing || n != name {
            return Err("xml_mismatched_close");
        }
        Ok(())
    }
    /// One value whose open tag has been read.
    fn value(&mut self, name: &[u8], empty: bool, depth: usize) -> Result<Value, &'static str> {
        if depth > MAX_DEPTH {
            return Err("too_deep");
        }
        match name {
            b"true" | b"false" => {
                if !empty {
                    self.close(name)?;
                }
                Ok(Value::Bool(name == b"true"))
            }
            b"dict" => {
                let mut d: Vec<(String, Value)> = Vec::new();
                if empty {
                    return Ok(Value::Dict(d));
                }
                loop {
                    let (n, closing, e) = self.tag()?;
                    if closing {
                        if n != b"dict" {
                            return Err("xml_mismatched_close");
                        }
                        return Ok(Value::Dict(d));
                    }
                    if n != b"key" {
                        return Err("xml_dict_expected_key");
                    }
                    let k = if e {
                        String::new()
                    } else {
                        let k = self.text()?;
                        self.close(b"key")?;
                        k
                    };
                    let (vn, vc, ve) = self.tag()?;
                    if vc {
                        return Err("xml_dict_missing_value");
                    }
                    let v = self.value(vn, ve, depth + 1)?;
                    // CoreFoundation keeps the last of duplicate keys.
                    if let Some(slot) = d.iter_mut().find(|(kk, _)| *kk == k) {
                        slot.1 = v;
                    } else {
                        d.push((k, v));
                    }
                }
            }
            b"array" => {
                let mut a = Vec::new();
                if empty {
                    return Ok(Value::Array(a));
                }
                loop {
                    let (n, closing, e) = self.tag()?;
                    if closing {
                        if n != b"array" {
                            return Err("xml_mismatched_close");
                        }
                        return Ok(Value::Array(a));
                    }
                    a.push(self.value(n, e, depth + 1)?);
                }
            }
            b"string" | b"integer" | b"real" | b"data" | b"date" => {
                let t = if empty {
                    String::new()
                } else {
                    let t = self.text()?;
                    self.close(name)?;
                    t
                };
                match name {
                    b"string" => Ok(Value::String(t)),
                    b"integer" => parse_int(t.trim()).map(Value::Integer),
                    b"real" => t
                        .trim()
                        .parse::<f64>()
                        .map(Value::Real)
                        .map_err(|_| "xml_bad_real"),
                    b"data" => base64(t.as_bytes()).map(Value::Data),
                    _ => Ok(Value::DateText(String::from(t.trim()))),
                }
            }
            _ => Err("xml_unknown_element"),
        }
    }
}

fn parse_int(t: &str) -> Result<i64, &'static str> {
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let v = if let Some(h) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        u64::from_str_radix(h, 16)
    } else {
        digits.parse::<u64>()
    }
    .map_err(|_| "xml_bad_integer")?;
    if neg {
        if v > 1u64 << 63 {
            return Err("xml_bad_integer");
        }
        Ok((v as i64).wrapping_neg())
    } else {
        // Unsigned 64-bit values above i64::MAX are kept as their bit pattern.
        Ok(v as i64)
    }
}

fn decode_entities(b: &[u8]) -> Result<String, &'static str> {
    let s = core::str::from_utf8(b).map_err(|_| "xml_not_utf8")?;
    if !s.contains('&') {
        return Ok(String::from(s));
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p + 1..];
        let e = rest.find(';').ok_or("xml_bad_entity")?;
        let name = &rest[..e];
        rest = &rest[e + 1..];
        let c = match name {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n =
                    if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        u32::from_str_radix(h, 16)
                    } else if let Some(d) = name.strip_prefix('#') {
                        d.parse::<u32>()
                    } else {
                        return Err("xml_bad_entity");
                    }
                    .map_err(|_| "xml_bad_entity")?;
                char::from_u32(n).ok_or("xml_bad_entity")?
            }
        };
        out.push(c);
    }
    out.push_str(rest);
    Ok(out)
}

fn base64(t: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    let (mut acc, mut bits, mut pad) = (0u32, 0u32, 0usize);
    for &c in t {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            c if is_space(c) => continue,
            _ => return Err("xml_bad_base64"),
        };
        if pad != 0 {
            return Err("xml_bad_base64");
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if pad > 2 {
        return Err("xml_bad_base64");
    }
    Ok(out)
}

pub fn parse_xml(b: &[u8]) -> Result<Value, &'static str> {
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(b);
    let mut x = X { b, i: 0 };
    let (name, closing, empty) = x.tag()?;
    if closing || name != b"plist" || empty {
        return Err("xml_no_plist");
    }
    let (n, c, e) = x.tag()?;
    if c {
        return Err("xml_empty_plist");
    }
    let v = x.value(n, e, 0)?;
    x.close(b"plist")?;
    x.skip_misc()?;
    if x.i != b.len() {
        return Err("xml_trailing");
    }
    Ok(v)
}

// ---------------------------------------------------------------- binary

struct Bin<'a> {
    b: &'a [u8],
    off_size: usize,
    ref_size: usize,
    n: u64,
    table: usize,
    /// Objects still allowed to be decoded: shared references cannot blow up.
    budget: core::cell::Cell<u64>,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, &c| (a << 8) | u64::from(c))
}

impl Bin<'_> {
    fn slice(&self, at: usize, len: usize) -> Result<&[u8], &'static str> {
        let end = at.checked_add(len).ok_or("bplist_range")?;
        // Objects live between the header and the offset table.
        if at < 8 || end > self.table {
            return Err("bplist_range");
        }
        Ok(&self.b[at..end])
    }
    fn offset(&self, obj: u64) -> Result<usize, &'static str> {
        if obj >= self.n {
            return Err("bplist_ref");
        }
        let at = self.table + obj as usize * self.off_size;
        Ok(be(&self.b[at..at + self.off_size]) as usize)
    }
    /// Count after a marker whose low nibble is `low`, and where the payload starts.
    fn count(&self, at: usize, low: u8) -> Result<(usize, usize), &'static str> {
        if low != 0xF {
            return Ok((low as usize, at + 1));
        }
        let m = self.slice(at + 1, 1)?[0];
        if m >> 4 != 0x1 || m & 0xF > 3 {
            return Err("bplist_count");
        }
        let w = 1usize << (m & 0xF);
        let v = be(self.slice(at + 2, w)?);
        if v > MAX_BYTES as u64 {
            return Err("bplist_count");
        }
        Ok((v as usize, at + 2 + w))
    }
    fn refs(&self, at: usize, n: usize) -> Result<Vec<u64>, &'static str> {
        let len = n.checked_mul(self.ref_size).ok_or("bplist_range")?;
        let s = self.slice(at, len)?;
        Ok(s.chunks(self.ref_size).map(be).collect())
    }
    fn object(&self, obj: u64, depth: usize, path: &mut Vec<u64>) -> Result<Value, &'static str> {
        if depth > MAX_DEPTH {
            return Err("too_deep");
        }
        if path.contains(&obj) {
            return Err("bplist_cycle");
        }
        let left = self.budget.get();
        if left == 0 {
            return Err("bplist_too_many");
        }
        self.budget.set(left - 1);
        let at = self.offset(obj)?;
        let m = self.slice(at, 1)?[0];
        let (hi, low) = (m >> 4, m & 0xF);
        match hi {
            0x0 => match m {
                0x08 => Ok(Value::Bool(false)),
                0x09 => Ok(Value::Bool(true)),
                _ => Err("bplist_marker"),
            },
            0x1 => {
                if low > 3 {
                    return Err("bplist_int");
                }
                let w = 1usize << low;
                let v = be(self.slice(at + 1, w)?);
                // 1, 2 and 4-byte integers are unsigned; 8-byte ones are signed.
                Ok(Value::Integer(v as i64))
            }
            0x2 => match low {
                2 => Ok(Value::Real(f64::from(f32::from_bits(
                    be(self.slice(at + 1, 4)?) as u32,
                )))),
                3 => Ok(Value::Real(f64::from_bits(be(self.slice(at + 1, 8)?)))),
                _ => Err("bplist_real"),
            },
            0x3 if m == 0x33 => Ok(Value::Date(f64::from_bits(be(self.slice(at + 1, 8)?)))),
            0x4 => {
                let (n, p) = self.count(at, low)?;
                Ok(Value::Data(self.slice(p, n)?.to_vec()))
            }
            0x5 => {
                let (n, p) = self.count(at, low)?;
                let s = self.slice(p, n)?;
                if !s.is_ascii() {
                    return Err("bplist_ascii");
                }
                Ok(Value::String(String::from(
                    core::str::from_utf8(s).unwrap_or(""),
                )))
            }
            0x6 => {
                let (n, p) = self.count(at, low)?;
                let s = self.slice(p, n.checked_mul(2).ok_or("bplist_range")?)?;
                let units = s.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
                let mut out = String::new();
                for c in char::decode_utf16(units) {
                    out.push(c.map_err(|_| "bplist_utf16")?);
                }
                Ok(Value::String(out))
            }
            0xA => {
                let (n, p) = self.count(at, low)?;
                let refs = self.refs(p, n)?;
                path.push(obj);
                let mut a = Vec::with_capacity(n);
                for r in refs {
                    a.push(self.object(r, depth + 1, path)?);
                }
                path.pop();
                Ok(Value::Array(a))
            }
            0xD => {
                let (n, p) = self.count(at, low)?;
                let refs = self.refs(p, n.checked_mul(2).ok_or("bplist_range")?)?;
                path.push(obj);
                let mut d: Vec<(String, Value)> = Vec::with_capacity(n);
                for i in 0..n {
                    let Value::String(k) = self.object(refs[i], depth + 1, path)? else {
                        return Err("bplist_dict_key");
                    };
                    let v = self.object(refs[n + i], depth + 1, path)?;
                    if let Some(slot) = d.iter_mut().find(|(kk, _)| *kk == k) {
                        slot.1 = v;
                    } else {
                        d.push((k, v));
                    }
                }
                path.pop();
                Ok(Value::Dict(d))
            }
            _ => Err("bplist_marker"),
        }
    }
}

pub fn parse_binary(b: &[u8]) -> Result<Value, &'static str> {
    if b.len() < 8 + 32 || !b.starts_with(b"bplist00") {
        return Err("bplist_short");
    }
    let t = &b[b.len() - 32..];
    let off_size = t[6] as usize;
    let ref_size = t[7] as usize;
    let n = be(&t[8..16]);
    let top = be(&t[16..24]);
    let table = be(&t[24..32]);
    if !matches!(off_size, 1 | 2 | 4 | 8) || !matches!(ref_size, 1 | 2 | 4 | 8) {
        return Err("bplist_trailer");
    }
    if n == 0 || n > MAX_OBJECTS || top >= n {
        return Err("bplist_trailer");
    }
    let table_end = (table as u128) + (n as u128) * (off_size as u128);
    if table < 8 || table_end > (b.len() - 32) as u128 {
        return Err("bplist_trailer");
    }
    let bin = Bin {
        b,
        off_size,
        ref_size,
        n,
        table: table as usize,
        budget: core::cell::Cell::new(MAX_OBJECTS),
    };
    bin.object(top, 0, &mut Vec::new())
}
