//! `DarwinFs`: one volume with Darwin semantics over an F01 tree.
//!
//! F01 resolves names byte-exactly. On a case-insensitive volume this layer first rewrites a
//! path into its canonical spelling: it resolves every symbolic link itself and replaces each
//! existing component with the stored name that matches it under [`crate::fold::eq_ci`]. The
//! result has no symbolic links except, when not following, the last component. F01 then
//! sees only exact names, so every F01 errno rule still applies. A missing last component
//! keeps the caller's spelling (case-preserving create). On a case-sensitive volume paths
//! pass through unchanged, so behaviour is exactly F01's.
//!
//! Metadata F01 does not store (mode changes, file flags, owner, settable times) lives in a
//! per-inode side table; extended attributes live in [`Xattrs`].

use crate::err::{err, Errno, Error, Result};
use crate::fold::eq_ci;
use crate::xattr::{self, Xattrs};
use tirol_vfs::consts::{
    AT_FDCWD, MAXSYMLINKS, MAX_NODES, NAME_MAX, O_ACCMODE, O_CREAT, O_DIRECTORY, O_RDONLY,
    O_WRONLY, PATH_MAX, S_IFDIR, S_IFLNK, S_IFMT, S_IFREG,
};
use tirol_vfs::stat::Timespec;
use tirol_vfs::{Kind, Proc, Slot, Stat, Vfs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Sensitive,
    Insensitive,
}

pub const F_GETPATH: i32 = 50;
pub const F_RDAHEAD: i32 = 45;
pub const F_NOCACHE: i32 = 48;
pub const F_FULLFSYNC: i32 = 51;
pub const F_BARRIERFSYNC: i32 = 85;
pub const F_GETPATH_NOFIRMLINK: i32 = 102;

pub const CLONE_NOFOLLOW: u32 = 0x1;
pub const CLONE_NOOWNERCOPY: u32 = 0x2;
pub const CLONE_ACL: u32 = 0x4;

pub const PC_CASE_SENSITIVE: i32 = 11;
pub const PC_CASE_PRESERVING: i32 = 12;

/// An absolute path in a fixed buffer.
#[derive(Clone, Copy)]
pub struct PathBuf {
    buf: [u8; PATH_MAX],
    len: usize,
}

impl PathBuf {
    pub const fn root() -> PathBuf {
        let mut buf = [0; PATH_MAX];
        buf[0] = b'/';
        PathBuf { buf, len: 1 }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
    pub fn from_bytes(b: &[u8]) -> Result<PathBuf> {
        if b.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        let mut p = PathBuf {
            buf: [0; PATH_MAX],
            len: b.len(),
        };
        p.buf[..b.len()].copy_from_slice(b);
        Ok(p)
    }
    pub(crate) fn push(&mut self, name: &[u8]) -> Result<()> {
        let sep = usize::from(self.len > 1);
        if self.len + sep + name.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        if sep == 1 {
            self.buf[self.len] = b'/';
        }
        self.buf[self.len + sep..self.len + sep + name.len()].copy_from_slice(name);
        self.len += sep + name.len();
        Ok(())
    }
    fn push_raw(&mut self, tail: &[u8]) -> Result<()> {
        if self.len + 1 + tail.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        if self.len > 1 {
            self.buf[self.len] = b'/';
            self.len += 1;
        }
        self.buf[self.len..self.len + tail.len()].copy_from_slice(tail);
        self.len += tail.len();
        Ok(())
    }
    fn pop(&mut self) {
        while self.len > 1 && self.buf[self.len - 1] != b'/' {
            self.len -= 1;
        }
        if self.len > 1 {
            self.len -= 1;
        }
    }
    /// The last component (empty for the root).
    pub fn name(&self) -> &[u8] {
        let b = self.as_bytes();
        match b.iter().rposition(|c| *c == b'/') {
            Some(i) => &b[i + 1..],
            None => b,
        }
    }
    /// The containing directory.
    pub fn parent(&self) -> PathBuf {
        let mut p = *self;
        p.pop();
        p
    }
}

/// Per-process state: F01's descriptor table plus this layer's working directory spelling.
pub struct DProc {
    pub p: Proc,
    cwd: PathBuf,
}

impl DProc {
    pub fn proc(&self) -> &Proc {
        &self.p
    }
}

/// Metadata kept beside F01's node (which only stores mode at creation and its own clock).
#[derive(Clone, Copy, Default)]
pub struct Meta {
    ino: u64,
    pub perm: Option<u16>,
    pub flags: u32,
    pub uid: u32,
    pub gid: u32,
    pub crtime: Option<Timespec>,
    /// A set modification time, valid while F01's own mtime is still `mtime_base`.
    pub mtime: Option<(Timespec, i64)>,
    pub atime: Option<Timespec>,
    pub bkuptime: Timespec,
}

/// Volume identity reported by statfs and getattrlist.
#[derive(Clone, Copy)]
pub struct VolInfo {
    pub name: &'static [u8],
    pub mount_on: &'static [u8],
    pub mount_from: &'static [u8],
    pub fsid: [i32; 2],
    pub root: bool,
}

pub struct DarwinFs {
    pub vfs: Vfs,
    case: Case,
    pub xattrs: Xattrs,
    meta: [Meta; MAX_NODES],
    pub vol: VolInfo,
    /// A descriptor-free process for `walk` (absolute paths only). Made by the first
    /// `new_proc`, before which nothing but the root exists; it pins the root for good.
    walker: Option<Proc>,
}

/// What a path names after canonical resolution.
pub struct Found {
    pub path: PathBuf,
    pub stat: Stat,
}

fn is_dev_fd(path: &[u8]) -> Option<Option<i32>> {
    if path == b"/dev/fd" {
        return Some(None);
    }
    let n = path.strip_prefix(b"/dev/fd/")?;
    if n.is_empty() || n.len() > 9 || !n.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut v = 0i32;
    for d in n {
        v = v * 10 + i32::from(d - b'0');
    }
    Some(Some(v))
}

impl DarwinFs {
    pub const fn new(case: Case, vol: VolInfo) -> DarwinFs {
        DarwinFs {
            vfs: Vfs::new(),
            case,
            xattrs: Xattrs::new(),
            meta: [Meta {
                ino: 0,
                perm: None,
                flags: 0,
                uid: 0,
                gid: 0,
                crtime: None,
                mtime: None,
                atime: None,
                bkuptime: Timespec { sec: 0, nsec: 0 },
            }; MAX_NODES],
            vol,
            walker: None,
        }
    }

    /// The mode the volume answers with. The `swap-case` feature inverts it (negative control).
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

    pub fn new_proc(&mut self) -> DProc {
        if self.walker.is_none() {
            self.walker = Some(self.vfs.new_proc());
        }
        DProc {
            p: self.vfs.new_proc(),
            cwd: PathBuf::root(),
        }
    }

    pub fn exit_proc(&mut self, p: &mut DProc) -> usize {
        self.vfs.exit_proc(&mut p.p)
    }

    // ----- metadata side table

    fn meta_of(&self, ino: u64) -> Option<&Meta> {
        self.meta.iter().find(|m| m.ino == ino && ino != 0)
    }

    fn meta_mut(&mut self, ino: u64) -> Result<&mut Meta> {
        if let Some(i) = self.meta.iter().position(|m| m.ino == ino) {
            return Ok(&mut self.meta[i]);
        }
        let i = match self.meta.iter().position(|m| m.ino == 0) {
            Some(i) => i,
            None => {
                self.gc();
                self.meta
                    .iter()
                    .position(|m| m.ino == 0)
                    .ok_or(Errno::ENOSPC)?
            }
        };
        self.meta[i] = Meta {
            ino,
            ..Meta::default()
        };
        Ok(&mut self.meta[i])
    }

    /// Drops side-table rows and attributes of inodes no longer reachable from the root.
    /// Only run when a table is full. An unlinked file still open loses them (documented).
    pub fn gc(&mut self) {
        let mut live = [0u64; MAX_NODES];
        let mut n = 0;
        self.walk(&mut |st| {
            if n < live.len() {
                live[n] = st.ino;
                n += 1;
            }
        });
        let live = &live[..n];
        for m in self.meta.iter_mut() {
            if m.ino != 0 && !live.contains(&m.ino) {
                *m = Meta::default();
            }
        }
        for ino in live_missing(&self.xattrs, live) {
            self.xattrs.forget(ino);
        }
    }

    /// Calls `f` with the raw stat of every object reachable from the root (each hard link
    /// once per name; symbolic links not followed).
    pub fn walk(&self, f: &mut dyn FnMut(&Stat)) {
        // Not `Vfs::new().new_proc()`: that put a whole tree (~360 KiB) on the stack.
        if let Some(p) = &self.walker {
            self.walk_dir(p, &PathBuf::root(), f, 0);
        }
    }

    fn walk_dir(&self, p: &Proc, dir: &PathBuf, f: &mut dyn FnMut(&Stat), depth: u32) {
        if let Ok(st) = self.vfs.stat(p, AT_FDCWD, dir.as_bytes(), false) {
            f(&st);
        }
        if depth > 64 {
            return;
        }
        // Children in batches so the stack stays small.
        const B: usize = 8;
        let mut skip = 0;
        loop {
            let mut names = [[0u8; NAME_MAX]; B];
            let mut lens = [0usize; B];
            let (mut k, mut seen) = (0, 0);
            let _ = self.vfs.for_each_entry(p, dir.as_bytes(), |name, _| {
                if seen >= skip && k < B {
                    names[k][..name.len()].copy_from_slice(name);
                    lens[k] = name.len();
                    k += 1;
                }
                seen += 1;
            });
            for i in 0..k {
                let mut c = *dir;
                if c.push(&names[i][..lens[i]]).is_err() {
                    continue;
                }
                match self.vfs.stat(p, AT_FDCWD, c.as_bytes(), false) {
                    Ok(st) if st.mode & S_IFMT == S_IFDIR => self.walk_dir(p, &c, f, depth + 1),
                    Ok(st) => f(&st),
                    Err(_) => {}
                }
            }
            skip += k;
            if k < B {
                break;
            }
        }
    }

    /// F01's stat with this layer's metadata applied.
    pub fn merge(&self, mut st: Stat) -> Stat {
        if let Some(m) = self.meta_of(st.ino) {
            if let Some(perm) = m.perm {
                st.mode = (st.mode & S_IFMT) | perm;
            }
            st.flags = m.flags;
            st.uid = m.uid;
            st.gid = m.gid;
            if let Some(t) = m.crtime {
                st.birthtime = t;
            }
            if let Some((t, base)) = m.mtime {
                if st.mtime.sec == base {
                    st.mtime = t;
                }
            }
            if let Some(t) = m.atime {
                st.atime = t;
            }
        }
        st
    }

    pub fn bkuptime(&self, ino: u64) -> Timespec {
        self.meta_of(ino)
            .map_or(Timespec::default(), |m| m.bkuptime)
    }

    /// Applies settable metadata (setattrlist, chmod, chflags, utimes).
    pub fn set_meta(
        &mut self,
        ino: u64,
        f: impl FnOnce(&mut Meta, &Stat),
        raw: &Stat,
    ) -> Result<()> {
        let raw = *raw;
        let m = self.meta_mut(ino)?;
        f(m, &raw);
        Ok(())
    }

    // ----- path resolution

    fn base_dir(&self, p: &DProc, dirfd: i32) -> Result<PathBuf> {
        if dirfd == AT_FDCWD {
            return Ok(p.cwd);
        }
        let st = self.vfs.fstat(&p.p, dirfd)?;
        if st.mode & S_IFMT != S_IFDIR {
            return err(Errno::ENOTDIR);
        }
        let mut out = [0u8; PATH_MAX];
        let n = self.vfs.getpath(&p.p, dirfd, &mut out)?;
        PathBuf::from_bytes(&out[..n])
    }

    /// Canonical absolute spelling of `path` (see the module comment). Trailing slashes are
    /// kept so F01 applies its ENOTDIR rule.
    pub fn resolve(&self, p: &DProc, dirfd: i32, path: &[u8], follow: bool) -> Result<PathBuf> {
        if path.is_empty() {
            return err(Errno::ENOENT);
        }
        if path.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        let mut out = if path[0] == b'/' {
            PathBuf::root()
        } else {
            self.base_dir(p, dirfd)?
        };
        // The unprocessed rest of the path; symbolic link targets are spliced in front.
        let mut rest = [0u8; 2 * PATH_MAX];
        let mut rlen = path.len();
        rest[..rlen].copy_from_slice(path);
        let mut start = 0;
        let mut links = 0;
        let slash = path.len() > 1 && path[path.len() - 1] == b'/';
        let ci = self.case() == Case::Insensitive;
        loop {
            while start < rlen && rest[start] == b'/' {
                start += 1;
            }
            if start == rlen {
                break;
            }
            let end = rest[start..rlen]
                .iter()
                .position(|c| *c == b'/')
                .map_or(rlen, |i| start + i);
            let comp = &rest[start..end];
            let last = rest[end..rlen].iter().all(|c| *c == b'/');
            if comp == b"." {
                start = end;
                continue;
            }
            if comp == b".." {
                out.pop();
                start = end;
                continue;
            }
            if comp.len() > NAME_MAX {
                return err(Errno::ENAMETOOLONG);
            }
            // Find the stored spelling.
            let mut stored = [0u8; NAME_MAX];
            let mut slen = comp.len();
            stored[..slen].copy_from_slice(comp);
            if ci && is_dev_fd(out.as_bytes()).is_none() {
                let (mut found, mut exact) = (false, false);
                let listed = self.vfs.for_each_entry(&p.p, out.as_bytes(), |name, _| {
                    if exact {
                        return;
                    }
                    if name == comp || (!found && eq_ci(name, comp)) {
                        stored[..name.len()].copy_from_slice(name);
                        slen = name.len();
                        found = true;
                        exact = name == comp;
                    }
                });
                if listed.is_err() || !found {
                    // Not a directory, or missing: keep the caller's spelling and let F01
                    // give its errno (or create the last component as spelled).
                    out.push_raw(&rest[start..rlen])?;
                    return Ok(out);
                }
            }
            let mut next = out;
            next.push(&stored[..slen])?;
            // Both modes expand links here, so `..` after a link and the NAME/FULLPATH of a
            // followed link come from the target, as on Darwin.
            let is_link = matches!(
                self.vfs.stat(&p.p, AT_FDCWD, next.as_bytes(), false),
                Ok(st) if st.mode & S_IFMT == S_IFLNK
            );
            if is_link && (!last || follow || slash) {
                links += 1;
                if links > MAXSYMLINKS {
                    return err(Errno::ELOOP);
                }
                let mut target = [0u8; PATH_MAX];
                let tl = self
                    .vfs
                    .readlink(&p.p, AT_FDCWD, next.as_bytes(), &mut target)?;
                if tl == 0 {
                    return err(Errno::ENOENT);
                }
                let tail_len = rlen - end;
                if tl + tail_len >= rest.len() {
                    return err(Errno::ENAMETOOLONG);
                }
                rest.copy_within(end..rlen, tl);
                rest[..tl].copy_from_slice(&target[..tl]);
                rlen = tl + tail_len;
                start = 0;
                if target[0] == b'/' {
                    out = PathBuf::root();
                }
                continue;
            }
            out = next;
            start = end;
        }
        if slash && out.len > 1 {
            if out.len + 1 >= PATH_MAX {
                return err(Errno::ENAMETOOLONG);
            }
            out.buf[out.len] = b'/';
            out.len += 1;
        }
        Ok(out)
    }

    /// Resolves and stats a path; `Found.path` has no trailing slash.
    pub fn find(&self, p: &DProc, dirfd: i32, path: &[u8], follow: bool) -> Result<Found> {
        let mut c = self.resolve(p, dirfd, path, follow)?;
        if let Some(fd) = is_dev_fd(c.as_bytes()) {
            let st = match fd {
                Some(fd) => self.fstat(p, fd)?,
                None => self.vfs.stat(&p.p, AT_FDCWD, b"/dev/fd", true)?,
            };
            return Ok(Found { path: c, stat: st });
        }
        let st = self.vfs.stat(&p.p, AT_FDCWD, c.as_bytes(), follow)?;
        while c.len > 1 && c.buf[c.len - 1] == b'/' {
            c.len -= 1;
        }
        Ok(Found {
            path: c,
            stat: self.merge(st),
        })
    }

    // ----- calls with paths

    /// `open(2)`. `/dev/fd/N` duplicates descriptor N (EBADF when closed; EACCES when asking
    /// for more access than N has).
    pub fn open(
        &mut self,
        p: &mut DProc,
        dirfd: i32,
        path: &[u8],
        flags: u32,
        mode: u32,
    ) -> Result<i32> {
        let follow = flags & (tirol_vfs::consts::O_NOFOLLOW | tirol_vfs::consts::O_SYMLINK) == 0;
        let c = self.resolve(p, dirfd, path, follow)?;
        if let Some(Some(n)) = is_dev_fd(c.as_bytes()) {
            let have = match p.p.slot(n) {
                Slot::Free => return err(Errno::EBADF),
                Slot::Console(s) => {
                    if s == 0 {
                        O_RDONLY
                    } else {
                        O_WRONLY
                    }
                }
                Slot::File { .. } => self.vfs.fcntl(&mut p.p, n, 3, 0)? as u32 & O_ACCMODE,
            };
            let want = flags & O_ACCMODE;
            let ok = want == have || have == tirol_vfs::consts::O_RDWR;
            if !ok {
                return err(Errno::EACCES);
            }
            return Ok(self.vfs.dup(&mut p.p, n)?);
        }
        let fd = self
            .vfs
            .open(&mut p.p, AT_FDCWD, c.as_bytes(), flags, mode)?;
        Ok(fd)
    }

    pub fn close(&mut self, p: &mut DProc, fd: i32) -> Result<()> {
        Ok(self.vfs.close(&mut p.p, fd)?)
    }

    pub fn stat(&self, p: &DProc, dirfd: i32, path: &[u8], follow: bool) -> Result<Stat> {
        self.find(p, dirfd, path, follow).map(|f| f.stat)
    }

    pub fn fstat(&self, p: &DProc, fd: i32) -> Result<Stat> {
        Ok(self.merge(self.vfs.fstat(&p.p, fd)?))
    }

    pub fn mkdir(&mut self, p: &mut DProc, dirfd: i32, path: &[u8], mode: u32) -> Result<()> {
        let c = self.resolve(p, dirfd, path, false)?;
        Ok(self.vfs.mkdir(&mut p.p, AT_FDCWD, c.as_bytes(), mode)?)
    }

    pub fn rmdir(&mut self, p: &mut DProc, dirfd: i32, path: &[u8]) -> Result<()> {
        let c = self.resolve(p, dirfd, path, false)?;
        Ok(self.vfs.rmdir(&mut p.p, AT_FDCWD, c.as_bytes())?)
    }

    pub fn unlink(&mut self, p: &mut DProc, dirfd: i32, path: &[u8]) -> Result<()> {
        let c = self.resolve(p, dirfd, path, false)?;
        Ok(self.vfs.unlink(&mut p.p, AT_FDCWD, c.as_bytes())?)
    }

    pub fn symlink(&mut self, p: &mut DProc, target: &[u8], dirfd: i32, path: &[u8]) -> Result<()> {
        let c = self.resolve(p, dirfd, path, false)?;
        Ok(self.vfs.symlink(&mut p.p, target, AT_FDCWD, c.as_bytes())?)
    }

    pub fn readlink(&self, p: &DProc, dirfd: i32, path: &[u8], buf: &mut [u8]) -> Result<usize> {
        let c = self.resolve(p, dirfd, path, false)?;
        Ok(self.vfs.readlink(&p.p, AT_FDCWD, c.as_bytes(), buf)?)
    }

    pub fn link(&mut self, p: &mut DProc, from: &[u8], to: &[u8]) -> Result<()> {
        let a = self.resolve(p, AT_FDCWD, from, false)?;
        let b = self.resolve(p, AT_FDCWD, to, false)?;
        Ok(self.vfs.link(&mut p.p, a.as_bytes(), b.as_bytes())?)
    }

    /// `rename(2)`. On a case-insensitive volume a rename to another spelling of the same
    /// name changes the stored spelling (through a temporary name).
    pub fn rename(&mut self, p: &mut DProc, from: &[u8], to: &[u8]) -> Result<()> {
        let a = self.resolve(p, AT_FDCWD, from, false)?;
        let b = self.resolve(p, AT_FDCWD, to, false)?;
        let given = {
            let t = to.strip_suffix(b"/").unwrap_or(to);
            match t.iter().rposition(|c| *c == b'/') {
                Some(i) => &t[i + 1..],
                None => t,
            }
        };
        if self.case() == Case::Insensitive && a.as_bytes() == b.as_bytes() && a.name() != given {
            let mut tmp = a.parent();
            tmp.push(b".tirol-case-rename")?;
            let mut dst = a.parent();
            dst.push(given)?;
            self.vfs
                .rename(&mut p.p, AT_FDCWD, a.as_bytes(), AT_FDCWD, tmp.as_bytes())?;
            return match self.vfs.rename(
                &mut p.p,
                AT_FDCWD,
                tmp.as_bytes(),
                AT_FDCWD,
                dst.as_bytes(),
            ) {
                Ok(()) => Ok(()),
                Err(e) => {
                    let _ =
                        self.vfs
                            .rename(&mut p.p, AT_FDCWD, tmp.as_bytes(), AT_FDCWD, a.as_bytes());
                    Err(e.into())
                }
            };
        }
        Ok(self
            .vfs
            .rename(&mut p.p, AT_FDCWD, a.as_bytes(), AT_FDCWD, b.as_bytes())?)
    }

    pub fn chdir(&mut self, p: &mut DProc, path: &[u8]) -> Result<()> {
        let f = self.find(p, AT_FDCWD, path, true)?;
        self.vfs.chdir(&mut p.p, f.path.as_bytes())?;
        p.cwd = f.path;
        Ok(())
    }

    /// Entry names of a directory in creation order. `/dev/fd` lists open descriptors.
    pub fn list(&self, p: &DProc, path: &[u8], mut f: impl FnMut(&[u8], Kind)) -> Result<()> {
        let c = self.find(p, AT_FDCWD, path, true)?;
        if is_dev_fd(c.path.as_bytes()) == Some(None) {
            let mut b = [0u8; 4];
            for fd in 0..tirol_vfs::consts::FDS as i32 {
                if p.p.slot(fd) != Slot::Free {
                    let n = fmt_dec(fd as u32, &mut b);
                    f(&b[..n], Kind::File);
                }
            }
            return Ok(());
        }
        Ok(self.vfs.for_each_entry(&p.p, c.path.as_bytes(), f)?)
    }

    /// `pathconf(2)` for the names this layer answers (case sensitivity and preservation).
    pub fn pathconf(&self, p: &DProc, path: &[u8], name: i32) -> Result<i64> {
        self.find(p, AT_FDCWD, path, true)?;
        match name {
            PC_CASE_SENSITIVE => Ok(i64::from(self.case() == Case::Sensitive)),
            PC_CASE_PRESERVING => Ok(1),
            _ => Err(Error::Unsupported("pathconf_name")),
        }
    }

    // ----- extended attributes

    fn xattr_target(&self, p: &DProc, path: &[u8], options: u32) -> Result<Found> {
        if options & !(xattr::XATTR_MODELED | xattr::XATTR_SHOWCOMPRESSION) != 0 {
            return err(Errno::EINVAL);
        }
        if options & xattr::XATTR_SHOWCOMPRESSION != 0 {
            return Err(Error::Unsupported("xattr_showcompression"));
        }
        self.find(p, AT_FDCWD, path, options & xattr::XATTR_NOFOLLOW == 0)
    }

    /// `getxattr`: with `buf` None returns the size. ERANGE when `buf` is too small.
    pub fn getxattr(
        &self,
        p: &DProc,
        path: &[u8],
        name: &[u8],
        buf: Option<&mut [u8]>,
        position: u32,
        options: u32,
    ) -> Result<usize> {
        let f = self.xattr_target(p, path, options)?;
        self.getxattr_ino(f.stat.ino, name, buf, position)
    }

    pub fn fgetxattr(
        &self,
        p: &DProc,
        fd: i32,
        name: &[u8],
        buf: Option<&mut [u8]>,
        position: u32,
    ) -> Result<usize> {
        let st = self.fstat(p, fd)?;
        self.getxattr_ino(st.ino, name, buf, position)
    }

    fn getxattr_ino(
        &self,
        ino: u64,
        name: &[u8],
        buf: Option<&mut [u8]>,
        position: u32,
    ) -> Result<usize> {
        xattr::check_name(name)?;
        if position != 0 && name != xattr::RESOURCE_FORK {
            return err(Errno::EINVAL);
        }
        let v = self.xattrs.get(ino, name).ok_or(Errno::ENOATTR)?;
        let v = v.get(position as usize..).unwrap_or(&[]);
        match buf {
            None => Ok(v.len()),
            Some(b) if name == xattr::RESOURCE_FORK => {
                // The resource fork reads like a file: as much as fits from `position`.
                let n = v.len().min(b.len());
                b[..n].copy_from_slice(&v[..n]);
                Ok(n)
            }
            Some(b) if b.len() < v.len() => err(Errno::ERANGE),
            Some(b) => {
                b[..v.len()].copy_from_slice(v);
                Ok(v.len())
            }
        }
    }

    pub fn setxattr(
        &mut self,
        p: &DProc,
        path: &[u8],
        name: &[u8],
        value: &[u8],
        position: u32,
        options: u32,
    ) -> Result<()> {
        let f = self.xattr_target(p, path, options)?;
        self.setxattr_ino(f.stat.ino, name, value, position, options)
    }

    pub fn fsetxattr(
        &mut self,
        p: &DProc,
        fd: i32,
        name: &[u8],
        value: &[u8],
        position: u32,
        options: u32,
    ) -> Result<()> {
        let st = self.fstat(p, fd)?;
        self.setxattr_ino(st.ino, name, value, position, options)
    }

    fn setxattr_ino(
        &mut self,
        ino: u64,
        name: &[u8],
        value: &[u8],
        position: u32,
        options: u32,
    ) -> Result<()> {
        match self.xattrs.set(ino, name, value, position, options) {
            Err(Error::Errno(Errno::ENOSPC)) => {
                self.gc();
                self.xattrs.set(ino, name, value, position, options)
            }
            r => r,
        }
    }

    pub fn removexattr(&mut self, p: &DProc, path: &[u8], name: &[u8], options: u32) -> Result<()> {
        let f = self.xattr_target(p, path, options)?;
        self.xattrs.remove(f.stat.ino, name)
    }

    /// `listxattr`: NUL-terminated names. With `buf` None returns the size.
    pub fn listxattr(
        &self,
        p: &DProc,
        path: &[u8],
        buf: Option<&mut [u8]>,
        options: u32,
    ) -> Result<usize> {
        let f = self.xattr_target(p, path, options)?;
        self.listxattr_ino(f.stat.ino, buf)
    }

    fn listxattr_ino(&self, ino: u64, buf: Option<&mut [u8]>) -> Result<usize> {
        let mut need = 0;
        self.xattrs.for_each(ino, |n| need += n.len() + 1);
        let Some(b) = buf else { return Ok(need) };
        if b.len() < need {
            return err(Errno::ERANGE);
        }
        let mut at = 0;
        self.xattrs.for_each(ino, |n| {
            b[at..at + n.len()].copy_from_slice(n);
            b[at + n.len()] = 0;
            at += n.len() + 1;
        });
        Ok(need)
    }

    // ----- clonefile

    /// `clonefile(2)` of a regular file or symbolic link: a new inode with the same bytes,
    /// mode, flags, times (creation and modification) and extended attributes. EEXIST when
    /// `dst` exists. Directories are not cloned (Unsupported `clonefile_dir`).
    pub fn clonefile(&mut self, p: &mut DProc, src: &[u8], dst: &[u8], flags: u32) -> Result<()> {
        if flags & !(CLONE_NOFOLLOW | CLONE_NOOWNERCOPY | CLONE_ACL) != 0 {
            return err(Errno::EINVAL);
        }
        let s = self.find(p, AT_FDCWD, src, flags & CLONE_NOFOLLOW == 0)?;
        let d = self.resolve(p, AT_FDCWD, dst, false)?;
        if self.vfs.stat(&p.p, AT_FDCWD, d.as_bytes(), false).is_ok() {
            return err(Errno::EEXIST);
        }
        let perm = s.stat.mode & 0o7777;
        match s.stat.mode & S_IFMT {
            S_IFDIR => return Err(Error::Unsupported("clonefile_dir")),
            S_IFLNK => {
                let mut t = [0u8; PATH_MAX];
                let n = self
                    .vfs
                    .readlink(&p.p, AT_FDCWD, s.path.as_bytes(), &mut t)?;
                self.vfs
                    .symlink(&mut p.p, &t[..n], AT_FDCWD, d.as_bytes())?;
            }
            S_IFREG => {
                let old = p.p.set_umask(0);
                let made = self.vfs.open(
                    &mut p.p,
                    AT_FDCWD,
                    d.as_bytes(),
                    O_CREAT | tirol_vfs::consts::O_EXCL | O_WRONLY,
                    u32::from(perm),
                );
                p.p.set_umask(old);
                let out = made?;
                let r = self.copy_bytes(p, &s.path, out);
                let _ = self.vfs.close(&mut p.p, out);
                if let Err(e) = r {
                    let _ = self.vfs.unlink(&mut p.p, AT_FDCWD, d.as_bytes());
                    return Err(e);
                }
            }
            _ => return Err(Error::Unsupported("clonefile_type")),
        }
        let raw = self.vfs.stat(&p.p, AT_FDCWD, d.as_bytes(), false)?;
        let src_st = s.stat;
        let bk = self.bkuptime(src_st.ino);
        let r = self.set_meta(
            raw.ino,
            |m, raw| {
                m.perm = Some(perm);
                m.flags = src_st.flags;
                if flags & CLONE_NOOWNERCOPY == 0 {
                    m.uid = src_st.uid;
                    m.gid = src_st.gid;
                }
                m.crtime = Some(src_st.birthtime);
                m.mtime = Some((src_st.mtime, raw.mtime.sec));
                m.atime = Some(src_st.atime);
                m.bkuptime = bk;
            },
            &raw,
        );
        let r = r.and_then(|_| match self.xattrs.copy_all(src_st.ino, raw.ino) {
            Err(Error::Errno(Errno::ENOSPC)) => {
                self.gc();
                self.xattrs.copy_all(src_st.ino, raw.ino)
            }
            r => r,
        });
        if r.is_err() {
            let _ = self.vfs.unlink(&mut p.p, AT_FDCWD, d.as_bytes());
        }
        r
    }

    fn copy_bytes(&mut self, p: &mut DProc, src: &PathBuf, out: i32) -> Result<()> {
        let inp = self
            .vfs
            .open(&mut p.p, AT_FDCWD, src.as_bytes(), O_RDONLY, 0)?;
        let mut buf = [0u8; 512];
        let mut off = 0i64;
        let r = loop {
            match self.vfs.pread(&mut p.p, inp, &mut buf, off) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    if let Err(e) = self.vfs.pwrite(&mut p.p, out, &buf[..n], off) {
                        break Err(e.into());
                    }
                    off += n as i64;
                }
                Err(e) => break Err(e.into()),
            }
        };
        let _ = self.vfs.close(&mut p.p, inp);
        r
    }

    // ----- descriptors

    /// `fcntl(2)`: F_FULLFSYNC and F_BARRIERFSYNC succeed once the descriptor is valid (the
    /// tree is in memory; a backing store flushes in its own layer); F_NOCACHE and F_RDAHEAD
    /// are accepted hints. Everything else goes to F01.
    pub fn fcntl(&mut self, p: &mut DProc, fd: i32, cmd: i32, arg: u64) -> Result<u64> {
        match cmd {
            F_FULLFSYNC | F_BARRIERFSYNC | F_NOCACHE | F_RDAHEAD => match p.p.slot(fd) {
                Slot::Free => err(Errno::EBADF),
                Slot::Console(n) => Err(Error::Console(n)),
                Slot::File { .. } => Ok(0),
            },
            F_GETPATH | F_GETPATH_NOFIRMLINK => Err(Error::Unsupported("fcntl_getpath_buf")),
            _ => Ok(self.vfs.fcntl(&mut p.p, fd, cmd, arg)?),
        }
    }

    /// `fcntl(F_GETPATH)` and `F_GETPATH_NOFIRMLINK` (the same here: no firmlinks).
    pub fn getpath(&self, p: &DProc, fd: i32, out: &mut [u8; PATH_MAX]) -> Result<usize> {
        Ok(self.vfs.getpath(&p.p, fd, out)?)
    }

    pub fn read(&mut self, p: &mut DProc, fd: i32, buf: &mut [u8]) -> Result<usize> {
        Ok(self.vfs.read(&mut p.p, fd, buf)?)
    }

    pub fn write(&mut self, p: &mut DProc, fd: i32, buf: &[u8]) -> Result<usize> {
        Ok(self.vfs.write(&mut p.p, fd, buf)?)
    }

    /// Opens a directory for listing (what `opendir` does).
    pub fn open_dir(&mut self, p: &mut DProc, path: &[u8]) -> Result<i32> {
        self.open(p, AT_FDCWD, path, O_RDONLY | O_DIRECTORY, 0)
    }

    /// Kind of an object by stat mode.
    pub fn kind_of(st: &Stat) -> Kind {
        match st.mode & S_IFMT {
            S_IFDIR => Kind::Dir,
            S_IFLNK => Kind::Symlink,
            S_IFREG => Kind::File,
            _ => Kind::Free,
        }
    }
}

fn live_missing(x: &Xattrs, live: &[u64]) -> impl Iterator<Item = u64> {
    // Inodes with attributes that are not live; at most MAX_XATTRS distinct.
    let mut out = [0u64; xattr::MAX_XATTRS];
    let mut n = 0;
    x.each_ino(|ino| {
        if !live.contains(&ino) && !out[..n].contains(&ino) {
            out[n] = ino;
            n += 1;
        }
    });
    out.into_iter().take(n)
}

/// Decimal digits of `v` into `b`; returns the length.
pub fn fmt_dec(mut v: u32, b: &mut [u8]) -> usize {
    let mut tmp = [0u8; 10];
    let mut n = 0;
    loop {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..n {
        b[i] = tmp[n - 1 - i];
    }
    n
}
