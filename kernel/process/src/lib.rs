//! Tirol F06: process lifecycle.
//!
//! A process table with Darwin-shaped results for `posix_spawn` (argv, environment, file
//! actions), `execve`, `pipe`, descriptor inheritance and close-on-exec, `exit`, `wait4`
//! and `kill` with default signal dispositions. Orphans go to pid 1, which reaps them.
//!
//! The table does not run code. Whatever executes a program (address space, threads) is
//! an [`Exec::Image`] that the kernel's loader makes and releases; the tests plug in real
//! B05 tasks with F03 schedulers. A call that would sleep returns `Block` and records why;
//! the event that ends the sleep clears it and the BSD layer retries the call.
//!
//! `no_std`, no allocation, no unsafe code.
#![no_std]
#![forbid(unsafe_code)]

pub mod args;
pub mod errno;
pub mod pipe;
pub mod sig;
pub mod status;

pub use args::{Args, ARGS_CAP, ARG_MAX};
pub use errno::{Errno, Error, Result};
pub use pipe::{Io, PIPE_BUF, PIPE_SIZE};

use pipe::Pipe;
use tirol_vfs::consts::AT_FDCWD;
use tirol_vfs::Vfs;

pub type Pid = i32;

/// Process slots, pid 1 included.
pub const MAX_PROCS: usize = 16;
/// Descriptors per process.
pub const FDS: usize = 32;
/// Pipes system-wide.
pub const MAX_PIPES: usize = 8;
/// xnu `PID_MAX` (`bsd/sys/proc_internal.h`); allocation wraps to 100 (`forkproc`).
pub const PID_MAX: Pid = 99999;
pub const PID_WRAP: Pid = 100;
/// The reaper that adopts orphans (launchd's pid on Darwin).
pub const INIT: Pid = 1;
/// `wait4` options (`bsd/sys/wait.h`).
pub const WNOHANG: i32 = 1;
pub const WAIT_ANY: Pid = -1;

/// What runs a program. `load` must leave nothing behind when it fails; `release` must
/// free everything the image holds.
pub trait Exec {
    type Image;
    fn load(&mut self, pid: Pid, path: &[u8], args: &Args) -> Result<Self::Image>;
    fn release(&mut self, pid: Pid, image: Self::Image);
}

/// What a descriptor names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fd {
    Free,
    /// A console stream the BSD layer serves (0 stdin, 1 stdout, 2 stderr).
    Console(u8),
    /// Read end of pipe `n`.
    Read(u8),
    /// Write end of pipe `n`.
    Write(u8),
    /// An F01 open file description, held as this descriptor of the shared holder `Proc`.
    File(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ent {
    fd: Fd,
    cloexec: bool,
}

const FREE: Ent = Ent {
    fd: Fd::Free,
    cloexec: false,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Free,
    /// Being built by `spawn`; invisible to `wait4` and `kill`.
    Embryo,
    Live,
    /// Exited with this wait status; holds nothing but its pid and status.
    Zombie(i32),
}

/// Why a live process sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    None,
    /// In `wait4` for this selector.
    Wait(Pid),
    /// Reading an empty pipe.
    Read(u8),
    /// Writing a full pipe.
    Write(u8),
}

/// One `posix_spawn` file action (`PSFA_OPEN`, `PSFA_CLOSE`, `PSFA_DUP2`, `PSFA_INHERIT`).
#[derive(Debug, Clone, Copy)]
pub enum FileAction<'a> {
    Open {
        fd: i32,
        path: &'a [u8],
        oflag: u32,
        mode: u32,
    },
    Close(i32),
    Dup2 {
        from: i32,
        to: i32,
    },
    Inherit(i32),
}

/// Result of `wait4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// Reaped `pid`; `status` is the wait status word.
    Reaped { pid: Pid, status: i32 },
    /// WNOHANG and no child has exited: `wait4` returns 0.
    Nothing,
    /// Sleep until a matching child exits, then retry.
    Block,
}

struct Proc<I> {
    state: State,
    pid: Pid,
    ppid: Pid,
    /// Position in the parent's child list: larger is nearer the head. xnu inserts at the
    /// head (`LIST_INSERT_HEAD` in `pinsertchild` and `proc_reparentlocked`), and `wait4`
    /// walks from the head, so the newest child is found first.
    link: u64,
    fds: [Ent; FDS],
    image: Option<I>,
    args: Args,
    block: Block,
}

impl<I> Proc<I> {
    fn free() -> Self {
        Proc {
            state: State::Free,
            pid: 0,
            ppid: 0,
            link: 0,
            fds: [FREE; FDS],
            image: None,
            args: Args::EMPTY,
            block: Block::None,
        }
    }
}

pub struct Procs<I> {
    procs: [Proc<I>; MAX_PROCS],
    pipes: [Pipe; MAX_PIPES],
    /// Every file descriptor of every process is one descriptor of this F01 process, so
    /// inherited descriptors share their open file description (and offset) through
    /// F01's `dup`. F01 has no call to move a slot between two of its `Proc`s.
    files: tirol_vfs::Proc,
    lastpid: Pid,
    seq: u64,
    wakes: u64,
}

fn badf<T>() -> Result<T> {
    Err(Errno::EBADF.into())
}

fn fd_index(fd: i32) -> Option<usize> {
    usize::try_from(fd).ok().filter(|i| *i < FDS)
}

impl<I> Procs<I> {
    /// A table holding only pid 1 with the console on 0-2; the next pid is 2.
    pub fn new(vfs: &mut Vfs) -> Self {
        Self::with_lastpid(vfs, INIT)
    }

    /// As `new`, with the pid allocator's last pid set (wrap tests).
    pub fn with_lastpid(vfs: &mut Vfs, lastpid: Pid) -> Self {
        let mut procs: [Proc<I>; MAX_PROCS] = core::array::from_fn(|_| Proc::free());
        let init = &mut procs[0];
        init.state = State::Live;
        init.pid = INIT;
        init.ppid = 0;
        for i in 0..3 {
            init.fds[i].fd = Fd::Console(i as u8);
        }
        Procs {
            procs,
            pipes: core::array::from_fn(|_| Pipe::EMPTY),
            files: vfs.new_proc(),
            lastpid,
            seq: 1,
            wakes: 0,
        }
    }

    /// Sets the pid allocator's last pid (wrap tests).
    pub fn set_lastpid(&mut self, pid: Pid) {
        self.lastpid = pid;
    }

    // ----- lookups and accounting

    fn slot(&self, pid: Pid) -> Option<usize> {
        if pid <= 0 {
            return None;
        }
        self.procs
            .iter()
            .position(|p| p.pid == pid && p.state != State::Free)
    }

    fn live(&self, pid: Pid) -> Result<usize> {
        match self.slot(pid) {
            Some(i) if self.procs[i].state == State::Live => Ok(i),
            _ => Err(Errno::ESRCH.into()),
        }
    }

    pub fn state(&self, pid: Pid) -> State {
        self.slot(pid)
            .map(|i| self.procs[i].state)
            .unwrap_or(State::Free)
    }
    pub fn ppid(&self, pid: Pid) -> Option<Pid> {
        self.slot(pid).map(|i| self.procs[i].ppid)
    }
    pub fn block(&self, pid: Pid) -> Block {
        self.slot(pid)
            .map(|i| self.procs[i].block)
            .unwrap_or(Block::None)
    }
    pub fn image(&self, pid: Pid) -> Option<&I> {
        self.slot(pid).and_then(|i| self.procs[i].image.as_ref())
    }
    pub fn image_mut(&mut self, pid: Pid) -> Option<&mut I> {
        self.slot(pid).and_then(|i| self.procs[i].image.as_mut())
    }
    pub fn args(&self, pid: Pid) -> Option<&Args> {
        self.slot(pid).map(|i| &self.procs[i].args)
    }
    pub fn fd(&self, pid: Pid, fd: i32) -> Fd {
        match (self.slot(pid), fd_index(fd)) {
            (Some(i), Some(f)) => self.procs[i].fds[f].fd,
            _ => Fd::Free,
        }
    }
    pub fn cloexec(&self, pid: Pid, fd: i32) -> bool {
        match (self.slot(pid), fd_index(fd)) {
            (Some(i), Some(f)) => self.procs[i].fds[f].cloexec,
            _ => false,
        }
    }
    /// Processes that are live or zombies, pid 1 included.
    pub fn processes(&self) -> usize {
        self.procs
            .iter()
            .filter(|p| matches!(p.state, State::Live | State::Zombie(_)))
            .count()
    }
    pub fn zombies(&self) -> usize {
        self.procs
            .iter()
            .filter(|p| matches!(p.state, State::Zombie(_)))
            .count()
    }
    pub fn live_pipes(&self) -> usize {
        self.pipes.iter().filter(|p| p.live()).count()
    }
    /// Open descriptors across all processes.
    pub fn open_fds(&self) -> usize {
        self.procs
            .iter()
            .flat_map(|p| p.fds.iter())
            .filter(|e| e.fd != Fd::Free)
            .count()
    }
    pub fn open_fds_of(&self, pid: Pid) -> usize {
        self.slot(pid).map_or(0, |i| {
            self.procs[i]
                .fds
                .iter()
                .filter(|e| e.fd != Fd::Free)
                .count()
        })
    }
    /// Sleeps ended so far (every cleared `Block`).
    pub fn wakes(&self) -> u64 {
        self.wakes
    }
    /// Bytes waiting in the pipe behind `fd` of `pid`.
    pub fn buffered(&self, pid: Pid, fd: i32) -> Option<usize> {
        match self.fd(pid, fd) {
            Fd::Read(n) | Fd::Write(n) => Some(self.pipes[n as usize].buffered()),
            _ => None,
        }
    }

    /// Structural invariants; tests call it after every step.
    pub fn check(&self) -> core::result::Result<(), &'static str> {
        let mut readers = [0u16; MAX_PIPES];
        let mut writers = [0u16; MAX_PIPES];
        let mut files = 0;
        for (i, p) in self.procs.iter().enumerate() {
            match p.state {
                State::Free => {
                    if p.image.is_some() || p.fds.iter().any(|e| e.fd != Fd::Free) {
                        return Err("free slot holds something");
                    }
                    continue;
                }
                State::Embryo => return Err("embryo outlived spawn"),
                State::Zombie(_) => {
                    if p.image.is_some() || p.fds.iter().any(|e| e.fd != Fd::Free) {
                        return Err("zombie holds an image or descriptor");
                    }
                    if p.block != Block::None {
                        return Err("zombie sleeps");
                    }
                }
                State::Live => {
                    if p.pid != INIT && p.image.is_none() {
                        return Err("live process without an image");
                    }
                }
            }
            if self.procs[i + 1..]
                .iter()
                .any(|q| q.state != State::Free && q.pid == p.pid)
            {
                return Err("duplicate pid");
            }
            if p.pid != INIT {
                match self.slot(p.ppid).map(|j| self.procs[j].state) {
                    Some(State::Live) => {}
                    _ => return Err("parent is not live"),
                }
            }
            for e in &p.fds {
                match e.fd {
                    Fd::Read(n) => readers[n as usize] += 1,
                    Fd::Write(n) => writers[n as usize] += 1,
                    Fd::File(h) => {
                        files += 1;
                        if !matches!(self.files.slot(h as i32), tirol_vfs::Slot::File { .. }) {
                            return Err("file descriptor without an F01 description");
                        }
                    }
                    _ => {}
                }
            }
        }
        for (n, pipe) in self.pipes.iter().enumerate() {
            if pipe.readers != readers[n] || pipe.writers != writers[n] {
                return Err("pipe end count differs from descriptors");
            }
            if !pipe.live() && pipe.buffered() != 0 {
                return Err("dead pipe holds bytes");
            }
        }
        // The holder's own console slots 0-2 stay; everything else must be ours.
        if self.files.live_fds() != files + 3 {
            return Err("F01 holder descriptors leaked");
        }
        Ok(())
    }

    // ----- wakes

    fn wake(&mut self, why: impl Fn(Block) -> bool) {
        for p in self.procs.iter_mut() {
            if p.state == State::Live && p.block != Block::None && why(p.block) {
                p.block = Block::None;
                self.wakes += 1;
            }
        }
    }

    // ----- descriptor references

    /// One more reference to what `fd` names (inheritance, dup).
    fn share(&mut self, vfs: &mut Vfs, fd: Fd) -> Result<Fd> {
        Ok(match fd {
            Fd::Read(n) => {
                self.pipes[n as usize].readers += 1;
                fd
            }
            Fd::Write(n) => {
                self.pipes[n as usize].writers += 1;
                fd
            }
            Fd::File(h) => {
                let h2 = vfs.dup(&mut self.files, h as i32)?;
                Fd::File(h2 as u8)
            }
            Fd::Console(_) | Fd::Free => fd,
        })
    }

    /// Drops one reference; the last end of a pipe going away wakes the other side.
    fn drop_ref(&mut self, vfs: &mut Vfs, fd: Fd) {
        match fd {
            Fd::Read(n) => {
                let p = &mut self.pipes[n as usize];
                p.readers -= 1;
                if p.readers == 0 {
                    self.wake(|b| b == Block::Write(n));
                }
            }
            Fd::Write(n) => {
                let p = &mut self.pipes[n as usize];
                p.writers -= 1;
                if p.writers == 0 {
                    self.wake(|b| b == Block::Read(n));
                }
            }
            Fd::File(h) => {
                let _ = vfs.close(&mut self.files, h as i32);
            }
            Fd::Console(_) | Fd::Free => {}
        }
        if let Fd::Read(n) | Fd::Write(n) = fd {
            let p = &mut self.pipes[n as usize];
            if !p.live() {
                p.reset();
            }
        }
    }

    fn close_slot(&mut self, vfs: &mut Vfs, i: usize, f: usize) {
        let e = core::mem::replace(&mut self.procs[i].fds[f], FREE);
        self.drop_ref(vfs, e.fd);
    }

    fn close_all(&mut self, vfs: &mut Vfs, i: usize) {
        for f in 0..FDS {
            if self.procs[i].fds[f].fd != Fd::Free {
                self.close_slot(vfs, i, f);
            }
        }
    }

    fn close_on_exec(&mut self, vfs: &mut Vfs, i: usize) {
        for f in 0..FDS {
            if self.procs[i].fds[f].fd != Fd::Free && self.procs[i].fds[f].cloexec {
                self.close_slot(vfs, i, f);
            }
        }
    }

    fn lowest_free(&self, i: usize) -> Option<usize> {
        self.procs[i].fds.iter().position(|e| e.fd == Fd::Free)
    }

    // ----- pids

    fn alloc_pid(&mut self) -> Option<Pid> {
        let mut pid = self.lastpid;
        loop {
            pid += 1;
            if pid >= PID_MAX {
                pid = PID_WRAP;
            }
            if pid == self.lastpid {
                return None;
            }
            if self.slot(pid).is_none() {
                self.lastpid = pid;
                return Some(pid);
            }
        }
    }

    // ----- spawn and exec

    /// `posix_spawn(2)`: a new child of `parent` running `path`. The child inherits every
    /// descriptor, then the file actions run in order, then close-on-exec descriptors
    /// close, then the image loads. Any failure undoes everything: no child, no zombie, no
    /// descriptor. Attribute flags are K11's (`Unsupported("spawn_attr")`).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        parent: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
        actions: &[FileAction<'_>],
        attr_flags: u32,
    ) -> Result<Pid> {
        let pi = self.live(parent)?;
        if attr_flags != 0 {
            return Err(Error::Unsupported("spawn_attr"));
        }
        let args = Args::new(argv, envp)?;
        let ci = self
            .procs
            .iter()
            .position(|p| p.state == State::Free)
            .ok_or(Error::Errno(Errno::EAGAIN))?;
        let pid = self.alloc_pid().ok_or(Error::Errno(Errno::EAGAIN))?;
        {
            let c = &mut self.procs[ci];
            c.state = State::Embryo;
            c.pid = pid;
            c.ppid = parent;
            c.block = Block::None;
        }
        match self.build_child(vfs, x, pi, ci, path, args, actions) {
            Ok(()) => {
                self.seq += 1;
                let c = &mut self.procs[ci];
                c.link = self.seq;
                c.state = State::Live;
                Ok(pid)
            }
            Err(e) => {
                self.close_all(vfs, ci);
                self.procs[ci] = Proc::free();
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_child<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        pi: usize,
        ci: usize,
        path: &[u8],
        args: Args,
        actions: &[FileAction<'_>],
    ) -> Result<()> {
        for f in 0..FDS {
            let e = self.procs[pi].fds[f];
            if e.fd != Fd::Free {
                let fd = self.share(vfs, e.fd)?;
                self.procs[ci].fds[f] = Ent {
                    fd,
                    cloexec: e.cloexec,
                };
            }
        }
        for a in actions {
            self.file_action(vfs, ci, a)?;
        }
        self.close_on_exec(vfs, ci);
        let pid = self.procs[ci].pid;
        let image = x.load(pid, path, &args)?;
        let c = &mut self.procs[ci];
        c.image = Some(image);
        c.args = args;
        Ok(())
    }

    fn file_action(&mut self, vfs: &mut Vfs, ci: usize, a: &FileAction<'_>) -> Result<()> {
        match *a {
            FileAction::Open {
                fd,
                path,
                oflag,
                mode,
            } => {
                let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
                let h = vfs.open(&mut self.files, AT_FDCWD, path, oflag, mode)?;
                if self.procs[ci].fds[f].fd != Fd::Free {
                    self.close_slot(vfs, ci, f);
                }
                self.procs[ci].fds[f] = Ent {
                    fd: Fd::File(h as u8),
                    cloexec: false,
                };
            }
            // xnu runs close_nocancel: closing a descriptor that is not open fails the
            // spawn with EBADF (glibc ignores it; see divergences).
            FileAction::Close(fd) => {
                let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
                if self.procs[ci].fds[f].fd == Fd::Free {
                    return badf();
                }
                self.close_slot(vfs, ci, f);
            }
            FileAction::Dup2 { from, to } => {
                self.dup2_at(vfs, ci, from, to)?;
            }
            FileAction::Inherit(fd) => {
                let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
                if self.procs[ci].fds[f].fd == Fd::Free {
                    return badf();
                }
                self.procs[ci].fds[f].cloexec = false;
            }
        }
        Ok(())
    }

    /// `execve(2)`: loads the new image first, so a failed exec leaves the caller as it
    /// was. On success the old image is released, close-on-exec descriptors close and the
    /// pid, parent and children stay.
    pub fn execve<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        pid: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
    ) -> Result<()> {
        let i = self.live(pid)?;
        if pid == INIT {
            return Err(Error::Unsupported("exec_init"));
        }
        let args = Args::new(argv, envp)?;
        let image = x.load(pid, path, &args)?;
        if let Some(old) = self.procs[i].image.replace(image) {
            x.release(pid, old);
        }
        self.procs[i].args = args;
        self.close_on_exec(vfs, i);
        Ok(())
    }

    // ----- ending

    /// `exit(2)`: status `W_EXITCODE(code & 0xff, 0)`.
    pub fn exit<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        pid: Pid,
        code: i32,
    ) -> Result<()> {
        let i = self.live(pid)?;
        if pid == INIT {
            return Err(Error::Unsupported("init_exit"));
        }
        self.terminate(vfs, x, i, status::exited(code));
        Ok(())
    }

    /// Ends live process `i` with wait status `st`: descriptors close (waking pipe peers),
    /// the image is released, children go to pid 1 at the head of its list, and the
    /// parent wakes if it sleeps in a `wait4` that matches.
    fn terminate<X: Exec<Image = I>>(&mut self, vfs: &mut Vfs, x: &mut X, i: usize, st: i32) {
        self.close_all(vfs, i);
        let pid = self.procs[i].pid;
        if let Some(img) = self.procs[i].image.take() {
            x.release(pid, img);
        }
        self.procs[i].block = Block::None;
        self.procs[i].state = State::Zombie(st);
        self.procs[i].args = Args::EMPTY;
        for j in 0..MAX_PROCS {
            let c = &self.procs[j];
            if c.ppid == pid && matches!(c.state, State::Live | State::Zombie(_)) {
                let (cpid, zombie) = (c.pid, matches!(c.state, State::Zombie(_)));
                self.seq += 1;
                let c = &mut self.procs[j];
                c.ppid = INIT;
                c.link = self.seq;
                if zombie {
                    self.wake_waiter(INIT, cpid);
                }
            }
        }
        let parent = self.procs[i].ppid;
        self.wake_waiter(parent, pid);
    }

    /// Wakes `parent` if it sleeps in a `wait4` that `child` matches. (xnu wakes the
    /// parent on any child exit and lets `wait4` rescan; waking only on a match gives
    /// the same results with fewer sleeps ended.)
    fn wake_waiter(&mut self, parent: Pid, child: Pid) {
        if let Some(j) = self.slot(parent) {
            if let Block::Wait(sel) = self.procs[j].block {
                if sel == WAIT_ANY || sel == child {
                    self.procs[j].block = Block::None;
                    self.wakes += 1;
                }
            }
        }
    }

    /// `kill(2)` with default dispositions only (catching and masking are K03). Signal 0
    /// probes. A zombie target succeeds without effect (xnu `kill`, POSIX rationale).
    pub fn kill<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        caller: Pid,
        pid: Pid,
        sig: i32,
    ) -> Result<()> {
        self.live(caller)?;
        if !(0..sig::NSIG).contains(&sig) {
            return Err(Errno::EINVAL.into());
        }
        if pid <= 0 {
            return Err(Error::Unsupported("kill_group"));
        }
        let i = match self.slot(pid) {
            None => return Err(Errno::ESRCH.into()),
            Some(i) => i,
        };
        match self.procs[i].state {
            State::Zombie(_) => return Ok(()),
            State::Live => {}
            _ => return Err(Errno::ESRCH.into()),
        }
        if sig == 0 {
            return Ok(());
        }
        if pid == INIT {
            return Err(Error::Unsupported("signal_init"));
        }
        match sig::default_action(sig) {
            sig::Default::Kill => {
                self.terminate(vfs, x, i, status::signaled(sig));
                Ok(())
            }
            sig::Default::Ignore => Ok(()),
            sig::Default::Stop => Err(Error::Unsupported("signal_stop")),
        }
    }

    /// `wait4(2)` without rusage. `sel` is a pid or -1; process groups and options other
    /// than WNOHANG are unsupported. The newest exited child is reaped first (xnu order).
    pub fn wait4(&mut self, caller: Pid, sel: Pid, options: i32) -> Result<Waited> {
        let pi = self.live(caller)?;
        if options & !WNOHANG != 0 {
            return Err(Error::Unsupported("wait_options"));
        }
        if sel == i32::MIN {
            return Err(Errno::EINVAL.into());
        }
        if sel == 0 || sel < WAIT_ANY {
            return Err(Error::Unsupported("wait_pgrp"));
        }
        let mut found = false;
        let mut best: Option<usize> = None;
        for (j, c) in self.procs.iter().enumerate() {
            if c.ppid != caller || !matches!(c.state, State::Live | State::Zombie(_)) {
                continue;
            }
            if sel != WAIT_ANY && c.pid != sel {
                continue;
            }
            found = true;
            if matches!(c.state, State::Zombie(_))
                && best.is_none_or(|b| self.procs[b].link < c.link)
            {
                best = Some(j);
            }
        }
        if !found {
            return Err(Errno::ECHILD.into());
        }
        if let Some(j) = best {
            let (pid, st) = match self.procs[j].state {
                State::Zombie(st) => (self.procs[j].pid, st),
                _ => unreachable!(),
            };
            self.procs[j] = Proc::free();
            return Ok(Waited::Reaped {
                pid,
                status: 0xffff & st,
            });
        }
        if options & WNOHANG != 0 {
            return Ok(Waited::Nothing);
        }
        self.procs[pi].block = Block::Wait(sel);
        Ok(Waited::Block)
    }

    // ----- descriptors

    /// `pipe(2)`: `(read, write)` at the two lowest free descriptors.
    pub fn pipe(&mut self, caller: Pid) -> Result<(i32, i32)> {
        let i = self.live(caller)?;
        let r = self.lowest_free(i).ok_or(Error::Errno(Errno::EMFILE))?;
        let w = self.procs[i].fds[r + 1..]
            .iter()
            .position(|e| e.fd == Fd::Free)
            .map(|k| r + 1 + k)
            .ok_or(Error::Errno(Errno::EMFILE))?;
        let n = self
            .pipes
            .iter()
            .position(|p| !p.live())
            .ok_or(Error::Errno(Errno::ENFILE))?;
        self.pipes[n].readers = 1;
        self.pipes[n].writers = 1;
        self.procs[i].fds[r] = Ent {
            fd: Fd::Read(n as u8),
            cloexec: false,
        };
        self.procs[i].fds[w] = Ent {
            fd: Fd::Write(n as u8),
            cloexec: false,
        };
        Ok((r as i32, w as i32))
    }

    pub fn close(&mut self, vfs: &mut Vfs, caller: Pid, fd: i32) -> Result<()> {
        let i = self.live(caller)?;
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        if self.procs[i].fds[f].fd == Fd::Free {
            return badf();
        }
        self.close_slot(vfs, i, f);
        Ok(())
    }

    pub fn dup(&mut self, vfs: &mut Vfs, caller: Pid, fd: i32) -> Result<i32> {
        let i = self.live(caller)?;
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        let e = self.procs[i].fds[f];
        if e.fd == Fd::Free {
            return badf();
        }
        let to = self.lowest_free(i).ok_or(Error::Errno(Errno::EMFILE))?;
        let fd2 = self.share(vfs, e.fd)?;
        self.procs[i].fds[to] = Ent {
            fd: fd2,
            cloexec: false,
        };
        Ok(to as i32)
    }

    pub fn dup2(&mut self, vfs: &mut Vfs, caller: Pid, fd: i32, to: i32) -> Result<i32> {
        let i = self.live(caller)?;
        self.dup2_at(vfs, i, fd, to)
    }

    fn dup2_at(&mut self, vfs: &mut Vfs, i: usize, fd: i32, to: i32) -> Result<i32> {
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        let e = self.procs[i].fds[f];
        if e.fd == Fd::Free {
            return badf();
        }
        let t = fd_index(to).ok_or(Error::Errno(Errno::EBADF))?;
        if f == t {
            return Ok(to);
        }
        let fd2 = self.share(vfs, e.fd)?;
        if self.procs[i].fds[t].fd != Fd::Free {
            self.close_slot(vfs, i, t);
        }
        self.procs[i].fds[t] = Ent {
            fd: fd2,
            cloexec: false,
        };
        Ok(to)
    }

    /// `fcntl(F_SETFD, FD_CLOEXEC)`.
    pub fn set_cloexec(&mut self, caller: Pid, fd: i32, on: bool) -> Result<()> {
        let i = self.live(caller)?;
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        if self.procs[i].fds[f].fd == Fd::Free {
            return badf();
        }
        self.procs[i].fds[f].cloexec = on;
        Ok(())
    }

    /// `read(2)` on a pipe end or file; console streams are the BSD layer's.
    pub fn read(&mut self, vfs: &mut Vfs, caller: Pid, fd: i32, buf: &mut [u8]) -> Result<Io> {
        let i = self.live(caller)?;
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        match self.procs[i].fds[f].fd {
            Fd::Free | Fd::Write(_) => badf(),
            Fd::Console(n) => Err(Error::Console(n)),
            Fd::File(h) => Ok(Io::Done(vfs.read(&mut self.files, h as i32, buf)?)),
            Fd::Read(n) => {
                let r = self.pipes[n as usize].read(buf);
                match r {
                    Io::Done(k) if k > 0 => self.wake(|b| b == Block::Write(n)),
                    Io::Block => self.procs[i].block = Block::Read(n),
                    _ => {}
                }
                Ok(r)
            }
        }
    }

    /// `write(2)` on a pipe end or file. Writing a pipe with no reader raises SIGPIPE,
    /// whose default action ends the caller (`Io::Killed`); the EPIPE is never seen.
    pub fn write<X: Exec<Image = I>>(
        &mut self,
        vfs: &mut Vfs,
        x: &mut X,
        caller: Pid,
        fd: i32,
        src: &[u8],
    ) -> Result<Io> {
        let i = self.live(caller)?;
        let f = fd_index(fd).ok_or(Error::Errno(Errno::EBADF))?;
        match self.procs[i].fds[f].fd {
            Fd::Free | Fd::Read(_) => badf(),
            Fd::Console(n) => Err(Error::Console(n)),
            Fd::File(h) => Ok(Io::Done(vfs.write(&mut self.files, h as i32, src)?)),
            Fd::Write(n) => {
                if self.pipes[n as usize].readers == 0 {
                    if caller == INIT {
                        return Err(Errno::EPIPE.into());
                    }
                    self.terminate(vfs, x, i, status::signaled(sig::SIGPIPE));
                    return Ok(Io::Killed);
                }
                let r = self.pipes[n as usize].write(src);
                match r {
                    Io::Done(k) if k > 0 => self.wake(|b| b == Block::Read(n)),
                    Io::Block => self.procs[i].block = Block::Write(n),
                    _ => {}
                }
                Ok(r)
            }
        }
    }
}
