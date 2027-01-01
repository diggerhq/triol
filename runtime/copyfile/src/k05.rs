//! `Sys` over K05's Darwin VFS (`tirol-vfs-darwin`): the host-test and pre-L05 backend.
//! Records every `unsupported` report in the order made, so tests can check the trap line.

use crate::sys::{Error, Result, St, Sys, Time};
use alloc::boxed::Box;
use alloc::vec::Vec;
use tirol_vfs::consts::AT_FDCWD;
use tirol_vfs::stat::{Stat, Timespec};
use tirol_vfs_darwin::{DProc, DarwinFs};

pub struct K05 {
    pub fs: Box<DarwinFs>,
    pub p: DProc,
    /// `what` of every unsupported report.
    pub unsupported: Vec<&'static str>,
}

fn map(e: tirol_vfs_darwin::Error) -> Error {
    match e {
        tirol_vfs_darwin::Error::Errno(e) => Error::Errno(e.0 as i32),
        tirol_vfs_darwin::Error::Unsupported(w) => Error::Unsupported(w),
        // fd 0-2 belong to the console in v0; nothing here opens them.
        tirol_vfs_darwin::Error::Console(_) => Error::Errno(crate::sys::errno::EBADF),
    }
}

fn st(s: &Stat) -> St {
    St {
        dev: i64::from(s.dev),
        ino: s.ino,
        mode: u32::from(s.mode),
        uid: s.uid,
        gid: s.gid,
        size: s.size as u64,
        flags: s.flags,
        atime: Time {
            sec: s.atime.sec,
            nsec: s.atime.nsec,
        },
        mtime: Time {
            sec: s.mtime.sec,
            nsec: s.mtime.nsec,
        },
    }
}

fn ts(t: Time) -> Timespec {
    Timespec {
        sec: t.sec,
        nsec: t.nsec,
    }
}

impl K05 {
    /// Wraps a volume (e.g. `Box::new(Which::CaseCs.fresh())`) with one process.
    pub fn new(mut fs: Box<DarwinFs>) -> K05 {
        let p = fs.new_proc();
        K05 {
            fs,
            p,
            unsupported: Vec::new(),
        }
    }

    fn meta(
        &mut self,
        fd: i32,
        f: impl FnOnce(&mut tirol_vfs_darwin::fs::Meta, &Stat),
    ) -> Result<()> {
        let raw = self
            .fs
            .vfs
            .fstat(&self.p.p, fd)
            .map_err(|e| map(e.into()))?;
        self.fs.set_meta(raw.ino, f, &raw).map_err(map)
    }
}

impl Sys for K05 {
    fn stat(&mut self, path: &[u8], follow: bool) -> Result<St> {
        self.fs
            .stat(&self.p, AT_FDCWD, path, follow)
            .map(|s| st(&s))
            .map_err(map)
    }

    fn fstat(&mut self, fd: i32) -> Result<St> {
        self.fs.fstat(&self.p, fd).map(|s| st(&s)).map_err(map)
    }

    fn open(&mut self, path: &[u8], flags: u32, mode: u32) -> Result<i32> {
        self.fs
            .open(&mut self.p, AT_FDCWD, path, flags, mode)
            .map_err(map)
    }

    fn close(&mut self, fd: i32) -> Result<()> {
        self.fs.close(&mut self.p, fd).map_err(map)
    }

    fn read(&mut self, fd: i32, buf: &mut [u8]) -> Result<usize> {
        self.fs.read(&mut self.p, fd, buf).map_err(map)
    }

    fn write(&mut self, fd: i32, buf: &[u8]) -> Result<usize> {
        self.fs.write(&mut self.p, fd, buf).map_err(map)
    }

    fn flistxattr(&mut self, fd: i32, buf: Option<&mut [u8]>) -> Result<usize> {
        let ino = self.fs.fstat(&self.p, fd).map_err(map)?.ino;
        let mut need = 0;
        self.fs.xattrs.for_each(ino, |n| need += n.len() + 1);
        let Some(b) = buf else { return Ok(need) };
        if b.len() < need {
            return Err(Error::Errno(crate::sys::errno::ERANGE));
        }
        let mut at = 0;
        self.fs.xattrs.for_each(ino, |n| {
            b[at..at + n.len()].copy_from_slice(n);
            b[at + n.len()] = 0;
            at += n.len() + 1;
        });
        Ok(need)
    }

    fn fgetxattr(&mut self, fd: i32, name: &[u8], buf: Option<&mut [u8]>) -> Result<usize> {
        self.fs.fgetxattr(&self.p, fd, name, buf, 0).map_err(map)
    }

    fn fsetxattr(&mut self, fd: i32, name: &[u8], value: &[u8]) -> Result<()> {
        self.fs
            .fsetxattr(&self.p, fd, name, value, 0, 0)
            .map_err(map)
    }

    fn fremovexattr(&mut self, fd: i32, name: &[u8]) -> Result<()> {
        let ino = self.fs.fstat(&self.p, fd).map_err(map)?.ino;
        self.fs.xattrs.remove(ino, name).map_err(map)
    }

    fn mkdir(&mut self, path: &[u8], mode: u32) -> Result<()> {
        self.fs
            .mkdir(&mut self.p, AT_FDCWD, path, mode)
            .map_err(map)
    }

    fn rmdir(&mut self, path: &[u8]) -> Result<()> {
        self.fs.rmdir(&mut self.p, AT_FDCWD, path).map_err(map)
    }

    fn unlink(&mut self, path: &[u8]) -> Result<()> {
        self.fs.unlink(&mut self.p, AT_FDCWD, path).map_err(map)
    }

    fn symlink(&mut self, target: &[u8], path: &[u8]) -> Result<()> {
        self.fs
            .symlink(&mut self.p, target, AT_FDCWD, path)
            .map_err(map)
    }

    fn readlink(&mut self, path: &[u8], buf: &mut [u8]) -> Result<usize> {
        self.fs.readlink(&self.p, AT_FDCWD, path, buf).map_err(map)
    }

    fn rename(&mut self, from: &[u8], to: &[u8]) -> Result<()> {
        self.fs.rename(&mut self.p, from, to).map_err(map)
    }

    fn readdir(&mut self, path: &[u8]) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        self.fs
            .list(&self.p, path, |n, _| {
                if n != b"." && n != b".." {
                    out.push(n.to_vec())
                }
            })
            .map_err(map)?;
        Ok(out)
    }

    fn fchmod(&mut self, fd: i32, mode: u32) -> Result<()> {
        self.meta(fd, |m, _| m.perm = Some((mode & 0o7777) as u16))
    }

    fn fchown(&mut self, fd: i32, uid: u32, gid: u32) -> Result<()> {
        self.meta(fd, |m, _| {
            m.uid = uid;
            m.gid = gid;
        })
    }

    fn fchflags(&mut self, fd: i32, flags: u32) -> Result<()> {
        self.meta(fd, |m, _| m.flags = flags)
    }

    fn futimes(&mut self, fd: i32, atime: Time, mtime: Time) -> Result<()> {
        self.meta(fd, |m, raw| {
            m.atime = Some(ts(atime));
            m.mtime = Some((ts(mtime), raw.mtime.sec));
        })
    }

    fn clonefile(&mut self, src: &[u8], dst: &[u8], flags: u32) -> Result<()> {
        self.fs.clonefile(&mut self.p, src, dst, flags).map_err(map)
    }

    fn unsupported(&mut self, what: &'static str) {
        self.unsupported.push(what);
    }
}
