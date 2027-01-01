//! Tirol K11: process spawn and exec fidelity.
//!
//! Darwin's `posix_spawn` attributes and file actions, `execve` of thin arm64 Mach-O and
//! `#!` scripts, process groups and sessions, and the `proc_listpids` / `proc_pidinfo`
//! subset (`PROC_PIDTBSDINFO`, `PROC_PIDT_SHORTBSDINFO`, `PROC_PIDPATHINFO`) that
//! Foundation and ps-like tools read.
//!
//! The process table itself (pids, parents, descriptors, images, exit and wait) is F06's.
//! This crate reaches it through [`Lifecycle`] and keeps, per pid, only what F06 does not
//! have: process group, session, credentials, the exec flag, names, the text path and the
//! start time. Every spawn and exec must come through here; [`Spawner::check`] reports a
//! process that did not.
//!
//! `no_std`, no allocation, no unsafe code.
#![no_std]
#![forbid(unsafe_code)]

pub mod attr;
pub mod errno;
pub mod image;
pub mod info;

pub use attr::Attr;
pub use errno::{Errno, Error, Result};

use attr::*;
use errno::err;
use image::{classify, split, Kind, HEAD, MAX_SH_ARGS};

pub type Pid = i32;

/// Processes this crate tracks (F06's `MAX_PROCS`).
pub const MAX_PROCS: usize = 16;
/// File actions per spawn, after `CLOEXEC_DEFAULT` adds its closes.
pub const MAX_ACTIONS: usize = 64;
/// argv entries after a `#!` rewrite.
pub const MAX_ARGV: usize = 64;
/// Bytes of a recorded text path (xnu allows `MAXPATHLEN` 1024).
pub const PATH_CAP: usize = 256;
/// xnu `MAXCOMLEN`.
pub const MAXCOMLEN: usize = 16;
pub const INIT: Pid = 1;

/// What F06's table says about a pid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PState {
    Free,
    Live,
    /// Exited, not yet reaped; the wait status word.
    Zombie(i32),
}

/// One `posix_spawn` file action (`PSFA_OPEN`, `PSFA_CLOSE`, `PSFA_DUP2`, `PSFA_INHERIT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// The process table this crate drives (F06 `Procs` with its loader and F01 `Vfs`).
pub trait Lifecycle {
    /// Descriptor slots per process.
    fn fd_limit(&self) -> i32;
    fn state(&self, pid: Pid) -> PState;
    /// Parent of a live or zombie process.
    fn ppid(&self, pid: Pid) -> Option<Pid>;
    fn fd_open(&self, pid: Pid, fd: i32) -> bool;
    /// Pids of every live or zombie process, in any order; returns how many.
    fn pids(&self, out: &mut [Pid]) -> usize;
    /// The first bytes of the file `path` as `pid` would execute it: the lookup and the
    /// execute permission check happen here (ENOENT, EACCES, ...).
    fn head(&mut self, pid: Pid, path: &[u8], buf: &mut [u8]) -> Result<usize>;
    /// F06 `spawn` with no attribute flags: inherit, run `actions` in order, close
    /// close-on-exec descriptors, load `path`. All or nothing.
    fn spawn(
        &mut self,
        parent: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
        actions: &[FileAction<'_>],
    ) -> Result<Pid>;
    /// F06 `execve`: a failure leaves the caller as it was.
    fn execve(&mut self, pid: Pid, path: &[u8], argv: &[&[u8]], envp: &[&[u8]]) -> Result<()>;
    /// Removes `child`, which `spawn` has just made and nothing else has seen, leaving no
    /// zombie, image or descriptor and without waking `parent`.
    fn discard(&mut self, parent: Pid, child: Pid);
    /// Wall-clock time (seconds, microseconds) for `pbi_start_tv*`.
    fn now(&self) -> (u64, u64);
}

/// `kauth_cred` ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cred {
    pub uid: u32,
    pub gid: u32,
    pub ruid: u32,
    pub rgid: u32,
    pub svuid: u32,
    pub svgid: u32,
}

impl Cred {
    pub const fn of(uid: u32, gid: u32) -> Cred {
        Cred {
            uid,
            gid,
            ruid: uid,
            rgid: gid,
            svuid: uid,
            svgid: gid,
        }
    }
}

#[derive(Clone, Copy)]
struct Ent {
    pid: Pid,
    pgid: Pid,
    sid: Pid,
    /// `P_EXEC`: the process has run an image activator (every spawned child has).
    exec: bool,
    cred: Cred,
    /// `p_name`: last path component, at most `2 * MAXCOMLEN` bytes.
    name: [u8; 2 * MAXCOMLEN],
    name_len: u8,
    /// Text path (`p_textvp`), as looked up.
    path: [u8; PATH_CAP],
    path_len: u16,
    start: (u64, u64),
    /// Position on `allproc` (larger is nearer the head).
    seq: u64,
    /// Position on `zombproc` once seen as a zombie (0 while live).
    zseq: u64,
}

const NONE: Ent = Ent {
    pid: 0,
    pgid: 0,
    sid: 0,
    exec: false,
    cred: Cred::of(0, 0),
    name: [0; 2 * MAXCOMLEN],
    name_len: 0,
    path: [0; PATH_CAP],
    path_len: 0,
    start: (0, 0),
    seq: 0,
    zseq: 0,
};

/// A resolved image: the path the loader gets and its argv.
struct Resolved<'a> {
    path: &'a [u8],
    argc: usize,
}

pub struct Spawner {
    ents: [Ent; MAX_PROCS],
    seq: u64,
}

fn basename(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|c| *c == b'/') {
        Some(i) => &path[i + 1..],
        None => path,
    }
}

impl Spawner {
    /// Pid 1 as the session and group leader of session 1, with credentials `init`.
    pub fn new(init: Cred, init_path: &[u8]) -> Spawner {
        let mut s = Spawner {
            ents: [NONE; MAX_PROCS],
            seq: 1,
        };
        let mut e = NONE;
        e.pid = INIT;
        e.pgid = INIT;
        e.sid = INIT;
        e.cred = init;
        e.seq = 1;
        set_names(&mut e, init_path);
        s.ents[0] = e;
        s
    }

    fn slot(&self, pid: Pid) -> Option<usize> {
        if pid <= 0 {
            return None;
        }
        self.ents.iter().position(|e| e.pid == pid)
    }

    /// Forgets reaped pids and notes new zombies (their `zombproc` order).
    pub fn sync<L: Lifecycle>(&mut self, lc: &L) {
        for i in 0..MAX_PROCS {
            let pid = self.ents[i].pid;
            if pid == 0 {
                continue;
            }
            match lc.state(pid) {
                PState::Free => self.ents[i] = NONE,
                PState::Zombie(_) if self.ents[i].zseq == 0 => {
                    self.seq += 1;
                    self.ents[i].zseq = self.seq;
                }
                _ => {}
            }
        }
    }

    /// Every process of the lifecycle is known here and nothing else is.
    pub fn check<L: Lifecycle>(&self, lc: &L) -> core::result::Result<(), &'static str> {
        let mut pids = [0; MAX_PROCS];
        let n = lc.pids(&mut pids);
        for p in &pids[..n] {
            if self.slot(*p).is_none() {
                return Err("process not spawned through K11");
            }
        }
        for e in self.ents.iter().filter(|e| e.pid != 0) {
            if lc.state(e.pid) == PState::Free {
                return Err("record of a reaped pid (sync not called)");
            }
            if e.pgid <= 0 || e.sid <= 0 {
                return Err("process without a group or session");
            }
        }
        Ok(())
    }

    fn live<L: Lifecycle>(&self, lc: &L, pid: Pid) -> Result<usize> {
        match (lc.state(pid), self.slot(pid)) {
            (PState::Live, Some(i)) => Ok(i),
            _ => err(Errno::ESRCH),
        }
    }

    /// Reads and classifies `path`, following one `#!` level. `argv_out` receives the argv
    /// the loader gets.
    fn resolve<'a, L: Lifecycle>(
        lc: &mut L,
        caller: Pid,
        path: &'a [u8],
        argv: &[&'a [u8]],
        head: &'a mut [u8; HEAD],
        ihead: &mut [u8; HEAD],
        argv_out: &mut [&'a [u8]; MAX_ARGV],
    ) -> Result<Resolved<'a>> {
        let n = lc.head(caller, path, head)?;
        match classify(&head[..n], false)? {
            Kind::MachO => {
                if argv.len() > MAX_ARGV {
                    return Err(Error::Unsupported("exec_argv_capacity"));
                }
                argv_out[..argv.len()].copy_from_slice(argv);
                Ok(Resolved {
                    path,
                    argc: argv.len(),
                })
            }
            Kind::Script { start, end } => {
                let head: &'a [u8] = head;
                let mut toks: [&'a [u8]; MAX_SH_ARGS] = [&[]; MAX_SH_ARGS];
                let t = split(&head[start..end], &mut toks)?;
                let interp = toks[0];
                let m = lc.head(caller, interp, ihead)?;
                // A second `#!` is not claimed: ENOEXEC (xnu IMGPF_INTERPRET).
                classify(&ihead[..m], true)?;
                // argv: the #! words, the script path in place of argv[0], argv[1..].
                let rest = argv.get(1..).unwrap_or(&[]);
                let argc = t + 1 + rest.len();
                if argc > MAX_ARGV {
                    return Err(Error::Unsupported("exec_argv_capacity"));
                }
                argv_out[..t].copy_from_slice(&toks[..t]);
                argv_out[t] = path;
                argv_out[t + 1..argc].copy_from_slice(rest);
                Ok(Resolved { path: interp, argc })
            }
        }
    }

    /// `posix_spawn(2)` with Darwin attributes. Returns the child's pid, or the caller's
    /// with `POSIX_SPAWN_SETEXEC` (the caller then runs the new image).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn<L: Lifecycle>(
        &mut self,
        lc: &mut L,
        parent: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
        actions: &[FileAction<'_>],
        attr: &Attr,
    ) -> Result<Pid> {
        self.sync(lc);
        let pi = self.live(lc, parent)?;
        attr.check()?;
        if attr.has(POSIX_SPAWN_SETEXEC) {
            if !actions.is_empty() || attr.has(POSIX_SPAWN_CLOEXEC_DEFAULT) {
                return Err(Error::Unsupported("spawn_setexec_actions"));
            }
            return self.spawn_setexec(lc, pi, path, argv, envp, attr);
        }
        let mut acts = [FileAction::Close(-1); MAX_ACTIONS];
        if actions.len() > MAX_ACTIONS {
            return Err(Error::Unsupported("spawn_actions_capacity"));
        }
        acts[..actions.len()].copy_from_slice(actions);
        let mut na = actions.len();
        if attr.has(POSIX_SPAWN_CLOEXEC_DEFAULT) {
            na = cloexec_default(lc, parent, &mut acts, na)?;
        }
        let mut head = [0u8; HEAD];
        let mut ihead = [0u8; HEAD];
        let mut av: [&[u8]; MAX_ARGV] = [&[]; MAX_ARGV];
        let r = Self::resolve(lc, parent, path, argv, &mut head, &mut ihead, &mut av)?;
        if r.path.len() > PATH_CAP {
            return Err(Error::Unsupported("exec_path_capacity"));
        }
        let ci = self
            .ents
            .iter()
            .position(|e| e.pid == 0)
            .ok_or(Error::Errno(Errno::EAGAIN))?;
        let child = lc.spawn(parent, r.path, &av[..r.argc], envp, &acts[..na])?;
        let p = self.ents[pi];
        let mut e = NONE;
        e.pid = child;
        e.pgid = p.pgid;
        e.sid = p.sid;
        e.exec = true;
        e.cred = if attr.has(POSIX_SPAWN_RESETIDS) {
            // kauth_cred_model_setuidgid(parent ruid, parent rgid).
            Cred::of(p.cred.ruid, p.cred.rgid)
        } else {
            p.cred
        };
        set_names(&mut e, r.path);
        e.start = lc.now();
        self.seq += 1;
        e.seq = self.seq;
        self.ents[ci] = e;
        // After activation, as xnu: SETPGROUP, then SETSID; a failure ends the child.
        let post = self.post_attr(lc, child, attr);
        if let Err(x) = post {
            lc.discard(parent, child);
            self.ents[ci] = NONE;
            return Err(x);
        }
        Ok(child)
    }

    fn post_attr<L: Lifecycle>(&mut self, lc: &L, pid: Pid, attr: &Attr) -> Result<()> {
        if attr.has(POSIX_SPAWN_SETPGROUP) {
            self.setpgid(lc, pid, pid, attr.pgroup)?;
        }
        if attr.has(POSIX_SPAWN_SETSID) {
            self.setsid(lc, pid)?;
        }
        Ok(())
    }

    fn spawn_setexec<L: Lifecycle>(
        &mut self,
        lc: &mut L,
        pi: usize,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
        attr: &Attr,
    ) -> Result<Pid> {
        let pid = self.ents[pi].pid;
        // The caller is known, so the group and session changes are checked on a copy
        // before the exec: a failed SETEXEC leaves the caller as it was.
        let saved = self.ents;
        let pre = self.post_attr(lc, pid, attr);
        self.ents = saved;
        pre?;
        let mut head = [0u8; HEAD];
        let mut ihead = [0u8; HEAD];
        let mut av: [&[u8]; MAX_ARGV] = [&[]; MAX_ARGV];
        let r = Self::resolve(lc, pid, path, argv, &mut head, &mut ihead, &mut av)?;
        if r.path.len() > PATH_CAP {
            return Err(Error::Unsupported("exec_path_capacity"));
        }
        lc.execve(pid, r.path, &av[..r.argc], envp)?;
        let e = &mut self.ents[pi];
        e.exec = true;
        if attr.has(POSIX_SPAWN_RESETIDS) {
            e.cred = Cred::of(e.cred.ruid, e.cred.rgid);
        }
        set_names(e, r.path);
        self.post_attr(lc, pid, attr)
            .expect("checked before the exec");
        Ok(pid)
    }

    /// `execve(2)`: Mach-O or `#!`, then F06's exec. Group, session and credentials stay.
    pub fn execve<L: Lifecycle>(
        &mut self,
        lc: &mut L,
        pid: Pid,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
    ) -> Result<()> {
        self.sync(lc);
        let i = self.live(lc, pid)?;
        let mut head = [0u8; HEAD];
        let mut ihead = [0u8; HEAD];
        let mut av: [&[u8]; MAX_ARGV] = [&[]; MAX_ARGV];
        let r = Self::resolve(lc, pid, path, argv, &mut head, &mut ihead, &mut av)?;
        if r.path.len() > PATH_CAP {
            return Err(Error::Unsupported("exec_path_capacity"));
        }
        lc.execve(pid, r.path, &av[..r.argc], envp)?;
        let e = &mut self.ents[i];
        e.exec = true;
        set_names(e, r.path);
        Ok(())
    }

    // ----- process groups and sessions (xnu bsd/kern/kern_prot.c rules)

    /// Is `p` `cur` or a descendant of it (xnu `inferior`)?
    fn inferior<L: Lifecycle>(lc: &L, mut p: Pid, cur: Pid) -> bool {
        for _ in 0..=MAX_PROCS {
            if p == cur {
                return true;
            }
            match lc.ppid(p) {
                Some(q) if q > 0 => p = q,
                _ => return false,
            }
        }
        false
    }

    /// Is there a process group `pgid` (a live or zombie member; xnu removes a member
    /// from its group when it is reaped)? Returns its session.
    fn pgrp_session(&self, pgid: Pid) -> Option<Pid> {
        self.ents
            .iter()
            .find(|e| e.pid != 0 && e.pgid == pgid)
            .map(|e| e.sid)
    }

    /// `setpgid(2)` called by `cur`.
    pub fn setpgid<L: Lifecycle>(&mut self, lc: &L, cur: Pid, pid: Pid, pgid: Pid) -> Result<()> {
        let ci = self.live(lc, cur)?;
        let ti = if pid != 0 && pid != cur {
            let ti = self.live(lc, pid)?;
            if !Self::inferior(lc, pid, cur) {
                return err(Errno::ESRCH);
            }
            if self.ents[ti].sid != self.ents[ci].sid {
                return err(Errno::EPERM);
            }
            if self.ents[ti].exec {
                return err(Errno::EACCES);
            }
            ti
        } else {
            ci
        };
        let t = self.ents[ti];
        if t.sid == t.pid {
            return err(Errno::EPERM);
        }
        if pgid < 0 {
            return err(Errno::EINVAL);
        }
        let pgid = if pgid == 0 { t.pid } else { pgid };
        if pgid != t.pid {
            match self.pgrp_session(pgid) {
                Some(s) if s == self.ents[ci].sid => {}
                _ => return err(Errno::EPERM),
            }
        }
        self.ents[ti].pgid = pgid;
        Ok(())
    }

    /// `setsid(2)`: returns the new session id.
    pub fn setsid<L: Lifecycle>(&mut self, lc: &L, cur: Pid) -> Result<Pid> {
        let i = self.live(lc, cur)?;
        if self.ents[i].pgid == cur || self.pgrp_session(cur).is_some() {
            return err(Errno::EPERM);
        }
        self.ents[i].pgid = cur;
        self.ents[i].sid = cur;
        Ok(cur)
    }

    /// `getpgid(2)`; pid 0 is the caller. A zombie is ESRCH (xnu `proc_find`).
    pub fn getpgid<L: Lifecycle>(&self, lc: &L, cur: Pid, pid: Pid) -> Result<Pid> {
        let pid = if pid == 0 { cur } else { pid };
        Ok(self.ents[self.live(lc, pid)?].pgid)
    }

    /// `getsid(2)`; pid 0 is the caller.
    pub fn getsid<L: Lifecycle>(&self, lc: &L, cur: Pid, pid: Pid) -> Result<Pid> {
        let pid = if pid == 0 { cur } else { pid };
        Ok(self.ents[self.live(lc, pid)?].sid)
    }

    pub fn cred(&self, pid: Pid) -> Option<Cred> {
        self.slot(pid).map(|i| self.ents[i].cred)
    }

    /// Sets credentials (test setup and the future setuid family).
    pub fn set_cred(&mut self, pid: Pid, c: Cred) -> Result<()> {
        let i = self.slot(pid).ok_or(Error::Errno(Errno::ESRCH))?;
        self.ents[i].cred = c;
        Ok(())
    }
}

fn set_names(e: &mut Ent, path: &[u8]) {
    let b = basename(path);
    let n = b.len().min(2 * MAXCOMLEN);
    e.name = [0; 2 * MAXCOMLEN];
    e.name[..n].copy_from_slice(&b[..n]);
    e.name_len = n as u8;
    let p = path.len().min(PATH_CAP);
    e.path = [0; PATH_CAP];
    e.path[..p].copy_from_slice(&path[..p]);
    e.path_len = p as u16;
}

/// `POSIX_SPAWN_CLOEXEC_DEFAULT` as extra `Close` actions: only descriptors that the file
/// actions name (`OPEN`, `INHERIT`, the target of `DUP2`) survive into the child; every
/// other descriptor the child would still hold is closed after the actions.
fn cloexec_default<L: Lifecycle>(
    lc: &L,
    parent: Pid,
    acts: &mut [FileAction<'_>; MAX_ACTIONS],
    n: usize,
) -> Result<usize> {
    let lim = lc.fd_limit().clamp(0, 256) as usize;
    let mut open = [false; 256];
    let mut keep = [false; 256];
    for (fd, o) in open.iter_mut().enumerate().take(lim) {
        *o = lc.fd_open(parent, fd as i32);
    }
    let ix = |fd: i32| usize::try_from(fd).ok().filter(|i| *i < lim);
    for a in &acts[..n] {
        match *a {
            FileAction::Open { fd, .. } | FileAction::Inherit(fd) => {
                if let Some(i) = ix(fd) {
                    open[i] = true;
                    keep[i] = true;
                }
            }
            FileAction::Dup2 { to, .. } => {
                if let Some(i) = ix(to) {
                    open[i] = true;
                    keep[i] = true;
                }
            }
            FileAction::Close(fd) => {
                if let Some(i) = ix(fd) {
                    open[i] = false;
                }
            }
        }
    }
    let mut m = n;
    for fd in 0..lim {
        if open[fd] && !keep[fd] {
            if m == MAX_ACTIONS {
                return Err(Error::Unsupported("spawn_actions_capacity"));
            }
            acts[m] = FileAction::Close(fd as i32);
            m += 1;
        }
    }
    Ok(m)
}
