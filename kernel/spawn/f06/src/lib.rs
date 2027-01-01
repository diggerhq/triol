//! `tirol_spawn::Lifecycle` over F06's `Procs` and F01's `Vfs`.
//!
//! `head` is the exec switch's first page: `stat` (a regular file with an execute bit, or
//! EACCES, as xnu `exec_check_permissions`), then `open` and `pread` of 512 bytes. F06 has
//! no per-process working directory yet; paths resolve from the root.
#![no_std]
#![forbid(unsafe_code)]

use tirol_process as f06;
use tirol_spawn::{Errno, Error, FileAction, Lifecycle, PState, Pid, Result};
use tirol_vfs::consts::{AT_FDCWD, O_RDONLY, S_IFMT, S_IFREG};
use tirol_vfs::Vfs;

/// Largest pid F06 hands out; `pids` scans up to it.
pub const PID_MAX: Pid = f06::PID_MAX;

pub struct F06<'a, X: f06::Exec> {
    pub vfs: &'a mut Vfs,
    pub t: &'a mut f06::Procs<X::Image>,
    pub x: &'a mut X,
    /// The F01 process `head` reads through.
    pub reader: &'a mut tirol_vfs::Proc,
    pub clock: (u64, u64),
}

fn from_f06(e: f06::Error) -> Error {
    match e {
        f06::Error::Errno(e) => Error::Errno(Errno::from_code(e.code())),
        f06::Error::Unsupported(w) => Error::Unsupported(w),
        // A console stream is the BSD layer's; F06 never returns it from spawn or exec.
        f06::Error::Console(_) => Error::Errno(Errno::EBADF),
    }
}

fn from_vfs(e: tirol_vfs::Error) -> Error {
    match e {
        tirol_vfs::Error::Errno(e) => Error::Errno(Errno::from_code(e.code())),
        tirol_vfs::Error::Unsupported(w) => Error::Unsupported(w),
        // A console stream is not an executable.
        tirol_vfs::Error::Console(_) => Error::Errno(Errno::EACCES),
    }
}

fn action<'b>(a: &FileAction<'b>) -> f06::FileAction<'b> {
    match *a {
        FileAction::Open {
            fd,
            path,
            oflag,
            mode,
        } => f06::FileAction::Open {
            fd,
            path,
            oflag,
            mode,
        },
        FileAction::Close(fd) => f06::FileAction::Close(fd),
        FileAction::Dup2 { from, to } => f06::FileAction::Dup2 { from, to },
        FileAction::Inherit(fd) => f06::FileAction::Inherit(fd),
    }
}

impl<X: f06::Exec> Lifecycle for F06<'_, X> {
    fn fd_limit(&self) -> i32 {
        f06::FDS as i32
    }
    fn state(&self, pid: Pid) -> PState {
        match self.t.state(pid) {
            f06::State::Live => PState::Live,
            f06::State::Zombie(w) => PState::Zombie(w),
            // An embryo exists only inside F06's spawn.
            f06::State::Free | f06::State::Embryo => PState::Free,
        }
    }
    fn ppid(&self, pid: Pid) -> Option<Pid> {
        match self.t.state(pid) {
            f06::State::Live | f06::State::Zombie(_) => self.t.ppid(pid),
            _ => None,
        }
    }
    fn fd_open(&self, pid: Pid, fd: i32) -> bool {
        self.t.fd(pid, fd) != f06::Fd::Free
    }
    fn pids(&self, out: &mut [Pid]) -> usize {
        let mut n = 0;
        for pid in 1..=PID_MAX {
            if n == out.len() {
                break;
            }
            if matches!(self.t.state(pid), f06::State::Live | f06::State::Zombie(_)) {
                out[n] = pid;
                n += 1;
            }
        }
        n
    }
    fn head(&mut self, _pid: Pid, path: &[u8], buf: &mut [u8]) -> Result<usize> {
        let st = self
            .vfs
            .stat(self.reader, AT_FDCWD, path, true)
            .map_err(from_vfs)?;
        if st.mode & S_IFMT != S_IFREG || st.mode & 0o111 == 0 {
            return Err(Errno::EACCES.into());
        }
        let fd = self
            .vfs
            .open(self.reader, AT_FDCWD, path, O_RDONLY, 0)
            .map_err(from_vfs)?;
        let r = self.vfs.pread(self.reader, fd, buf, 0).map_err(from_vfs);
        let _ = self.vfs.close(self.reader, fd);
        r
    }
    fn spawn(
        &mut self,
        parent: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
        actions: &[FileAction<'_>],
    ) -> Result<Pid> {
        let mut acts = [f06::FileAction::Close(-1); tirol_spawn::MAX_ACTIONS];
        if actions.len() > acts.len() {
            return Err(Error::Unsupported("spawn_actions_capacity"));
        }
        for (d, a) in acts.iter_mut().zip(actions) {
            *d = action(a);
        }
        self.t
            .spawn(
                self.vfs,
                self.x,
                parent,
                path,
                argv,
                envp,
                &acts[..actions.len()],
                0,
            )
            .map_err(from_f06)
    }
    fn execve(&mut self, pid: Pid, path: &[u8], argv: &[&[u8]], envp: &[&[u8]]) -> Result<()> {
        self.t
            .execve(self.vfs, self.x, pid, path, argv, envp)
            .map_err(from_f06)
    }
    /// The child ends with status 127 and its parent reaps it at once: no zombie, no
    /// SIGCHLD-visible trace (xnu ends a child whose post-activation attributes fail).
    fn discard(&mut self, parent: Pid, child: Pid) {
        self.t
            .exit(self.vfs, self.x, child, 127)
            .expect("discard of a live child");
        let w = self
            .t
            .wait4(parent, child, f06::WNOHANG)
            .expect("parent reaps the discarded child");
        assert_eq!(
            w,
            f06::Waited::Reaped {
                pid: child,
                status: 127 << 8
            }
        );
    }
    fn now(&self) -> (u64, u64) {
        self.clock
    }
}
