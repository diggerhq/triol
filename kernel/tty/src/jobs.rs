//! Sessions, process groups and controlling terminals (setsid, setpgid, getpgid, getsid),
//! with the checks the terminal layer needs: foreground/background, orphaned groups.
//!
//! `fork`/`exec`/`exit` and signal dispositions belong to B05/F06. Until they land, this
//! table is fed through [`Jobs::spawn`], [`Jobs::mark_exec`], [`Jobs::exit`] and
//! [`Jobs::set_stop_sigs`] (see README, Stubs). Signal delivery goes to a [`Signals`] sink.

use crate::errno::*;

pub type Pid = i32;
/// Index of a terminal in the owner's device table.
pub type TtyId = u16;

pub const MAX_PROCS: usize = 64;

/// Where the terminal layer sends signals. F06 implements it with real delivery.
pub trait Signals {
    fn signal_pgrp(&mut self, pgid: Pid, sig: u8);
    fn signal_pid(&mut self, pid: Pid, sig: u8);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Proc {
    pub pid: Pid,
    pub ppid: Pid,
    pub pgid: Pid,
    pub sid: Pid,
    /// Has called exec since fork (setpgid on it from the parent then fails with EACCES).
    pub execd: bool,
    /// Has a controlling terminal through its session (cleared by TIOCNOTTY on /dev/tty).
    pub controlt: bool,
    /// SIGTTIN is ignored or blocked.
    pub ttin_masked: bool,
    /// SIGTTOU is ignored or blocked.
    pub ttou_masked: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Session {
    sid: Pid,
    ctty: Option<TtyId>,
    used: bool,
}

#[derive(Clone, Debug)]
pub struct Jobs {
    procs: [Option<Proc>; MAX_PROCS],
    sess: [Session; MAX_PROCS],
}

impl Default for Jobs {
    fn default() -> Self {
        Self::new()
    }
}

impl Jobs {
    pub fn new() -> Self {
        Jobs {
            procs: [None; MAX_PROCS],
            sess: [Session::default(); MAX_PROCS],
        }
    }

    pub fn get(&self, pid: Pid) -> Option<&Proc> {
        self.procs.iter().flatten().find(|p| p.pid == pid)
    }
    fn get_mut(&mut self, pid: Pid) -> Option<&mut Proc> {
        self.procs.iter_mut().flatten().find(|p| p.pid == pid)
    }
    fn session(&self, sid: Pid) -> Option<&Session> {
        self.sess.iter().find(|s| s.used && s.sid == sid)
    }
    fn session_mut(&mut self, sid: Pid) -> Option<&mut Session> {
        self.sess.iter_mut().find(|s| s.used && s.sid == sid)
    }
    fn new_session(&mut self, sid: Pid) -> Result<()> {
        let slot = self
            .sess
            .iter_mut()
            .find(|s| !s.used)
            .ok_or(Error::Errno(EAGAIN))?;
        *slot = Session {
            sid,
            ctty: None,
            used: true,
        };
        Ok(())
    }
    fn gc_sessions(&mut self) {
        for i in 0..MAX_PROCS {
            let s = self.sess[i];
            if s.used && !self.procs.iter().flatten().any(|p| p.sid == s.sid) {
                self.sess[i].used = false;
            }
        }
    }

    // ------------------------------------------------- stubs for B05/F06 lifecycle

    /// Creates `pid` as a child of `ppid` (fork), inheriting group, session and terminal.
    /// `ppid == 0` creates a process in its own new session (the first process).
    pub fn spawn(&mut self, pid: Pid, ppid: Pid) -> Result<()> {
        if pid <= 0 || self.get(pid).is_some() {
            return Err(Error::Errno(EINVAL));
        }
        let p = if ppid == 0 {
            self.new_session(pid)?;
            Proc {
                pid,
                ppid: 0,
                pgid: pid,
                sid: pid,
                ..Proc::default()
            }
        } else {
            let parent = *self.get(ppid).ok_or(Error::Errno(ESRCH))?;
            Proc {
                pid,
                ppid,
                execd: false,
                ..parent
            }
        };
        let slot = self
            .procs
            .iter_mut()
            .find(|s| s.is_none())
            .ok_or(Error::Errno(EAGAIN))?;
        *slot = Some(p);
        Ok(())
    }
    pub fn mark_exec(&mut self, pid: Pid) {
        if let Some(p) = self.get_mut(pid) {
            p.execd = true;
        }
    }
    pub fn set_stop_sigs(&mut self, pid: Pid, ttin_masked: bool, ttou_masked: bool) {
        if let Some(p) = self.get_mut(pid) {
            p.ttin_masked = ttin_masked;
            p.ttou_masked = ttou_masked;
        }
    }
    /// Removes `pid`; its children are reparented to 1. Returns the session's terminal if
    /// `pid` was a session leader holding one (the caller hangs that terminal up).
    pub fn exit(&mut self, pid: Pid) -> Option<(Pid, TtyId)> {
        let p = *self.get(pid)?;
        for q in self.procs.iter_mut().flatten() {
            if q.ppid == pid {
                q.ppid = 1;
            }
        }
        for s in self.procs.iter_mut() {
            if s.map(|q| q.pid) == Some(pid) {
                *s = None;
            }
        }
        let mut out = None;
        if p.sid == pid {
            if let Some(s) = self.session_mut(pid) {
                if let Some(t) = s.ctty.take() {
                    out = Some((pid, t));
                }
            }
            for q in self.procs.iter_mut().flatten() {
                if q.sid == pid {
                    q.controlt = false;
                }
            }
        }
        self.gc_sessions();
        out
    }

    // ------------------------------------------------- calls

    /// setsid(2).
    pub fn setsid(&mut self, pid: Pid) -> Result<Pid> {
        self.get(pid).ok_or(Error::Errno(ESRCH))?;
        if self.procs.iter().flatten().any(|q| q.pgid == pid) {
            return Err(Error::Errno(EPERM));
        }
        self.new_session(pid)?;
        let p = self.get_mut(pid).ok_or(Error::Errno(ESRCH))?;
        p.sid = pid;
        p.pgid = pid;
        p.controlt = false;
        self.gc_sessions();
        Ok(pid)
    }

    /// setpgid(2) called by `caller`.
    pub fn setpgid(&mut self, caller: Pid, pid: Pid, pgid: Pid) -> Result<()> {
        if pgid < 0 {
            return Err(Error::Errno(EINVAL));
        }
        let me = *self.get(caller).ok_or(Error::Errno(ESRCH))?;
        let pid = if pid == 0 { caller } else { pid };
        let target = *self.get(pid).ok_or(Error::Errno(ESRCH))?;
        if pid != caller {
            if target.ppid != caller {
                return Err(Error::Errno(ESRCH));
            }
            if target.sid != me.sid {
                return Err(Error::Errno(EPERM));
            }
            if target.execd {
                return Err(Error::Errno(EACCES));
            }
        }
        if target.sid == pid {
            return Err(Error::Errno(EPERM));
        }
        let pgid = if pgid == 0 { pid } else { pgid };
        if pgid != pid
            && !self
                .procs
                .iter()
                .flatten()
                .any(|q| q.pgid == pgid && q.sid == me.sid)
        {
            return Err(Error::Errno(EPERM));
        }
        if let Some(t) = self.get_mut(pid) {
            t.pgid = pgid;
        }
        Ok(())
    }

    pub fn getpgid(&self, pid: Pid) -> Result<Pid> {
        self.get(pid).map(|p| p.pgid).ok_or(Error::Errno(ESRCH))
    }
    pub fn getsid(&self, pid: Pid) -> Result<Pid> {
        self.get(pid).map(|p| p.sid).ok_or(Error::Errno(ESRCH))
    }

    // ------------------------------------------------- terminal queries

    /// The controlling terminal of `pid`, if it has one.
    pub fn ctty(&self, pid: Pid) -> Option<TtyId> {
        let p = self.get(pid)?;
        if !p.controlt {
            return None;
        }
        self.session(p.sid)?.ctty
    }
    pub fn session_ctty(&self, sid: Pid) -> Option<TtyId> {
        self.session(sid)?.ctty
    }
    /// Makes `tty` the controlling terminal of `pid`'s session (caller checked the rules).
    pub fn attach(&mut self, pid: Pid, tty: TtyId) {
        let Some(sid) = self.get(pid).map(|p| p.sid) else {
            return;
        };
        if let Some(s) = self.session_mut(sid) {
            s.ctty = Some(tty);
        }
        for q in self.procs.iter_mut().flatten() {
            if q.sid == sid {
                q.controlt = true;
            }
        }
    }
    /// Drops the controlling terminal of `sid` (hangup or revoke).
    pub fn detach_session(&mut self, sid: Pid) {
        if let Some(s) = self.session_mut(sid) {
            s.ctty = None;
        }
        for q in self.procs.iter_mut().flatten() {
            if q.sid == sid {
                q.controlt = false;
            }
        }
    }
    /// TIOCNOTTY for a non-leader: this process stops using its controlling terminal.
    pub fn drop_controlt(&mut self, pid: Pid) {
        if let Some(p) = self.get_mut(pid) {
            p.controlt = false;
        }
    }
    pub fn pgrp_exists_in(&self, pgid: Pid, sid: Pid) -> bool {
        self.procs
            .iter()
            .flatten()
            .any(|q| q.pgid == pgid && q.sid == sid)
    }
    /// POSIX orphaned process group: no member has a parent in another group of the same
    /// session. A group with no members counts as orphaned.
    pub fn orphaned(&self, pgid: Pid) -> bool {
        !self
            .procs
            .iter()
            .flatten()
            .filter(|q| q.pgid == pgid)
            .any(|q| {
                self.get(q.ppid)
                    .is_some_and(|parent| parent.pgid != pgid && parent.sid == q.sid)
            })
    }
}
