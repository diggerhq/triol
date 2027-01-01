//! The K05 scenario interpreter. One line of `vectors/*.txt` is one Darwin call; each call
//! prints one result line `L ok ...`, `L err ENAME` or `L unsupported what` (L is the script
//! line number). `tools/attrprobe.c` implements the same language over the real Mac calls,
//! so the two outputs compare byte for byte.
//!
//! getattrlist and getattrlistbulk records are printed as hex with volatile bytes shown as
//! `xx` (see [`mask_record`]): identities (device, fsid, inode numbers, owner), allocation
//! sizes, change and access times, and any time outside the band the scenario sets
//! ([`BAND_LO`], [`BAND_HI`]). Names, types, modes, flags, Finder info, sizes, set times,
//! entry counts, attribute references and variable data are compared exactly.

use crate::attr::{self, AttrList, Group, Shape};
use crate::err::{Errno, Error, Result};
use crate::fs::{fmt_dec, DProc, DarwinFs, F_GETPATH};
use crate::statfs::off as sfoff;
use tirol_vfs::consts::{AT_FDCWD, O_CREAT, O_EXCL, O_WRONLY, PATH_MAX};

pub const BAND_LO: i64 = 100_000_000;
pub const BAND_HI: i64 = 200_000_000;

pub const LINE_MAX: usize = 12 * 1024;
const HANDLES: usize = 10;
const MAX_NAMES: usize = 64;
const BULK_POOL: usize = 24 * 1024;
const BULK_MAX: usize = 64;

/// Where results go.
pub trait Sink {
    fn line(&mut self, s: &[u8]);
    /// Called for every Unsupported error (the guest prints `T0 UNSUPPORTED <launch> <what>`).
    fn unsupported(&mut self, what: &str);
}

/// An output line under construction.
pub struct Line {
    b: [u8; LINE_MAX],
    n: usize,
}

impl Line {
    pub const fn new() -> Line {
        Line {
            b: [0; LINE_MAX],
            n: 0,
        }
    }
    pub fn clear(&mut self) {
        self.n = 0;
    }
    /// Drops everything after the first `n` bytes.
    pub fn truncate(&mut self, n: usize) {
        self.n = self.n.min(n);
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
    pub fn s(&mut self, s: &[u8]) -> &mut Self {
        let k = s.len().min(LINE_MAX - self.n);
        self.b[self.n..self.n + k].copy_from_slice(&s[..k]);
        self.n += k;
        self
    }
    pub fn dec(&mut self, v: u64) -> &mut Self {
        let mut t = [0u8; 20];
        let mut i = t.len();
        let mut v = v;
        loop {
            i -= 1;
            t[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.s(&t[i..])
    }
    pub fn radix(&mut self, v: u64, r: u64) -> &mut Self {
        let mut t = [0u8; 24];
        let mut i = t.len();
        let mut v = v;
        loop {
            i -= 1;
            t[i] = b"0123456789abcdef"[(v % r) as usize];
            v /= r;
            if v == 0 {
                break;
            }
        }
        self.s(&t[i..])
    }
    pub fn hex(&mut self, bytes: &[u8]) -> &mut Self {
        for c in bytes {
            let h = [
                b"0123456789abcdef"[(c >> 4) as usize],
                b"0123456789abcdef"[(c & 15) as usize],
            ];
            self.s(&h);
        }
        self
    }
    /// Text with bytes outside printable ASCII (and backslash, space) as `\xHH`.
    pub fn text(&mut self, bytes: &[u8]) -> &mut Self {
        for &c in bytes {
            if c > 0x20 && c < 0x7f && c != b'\\' && c != b',' {
                self.s(&[c]);
            } else {
                self.s(b"\\x");
                self.hex(&[c]);
            }
        }
        self
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

/// Parses a number: `0x` hex, leading `0` octal, else decimal.
pub fn num(t: &[u8]) -> Option<u64> {
    let (digits, radix) = if let Some(h) = t.strip_prefix(b"0x") {
        (h, 16)
    } else if t.len() > 1 && t[0] == b'0' {
        (&t[1..], 8)
    } else {
        (t, 10)
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &c in digits {
        let d = (c as char).to_digit(radix)? as u64;
        v = v.checked_mul(u64::from(radix))?.checked_add(d)?;
    }
    Some(v)
}

/// Decodes a token: `\xHH` escapes; `-` is empty; `hex:...` is raw bytes.
pub fn unescape(t: &[u8], out: &mut [u8]) -> Option<usize> {
    if t == b"-" {
        return Some(0);
    }
    let mut n = 0;
    if let Some(h) = t.strip_prefix(b"hex:") {
        if h.len() % 2 != 0 || h.len() / 2 > out.len() {
            return None;
        }
        for pair in h.chunks(2) {
            let hi = (pair[0] as char).to_digit(16)?;
            let lo = (pair[1] as char).to_digit(16)?;
            out[n] = (hi * 16 + lo) as u8;
            n += 1;
        }
        return Some(n);
    }
    let mut i = 0;
    while i < t.len() {
        if n >= out.len() {
            return None;
        }
        if t[i] == b'\\' && t.get(i + 1) == Some(&b'x') && i + 3 < t.len() {
            let hi = (*t.get(i + 2)? as char).to_digit(16)?;
            let lo = (*t.get(i + 3)? as char).to_digit(16)?;
            out[n] = (hi * 16 + lo) as u8;
            i += 4;
        } else {
            out[n] = t[i];
            i += 1;
        }
        n += 1;
    }
    Some(n)
}

/// Bytes of `rec` a comparison must ignore, as a per-byte flag.
///
/// `req` is the requested attribute list and `inval` whether FSOPT_PACK_INVAL_ATTRS was set
/// (then dir and file attributes occupy space even when not returned).
pub fn mask_record(rec: &[u8], req: &AttrList, inval: bool, masked: &mut [bool]) {
    let n = rec.len().min(masked.len());
    masked[..n].fill(false);
    let rd = |at: usize| -> Option<u32> {
        rec.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut at = 4;
    let mut ret = *req;
    if req.common & attr::ATTR_CMN_RETURNED_ATTRS != 0 {
        if let (Some(c), Some(v), Some(d), Some(f)) = (rd(4), rd(8), rd(12), rd(16)) {
            ret = AttrList::new(c, v, d, f);
        }
        at += 20;
    }
    let mark = |from: usize, len: usize, masked: &mut [bool]| {
        for m in masked.iter_mut().take(n.min(from + len)).skip(from) {
            *m = true;
        }
    };
    for g in [Group::Cmn, Group::Vol, Group::Dir, Group::File] {
        let walk = match g {
            Group::Dir | Group::File if inval => req.mask(g),
            _ => ret.mask(g),
        };
        for b in 0..31 {
            if walk & (1 << b) == 0 {
                continue;
            }
            let hide = match g {
                Group::Cmn => matches!(
                    b,
                    1 | 2 | 4..=8 | 11 | 15 | 16 | 19..=21 | 23..=26 | 30
                ),
                Group::Vol => true,
                Group::Dir => matches!(b, 0 | 3 | 4),
                Group::File => matches!(b, 2 | 3 | 10 | 13),
            };
            match attr::shape(g, b) {
                Shape::Invalid => return,
                Shape::Fixed(k) => {
                    if hide {
                        mark(at, k, masked);
                    }
                    at += (k + 3) & !3;
                }
                Shape::Time => {
                    let sec = rec
                        .get(at..at + 8)
                        .map(|s| i64::from_le_bytes(s.try_into().unwrap()));
                    let shown = matches!(sec, Some(s) if (BAND_LO..BAND_HI).contains(&s));
                    if hide || !shown {
                        mark(at, 16, masked);
                    }
                    at += 16;
                }
                Shape::Ref => {
                    if hide {
                        mark(at, 8, masked);
                        if let (Some(off), Some(len)) = (rd(at), rd(at + 4)) {
                            let data = (at as i64 + i64::from(off as i32)) as usize;
                            mark(data, (len as usize + 3) & !3, masked);
                        }
                    }
                    at += 8;
                }
            }
        }
    }
}

/// Reads the name a record's ATTR_CMN_NAME reference points to (it is the first attribute
/// after the returned-attributes set).
pub fn record_name(rec: &[u8]) -> &[u8] {
    let at = 24;
    let (Some(o), Some(l)) = (rec.get(at..at + 4), rec.get(at + 4..at + 8)) else {
        return &[];
    };
    let off = i32::from_le_bytes(o.try_into().unwrap());
    let len = u32::from_le_bytes(l.try_into().unwrap()) as usize;
    let start = (at as i64 + i64::from(off)) as usize;
    rec.get(start..start + len.saturating_sub(1)).unwrap_or(&[])
}

/// Interpreter state: open handles and scratch buffers (large; allocate statically).
pub struct Interp {
    handles: [i32; HANDLES],
    pub line: Line,
    buf: [u8; attr::REC_MAX * 2],
    bulk: [u8; BULK_POOL],
    bulk_idx: [(u32, u32); BULK_MAX],
    names: [[u8; 256]; MAX_NAMES],
    name_len: [u8; MAX_NAMES],
    masked: [bool; attr::REC_MAX * 2],
}

impl Default for Interp {
    fn default() -> Self {
        Self::new()
    }
}

/// Splits a script line on spaces and tabs.
pub fn tokens<'a>(line: &'a [u8], out: &mut [&'a [u8]; 12]) -> usize {
    let mut n = 0;
    for t in line.split(|c| *c == b' ' || *c == b'\t') {
        if !t.is_empty() && n < out.len() {
            out[n] = t;
            n += 1;
        }
    }
    n
}

enum Out {
    /// Already written into `line` after `L ok`.
    Ok,
}

impl Interp {
    pub const fn new() -> Interp {
        Interp {
            handles: [-1; HANDLES],
            line: Line::new(),
            buf: [0; attr::REC_MAX * 2],
            bulk: [0; BULK_POOL],
            bulk_idx: [(0, 0); BULK_MAX],
            names: [[0; 256]; MAX_NAMES],
            name_len: [0; MAX_NAMES],
            masked: [false; attr::REC_MAX * 2],
        }
    }

    /// Runs a whole script.
    pub fn run(&mut self, fs: &mut DarwinFs, p: &mut DProc, script: &[u8], sink: &mut dyn Sink) {
        for (i, raw) in script.split(|c| *c == b'\n').enumerate() {
            let text = raw.strip_suffix(b"\r").unwrap_or(raw);
            let mut t: [&[u8]; 12] = [&[]; 12];
            let n = tokens(text, &mut t);
            if n == 0 || t[0].starts_with(b"#") {
                continue;
            }
            let no = (i + 1) as u64;
            self.line.clear();
            self.line.dec(no).s(b" ");
            let head = self.line.n;
            self.line.s(b"ok");
            let r = self.op(fs, p, &t[..n], no, sink);
            match r {
                Ok(Out::Ok) => {}
                Err(e) => {
                    self.line.n = head;
                    match e {
                        Error::Errno(en) => {
                            self.line.s(b"err ").s(en.name().as_bytes());
                        }
                        Error::Unsupported(w) => {
                            self.line.s(b"unsupported ").s(w.as_bytes());
                            sink.unsupported(w);
                        }
                        Error::Console(_) => {
                            self.line.s(b"err console");
                        }
                    }
                }
            }
            sink.line(self.line.as_bytes());
        }
    }

    fn handle(&self, t: &[u8]) -> Result<(usize, i32)> {
        let i = match t {
            [b'h', d] if d.is_ascii_digit() => (d - b'0') as usize,
            _ => return Err(Error::Errno(Errno::EINVAL)),
        };
        Ok((i, *self.handles.get(i).ok_or(Error::Errno(Errno::EINVAL))?))
    }

    /// A path token with `@hN` replaced by that handle's descriptor number.
    fn path<'a>(&self, t: &'a [u8], out: &'a mut [u8; PATH_MAX]) -> Result<&'a [u8]> {
        let mut n = 0;
        let mut i = 0;
        while i < t.len() {
            if t[i] == b'@' && i + 2 < t.len() && t[i + 1] == b'h' {
                let (_, fd) = self.handle(&t[i + 1..i + 3])?;
                let mut d = [0u8; 10];
                let k = fmt_dec(fd.max(0) as u32, &mut d);
                out[n..n + k].copy_from_slice(&d[..k]);
                n += k;
                i += 3;
            } else {
                if n >= PATH_MAX - 1 {
                    return Err(Error::Errno(Errno::ENAMETOOLONG));
                }
                out[n] = t[i];
                n += 1;
                i += 1;
            }
        }
        let mut tmp = [0u8; PATH_MAX];
        let m = unescape(&out[..n], &mut tmp).ok_or(Error::Errno(Errno::EINVAL))?;
        out[..m].copy_from_slice(&tmp[..m]);
        Ok(&out[..m])
    }

    fn op(
        &mut self,
        fs: &mut DarwinFs,
        p: &mut DProc,
        t: &[&[u8]],
        no: u64,
        sink: &mut dyn Sink,
    ) -> Result<Out> {
        let bad = Error::Errno(Errno::EINVAL);
        let arg =
            |i: usize| -> Result<&[u8]> { t.get(i).copied().ok_or(Error::Errno(Errno::EINVAL)) };
        let n = |i: usize| -> Result<u64> {
            t.get(i)
                .and_then(|s| num(s))
                .ok_or(Error::Errno(Errno::EINVAL))
        };
        let mut pa = [0u8; PATH_MAX];
        let mut pb = [0u8; PATH_MAX];
        match t[0] {
            b"umask" => {
                p.p.set_umask(n(1)? as u16);
            }
            b"mkdir" => {
                let a = self.path(arg(1)?, &mut pa)?;
                fs.mkdir(p, AT_FDCWD, a, n(2)? as u32)?;
            }
            b"file" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut body = [0u8; 1024];
                let k = unescape(arg(3)?, &mut body).ok_or(bad)?;
                let fd = fs.open(p, AT_FDCWD, a, O_CREAT | O_EXCL | O_WRONLY, n(2)? as u32)?;
                let r = fs.write(p, fd, &body[..k]);
                fs.close(p, fd)?;
                r?;
            }
            b"symlink" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let b = self.path(arg(2)?, &mut pb)?;
                fs.symlink(p, a, AT_FDCWD, b)?;
            }
            b"settimes" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut d = [0u8; 64];
                for k in 0..4 {
                    d[k * 16..k * 16 + 8].copy_from_slice(&(n(2 + k)? as i64).to_le_bytes());
                }
                let al = AttrList::new(
                    attr::ATTR_CMN_CRTIME
                        | attr::ATTR_CMN_MODTIME
                        | attr::ATTR_CMN_ACCTIME
                        | attr::ATTR_CMN_BKUPTIME,
                    0,
                    0,
                    0,
                );
                fs.setattrlist(p, a, &al, &d, 0)?;
            }
            b"setflags" | b"setmode" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let bit = if t[0] == b"setflags" {
                    attr::ATTR_CMN_FLAGS
                } else {
                    attr::ATTR_CMN_ACCESSMASK
                };
                let al = AttrList::new(bit, 0, 0, 0);
                fs.setattrlist(p, a, &al, &(n(2)? as u32).to_le_bytes(), 0)?;
            }
            b"setfinder" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut v = [0u8; 32];
                let k = unescape(arg(2)?, &mut v).ok_or(bad)?;
                if k != 32 {
                    return Err(bad);
                }
                let al = AttrList::new(attr::ATTR_CMN_FNDRINFO, 0, 0, 0);
                fs.setattrlist(p, a, &al, &v, 0)?;
            }
            b"setx" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut name = [0u8; 256];
                let nl = unescape(arg(2)?, &mut name).ok_or(bad)?;
                let v = &mut self.buf;
                let vl = unescape(arg(5)?, v).ok_or(bad)?;
                fs.setxattr(p, a, &name[..nl], &v[..vl], n(3)? as u32, n(4)? as u32)?;
            }
            b"getx" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut name = [0u8; 256];
                let nl = unescape(arg(2)?, &mut name).ok_or(bad)?;
                let size = n(4)? as usize;
                if size > self.buf.len() {
                    return Err(bad);
                }
                let (pos, opts) = (n(3)? as u32, n(5)? as u32);
                if size == 0 {
                    let k = fs.getxattr(p, a, &name[..nl], None, pos, opts)?;
                    self.line.s(b" ").dec(k as u64);
                } else {
                    let k =
                        fs.getxattr(p, a, &name[..nl], Some(&mut self.buf[..size]), pos, opts)?;
                    self.line.s(b" ").dec(k as u64).s(b" ");
                    let (line, buf) = (&mut self.line, &self.buf);
                    line.hex(&buf[..k]);
                }
            }
            b"lsx" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let k = fs.listxattr(p, a, Some(&mut self.buf), n(2)? as u32)?;
                let mut cnt = 0;
                for nm in self.buf[..k].split(|c| *c == 0).filter(|s| !s.is_empty()) {
                    if cnt < MAX_NAMES {
                        self.names[cnt][..nm.len()].copy_from_slice(nm);
                        self.name_len[cnt] = nm.len() as u8;
                        cnt += 1;
                    }
                }
                self.emit_names(cnt);
            }
            b"rmx" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut name = [0u8; 256];
                let nl = unescape(arg(2)?, &mut name).ok_or(bad)?;
                fs.removexattr(p, a, &name[..nl], n(3)? as u32)?;
            }
            b"gal" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let opts = n(2)? as u32;
                let al = AttrList::new(n(3)? as u32, n(4)? as u32, n(5)? as u32, n(6)? as u32);
                let size = n(7)? as usize;
                if size > self.buf.len() {
                    return Err(bad);
                }
                let k = fs.getattrlist(p, a, &al, &mut self.buf[..size], opts)?;
                let inval = opts & attr::FSOPT_PACK_INVAL_ATTRS != 0;
                self.line.s(b" ");
                self.emit_record(0, k, &al, inval, false);
            }
            b"bulk" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let opts = n(2)? as u32;
                let al = AttrList::new(n(3)? as u32, 0, n(4)? as u32, n(5)? as u32);
                let size = n(6)? as usize;
                if size > self.buf.len() {
                    return Err(bad);
                }
                let fd = fs.open_dir(p, a)?;
                let r = self.bulk(fs, p, fd, &al, size, opts);
                fs.close(p, fd)?;
                let cnt = r?;
                self.line.s(b" n=").dec(cnt as u64);
                self.sort_bulk(cnt);
                let inval = opts & attr::FSOPT_PACK_INVAL_ATTRS != 0;
                for i in 0..cnt {
                    sink.line(self.line.as_bytes());
                    self.line.clear();
                    self.line.dec(no).s(b" e ");
                    let (off, len) = self.bulk_idx[i];
                    self.emit_record(off as usize, len as usize, &al, inval, true);
                }
            }
            b"same" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let b = self.path(arg(2)?, &mut pb)?;
                let x = fs.stat(p, AT_FDCWD, a, true)?;
                let y = fs.stat(p, AT_FDCWD, b, true)?;
                self.line
                    .s(if x.ino == y.ino { b" same" } else { b" diff" });
            }
            b"sameh" => {
                let (_, fd) = self.handle(arg(1)?)?;
                let b = self.path(arg(2)?, &mut pb)?;
                let x = fs.fstat(p, fd)?;
                let y = fs.stat(p, AT_FDCWD, b, true)?;
                self.line
                    .s(if x.ino == y.ino { b" same" } else { b" diff" });
            }
            b"open" => {
                let (i, _) = self.handle(arg(1)?)?;
                let a = self.path(arg(2)?, &mut pa)?;
                let fd = fs.open(p, AT_FDCWD, a, n(3)? as u32, n(4)? as u32)?;
                self.handles[i] = fd;
            }
            b"close" => {
                // Keep the stale number: later uses see EBADF, as on the Mac.
                let (_, fd) = self.handle(arg(1)?)?;
                fs.close(p, fd)?;
            }
            b"fcntl" => {
                let (_, fd) = self.handle(arg(1)?)?;
                let v = fs.fcntl(p, fd, n(2)? as i32, n(3)?)?;
                self.line.s(b" ").dec(v);
            }
            b"getpath" => {
                let (_, fd) = self.handle(arg(1)?)?;
                let cmd = n(2)? as i32;
                if cmd != F_GETPATH && cmd != crate::fs::F_GETPATH_NOFIRMLINK {
                    return Err(bad);
                }
                let k = fs.getpath(p, fd, &mut pa)?;
                self.line.s(b" ").text(&pa[..k]);
            }
            b"clone" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let b = self.path(arg(2)?, &mut pb)?;
                fs.clonefile(p, a, b, n(3)? as u32)?;
            }
            b"stat" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let st = fs.stat(p, AT_FDCWD, a, n(2)? != 0)?;
                self.line
                    .s(b" mode=")
                    .radix(u64::from(st.mode), 8)
                    .s(b" nlink=")
                    .dec(u64::from(st.nlink))
                    .s(b" size=")
                    .dec(st.size as u64)
                    .s(b" flags=")
                    .radix(u64::from(st.flags), 16);
            }
            b"statfs" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let r = fs.statfs(p, a)?;
                let w = |o: usize| u32::from_le_bytes(r[o..o + 4].try_into().unwrap());
                let local = w(sfoff::FLAGS) & crate::statfs::MNT_LOCAL != 0;
                self.line
                    .s(b" bsize=")
                    .dec(u64::from(w(sfoff::BSIZE)))
                    .s(b" local=")
                    .dec(u64::from(local));
            }
            b"volcaps" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let r = fs.statfs(p, a)?;
                let on = &r[sfoff::MNTONNAME..sfoff::MNTONNAME + 1024];
                let on_len = on.iter().position(|c| *c == 0).unwrap_or(0);
                pb[..on_len].copy_from_slice(&on[..on_len]);
                let al = AttrList::new(0, attr::ATTR_VOL_INFO | attr::ATTR_VOL_CAPABILITIES, 0, 0);
                let k = fs.getattrlist(p, &pb[..on_len], &al, &mut self.buf[..256], 0)?;
                if k < 4 + 32 {
                    return Err(Error::Errno(Errno::ERANGE));
                }
                let w = |o: usize| u32::from_le_bytes(self.buf[o..o + 4].try_into().unwrap());
                let (fmt, valid) = (w(4), w(4 + 16));
                let bit = |m: u32| u64::from(valid & m != 0 && fmt & m != 0);
                let cs = bit(attr::VOL_CAP_FMT_CASE_SENSITIVE);
                let cp = bit(attr::VOL_CAP_FMT_CASE_PRESERVING);
                self.line.s(b" cs=").dec(cs).s(b" cp=").dec(cp);
            }
            b"pathconf" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let v = fs.pathconf(p, a, n(2)? as i32)?;
                self.line.s(b" ").dec(v as u64);
            }
            b"cat" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let fd = fs.open(p, AT_FDCWD, a, 0, 0)?;
                let r = fs.read(p, fd, &mut self.buf[..1024]);
                fs.close(p, fd)?;
                let k = r?;
                self.line.s(b" ");
                let (line, buf) = (&mut self.line, &self.buf);
                line.text(&buf[..k]);
            }
            b"rename" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let b = self.path(arg(2)?, &mut pb)?;
                fs.rename(p, a, b)?;
            }
            b"unlink" => {
                let a = self.path(arg(1)?, &mut pa)?;
                fs.unlink(p, AT_FDCWD, a)?;
            }
            b"rmdir" => {
                let a = self.path(arg(1)?, &mut pa)?;
                fs.rmdir(p, AT_FDCWD, a)?;
            }
            b"lsdir" => {
                let a = self.path(arg(1)?, &mut pa)?;
                let mut cnt = 0;
                let (names, lens) = (&mut self.names, &mut self.name_len);
                fs.list(p, a, |nm, _| {
                    if cnt < MAX_NAMES && nm.len() < 256 {
                        names[cnt][..nm.len()].copy_from_slice(nm);
                        lens[cnt] = nm.len() as u8;
                        cnt += 1;
                    }
                })?;
                self.emit_names(cnt);
            }
            _ => return Err(bad),
        }
        Ok(Out::Ok)
    }

    fn bulk(
        &mut self,
        fs: &mut DarwinFs,
        p: &mut DProc,
        fd: i32,
        al: &AttrList,
        size: usize,
        opts: u32,
    ) -> Result<usize> {
        let mut used = 0;
        let mut cnt = 0;
        loop {
            let k = fs.getattrlistbulk(p, fd, al, &mut self.buf[..size], opts)?;
            if k == 0 {
                return Ok(cnt);
            }
            let mut at = 0;
            for _ in 0..k {
                let len = u32::from_le_bytes(self.buf[at..at + 4].try_into().unwrap()) as usize;
                if len < 4 || at + len > size || cnt >= BULK_MAX || used + len > BULK_POOL {
                    return Err(Error::Errno(Errno::ERANGE));
                }
                self.bulk[used..used + len].copy_from_slice(&self.buf[at..at + len]);
                self.bulk_idx[cnt] = (used as u32, len as u32);
                used += len;
                cnt += 1;
                at += len;
            }
        }
    }

    fn sort_bulk(&mut self, cnt: usize) {
        // Insertion sort by record name (directory order is not specified on APFS).
        for i in 1..cnt {
            let mut j = i;
            while j > 0 {
                let (ao, al) = self.bulk_idx[j - 1];
                let (bo, bl) = self.bulk_idx[j];
                let a = record_name(&self.bulk[ao as usize..(ao + al) as usize]);
                let b = record_name(&self.bulk[bo as usize..(bo + bl) as usize]);
                if a <= b {
                    break;
                }
                self.bulk_idx.swap(j - 1, j);
                j -= 1;
            }
        }
    }

    /// Appends a record (from `buf`, or from the bulk pool) as masked hex.
    fn emit_record(&mut self, off: usize, len: usize, al: &AttrList, inval: bool, from_bulk: bool) {
        let rec = if from_bulk {
            &self.bulk[off..off + len]
        } else {
            &self.buf[off..off + len]
        };
        mask_record(rec, al, inval, &mut self.masked);
        for (i, c) in rec.iter().enumerate() {
            if self.masked[i] {
                self.line.s(b"xx");
            } else {
                self.line.hex(&[*c]);
            }
        }
    }

    fn emit_names(&mut self, cnt: usize) {
        let mut order = [0u8; MAX_NAMES];
        for (i, o) in order.iter_mut().enumerate().take(cnt) {
            *o = i as u8;
        }
        let key = |i: u8| &self.names[i as usize][..self.name_len[i as usize] as usize];
        order[..cnt].sort_unstable_by(|a, b| key(*a).cmp(key(*b)));
        self.line.s(b" ");
        if cnt == 0 {
            self.line.s(b"-");
        }
        for (k, i) in order[..cnt].iter().enumerate() {
            if k > 0 {
                self.line.s(b",");
            }
            let name = &self.names[*i as usize][..self.name_len[*i as usize] as usize];
            self.line.text(name);
        }
    }
}
