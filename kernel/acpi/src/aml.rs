//! Structural AML namespace walk: enough of the DSDT/SSDT grammar (ACPI 6.5
//! chapter 20) to list `Device` objects with their `_HID`/`_CID` and to find
//! VMBus. Nothing is evaluated: method bodies, `If`/`Else` and field lists are
//! skipped by their PkgLength. An opcode the walk does not know ends the
//! current term list and is counted in [`Namespace::partial`], never guessed.

pub const MAX_DEVICES: usize = 48;
pub const MAX_DEPTH: usize = 8;
pub const ID_LEN: usize = 16;

/// A fixed-size ACPI path such as `\_SB_.VMOD.VMBS`.
#[derive(Clone, Copy, Debug)]
pub struct Path {
    segs: [[u8; 4]; MAX_DEPTH],
    depth: u8,
    overflow: bool,
}

impl PartialEq for Path {
    fn eq(&self, o: &Path) -> bool {
        self.segments() == o.segments() && self.overflow == o.overflow
    }
}
impl Eq for Path {}

impl Path {
    pub const ROOT: Path = Path {
        segs: [[0; 4]; MAX_DEPTH],
        depth: 0,
        overflow: false,
    };
    pub fn segments(&self) -> &[[u8; 4]] {
        &self.segs[..self.depth as usize]
    }
    fn push(&mut self, s: [u8; 4]) {
        if (self.depth as usize) < MAX_DEPTH {
            self.segs[self.depth as usize] = s;
            self.depth += 1;
        } else {
            self.overflow = true;
        }
    }
    fn pop(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        self.segs[self.depth as usize] = [0; 4];
    }
    pub fn write<W: core::fmt::Write>(&self, w: &mut W) -> core::fmt::Result {
        w.write_char('\\')?;
        for (i, s) in self.segments().iter().enumerate() {
            if i > 0 {
                w.write_char('.')?;
            }
            for &c in s {
                w.write_char(c as char)?;
            }
        }
        Ok(())
    }
    pub fn last(&self) -> Option<[u8; 4]> {
        self.segments().last().copied()
    }
}

/// A hardware or compatible ID: a string (`"VMBUS"`) or a decoded EISA ID
/// (`PNP0A08`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    buf: [u8; ID_LEN],
    len: u8,
}

impl Id {
    pub const NONE: Id = Id {
        buf: [0; ID_LEN],
        len: 0,
    };
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("?")
    }
    pub fn is_some(&self) -> bool {
        self.len > 0
    }
    fn from_bytes(b: &[u8]) -> Id {
        let mut id = Id::NONE;
        for &c in b.iter().take(ID_LEN) {
            if !(0x20..0x7f).contains(&c) {
                return Id::NONE;
            }
            id.buf[id.len as usize] = c;
            id.len += 1;
        }
        id
    }
    /// Compressed EISA ID (ACPI 6.5 19.6.44, EISAID macro) to its 7 characters.
    pub fn eisa(v: u32) -> Id {
        let v = v.swap_bytes();
        let hex = b"0123456789ABCDEF";
        let l = |s: u32| b'@' + ((v >> s) & 0x1f) as u8;
        Id::from_bytes(&[
            l(26),
            l(21),
            l(16),
            hex[(v >> 12) as usize & 15],
            hex[(v >> 8) as usize & 15],
            hex[(v >> 4) as usize & 15],
            hex[v as usize & 15],
        ])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub path: Path,
    pub hid: Id,
    pub cid: Id,
}

/// The devices found in every definition block walked so far.
#[derive(Clone, Copy, Debug)]
pub struct Namespace {
    pub devices: [Device; MAX_DEVICES],
    pub count: usize,
    /// Devices beyond MAX_DEVICES, counted but not stored.
    pub dropped: usize,
    /// Term lists abandoned at an opcode the walk does not skip.
    pub partial: usize,
    /// First unknown opcode, for the report (0 when none).
    pub first_unknown: u16,
}

impl Default for Namespace {
    fn default() -> Self {
        Self::new()
    }
}

impl Namespace {
    pub const fn new() -> Self {
        Namespace {
            devices: [Device {
                path: Path::ROOT,
                hid: Id::NONE,
                cid: Id::NONE,
            }; MAX_DEVICES],
            count: 0,
            dropped: 0,
            partial: 0,
            first_unknown: 0,
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Device> {
        self.devices[..self.count].iter()
    }
    /// The Hyper-V VMBus device: `_HID` or `_CID` "VMBUS" or "VMBus".
    pub fn vmbus(&self) -> Option<&Device> {
        let is = |i: &Id| matches!(i.as_str(), "VMBUS" | "VMBus");
        self.iter().find(|d| is(&d.hid) || is(&d.cid))
    }
    fn find_mut(&mut self, p: &Path) -> Option<&mut Device> {
        self.devices[..self.count].iter_mut().find(|d| &d.path == p)
    }
    fn add(&mut self, p: &Path) {
        if self.find_mut(p).is_some() {
            return;
        }
        if self.count == MAX_DEVICES {
            self.dropped += 1;
            return;
        }
        self.devices[self.count] = Device {
            path: *p,
            hid: Id::NONE,
            cid: Id::NONE,
        };
        self.count += 1;
    }
}

/// Bytes with a cursor. Every read is bounds-checked and returns None at the end.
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
    /// PkgLength; returns the end offset of the package (the encoded length
    /// counts its own bytes).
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
    /// NameString relative to `scope`; returns the resolved path.
    fn name(&mut self, scope: &Path) -> Option<Path> {
        let mut p = *scope;
        match self.peek()? {
            b'\\' => {
                self.i += 1;
                p = Path::ROOT;
            }
            b'^' => {
                while self.peek()? == b'^' {
                    self.i += 1;
                    p.pop();
                }
            }
            _ => {}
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
        for _ in 0..n {
            let s = self.take(4)?;
            let ok = |c: u8, lead: bool| {
                c == b'_' || c.is_ascii_uppercase() || (!lead && c.is_ascii_digit())
            };
            if !ok(s[0], true) || !s[1..].iter().all(|&c| ok(c, false)) {
                return None;
            }
            p.push([s[0], s[1], s[2], s[3]]);
        }
        Some(p)
    }
    /// An integer constant term (the only TermArg form the walk accepts).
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

enum Data {
    Id(Id),
    Other,
}

/// DataRefObject after `Name`. Ids come from strings and EISA dwords.
fn data(c: &mut Cur<'_>) -> Option<Data> {
    match c.peek()? {
        0x0d => {
            c.i += 1;
            let s = c.i;
            while c.u8()? != 0 {}
            Some(Data::Id(Id::from_bytes(&c.b[s..c.i - 1])))
        }
        0x0c => {
            let v = c.int()? as u32;
            Some(Data::Id(Id::eisa(v)))
        }
        0x00 | 0x01 | 0xff | 0x0a | 0x0b | 0x0e => {
            c.int()?;
            Some(Data::Other)
        }
        0x11 => {
            c.i += 1;
            c.i = c.pkg_end()?;
            Some(Data::Other)
        }
        0x12 | 0x13 => {
            // A _CID may be a package of ids: keep the first one.
            c.i += 1;
            let end = c.pkg_end()?;
            let mut inner = Cur {
                b: &c.b[..end],
                i: c.i,
            };
            inner.u8()?; // NumElements
            let first = match inner.peek() {
                Some(0x0d) | Some(0x0c) => data(&mut inner),
                _ => None,
            };
            c.i = end;
            Some(first.unwrap_or(Data::Other))
        }
        0x5b if c.b.get(c.i + 1) == Some(&0x30) => {
            c.i += 2;
            Some(Data::Other)
        }
        _ => None,
    }
}

/// Walk one definition block body (the bytes after the 36-byte header).
pub fn walk(aml: &[u8], ns: &mut Namespace) {
    let mut c = Cur { b: aml, i: 0 };
    terms(&mut c, aml.len(), &Path::ROOT, None, ns, 0);
}

fn terms(
    c: &mut Cur<'_>,
    end: usize,
    scope: &Path,
    device: Option<&Path>,
    ns: &mut Namespace,
    depth: usize,
) {
    while c.i < end {
        let at = c.i;
        if term(c, end, scope, device, ns, depth).is_none() {
            ns.partial += 1;
            if ns.first_unknown == 0 {
                let op = c.b[at] as u16;
                ns.first_unknown = if op == 0x5b {
                    0x5b00 | *c.b.get(at + 1).unwrap_or(&0) as u16
                } else {
                    op.max(1)
                };
            }
            c.i = end;
            return;
        }
    }
}

fn term(
    c: &mut Cur<'_>,
    end: usize,
    scope: &Path,
    device: Option<&Path>,
    ns: &mut Namespace,
    depth: usize,
) -> Option<()> {
    let limit = |c: &Cur<'_>| (c.i <= end).then_some(());
    let op = c.u8()?;
    match op {
        // Scope
        0x10 => {
            let e = c.pkg_end()?;
            let p = c.name(scope)?;
            if depth < 16 {
                terms(c, e, &p, None, ns, depth + 1);
            }
            c.i = e;
        }
        // Name
        0x08 => {
            let p = c.name(scope)?;
            let d = data(c)?;
            if let (Some(dev), Data::Id(id)) = (device, d) {
                let mut parent = p;
                let last = parent.last();
                parent.pop();
                if &parent == dev {
                    if let Some(x) = ns.find_mut(dev) {
                        match last {
                            Some(s) if &s == b"_HID" => x.hid = id,
                            Some(s) if &s == b"_CID" => x.cid = id,
                            _ => {}
                        }
                    }
                }
            }
        }
        // Method, If, Else, While: skipped whole.
        0x14 | 0xa0 | 0xa1 | 0xa2 => c.i = c.pkg_end()?,
        // Alias
        0x06 => {
            c.name(scope)?;
            c.name(scope)?;
        }
        // External
        0x15 => {
            c.name(scope)?;
            c.take(2)?;
        }
        0x5b => match c.u8()? {
            // Device
            0x82 => {
                let e = c.pkg_end()?;
                let p = c.name(scope)?;
                ns.add(&p);
                if depth < 16 {
                    terms(c, e, &p, Some(&p), ns, depth + 1);
                }
                c.i = e;
            }
            // Processor, PowerResource, ThermalZone, Field, IndexField, BankField
            0x83 | 0x84 | 0x85 | 0x81 | 0x86 | 0x87 => c.i = c.pkg_end()?,
            // OperationRegion: name, space, offset, length
            0x80 => {
                c.name(scope)?;
                c.u8()?;
                c.int()?;
                c.int()?;
            }
            // Mutex: name, sync level
            0x01 => {
                c.name(scope)?;
                c.u8()?;
            }
            // Event
            0x02 => {
                c.name(scope)?;
            }
            _ => return None,
        },
        _ => return None,
    }
    limit(c)
}
