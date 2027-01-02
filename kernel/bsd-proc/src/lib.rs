//! Tirol K11-3: routes Darwin process calls from the B02 trap layer to F06 and K11.
//!
//! [`Router::route`] takes the ESR and B02 trap frame of an `svc #0x80` and returns
//! `Some(Outcome)` for the numbers it owns ([`nr::OWNED`]) or `None`, so B02's owner can
//! chain it in front of `tirol_bsd::handle_svc` without this crate editing `kernel/bsd`.
//! Spawn, exec, process groups and `proc_info` go to K11's [`Spawner`] (which reaches
//! F06 through its `Lifecycle`); exit, `wait4`, `kill`, `pipe` and descriptor I/O go to
//! F06's [`Procs`] directly; each process runs as one F03 thread.
//!
//! A call F06 answers with `Block` rewinds the PC onto the `svc`, parks the thread in
//! F03 and records why. When F06 clears the reason (a child exit for `wait4`, a peer
//! read or write for a pipe), [`Router::settle`] unparks the thread and the call runs
//! again. After every `Some(_)` the trap layer calls [`Router::next`], which is F03's
//! `pick` plus ending threads of processes that died while switched out.
//!
//! `no_std`, no allocation, no unsafe code.
#![no_std]
#![forbid(unsafe_code)]

pub mod decode;
pub mod user;

pub use decode::{decode, nr, Call};
pub use user::UserMem;

use tirol_bsd::frame::{ELR_EL1, SPSR_C, SPSR_EL1, SP_EL0};
use tirol_bsd::{Outcome, TrapFrame, Unsupported};
use tirol_process::{self as f06, Block, Fd, Io, Pid, Procs, Waited};
use tirol_spawn::{Attr, Lifecycle, Spawner};
use tirol_spawn_f06::F06;
use tirol_threads::sched::{Call as Parked, ExitStatus, Pick, Resources, Scheduler, Tid};
use tirol_threads::state::{ThreadContext, TlsState};
use tirol_vfs::Vfs;
use user::{Copy, Strings};

/// Darwin errno values the router itself returns (xnu `bsd/sys/errno.h`).
pub mod errno {
    pub const EBADF: u32 = 9;
    pub const EFAULT: u32 = 14;
    pub const EINVAL: u32 = 22;
    pub const EAGAIN: u32 = 35;
    pub const ENOSYS: u32 = 78;
}

/// Bytes moved per F06 `read`/`write` step (a kernel stack buffer).
pub const CHUNK: usize = 1024;
/// Largest path `posix_spawn`/`execve` copy in (xnu `MAXPATHLEN`).
pub const PATH_MAX: usize = 1024;
/// `proc_info` kernel buffer: `PROC_PIDPATHINFO_MAXSIZE`, plus one byte so a larger user
/// buffer still reaches K11's EOVERFLOW check.
pub const INFO_BUF: usize = tirol_spawn::info::PROC_PIDPATHINFO_MAXSIZE + 1;

/// Where a new image's first thread starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub pc: u64,
    pub sp: u64,
    /// x0..x2 at entry (the loader's argc/argv/envp convention).
    pub x: [u64; 3],
}

/// F06's loader plus the entry point of what it loaded.
pub trait Loader: f06::Exec {
    fn entry(&mut self, pid: Pid, image: &Self::Image, args: &f06::Args) -> Entry;
}

/// Everything a routed call may touch, borrowed for one call.
pub struct Sys<'a, X: Loader, M: UserMem, const N: usize> {
    pub vfs: &'a mut Vfs,
    pub procs: &'a mut Procs<X::Image>,
    pub spawner: &'a mut Spawner,
    pub sched: &'a mut Scheduler<ThreadContext, N>,
    pub loader: &'a mut X,
    pub mem: &'a mut M,
    /// The F01 process K11's exec switch reads files through.
    pub reader: &'a mut tirol_vfs::Proc,
    /// Wall clock for `pbi_start_tv*`.
    pub clock: (u64, u64),
}

macro_rules! lc {
    ($s:expr) => {
        F06 {
            vfs: &mut *$s.vfs,
            t: &mut *$s.procs,
            x: &mut *$s.loader,
            reader: &mut *$s.reader,
            clock: $s.clock,
        }
    };
}

/// A `write` that blocked part way: it resumes at `done` when retried with the same
/// arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Progress {
    fd: i32,
    buf: u64,
    len: u64,
    done: u64,
}

/// What the router knows about one F03 thread slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    tid: Option<Tid>,
    pid: Pid,
    /// The F06 reason this thread is parked for; `Block::None` when not parked.
    parked: Block,
    write: Option<Progress>,
    /// The process ended while this thread was switched out ([`Event::End`] sent).
    dead: bool,
}

const EMPTY: Slot = Slot {
    tid: None,
    pid: 0,
    parked: Block::None,
    write: None,
    dead: false,
};

/// Something the trap layer may log (the QEMU trace prints these).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// `pid`'s call blocked for `why`; its thread is parked.
    Block { pid: Pid, nr: u64, why: Block },
    /// F06 ended `pid`'s sleep; its thread is runnable again.
    Wake { pid: Pid, why: Block },
    /// `pid` ended with wait status `status`.
    End { pid: Pid, status: i32 },
}

const EVENTS: usize = 16;

/// Failure of [`Router::launch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchError {
    Errno(u32),
    Unsupported(&'static str),
    /// No free F03 thread slot.
    Threads,
}

enum Res {
    Ok(u64),
    /// Success with a second value in x1 (`pipe`).
    Ok2(u64, u64),
    Err(u32),
    Block,
    Unsup(&'static str),
    /// The frame was replaced by a new image (`execve`).
    Exec(Entry),
    /// `exit(rval)`.
    Exit(i32),
    /// The caller was ended by a signal it caused (self `kill`, SIGPIPE).
    Killed,
}

fn from_f06(e: f06::Error) -> Res {
    match e {
        f06::Error::Errno(e) => Res::Err(e.code()),
        f06::Error::Unsupported(w) => Res::Unsup(w),
        // Console streams are filtered before F06 is asked; a console error here means
        // the descriptor changed under the call.
        f06::Error::Console(_) => Res::Err(errno::EBADF),
    }
}

fn from_k11(e: tirol_spawn::Error) -> Res {
    match e {
        tirol_spawn::Error::Errno(e) => Res::Err(e.code()),
        tirol_spawn::Error::Unsupported(w) => Res::Unsup(w),
    }
}

fn from_copy(e: Copy, what: &'static str) -> Res {
    match e {
        Copy::Fault => Res::Err(errno::EFAULT),
        Copy::Capacity => Res::Unsup(what),
    }
}

macro_rules! tryr {
    ($e:expr, $f:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return $f(e),
        }
    };
}

/// Calls routed per number in [`nr::OWNED`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub calls: [u64; 14],
    pub blocks: u64,
    pub wakes: u64,
}

impl Counts {
    pub fn of(&self, number: u64) -> u64 {
        nr::OWNED
            .iter()
            .position(|n| *n == number)
            .map_or(0, |i| self.calls[i])
    }
}

pub struct Router<const N: usize> {
    slots: [Slot; N],
    events: [Option<Event>; EVENTS],
    ev_head: usize,
    ev_len: usize,
    /// Events dropped because nobody drained them.
    pub lost_events: u64,
    pub counts: Counts,
    /// Why the last `Unsupported` outcome was returned (F06's or K11's reason).
    pub last_unsupported: Option<&'static str>,
}

impl<const N: usize> Default for Router<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Router<N> {
    pub const fn new() -> Self {
        Router {
            slots: [EMPTY; N],
            events: [None; EVENTS],
            ev_head: 0,
            ev_len: 0,
            lost_events: 0,
            counts: Counts {
                calls: [0; 14],
                blocks: 0,
                wakes: 0,
            },
            last_unsupported: None,
        }
    }

    /// The process an F03 slot runs, if the router started it.
    pub fn pid_of(&self, slot: u8) -> Option<Pid> {
        let s = self.slots.get(slot as usize)?;
        s.tid.map(|_| s.pid)
    }

    /// The F06 reason the thread in `slot` is parked for.
    pub fn parked(&self, slot: u8) -> Block {
        self.slots
            .get(slot as usize)
            .map_or(Block::None, |s| s.parked)
    }

    pub fn take_event(&mut self) -> Option<Event> {
        if self.ev_len == 0 {
            return None;
        }
        let e = self.events[self.ev_head].take();
        self.ev_head = (self.ev_head + 1) % EVENTS;
        self.ev_len -= 1;
        e
    }

    fn event(&mut self, e: Event) {
        if self.ev_len == EVENTS {
            self.take_event();
            self.lost_events += 1;
        }
        self.events[(self.ev_head + self.ev_len) % EVENTS] = Some(e);
        self.ev_len += 1;
    }

    /// Starts `path` as a child of pid 1 (the first process; later ones come from
    /// `posix_spawn`). Its thread is runnable; call [`Router::next`] to run it.
    pub fn launch<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        path: &[u8],
        argv: &[&[u8]],
        envp: &[&[u8]],
    ) -> Result<Pid, LaunchError> {
        let r = sys
            .spawner
            .spawn(&mut lc!(sys), f06::INIT, path, argv, envp, &[], &Attr::NONE);
        let pid = match r {
            Ok(p) => p,
            Err(tirol_spawn::Error::Errno(e)) => return Err(LaunchError::Errno(e.code())),
            Err(tirol_spawn::Error::Unsupported(w)) => return Err(LaunchError::Unsupported(w)),
        };
        self.start(sys, f06::INIT, pid)
            .map_err(|_| LaunchError::Threads)?;
        Ok(pid)
    }

    /// Gives new process `pid` (child of `parent`) its thread. On failure the process is
    /// discarded as if never spawned.
    fn start<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        parent: Pid,
        pid: Pid,
    ) -> Result<(), ()> {
        let entry = match (sys.procs.image(pid), sys.procs.args(pid)) {
            (Some(img), Some(args)) => sys.loader.entry(pid, img, args),
            _ => return Err(()),
        };
        let mut ctx = ThreadContext::new_user(entry.pc, entry.sp, TlsState::default());
        ctx.frame.x[..3].copy_from_slice(&entry.x);
        let res = Resources {
            stack: pid as u64,
            tls: 0,
        };
        match sys.sched.spawn(ctx, res) {
            Ok(tid) => {
                // Nobody joins a process's thread: its end is the process's.
                sys.sched.detach(tid).expect("fresh thread detaches");
                self.slots[tid.slot as usize] = Slot {
                    tid: Some(tid),
                    pid,
                    parked: Block::None,
                    write: None,
                    dead: false,
                };
                Ok(())
            }
            Err(_) => {
                lc!(sys).discard(parent, pid);
                sys.spawner.sync(&lc!(sys));
                Err(())
            }
        }
    }

    /// Routes one synchronous exception of the current F03 thread. `None`: not an owned
    /// number (or a console stream for read/write), nothing changed; pass it on.
    /// `Some(_)`: handled; the frame holds the result; call [`Router::next`].
    pub fn route<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        esr: u64,
        f: &mut TrapFrame,
    ) -> Option<Outcome> {
        let call = decode(esr, f)?;
        let slot = sys.sched.current_slot()?;
        let pid = self.pid_of(slot)?;
        if let Call::Read { fd, .. } | Call::Write { fd, .. } = call {
            if let Fd::Console(_) = sys.procs.fd(pid, fd) {
                return None;
            }
        }
        let number = f.x(16);
        if let Some(i) = nr::OWNED.iter().position(|n| *n == number) {
            self.counts.calls[i] += 1;
        }
        let r = self.run(sys, slot, pid, call);
        let out = self.finish(sys, slot, pid, number, r, f);
        self.settle(sys);
        Some(out)
    }

    fn finish<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        slot: u8,
        pid: Pid,
        number: u64,
        r: Res,
        f: &mut TrapFrame,
    ) -> Outcome {
        match r {
            Res::Ok(v) => f.set_ok(v),
            Res::Ok2(a, b) => {
                f.set_ok(a);
                f.w[1] = b;
            }
            Res::Err(e) => f.set_err(e as u64),
            Res::Unsup(w) => {
                f.set_err(errno::ENOSYS as u64);
                self.last_unsupported = Some(w);
                return Outcome::Unsupported(Unsupported::Bsd(number));
            }
            Res::Exec(e) => {
                f.w[..31].fill(0);
                f.w[..3].copy_from_slice(&e.x);
                f.w[SP_EL0] = e.sp;
                f.w[ELR_EL1] = e.pc;
                f.w[SPSR_EL1] &= !SPSR_C;
            }
            Res::Block => {
                let why = sys.procs.block(pid);
                // Run the svc again once woken.
                f.w[ELR_EL1] -= 4;
                if let Ok(Parked::Blocked) = sys.sched.park() {
                    self.slots[slot as usize].parked = why;
                    self.counts.blocks += 1;
                    self.event(Event::Block {
                        pid,
                        nr: number,
                        why,
                    });
                }
                // A stale park permit lets the thread retry at once; F06 keeps the
                // reason, so the retry blocks again or succeeds.
            }
            Res::Exit(rval) => {
                self.end_current(sys, slot, pid);
                return Outcome::Exit {
                    rval,
                    code: rval as u8,
                };
            }
            Res::Killed => self.end_current(sys, slot, pid),
        }
        Outcome::Resume
    }

    fn end_current<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        slot: u8,
        pid: Pid,
    ) {
        if let f06::State::Zombie(st) = sys.procs.state(pid) {
            self.event(Event::End { pid, status: st });
        }
        let st = match sys.procs.state(pid) {
            f06::State::Zombie(st) => st as u64,
            _ => 0,
        };
        sys.sched
            .exit(ExitStatus::Value(st))
            .expect("the caller is current");
        self.slots[slot as usize] = EMPTY;
    }

    fn run<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        slot: u8,
        pid: Pid,
        call: Call,
    ) -> Res {
        match call {
            Call::Exit { rval } => match sys.procs.exit(sys.vfs, sys.loader, pid, rval) {
                Ok(()) => Res::Exit(rval),
                Err(e) => from_f06(e),
            },
            Call::Getpid => Res::Ok(pid as u64),
            Call::Getppid => Res::Ok(sys.procs.ppid(pid).unwrap_or(0) as u32 as u64),
            Call::Wait4 {
                pid: sel,
                status,
                options,
                rusage,
            } => {
                if rusage != 0 {
                    return Res::Unsup("wait4_rusage");
                }
                // Checked first, so a bad pointer never costs a reaped child.
                if status != 0 && !sys.mem.writable(pid, status, 4) {
                    return Res::Err(errno::EFAULT);
                }
                match sys.procs.wait4(pid, sel, options) {
                    Ok(Waited::Reaped { pid: c, status: st }) => {
                        if status != 0 && !sys.mem.write(pid, status, &st.to_le_bytes()) {
                            return Res::Err(errno::EFAULT);
                        }
                        sys.spawner.sync(&lc!(sys));
                        Res::Ok(c as u64)
                    }
                    Ok(Waited::Nothing) => Res::Ok(0),
                    Ok(Waited::Block) => Res::Block,
                    Err(e) => from_f06(e),
                }
            }
            Call::Kill { pid: target, sig } => {
                match sys.procs.kill(sys.vfs, sys.loader, pid, target, sig) {
                    Ok(()) if sys.procs.state(pid) != f06::State::Live => Res::Killed,
                    Ok(()) => Res::Ok(0),
                    Err(e) => from_f06(e),
                }
            }
            Call::Pipe => match sys.procs.pipe(pid) {
                Ok((r, w)) => Res::Ok2(r as u64, w as u64),
                Err(e) => from_f06(e),
            },
            Call::Close { fd } => match sys.procs.close(sys.vfs, pid, fd) {
                Ok(()) => Res::Ok(0),
                Err(e) => from_f06(e),
            },
            Call::Read { fd, buf, len } => {
                let n = (len as usize).min(CHUNK);
                if !sys.mem.writable(pid, buf, n) {
                    return Res::Err(errno::EFAULT);
                }
                let mut kb = [0u8; CHUNK];
                match sys.procs.read(sys.vfs, pid, fd, &mut kb[..n]) {
                    Ok(Io::Done(k)) => {
                        if !sys.mem.write(pid, buf, &kb[..k]) {
                            return Res::Err(errno::EFAULT);
                        }
                        Res::Ok(k as u64)
                    }
                    Ok(Io::Block) => Res::Block,
                    Ok(Io::Killed) => Res::Killed,
                    Err(e) => from_f06(e),
                }
            }
            Call::Write { fd, buf, len } => self.write(sys, slot, pid, fd, buf, len),
            Call::Execve { path, argv, envp } => {
                let mut p = [0u8; PATH_MAX];
                let n = tryr!(user::cstr(sys.mem, pid, path, &mut p, 0), |e| from_copy(
                    e,
                    "exec_path_capacity"
                ));
                let s = tryr!(Strings::copy(sys.mem, pid, argv, envp), |e| from_copy(
                    e,
                    "exec_args_capacity"
                ));
                let mut out = [&[][..]; user::MAX_STRS];
                let (av, ev) = s.split(&mut out);
                if let Err(e) = sys.spawner.execve(&mut lc!(sys), pid, &p[..n], av, ev) {
                    return from_k11(e);
                }
                self.slots[slot as usize].write = None;
                match (sys.procs.image(pid), sys.procs.args(pid)) {
                    (Some(img), Some(args)) => Res::Exec(sys.loader.entry(pid, img, args)),
                    _ => unreachable!("F06 holds the image it just loaded"),
                }
            }
            Call::Setpgid { pid: p, pgid } => match sys.spawner.setpgid(&lc!(sys), pid, p, pgid) {
                Ok(()) => Res::Ok(0),
                Err(e) => from_k11(e),
            },
            Call::Setsid => match sys.spawner.setsid(&lc!(sys), pid) {
                Ok(s) => Res::Ok(s as u64),
                Err(e) => from_k11(e),
            },
            Call::PosixSpawn {
                pid: out_pid,
                path,
                adesc,
                argv,
                envp,
            } => {
                if adesc != 0 {
                    // Attributes and file actions arrive in `_posix_spawn_args_desc`;
                    // decoding it is child ticket K11-3-1.
                    return Res::Unsup("spawn_adesc");
                }
                if out_pid != 0 && !sys.mem.writable(pid, out_pid, 4) {
                    return Res::Err(errno::EFAULT);
                }
                let mut p = [0u8; PATH_MAX];
                let n = tryr!(user::cstr(sys.mem, pid, path, &mut p, 0), |e| from_copy(
                    e,
                    "exec_path_capacity"
                ));
                let s = tryr!(Strings::copy(sys.mem, pid, argv, envp), |e| from_copy(
                    e,
                    "exec_args_capacity"
                ));
                let mut out = [&[][..]; user::MAX_STRS];
                let (av, ev) = s.split(&mut out);
                let child =
                    match sys
                        .spawner
                        .spawn(&mut lc!(sys), pid, &p[..n], av, ev, &[], &Attr::NONE)
                    {
                        Ok(c) => c,
                        Err(e) => return from_k11(e),
                    };
                if self.start(sys, pid, child).is_err() {
                    return Res::Err(errno::EAGAIN);
                }
                if out_pid != 0 && !sys.mem.write(pid, out_pid, &child.to_le_bytes()) {
                    // Checked writable above; the child runs either way, as on xnu
                    // when the copyout of the pid fails.
                    return Res::Err(errno::EFAULT);
                }
                Res::Ok(0)
            }
            Call::ProcInfo {
                callnum,
                pid: p,
                flavor,
                arg,
                buf,
                size,
            } => self.proc_info(sys, pid, callnum, p, flavor, arg, buf, size),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        slot: u8,
        pid: Pid,
        fd: i32,
        buf: u64,
        len: u64,
    ) -> Res {
        let mut p = match self.slots[slot as usize].write.take() {
            Some(p) if p.fd == fd && p.buf == buf && p.len == len => p,
            _ => Progress {
                fd,
                buf,
                len,
                done: 0,
            },
        };
        let mut kb = [0u8; CHUNK];
        loop {
            let n = ((p.len - p.done) as usize).min(CHUNK);
            let at = match p.buf.checked_add(p.done) {
                Some(a) => a,
                None => return Res::Err(errno::EFAULT),
            };
            if !sys.mem.read(pid, at, &mut kb[..n]) {
                return if p.done > 0 {
                    Res::Ok(p.done)
                } else {
                    Res::Err(errno::EFAULT)
                };
            }
            match sys.procs.write(sys.vfs, sys.loader, pid, fd, &kb[..n]) {
                Ok(Io::Done(k)) => {
                    p.done += k as u64;
                    if p.done >= p.len || (k == 0 && n == 0) {
                        return Res::Ok(p.done);
                    }
                    if k == 0 {
                        // A file that took nothing (full file system): short write.
                        return Res::Ok(p.done);
                    }
                }
                Ok(Io::Block) => {
                    self.slots[slot as usize].write = Some(p);
                    return Res::Block;
                }
                Ok(Io::Killed) => return Res::Killed,
                Err(e) if p.done > 0 => {
                    let _ = e;
                    return Res::Ok(p.done);
                }
                Err(e) => return from_f06(e),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn proc_info<X: Loader, M: UserMem>(
        &mut self,
        sys: &mut Sys<'_, X, M, N>,
        caller: Pid,
        callnum: i32,
        p: i32,
        flavor: u32,
        arg: u64,
        buf: u64,
        size: i32,
    ) -> Res {
        let len = (size.max(0) as usize).min(INFO_BUF);
        let mut kb = [0u8; INFO_BUF];
        match callnum {
            // PROC_INFO_CALL_LISTPIDS: pid is the type, flavor the typeinfo.
            1 => {
                let r = if buf == 0 {
                    sys.spawner.proc_listpids(&lc!(sys), p as u32, flavor, None)
                } else {
                    sys.spawner.proc_listpids(
                        &lc!(sys),
                        p as u32,
                        flavor,
                        Some(&mut kb[..len.min(INFO_BUF - 1)]),
                    )
                };
                let n = match r {
                    Ok(n) => n,
                    Err(e) => return from_k11(e),
                };
                if buf != 0 && !sys.mem.write(caller, buf, &kb[..n]) {
                    return Res::Err(errno::EFAULT);
                }
                Res::Ok(n as u64)
            }
            // PROC_INFO_CALL_PIDINFO.
            2 => {
                let r = sys.spawner.proc_pidinfo(
                    &lc!(sys),
                    caller,
                    p,
                    flavor as i32,
                    arg,
                    &mut kb[..len],
                );
                let n = match r {
                    Ok(n) => n,
                    Err(e) => return from_k11(e),
                };
                // The path flavor copies out the whole buffer (its value is 0).
                let out = if flavor as i32 == tirol_spawn::info::PROC_PIDPATHINFO {
                    len
                } else {
                    n
                };
                if !sys.mem.write(caller, buf, &kb[..out]) {
                    return Res::Err(errno::EFAULT);
                }
                Res::Ok(n as u64)
            }
            _ => Res::Unsup("proc_info_callnum"),
        }
    }

    /// Unparks every thread whose F06 sleep has ended and drains F03's release queue.
    /// `route` calls it after each call; call it too after any F06 change made outside
    /// the router.
    pub fn settle<X: Loader, M: UserMem>(&mut self, sys: &mut Sys<'_, X, M, N>) {
        for i in 0..N {
            let s = self.slots[i];
            let Some(tid) = s.tid else { continue };
            let live = sys.procs.state(s.pid) == f06::State::Live;
            if !live && !s.dead {
                // Killed by another process; its thread ends when F03 next picks it.
                self.slots[i].dead = true;
                if let f06::State::Zombie(st) = sys.procs.state(s.pid) {
                    self.event(Event::End {
                        pid: s.pid,
                        status: st,
                    });
                }
            }
            if s.parked == Block::None {
                continue;
            }
            if live && sys.procs.block(s.pid) != Block::None {
                continue;
            }
            // Negative control: the wake a child's exit gives a waiting parent is lost.
            if cfg!(feature = "break-exit-wake") && live && matches!(s.parked, Block::Wait(_)) {
                continue;
            }
            if sys.sched.unpark(tid).is_ok() {
                self.slots[i].parked = Block::None;
                self.counts.wakes += 1;
                self.event(Event::Wake {
                    pid: s.pid,
                    why: s.parked,
                });
            }
        }
        while sys.sched.take_released().is_some() {}
    }

    /// F03's `pick`, skipping (and ending) threads of processes that are no longer live:
    /// a process killed while switched out never runs again.
    pub fn next<X: Loader, M: UserMem>(&mut self, sys: &mut Sys<'_, X, M, N>) -> Pick {
        let mut first: Option<Option<u8>> = None;
        loop {
            match sys.sched.pick() {
                Pick::Switch { save, load } => {
                    let save = *first.get_or_insert(save);
                    let s = self.slots[load as usize];
                    if s.tid.is_none() || sys.procs.state(s.pid) == f06::State::Live {
                        return Pick::Switch { save, load };
                    }
                    sys.sched
                        .exit(ExitStatus::Canceled)
                        .expect("the loaded thread is current");
                    self.slots[load as usize] = EMPTY;
                    while sys.sched.take_released().is_some() {}
                }
                p => return p,
            }
        }
    }

    /// Reaps pid 1's exited children (pid 1 has no thread here). Returns how many.
    pub fn reap_orphans<X: Loader, M: UserMem>(&mut self, sys: &mut Sys<'_, X, M, N>) -> usize {
        let mut n = 0;
        while let Ok(Waited::Reaped { .. }) =
            sys.procs.wait4(f06::INIT, f06::WAIT_ANY, f06::WNOHANG)
        {
            n += 1;
        }
        sys.spawner.sync(&lc!(sys));
        n
    }

    /// Router invariants against F03 and F06; tests call it after every step.
    pub fn check<X: Loader, M: UserMem>(
        &self,
        sys: &mut Sys<'_, X, M, N>,
    ) -> Result<(), &'static str> {
        for (i, s) in self.slots.iter().enumerate() {
            let Some(tid) = s.tid else {
                if s.parked != Block::None || s.write.is_some() {
                    return Err("state on an empty slot");
                }
                continue;
            };
            if sys.sched.tid(i as u8) != tid {
                return Err("slot names a stale thread");
            }
            let blocked = matches!(
                sys.sched.state(i as u8),
                tirol_threads::sched::State::Blocked(_)
            );
            if blocked != (s.parked != Block::None) {
                return Err("parked record and F03 state disagree");
            }
            if s.parked != Block::None
                && sys.procs.state(s.pid) == f06::State::Live
                && sys.procs.block(s.pid) == Block::None
                && !cfg!(feature = "break-exit-wake")
            {
                return Err("thread parked after F06 ended its sleep");
            }
        }
        sys.sched.check()?;
        sys.procs.check()?;
        sys.spawner.check(&lc!(sys))
    }
}
