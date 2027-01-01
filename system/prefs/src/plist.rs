//! Property-list values and the `bplist00` binary format, written from public format
//! facts (see `PROVENANCE.json`); no code copied.
//!
//! Format: the 8-byte magic `bplist00`, the objects, an offset table (one big-endian
//! offset per object, `offset_size` bytes each), and a 32-byte trailer: 6 unused bytes,
//! `offset_size`, `ref_size`, object count (u64 BE), top object index (u64 BE), offset
//! table offset (u64 BE). Object markers: `0x08` false, `0x09` true, `0x1n` integer of
//! 2^n big-endian bytes, `0x2n` real of 2^n bytes, `0x33` date (f64 seconds since
//! 2001-01-01), `0x4n` data, `0x5n` ASCII string, `0x6n` UTF-16BE string (count in code
//! units), `0xAn` array of refs, `0xDn` dictionary (all key refs, then all value refs).
//! A count of 15 or more is written as nibble `0xF` followed by an integer object.
//!
//! The writer follows the layout CoreFoundation's binary writer is documented to
//! produce: objects are numbered depth first with the container before its children
//! (so the top object is 0), a dictionary's keys are numbered before its values,
//! scalars (strings, numbers, dates, data) are uniqued by type and value, collections
//! are not; integers use the fewest of 1, 2, 4 bytes when non-negative and 8 bytes
//! otherwise; reals are 8 bytes; strings are ASCII when every char is below 0x80. The
//! only free choice is dictionary key order: this writer sorts keys by their UTF-8
//! bytes (CF uses its hash order, which a Mac capture would have to pin).
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// A property-list value, as CFPreferences stores it. Dictionary keys are strings
/// (CFPreferences keys always are).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Real(f64),
    /// Seconds since 2001-01-01T00:00:00Z (CFAbsoluteTime).
    Date(f64),
    Data(Vec<u8>),
    String(String),
    Array(Vec<Value>),
    Dict(BTreeMap<String, Value>),
}

/// Why bytes are not an acceptable `bplist00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Not `bplist00` (an XML or `bplist15`+ file, or garbage).
    NotBinary,
    /// Trailer, offset table or an object is out of bounds or malformed.
    Malformed,
    /// A reference cycle or nesting deeper than `MAX_DEPTH`.
    Cycle,
    Limit,
    /// A valid object kind this codec does not carry (UID, set, 16-byte integer,
    /// non-string dictionary key, ordered set, ...). Reported, never dropped.
    Unsupported(u8),
}

pub const MAGIC: &[u8; 8] = b"bplist00";
pub const TRAILER: usize = 32;
pub const MAX_BYTES: usize = 1024 * 1024;
/// Deepest nesting accepted by the reader.
pub const MAX_DEPTH: usize = 64;

// ---------------------------------------------------------------- writer

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Int(i64),
    Real(u64),
    Date(u64),
    Data(&'a [u8]),
    Str(&'a str),
}

enum Obj<'a> {
    Bool(bool),
    Int(i64),
    Real(f64),
    Date(f64),
    Data(&'a [u8]),
    Str(&'a str),
    Array(Vec<usize>),
    Dict(Vec<usize>, Vec<usize>),
}

struct Flat<'a> {
    objs: Vec<Obj<'a>>,
    uniq: BTreeMap<Key<'a>, usize>,
    /// CF keeps one true and one false object.
    bools: [Option<usize>; 2],
}

impl<'a> Flat<'a> {
    fn scalar(&mut self, k: Key<'a>, o: Obj<'a>) -> usize {
        if let Some(&i) = self.uniq.get(&k) {
            return i;
        }
        self.objs.push(o);
        let i = self.objs.len() - 1;
        self.uniq.insert(k, i);
        i
    }

    fn string(&mut self, s: &'a str) -> usize {
        self.scalar(Key::Str(s), Obj::Str(s))
    }

    fn add(&mut self, v: &'a Value) -> usize {
        match v {
            Value::Bool(b) => {
                if let Some(i) = self.bools[*b as usize] {
                    return i;
                }
                self.objs.push(Obj::Bool(*b));
                let i = self.objs.len() - 1;
                self.bools[*b as usize] = Some(i);
                i
            }
            Value::Int(n) => self.scalar(Key::Int(*n), Obj::Int(*n)),
            Value::Real(r) => self.scalar(Key::Real(r.to_bits()), Obj::Real(*r)),
            Value::Date(d) => self.scalar(Key::Date(d.to_bits()), Obj::Date(*d)),
            Value::Data(d) => self.scalar(Key::Data(d), Obj::Data(d)),
            Value::String(s) => self.string(s),
            Value::Array(a) => {
                self.objs.push(Obj::Array(Vec::new()));
                let me = self.objs.len() - 1;
                let refs = a.iter().map(|e| self.add(e)).collect();
                self.objs[me] = Obj::Array(refs);
                me
            }
            Value::Dict(d) => {
                self.objs.push(Obj::Dict(Vec::new(), Vec::new()));
                let me = self.objs.len() - 1;
                let ks = d.keys().map(|k| self.string(k)).collect();
                let vs = d.values().map(|v| self.add(v)).collect();
                self.objs[me] = Obj::Dict(ks, vs);
                me
            }
        }
    }
}

/// Bytes needed to hold `n` unsigned: 1, 2, 4 or 8.
fn width(n: u64) -> usize {
    if n <= 0xff {
        1
    } else if n <= 0xffff {
        2
    } else if n <= 0xffff_ffff {
        4
    } else {
        8
    }
}

fn put_be(out: &mut Vec<u8>, v: u64, n: usize) {
    out.extend_from_slice(&v.to_be_bytes()[8 - n..]);
}

fn put_int(out: &mut Vec<u8>, n: i64) {
    let w = if n < 0 { 8 } else { width(n as u64) };
    out.push(0x10 | w.trailing_zeros() as u8);
    put_be(out, n as u64, w);
}

fn put_head(out: &mut Vec<u8>, kind: u8, count: usize) {
    if count < 15 {
        out.push(kind << 4 | count as u8);
    } else {
        out.push(kind << 4 | 0xf);
        put_int(out, count as i64);
    }
}

/// Encode `v` as `bplist00`.
pub fn encode(v: &Value) -> Vec<u8> {
    let mut f = Flat {
        objs: Vec::new(),
        uniq: BTreeMap::new(),
        bools: [None, None],
    };
    f.add(v);
    let n = f.objs.len();
    let rs = width(n as u64);
    let mut out = Vec::from(&MAGIC[..]);
    let mut offsets = Vec::with_capacity(n);
    for o in &f.objs {
        offsets.push(out.len() as u64);
        match o {
            Obj::Bool(b) => out.push(if *b { 0x09 } else { 0x08 }),
            Obj::Int(i) => put_int(&mut out, *i),
            Obj::Real(r) => {
                out.push(0x23);
                out.extend_from_slice(&r.to_bits().to_be_bytes());
            }
            Obj::Date(d) => {
                out.push(0x33);
                out.extend_from_slice(&d.to_bits().to_be_bytes());
            }
            Obj::Data(d) => {
                put_head(&mut out, 0x4, d.len());
                out.extend_from_slice(d);
            }
            Obj::Str(s) => {
                if s.is_ascii() {
                    put_head(&mut out, 0x5, s.len());
                    out.extend_from_slice(s.as_bytes());
                } else {
                    let units: Vec<u16> = s.encode_utf16().collect();
                    put_head(&mut out, 0x6, units.len());
                    for u in units {
                        out.extend_from_slice(&u.to_be_bytes());
                    }
                }
            }
            Obj::Array(r) => {
                put_head(&mut out, 0xa, r.len());
                for &i in r {
                    put_be(&mut out, i as u64, rs);
                }
            }
            Obj::Dict(ks, vs) => {
                put_head(&mut out, 0xd, ks.len());
                for &i in ks.iter().chain(vs) {
                    put_be(&mut out, i as u64, rs);
                }
            }
        }
    }
    let table = out.len() as u64;
    let os = width(table);
    for &o in &offsets {
        put_be(&mut out, o, os);
    }
    out.extend_from_slice(&[0; 6]);
    out.push(os as u8);
    out.push(rs as u8);
    out.extend_from_slice(&(n as u64).to_be_bytes());
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&table.to_be_bytes());
    out
}

// ---------------------------------------------------------------- reader

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, &x| a << 8 | u64::from(x))
}

struct Reader<'a> {
    b: &'a [u8],
    os: usize,
    rs: usize,
    n: u64,
    table: usize,
    /// Objects on the current path, for cycle detection.
    path: Vec<u64>,
    objects_left: usize,
    bytes_left: usize,
}

impl Reader<'_> {
    fn offset(&self, obj: u64) -> Result<usize, Error> {
        if obj >= self.n {
            return Err(Error::Malformed);
        }
        let at = self
            .table
            .checked_add(
                (obj as usize)
                    .checked_mul(self.os)
                    .ok_or(Error::Malformed)?,
            )
            .ok_or(Error::Malformed)?;
        let o = be(self.b.get(at..at + self.os).ok_or(Error::Malformed)?);
        // Objects live between the magic and the offset table.
        if o < MAGIC.len() as u64 || o >= self.table as u64 {
            return Err(Error::Malformed);
        }
        Ok(o as usize)
    }

    fn bytes(&self, at: usize, n: usize) -> Result<&[u8], Error> {
        let end = at.checked_add(n).ok_or(Error::Malformed)?;
        if end > self.table {
            return Err(Error::Malformed);
        }
        Ok(&self.b[at..end])
    }

    /// An integer object at `at`: (value, bytes used). 16-byte integers are unsupported.
    fn int_at(&self, at: usize) -> Result<(i64, usize), Error> {
        let m = *self.bytes(at, 1)?.first().ok_or(Error::Malformed)?;
        if m >> 4 != 0x1 {
            return Err(Error::Malformed);
        }
        let w = 1usize << (m & 0xf);
        if w > 8 {
            return Err(Error::Unsupported(m));
        }
        let v = be(self.bytes(at + 1, w)?);
        // 1, 2 and 4-byte integers are unsigned; 8-byte ones are signed.
        Ok((v as i64, 1 + w))
    }

    /// Marker nibble count: (count, offset of the payload).
    fn count(&self, at: usize, m: u8) -> Result<(usize, usize), Error> {
        if m & 0xf != 0xf {
            return Ok(((m & 0xf) as usize, at + 1));
        }
        let (c, used) = self.int_at(at + 1)?;
        if c < 0 {
            return Err(Error::Malformed);
        }
        Ok((c as usize, at + 1 + used))
    }

    fn refs(&self, at: usize, n: usize) -> Result<Vec<u64>, Error> {
        if n > self.objects_left {
            return Err(Error::Limit);
        }
        let raw = self.bytes(at, n.checked_mul(self.rs).ok_or(Error::Malformed)?)?;
        Ok(raw.chunks(self.rs).map(be).collect())
    }

    fn string(&mut self, obj: u64) -> Result<String, Error> {
        match self.object(obj)? {
            Value::String(s) => Ok(s),
            _ => Err(Error::Unsupported(0xd0)),
        }
    }

    fn object(&mut self, obj: u64) -> Result<Value, Error> {
        if self.path.len() >= MAX_DEPTH || self.path.contains(&obj) {
            return Err(Error::Cycle);
        }
        // Shared references can expand exponentially even without a cycle.
        self.objects_left = self.objects_left.checked_sub(1).ok_or(Error::Limit)?;
        let at = self.offset(obj)?;
        let m = self.bytes(at, 1)?[0];
        if matches!(m >> 4, 4..=6) {
            let (n, _) = self.count(at, m)?;
            self.bytes_left = self
                .bytes_left
                .checked_sub(n.saturating_mul(if m >> 4 == 6 { 3 } else { 1 }))
                .ok_or(Error::Limit)?;
        }
        let v = match m >> 4 {
            0x0 => match m {
                0x08 => Value::Bool(false),
                0x09 => Value::Bool(true),
                _ => return Err(Error::Unsupported(m)),
            },
            0x1 => Value::Int(self.int_at(at)?.0),
            0x2 => match m & 0xf {
                2 => Value::Real(f64::from(f32::from_bits(be(self.bytes(at + 1, 4)?) as u32))),
                3 => Value::Real(f64::from_bits(be(self.bytes(at + 1, 8)?))),
                _ => return Err(Error::Unsupported(m)),
            },
            0x3 if m == 0x33 => Value::Date(f64::from_bits(be(self.bytes(at + 1, 8)?))),
            0x4 => {
                let (n, p) = self.count(at, m)?;
                Value::Data(Vec::from(self.bytes(p, n)?))
            }
            0x5 => {
                let (n, p) = self.count(at, m)?;
                let raw = self.bytes(p, n)?;
                if !raw.is_ascii() {
                    return Err(Error::Malformed);
                }
                Value::String(raw.iter().map(|&c| c as char).collect())
            }
            0x6 => {
                let (n, p) = self.count(at, m)?;
                let raw = self.bytes(p, n.checked_mul(2).ok_or(Error::Malformed)?)?;
                let units = raw.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
                let s: Result<String, _> = char::decode_utf16(units).collect();
                Value::String(s.map_err(|_| Error::Malformed)?)
            }
            0xa => {
                let (n, p) = self.count(at, m)?;
                let refs = self.refs(p, n)?;
                self.path.push(obj);
                let mut out = Vec::with_capacity(n);
                for r in refs {
                    out.push(self.object(r)?);
                }
                self.path.pop();
                Value::Array(out)
            }
            0xd => {
                let (n, p) = self.count(at, m)?;
                let refs = self.refs(p, n.checked_mul(2).ok_or(Error::Malformed)?)?;
                self.path.push(obj);
                let mut out = BTreeMap::new();
                for i in 0..n {
                    let k = self.string(refs[i])?;
                    let v = self.object(refs[n + i])?;
                    // A duplicate key: CF keeps the last one.
                    out.insert(k, v);
                }
                self.path.pop();
                Value::Dict(out)
            }
            _ => return Err(Error::Unsupported(m)),
        };
        Ok(v)
    }
}

/// Decode a `bplist00`. Total over any input: never panics, bounded depth.
pub fn decode(b: &[u8]) -> Result<Value, Error> {
    if b.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    if b.len() < MAGIC.len() || &b[..MAGIC.len()] != MAGIC {
        return Err(Error::NotBinary);
    }
    if b.len() < MAGIC.len() + 1 + TRAILER {
        return Err(Error::Malformed);
    }
    let t = &b[b.len() - TRAILER..];
    let (os, rs) = (t[6] as usize, t[7] as usize);
    let (n, top, table) = (be(&t[8..16]), be(&t[16..24]), be(&t[24..32]));
    let ok_w = |w: usize| matches!(w, 1 | 2 | 4 | 8);
    let table_end = (b.len() - TRAILER) as u64;
    let span = n.checked_mul(os as u64);
    if !ok_w(os)
        || !ok_w(rs)
        || n == 0
        || top >= n
        || table < (MAGIC.len() + 1) as u64
        || span
            .and_then(|s| s.checked_add(table))
            .is_none_or(|e| e > table_end)
    {
        return Err(Error::Malformed);
    }
    let mut r = Reader {
        b,
        os,
        rs,
        n,
        table: table as usize,
        path: Vec::new(),
        objects_left: 65536,
        bytes_left: 4 * MAX_BYTES,
    };
    r.object(top)
}
