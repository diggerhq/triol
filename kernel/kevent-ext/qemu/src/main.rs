//! K04 QEMU guest harness: the dispatch-era kevent engine
//! (`tirol-kevent-ext`) under real EL0 threads issuing Darwin `svc #0x80`
//! calls on one vCPU, with F04's Mach ports (`tirol-mach`) as the
//! EVFILT_MACHPORT source and kernel-started workqueue threads servicing
//! thread requests.
//!
//! Adapted from the F07 harness (kernel/events/qemu). MMU off, EL1 kernel,
//! EL0 threads. The EL1 physical timer (GICv3 INTID 30) drives engine
//! deadlines and a per-case watchdog. Each case is one "process" with a fresh
//! engine, descriptor table, thread table and Mach task; its tasks are EL0
//! **threads of that one process**, not separate processes.
//!
//! Darwin calls (`svc #0x80`, number in x16, arguments x0..x7, carry set and
//! errno in x0 on error): read 3, write 4, close 6, pipe 42 (fds in x0, x1),
//! kqueue 362, kevent64 369, kevent_qos 374, kevent_id 375 (the last three
//! through `tirol_kevent_ext::calls`). Anything else gives ENOSYS (kevent 363
//! and poll 230 are the F07 harness's subject, not this one's).
//! Harness-only calls (`svc #0`, not Darwin; see [`harness`]) spawn, join,
//! exit a thread, exit the process, print a line, register and wait for
//! workqueue threads, and allocate, send to, receive from and destroy Mach
//! ports (F04's IPC, driven directly: there is no `mach_msg` trap here).
//!
//! Blocking: a K04 `Sys::Block(p)` parks the thread in F03's scheduler; the
//! engine's `Wake::Wait(id)` unparks it; when it runs again the harness calls
//! `calls::resume` (which may block again: a rewait). `Wake::Thread(t)` is a
//! thread request: before the next pick the kernel calls `Engine::service`
//! for `t` and, if that returns events, spawns a detached EL0 workqueue
//! thread at the entry point the process registered, with the events (in
//! `kevent_qos_s` form) on top of its stack. With every thread blocked the
//! harness idles in `wfi` until the engine's next deadline, then calls
//! `Engine::advance`; with no deadline nothing can ever wake a thread, and
//! the case fails at once with `timeout`.
//!
//! Output: `K04Q` lines; `K04Q STAT` lines carry timing-dependent numbers and
//! are not compared. Unsupported entry points the engine reports are printed
//! as `T0 UNSUPPORTED <case> <what>`. Limits: no MMU, so EL0 can touch
//! kernel memory and the kernel reads user buffers by address (range-checked
//! against RAM only).
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use tirol_kevent_ext::abi::{errno::*, Kev, KEVENT_QOS_SIZE};
use tirol_kevent_ext::calls::{self, Pending as KPending, Sys, UserMem};
use tirol_kevent_ext::engine::{Engine, Ports, Rcv, Target, Wake};
use tirol_mach::{msg, Ipc, MsgErr, TaskId};
use tirol_traps::TrapFrame;

mod threads;
mod user;

use threads::{Key, Pick, Threads, NT};
use tirol_events::fdlayer::{self, FdLayer};
use tirol_vfs::Vfs;

global_asm!(include_str!("../stubs/vectors.S"));

global_asm!(
    ".section .text.start, \"ax\"",
    ".global _start",
    "_start:",
    "    msr daifset, #0xf",
    "    ldr x0, =__stack_top",
    "    mov sp, x0",
    "    ldr x0, =__bss_start",
    "    ldr x1, =__bss_end",
    "1:  cmp x0, x1",
    "    b.hs 2f",
    "    stp xzr, xzr, [x0], #16",
    "    b 1b",
    "2:  b kmain",
    ".ltorg",
);

unsafe extern "C" {
    static k04_vectors: u8;
    fn k04_launch(frame: *const TrapFrame) -> !;
}

// ---- console ---------------------------------------------------------------

const UART: usize = 0x0900_0000;
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011 data/flag registers; MMU off, device
            // memory, used only by the kernel with interrupts masked.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}
macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}
macro_rules! outp {
    ($($t:tt)*) => {{ let _ = write!(Console, $($t)*); }};
}

fn halt() -> ! {
    loop {
        // SAFETY: park the CPU with interrupts masked.
        unsafe { asm!("msr daifset, #0xf", "wfe") };
    }
}

// ---- GICv3, counter and timer ------------------------------------------------

const GICD: usize = 0x0800_0000;
const GICR: usize = 0x080A_0000;
const GICR_SGI: usize = GICR + 0x1_0000;
const TIMER_INTID: u32 = 30;

fn mmio_w(a: usize, v: u32) {
    // SAFETY: GIC registers of QEMU virt, device memory with the MMU off.
    unsafe { write_volatile(a as *mut u32, v) }
}
fn mmio_r(a: usize) -> u32 {
    // SAFETY: as above.
    unsafe { read_volatile(a as *const u32) }
}

/// Same GICv3 bring-up as the F03 and F07 harnesses.
fn gic_init() {
    mmio_w(GICD, (1 << 4) | (1 << 1) | 1); // ARE, EnableGrp1, EnableGrp0
    let waker = GICR + 0x14;
    mmio_w(waker, mmio_r(waker) & !(1 << 1));
    while mmio_r(waker) & (1 << 2) != 0 {}
    mmio_w(GICR_SGI + 0x80, mmio_r(GICR_SGI + 0x80) | 1 << TIMER_INTID); // group 1
    let prio = GICR_SGI + 0x400 + TIMER_INTID as usize;
    // SAFETY: byte-wide GICR_IPRIORITYR entry of INTID 30.
    unsafe { write_volatile(prio as *mut u8, 0x80) };
    // ISENABLER0
    mmio_w(GICR_SGI + 0x100, 1 << TIMER_INTID);
    // SAFETY: ICC_SRE_EL1, ICC_PMR_EL1, ICC_IGRPEN1_EL1 at EL1; CNTKCTL_EL1
    // lets EL0 read CNTPCT/CNTVCT/CNTFRQ (EL0PCTEN, EL0VCTEN).
    unsafe {
        asm!(
            "mrs {t}, S3_0_C12_C12_5", "orr {t}, {t}, #1", "msr S3_0_C12_C12_5, {t}", "isb",
            "mov {t}, #0xff", "msr S3_0_C4_C6_0, {t}",
            "mov {t}, #1", "msr S3_0_C12_C12_7, {t}",
            "mov {t}, #3", "msr cntkctl_el1, {t}", "isb",
            t = out(reg) _, options(nostack)
        );
    }
}

fn counter() -> u64 {
    let v: u64;
    // SAFETY: reads the physical count (isb orders it after earlier code).
    unsafe { asm!("isb", "mrs {}, cntpct_el0", out(reg) v, options(nostack)) };
    v
}

fn freq() -> u64 {
    let v: u64;
    // SAFETY: reads the counter frequency register.
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) v, options(nostack)) };
    v.max(1)
}

fn ticks_to_ns(t: u64) -> u64 {
    (t as u128 * 1_000_000_000 / freq() as u128) as u64
}

/// Rounded up, so `ticks_to_ns(ns_to_ticks(d)) >= d`: a timer that fires at
/// these ticks always finds the engine deadline passed.
fn ns_to_ticks(ns: u64) -> u64 {
    let t = (ns as u128 * freq() as u128).div_ceil(1_000_000_000);
    t.min(u64::MAX as u128) as u64
}

/// The engine's clock: ns of the physical counter. Mach time (the guest's
/// `mach_absolute_time`, see user.rs) is this clock in the 125/3 timebase.
fn now_ns() -> u64 {
    ticks_to_ns(counter())
}

fn timer_at(cval: u64) {
    // SAFETY: EL1 physical timer compare value and control (enable, unmasked).
    unsafe {
        asm!("msr cntp_cval_el0, {}", "mov {t}, #1", "msr cntp_ctl_el0, {t}", "isb",
             in(reg) cval, t = out(reg) _, options(nostack));
    }
}

fn timer_off() {
    // SAFETY: EL1 physical timer control: disabled.
    unsafe { asm!("msr cntp_ctl_el0, xzr", "isb", options(nostack)) };
}

fn wfi() {
    // SAFETY: wait for interrupt at EL1 with IRQs masked (we are inside the
    // trap handler): a pending timer IRQ ends the wait without being taken.
    unsafe { asm!("dsb sy", "wfi", options(nostack)) };
}

// ---- user memory -------------------------------------------------------------

/// QEMU virt RAM as run.py configures it (-m 128M).
const RAM_LO: u64 = 0x4000_0000;
const RAM_HI: u64 = 0x4800_0000;

fn user_range(ptr: u64, len: usize) -> Result<(), i32> {
    match ptr.checked_add(len as u64) {
        Some(end) if ptr >= RAM_LO && end <= RAM_HI => Ok(()),
        _ => Err(EFAULT),
    }
}

fn copy_in(ptr: u64, out: &mut [u8]) -> Result<(), i32> {
    user_range(ptr, out.len())?;
    for (i, b) in out.iter_mut().enumerate() {
        // SAFETY: range-checked RAM address, MMU off; byte reads never fault
        // on alignment.
        *b = unsafe { read_volatile((ptr + i as u64) as *const u8) };
    }
    Ok(())
}

fn copy_out(ptr: u64, data: &[u8]) -> Result<(), i32> {
    user_range(ptr, data.len())?;
    for (i, &b) in data.iter().enumerate() {
        // SAFETY: as in `copy_in`.
        unsafe { write_volatile((ptr + i as u64) as *mut u8, b) };
    }
    Ok(())
}

/// The calling process's memory as K04's call layer sees it.
struct GuestMem;
impl UserMem for GuestMem {
    fn read(&self, va: u64, buf: &mut [u8]) -> bool {
        copy_in(va, buf).is_ok()
    }
    fn write(&mut self, va: u64, buf: &[u8]) -> bool {
        copy_out(va, buf).is_ok()
    }
}

/// F04's IPC for the case's task, as the engine sees it. A direct receive
/// (EVFILT_MACHPORT with MACH_RCV_MSG) writes the message straight into the
/// user buffer.
struct GuestPorts<'a> {
    ipc: &'a mut Ipc,
    task: TaskId,
}
impl Ports for GuestPorts<'_> {
    fn queued(&self, name: u32) -> Option<usize> {
        self.ipc.queued(self.task, name)
    }
    fn receive(&mut self, name: u32, buf: u64, size: u64, _large: bool) -> Rcv {
        // F04 has no MACH_RCV_LARGE (a too-large message is destroyed); no
        // case sets it.
        let mut n = 0u64;
        let r = self.ipc.receive(
            self.task,
            name,
            size.min(u64::from(u32::MAX)) as u32,
            &mut |b| {
                n = b.len() as u64;
                copy_out(buf, b).is_ok()
            },
        );
        match r {
            Ok(()) => Rcv { kr: 0, size: n },
            Err(MsgErr::Ret(kr)) => Rcv { kr, size: 0 },
            Err(MsgErr::Wait(_)) => Rcv {
                kr: MACH_RCV_TIMED_OUT,
                size: 0,
            },
            Err(MsgErr::Unsupported(_)) => Rcv {
                kr: MACH_RCV_INVALID_DATA,
                size: 0,
            },
        }
    }
}

/// `mach_msg` return codes the harness port calls give (Darwin values).
const MACH_SEND_TIMED_OUT: u32 = 0x1000_0004;
const MACH_RCV_TIMED_OUT: u32 = 0x1000_4003;
const MACH_RCV_INVALID_NAME: u32 = 0x1000_4002;
const MACH_RCV_INVALID_DATA: u32 = 0x1000_4008;
const MACH_SEND_INVALID_DATA: u32 = 0x1000_0002;

// ---- kernel state ------------------------------------------------------------

/// 8 kqueues (descriptor kqueues, the workq kqueue and workloops together),
/// 16 knotes, 4 concurrent waits; Mach timebase 125/3 (as Apple silicon).
type Eng = Engine<8, 16, 4>;
/// Descriptors 0-15 of one process over F01's filesystem.
type Layer = FdLayer<&'static mut Vfs>;
const FD_MAX: i32 = 15;

/// F01's filesystem. Reused by every case: a case's files stay, its
/// descriptors do not.
static mut VFS: Vfs = Vfs::new();
const STACK: usize = 16 * 1024;
const WATCHDOG_MS: u64 = 3000;
/// Most events one workqueue thread is started with.
const WQ_EVENTS: usize = 8;
const REQS: usize = 8;

#[repr(C, align(16))]
struct Stacks([[u8; STACK]; NT]);
static mut STACKS: Stacks = Stacks([[0; STACK]; NT]);

fn stack_top(t: usize) -> u64 {
    // SAFETY: address arithmetic inside the static stack pool only.
    unsafe { addr_of!(STACKS.0[t]) as u64 + STACK as u64 }
}

#[derive(Clone, Copy, Debug)]
enum Pending {
    None,
    /// A blocked kevent64 / kevent_qos.
    Kext(KPending),
    Join,
    /// `wq_wait(n)`: until n workqueue threads have exited.
    WqWait(u64),
}

#[derive(Clone, Copy, Default)]
struct CaseStats {
    wfi: u64,
    idle: u64,
    irqs: u64,
    blocks: u64,
    resumes: u64,
    wq_spawned: u64,
    wq_empty: u64,
    wq_enoent: u64,
    unsupported: u64,
}

/// Thread requests not yet serviced, oldest first, at most one per target.
struct Reqs {
    q: [Option<Target>; REQS],
    overflow: bool,
}

impl Reqs {
    const fn new() -> Self {
        Self {
            q: [None; REQS],
            overflow: false,
        }
    }
    fn push(&mut self, t: Target) {
        if self.q.contains(&Some(t)) {
            return;
        }
        match self.q.iter_mut().find(|s| s.is_none()) {
            Some(s) => *s = Some(t),
            None => self.overflow = true,
        }
    }
    fn len(&self) -> usize {
        self.q.iter().flatten().count()
    }
    fn remove(&mut self, i: usize) {
        for j in i..REQS - 1 {
            self.q[j] = self.q[j + 1];
        }
        self.q[REQS - 1] = None;
    }
}

struct Kernel {
    eng: Eng,
    /// F01 descriptors (set at the first case, renewed per case).
    files: Option<Layer>,
    ipc: Ipc,
    task: Option<TaskId>,
    /// Live ports before the case's task was created.
    ports_base: usize,
    sched: Threads,
    pending: [Pending; NT],
    reqs: Reqs,
    /// Registered workqueue thread entry point (0: none).
    wq_entry: u64,
    /// Which target each live workqueue thread services.
    wq_thread: [Option<Target>; NT],
    wq_done: u64,
    wq_fail: u64,
    st: CaseStats,
    case: usize,
    start: u64,
    watchdog: u64,
    last_advance: u64,
    failed: usize,
}

static mut K: Kernel = Kernel {
    eng: Engine::new(125, 3),
    files: None,
    ipc: Ipc::new(),
    task: None,
    ports_base: 0,
    sched: Threads::new(),
    pending: [Pending::None; NT],
    reqs: Reqs::new(),
    wq_entry: 0,
    wq_thread: [None; NT],
    wq_done: 0,
    wq_fail: 0,
    st: CaseStats {
        wfi: 0,
        idle: 0,
        irqs: 0,
        blocks: 0,
        resumes: 0,
        wq_spawned: 0,
        wq_empty: 0,
        wq_enoent: 0,
        unsupported: 0,
    },
    case: 0,
    start: 0,
    watchdog: 0,
    last_advance: 0,
    failed: 0,
};

fn k() -> &'static mut Kernel {
    // SAFETY: used only from kmain and the trap handler, which run with
    // interrupts masked on one vCPU, and each entry takes this reference once:
    // there is never a second live reference.
    unsafe { &mut *addr_of_mut!(K) }
}

/// The engine's wake callback: unpark the thread blocked on a wait, queue a
/// thread request.
fn sink<'a>(sched: &'a mut Threads, reqs: &'a mut Reqs) -> impl FnMut(Wake) + 'a {
    move |w| match w {
        Wake::Wait(id) => {
            sched.wake(Key::Eng(id));
        }
        Wake::Thread(t) => reqs.push(t),
    }
}

fn set_ok(f: &mut TrapFrame, x0: u64, x1: Option<u64>) {
    f.x[0] = x0;
    if let Some(v) = x1 {
        f.x[1] = v;
    }
    f.spsr_el1 &= !(1 << 29);
}

fn set_err(f: &mut TrapFrame, e: i32) {
    f.x[0] = e as u64;
    f.spsr_el1 |= 1 << 29;
}

enum Ret {
    Ok(u64, Option<u64>),
    Err(i32),
    Blocked,
    /// Not blocked after all: finish the pending wait now.
    Resume,
}

impl From<Result<u64, i32>> for Ret {
    fn from(r: Result<u64, i32>) -> Self {
        match r {
            Ok(v) => Ret::Ok(v, None),
            Err(e) => Ret::Err(e),
        }
    }
}

/// Harness-only calls (`svc #0`, selector in x16, arguments x0..x3, result
/// in x0 (and x1)). Not Darwin.
pub mod harness {
    /// spawn(pc, arg) -> tid (x0), or u64::MAX when the table is full.
    pub const SPAWN: u64 = 1;
    /// join(tid) -> the thread's exit value; blocks until it exits.
    pub const JOIN: u64 = 2;
    /// exit(value): end the calling thread.
    pub const EXIT: u64 = 3;
    /// exit_process(code): end the case; 0 means the case's checks passed.
    pub const EXIT_PROCESS: u64 = 4;
    /// print(ptr, len, stat): one line `K04Q <text>` (`K04Q STAT <text>`
    /// when stat != 0).
    pub const PRINT: u64 = 5;
    /// wq_register(pc): entry point of the process's workqueue threads,
    /// called as `pc(kind, id, events, n)`: kind 1 workq, 2 workloop (id is
    /// the workloop id); `events` points at `n` `kevent_qos_s` on the
    /// thread's stack. A workqueue thread ends with exit(0) (nonzero counts
    /// as a failure). Stands in for `workq_open`/`bsdthread_register`.
    pub const WQ_REGISTER: u64 = 6;
    /// wq_wait(n) -> workqueue threads exited so far; blocks until that is
    /// at least n.
    pub const WQ_WAIT: u64 = 7;
    /// port_alloc() -> name of a new receive right, or u64::MAX.
    pub const PORT_ALLOC: u64 = 8;
    /// port_send(name, id, ptr, len) -> mach_msg return code: queue a simple
    /// message (MAKE_SEND to `name`, msgh_id `id`, `len` inline bytes).
    /// Never blocks (a full queue gives MACH_SEND_TIMED_OUT).
    pub const PORT_SEND: u64 = 9;
    /// port_recv(name, buf, size) -> x0 return code, x1 received size.
    /// Never blocks (an empty queue gives MACH_RCV_TIMED_OUT).
    pub const PORT_RECV: u64 = 10;
    /// port_destroy(name) -> kern_return: drop the receive right.
    pub const PORT_DESTROY: u64 = 11;
}

enum End {
    Exit(u64),
    Fail(&'static str),
}

impl Kernel {
    fn fs(&mut self) -> &mut Layer {
        self.files.as_mut().unwrap()
    }

    /// Print every unsupported entry point the engine recorded.
    fn drain_unsupported(&mut self) {
        let name = user::CASES[self.case].name;
        let mut n = 0;
        self.eng.take_unsupported(&mut |u| {
            n += 1;
            out!("T0 UNSUPPORTED {name} {u}");
        });
        self.st.unsupported += n;
    }

    fn wake_fd_changed(&mut self, fd: i32) {
        let Kernel {
            eng,
            files,
            sched,
            reqs,
            ..
        } = self;
        eng.fd_changed(files.as_ref().unwrap(), fd, &mut sink(sched, reqs));
    }

    fn advance(&mut self) {
        let now = now_ns();
        self.last_advance = now;
        let Kernel {
            eng, sched, reqs, ..
        } = self;
        eng.advance(now, &mut sink(sched, reqs));
    }

    fn close_fd(&mut self, fd: i32) -> Result<u64, i32> {
        let c = self.fs().close(fd)?;
        let Kernel {
            eng, sched, reqs, ..
        } = self;
        eng.fd_closed(fd, &mut sink(sched, reqs));
        for p in c.iter() {
            self.wake_fd_changed(p);
        }
        Ok(0)
    }

    fn block_on(&mut self, t: usize, p: KPending) -> Ret {
        self.pending[t] = Pending::Kext(p);
        self.st.blocks += 1;
        if self.sched.block_wait(t, Key::Eng(p.id)) {
            Ret::Blocked
        } else {
            // A park permit: the thread keeps running and resumes the wait.
            Ret::Resume
        }
    }

    /// kevent64 / kevent_qos / kevent_id through K04's call layer.
    fn sys_k04(&mut self, t: usize, nr: u64, a: [u64; 8]) -> Ret {
        let now = now_ns();
        let Kernel {
            eng,
            files,
            ipc,
            task,
            sched,
            reqs,
            ..
        } = self;
        let mut ports = GuestPorts {
            ipc,
            task: task.unwrap(),
        };
        let r = calls::syscall(
            eng,
            files.as_ref().unwrap(),
            &mut ports,
            &mut GuestMem,
            nr,
            a,
            now,
            &mut sink(sched, reqs),
        );
        self.drain_unsupported();
        match r {
            None => Ret::Err(ENOSYS),
            Some(Sys::Ret(r)) => r.into(),
            Some(Sys::Block(p)) => self.block_on(t, p),
        }
    }

    fn sys_read(&mut self, a: [u64; 8]) -> Result<u64, i32> {
        let mut buf = [0u8; fdlayer::PIPE_CAP];
        let m = (a[2] as usize).min(buf.len());
        user_range(a[1], m)?;
        let (n, changed) = self.fs().read(a[0] as i32, &mut buf[..m])?;
        copy_out(a[1], &buf[..n])?;
        for p in changed.iter() {
            self.wake_fd_changed(p);
        }
        Ok(n as u64)
    }

    fn sys_write(&mut self, a: [u64; 8]) -> Result<u64, i32> {
        let mut buf = [0u8; fdlayer::PIPE_CAP];
        let m = (a[2] as usize).min(buf.len());
        copy_in(a[1], &mut buf[..m])?;
        let (n, changed) = self.fs().write(a[0] as i32, &buf[..m])?;
        for p in changed.iter() {
            self.wake_fd_changed(p);
        }
        Ok(n as u64)
    }

    fn sys_kqueue(&mut self) -> Result<u64, i32> {
        let fd = self.fs().kqueue()?;
        if let Err(e) = self.eng.kqueue(fd) {
            let _ = self.fs().close(fd);
            return Err(e);
        }
        Ok(fd as u64)
    }

    /// Darwin BSD call of thread `t`.
    fn darwin(&mut self, t: usize) {
        let f = self.sched.ctx(t);
        let mut a = [0u64; 8];
        a.copy_from_slice(&f.x[..8]);
        let nr = f.x[16];
        let r = match nr {
            3 => self.sys_read(a).into(),
            4 => self.sys_write(a).into(),
            6 => self.close_fd(a[0] as i32).into(),
            42 => match self.fs().pipe() {
                Ok((r, w)) => Ret::Ok(r as u64, Some(w as u64)),
                Err(e) => Ret::Err(e),
            },
            tirol_events::abi::SYS_KQUEUE => self.sys_kqueue().into(),
            n if calls::is_kevent_ext(n) => self.sys_k04(t, n, a),
            // kevent, poll, select, workq_open, workq_kernreturn and anything
            // else: not provided here.
            _ => Ret::Err(ENOSYS),
        };
        let f = self.sched.ctx_mut(t);
        match r {
            Ret::Ok(v, x1) => set_ok(f, v, x1),
            Ret::Err(e) => set_err(f, e),
            Ret::Blocked => {}
            Ret::Resume => {
                let _ = self.finish_pending(t);
            }
        }
    }

    fn port_send(&mut self, name: u64, id: u64, ptr: u64, len: u64) -> u64 {
        let mut data = [0u8; msg::MAX_INLINE];
        let n = len as usize;
        if n > data.len() || copy_in(ptr, &mut data[..n]).is_err() {
            return u64::from(MACH_SEND_INVALID_DATA);
        }
        let mut buf = [0u8; msg::MAX_SEND];
        let sz = msg::encode_send(
            &mut buf,
            (name as u32, tirol_mach::abi::MAKE_SEND),
            (0, 0),
            id as i32,
            None::<&[msg::Desc]>,
            &data[..n],
        );
        let m = match msg::parse_send(&buf[..sz]) {
            Ok(m) => m,
            Err(MsgErr::Ret(kr)) => return u64::from(kr),
            Err(_) => return u64::from(MACH_SEND_INVALID_DATA),
        };
        let task = self.task.unwrap();
        let kr = match self.ipc.send(task, &m) {
            Ok(()) => 0,
            Err(MsgErr::Ret(kr)) => kr,
            Err(MsgErr::Wait(_)) => MACH_SEND_TIMED_OUT,
            Err(MsgErr::Unsupported(_)) => MACH_SEND_INVALID_DATA,
        };
        if kr == 0 {
            let Kernel {
                eng,
                ipc,
                sched,
                reqs,
                ..
            } = self;
            let ports = GuestPorts { ipc, task };
            eng.port_changed(&ports, name as u32, &mut sink(sched, reqs));
        }
        u64::from(kr)
    }

    fn port_recv(&mut self, name: u64, buf: u64, size: u64) -> (u64, u64) {
        let task = self.task.unwrap();
        let mut ports = GuestPorts {
            ipc: &mut self.ipc,
            task,
        };
        match ports.queued(name as u32) {
            None => return (u64::from(MACH_RCV_INVALID_NAME), 0),
            Some(0) => return (u64::from(MACH_RCV_TIMED_OUT), 0),
            Some(_) => {}
        }
        let r = ports.receive(name as u32, buf, size, false);
        (u64::from(r.kr), r.size)
    }

    fn port_destroy(&mut self, name: u64) -> u64 {
        let task = self.task.unwrap();
        let kr = self
            .ipc
            .mod_refs(task, name as u32, tirol_mach::abi::RIGHT_RECEIVE, -1);
        if kr == 0 {
            let Kernel {
                eng, sched, reqs, ..
            } = self;
            eng.port_gone(name as u32, &mut sink(sched, reqs));
        }
        u64::from(kr)
    }

    /// Harness call of thread `t`. Some(end) ends the case.
    fn harness(&mut self, t: usize) -> Option<End> {
        let f = self.sched.ctx(t);
        let (a0, a1, a2, a3) = (f.x[0], f.x[1], f.x[2], f.x[3]);
        match f.x[16] {
            harness::SPAWN => {
                let v = match self.spawn_thread(a0, a1) {
                    Some((_, raw)) => raw,
                    None => u64::MAX,
                };
                set_ok(self.sched.ctx_mut(t), v, None);
            }
            harness::JOIN => match self.sched.join(a0) {
                Ok(Some(v)) => set_ok(self.sched.ctx_mut(t), v, None),
                Ok(None) => self.pending[t] = Pending::Join,
                Err(()) => set_ok(self.sched.ctx_mut(t), u64::MAX, None),
            },
            harness::EXIT => {
                if self.wq_thread[t].take().is_some() {
                    self.wq_done += 1;
                    if a0 != 0 {
                        self.wq_fail += 1;
                    }
                    self.sched.exit(a0);
                    self.sched.wake(Key::Wq);
                } else {
                    self.sched.exit(a0);
                }
            }
            harness::EXIT_PROCESS => return Some(End::Exit(a0)),
            harness::PRINT => {
                let mut b = [0u8; 160];
                let n = (a1 as usize).min(b.len());
                if copy_in(a0, &mut b[..n]).is_err() {
                    return Some(End::Fail("fault=print"));
                }
                let s = core::str::from_utf8(&b[..n]).unwrap_or("<non-utf8>");
                if a2 != 0 {
                    out!("K04Q STAT {s}");
                } else {
                    out!("K04Q {s}");
                }
            }
            harness::WQ_REGISTER => {
                self.wq_entry = a0;
                set_ok(self.sched.ctx_mut(t), 0, None);
            }
            harness::WQ_WAIT => {
                if self.wq_done >= a0 {
                    set_ok(self.sched.ctx_mut(t), self.wq_done, None);
                } else {
                    self.pending[t] = Pending::WqWait(a0);
                    self.st.blocks += 1;
                    if !self.sched.block_wait(t, Key::Wq) {
                        let _ = self.finish_pending(t);
                    }
                }
            }
            harness::PORT_ALLOC => {
                let v = self
                    .ipc
                    .alloc_receive(self.task.unwrap())
                    .map_or(u64::MAX, u64::from);
                set_ok(self.sched.ctx_mut(t), v, None);
            }
            harness::PORT_SEND => {
                let v = self.port_send(a0, a1, a2, a3);
                set_ok(self.sched.ctx_mut(t), v, None);
            }
            harness::PORT_RECV => {
                let (kr, n) = self.port_recv(a0, a1, a2);
                set_ok(self.sched.ctx_mut(t), kr, Some(n));
            }
            harness::PORT_DESTROY => {
                let v = self.port_destroy(a0);
                set_ok(self.sched.ctx_mut(t), v, None);
            }
            _ => return Some(End::Fail("fault=unknown_harness_call")),
        }
        None
    }

    /// Thread `t` was picked. Finish what it blocked in; false if it blocked
    /// again.
    fn finish_pending(&mut self, t: usize) -> bool {
        match self.pending[t] {
            Pending::None => true,
            Pending::Join => {
                let v = self.sched.joined(t);
                set_ok(self.sched.ctx_mut(t), v, None);
                self.pending[t] = Pending::None;
                true
            }
            Pending::WqWait(n) => {
                if self.wq_done < n {
                    // Woken by an earlier servicer exit: wait again (a
                    // consumed permit means check once more).
                    if self.sched.block_wait(t, Key::Wq) {
                        return false;
                    }
                    return self.finish_pending(t);
                }
                self.pending[t] = Pending::None;
                let v = self.wq_done;
                set_ok(self.sched.ctx_mut(t), v, None);
                true
            }
            Pending::Kext(p) => {
                self.st.resumes += 1;
                let now = now_ns();
                let Kernel {
                    eng,
                    files,
                    ipc,
                    task,
                    ..
                } = self;
                let mut ports = GuestPorts {
                    ipc,
                    task: task.unwrap(),
                };
                let r = calls::resume(
                    eng,
                    files.as_ref().unwrap(),
                    &mut ports,
                    &mut GuestMem,
                    p,
                    now,
                );
                self.drain_unsupported();
                match r {
                    Sys::Ret(r) => {
                        self.pending[t] = Pending::None;
                        let f = self.sched.ctx_mut(t);
                        match r {
                            Ok(v) => set_ok(f, v, None),
                            Err(e) => set_err(f, e),
                        }
                        true
                    }
                    Sys::Block(p) => {
                        self.pending[t] = Pending::Kext(p);
                        if self.sched.block_wait(t, Key::Eng(p.id)) {
                            false
                        } else {
                            self.finish_pending(t)
                        }
                    }
                }
            }
        }
    }

    /// Every live thread is blocked: sleep until the engine's next deadline.
    fn idle(&mut self) -> Result<(), &'static str> {
        self.st.idle += 1;
        let Some(nd) = self.eng.next_deadline(self.last_advance) else {
            // Nothing can ever wake a thread.
            return Err("timeout");
        };
        let target = ns_to_ticks(nd);
        loop {
            let now = counter();
            if now >= self.watchdog {
                return Err("timeout");
            }
            if now >= target {
                break;
            }
            timer_at(target.min(self.watchdog));
            self.st.wfi += 1;
            wfi();
        }
        self.advance();
        Ok(())
    }

    /// Timer for the next engine deadline after the last advance, or the
    /// watchdog.
    fn program_timer(&self) {
        let mut cval = self.watchdog;
        if let Some(nd) = self.eng.next_deadline(self.last_advance) {
            cval = cval.min(ns_to_ticks(nd));
        }
        timer_at(cval);
    }

    fn irq(&mut self) -> Option<End> {
        let intid: u64;
        // SAFETY: ICC_IAR1_EL1 acknowledge.
        unsafe { asm!("mrs {}, S3_0_C12_C12_0", out(reg) intid, options(nostack)) };
        if intid == 1023 {
            return None;
        }
        let mut end = None;
        if intid == u64::from(TIMER_INTID) {
            self.st.irqs += 1;
            if counter() >= self.watchdog {
                end = Some(End::Fail("timeout"));
            } else {
                self.advance();
            }
            timer_off();
        }
        // SAFETY: ICC_EOIR1_EL1 end of interrupt.
        unsafe { asm!("msr S3_0_C12_C12_1, {}", in(reg) intid, options(nostack)) };
        end
    }

    /// Run thread requests: service each target and start a workqueue thread
    /// with its events. A workloop is serviced by one thread at a time; its
    /// request waits while that thread runs. A request also waits for a
    /// free thread slot and for the process to register an entry point.
    fn run_requests(&mut self) {
        let mut i = 0;
        while i < REQS {
            let Some(t) = self.reqs.q[i] else { break };
            let busy = matches!(t, Target::Workloop(_)) && self.wq_thread.contains(&Some(t));
            if busy || self.wq_entry == 0 || !self.sched.has_free() {
                i += 1;
                continue;
            }
            self.reqs.remove(i);
            let mut evs = [Kev::default(); WQ_EVENTS];
            let Kernel {
                eng,
                files,
                ipc,
                task,
                sched,
                reqs,
                ..
            } = self;
            let mut ports = GuestPorts {
                ipc,
                task: task.unwrap(),
            };
            let r = eng.service(
                files.as_ref().unwrap(),
                &mut ports,
                t,
                &mut evs,
                &mut sink(sched, reqs),
            );
            self.drain_unsupported();
            match r {
                Ok(0) => self.st.wq_empty += 1,
                Ok(n) => self.spawn_wq(t, &evs[..n]),
                Err(_) => self.st.wq_enoent += 1,
            }
            // A service may post new requests (events left over); rescan.
            i = 0;
        }
    }

    /// A detached workqueue thread for `t` with `evs` on top of its stack.
    fn spawn_wq(&mut self, t: Target, evs: &[Kev]) {
        let (kind, id) = match t {
            Target::Workq => (1, 0),
            Target::Workloop(id) => (2, id),
            Target::Fd(_) => (0, 0),
        };
        let Some((n, raw)) = self.sched.spawn(TrapFrame::new_user(self.wq_entry, 0), 0) else {
            return;
        };
        self.sched.detach(raw);
        self.pending[n] = Pending::None;
        self.wq_thread[n] = Some(t);
        self.st.wq_spawned += 1;
        let base = (stack_top(n) - (evs.len() * KEVENT_QOS_SIZE) as u64) & !15;
        for (i, e) in evs.iter().enumerate() {
            let _ = copy_out(base + (i * KEVENT_QOS_SIZE) as u64, &e.encode_qos());
        }
        let c = self.sched.ctx_mut(n);
        c.sp_el0 = base;
        c.x[0] = kind;
        c.x[1] = id;
        c.x[2] = base;
        c.x[3] = evs.len() as u64;
    }

    /// Run the next thread (or idle, or end the case) and load it into `f`.
    fn schedule(&mut self, f: &mut TrapFrame) {
        loop {
            self.run_requests();
            match self.sched.pick() {
                Pick::Run(t) => {
                    if self.finish_pending(t) {
                        *f = self.sched.ctx(t);
                        self.program_timer();
                        return;
                    }
                }
                Pick::AllBlocked => {
                    if let Err(r) = self.idle() {
                        self.end_case(End::Fail(r));
                    }
                }
                Pick::AllExited(code) => {
                    self.end_case(End::Exit(code));
                }
            }
        }
    }

    /// A new EL0 thread at `pc` with `arg` in x0, on its slot's stack.
    fn spawn_thread(&mut self, pc: u64, arg: u64) -> Option<(usize, u64)> {
        // The slot is chosen by F03; the stack follows the slot.
        let (n, raw) = self.sched.spawn(TrapFrame::new_user(pc, 0), 0)?;
        let c = self.sched.ctx_mut(n);
        c.sp_el0 = stack_top(n);
        c.x[0] = arg;
        self.pending[n] = Pending::None;
        self.wq_thread[n] = None;
        Some((n, raw))
    }

    fn start_case(&mut self, i: usize) {
        if i >= user::CASES.len() {
            timer_off();
            out!("K04Q {}", if self.failed == 0 { "PASS" } else { "FAIL" });
            halt();
        }
        self.eng.reset();
        // A new process on the same F01 filesystem.
        let vfs = match self.files.take() {
            Some(l) => l.into_vfs(),
            // SAFETY: the only reference to VFS ever made; taken once, at the
            // first case, on the single core, and kept in `files` after.
            None => unsafe { &mut *addr_of_mut!(VFS) },
        };
        self.files = Some(FdLayer::new(vfs, FD_MAX));
        self.ports_base = self.ipc.live_ports();
        self.task = self.ipc.create_task();
        if self.task.is_none() {
            out!("K04Q PANIC no Mach task");
            halt();
        }
        self.sched.reset();
        self.pending = [Pending::None; NT];
        self.reqs = Reqs::new();
        self.wq_entry = 0;
        self.wq_thread = [None; NT];
        self.wq_done = 0;
        self.wq_fail = 0;
        self.st = CaseStats::default();
        self.case = i;
        self.start = counter();
        self.watchdog = self.start + ns_to_ticks(WATCHDOG_MS * 1_000_000);
        self.last_advance = 0;
        let c = &user::CASES[i];
        out!("K04Q START {}", c.name);
        if self.spawn_thread(c.main as usize as u64, 0).is_none() {
            halt();
        }
    }

    /// What the process left behind at a clean exit, before teardown. Every
    /// case removes its knotes, closes its descriptors and destroys its ports.
    fn leaks(&mut self, w: &mut dyn FnMut(fmt::Arguments<'_>)) {
        let fds = (3..=FD_MAX).filter(|&f| self.fs().is_open(f)).count();
        if fds != 0 {
            w(format_args!(" fds_open={fds}"));
        }
        let wq = usize::from(self.eng.exists(Target::Workq));
        let kqs = self.eng.live_kqueues() - wq;
        if kqs != 0 {
            w(format_args!(" kqueues={kqs}"));
        }
        if self.eng.live_knotes() != 0 {
            w(format_args!(" knotes={}", self.eng.live_knotes()));
        }
        if self.eng.live_waiters() != 0 {
            w(format_args!(" waits={}", self.eng.live_waiters()));
        }
        let reqs = self.reqs.len() + usize::from(self.reqs.overflow);
        if reqs != 0 || self.eng.requested(Target::Workq) {
            w(format_args!(" requests={reqs}"));
        }
        let wq_live = self.wq_thread.iter().flatten().count();
        if wq_live != 0 {
            w(format_args!(" wq_threads={wq_live}"));
        }
        if self.wq_fail != 0 {
            w(format_args!(" wq_fail={}", self.wq_fail));
        }
        if self.pending.iter().any(|p| !matches!(p, Pending::None)) {
            w(format_args!(" pending"));
        }
        if self.ipc.live_kmsgs() != 0 {
            w(format_args!(" kmsgs={}", self.ipc.live_kmsgs()));
        }
        if let Err(e) = self.eng.check() {
            w(format_args!(" invariant=\"{e}\""));
        }
    }

    /// Tear the process down, report, and start the next case.
    fn end_case(&mut self, end: End) {
        timer_off();
        let name = user::CASES[self.case].name;
        let mut bad = !matches!(end, End::Exit(0));
        // Leak and invariant checks on a clean exit, before teardown.
        let mut line = Line::new();
        if !bad {
            self.leaks(&mut |a| {
                let _ = line.write_fmt(a);
            });
            bad |= line.n != 0;
        }
        // Teardown: forget blocked waits, close every descriptor, reap the
        // threads, destroy the task (its rights and queued messages).
        for p in self.pending {
            if let Pending::Kext(p) = p {
                self.eng.cancel(p.id);
            }
        }
        for fd in 3..=FD_MAX {
            if self.fs().is_open(fd) {
                let _ = self.close_fd(fd);
            }
        }
        self.sched.teardown();
        let stats = self.eng.stats;
        if let Some(t) = self.task.take() {
            self.ipc.destroy_task(t);
        }
        // After teardown nothing of the process may remain.
        let mut post = Line::new();
        if self.ipc.live_ports() != self.ports_base || self.ipc.live_kmsgs() != 0 {
            let _ = write!(
                post,
                " mach_leak={}/{}",
                self.ipc.live_ports() - self.ports_base.min(self.ipc.live_ports()),
                self.ipc.live_kmsgs()
            );
        }
        if let Err(e) = self.ipc.audit() {
            let _ = write!(post, " mach_audit=\"{e}\"");
        }
        bad |= post.n != 0;
        if user::CASES[self.case].show_idle {
            let ok = if self.st.wfi > 0 { "OK" } else { "NO" };
            out!("K04Q CHECK {name} idle_in_wfi={ok}");
        }
        outp!("K04Q CASE {name} {}", if bad { "FAIL" } else { "PASS" });
        match end {
            End::Exit(0) => {}
            End::Exit(c) => outp!(" exit={c}"),
            End::Fail(r) => outp!(" {r}"),
        }
        out!("{}{}", line.as_str(), post.as_str());
        let s = &self.st;
        out!(
            "K04Q STAT {name} elapsed_us={} wfi={} idle={} irqs={} blocks={} resumes={} \
             rewaits={} wakes={} timeouts={} requests={} wq_threads={} wq_empty={} wq_enoent={} \
             unsupported={}",
            ticks_to_ns(counter() - self.start) / 1000,
            s.wfi,
            s.idle,
            s.irqs,
            s.blocks,
            s.resumes,
            stats.rewaits,
            stats.wakes,
            stats.timeouts,
            stats.requests,
            s.wq_spawned,
            s.wq_empty,
            s.wq_enoent,
            s.unsupported
        );
        self.eng.reset();
        if bad {
            self.failed += 1;
        }
        let next = self.case + 1;
        self.start_case(next);
    }
}

/// A fixed line buffer for the CASE suffix.
struct Line {
    b: [u8; 160],
    n: usize,
}
impl Line {
    const fn new() -> Self {
        Self { b: [0; 160], n: 0 }
    }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}
impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "C" fn k04_trap(frame: *mut TrapFrame, kind: u64, esr: u64) {
    // SAFETY: the stub entry passes the frame it just built on the kernel
    // stack; it is ours until we return.
    let f = unsafe { &mut *frame };
    let kk = k();
    let cur = match (kind, kk.sched.current()) {
        (1..=3, Some(t)) => t,
        _ => {
            let (elr, far): (u64, u64);
            // SAFETY: diagnostic reads of EL1 system registers.
            unsafe {
                asm!("mrs {}, elr_el1", out(reg) elr, options(nostack));
                asm!("mrs {}, far_el1", out(reg) far, options(nostack));
            }
            out!("K04Q PANIC kernel exception kind={kind} esr={esr:x} elr={elr:x} far={far:x}");
            halt()
        }
    };
    *kk.sched.ctx_mut(cur) = *f;
    let end = match kind {
        1 => {
            let ec = esr >> 26;
            match (ec, esr & 0xffff) {
                (0x15, 0x80) => {
                    kk.darwin(cur);
                    None
                }
                (0x15, 0) => kk.harness(cur),
                _ => {
                    out!("K04Q FAULT ec={ec:02x} elr={:x}", f.elr_el1);
                    Some(End::Fail("fault"))
                }
            }
        }
        2 => kk.irq(),
        _ => Some(End::Fail("fault=async")),
    };
    if let Some(e) = end {
        kk.end_case(e);
    }
    kk.schedule(f);
}

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    out!("K04Q BEGIN each case is one process; its tasks are EL0 threads of that process, not separate processes");
    // SAFETY: QEMU enters at EL1; the vectors are 2 KiB aligned by the stub.
    unsafe {
        asm!("msr vbar_el1, {}", "isb", in(reg) addr_of!(k04_vectors) as u64, options(nostack));
    }
    gic_init();
    let kk = k();
    kk.start_case(0);
    let mut frame = TrapFrame::zeroed();
    kk.schedule(&mut frame);
    // SAFETY: frame targets EL0t (kernel-owned SPSR) at a harness entry point.
    unsafe { k04_launch(&frame) }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("K04Q PANIC rust");
    halt()
}
