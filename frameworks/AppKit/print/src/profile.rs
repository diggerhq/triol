//! Reference profile of a printed PDF and a tolerance grader. Reads classic
//! cross-reference tables and unfiltered content streams; anything else is
//! reported as unsupported, never guessed.
use crate::win_ansi_char;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub const MEDIA_TOL: f64 = 0.5;
pub const TEXT_TOL: f64 = 2.0;
const MAX_OBJECTS: usize = 100_000;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub s: String,
    pub x: f64,
    pub y: f64,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageProfile {
    pub media: [f64; 4],
    pub text: Vec<Text>,
    pub fills: usize,
    pub strokes: usize,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub pages: Vec<PageProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Malformed(&'static str),
    /// A real PDF feature this reader does not handle yet (what, T0 style).
    Unsupported(&'static str),
}

// ---------------------------------------------------------------- objects

#[derive(Debug, Clone, PartialEq)]
enum Obj {
    Null,
    Num(f64),
    Bool,
    Name(String),
    Str(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(BTreeMap<String, Obj>),
    Ref(usize),
    Op(String),
}
impl Obj {
    fn get(&self, k: &str) -> Option<&Obj> {
        match self {
            Obj::Dict(d) => d.get(k),
            _ => None,
        }
    }
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}
fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0 | 0x0c)
}
fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}
impl<'a> Lexer<'a> {
    fn skip(&mut self) {
        while self.i < self.b.len() {
            if is_ws(self.b[self.i]) {
                self.i += 1;
            } else if self.b[self.i] == b'%' {
                while self.i < self.b.len() && !matches!(self.b[self.i], b'\n' | b'\r') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }
    fn word(&mut self) -> &'a [u8] {
        let s = self.i;
        while self.i < self.b.len() && !is_ws(self.b[self.i]) && !is_delim(self.b[self.i]) {
            self.i += 1;
        }
        &self.b[s..self.i]
    }
    /// Next object; `a b R` becomes a reference. None at end of input.
    fn obj(&mut self, depth: usize) -> Result<Option<Obj>, Error> {
        if depth > MAX_DEPTH {
            return Err(Error::Malformed("nesting"));
        }
        self.skip();
        let Some(&c) = self.b.get(self.i) else { return Ok(None) };
        let o = match c {
            b'/' => {
                self.i += 1;
                Obj::Name(String::from_utf8_lossy(self.word()).into_owned())
            }
            b'(' => Obj::Str(self.literal()?),
            b'<' if self.b.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                let mut d = BTreeMap::new();
                loop {
                    self.skip();
                    if self.b[self.i..].starts_with(b">>") {
                        self.i += 2;
                        break;
                    }
                    let Some(Obj::Name(k)) = self.obj(depth + 1)? else {
                        return Err(Error::Malformed("dict key"));
                    };
                    let v = self.obj(depth + 1)?.ok_or(Error::Malformed("dict value"))?;
                    d.insert(k, v);
                }
                Obj::Dict(d)
            }
            b'<' => {
                self.i += 1;
                let mut hex = Vec::new();
                while self.i < self.b.len() && self.b[self.i] != b'>' {
                    if let Some(v) = (self.b[self.i] as char).to_digit(16) {
                        hex.push(v as u8);
                    }
                    self.i += 1;
                }
                self.i += 1;
                if hex.len() % 2 == 1 {
                    hex.push(0);
                }
                Obj::Str(hex.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                loop {
                    self.skip();
                    if self.b.get(self.i) == Some(&b']') {
                        self.i += 1;
                        break;
                    }
                    a.push(self.obj(depth + 1)?.ok_or(Error::Malformed("array"))?);
                }
                Obj::Arr(a)
            }
            b']' | b'>' | b')' | b'{' | b'}' => return Err(Error::Malformed("delimiter")),
            _ => {
                let w = self.word();
                if w.is_empty() {
                    return Err(Error::Malformed("token"));
                }
                let s = std::str::from_utf8(w).map_err(|_| Error::Malformed("token"))?;
                if let Ok(n) = s.parse::<f64>() {
                    // Integer followed by `g R` is a reference.
                    let save = self.i;
                    if s.bytes().all(|c| c.is_ascii_digit()) {
                        self.skip();
                        let g = self.word();
                        self.skip();
                        if !g.is_empty() && g.iter().all(|c| c.is_ascii_digit()) && self.word() == b"R" {
                            return Ok(Some(Obj::Ref(n as usize)));
                        }
                    }
                    self.i = save;
                    Obj::Num(n)
                } else {
                    match s {
                        "true" | "false" => Obj::Bool,
                        "null" => Obj::Null,
                        _ => Obj::Op(s.to_string()),
                    }
                }
            }
        };
        Ok(Some(o))
    }
    fn literal(&mut self) -> Result<Vec<u8>, Error> {
        self.i += 1;
        let mut out = Vec::new();
        let mut depth = 1;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { break };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.b.get(self.i) {
                                    Some(&d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\r' | b'\n' => {}
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
        Err(Error::Malformed("string"))
    }
}

struct Doc<'a> {
    b: &'a [u8],
    xref: BTreeMap<usize, usize>,
    root: Obj,
}
fn find_last(h: &[u8], n: &[u8]) -> Option<usize> {
    (0..=h.len().checked_sub(n.len())?)
        .rev()
        .find(|&i| &h[i..i + n.len()] == n)
}
fn num(o: Option<&Obj>) -> Option<f64> {
    match o {
        Some(Obj::Num(n)) => Some(*n),
        _ => None,
    }
}
impl<'a> Doc<'a> {
    fn open(b: &'a [u8]) -> Result<Self, Error> {
        if !b.starts_with(b"%PDF-") {
            return Err(Error::Malformed("header"));
        }
        let sx = find_last(b, b"startxref").ok_or(Error::Malformed("startxref"))?;
        let mut lx = Lexer { b, i: sx + 9 };
        let Some(Obj::Num(off)) = lx.obj(0)? else {
            return Err(Error::Malformed("startxref"));
        };
        let mut xref = BTreeMap::new();
        let mut root = None;
        let mut next = Some(off as usize);
        let mut hops = 0;
        while let Some(off) = next {
            hops += 1;
            if hops > 64 || off >= b.len() {
                return Err(Error::Malformed("xref chain"));
            }
            if !b[off..].starts_with(b"xref") {
                return Err(Error::Unsupported("pdf_xref_stream"));
            }
            let mut lx = Lexer { b, i: off + 4 };
            loop {
                lx.skip();
                if b[lx.i..].starts_with(b"trailer") {
                    lx.i += 7;
                    break;
                }
                let (Some(Obj::Num(first)), Some(Obj::Num(count))) = (lx.obj(0)?, lx.obj(0)?) else {
                    return Err(Error::Malformed("xref"));
                };
                if count < 0.0 || first < 0.0 || count as usize > MAX_OBJECTS {
                    return Err(Error::Malformed("xref size"));
                }
                for k in 0..count as usize {
                    lx.skip();
                    let e = b.get(lx.i..lx.i + 18).ok_or(Error::Malformed("xref entry"))?;
                    let o: usize = std::str::from_utf8(&e[..10])
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .ok_or(Error::Malformed("xref entry"))?;
                    if e[17] == b'n' {
                        xref.entry(first as usize + k).or_insert(o);
                    }
                    lx.i += 18;
                }
            }
            let trailer = lx.obj(0)?.ok_or(Error::Malformed("trailer"))?;
            if trailer.get("XRefStm").is_some() {
                return Err(Error::Unsupported("pdf_xref_stream"));
            }
            if trailer.get("Encrypt").is_some() {
                return Err(Error::Unsupported("pdf_encrypted"));
            }
            if root.is_none() {
                root = trailer.get("Root").cloned();
            }
            next = num(trailer.get("Prev")).map(|p| p as usize);
        }
        let root = root.ok_or(Error::Malformed("root"))?;
        Ok(Doc { b, xref, root })
    }
    /// Object `n` and its stream bytes, if any.
    fn load(&self, n: usize) -> Result<(Obj, Option<&'a [u8]>), Error> {
        let off = *self.xref.get(&n).ok_or(Error::Malformed("missing object"))?;
        let mut lx = Lexer { b: self.b, i: off };
        let (Some(Obj::Num(k)), Some(Obj::Num(_)), Some(Obj::Op(kw))) = (lx.obj(0)?, lx.obj(0)?, lx.obj(0)?) else {
            return Err(Error::Malformed("object header"));
        };
        if k as usize != n || kw != "obj" {
            return Err(Error::Malformed("object header"));
        }
        let o = lx.obj(0)?.ok_or(Error::Malformed("object"))?;
        lx.skip();
        if !self.b[lx.i..].starts_with(b"stream") {
            return Ok((o, None));
        }
        lx.i += 6;
        if self.b[lx.i..].starts_with(b"\r\n") {
            lx.i += 2;
        } else if self.b.get(lx.i) == Some(&b'\n') {
            lx.i += 1;
        }
        let len = match o.get("Length") {
            Some(Obj::Num(l)) => *l,
            Some(Obj::Ref(r)) => match self.load(*r)?.0 {
                Obj::Num(l) => l,
                _ => return Err(Error::Malformed("stream length")),
            },
            _ => return Err(Error::Malformed("stream length")),
        };
        let end =
            lx.i.checked_add(len as usize)
                .filter(|e| *e <= self.b.len())
                .ok_or(Error::Malformed("stream length"))?;
        Ok((o, Some(&self.b[lx.i..end])))
    }
    fn resolve(&self, o: &Obj) -> Result<Obj, Error> {
        let mut o = o.clone();
        for _ in 0..MAX_DEPTH {
            match o {
                Obj::Ref(n) => o = self.load(n)?.0,
                _ => return Ok(o),
            }
        }
        Err(Error::Malformed("reference loop"))
    }
}

// ---------------------------------------------------------------- extraction

type M = [f64; 6];
fn mul(a: &M, b: &M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn check_font(doc: &Doc, fonts: &Obj, name: &str) -> Result<(), Error> {
    let f = match fonts.get(name) {
        Some(f) => doc.resolve(f)?,
        None => return Err(Error::Malformed("font resource")),
    };
    match f.get("Subtype") {
        Some(Obj::Name(s)) if s == "Type1" || s == "TrueType" => {}
        _ => return Err(Error::Unsupported("pdf_font_type")),
    }
    match f.get("Encoding") {
        None => {}
        Some(Obj::Name(e)) if e == "WinAnsiEncoding" => {}
        _ => return Err(Error::Unsupported("pdf_font_encoding")),
    }
    if f.get("ToUnicode").is_some() {
        return Err(Error::Unsupported("pdf_tounicode"));
    }
    Ok(())
}

fn run_content(doc: &Doc, data: &[u8], fonts: &Obj, page: &mut PageProfile) -> Result<(), Error> {
    let mut lx = Lexer { b: data, i: 0 };
    let mut args: Vec<Obj> = Vec::new();
    let mut ctm = ID;
    let mut clip = page.media;
    let mut last_re: Option<[f64; 4]> = None;
    let mut stack: Vec<(M, [f64; 4])> = Vec::new();
    let (mut tm, mut tlm) = (ID, ID);
    let mut leading = 0.0;
    // Text whose origin falls outside the clip is not visible and not recorded.
    let show = |tm: &M, ctm: &M, clip: &[f64; 4], s: &[u8], page: &mut PageProfile| {
        let p = mul(tm, ctm);
        let e = 0.01;
        if p[4] < clip[0] - e || p[4] > clip[2] + e || p[5] < clip[1] - e || p[5] > clip[3] + e {
            return;
        }
        let s: String = s.iter().map(|b| win_ansi_char(*b).unwrap_or('\u{fffd}')).collect();
        page.text.push(Text { s, x: p[4], y: p[5] });
    };
    while let Some(o) = lx.obj(0)? {
        let Obj::Op(op) = o else {
            args.push(o);
            continue;
        };
        let n: Vec<f64> = args
            .iter()
            .filter_map(|a| if let Obj::Num(v) = a { Some(*v) } else { None })
            .collect();
        let six = || -> Result<M, Error> {
            n.get(..6)
                .map(|s| [s[0], s[1], s[2], s[3], s[4], s[5]])
                .ok_or(Error::Malformed("operands"))
        };
        match op.as_str() {
            "q" => {
                if stack.len() >= 64 {
                    return Err(Error::Malformed("q depth"));
                }
                stack.push((ctm, clip))
            }
            "Q" => (ctm, clip) = stack.pop().ok_or(Error::Malformed("Q underflow"))?,
            "cm" => ctm = mul(&six()?, &ctm),
            "BT" => {
                tm = ID;
                tlm = ID;
            }
            "Tm" => {
                tm = six()?;
                tlm = tm;
            }
            "Td" | "TD" if n.len() >= 2 => {
                if op == "TD" {
                    leading = -n[1];
                }
                tlm = mul(&[1.0, 0.0, 0.0, 1.0, n[0], n[1]], &tlm);
                tm = tlm;
            }
            "TL" if !n.is_empty() => leading = n[0],
            "T*" => {
                tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &tlm);
                tm = tlm;
            }
            "Tf" => match args.first() {
                Some(Obj::Name(f)) => check_font(doc, fonts, f)?,
                _ => return Err(Error::Malformed("Tf")),
            },
            "Tj" | "'" | "\"" => {
                if op != "Tj" {
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &tlm);
                    tm = tlm;
                }
                match args.last() {
                    Some(Obj::Str(s)) => show(&tm, &ctm, &clip, s, page),
                    _ => return Err(Error::Malformed("Tj")),
                }
            }
            "TJ" => match args.last() {
                Some(Obj::Arr(a)) => {
                    let s: Vec<u8> = a
                        .iter()
                        .flat_map(|x| if let Obj::Str(s) = x { s.clone() } else { vec![] })
                        .collect();
                    show(&tm, &ctm, &clip, &s, page)
                }
                _ => return Err(Error::Malformed("TJ")),
            },
            "re" if n.len() >= 4 => {
                let xs = [
                    (n[0], n[1]),
                    (n[0] + n[2], n[1]),
                    (n[0], n[1] + n[3]),
                    (n[0] + n[2], n[1] + n[3]),
                ];
                let pts: Vec<(f64, f64)> = xs
                    .iter()
                    .map(|(x, y)| (x * ctm[0] + y * ctm[2] + ctm[4], x * ctm[1] + y * ctm[3] + ctm[5]))
                    .collect();
                let lo = |k: fn(&(f64, f64)) -> f64| pts.iter().map(k).fold(f64::INFINITY, f64::min);
                let hi = |k: fn(&(f64, f64)) -> f64| pts.iter().map(k).fold(f64::NEG_INFINITY, f64::max);
                last_re = Some([lo(|p| p.0), lo(|p| p.1), hi(|p| p.0), hi(|p| p.1)]);
            }
            // Rectangular clips only; other clip paths are kept as their last rectangle or ignored.
            "W" | "W*" => {
                if let Some(r) = last_re {
                    clip = [
                        clip[0].max(r[0]),
                        clip[1].max(r[1]),
                        clip[2].min(r[2]),
                        clip[3].min(r[3]),
                    ];
                }
            }
            "f" | "F" | "f*" => page.fills += 1,
            "S" | "s" => page.strokes += 1,
            "B" | "B*" | "b" | "b*" => {
                page.fills += 1;
                page.strokes += 1
            }
            "BI" => return Err(Error::Unsupported("pdf_inline_image")),
            "Do" => return Err(Error::Unsupported("pdf_xobject")),
            "sh" => return Err(Error::Unsupported("pdf_shading")),
            _ => {}
        }
        args.clear();
    }
    Ok(())
}

fn walk(
    doc: &Doc,
    node: &Obj,
    media: Option<[f64; 4]>,
    res: Option<Obj>,
    out: &mut Profile,
    depth: usize,
) -> Result<(), Error> {
    if depth > MAX_DEPTH || out.pages.len() > crate::MAX_PAGES {
        return Err(Error::Malformed("page tree"));
    }
    let node = doc.resolve(node)?;
    let media = match node.get("MediaBox").map(|m| doc.resolve(m)).transpose()? {
        Some(Obj::Arr(a)) if a.len() == 4 => {
            let v: Vec<f64> = a.iter().filter_map(|x| num(Some(x))).collect();
            if v.len() != 4 {
                return Err(Error::Malformed("MediaBox"));
            }
            Some([v[0], v[1], v[2], v[3]])
        }
        Some(_) => return Err(Error::Malformed("MediaBox")),
        None => media,
    };
    let res = match node.get("Resources") {
        Some(r) => Some(doc.resolve(r)?),
        None => res,
    };
    match node.get("Type") {
        Some(Obj::Name(t)) if t == "Pages" => {
            let Some(Obj::Arr(kids)) = node.get("Kids").map(|k| doc.resolve(k)).transpose()? else {
                return Err(Error::Malformed("Kids"));
            };
            for k in &kids {
                walk(doc, k, media, res.clone(), out, depth + 1)?;
            }
            Ok(())
        }
        Some(Obj::Name(t)) if t == "Page" => {
            let mut page = PageProfile {
                media: media.ok_or(Error::Malformed("MediaBox"))?,
                ..Default::default()
            };
            let fonts = match res.as_ref().and_then(|r| r.get("Font")) {
                Some(f) => doc.resolve(f)?,
                None => Obj::Dict(BTreeMap::new()),
            };
            let streams = match node.get("Contents") {
                None => vec![],
                Some(Obj::Arr(a)) => a.clone(),
                Some(c @ Obj::Ref(_)) => match doc.resolve(c)? {
                    Obj::Arr(a) => a,
                    _ => vec![c.clone()],
                },
                _ => return Err(Error::Malformed("Contents")),
            };
            let mut data = Vec::new();
            for s in &streams {
                let Obj::Ref(n) = s else {
                    return Err(Error::Malformed("Contents"));
                };
                let (d, bytes) = doc.load(*n)?;
                if d.get("Filter").is_some() {
                    return Err(Error::Unsupported("pdf_filter"));
                }
                data.extend_from_slice(bytes.ok_or(Error::Malformed("Contents"))?);
                data.push(b'\n');
            }
            run_content(doc, &data, &fonts, &mut page)?;
            out.pages.push(page);
            Ok(())
        }
        _ => Err(Error::Malformed("page type")),
    }
}

/// Profile of a PDF file.
pub fn extract(pdf: &[u8]) -> Result<Profile, Error> {
    let doc = Doc::open(pdf)?;
    let cat = doc.resolve(&doc.root)?;
    let pages = cat.get("Pages").ok_or(Error::Malformed("Pages"))?.clone();
    let mut out = Profile::default();
    walk(&doc, &pages, None, None, &mut out, 0)?;
    Ok(out)
}

// ---------------------------------------------------------------- text form

fn f(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

impl Profile {
    /// `P0` v0 line format, one record per line.
    pub fn to_text(&self) -> String {
        let mut s = String::from("P0 v0\n");
        for (i, p) in self.pages.iter().enumerate() {
            let m = p.media;
            let _ = writeln!(
                s,
                "PAGE {} {} {} {} {} fills {} strokes {}",
                i + 1,
                f(m[0]),
                f(m[1]),
                f(m[2]),
                f(m[3]),
                p.fills,
                p.strokes
            );
            for t in &p.text {
                let hex: String = t.s.as_bytes().iter().map(|b| format!("{:02x}", b)).collect();
                let _ = writeln!(
                    s,
                    "TEXT {} {} {} {}",
                    i + 1,
                    f(t.x),
                    f(t.y),
                    if hex.is_empty() { "-".into() } else { hex }
                );
            }
        }
        s
    }
    pub fn parse(text: &str) -> Result<Profile, Error> {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        if lines.next() != Some("P0 v0") {
            return Err(Error::Malformed("profile version"));
        }
        let mut p = Profile::default();
        for l in lines {
            let w: Vec<&str> = l.split(' ').collect();
            let fnum = |s: &str| {
                s.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or(Error::Malformed("profile number"))
            };
            let idx = |s: &str, n: usize| {
                s.parse::<usize>()
                    .ok()
                    .filter(|v| *v == n)
                    .ok_or(Error::Malformed("profile page index"))
            };
            match (w[0], w.len()) {
                ("PAGE", 10) if w[6] == "fills" && w[8] == "strokes" => {
                    idx(w[1], p.pages.len() + 1)?;
                    p.pages.push(PageProfile {
                        media: [fnum(w[2])?, fnum(w[3])?, fnum(w[4])?, fnum(w[5])?],
                        text: vec![],
                        fills: w[7].parse().map_err(|_| Error::Malformed("profile count"))?,
                        strokes: w[9].parse().map_err(|_| Error::Malformed("profile count"))?,
                    });
                }
                ("TEXT", 5) => {
                    idx(w[1], p.pages.len())?;
                    let hex = if w[4] == "-" { "" } else { w[4] };
                    if hex.len() % 2 == 1 {
                        return Err(Error::Malformed("profile hex"));
                    }
                    let bytes: Result<Vec<u8>, _> = (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                        .collect();
                    let s = String::from_utf8(bytes.map_err(|_| Error::Malformed("profile hex"))?)
                        .map_err(|_| Error::Malformed("profile hex"))?;
                    let (x, y) = (fnum(w[2])?, fnum(w[3])?);
                    p.pages.last_mut().unwrap().text.push(Text { s, x, y });
                }
                _ => return Err(Error::Malformed("profile line")),
            }
        }
        Ok(p)
    }
}

/// Divergences of `observed` from `reference`; empty means within tolerance.
/// Graded: page count, media boxes (MEDIA_TOL), text runs in order with their
/// strings exact and origins within TEXT_TOL. Paint counts are reported only.
pub fn grade(reference: &Profile, observed: &Profile) -> Vec<String> {
    let mut d = Vec::new();
    if reference.pages.len() != observed.pages.len() {
        d.push(format!(
            "pages: reference {} observed {}",
            reference.pages.len(),
            observed.pages.len()
        ));
    }
    for (i, (r, o)) in reference.pages.iter().zip(&observed.pages).enumerate() {
        let n = i + 1;
        if r.media.iter().zip(&o.media).any(|(a, b)| (a - b).abs() > MEDIA_TOL) {
            d.push(format!(
                "page {} media: reference {:?} observed {:?}",
                n, r.media, o.media
            ));
        }
        if r.text.len() != o.text.len() {
            d.push(format!(
                "page {} text runs: reference {} observed {}",
                n,
                r.text.len(),
                o.text.len()
            ));
        }
        for (j, (a, b)) in r.text.iter().zip(&o.text).enumerate() {
            if a.s != b.s {
                d.push(format!(
                    "page {} text {}: reference {:?} observed {:?}",
                    n,
                    j + 1,
                    a.s,
                    b.s
                ));
            } else if (a.x - b.x).abs() > TEXT_TOL || (a.y - b.y).abs() > TEXT_TOL {
                d.push(format!(
                    "page {} text {} {:?}: reference ({}, {}) observed ({}, {})",
                    n,
                    j + 1,
                    a.s,
                    f(a.x),
                    f(a.y),
                    f(b.x),
                    f(b.y)
                ));
            }
        }
    }
    d
}
