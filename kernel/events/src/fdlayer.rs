//! Descriptor layer over F01 (`kernel/vfs`): the glue the host traces and the
//! QEMU harness use to give the hub real descriptors.
//!
//! F01's [`Proc`] is the descriptor table: every descriptor here, whatever it
//! refers to, is an F01 descriptor, so numbering (lowest free), close and
//! reuse are F01's. Regular files are F01 files, with readiness taken from
//! F01's size and this layer's record of the offset. F01 has no pipes and no
//! kqueue objects (those belong to the BSD layer, a child job), so a pipe end
//! or kqueue descriptor is an F01 descriptor on an unlinked placeholder file,
//! and this layer keeps what it stands for, keyed by F01's open file
//! description. The pipe bytes live here.
//!
//! Identity for the hub ([`Probe::file`]) is F01's open file description
//! index plus a generation this layer bumps whenever it closes the last
//! descriptor on that description, so a reused description never matches an
//! old knote.
//!
//! Calls return the descriptors whose readiness changed as a [`Changed`] set;
//! the caller passes each to [`crate::events::Hub::fd_changed`] and, after a
//! close, calls [`crate::events::Hub::fd_closed`].

use core::borrow::{Borrow, BorrowMut};

use tirol_vfs::consts::{AT_FDCWD, FDS, MAX_FILE, MAX_OPEN, O_CREAT, O_EXCL, O_RDWR, SEEK_CUR};
use tirol_vfs::{Error, Proc, Slot, Vfs};

use crate::abi::errno::{EBADF, EMFILE};
use crate::events::{Files, Level, Probe};

/// Pipe buffer size in bytes.
pub const PIPE_CAP: usize = 64;
/// Pipes open at once.
pub const NPIPES: usize = 8;

/// Darwin errno values this layer returns besides those in `abi::errno`.
pub const EAGAIN: i32 = 35;
pub const EPIPE: i32 = 32;
pub const ENFILE: i32 = 23;
pub const ENOSYS: i32 = 78;

/// Name used for an instant while a placeholder file is created; unlinked
/// before the call returns.
const PLACEHOLDER: &[u8] = b"/.tirol-events-placeholder";

fn errno(e: Error) -> i32 {
    match e {
        Error::Errno(e) => e.code() as i32,
        Error::Unsupported(_) => ENOSYS,
        Error::Console(_) => EBADF,
    }
}

/// A set of descriptors (F01 has at most 64).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(u64);

impl Changed {
    fn add(&mut self, fd: i32) {
        if (0..FDS as i32).contains(&fd) {
            self.0 |= 1 << fd;
        }
    }
    fn one(fd: Option<i32>) -> Changed {
        let mut c = Changed(0);
        if let Some(fd) = fd {
            c.add(fd);
        }
        c
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn iter(self) -> impl Iterator<Item = i32> {
        (0..FDS as i32).filter(move |f| self.0 & (1 << f) != 0)
    }
}

/// What an F01 open file description stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Obj {
    /// An F01 file (or directory).
    Vnode,
    PipeRead(usize),
    PipeWrite(usize),
    Kqueue,
}

#[derive(Clone, Copy)]
struct Pipe {
    used: bool,
    buf: [u8; PIPE_CAP],
    head: usize,
    len: usize,
    read_fd: Option<i32>,
    write_fd: Option<i32>,
}

const EMPTY_PIPE: Pipe = Pipe {
    used: false,
    buf: [0; PIPE_CAP],
    head: 0,
    len: 0,
    read_fd: None,
    write_fd: None,
};

/// One process's descriptors over an F01 filesystem `V` (`Box<Vfs>` on a
/// host, `&'static mut Vfs` in a guest).
pub struct FdLayer<V> {
    vfs: V,
    proc: Proc,
    /// Highest descriptor number handed out (F01 allows up to 63); a lower
    /// cap keeps traces small. Beyond it: EMFILE.
    fd_max: i32,
    obj: [Obj; MAX_OPEN],
    gen: [u32; MAX_OPEN],
    /// Offset of each F01 description after this layer's last call on it.
    offset: [u64; MAX_OPEN],
    pipes: [Pipe; NPIPES],
}

impl<V: BorrowMut<Vfs>> FdLayer<V> {
    /// A new process on `vfs` (console on 0-2, as F01 gives it).
    pub fn new(mut vfs: V, fd_max: i32) -> Self {
        let proc = vfs.borrow_mut().new_proc();
        Self {
            vfs,
            proc,
            fd_max: fd_max.min(FDS as i32 - 1),
            obj: [Obj::Vnode; MAX_OPEN],
            gen: [0; MAX_OPEN],
            offset: [0; MAX_OPEN],
            pipes: [EMPTY_PIPE; NPIPES],
        }
    }

    /// The F01 filesystem, for setting up files.
    pub fn vfs(&mut self) -> &mut Vfs {
        self.vfs.borrow_mut()
    }

    /// Ends the process through F01 ([`Vfs::exit_proc`]). The caller closes
    /// every open descriptor through [`Self::close`] first when the hub must
    /// hear of it.
    pub fn exit(&mut self) -> usize {
        self.vfs.borrow_mut().exit_proc(&mut self.proc)
    }

    /// Ends the process and gives the filesystem back.
    pub fn into_vfs(mut self) -> V {
        self.exit();
        self.vfs
    }

    fn ofd(&self, fd: i32) -> Option<usize> {
        match self.proc.slot(fd) {
            Slot::File { ofd, .. } => Some(ofd as usize),
            _ => None,
        }
    }

    fn what(&self, fd: i32) -> Option<Obj> {
        self.ofd(fd).map(|o| self.obj[o])
    }

    pub fn is_open(&self, fd: i32) -> bool {
        self.proc.slot(fd) != Slot::Free
    }

    /// Opens an F01 path (`open(2)` flags and errors as F01 gives them).
    pub fn open(&mut self, path: &[u8], flags: u32, mode: u32) -> Result<i32, i32> {
        let fd = self
            .vfs
            .borrow_mut()
            .open(&mut self.proc, AT_FDCWD, path, flags, mode)
            .map_err(errno)?;
        self.admit(fd, Obj::Vnode)
    }

    /// Checks the cap and records what the new descriptor stands for.
    fn admit(&mut self, fd: i32, obj: Obj) -> Result<i32, i32> {
        if fd > self.fd_max {
            let _ = self.vfs.borrow_mut().close(&mut self.proc, fd);
            return Err(EMFILE);
        }
        let o = self.ofd(fd).ok_or(EBADF)?;
        self.obj[o] = obj;
        self.offset[o] = 0;
        Ok(fd)
    }

    /// A descriptor on a fresh unlinked F01 file.
    fn placeholder(&mut self, obj: Obj) -> Result<i32, i32> {
        let v = self.vfs.borrow_mut();
        let fd = v
            .open(
                &mut self.proc,
                AT_FDCWD,
                PLACEHOLDER,
                O_CREAT | O_EXCL | O_RDWR,
                0o600,
            )
            .map_err(errno)?;
        let _ = v.unlink(&mut self.proc, AT_FDCWD, PLACEHOLDER);
        self.admit(fd, obj)
    }

    /// `pipe(2)`: read end, then write end.
    pub fn pipe(&mut self) -> Result<(i32, i32), i32> {
        let p = self.pipes.iter().position(|p| !p.used).ok_or(ENFILE)?;
        let r = self.placeholder(Obj::PipeRead(p))?;
        let w = match self.placeholder(Obj::PipeWrite(p)) {
            Ok(w) => w,
            Err(e) => {
                let _ = self.release(r);
                return Err(e);
            }
        };
        self.pipes[p] = Pipe {
            used: true,
            read_fd: Some(r),
            write_fd: Some(w),
            ..EMPTY_PIPE
        };
        Ok((r, w))
    }

    /// A descriptor for a new kqueue; the caller then registers it with
    /// [`crate::events::Hub::kqueue`] (and closes it if that fails).
    pub fn kqueue(&mut self) -> Result<i32, i32> {
        self.placeholder(Obj::Kqueue)
    }

    /// F01 close plus the generation bump when the description goes away.
    fn release(&mut self, fd: i32) -> Result<(), i32> {
        let o = self.ofd(fd);
        self.vfs
            .borrow_mut()
            .close(&mut self.proc, fd)
            .map_err(errno)?;
        if let Some(o) = o {
            let shared = (0..FDS as i32).any(|f| self.ofd(f) == Some(o));
            if !shared {
                self.gen[o] = self.gen[o].wrapping_add(1);
                self.obj[o] = Obj::Vnode;
            }
        }
        Ok(())
    }

    /// `close(2)`. Returns the descriptors whose readiness changed (a pipe's
    /// other end); the caller also calls `Hub::fd_closed(fd)`.
    pub fn close(&mut self, fd: i32) -> Result<Changed, i32> {
        let what = self.what(fd);
        self.release(fd)?;
        let peer = match what {
            Some(Obj::PipeRead(p)) => {
                let pipe = &mut self.pipes[p];
                pipe.read_fd = None;
                pipe.len = 0;
                pipe.write_fd
            }
            Some(Obj::PipeWrite(p)) => {
                let pipe = &mut self.pipes[p];
                pipe.write_fd = None;
                pipe.read_fd
            }
            _ => None,
        };
        if let Some(Obj::PipeRead(p) | Obj::PipeWrite(p)) = what {
            let pipe = &mut self.pipes[p];
            if pipe.read_fd.is_none() && pipe.write_fd.is_none() {
                *pipe = EMPTY_PIPE;
            }
        }
        Ok(Changed::one(peer))
    }

    /// Every open descriptor on the same F01 file as `fd` (for a size change).
    fn same_file(&self, fd: i32) -> Changed {
        let mut c = Changed::default();
        let v = self.vfs.borrow();
        let Ok(st) = v.fstat(&self.proc, fd) else {
            return c;
        };
        for f in 0..=self.fd_max {
            if self.what(f) == Some(Obj::Vnode)
                && v.fstat(&self.proc, f).map(|s| s.ino) == Ok(st.ino)
            {
                c.add(f);
            }
        }
        c
    }

    fn note_offset(&mut self, fd: i32) {
        if let Some(o) = self.ofd(fd) {
            if let Ok(off) = self.vfs.borrow_mut().lseek(&mut self.proc, fd, 0, SEEK_CUR) {
                self.offset[o] = off as u64;
            }
        }
    }

    /// `read(2)`. An empty pipe with a writer gives EAGAIN (pipes never
    /// block here; blocking is kevent/poll's job).
    pub fn read(&mut self, fd: i32, out: &mut [u8]) -> Result<(usize, Changed), i32> {
        match self.what(fd) {
            Some(Obj::PipeRead(p)) => {
                let p = &mut self.pipes[p];
                if p.len == 0 {
                    return if p.write_fd.is_none() {
                        Ok((0, Changed::default()))
                    } else {
                        Err(EAGAIN)
                    };
                }
                let n = out.len().min(p.len);
                for b in out[..n].iter_mut() {
                    *b = p.buf[p.head];
                    p.head = (p.head + 1) % PIPE_CAP;
                }
                p.len -= n;
                Ok((n, Changed::one(p.write_fd)))
            }
            Some(Obj::Vnode) => {
                let n = self
                    .vfs
                    .borrow_mut()
                    .read(&mut self.proc, fd, out)
                    .map_err(errno)?;
                self.note_offset(fd);
                Ok((n, Changed::one(Some(fd))))
            }
            _ => Err(EBADF),
        }
    }

    /// `write(2)`. A full pipe gives EAGAIN, a pipe with no reader EPIPE.
    pub fn write(&mut self, fd: i32, data: &[u8]) -> Result<(usize, Changed), i32> {
        match self.what(fd) {
            Some(Obj::PipeWrite(p)) => {
                let p = &mut self.pipes[p];
                if p.read_fd.is_none() {
                    return Err(EPIPE);
                }
                let n = data.len().min(PIPE_CAP - p.len);
                if n == 0 && !data.is_empty() {
                    return Err(EAGAIN);
                }
                for &b in &data[..n] {
                    p.buf[(p.head + p.len) % PIPE_CAP] = b;
                    p.len += 1;
                }
                Ok((n, Changed::one(p.read_fd)))
            }
            Some(Obj::Vnode) => {
                let n = self
                    .vfs
                    .borrow_mut()
                    .write(&mut self.proc, fd, data)
                    .map_err(errno)?;
                self.note_offset(fd);
                Ok((n, self.same_file(fd)))
            }
            _ => Err(EBADF),
        }
    }

    /// `lseek(2)` on an F01 file.
    pub fn lseek(&mut self, fd: i32, off: i64, whence: i32) -> Result<(i64, Changed), i32> {
        if self.what(fd) != Some(Obj::Vnode) {
            return Err(EBADF);
        }
        let r = self
            .vfs
            .borrow_mut()
            .lseek(&mut self.proc, fd, off, whence)
            .map_err(errno)?;
        self.note_offset(fd);
        Ok((r, Changed::one(Some(fd))))
    }
}

/// Console descriptors (0-2) have no readiness here; their identities sit
/// above every description index.
const CONSOLE_FILE: u64 = 1 << 40;

impl<V: Borrow<Vfs>> Files for FdLayer<V> {
    fn probe(&self, fd: i32) -> Option<Probe> {
        let o = match self.proc.slot(fd) {
            Slot::Free => return None,
            Slot::Console(n) => {
                return Some(Probe {
                    file: CONSOLE_FILE + n as u64,
                    read: None,
                    write: None,
                })
            }
            Slot::File { ofd, .. } => ofd as usize,
        };
        let file = (self.gen[o] as u64) << 8 | o as u64;
        let none = Probe {
            file,
            read: None,
            write: None,
        };
        Some(match self.obj[o] {
            Obj::Kqueue => none,
            Obj::PipeRead(p) => {
                let p = &self.pipes[p];
                Probe {
                    read: Some(Level {
                        data: p.len as i64,
                        eof: p.write_fd.is_none(),
                    }),
                    ..none
                }
            }
            Obj::PipeWrite(p) => {
                let p = &self.pipes[p];
                Probe {
                    write: Some(Level {
                        data: (PIPE_CAP - p.len) as i64,
                        eof: p.read_fd.is_none(),
                    }),
                    ..none
                }
            }
            Obj::Vnode => {
                let size = match self.vfs.borrow().fstat(&self.proc, fd) {
                    Ok(st) => st.size as u64,
                    Err(_) => return Some(none),
                };
                let off = self.offset[o];
                Probe {
                    // Bytes from the offset to the end (SEMANTICS.md 8).
                    read: Some(Level {
                        data: size.saturating_sub(off) as i64,
                        eof: false,
                    }),
                    // Room before F01's per-file limit.
                    write: Some(Level {
                        data: MAX_FILE.saturating_sub(off) as i64,
                        eof: false,
                    }),
                    ..none
                }
            }
        })
    }
}
