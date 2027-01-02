//! The router over the real F06 table, K11 spawner, F01 files and F03 scheduler. Only
//! the loader and user memory are test stand-ins (tests/STUBS.md). The test plays the
//! CPU: it issues each `svc #0x80` of whichever thread F03 says is current, with that
//! thread's saved registers, and re-issues a call whose PC the router rewound.
use tirol_bsd::frame::{ELR_EL1, SPSR_C, SPSR_EL1, SP_EL0};
use tirol_bsd::{Outcome, TrapFrame, Unsupported};
use tirol_bsd_proc::*;
use tirol_process::{self as f06, Block, Pid, Procs};
use tirol_spawn::{Cred, Spawner};
use tirol_threads::sched::{Pick, Scheduler};
use tirol_threads::state::{ThreadContext, TlsState};
use tirol_vfs::consts::{AT_FDCWD, O_CREAT, O_WRONLY};
use tirol_vfs::Vfs;

const ESR_SVC80: u64 = (0x15 << 26) | (1 << 25) | 0x80;
const N: usize = 8;
const BASE: u64 = 0x10_0000;
const SIZE: usize = 256 * 1024;

const EBADF: u64 = 9;
const ESRCH: u64 = 3;
const ECHILD: u64 = 10;
const EFAULT: u64 = 14;
const ENOSYS: u64 = 78;
const EPERM: u64 = 1;

/// Flat user memory shared by every pid (the QEMU guest's MMU-off model).
struct Mem {
    bytes: Vec<u8>,
    top: usize,
}

impl Mem {
    fn range(&self, addr: u64, len: usize) -> Option<core::ops::Range<usize>> {
        let off = addr.checked_sub(BASE)? as usize;
        let end = off.checked_add(len)?;
        (end <= self.bytes.len()).then_some(off..end)
    }
    fn put(&mut self, data: &[u8]) -> u64 {
        let at = self.top;
        self.bytes[at..at + data.len()].copy_from_slice(data);
        self.top = (at + data.len() + 15) & !15;
        BASE + at as u64
    }
    fn cstr(&mut self, s: &str) -> u64 {
        let mut v = s.as_bytes().to_vec();
        v.push(0);
        self.put(&v)
    }
    fn strv(&mut self, v: &[&str]) -> u64 {
        let ptrs: Vec<u64> = v.iter().map(|s| self.cstr(s)).collect();
        let mut raw = Vec::new();
        for p in ptrs.iter().chain([0u64].iter()) {
            raw.extend_from_slice(&p.to_le_bytes());
        }
        self.put(&raw)
    }
    fn u32_at(&self, addr: u64) -> u32 {
        let r = self.range(addr, 4).unwrap();
        u32::from_le_bytes(self.bytes[r].try_into().unwrap())
    }
    fn get(&self, addr: u64, len: usize) -> Vec<u8> {
        self.bytes[self.range(addr, len).unwrap()].to_vec()
    }
}

impl UserMem for Mem {
    fn read(&mut self, _pid: Pid, addr: u64, buf: &mut [u8]) -> bool {
        match self.range(addr, buf.len()) {
            Some(r) => {
                buf.copy_from_slice(&self.bytes[r]);
                true
            }
            None => false,
        }
    }
    fn write(&mut self, _pid: Pid, addr: u64, src: &[u8]) -> bool {
        match self.range(addr, src.len()) {
            Some(r) => {
                self.bytes[r].copy_from_slice(src);
                true
            }
            None => false,
        }
    }
    fn writable(&mut self, _pid: Pid, addr: u64, len: usize) -> bool {
        self.range(addr, len).is_some()
    }
}

/// Loads any MH_EXECUTE written by the test; the entry PC names the program.
struct Loader(Vec<(Vec<u8>, u64)>);

impl f06::Exec for Loader {
    type Image = u64;
    fn load(&mut self, _pid: Pid, path: &[u8], _args: &f06::Args) -> f06::Result<u64> {
        self.0
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, pc)| *pc)
            .ok_or(f06::Errno::ENOENT.into())
    }
    fn release(&mut self, _pid: Pid, _image: u64) {}
}

impl tirol_bsd_proc::Loader for Loader {
    fn entry(&mut self, pid: Pid, image: &u64, args: &f06::Args) -> Entry {
        Entry {
            pc: *image,
            sp: 0x7000_0000 + pid as u64 * 0x1000,
            x: [args.argc() as u64, 0, 0],
        }
    }
}

fn macho() -> Vec<u8> {
    let mut v = Vec::new();
    for w in [0xfeed_facfu32, 0x0100_000c, 0, 2, 0, 0, 0, 0] {
        v.extend_from_slice(&w.to_le_bytes());
    }
    v
}

struct W {
    vfs: Box<Vfs>,
    procs: Box<Procs<u64>>,
    spawner: Spawner,
    sched: Box<Scheduler<ThreadContext, N>>,
    loader: Loader,
    mem: Mem,
    reader: tirol_vfs::Proc,
    r: Router<N>,
}

macro_rules! sys {
    ($w:expr) => {
        &mut Sys {
            vfs: &mut $w.vfs,
            procs: &mut $w.procs,
            spawner: &mut $w.spawner,
            sched: &mut $w.sched,
            loader: &mut $w.loader,
            mem: &mut $w.mem,
            reader: &mut $w.reader,
            clock: (1_700_000_000, 0),
        }
    };
}

/// Entry PCs of the test programs.
const PARENT: u64 = 0x4000_1000;
const CHILD: u64 = 0x4000_2000;
const OTHER: u64 = 0x4000_3000;

struct Ret {
    out: Option<Outcome>,
    f: TrapFrame,
}

impl Ret {
    fn ok(&self) -> u64 {
        assert!(
            !self.f.carry(),
            "expected success, got errno {}",
            self.f.x(0)
        );
        self.f.x(0)
    }
    fn err(&self) -> u64 {
        assert!(self.f.carry(), "expected carry set, x0 = {}", self.f.x(0));
        assert_eq!(self.f.x(1), 0);
        self.f.x(0)
    }
}

impl W {
    fn new() -> W {
        let mut vfs = Box::new(Vfs::new());
        let procs = Box::new(Procs::new(&mut vfs));
        let mut reader = vfs.new_proc();
        for d in [&b"/bin"[..], b"/sbin"] {
            vfs.mkdir(&mut reader, AT_FDCWD, d, 0o755).unwrap();
        }
        let mut w = W {
            vfs,
            procs,
            spawner: Spawner::new(Cred::of(0, 0), b"/sbin/launchd"),
            sched: Box::new(Scheduler::new(
                ThreadContext::new_user(0, 0, TlsState::default()),
                1,
            )),
            loader: Loader(vec![]),
            mem: Mem {
                bytes: vec![0; SIZE],
                top: 0,
            },
            reader,
            r: Router::new(),
        };
        w.add("/bin/parent", PARENT, 0o755);
        w.add("/bin/child", CHILD, 0o755);
        w.add("/bin/other", OTHER, 0o755);
        w.add("/bin/noexec", OTHER, 0o644);
        w
    }

    fn add(&mut self, path: &str, pc: u64, mode: u32) {
        let fd = self
            .vfs
            .open(
                &mut self.reader,
                AT_FDCWD,
                path.as_bytes(),
                O_CREAT | O_WRONLY,
                mode,
            )
            .unwrap();
        self.vfs.write(&mut self.reader, fd, &macho()).unwrap();
        self.vfs.close(&mut self.reader, fd).unwrap();
        self.loader.0.push((path.as_bytes().to_vec(), pc));
    }

    /// Launches /bin/parent and runs it.
    fn boot() -> (W, Pid) {
        let mut w = W::new();
        let pid =
            w.r.launch(sys!(w), b"/bin/parent", &[b"parent"], &[])
                .unwrap();
        assert_eq!(pid, 2);
        assert!(matches!(w.r.next(sys!(w)), Pick::Switch { save: None, .. }));
        w.check();
        (w, pid)
    }

    fn check(&mut self) {
        self.r.check(sys!(self)).unwrap();
    }

    fn cur(&self) -> u8 {
        self.sched.current_slot().expect("a thread runs")
    }
    fn cur_pid(&self) -> Pid {
        self.r.pid_of(self.cur()).unwrap()
    }
    fn pc(&self) -> u64 {
        self.sched.ctx(self.cur()).frame.elr_el1
    }

    fn frame(&self) -> TrapFrame {
        let c = &self.sched.ctx(self.cur()).frame;
        let mut f = TrapFrame::default();
        f.w[..31].copy_from_slice(&c.x);
        f.w[SP_EL0] = c.sp_el0;
        f.w[ELR_EL1] = c.elr_el1;
        f.w[SPSR_EL1] = c.spsr_el1;
        f
    }

    fn store(&mut self, slot: u8, f: &TrapFrame) {
        let c = &mut self.sched.ctx_mut(slot).frame;
        c.x.copy_from_slice(&f.w[..31]);
        c.sp_el0 = f.w[SP_EL0];
        c.elr_el1 = f.w[ELR_EL1];
        c.spsr_el1 = f.w[SPSR_EL1];
    }

    /// The current thread executes `svc #0x80` at its PC with registers `f`.
    fn exec(&mut self, esr: u64, mut f: TrapFrame) -> Ret {
        let slot = self.cur();
        f.w[ELR_EL1] += 4;
        let out = self.r.route(sys!(self), esr, &mut f);
        if out.is_some() {
            self.store(slot, &f);
        }
        self.check();
        Ret { out, f }
    }

    fn svc(&mut self, number: u64, args: &[u64]) -> Ret {
        let mut f = self.frame();
        for (i, a) in args.iter().enumerate() {
            f.w[i] = *a;
        }
        f.w[16] = number;
        self.exec(ESR_SVC80, f)
    }

    /// Re-runs the current thread's rewound svc with its saved registers.
    fn retry(&mut self) -> Ret {
        let f = self.frame();
        self.exec(ESR_SVC80, f)
    }

    fn next(&mut self) -> Pick {
        let p = self.r.next(sys!(self));
        self.check();
        p
    }

    fn events(&mut self) -> Vec<Event> {
        std::iter::from_fn(|| self.r.take_event()).collect()
    }

    /// posix_spawn(&pid, path, NULL, argv, NULL) from the current thread.
    fn spawn(&mut self, path: &str) -> (Ret, u64) {
        let pp = self.mem.put(&[0; 4]);
        let path_p = self.mem.cstr(path);
        let argv = self.mem.strv(&[path]);
        (self.svc(nr::POSIX_SPAWN, &[pp, path_p, 0, argv, 0]), pp)
    }
}

// ----- claiming and decoding

#[test]
fn unowned_numbers_are_none_and_touch_nothing() {
    let (mut w, _) = W::boot();
    for number in [
        0u64,
        2,
        5,
        33,
        0x1_0007,
        0x1_0000_00F4,
        0x8000_0000,
        (-26i64) as u64,
    ] {
        let mut f = w.frame();
        f.w[..3].copy_from_slice(&[1, 2, 3]);
        f.w[16] = number;
        let r = w.exec(ESR_SVC80, f);
        f.w[ELR_EL1] += 4;
        assert_eq!(r.out, None, "number {number:#x} must not be claimed");
        assert_eq!(r.f, f, "frame untouched");
    }
    assert_eq!(w.r.counts, Counts::default());
    // Not svc #0x80: an SVC with another immediate and a data abort.
    let mut f = w.frame();
    f.w[16] = nr::WAIT4;
    assert_eq!(w.exec((0x15 << 26) | 0x81, f).out, None);
    assert_eq!(w.exec(0x24 << 26, f).out, None);
}

#[test]
fn owned_numbers_decode() {
    let mut f = TrapFrame::default();
    for n in nr::OWNED {
        f.w[16] = n;
        assert!(decode(ESR_SVC80, &f).is_some(), "{n}");
    }
    f.w[16] = nr::WAIT4;
    f.w[0] = 0xffff_ffff_ffff_ffff;
    f.w[1] = 0x1234;
    f.w[2] = 0x1_0000_0001;
    assert_eq!(
        decode(ESR_SVC80, &f),
        Some(Call::Wait4 {
            pid: -1,
            status: 0x1234,
            options: 1,
            rusage: 0
        })
    );
}

#[test]
fn console_io_falls_through_to_b02() {
    let (mut w, _) = W::boot();
    let msg = w.mem.put(b"hi\n");
    assert_eq!(w.svc(nr::WRITE, &[1, msg, 3]).out, None);
    assert_eq!(w.svc(nr::READ, &[0, msg, 3]).out, None);
    // A descriptor F06 says is not open is F06's answer, not B02's.
    let r = w.svc(nr::WRITE, &[9, msg, 3]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert_eq!(r.err(), EBADF);
}

// ----- errors in Darwin form

#[test]
fn esrch_and_echild_set_carry() {
    let (mut w, _) = W::boot();
    let r = w.svc(nr::KILL, &[9999, 0, 1]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert_eq!(r.err(), ESRCH);
    let st = w.mem.put(&[0xaa; 4]);
    let r = w.svc(nr::WAIT4, &[u64::MAX, st, 0, 0]);
    assert_eq!(r.err(), ECHILD);
    assert_eq!(w.mem.u32_at(st), 0xaaaa_aaaa, "status untouched on error");
    // Success clears the carry left by the last failure.
    assert_eq!(w.svc(nr::GETPID, &[]).ok(), 2);
    assert_eq!(w.svc(nr::GETPPID, &[]).ok(), 1);
    assert_eq!(w.frame().w[SPSR_EL1] & SPSR_C, 0);
}

#[test]
fn unsupported_is_enosys_and_named() {
    let (mut w, _) = W::boot();
    let path = w.mem.cstr("/bin/child");
    let adesc = w.mem.put(&[0; 64]);
    let r = w.svc(nr::POSIX_SPAWN, &[0, path, adesc, 0, 0]);
    assert_eq!(r.out, Some(Outcome::Unsupported(Unsupported::Bsd(244))));
    assert_eq!(r.err(), ENOSYS);
    assert_eq!(w.r.last_unsupported, Some("spawn_adesc"));
    assert_eq!(w.procs.processes(), 2, "no child made");
    let st = w.mem.put(&[0; 4]);
    let r = w.svc(nr::WAIT4, &[u64::MAX, st, 0, st]);
    assert_eq!(r.out, Some(Outcome::Unsupported(Unsupported::Bsd(7))));
    assert_eq!(w.r.last_unsupported, Some("wait4_rusage"));
}

// ----- spawn, block in wait4, wake on exit

#[test]
fn wait4_blocks_and_child_exit_wakes_it() {
    let (mut w, parent) = W::boot();
    let (r, pp) = w.spawn("/bin/child");
    assert_eq!(r.ok(), 0);
    let child = w.mem.u32_at(pp) as Pid;
    assert_eq!(child, 3);
    assert_eq!(w.next(), Pick::Same(w.cur()), "spawn does not switch");

    let st = w.mem.put(&[0; 4]);
    let pc = w.pc();
    let r = w.svc(nr::WAIT4, &[u64::MAX, st, 0, 0]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert_eq!(r.f.w[ELR_EL1], pc, "PC back on the svc");
    let pslot = w.cur();
    assert_eq!(w.r.parked(pslot), Block::Wait(-1));
    assert!(matches!(w.next(), Pick::Switch { load, .. } if w.r.pid_of(load) == Some(child)));
    assert_eq!(w.pc(), CHILD);
    assert_eq!(w.frame().x(0), 1, "argc");

    // The child exits 3: the parent's thread is unparked by that exit, not by a poll.
    let r = w.svc(nr::EXIT, &[3]);
    assert_eq!(r.out, Some(Outcome::Exit { rval: 3, code: 3 }));
    #[cfg(not(feature = "break-exit-wake"))]
    {
        assert_eq!(w.r.parked(pslot), Block::None);
        assert!(matches!(w.next(), Pick::Switch { save: None, load } if load == pslot));
        assert_eq!(w.cur_pid(), parent);
        let r = w.retry();
        assert_eq!(r.ok(), child as u64);
        assert_eq!(w.mem.u32_at(st), 3 << 8);
        assert_eq!(w.r.counts.of(nr::WAIT4), 2, "one block, one retry");
        assert_eq!(
            w.events(),
            vec![
                Event::Block {
                    pid: parent,
                    nr: 7,
                    why: Block::Wait(-1)
                },
                Event::End {
                    pid: child,
                    status: 3 << 8
                },
                Event::Wake {
                    pid: parent,
                    why: Block::Wait(-1)
                },
            ]
        );
        // Reaped: kill and wait4 of it now fail.
        assert_eq!(w.svc(nr::KILL, &[child as u64, 0, 1]).err(), ESRCH);
        assert_eq!(w.svc(nr::WAIT4, &[child as u64, 0, 0, 0]).err(), ECHILD);
    }
    #[cfg(feature = "break-exit-wake")]
    {
        let _ = parent;
        assert_eq!(w.r.parked(pslot), Block::Wait(-1));
        assert_eq!(
            w.r.next(sys!(w)),
            Pick::Deadlock,
            "the lost wake leaves nothing to run"
        );
    }
}

#[test]
fn wnohang_and_bad_status_pointer() {
    let (mut w, _) = W::boot();
    let (r, pp) = w.spawn("/bin/child");
    r.ok();
    let child = w.mem.u32_at(pp) as u64;
    assert_eq!(
        w.svc(nr::WAIT4, &[u64::MAX, 0, 1, 0]).ok(),
        0,
        "WNOHANG, child live"
    );
    // Let the child exit.
    let st = w.mem.put(&[0; 4]);
    w.svc(nr::WAIT4, &[child, st, 0, 0]);
    w.next();
    w.svc(nr::EXIT, &[300]);
    w.next();
    // EFAULT before reaping: the zombie stays for the good call.
    let r = w.svc(nr::WAIT4, &[child, 0xdead_0000, 0, 0]);
    assert_eq!(r.err(), EFAULT);
    assert_eq!(w.procs.zombies(), 1);
    assert_eq!(w.svc(nr::WAIT4, &[child, st, 0, 0]).ok(), child);
    assert_eq!(w.mem.u32_at(st), (300 & 0xff) << 8);
}

#[test]
fn spawn_errors() {
    let (mut w, _) = W::boot();
    let (r, _) = w.spawn("/bin/missing");
    assert_eq!(r.err(), 2);
    let (r, _) = w.spawn("/bin/noexec");
    assert_eq!(r.err(), 13);
    let path = w.mem.cstr("/bin/child");
    assert_eq!(
        w.svc(nr::POSIX_SPAWN, &[0xdead_0000, path, 0, 0, 0]).err(),
        EFAULT
    );
    assert_eq!(
        w.svc(nr::POSIX_SPAWN, &[0, 0xdead_0000, 0, 0, 0]).err(),
        EFAULT
    );
    assert_eq!(w.procs.processes(), 2);
    // NULL pid pointer is allowed.
    assert_eq!(w.svc(nr::POSIX_SPAWN, &[0, path, 0, 0, 0]).ok(), 0);
    assert_eq!(w.procs.processes(), 3);
}

#[test]
fn thread_slots_exhausted_is_eagain_and_leaves_no_process() {
    let (mut w, _) = W::boot();
    for _ in 1..N {
        w.spawn("/bin/child").0.ok();
    }
    let before = w.procs.processes();
    let (r, _) = w.spawn("/bin/child");
    assert_eq!(r.err(), 35);
    assert_eq!(w.procs.processes(), before);
}

// ----- pipes

#[test]
fn pipe_blocks_both_ways_and_keeps_order() {
    let (mut w, parent) = W::boot();
    let r = w.svc(nr::PIPE, &[]);
    assert_eq!((r.ok(), r.f.x(1)), (3, 4));
    let (r, pp) = w.spawn("/bin/child");
    r.ok();
    let child = w.mem.u32_at(pp) as Pid;
    assert_eq!(w.svc(nr::CLOSE, &[4]).ok(), 0);

    let data: Vec<u8> = (0..20000u32).map(|i| (i % 251) as u8).collect();
    let src = w.mem.put(&data);
    let rbuf = w.mem.put(&[0; 1024]);
    let st = w.mem.put(&[0; 4]);
    let mut got = Vec::new();
    // Each program is a list of phases; a call that parked is re-issued when its thread
    // runs again, and its result then belongs to the same phase.
    let (mut pphase, mut cphase) = (0, 0);
    let (mut pblocked, mut cblocked) = (false, false);
    let mut steps = 0;
    loop {
        steps += 1;
        assert!(steps < 1000, "no progress");
        let slot = w.cur();
        let pid = w.cur_pid();
        let (phase, blocked) = if pid == parent {
            (&mut pphase, &mut pblocked)
        } else {
            (&mut cphase, &mut cblocked)
        };
        let r = if *blocked {
            w.retry()
        } else if pid == parent {
            match *phase {
                0 => w.svc(nr::READ, &[3, rbuf, 1024]),
                1 => w.svc(nr::WAIT4, &[child as u64, st, 0, 0]),
                _ => w.svc(nr::EXIT, &[0]),
            }
        } else {
            match *phase {
                0 => w.svc(nr::CLOSE, &[3]),
                1 => w.svc(nr::WRITE, &[4, src, data.len() as u64]),
                _ => w.svc(nr::EXIT, &[5]),
            }
        };
        *blocked = w.r.parked(slot) != Block::None;
        if !*blocked && !matches!(r.out, Some(Outcome::Exit { .. })) {
            let v = r.ok();
            match (pid == parent, *phase) {
                (true, 0) if v > 0 => got.extend(w.mem.get(rbuf, v as usize)),
                (true, 0) => *phase = 1, // EOF: every write end closed
                (true, 1) => {
                    assert_eq!(v, child as u64);
                    *phase = 2;
                }
                (false, 1) => {
                    assert_eq!(v, data.len() as u64, "one write call, all bytes");
                    *phase = 2;
                }
                (false, 0) => *phase = 1,
                other => panic!("{other:?}"),
            }
        }
        match w.next() {
            Pick::Switch { .. } | Pick::Same(_) => {}
            Pick::ProcessExit => break,
            p => panic!("{p:?} at parent phase {pphase}, child phase {cphase}"),
        }
    }
    assert_eq!(got.len(), data.len());
    assert!(got == data, "bytes in order");
    assert_eq!(w.mem.u32_at(st), 5 << 8);
    let ev = w.events();
    assert!(ev.contains(&Event::Wake {
        pid: parent,
        why: Block::Read(0)
    }));
    assert!(ev.contains(&Event::Wake {
        pid: child,
        why: Block::Write(0)
    }));
    assert!(w.r.counts.blocks >= 2);
}

#[test]
fn write_to_pipe_without_reader_kills_caller() {
    let (mut w, _) = W::boot();
    let (r, pp) = w.spawn("/bin/child");
    r.ok();
    let child = w.mem.u32_at(pp) as u64;
    let st = w.mem.put(&[0; 4]);
    w.svc(nr::WAIT4, &[child, st, 0, 0]);
    w.next();
    // In the child: a pipe whose read end it closes, then a write.
    w.svc(nr::PIPE, &[]).ok();
    w.svc(nr::CLOSE, &[3]).ok();
    let b = w.mem.put(b"x");
    let r = w.svc(nr::WRITE, &[4, b, 1]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert!(matches!(w.next(), Pick::Switch { save: None, .. }));
    assert_eq!(w.retry().ok(), child);
    assert_eq!(w.mem.u32_at(st), 13, "SIGPIPE");
}

// ----- kill of another process

#[test]
fn kill_ends_a_parked_process() {
    let (mut w, _) = W::boot();
    w.svc(nr::PIPE, &[]).ok();
    let (r, pp) = w.spawn("/bin/child");
    r.ok();
    let child = w.mem.u32_at(pp) as u64;
    // Run the child until it blocks reading the pipe.
    let st = w.mem.put(&[0; 4]);
    let b = w.mem.put(&[0; 8]);
    w.svc(nr::WAIT4, &[u64::MAX, st, 1, 0]).ok();
    // Parent yields by waiting on a pipe read itself? Use the child's read instead:
    // switch by blocking the parent in wait4, let the child block in read.
    w.svc(nr::WAIT4, &[child, st, 0, 0]);
    w.next();
    w.svc(nr::READ, &[3, b, 8]);
    assert_eq!(w.next(), Pick::Deadlock, "both asleep: nothing runnable");
    // An event from outside (here: F06 kill by pid 1) ends the child; settle wakes
    // both the child (its sleep ended with it) and the parent (child exited).
    w.events();
    let W {
        vfs, procs, loader, ..
    } = &mut w;
    procs.kill(vfs, loader, 1, child as Pid, 9).unwrap();
    w.r.settle(sys!(w));
    let ev = w.events();
    assert!(ev.contains(&Event::End {
        pid: child as Pid,
        status: 9
    }));
    assert!(ev.contains(&Event::Wake {
        pid: child as Pid,
        why: Block::Read(0)
    }));
    assert!(ev.contains(&Event::Wake {
        pid: 2,
        why: Block::Wait(child as Pid)
    }));
    assert!(matches!(w.next(), Pick::Switch { .. }));
    assert_eq!(w.cur_pid(), 2);
    assert_eq!(w.retry().ok(), child);
    assert_eq!(w.mem.u32_at(st), 9, "SIGKILL");
    // The child's thread was unparked too; F03 picks it next and the router ends it
    // instead of returning to a dead process.
    assert_eq!(w.sched.live(), 2);
    assert_eq!(
        w.svc(nr::EXIT, &[0]).out,
        Some(Outcome::Exit { rval: 0, code: 0 })
    );
    assert_eq!(w.next(), Pick::ProcessExit);
    assert_eq!(w.sched.live(), 0);
    assert_eq!(w.events(), vec![Event::End { pid: 2, status: 0 }]);
}

#[test]
fn kill_self_ends_the_thread() {
    let (mut w, _) = W::boot();
    let (r, _) = w.spawn("/bin/child");
    r.ok();
    w.svc(nr::WAIT4, &[u64::MAX, 0, 0, 0]);
    w.next();
    let me = w.cur_pid() as u64;
    let r = w.svc(nr::KILL, &[me, 15, 1]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert!(matches!(w.next(), Pick::Switch { save: None, .. }));
    assert_eq!(w.retry().ok(), me);
}

// ----- exec, groups, proc_info

#[test]
fn execve_replaces_the_frame() {
    let (mut w, pid) = W::boot();
    let path = w.mem.cstr("/bin/other");
    let argv = w.mem.strv(&["other", "a", "b"]);
    let envp = w.mem.strv(&["K=V"]);
    let r = w.svc(nr::EXECVE, &[path, argv, envp]);
    assert_eq!(r.out, Some(Outcome::Resume));
    assert_eq!(r.f.w[ELR_EL1], OTHER);
    assert_eq!(r.f.x(0), 3);
    assert_eq!(r.f.w[SP_EL0], 0x7000_0000 + pid as u64 * 0x1000);
    assert_eq!(w.procs.args(pid).unwrap().arg(2), Some(&b"b"[..]));
    // A failed exec leaves the caller as it was.
    let bad = w.mem.cstr("/bin/noexec");
    let r = w.svc(nr::EXECVE, &[bad, argv, 0]);
    assert_eq!(r.err(), 13);
    assert_eq!(w.procs.args(pid).unwrap().arg(0), Some(&b"other"[..]));
}

#[test]
fn groups_and_sessions_through_k11() {
    let (mut w, pid) = W::boot();
    // Launched under pid 1's session: setsid makes a new one.
    assert_eq!(w.svc(nr::SETSID, &[]).ok(), pid as u64);
    assert_eq!(w.svc(nr::SETSID, &[]).err(), EPERM, "already a leader");
    let (r, pp) = w.spawn("/bin/child");
    r.ok();
    let child = w.mem.u32_at(pp) as u64;
    // The child has exec'd (every spawned child has): EACCES.
    assert_eq!(w.svc(nr::SETPGID, &[child, 0]).err(), 13);
    assert_eq!(w.svc(nr::SETPGID, &[9999, 0]).err(), ESRCH);
}

#[test]
fn proc_info_listpids_and_pidinfo() {
    let (mut w, pid) = W::boot();
    w.spawn("/bin/child").0.ok();
    // NULL buffer: size estimate (nprocs + 20) * 4.
    assert_eq!(w.svc(nr::PROC_INFO, &[1, 1, 0, 0, 0, 0]).ok(), (3 + 20) * 4);
    let buf = w.mem.put(&[0; 256]);
    let n = w.svc(nr::PROC_INFO, &[1, 1, 0, 0, buf, 256]).ok();
    assert_eq!(n, 12);
    let pids: Vec<u32> = (0..3).map(|i| w.mem.u32_at(buf + 4 * i)).collect();
    assert_eq!(pids, vec![3, 2, 1], "newest first");
    // PROC_PIDT_SHORTBSDINFO (13) of the caller: 64 bytes, pbsi_pid at offset 0.
    let n = w.svc(nr::PROC_INFO, &[2, pid as u64, 13, 0, buf, 64]).ok();
    assert_eq!(n, 64);
    assert_eq!(w.mem.u32_at(buf), pid as u32);
    assert_eq!(
        w.svc(nr::PROC_INFO, &[2, pid as u64, 13, 0, 0xdead_0000, 64])
            .err(),
        EFAULT
    );
    assert_eq!(
        w.svc(nr::PROC_INFO, &[2, pid as u64, 13, 0, buf, 8]).err(),
        12
    );
    let r = w.svc(nr::PROC_INFO, &[9, 0, 0, 0, buf, 64]);
    assert_eq!(r.out, Some(Outcome::Unsupported(Unsupported::Bsd(336))));
    assert_eq!(w.r.last_unsupported, Some("proc_info_callnum"));
}

#[test]
fn orphans_go_to_pid_1_and_are_reaped() {
    let (mut w, _) = W::boot();
    w.spawn("/bin/child").0.ok();
    let r = w.svc(nr::EXIT, &[0]);
    assert_eq!(r.out, Some(Outcome::Exit { rval: 0, code: 0 }));
    assert!(matches!(w.next(), Pick::Switch { .. }));
    assert_eq!(w.procs.ppid(w.cur_pid()), Some(1));
    w.svc(nr::EXIT, &[0]);
    assert_eq!(w.next(), Pick::ProcessExit);
    assert_eq!(w.r.reap_orphans(sys!(w)), 2);
    assert_eq!(w.procs.processes(), 1);
    w.check();
}
