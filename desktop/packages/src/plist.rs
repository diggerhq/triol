//! XML property lists (Apple's public `PropertyList-1.0` DTD), parsed and fully validated
//! without allocation. A [`Plist`] keeps the document and the root's byte range; navigation
//! re-reads the already validated bytes. Binary (`bplist00`) and OpenStep plists are
//! reported as unsupported, not parsed.
//!
//! Accepted: an optional `<?xml?>` declaration (UTF-8 only), an optional `<!DOCTYPE>` without
//! an internal subset, one `<plist>` (optionally `version="1.0"`) holding one value. Values:
//! `dict` (unique keys), `array`, `string`, `data` (base64), `date` (`YYYY-MM-DDTHH:MM:SSZ`),
//! `integer` (i64 or u64 range), `real`, `true`, `false`. Text may use the five predefined
//! entities and numeric character references. No comments, CDATA, processing instructions
//! in the body, namespaces or other attributes. Nesting is limited to [`MAX_DEPTH`].
use crate::{Error, Result};

/// Deepest container nesting accepted.
pub const MAX_DEPTH: usize = 32;
/// Most entries accepted in one dict (duplicate checking is quadratic).
pub const MAX_KEYS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dict,
    Array,
    String,
    Data,
    Date,
    Integer,
    Real,
    True,
    False,
}

/// A validated value: its kind and the byte range of its content (between the tags).
#[derive(Clone, Copy, Debug)]
pub struct Node<'a> {
    doc: &'a [u8],
    start: usize,
    end: usize,
    kind: Kind,
}

/// A whole validated document.
#[derive(Clone, Copy, Debug)]
pub struct Plist<'a> {
    root: Node<'a>,
}

fn bad(what: &'static str) -> Error {
    Error::Plist(what)
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

struct P<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.d.len() && is_ws(self.d[self.i]) {
            self.i += 1;
        }
    }
    fn starts(&self, s: &[u8]) -> bool {
        self.d[self.i..].starts_with(s)
    }
    fn eat(&mut self, s: &[u8]) -> bool {
        if self.starts(s) {
            self.i += s.len();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &[u8], what: &'static str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(bad(what))
        }
    }
    /// Position of the next `needle` at or after `i`.
    fn find(&self, needle: &[u8]) -> Option<usize> {
        self.d[self.i..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|p| self.i + p)
    }
    /// Reject markup the subset does not take, wherever a tag may start.
    fn markup_check(&self) -> Result<()> {
        if self.starts(b"<!--") {
            return Err(Error::Unsupported("plist comment"));
        }
        if self.starts(b"<![CDATA[") {
            return Err(Error::Unsupported("plist cdata"));
        }
        if self.starts(b"<?") {
            return Err(Error::Unsupported("plist processing instruction"));
        }
        Ok(())
    }

    /// Opening tag: returns (name, empty-element?).
    fn open(&mut self) -> Result<(&'a [u8], bool)> {
        self.markup_check()?;
        self.expect(b"<", "expected element")?;
        let s = self.i;
        while self.i < self.d.len() && self.d[self.i].is_ascii_lowercase() {
            self.i += 1;
        }
        let name = &self.d[s..self.i];
        if name.is_empty() {
            return Err(bad("expected element"));
        }
        if self.eat(b"/>") {
            Ok((name, true))
        } else if self.eat(b">") {
            Ok((name, false))
        } else {
            Err(bad("attribute or bad tag"))
        }
    }

    fn close(&mut self, name: &[u8]) -> Result<()> {
        self.expect(b"</", "expected end tag")?;
        self.expect(name, "mismatched end tag")?;
        self.expect(b">", "mismatched end tag")
    }

    /// Text content up to the next `<`, then that element's end tag.
    fn text(&mut self, name: &[u8]) -> Result<(usize, usize)> {
        let s = self.i;
        let e = self.find(b"<").ok_or(bad("unterminated text"))?;
        self.i = e;
        self.markup_check()?;
        self.close(name)?;
        check_text(&self.d[s..e])?;
        Ok((s, e))
    }

    fn value<const LIMIT: usize>(&mut self, depth: usize, manifest_root: bool) -> Result<Node<'a>> {
        if depth >= MAX_DEPTH {
            return Err(bad("depth"));
        }
        let (name, empty) = self.open()?;
        let kind = match name {
            b"dict" => Kind::Dict,
            b"array" => Kind::Array,
            b"string" => Kind::String,
            b"data" => Kind::Data,
            b"date" => Kind::Date,
            b"integer" => Kind::Integer,
            b"real" => Kind::Real,
            b"true" => Kind::True,
            b"false" => Kind::False,
            b"key" => return Err(bad("key outside dict")),
            _ => return Err(bad("unknown element")),
        };
        let start = self.i;
        let node = |end| Node {
            doc: self.d,
            start,
            end,
            kind,
        };
        if empty {
            return match kind {
                Kind::Dict | Kind::Array | Kind::String | Kind::Data | Kind::True | Kind::False => {
                    Ok(node(start))
                }
                _ => Err(bad("empty scalar")),
            };
        }
        match kind {
            Kind::Dict => {
                let mut keys = [(0usize, 0usize); LIMIT];
                let mut n = 0;
                loop {
                    self.ws();
                    if self.starts(b"</") {
                        let end = self.i;
                        self.close(name)?;
                        return Ok(node(end));
                    }
                    let (kn, kempty) = self.open()?;
                    if kn != b"key" {
                        return Err(bad("dict entry without key"));
                    }
                    let k = if kempty {
                        (self.i, self.i)
                    } else {
                        self.text(b"key")?
                    };
                    // LIMIT=0 is used only to iterate a previously validated document.
                    if LIMIT != 0 {
                        for &(a, b) in &keys[..n] {
                            if text_eq(&self.d[a..b], &self.d[k.0..k.1]) {
                                return Err(bad("duplicate key"));
                            }
                        }
                        if n == LIMIT {
                            return Err(Error::Capacity("plist dict keys"));
                        }
                        keys[n] = k;
                        n += 1;
                    }
                    self.ws();
                    if self.starts(b"</") {
                        return Err(bad("key without value"));
                    }
                    // Only the two direct manifest dictionaries get a larger
                    // key table. Descendants always revert to the normal bound.
                    let key = &self.d[k.0..k.1];
                    if manifest_root && (text_eq(key, b"files") || text_eq(key, b"files2")) {
                        self.value::<1024>(depth + 1, false)?;
                    } else if LIMIT == 0 {
                        self.value::<0>(depth + 1, false)?;
                    } else {
                        self.value::<MAX_KEYS>(depth + 1, false)?;
                    }
                }
            }
            Kind::Array => loop {
                self.ws();
                if self.starts(b"</") {
                    let end = self.i;
                    self.close(name)?;
                    return Ok(node(end));
                }
                if LIMIT == 0 {
                    self.value::<0>(depth + 1, false)?;
                } else {
                    self.value::<MAX_KEYS>(depth + 1, false)?;
                }
            },
            Kind::True | Kind::False => {
                let end = self.i;
                self.close(name)?;
                Ok(node(end))
            }
            _ => {
                let (s, e) = self.text(name)?;
                let t = &self.d[s..e];
                match kind {
                    Kind::Integer => check_integer(t)?,
                    Kind::Real => check_real(t)?,
                    Kind::Date => check_date(t)?,
                    Kind::Data => {
                        base64_len(t)?;
                    }
                    _ => {}
                }
                Ok(node(e))
            }
        }
    }
}

/// One character of validated-or-not text at `i`: (char, next index).
fn next_char(t: &[u8], i: usize) -> Result<Option<(char, usize)>> {
    if i >= t.len() {
        return Ok(None);
    }
    if t[i] != b'&' {
        // The whole document was checked as UTF-8; find this scalar's length.
        let n = match t[i] {
            0x00..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        };
        let s =
            core::str::from_utf8(t.get(i..i + n).ok_or(bad("utf8"))?).map_err(|_| bad("utf8"))?;
        let c = s.chars().next().ok_or(bad("utf8"))?;
        if c == '\0' {
            return Err(bad("nul character"));
        }
        return Ok(Some((c, i + n)));
    }
    let semi = t[i..]
        .iter()
        .position(|&b| b == b';')
        .ok_or(bad("entity"))?
        + i;
    let name = &t[i + 1..semi];
    let c = match name {
        b"amp" => '&',
        b"lt" => '<',
        b"gt" => '>',
        b"quot" => '"',
        b"apos" => '\'',
        _ if name.len() > 1 && name[0] == b'#' => {
            let (digits, radix) = if name[1] == b'x' {
                (&name[2..], 16)
            } else {
                (&name[1..], 10)
            };
            if digits.is_empty() || digits.len() > 6 {
                return Err(bad("entity"));
            }
            let mut v: u32 = 0;
            for &d in digits {
                v = v * radix + (d as char).to_digit(radix).ok_or(bad("entity"))?;
            }
            match char::from_u32(v) {
                Some(c) if c != '\0' => c,
                _ => return Err(bad("entity")),
            }
        }
        _ => return Err(bad("entity")),
    };
    Ok(Some((c, semi + 1)))
}

fn check_text(t: &[u8]) -> Result<()> {
    let mut i = 0;
    while let Some((_, n)) = next_char(t, i)? {
        i = n;
    }
    Ok(())
}

/// Decoded comparison of two raw text ranges (both already validated).
fn text_eq(a: &[u8], b: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    loop {
        match (next_char(a, i), next_char(b, j)) {
            (Ok(None), Ok(None)) => return true,
            (Ok(Some((x, ni))), Ok(Some((y, nj)))) if x == y => {
                i = ni;
                j = nj;
            }
            _ => return false,
        }
    }
}

fn check_integer(t: &[u8]) -> Result<()> {
    let (neg, digits) = match t.first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if digits.is_empty() || digits.len() > 20 || !digits.iter().all(u8::is_ascii_digit) {
        return Err(bad("integer"));
    }
    let mut v: u128 = 0;
    for &d in digits {
        v = v * 10 + u128::from(d - b'0');
    }
    let max = if neg {
        1u128 << 63
    } else {
        u128::from(u64::MAX)
    };
    if v > max {
        return Err(bad("integer range"));
    }
    Ok(())
}

fn check_real(t: &[u8]) -> Result<()> {
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < t.len() && t[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    if i < t.len() && (t[i] == b'-' || t[i] == b'+') {
        i += 1;
    }
    let mut n = digits(&mut i);
    if i < t.len() && t[i] == b'.' {
        i += 1;
        n += digits(&mut i);
    }
    if n == 0 {
        return Err(bad("real"));
    }
    if i < t.len() && (t[i] == b'e' || t[i] == b'E') {
        i += 1;
        if i < t.len() && (t[i] == b'-' || t[i] == b'+') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return Err(bad("real"));
        }
    }
    if i != t.len() {
        return Err(bad("real"));
    }
    Ok(())
}

fn check_date(t: &[u8]) -> Result<()> {
    // YYYY-MM-DDTHH:MM:SSZ
    let pat = b"dddd-dd-ddTdd:dd:ddZ";
    if t.len() != pat.len() {
        return Err(bad("date"));
    }
    for (c, p) in t.iter().zip(pat) {
        let ok = if *p == b'd' {
            c.is_ascii_digit()
        } else {
            c == p
        };
        if !ok {
            return Err(bad("date"));
        }
    }
    let num = |a: usize, b: usize| {
        t[a..b]
            .iter()
            .fold(0u32, |v, d| v * 10 + u32::from(d - b'0'))
    };
    let (mo, d, h, mi, s) = (num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19));
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return Err(bad("date"));
    }
    Ok(())
}

fn b64(c: u8) -> Option<u8> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    })
}

/// Decoded length of base64 text with embedded whitespace; checks alphabet and padding.
fn base64_len(t: &[u8]) -> Result<usize> {
    let (mut n, mut pad) = (0usize, 0usize);
    for &c in t {
        if is_ws(c) {
            continue;
        }
        if c == b'=' {
            pad += 1;
        } else if pad > 0 || b64(c).is_none() {
            return Err(bad("base64"));
        }
        n += 1;
    }
    if n % 4 != 0 || pad > 2 {
        return Err(bad("base64"));
    }
    Ok(n / 4 * 3 - pad)
}

fn base64_decode(t: &[u8], out: &mut [u8]) -> Result<usize> {
    let len = base64_len(t)?;
    if len > out.len() {
        return Err(Error::Capacity("plist data"));
    }
    let (mut acc, mut bits, mut o) = (0u32, 0u32, 0usize);
    for &c in t {
        if let Some(v) = b64(c) {
            acc = (acc << 6) | u32::from(v);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                if o < len {
                    out[o] = (acc >> bits) as u8;
                }
                o += 1;
            }
        }
    }
    Ok(len)
}

impl<'a> Plist<'a> {
    /// Validate a whole document.
    pub fn parse(doc: &'a [u8]) -> Result<Plist<'a>> {
        Self::bounded(doc, false)
    }

    /// Host resource manifests may have 1024 keys in the root's `files`
    /// and `files2` dictionaries. Every other dictionary retains MAX_KEYS.
    pub fn parse_manifest(doc: &'a [u8]) -> Result<Plist<'a>> {
        Self::bounded(doc, true)
    }

    fn bounded(doc: &'a [u8], manifest_root: bool) -> Result<Plist<'a>> {
        if doc.starts_with(b"bplist") {
            return Err(Error::Unsupported("binary plist"));
        }
        if doc.starts_with(b"\xef\xbb\xbf") {
            return Err(Error::Unsupported("plist byte order mark"));
        }
        if core::str::from_utf8(doc).is_err() {
            return Err(bad("utf8"));
        }
        let mut p = P { d: doc, i: 0 };
        p.ws();
        if p.starts(b"<?xml") {
            let end = p.find(b"?>").ok_or(bad("xml declaration"))?;
            let decl = &doc[p.i..end];
            if let Some(at) = decl.windows(8).position(|w| w == b"encoding") {
                let rest = &decl[at + 8..];
                let q = rest
                    .iter()
                    .position(|&b| b == b'"' || b == b'\'')
                    .ok_or(bad("xml declaration"))?;
                let enc = &rest[q + 1..];
                let ok = enc.len() >= 6
                    && enc[..5].eq_ignore_ascii_case(b"utf-8")
                    && (enc[5] == b'"' || enc[5] == b'\'');
                if !ok {
                    return Err(Error::Unsupported("plist encoding"));
                }
            }
            p.i = end + 2;
            p.ws();
        }
        if p.eat(b"<!DOCTYPE") {
            let end = p.find(b">").ok_or(bad("doctype"))?;
            if doc[p.i..end].contains(&b'[') {
                return Err(Error::Unsupported("doctype internal subset"));
            }
            p.i = end + 1;
            p.ws();
        }
        p.markup_check()?;
        p.expect(b"<plist", "no plist element")?;
        p.ws();
        if p.eat(b"version=") {
            if !(p.eat(b"\"1.0\"") || p.eat(b"'1.0'")) {
                return Err(Error::Unsupported("plist version"));
            }
            p.ws();
        }
        p.expect(b">", "plist attribute")?;
        p.ws();
        let root = p.value::<MAX_KEYS>(0, manifest_root)?;
        p.ws();
        p.close(b"plist")?;
        p.ws();
        if p.i != doc.len() {
            return Err(bad("trailing content"));
        }
        Ok(Plist { root })
    }

    pub fn root(&self) -> Node<'a> {
        self.root
    }
}

/// Entries of a dict or elements of an array.
pub struct Items<'a> {
    p: P<'a>,
    end: usize,
    dict: bool,
}

impl<'a> Iterator for Items<'a> {
    /// For a dict: (Some(key node), value). For an array: (None, value).
    type Item = (Option<Node<'a>>, Node<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        self.p.ws();
        if self.p.i >= self.end {
            return None;
        }
        // Content was validated by Plist::parse; errors here cannot occur.
        let key = if self.dict {
            let (_, empty) = self.p.open().ok()?;
            let s = self.p.i;
            let e = if empty {
                s
            } else {
                self.p.text(b"key").ok()?.1
            };
            self.p.ws();
            Some(Node {
                doc: self.p.d,
                start: s,
                end: e,
                kind: Kind::String,
            })
        } else {
            None
        };
        let v = self.p.value::<0>(0, false).ok()?;
        Some((key, v))
    }
}

impl<'a> Node<'a> {
    pub fn kind(&self) -> Kind {
        self.kind
    }

    fn raw(&self) -> &'a [u8] {
        &self.doc[self.start..self.end]
    }

    /// Dict entries or array elements (empty for scalars).
    pub fn items(&self) -> Items<'a> {
        let (i, end) = match self.kind {
            Kind::Dict | Kind::Array => (self.start, self.end),
            _ => (self.end, self.end),
        };
        Items {
            p: P { d: self.doc, i },
            end,
            dict: self.kind == Kind::Dict,
        }
    }

    /// Value for `key` in a dict.
    pub fn get(&self, key: &str) -> Option<Node<'a>> {
        if self.kind != Kind::Dict {
            return None;
        }
        self.items()
            .find(|(k, _)| k.is_some_and(|k| k.text_is(key)))
            .map(|(_, v)| v)
    }

    /// Decoded text of a string or key equals `s`.
    pub fn text_is(&self, s: &str) -> bool {
        if self.kind != Kind::String {
            return false;
        }
        let (t, mut i) = (self.raw(), 0);
        let mut want = s.chars();
        loop {
            match (next_char(t, i), want.next()) {
                (Ok(None), None) => return true,
                (Ok(Some((c, n))), Some(w)) if c == w => i = n,
                _ => return false,
            }
        }
    }

    /// Decoded text of a string, written into `buf`.
    pub fn text<'b>(&self, buf: &'b mut [u8]) -> Result<&'b str> {
        if self.kind != Kind::String {
            return Err(bad("not a string"));
        }
        let (t, mut i, mut o) = (self.raw(), 0, 0);
        while let Some((c, n)) = next_char(t, i)? {
            let l = c.len_utf8();
            if o + l > buf.len() {
                return Err(Error::Capacity("plist string"));
            }
            c.encode_utf8(&mut buf[o..o + l]);
            o += l;
            i = n;
        }
        core::str::from_utf8(&buf[..o]).map_err(|_| bad("utf8"))
    }

    /// Decoded bytes of a data value, written into `buf`.
    pub fn data<'b>(&self, buf: &'b mut [u8]) -> Result<&'b [u8]> {
        if self.kind != Kind::Data {
            return Err(bad("not data"));
        }
        let n = base64_decode(self.raw(), buf)?;
        Ok(&buf[..n])
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.kind {
            Kind::True => Some(true),
            Kind::False => Some(false),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>A&amp;B</key><string>x &lt; y &#x41;</string>
  <key>n</key><integer>-12</integer>
  <key>list</key><array><true/><false/><real>1.5e3</real><date>2027-01-01T00:00:00Z</date><dict/></array>
  <key>d</key><data>aGVs
  bG8=</data>
  <key>e</key><string/>
</dict>
</plist>
"#;

    #[test]
    fn large_manifest_is_opt_in_and_checks_duplicates() {
        let mut entries = String::new();
        for n in 0..1024 {
            entries.push_str(&format!("<key>{n}</key><true/>"));
        }
        for count in [256, 257] {
            let keys = entries
                .split_inclusive("<true/>")
                .take(count)
                .collect::<String>();
            let bounded = format!("<plist><dict>{keys}</dict></plist>");
            assert_eq!(Plist::parse(bounded.as_bytes()).is_ok(), count == 256);
            assert_eq!(
                Plist::parse_manifest(bounded.as_bytes()).is_ok(),
                count == 256
            );
        }
        let manifest = |extra: &str| {
            format!("<plist><dict><key>files2</key><dict>{entries}{extra}</dict></dict></plist>")
        };
        let doc = manifest("");
        assert!(Plist::parse(doc.as_bytes()).is_err());
        let root = Plist::parse_manifest(doc.as_bytes()).unwrap().root();
        assert_eq!(root.get("files2").unwrap().items().count(), 1024);
        assert!(Plist::parse_manifest(manifest("<key>1024</key><true/>").as_bytes()).is_err());
        assert!(Plist::parse_manifest(doc.replace("files2", "files").as_bytes()).is_ok());
        assert!(Plist::parse_manifest(doc.replace("files2", "rules2").as_bytes()).is_err());
        let nested = format!("<plist><dict><key>files2</key><dict><key>child</key><dict>{entries}</dict></dict></dict></plist>");
        assert!(Plist::parse_manifest(nested.as_bytes()).is_err());
        let dup = doc.replace("<key>1023</key>", "<key>&#48;</key>");
        assert!(Plist::parse_manifest(dup.as_bytes()).is_err());
    }

    #[test]
    fn parses_and_navigates() {
        let p = Plist::parse(DOC.as_bytes()).unwrap();
        let r = p.root();
        assert_eq!(r.kind(), Kind::Dict);
        let mut b = [0u8; 64];
        // The raw key contains an entity; lookup is on decoded text.
        let mut keys = 0;
        for (k, _) in r.items() {
            keys += 1;
            assert!(k.is_some());
        }
        assert_eq!(keys, 5);
        let (k0, v0) = r.items().next().unwrap();
        assert_eq!(k0.unwrap().text(&mut b).unwrap(), "A&B");
        assert_eq!(v0.text(&mut b).unwrap(), "x < y A");
        assert_eq!(r.get("n").unwrap().kind(), Kind::Integer);
        assert_eq!(r.get("list").unwrap().items().count(), 5);
        assert_eq!(r.get("d").unwrap().data(&mut b).unwrap(), b"hello");
        assert_eq!(r.get("e").unwrap().text(&mut b).unwrap(), "");
        assert!(r.get("missing").is_none());
    }

    fn err(s: &str) -> Error {
        Plist::parse(s.as_bytes()).unwrap_err()
    }
    fn wrap(s: &str) -> String {
        format!("<plist version=\"1.0\">{s}</plist>")
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(
            err(&wrap(
                "<dict><key>a</key><string>1</string><key>a</key><true/></dict>"
            )),
            Error::Plist("duplicate key")
        );
        assert_eq!(
            err(&wrap("<dict><key>a</key></dict>")),
            Error::Plist("key without value")
        );
        assert_eq!(
            err(&wrap("<dict><string>a</string></dict>")),
            Error::Plist("dict entry without key")
        );
        assert_eq!(
            err(&wrap("<string>a</strin>")),
            Error::Plist("mismatched end tag")
        );
        assert_eq!(
            err(&wrap("<string>a &bogus; b</string>")),
            Error::Plist("entity")
        );
        assert_eq!(
            err(&wrap("<integer>99999999999999999999</integer>")),
            Error::Plist("integer range")
        );
        assert_eq!(err(&wrap("<integer>1x</integer>")), Error::Plist("integer"));
        assert_eq!(err(&wrap("<data>abc</data>")), Error::Plist("base64"));
        assert_eq!(
            err(&wrap("<date>2027-13-01T00:00:00Z</date>")),
            Error::Plist("date")
        );
        assert_eq!(err(&wrap("<foo/>")), Error::Plist("unknown element"));
        assert_eq!(err(&wrap("<integer/>")), Error::Plist("empty scalar"));
        assert_eq!(
            err(&wrap("<true/><true/>")),
            Error::Plist("expected end tag")
        );
        assert_eq!(
            err("<plist><true/></plist>junk"),
            Error::Plist("trailing content")
        );
        assert_eq!(err("<plist><dict>"), Error::Plist("expected element"));
        assert_eq!(err("<plist>"), Error::Plist("expected element"));
        assert_eq!(
            err(&wrap("<string a=\"1\">x</string>")),
            Error::Plist("attribute or bad tag")
        );
        assert_eq!(err("bplist00\0\0"), Error::Unsupported("binary plist"));
        assert_eq!(
            err(&wrap("<!-- c --><true/>")),
            Error::Unsupported("plist comment")
        );
        assert_eq!(
            err("<?xml version=\"1.0\" encoding=\"UTF-16\"?><plist><true/></plist>"),
            Error::Unsupported("plist encoding")
        );
        assert_eq!(
            Plist::parse(b"<plist><string>\xff</string></plist>").unwrap_err(),
            Error::Plist("utf8")
        );
        let deep = wrap(&"<array>".repeat(40));
        assert_eq!(err(&deep), Error::Plist("depth"));
    }
}
