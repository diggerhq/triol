//! Find PCI host bridge devices in a DSDT/SSDT body without an AML
//! interpreter: a structural walk over Scope and Device term lists that
//! records, for each `Device` whose `_HID` or `_CID` is PNP0A08 (PCI Express)
//! or PNP0A03 (PCI), its `_SEG`, `_BBN`, `_UID` integers and its `_CRS`
//! buffer. A `_CRS` that is a Method needs an interpreter and is reported as
//! such (named error `CRS_METHOD`), never guessed at. Grammar from ACPI 6.5
//! chapter 20 (public). Every read is bounds-checked; nothing loops on data.

pub const MAX_BRIDGES: usize = 8;
const MAX_DEPTH: usize = 16;

/// Where the `_CRS` of a host bridge came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crs {
    None,
    /// Offset and length of the resource template bytes within the walked body.
    Buffer(usize, usize),
    Method,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostDevice {
    /// Last two name segments, for the report (`PCI0`, parent `_SB_`).
    pub name: [[u8; 4]; 2],
    pub pcie: bool,
    pub seg: u64,
    pub bbn: u64,
    pub uid: u64,
    pub crs: Crs,
    /// Which walked body (0 = DSDT, 1.. = SSDTs) `crs` indexes.
    pub block: usize,
    /// The `_PRT` package (offset of its PackageOp, end) when it is a Name;
    /// `Crs::Method`-like cases are `prt_method`.
    pub prt: Option<(usize, usize)>,
    pub prt_method: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub dev: [HostDevice; MAX_BRIDGES],
    pub count: usize,
    /// Term lists the walk gave up on (unknown opcode); reported, not fatal.
    pub partial: usize,
    /// When set, the `_CRS` of the device with this name (an INTx link
    /// device named by a `_PRT`) is recorded in `want_crs`.
    pub want: Option<[u8; 4]>,
    pub want_crs: Crs,
}

impl Default for Found {
    fn default() -> Self {
        Self::new()
    }
}

impl Found {
    pub const fn new() -> Self {
        Found {
            dev: [HostDevice {
                name: [[0; 4]; 2],
                pcie: false,
                seg: 0,
                bbn: 0,
                uid: 0,
                crs: Crs::None,
                block: 0,
                prt: None,
                prt_method: false,
            }; MAX_BRIDGES],
            count: 0,
            partial: 0,
            want: None,
            want_crs: Crs::None,
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &HostDevice> {
        self.dev[..self.count].iter()
    }
}

/// EISA-compressed ids (ACPI 6.5 section 6.1.5) as stored in AML dwords.
pub const PNP0A08: u32 = 0x080a_d041;
pub const PNP0A03: u32 = 0x030a_d041;

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cur<'a> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.i)?;
        self.i += 1;
        Some(v)
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.i.checked_add(n)?;
        let s = self.b.get(self.i..end)?;
        self.i = end;
        Some(s)
    }
    /// PkgLength: end offset of the package (the length counts its own bytes).
    fn pkg_end(&mut self) -> Option<usize> {
        let start = self.i;
        let lead = self.u8()?;
        let extra = (lead >> 6) as usize;
        let mut len = if extra == 0 {
            (lead & 0x3f) as usize
        } else {
            (lead & 0x0f) as usize
        };
        for k in 0..extra {
            len |= (self.u8()? as usize) << (4 + 8 * k);
        }
        let end = start.checked_add(len)?;
        (end <= self.b.len() && end >= self.i).then_some(end)
    }
    /// NameString; returns its last segment (or None for a null name).
    fn name(&mut self) -> Option<Option<[u8; 4]>> {
        while matches!(self.peek()?, b'\\' | b'^') {
            self.i += 1;
        }
        let n = match self.peek()? {
            0x00 => {
                self.i += 1;
                0
            }
            0x2e => {
                self.i += 1;
                2
            }
            0x2f => {
                self.i += 1;
                self.u8()? as usize
            }
            _ => 1,
        };
        let mut last = None;
        for _ in 0..n {
            let s = self.take(4)?;
            let ok = |c: u8, lead: bool| {
                c == b'_' || c.is_ascii_uppercase() || (!lead && c.is_ascii_digit())
            };
            if !ok(s[0], true) || !s[1..].iter().all(|&c| ok(c, false)) {
                return None;
            }
            last = Some([s[0], s[1], s[2], s[3]]);
        }
        Some(last)
    }
    fn int(&mut self) -> Option<u64> {
        Some(match self.u8()? {
            0x00 => 0,
            0x01 => 1,
            0xff => u64::MAX,
            0x0a => self.u8()? as u64,
            0x0b => u16::from_le_bytes(self.take(2)?.try_into().ok()?) as u64,
            0x0c => u32::from_le_bytes(self.take(4)?.try_into().ok()?) as u64,
            0x0e => u64::from_le_bytes(self.take(8)?.try_into().ok()?),
            _ => return None,
        })
    }
}

/// What a Name() in a device scope held, as far as the walk cares.
enum Val {
    Int(u64),
    Str(usize, usize),
    Buf(usize, usize),
    /// First element of a package (for `_CID` lists).
    PkgFirst(Option<u64>, Option<(usize, usize)>),
    Other,
}

fn data(c: &mut Cur<'_>) -> Option<Val> {
    match c.peek()? {
        0x0d => {
            c.i += 1;
            let s = c.i;
            while c.u8()? != 0 {}
            Some(Val::Str(s, c.i - 1 - s))
        }
        0x00 | 0x01 | 0xff | 0x0a | 0x0b | 0x0c | 0x0e => Some(Val::Int(c.int()?)),
        0x11 => {
            c.i += 1;
            let end = c.pkg_end()?;
            let size = c.int()? as usize;
            let s = c.i;
            c.i = end;
            Some(Val::Buf(s, size.min(end - s)))
        }
        0x12 | 0x13 => {
            c.i += 1;
            let end = c.pkg_end()?;
            let mut inner = Cur {
                b: &c.b[..end],
                i: c.i,
            };
            inner.u8()?;
            let v = match inner.peek() {
                Some(0x0d) => match data(&mut inner) {
                    Some(Val::Str(s, l)) => Val::PkgFirst(None, Some((s, l))),
                    _ => Val::Other,
                },
                Some(0x0c) => Val::PkgFirst(inner.int(), None),
                _ => Val::Other,
            };
            c.i = end;
            Some(v)
        }
        _ => None,
    }
}

fn is_bridge_id(c: &Cur<'_>, v: &Val) -> Option<bool> {
    let s = |st: usize, l: usize| &c.b[st..st + l];
    match *v {
        Val::Int(x) | Val::PkgFirst(Some(x), _) => match x as u32 {
            PNP0A08 => Some(true),
            PNP0A03 => Some(false),
            _ => None,
        },
        Val::Str(st, l) | Val::PkgFirst(None, Some((st, l))) => match s(st, l) {
            b"PNP0A08" => Some(true),
            b"PNP0A03" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Walk one definition block body (the bytes after the 36-byte header).
pub fn walk(aml: &[u8], block: usize, out: &mut Found) {
    let mut c = Cur { b: aml, i: 0 };
    terms(&mut c, aml.len(), [[0; 4]; 2], None, block, out, 0);
}

#[derive(Clone, Copy)]
struct Dev {
    name: [[u8; 4]; 2],
    hid: Option<bool>,
    cid: Option<bool>,
    seg: u64,
    bbn: u64,
    uid: u64,
    crs: Crs,
    prt: Option<(usize, usize)>,
    prt_method: bool,
}

fn terms(
    c: &mut Cur<'_>,
    end: usize,
    scope: [[u8; 4]; 2],
    mut dev: Option<&mut Dev>,
    block: usize,
    out: &mut Found,
    depth: usize,
) {
    while c.i < end {
        if term(c, end, scope, dev.as_deref_mut(), block, out, depth).is_none() {
            out.partial += 1;
            c.i = end;
            return;
        }
    }
}

fn term(
    c: &mut Cur<'_>,
    end: usize,
    scope: [[u8; 4]; 2],
    dev: Option<&mut Dev>,
    block: usize,
    out: &mut Found,
    depth: usize,
) -> Option<()> {
    let op = c.u8()?;
    match op {
        0x10 => {
            let e = c.pkg_end()?;
            let n = c.name()?;
            if depth < MAX_DEPTH {
                let s = n.map_or(scope, |n| [scope[1], n]);
                terms(c, e, s, None, block, out, depth + 1);
            }
            c.i = e;
        }
        0x08 => {
            let n = c.name()?;
            let at = c.i;
            let v = data(c)?;
            if let (Some(d), Some(n)) = (dev, n) {
                if &n == b"_PRT" && matches!(c.b[at], 0x12 | 0x13) {
                    d.prt = Some((at, c.i));
                }
                match &n {
                    b"_HID" => d.hid = is_bridge_id(c, &v),
                    b"_CID" => d.cid = is_bridge_id(c, &v),
                    b"_SEG" | b"_BBN" | b"_UID" => {
                        if let Val::Int(x) = v {
                            match &n {
                                b"_SEG" => d.seg = x,
                                b"_BBN" => d.bbn = x,
                                _ => d.uid = x,
                            }
                        }
                    }
                    b"_CRS" => {
                        if let Val::Buf(s, l) = v {
                            d.crs = Crs::Buffer(s, l);
                        }
                    }
                    _ => {}
                }
            }
        }
        0x14 => {
            let e = c.pkg_end()?;
            let n = c.name()?;
            if let (Some(d), Some(n)) = (dev, n) {
                if &n == b"_CRS" {
                    d.crs = Crs::Method;
                }
                if &n == b"_PRT" {
                    d.prt_method = true;
                }
            }
            c.i = e;
        }
        0xa0..=0xa2 => c.i = c.pkg_end()?,
        0x06 => {
            c.name()?;
            c.name()?;
        }
        0x15 => {
            c.name()?;
            c.take(2)?;
        }
        0x5b => match c.u8()? {
            0x82 => {
                let e = c.pkg_end()?;
                let n = c.name()?.unwrap_or(*b"____");
                let mut d = Dev {
                    name: [scope[1], n],
                    hid: None,
                    cid: None,
                    seg: 0,
                    bbn: 0,
                    uid: 0,
                    crs: Crs::None,
                    prt: None,
                    prt_method: false,
                };
                if depth < MAX_DEPTH {
                    terms(c, e, d.name, Some(&mut d), block, out, depth + 1);
                }
                if out.want == Some(n) && d.hid.or(d.cid).is_none() {
                    out.want_crs = d.crs;
                }
                if let Some(pcie) = d.hid.or(d.cid) {
                    if out.count < MAX_BRIDGES {
                        out.dev[out.count] = HostDevice {
                            name: d.name,
                            pcie,
                            seg: d.seg,
                            bbn: d.bbn,
                            uid: d.uid,
                            crs: d.crs,
                            block,
                            prt: d.prt,
                            prt_method: d.prt_method,
                        };
                        out.count += 1;
                    }
                }
                c.i = e;
            }
            0x83..=0x87 | 0x81 => c.i = c.pkg_end()?,
            0x80 => {
                c.name()?;
                c.u8()?;
                c.int()?;
                c.int()?;
            }
            0x01 => {
                c.name()?;
                c.u8()?;
            }
            0x02 => {
                c.name()?;
            }
            _ => return None,
        },
        _ => return None,
    }
    (c.i <= end).then_some(())
}

/// Where a `_PRT` entry sends an INTx (ACPI 6.5 section 6.2.13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrtSource {
    /// Source 0: the index is the GSI.
    Gsi(u32),
    /// A link device (PNP0C0F) whose `_CRS` interrupt number `index` is used.
    Link([u8; 4], u32),
}

/// Look up device `slot`, pin `pin` (0 = INTA) in the `_PRT` package at
/// `at` (from `HostDevice::prt`) of body `aml`.
pub fn prt_lookup(aml: &[u8], at: (usize, usize), slot: u8, pin: u8) -> Option<PrtSource> {
    let mut c = Cur {
        b: aml.get(..at.1)?,
        i: at.0,
    };
    let op = c.u8()?;
    let end = c.pkg_end()?;
    // Package: NumElements is a byte; VarPackage: a TermArg integer.
    match op {
        0x12 => c.u8().map(u64::from)?,
        0x13 => c.int()?,
        _ => return None,
    };
    while c.i < end {
        if c.u8()? != 0x12 {
            return None;
        }
        let e = c.pkg_end()?;
        let mut p = Cur {
            b: &c.b[..e],
            i: c.i,
        };
        if p.u8()? != 4 {
            return None;
        }
        let adr = p.int()?;
        let epin = p.int()?;
        let src = match p.peek()? {
            0x00 | 0x01 | 0x0a | 0x0b | 0x0c | 0x0e | 0xff => {
                p.int()?;
                None
            }
            _ => Some(p.name()??),
        };
        let index = p.int()? as u32;
        if (adr >> 16) as u8 == slot && adr & 0xffff == 0xffff && epin == pin as u64 {
            return Some(match src {
                None => PrtSource::Gsi(index),
                Some(n) => PrtSource::Link(n, index),
            });
        }
        c.i = e;
    }
    None
}

/// The first interrupt of an Extended Interrupt descriptor (tag 0x89) in a
/// link device's `_CRS` template.
pub fn crs_interrupt(b: &[u8], index: u32) -> Option<u32> {
    let mut i = 0;
    while i < b.len() {
        let t = b[i];
        if t & 0x80 == 0 {
            if t >> 3 == 0x0f {
                return None;
            }
            i += 1 + (t & 7) as usize;
            continue;
        }
        let l = u16::from_le_bytes([*b.get(i + 1)?, *b.get(i + 2)?]) as usize;
        if t == 0x89 && l >= 6 {
            let n = *b.get(i + 4)? as u32;
            if index < n {
                let o = i + 5 + 4 * index as usize;
                return Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
            }
            return None;
        }
        i += 3 + l;
    }
    None
}
