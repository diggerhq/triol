//! A FUSE client for virtio-fs host shares: the request and reply layouts of the FUSE
//! protocol (7.31 subset) and a [`Client`] that speaks it over any [`Transport`].
//!
//! Original code. The wire layouts are interface facts of the FUSE protocol (little-endian,
//! fixed-size headers followed by per-opcode arguments). Only the calls a read-mostly share
//! needs are here; FORGET is never sent (the daemon keeps the inodes until the guest powers
//! off, which is what a short-lived harness wants).

use crate::err::{Errno, Error, Result};

pub const FUSE_MAJOR: u32 = 7;
pub const FUSE_MINOR: u32 = 31;
pub const ROOT_ID: u64 = 1;

pub const OP_LOOKUP: u32 = 1;
pub const OP_GETATTR: u32 = 3;
pub const OP_MKDIR: u32 = 9;
pub const OP_OPEN: u32 = 14;
pub const OP_READ: u32 = 15;
pub const OP_STATFS: u32 = 17;
pub const OP_RELEASE: u32 = 18;
pub const OP_SETXATTR: u32 = 21;
pub const OP_GETXATTR: u32 = 22;
pub const OP_LISTXATTR: u32 = 23;
pub const OP_INIT: u32 = 26;
pub const OP_OPENDIR: u32 = 27;
pub const OP_READDIR: u32 = 28;
pub const OP_RELEASEDIR: u32 = 29;
pub const OP_CREATE: u32 = 35;

pub const IN_HDR: usize = 40;
pub const OUT_HDR: usize = 16;
const ATTR: usize = 88;
const ENTRY_OUT: usize = 40 + ATTR;
const ATTR_OUT: usize = 16 + ATTR;

/// Largest request this client builds (header, fixed args, two names).
pub const REQ_MAX: usize = 1024;
/// Largest reply this client accepts (header plus one 4 KiB payload).
pub const RESP_MAX: usize = OUT_HDR + 4096;
/// Bytes asked for per READ and READDIR.
pub const CHUNK: usize = 4096;

/// Moves one request to the daemon and its reply back.
pub trait Transport {
    /// Sends `req` (a complete request) and writes the reply into `resp`, returning its
    /// length. Transport failures are `EIO`.
    fn call(&mut self, req: &[u8], resp: &mut [u8]) -> Result<usize>;
}

/// The attributes the daemon reports (a subset of the FUSE attribute record).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attr {
    pub ino: u64,
    pub size: u64,
    pub blocks: u64,
    pub mtime: u64,
    pub mode: u32,
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub node: u64,
    pub attr: Attr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatFs {
    pub blocks: u64,
    pub bfree: u64,
    pub bavail: u64,
    pub files: u64,
    pub ffree: u64,
    pub bsize: u32,
    pub namelen: u32,
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Linux errno values the daemon returns, as Darwin errno values.
pub fn map_errno(linux: u32) -> Errno {
    match linux {
        1 => Errno::EPERM,
        2 => Errno::ENOENT,
        5 => Errno::EIO,
        9 => Errno::EBADF,
        13 => Errno::EACCES,
        17 => Errno::EEXIST,
        18 => Errno::EXDEV,
        20 => Errno::ENOTDIR,
        21 => Errno::EISDIR,
        22 => Errno::EINVAL,
        28 => Errno::ENOSPC,
        30 => Errno::EROFS,
        34 => Errno::ERANGE,
        36 => Errno::ENAMETOOLONG,
        38 => Errno::ENOSYS,
        39 => Errno::ENOTEMPTY,
        40 => Errno::ELOOP,
        61 => Errno::ENOATTR,
        95 => Errno::ENOTSUP,
        _ => Errno::EIO,
    }
}

fn parse_attr(b: &[u8]) -> Attr {
    Attr {
        ino: u64_at(b, 0),
        size: u64_at(b, 8),
        blocks: u64_at(b, 16),
        mtime: u64_at(b, 32),
        mode: u32_at(b, 60),
        nlink: u32_at(b, 64),
        uid: u32_at(b, 68),
        gid: u32_at(b, 72),
    }
}

/// Builds one request in place.
pub struct Req {
    b: [u8; REQ_MAX],
    n: usize,
}

impl Req {
    fn new(op: u32, unique: u64, node: u64) -> Req {
        let mut r = Req {
            b: [0; REQ_MAX],
            n: IN_HDR,
        };
        r.b[4..8].copy_from_slice(&op.to_le_bytes());
        r.b[8..16].copy_from_slice(&unique.to_le_bytes());
        r.b[16..24].copy_from_slice(&node.to_le_bytes());
        r
    }
    fn put(&mut self, s: &[u8]) -> Result<&mut Self> {
        if self.n + s.len() > REQ_MAX {
            return Err(Error::Errno(Errno::ENAMETOOLONG));
        }
        self.b[self.n..self.n + s.len()].copy_from_slice(s);
        self.n += s.len();
        Ok(self)
    }
    fn u32(&mut self, v: u32) -> Result<&mut Self> {
        self.put(&v.to_le_bytes())
    }
    fn u64(&mut self, v: u64) -> Result<&mut Self> {
        self.put(&v.to_le_bytes())
    }
    /// A NUL-terminated name; names holding NUL or `/` are invalid.
    fn name(&mut self, s: &[u8]) -> Result<&mut Self> {
        if s.is_empty() || s.contains(&0) || s.contains(&b'/') {
            return Err(Error::Errno(Errno::EINVAL));
        }
        if s.len() > 255 {
            return Err(Error::Errno(Errno::ENAMETOOLONG));
        }
        self.put(s)?.put(&[0])
    }
    fn finish(&mut self) -> &[u8] {
        let n = self.n as u32;
        self.b[0..4].copy_from_slice(&n.to_le_bytes());
        &self.b[..self.n]
    }
}

/// One directory entry from a READDIR reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dirent<'a> {
    pub ino: u64,
    pub off: u64,
    pub kind: u32,
    pub name: &'a [u8],
}

/// Walks the packed entries of a READDIR reply payload; stops at the first malformed one.
pub fn dirents(b: &[u8]) -> impl Iterator<Item = Dirent<'_>> {
    let mut at = 0usize;
    core::iter::from_fn(move || {
        if at + 24 > b.len() {
            return None;
        }
        let namelen = u32_at(b, at + 16) as usize;
        if namelen == 0 || at + 24 + namelen > b.len() {
            return None;
        }
        let d = Dirent {
            ino: u64_at(b, at),
            off: u64_at(b, at + 8),
            kind: u32_at(b, at + 20),
            name: &b[at + 24..at + 24 + namelen],
        };
        at += (24 + namelen + 7) & !7;
        Some(d)
    })
}

/// A FUSE session over `T`.
pub struct Client<T: Transport> {
    pub t: T,
    unique: u64,
    resp: [u8; RESP_MAX],
    pub max_write: u32,
}

impl<T: Transport> Client<T> {
    pub const fn new(t: T) -> Self {
        Client {
            t,
            unique: 0,
            resp: [0; RESP_MAX],
            max_write: 0,
        }
    }

    fn req(&mut self, op: u32, node: u64) -> Req {
        self.unique += 2;
        Req::new(op, self.unique, node)
    }

    /// Sends `r`; returns the reply payload (after the header) or the mapped error.
    fn send(&mut self, r: &mut Req) -> Result<&[u8]> {
        let unique = u64_at(&r.b, 8);
        let n = self.t.call(r.finish(), &mut self.resp)?;
        if !(OUT_HDR..=RESP_MAX).contains(&n) {
            return Err(Error::Errno(Errno::EIO));
        }
        let len = u32_at(&self.resp, 0) as usize;
        let err = u32_at(&self.resp, 4) as i32;
        if u64_at(&self.resp, 8) != unique || len != n {
            return Err(Error::Errno(Errno::EIO));
        }
        if err < 0 {
            return Err(Error::Errno(map_errno(err.unsigned_abs())));
        }
        if err > 0 {
            return Err(Error::Errno(Errno::EIO));
        }
        Ok(&self.resp[OUT_HDR..n])
    }

    fn need(b: &[u8], n: usize) -> Result<()> {
        if b.len() < n {
            Err(Error::Errno(Errno::EIO))
        } else {
            Ok(())
        }
    }

    /// INIT: agrees on protocol 7.x with no optional features.
    pub fn init(&mut self) -> Result<()> {
        let mut r = self.req(OP_INIT, 0);
        r.u32(FUSE_MAJOR)?.u32(FUSE_MINOR)?.u32(0)?.u32(0)?;
        let b = self.send(&mut r)?;
        Self::need(b, 24)?;
        if u32_at(b, 0) != FUSE_MAJOR {
            return Err(Error::Errno(Errno::EIO));
        }
        self.max_write = u32_at(b, 20);
        Ok(())
    }

    pub fn lookup(&mut self, parent: u64, name: &[u8]) -> Result<Entry> {
        let mut r = self.req(OP_LOOKUP, parent);
        r.name(name)?;
        let b = self.send(&mut r)?;
        Self::need(b, ENTRY_OUT)?;
        let node = u64_at(b, 0);
        if node == 0 {
            // A negative entry: the daemon says the name does not exist.
            return Err(Error::Errno(Errno::ENOENT));
        }
        Ok(Entry {
            node,
            attr: parse_attr(&b[40..]),
        })
    }

    pub fn getattr(&mut self, node: u64) -> Result<Attr> {
        let mut r = self.req(OP_GETATTR, node);
        r.u32(0)?.u32(0)?.u64(0)?;
        let b = self.send(&mut r)?;
        Self::need(b, ATTR_OUT)?;
        Ok(parse_attr(&b[16..]))
    }

    fn open_common(&mut self, op: u32, node: u64, flags: u32) -> Result<u64> {
        let mut r = self.req(op, node);
        r.u32(flags)?.u32(0)?;
        let b = self.send(&mut r)?;
        Self::need(b, 16)?;
        Ok(u64_at(b, 0))
    }
    fn release_common(&mut self, op: u32, node: u64, fh: u64) -> Result<()> {
        let mut r = self.req(op, node);
        r.u64(fh)?.u32(0)?.u32(0)?.u64(0)?;
        self.send(&mut r).map(|_| ())
    }
    fn read_common(
        &mut self,
        op: u32,
        node: u64,
        fh: u64,
        off: u64,
        out: &mut [u8],
    ) -> Result<usize> {
        let size = out.len().min(CHUNK) as u32;
        let mut r = self.req(op, node);
        r.u64(fh)?
            .u64(off)?
            .u32(size)?
            .u32(0)?
            .u64(0)?
            .u32(0)?
            .u32(0)?;
        let b = self.send(&mut r)?;
        if b.len() > size as usize {
            return Err(Error::Errno(Errno::EIO));
        }
        out[..b.len()].copy_from_slice(b);
        Ok(b.len())
    }

    /// OPEN read-only (O_RDONLY is 0 on both sides).
    pub fn open(&mut self, node: u64) -> Result<u64> {
        self.open_common(OP_OPEN, node, 0)
    }
    pub fn read(&mut self, node: u64, fh: u64, off: u64, out: &mut [u8]) -> Result<usize> {
        self.read_common(OP_READ, node, fh, off, out)
    }
    pub fn release(&mut self, node: u64, fh: u64) -> Result<()> {
        self.release_common(OP_RELEASE, node, fh)
    }
    pub fn opendir(&mut self, node: u64) -> Result<u64> {
        // O_DIRECTORY is not needed: OPENDIR is its own opcode.
        self.open_common(OP_OPENDIR, node, 0)
    }
    /// One READDIR batch from `off` into `out`; parse it with [`dirents`].
    pub fn readdir(&mut self, node: u64, fh: u64, off: u64, out: &mut [u8]) -> Result<usize> {
        self.read_common(OP_READDIR, node, fh, off, out)
    }
    pub fn releasedir(&mut self, node: u64, fh: u64) -> Result<()> {
        self.release_common(OP_RELEASEDIR, node, fh)
    }

    /// GETXATTR of a host name into `out`; returns its length.
    pub fn getxattr(&mut self, node: u64, name: &[u8], out: &mut [u8]) -> Result<usize> {
        let size = out.len().min(CHUNK) as u32;
        let mut r = self.req(OP_GETXATTR, node);
        r.u32(size)?.u32(0)?.put(name)?.put(&[0])?;
        let b = self.send(&mut r)?;
        if b.len() > size as usize {
            return Err(Error::Errno(Errno::EIO));
        }
        out[..b.len()].copy_from_slice(b);
        Ok(b.len())
    }
    /// LISTXATTR into `out` (NUL-separated host names); returns its length.
    pub fn listxattr(&mut self, node: u64, out: &mut [u8]) -> Result<usize> {
        let size = out.len().min(CHUNK) as u32;
        let mut r = self.req(OP_LISTXATTR, node);
        r.u32(size)?.u32(0)?;
        let b = self.send(&mut r)?;
        if b.len() > size as usize {
            return Err(Error::Errno(Errno::EIO));
        }
        out[..b.len()].copy_from_slice(b);
        Ok(b.len())
    }
    pub fn setxattr(&mut self, node: u64, name: &[u8], value: &[u8]) -> Result<()> {
        let mut r = self.req(OP_SETXATTR, node);
        r.u32(value.len() as u32)?
            .u32(0)?
            .put(name)?
            .put(&[0])?
            .put(value)?;
        self.send(&mut r).map(|_| ())
    }

    /// CREATE (O_WRONLY|O_CREAT|O_EXCL in Linux values), then RELEASE.
    pub fn create(&mut self, parent: u64, name: &[u8], mode: u32) -> Result<Entry> {
        let mut r = self.req(OP_CREATE, parent);
        r.u32(0o1 | 0o100 | 0o200)?
            .u32(mode)?
            .u32(0)?
            .u32(0)?
            .name(name)?;
        let b = self.send(&mut r)?;
        Self::need(b, ENTRY_OUT + 16)?;
        let e = Entry {
            node: u64_at(b, 0),
            attr: parse_attr(&b[40..]),
        };
        let fh = u64_at(b, ENTRY_OUT);
        self.release(e.node, fh)?;
        Ok(e)
    }
    pub fn mkdir(&mut self, parent: u64, name: &[u8], mode: u32) -> Result<Entry> {
        let mut r = self.req(OP_MKDIR, parent);
        r.u32(mode)?.u32(0)?.name(name)?;
        let b = self.send(&mut r)?;
        Self::need(b, ENTRY_OUT)?;
        Ok(Entry {
            node: u64_at(b, 0),
            attr: parse_attr(&b[40..]),
        })
    }

    pub fn statfs(&mut self, node: u64) -> Result<StatFs> {
        let mut r = self.req(OP_STATFS, node);
        let b = self.send(&mut r)?;
        Self::need(b, 56)?;
        Ok(StatFs {
            blocks: u64_at(b, 0),
            bfree: u64_at(b, 8),
            bavail: u64_at(b, 16),
            files: u64_at(b, 24),
            ffree: u64_at(b, 32),
            bsize: u32_at(b, 40),
            namelen: u32_at(b, 44),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirents_are_padded_to_eight() {
        let mut b = std::vec::Vec::new();
        for (ino, name) in [(7u64, &b"a"[..]), (9, b"notes.md")] {
            b.extend_from_slice(&ino.to_le_bytes());
            b.extend_from_slice(&1u64.to_le_bytes());
            b.extend_from_slice(&(name.len() as u32).to_le_bytes());
            b.extend_from_slice(&8u32.to_le_bytes());
            b.extend_from_slice(name);
            while b.len() % 8 != 0 {
                b.push(0);
            }
        }
        let v: std::vec::Vec<_> = dirents(&b).map(|d| (d.ino, d.name)).collect();
        assert_eq!(v, [(7, &b"a"[..]), (9, &b"notes.md"[..])]);
        // A truncated last entry is dropped, not misread.
        assert_eq!(dirents(&b[..b.len() - 1]).count(), 1);
    }

    #[test]
    fn linux_errnos_become_darwin() {
        assert_eq!(map_errno(61), Errno::ENOATTR);
        assert_eq!(map_errno(39), Errno::ENOTEMPTY);
        assert_eq!(map_errno(30), Errno::EROFS);
        assert_eq!(map_errno(9999), Errno::EIO);
    }
}
