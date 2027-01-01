//! Per-process descriptors for the socket layer, and the file side they share with F01.
//!
//! A descriptor refers to a socket ([`Obj::Sock`], counted by the stack) or to a file
//! handle ([`Obj::File`]) owned by a [`Files`] implementation. Passing a descriptor with
//! SCM_RIGHTS takes a new reference ([`Files::dup`] for files, which shares the open file
//! description and so its offset, as on Darwin).
//!
//! [`VfsFiles`] is the F01 adapter: file handles are descriptors of one kernel-held F01
//! process, because F01 v0 cannot install an open file description into another process
//! (see README, "Limits").

use crate::abi::errno::*;
use crate::stack::{Obj, E, R};

/// Descriptors per process in this layer.
pub const NFD: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ent {
    pub obj: Obj,
    pub cloexec: bool,
}

/// One process's descriptor table.
pub struct Fdt {
    ents: [Option<Ent>; NFD],
}

impl Default for Fdt {
    fn default() -> Self {
        Self::new()
    }
}

impl Fdt {
    pub const fn new() -> Fdt {
        Fdt { ents: [None; NFD] }
    }

    fn slot(fd: i32) -> R<usize> {
        usize::try_from(fd)
            .ok()
            .filter(|&i| i < NFD)
            .ok_or(E::Errno(EBADF))
    }

    pub fn get(&self, fd: i32) -> R<Ent> {
        self.ents[Self::slot(fd)?].ok_or(E::Errno(EBADF))
    }

    /// Install at the lowest free descriptor at or above `min`.
    pub fn install(&mut self, obj: Obj, cloexec: bool, min: i32) -> R<i32> {
        let start = usize::try_from(min).map_err(|_| E::Errno(EINVAL))?;
        if start >= NFD {
            return Err(EINVAL.into());
        }
        let i = (start..NFD)
            .find(|&i| self.ents[i].is_none())
            .ok_or(E::Errno(EMFILE))?;
        self.ents[i] = Some(Ent { obj, cloexec });
        Ok(i as i32)
    }

    /// Install at exactly `fd`, which must be free.
    pub fn install_at(&mut self, fd: i32, obj: Obj) -> R<()> {
        let i = Self::slot(fd)?;
        if self.ents[i].is_some() {
            return Err(EBADF.into());
        }
        self.ents[i] = Some(Ent {
            obj,
            cloexec: false,
        });
        Ok(())
    }

    pub fn take(&mut self, fd: i32) -> R<Ent> {
        self.ents[Self::slot(fd)?].take().ok_or(E::Errno(EBADF))
    }

    pub fn set_cloexec(&mut self, fd: i32, on: bool) -> R<()> {
        let i = Self::slot(fd)?;
        let e = self.ents[i].as_mut().ok_or(E::Errno(EBADF))?;
        e.cloexec = on;
        Ok(())
    }

    pub fn free(&self) -> usize {
        self.ents.iter().filter(|e| e.is_none()).count()
    }

    /// All entries, for process exit.
    pub fn drain(&mut self) -> impl Iterator<Item = Obj> + '_ {
        self.ents.iter_mut().filter_map(|e| e.take().map(|e| e.obj))
    }
}

/// The file side: whatever a non-socket descriptor refers to.
pub trait Files {
    /// A new handle to the same open file description.
    fn dup(&mut self, h: u32) -> R<u32>;
    fn close(&mut self, h: u32);
    fn read(&mut self, h: u32, buf: &mut [u8]) -> R<usize>;
    fn write(&mut self, h: u32, data: &[u8]) -> R<usize>;
}

/// Where console descriptors (F01 `Slot::Console`) write.
pub trait Console {
    fn write(&mut self, stream: u8, data: &[u8]);
}

/// F01 files: handles are descriptors of `kproc`, a process the kernel keeps for this.
pub struct VfsFiles<'a, C: Console> {
    pub vfs: &'a mut tirol_vfs::Vfs,
    pub kproc: &'a mut tirol_vfs::Proc,
    pub console: C,
}

fn vfs_err(e: tirol_vfs::Error) -> E {
    match e {
        tirol_vfs::Error::Errno(n) => E::Errno(n.code() as i32),
        tirol_vfs::Error::Unsupported(w) => E::Unsupported(w),
        tirol_vfs::Error::Console(_) => E::Errno(EBADF),
    }
}

impl<C: Console> VfsFiles<'_, C> {
    /// `open(2)` on the kernel process: the returned handle goes into a descriptor.
    pub fn open(&mut self, path: &[u8], flags: u32, mode: u32) -> R<u32> {
        let fd = self
            .vfs
            .open(self.kproc, tirol_vfs::consts::AT_FDCWD, path, flags, mode)
            .map_err(vfs_err)?;
        Ok(fd as u32)
    }
}

impl<C: Console> Files for VfsFiles<'_, C> {
    fn dup(&mut self, h: u32) -> R<u32> {
        self.vfs
            .dup(self.kproc, h as i32)
            .map(|fd| fd as u32)
            .map_err(vfs_err)
    }
    fn close(&mut self, h: u32) {
        let _ = self.vfs.close(self.kproc, h as i32);
    }
    fn read(&mut self, h: u32, buf: &mut [u8]) -> R<usize> {
        match self.vfs.read(self.kproc, h as i32, buf) {
            // stdin is empty in this harness.
            Err(tirol_vfs::Error::Console(_)) => Ok(0),
            r => r.map_err(vfs_err),
        }
    }
    fn write(&mut self, h: u32, data: &[u8]) -> R<usize> {
        match self.vfs.write(self.kproc, h as i32, data) {
            Err(tirol_vfs::Error::Console(s)) => {
                self.console.write(s, data);
                Ok(data.len())
            }
            r => r.map_err(vfs_err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::Obj;

    #[test]
    fn lowest_free_and_limits() {
        let mut t = Fdt::new();
        assert_eq!(t.install(Obj::File(1), false, 0), Ok(0));
        assert_eq!(t.install(Obj::File(2), false, 0), Ok(1));
        assert_eq!(t.install(Obj::File(3), true, 5), Ok(5));
        assert!(t.get(5).unwrap().cloexec);
        assert_eq!(t.take(0).unwrap().obj, Obj::File(1));
        assert_eq!(t.install(Obj::File(4), false, 0), Ok(0));
        assert_eq!(t.get(-1), Err(E::Errno(EBADF)));
        assert_eq!(t.get(NFD as i32), Err(E::Errno(EBADF)));
        assert_eq!(t.take(7), Err(E::Errno(EBADF)));
        while t.free() > 0 {
            t.install(Obj::File(9), false, 0).unwrap();
        }
        assert_eq!(t.install(Obj::File(9), false, 0), Err(E::Errno(EMFILE)));
        assert_eq!(t.drain().count(), NFD);
        assert_eq!(t.free(), NFD);
    }
}
