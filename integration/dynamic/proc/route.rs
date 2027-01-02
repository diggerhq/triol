//! Opt-in, single-task C06 adapter. The parent is already mapped by C05.
use super::alloc::boxed::Box;
use super::{
    Access, AddressSpace, Mach, Outcome, Phys, Probe, RefCell, Running, TrapFrame, PROG, SLOTS,
};
use tirol_bsd::{Outcome as Bsd, TrapFrame as Frame};
use tirol_bsd_proc::{Entry, Router, Sys, UserMem};
use tirol_process::{self as process, Fd, Procs};
use tirol_signals::{self as sig, proc::Delivery, sys::Sys as Signal};
use tirol_spawn::{Cred, Spawner};
use tirol_threads::{
    sched::{Pick, Scheduler},
    state::{ThreadContext, TlsState},
};
use tirol_tty::{
    consts::{TIOCGPGRP, TIOCSPGRP},
    dev::{Dev, Handle, Ttys},
};
use tirol_vfs::{
    consts::{AT_FDCWD, O_CREAT, O_WRONLY},
    Vfs,
};

struct Memory<'a>(&'a AddressSpace<SLOTS>, &'a RefCell<Mach>);
impl UserMem for Memory<'_> {
    fn read(&mut self, _: i32, a: u64, b: &mut [u8]) -> bool {
        self.0.copy_in(&Phys(self.1), a, b).is_ok()
    }
    fn write(&mut self, _: i32, a: u64, b: &[u8]) -> bool {
        self.0.copy_out(&mut Phys(self.1), a, b).is_ok()
    }
    fn writable(&mut self, _: i32, a: u64, n: usize) -> bool {
        (0..n).all(|i| {
            a.checked_add(i as u64)
                .is_some_and(|v| matches!(self.0.probe(v, Access::Write), Probe::Mapped { .. }))
        })
    }
}
impl sig::UserMem for Memory<'_> {
    fn read(&mut self, a: u64, b: &mut [u8]) -> bool {
        UserMem::read(self, 0, a, b)
    }
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        UserMem::write(self, 0, a, b)
    }
}

// Admit the already-running C05 image once. Never issue a synthetic child entry.
struct Parent(Option<Entry>);
impl process::Exec for Parent {
    type Image = ();
    fn load(&mut self, _: i32, _: &[u8], _: &process::Args) -> process::Result<()> {
        self.0
            .as_ref()
            .map(|_| ())
            .ok_or(process::Error::Unsupported("child_loader"))
    }
    fn release(&mut self, _: i32, _: ()) {}
}
impl tirol_bsd_proc::Loader for Parent {
    fn entry(&mut self, _: i32, _: &(), _: &process::Args) -> Entry {
        self.0.take().unwrap()
    }
}

const N: usize = 2;
pub(super) struct State {
    vfs: Box<Vfs>,
    procs: Box<Procs<()>>,
    reader: tirol_vfs::Proc,
    spawner: Spawner,
    scheduler: Scheduler<ThreadContext, N>,
    router: Router<N>,
    pub(super) pid: i32,
    signals: sig::proc::Proc,
    tty: Box<Ttys>,
    console: Option<Handle>,
}
impl State {
    fn new(mem: &mut Memory, frame: &TrapFrame) -> Box<Self> {
        let mut vfs = Box::new(Vfs::new());
        let mut reader = vfs.new_proc();
        let path = b"/c06prog";
        let fd = vfs
            .open(&mut reader, AT_FDCWD, path, O_CREAT | O_WRONLY, 0o755)
            .unwrap();
        // K11 reads only the image header. The full image lives in C05's store.
        vfs.write(&mut reader, fd, &PROG[..512]).unwrap();
        vfs.close(&mut reader, fd).unwrap();
        let mut loader = Parent(Some(Entry {
            pc: frame.elr_el1,
            sp: frame.sp_el0,
            x: frame.x[..3].try_into().unwrap(),
        }));
        let mut procs = Box::new(Procs::new(&mut vfs));
        let mut spawner = Spawner::new(Cred::of(0, 0), b"/init");
        let mut scheduler = Scheduler::new(ThreadContext::new_user(0, 0, TlsState::default()), 1);
        let mut router = Router::new();
        let sys = &mut Sys {
            vfs: &mut vfs,
            procs: &mut procs,
            reader: &mut reader,
            spawner: &mut spawner,
            sched: &mut scheduler,
            loader: &mut loader,
            mem,
            clock: (0, 0),
        };
        let pid = router.launch(sys, path, &[path], &[]).unwrap();
        assert!(matches!(router.next(sys), Pick::Switch { save: None, .. }));
        let mut tty = Box::new(Ttys::new());
        tty.jobs.spawn(process::INIT, 0).unwrap();
        tty.jobs.spawn(pid, process::INIT).unwrap();
        let mut salt = 0;
        super::seed_guard(&mut salt).expect("K03 signal salt");
        Box::new(Self {
            vfs,
            reader,
            procs,
            spawner,
            scheduler,
            router,
            pid,
            tty,
            console: None,
            signals: sig::proc::Proc::new(pid, salt),
        })
    }
    fn route(&mut self, mem: &mut Memory, esr: u64, f: &mut Frame) -> Option<Bsd> {
        let pid = self.pid;
        let (nr, a, b, c) = (f.x(16), f.x(0) as i32, f.x(1) as i32, f.x(2));
        match nr {
            37 | 46 | 48 | 111 | 184 => {
                // K03 can wake sigsuspend immediately for a pending, unmasked signal.
                // A genuinely sleeping call has no peer in this profile.
                let mut regs = sig::Regs {
                    x: f.w[..31].try_into().unwrap(),
                    sp: f.w[31],
                    pc: f.w[32],
                    cpsr: f.w[33],
                };
                match sig::sys::syscall(
                    &mut self.signals,
                    0,
                    &mut regs,
                    mem,
                    &Environment(&self.procs),
                ) {
                    Signal::Done | Signal::Block => (),
                    _ => return None,
                }
                match self.signals.deliver(0, &mut regs, mem) {
                    Delivery::Caught { .. } => (),
                    Delivery::Nothing if nr != 111 => (),
                    _ => return None,
                }
                f.w[..31].copy_from_slice(&regs.x);
                f.w[31..].copy_from_slice(&[regs.sp, regs.pc, regs.cpsr]);
            }
            81 => f.set_ok(self.tty.jobs.getpgid(pid).unwrap() as u64),
            54 => {
                let cmd = b as u32;
                if !matches!(cmd, TIOCSPGRP | TIOCGPGRP) {
                    return None;
                }
                let mut data = [0; 4];
                if self.procs.fd(pid, a) == Fd::Free {
                    f.set_err(9)
                } else if !matches!(self.procs.fd(pid, a), Fd::Console(_)) {
                    f.set_err(25)
                } else if let Some(h) = self.console.as_mut() {
                    if cmd == TIOCSPGRP && !mem.read(pid, c, &mut data) {
                        f.set_err(14)
                    } else {
                        match self.tty.ioctl(
                            pid,
                            h,
                            cmd,
                            &mut data,
                            0,
                            &mut Posts(&mut self.signals),
                        ) {
                            Ok(()) if cmd == TIOCGPGRP && !mem.write(pid, c, &data) => {
                                f.set_err(14)
                            }
                            Ok(()) => f.set_ok(0),
                            Err(tirol_tty::errno::Error::Errno(e)) => f.set_err(e as u64),
                            _ => return None,
                        }
                    }
                } else {
                    f.set_err(25)
                }
            }
            90 | 92 => {
                let result = match (nr, b) {
                    (90, _) => self.procs.dup2(&mut self.vfs, pid, a, b),
                    (92, 1) if self.procs.fd(pid, a) == Fd::Free => {
                        Err(process::Errno::EBADF.into())
                    }
                    (92, 1) => Ok(self.procs.cloexec(pid, a) as i32),
                    (92, 2) => self.procs.set_cloexec(pid, a, c & 1 != 0).map(|_| 0),
                    _ => return None,
                };
                match result {
                    Ok(v) => f.set_ok(v as u64),
                    Err(process::Error::Errno(e)) => f.set_err(e.code() as u64),
                    _ => return None,
                }
            }
            _ => {
                let sys = &mut Sys {
                    vfs: &mut self.vfs,
                    procs: &mut self.procs,
                    reader: &mut self.reader,
                    spawner: &mut self.spawner,
                    sched: &mut self.scheduler,
                    loader: &mut Parent(None),
                    mem,
                    clock: (0, 0),
                };
                #[cfg(feature = "wrong-wait")]
                if nr == 7 {
                    f.w[16] = 20;
                }
                let out = self.router.route(sys, esr, f)?;
                if !matches!(self.router.next(sys), Pick::Same(_)) {
                    // A parked task has no peer to wake it in this profile.
                    return None;
                }
                if !f.carry() {
                    match nr {
                        147 => {
                            self.tty.jobs.setsid(pid).unwrap();
                            self.console = Some(
                                self.tty
                                    .open(pid, Dev::Console, Default::default())
                                    .unwrap(),
                            );
                        }
                        82 => self.tty.jobs.setpgid(pid, a, b).unwrap(),
                        _ => (),
                    }
                }
                return Some(out);
            }
        }
        Some(Bsd::Resume)
    }
}

struct Environment<'a>(&'a Procs<()>);
impl sig::env::Env for Environment<'_> {
    fn pid_exists(&self, pid: i32) -> bool {
        self.0.state(pid) == process::State::Live
    }
    fn thread_of_port(&self, _: u32) -> Option<usize> {
        None
    }
    fn now_us(&self) -> u64 {
        0
    }
}
struct Posts<'a>(&'a mut sig::proc::Proc);
impl tirol_tty::Signals for Posts<'_> {
    fn signal_pid(&mut self, pid: i32, s: u8) {
        if pid == self.0.pid {
            self.0.post_process(s.into());
        }
    }
    fn signal_pgrp(&mut self, pg: i32, s: u8) {
        self.signal_pid(pg, s)
    }
}

pub(super) fn dispatch(
    r: &mut Running,
    frame: &mut TrapFrame,
    esr: u64,
    space: &AddressSpace<SLOTS>,
    machine: &RefCell<Mach>,
) -> Option<Outcome> {
    let nr = frame.x[16];
    if !matches!(
        nr,
        3 | 4
            | 6
            | 7
            | 20
            | 37
            | 42
            | 46
            | 48
            | 54
            | 59
            | 81
            | 82
            | 90
            | 92
            | 111
            | 147
            | 184
            | 244
    ) {
        return None;
    }
    // The existing C06 default SIGABRT path owns termination and teardown.
    if nr == 37 && frame.x[1] == 6 {
        return None;
    }
    let mut mem = Memory(space, machine);
    let state = r.proc.get_or_insert_with(|| State::new(&mut mem, frame));
    let mut f = Frame::default();
    f.w.copy_from_slice(&frame.words());
    let result = state.route(&mut mem, esr, &mut f);
    if state.scheduler.current_slot().is_none() || state.signals.suspended(0) {
        super::unsupported_record(
            &mut super::Console,
            r.launch,
            tirol_bsd::Unsupported::Bsd(nr),
        );
        return Some(Outcome::Exit(78));
    }
    match result {
        Some(Bsd::Resume) => (),
        None if matches!(nr, 3 | 4 | 6) => return None,
        _ => {
            super::unsupported_record(
                &mut super::Console,
                r.launch,
                tirol_bsd::Unsupported::Bsd(nr),
            );
            f.set_err(78);
        }
    }
    frame.x.copy_from_slice(&f.w[..31]);
    frame.sp_el0 = f.w[31];
    frame.elr_el1 = f.w[32];
    frame.spsr_el1 = f.w[33];
    Some(Outcome::Resume)
}
