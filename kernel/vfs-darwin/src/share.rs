//! Host shares over virtio-fs: a host directory exported by `virtiofsd`, mounted at
//! `/Volumes/<tag>` with Darwin name semantics.
//!
//! Original code. Names resolve exactly first; when the daemon says ENOENT, the directory is
//! scanned for the stored spelling that is equal under the share's case mode and Unicode
//! normalization ([`eq_name`]), the way a Mac sees a case-insensitive volume even when the
//! host directory is case-sensitive. Darwin extended attributes map to the host's `user.`
//! namespace (`com.apple.quarantine` is `user.com.apple.quarantine` on the host); host
//! attributes outside `user.` are not shown.
//!
//! A share is reached through its own calls here ([`Share`]) and the `share` scenario;
//! routing the BSD calls through `/Volumes/<tag>` in [`DarwinFs`](crate::DarwinFs) is a
//! stub, like the rest of the syscall wiring.

use crate::err::{Errno, Error, Result};
use crate::fold::eq_name;
use crate::fs::Case;
use crate::fuse::{dirents, Attr, Client, Entry, Transport, CHUNK, ROOT_ID};
use crate::script::{tokens, unescape, Line, Sink};

const DEPTH: usize = 64;
const XATTR_PREFIX: &[u8] = b"user.";
const NAMES: usize = 32;

pub struct Share<T: Transport> {
    pub c: Client<T>,
    case: Case,
    tag: [u8; 36],
    tag_len: usize,
}

fn enoent<T>() -> Result<T> {
    Err(Error::Errno(Errno::ENOENT))
}

impl<T: Transport> Share<T> {
    /// Starts the FUSE session. `tag` names the mount point `/Volumes/<tag>`.
    pub fn mount(t: T, tag: &[u8], case: Case) -> Result<Self> {
        if tag.is_empty() || tag.len() > 36 || tag.contains(&b'/') {
            return Err(Error::Errno(Errno::EINVAL));
        }
        let mut s = Share {
            c: Client::new(t),
            case,
            tag: [0; 36],
            tag_len: tag.len(),
        };
        s.tag[..tag.len()].copy_from_slice(tag);
        s.c.init()?;
        Ok(s)
    }

    pub fn tag(&self) -> &[u8] {
        &self.tag[..self.tag_len]
    }

    /// The mode the share answers with; `swap-case` inverts it, as for every volume.
    pub fn case(&self) -> Case {
        if cfg!(feature = "swap-case") {
            match self.case {
                Case::Sensitive => Case::Insensitive,
                Case::Insensitive => Case::Sensitive,
            }
        } else {
            self.case
        }
    }

    /// Strips `/Volumes/<tag>` from an absolute path; what is left is share-relative. Paths
    /// outside `/Volumes` are EXDEV (another volume).
    fn inside<'a>(&self, path: &'a [u8]) -> Result<&'a [u8]> {
        let rest = path
            .strip_prefix(b"/Volumes/")
            .ok_or(Error::Errno(Errno::EXDEV))?;
        let (first, rest) = match rest.iter().position(|c| *c == b'/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, &b""[..]),
        };
        // /Volumes lives on the case-insensitive root; another name there is not mounted.
        if !eq_name(first, self.tag(), true) {
            return enoent();
        }
        Ok(rest)
    }

    /// Finds `name` in `dir`: exactly, else by scanning for an equal stored spelling.
    fn child(&mut self, dir: u64, name: &[u8]) -> Result<Entry> {
        match self.c.lookup(dir, name) {
            Err(Error::Errno(Errno::ENOENT)) => {}
            r => return r,
        }
        let ci = self.case() == Case::Insensitive;
        let mut stored = [0u8; 256];
        let mut len = 0;
        self.scan(dir, |n| {
            if len == 0 && n != b"." && n != b".." && eq_name(n, name, ci) {
                stored[..n.len()].copy_from_slice(n);
                len = n.len();
            }
        })?;
        if len == 0 {
            return enoent();
        }
        self.c.lookup(dir, &stored[..len])
    }

    /// Calls `f` with every name in directory `dir` (including `.` and `..`).
    fn scan(&mut self, dir: u64, mut f: impl FnMut(&[u8])) -> Result<()> {
        let fh = self.c.opendir(dir)?;
        let mut buf = [0u8; CHUNK];
        let mut off = 0u64;
        let r = loop {
            let n = match self.c.readdir(dir, fh, off, &mut buf) {
                Ok(n) => n,
                Err(e) => break Err(e),
            };
            if n == 0 {
                break Ok(());
            }
            let mut last = off;
            for d in dirents(&buf[..n]) {
                if d.name.len() <= 255 {
                    f(d.name);
                }
                last = d.off;
            }
            if last == off {
                break Err(Error::Errno(Errno::EIO));
            }
            off = last;
        };
        self.c.releasedir(dir, fh)?;
        r
    }

    /// Resolves an absolute `/Volumes/<tag>/...` path without following symlinks.
    pub fn resolve(&mut self, path: &[u8]) -> Result<Entry> {
        let rel = self.inside(path)?;
        let mut stack = [0u64; DEPTH];
        let mut depth = 0;
        let mut cur = Entry {
            node: ROOT_ID,
            attr: self.c.getattr(ROOT_ID)?,
        };
        for comp in rel.split(|c| *c == b'/') {
            match comp {
                b"" | b"." => continue,
                b".." => {
                    if depth == 0 {
                        return Err(Error::Unsupported("share_dotdot_root"));
                    }
                    depth -= 1;
                    let node = stack[depth];
                    cur = Entry {
                        node,
                        attr: self.c.getattr(node)?,
                    };
                    continue;
                }
                _ => {}
            }
            if cur.attr.mode & 0o170000 != 0o040000 {
                return Err(Error::Errno(Errno::ENOTDIR));
            }
            if depth == DEPTH {
                return Err(Error::Errno(Errno::ENAMETOOLONG));
            }
            stack[depth] = cur.node;
            depth += 1;
            cur = self.child(cur.node, comp)?;
        }
        Ok(cur)
    }

    /// Splits `path` into its parent entry and last name.
    fn parent<'a>(&mut self, path: &'a [u8]) -> Result<(Entry, &'a [u8])> {
        let i = path
            .iter()
            .rposition(|c| *c == b'/')
            .ok_or(Error::Errno(Errno::EINVAL))?;
        let dir = if i == 0 { &b"/"[..] } else { &path[..i] };
        let name = &path[i + 1..];
        if name.is_empty() || name == b"." || name == b".." {
            return Err(Error::Errno(Errno::EINVAL));
        }
        Ok((self.resolve(dir)?, name))
    }

    pub fn stat(&mut self, path: &[u8]) -> Result<Attr> {
        Ok(self.resolve(path)?.attr)
    }

    /// Reads a regular file from the start into `out`.
    pub fn read_file(&mut self, path: &[u8], out: &mut [u8]) -> Result<usize> {
        let e = self.resolve(path)?;
        if e.attr.mode & 0o170000 == 0o040000 {
            return Err(Error::Errno(Errno::EISDIR));
        }
        let fh = self.c.open(e.node)?;
        let mut n = 0;
        let r = loop {
            if n == out.len() {
                break Ok(n);
            }
            match self.c.read(e.node, fh, n as u64, &mut out[n..]) {
                Ok(0) => break Ok(n),
                Ok(k) => n += k,
                Err(err) => break Err(err),
            }
        };
        self.c.release(e.node, fh)?;
        r
    }

    /// Calls `f` with each name in a directory, without `.` and `..`, in host order.
    pub fn list(&mut self, path: &[u8], mut f: impl FnMut(&[u8])) -> Result<()> {
        let e = self.resolve(path)?;
        self.scan(e.node, |n| {
            if n != b"." && n != b".." {
                f(n)
            }
        })
    }

    fn host_name(name: &[u8], out: &mut [u8; 256]) -> Result<usize> {
        let n = XATTR_PREFIX.len() + name.len();
        if name.is_empty() || name.contains(&0) || n > 255 {
            return Err(Error::Errno(Errno::EINVAL));
        }
        out[..XATTR_PREFIX.len()].copy_from_slice(XATTR_PREFIX);
        out[XATTR_PREFIX.len()..n].copy_from_slice(name);
        Ok(n)
    }

    pub fn getxattr(&mut self, path: &[u8], name: &[u8], out: &mut [u8]) -> Result<usize> {
        let e = self.resolve(path)?;
        let mut h = [0u8; 256];
        let n = Self::host_name(name, &mut h)?;
        self.c.getxattr(e.node, &h[..n], out)
    }

    pub fn setxattr(&mut self, path: &[u8], name: &[u8], value: &[u8]) -> Result<()> {
        let e = self.resolve(path)?;
        let mut h = [0u8; 256];
        let n = Self::host_name(name, &mut h)?;
        self.c.setxattr(e.node, &h[..n], value)
    }

    /// Calls `f` with each Darwin attribute name (host `user.` names, prefix removed).
    pub fn listxattr(&mut self, path: &[u8], mut f: impl FnMut(&[u8])) -> Result<()> {
        let e = self.resolve(path)?;
        let mut buf = [0u8; CHUNK];
        let n = self.c.listxattr(e.node, &mut buf)?;
        for name in buf[..n].split(|c| *c == 0) {
            if let Some(d) = name.strip_prefix(XATTR_PREFIX) {
                if !d.is_empty() {
                    f(d);
                }
            }
        }
        Ok(())
    }

    /// Creates an empty file; EEXIST if an equal name is already there.
    pub fn create(&mut self, path: &[u8], mode: u32) -> Result<Entry> {
        let (dir, name) = self.parent(path)?;
        match self.child(dir.node, name) {
            Ok(_) => return Err(Error::Errno(Errno::EEXIST)),
            Err(Error::Errno(Errno::ENOENT)) => {}
            Err(e) => return Err(e),
        }
        self.c.create(dir.node, name, mode)
    }

    pub fn mkdir(&mut self, path: &[u8], mode: u32) -> Result<Entry> {
        let (dir, name) = self.parent(path)?;
        match self.child(dir.node, name) {
            Ok(_) => return Err(Error::Errno(Errno::EEXIST)),
            Err(Error::Errno(Errno::ENOENT)) => {}
            Err(e) => return Err(e),
        }
        self.c.mkdir(dir.node, name, mode)
    }
}

/// The `share` scenario: one line of `vectors/share.txt` is one call on the share, printed
/// as `L ok ...` or `L err ENAME` like the other scenarios.
pub struct ShareInterp {
    line: Line,
    names: [[u8; 256]; NAMES],
    name_len: [u8; NAMES],
    data: [u8; CHUNK],
}

impl Default for ShareInterp {
    fn default() -> Self {
        Self::new()
    }
}

impl ShareInterp {
    pub const fn new() -> Self {
        ShareInterp {
            line: Line::new(),
            names: [[0; 256]; NAMES],
            name_len: [0; NAMES],
            data: [0; CHUNK],
        }
    }

    pub fn run<T: Transport>(&mut self, sh: &mut Share<T>, script: &[u8], sink: &mut dyn Sink) {
        for (i, raw) in script.split(|c| *c == b'\n').enumerate() {
            let text = raw.strip_suffix(b"\r").unwrap_or(raw);
            let mut t: [&[u8]; 12] = [&[]; 12];
            let n = tokens(text, &mut t);
            if n == 0 || t[0].starts_with(b"#") {
                continue;
            }
            self.line.clear();
            self.line.dec((i + 1) as u64).s(b" ");
            let head = self.line.as_bytes().len();
            self.line.s(b"ok");
            if let Err(e) = self.op(sh, &t[..n]) {
                self.line.truncate(head);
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
            sink.line(self.line.as_bytes());
        }
    }

    /// Sorted, comma-separated names gathered in `self.names`.
    fn emit_names(&mut self, cnt: usize) {
        let mut idx = [0usize; NAMES];
        for (i, x) in idx.iter_mut().enumerate() {
            *x = i;
        }
        let (names, lens) = (&self.names, &self.name_len);
        let key = |i: usize| &names[i][..lens[i] as usize];
        idx[..cnt].sort_unstable_by(|a, b| key(*a).cmp(key(*b)));
        self.line.s(b" ");
        for (k, &i) in idx[..cnt].iter().enumerate() {
            if k > 0 {
                self.line.s(b",");
            }
            self.line.text(key(i));
        }
    }

    fn collect(&mut self) -> impl FnMut(&[u8]) + '_ {
        let mut cnt = 0;
        let (names, lens) = (&mut self.names, &mut self.name_len);
        for l in lens.iter_mut() {
            *l = 0;
        }
        move |n: &[u8]| {
            if cnt < NAMES && n.len() < 256 {
                names[cnt][..n.len()].copy_from_slice(n);
                lens[cnt] = n.len() as u8;
                cnt += 1;
            }
        }
    }

    fn count(&self) -> usize {
        self.name_len.iter().take_while(|l| **l > 0).count()
    }

    fn op<T: Transport>(&mut self, sh: &mut Share<T>, t: &[&[u8]]) -> Result<()> {
        let inval = Error::Errno(Errno::EINVAL);
        let mut pa = [0u8; 1024];
        let mut pb = [0u8; 1024];
        let arg = |i: usize, out: &mut [u8; 1024]| -> Result<usize> {
            let s = t.get(i).ok_or(inval)?;
            unescape(s, out).ok_or(inval)
        };
        match t[0] {
            b"tag" => {
                let tag = sh.tag();
                self.line.s(b" ").text(tag);
            }
            b"ls" => {
                let a = arg(1, &mut pa)?;
                {
                    let mut f = self.collect();
                    sh.list(&pa[..a], &mut f)?;
                }
                let cnt = self.count();
                self.emit_names(cnt);
            }
            b"stat" => {
                let a = arg(1, &mut pa)?;
                let at = sh.stat(&pa[..a])?;
                let kind: &[u8] = match at.mode & 0o170000 {
                    0o040000 => b"dir",
                    0o100000 => b"file",
                    0o120000 => b"link",
                    _ => b"other",
                };
                self.line.s(b" ").s(kind).s(b" mode=0");
                self.line.radix((at.mode & 0o7777) as u64, 8);
                if at.mode & 0o170000 != 0o040000 {
                    self.line.s(b" size=").dec(at.size);
                }
            }
            b"cat" => {
                let a = arg(1, &mut pa)?;
                let mut buf = [0u8; CHUNK];
                let n = sh.read_file(&pa[..a], &mut buf)?;
                self.line.s(b" ").text(&buf[..n]);
            }
            b"same" => {
                let a = arg(1, &mut pa)?;
                let b = arg(2, &mut pb)?;
                let x = sh.resolve(&pa[..a])?.attr.ino;
                let y = sh.resolve(&pb[..b])?.attr.ino;
                self.line.s(if x == y { b" same" } else { b" differ" });
            }
            b"lsx" => {
                let a = arg(1, &mut pa)?;
                {
                    let mut f = self.collect();
                    sh.listxattr(&pa[..a], &mut f)?;
                }
                let cnt = self.count();
                self.emit_names(cnt);
            }
            b"getx" => {
                let a = arg(1, &mut pa)?;
                let b = arg(2, &mut pb)?;
                let n = sh.getxattr(&pa[..a], &pb[..b], &mut self.data)?;
                self.line.s(b" ").text(&self.data[..n]);
            }
            b"setx" => {
                let a = arg(1, &mut pa)?;
                let b = arg(2, &mut pb)?;
                let mut pc = [0u8; 1024];
                let c = arg(3, &mut pc)?;
                sh.setxattr(&pa[..a], &pb[..b], &pc[..c])?;
            }
            b"file" => {
                let a = arg(1, &mut pa)?;
                sh.create(&pa[..a], 0o644)?;
            }
            b"mkdir" => {
                let a = arg(1, &mut pa)?;
                sh.mkdir(&pa[..a], 0o755)?;
            }
            b"statfs" => {
                let a = arg(1, &mut pa)?;
                let e = sh.resolve(&pa[..a])?;
                let s = sh.c.statfs(e.node)?;
                self.line.s(b" namemax=").dec(s.namelen as u64);
            }
            _ => return Err(inval),
        }
        Ok(())
    }
}
