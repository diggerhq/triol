//! F07 QEMU guest harness: the event hub (`tirol-events`) under real EL0
//! threads issuing Darwin `svc #0x80` calls on one vCPU.
//!
//! MMU off, EL1 kernel, EL0 threads. The EL1 physical timer (GICv3 INTID 30)
//! drives hub deadlines and a per-case watchdog. Each case is one "process"
//! with a fresh hub, descriptor table and thread table. Its tasks are two (or
//! three) EL0 **threads of that one process**, sharing descriptors and
//! memory; they are not separate processes.
//!
//! Darwin calls (`svc #0x80`, number in x16, arguments x0..x5, carry set and
//! errno in x0 on error): read 3, write 4, close 6, pipe 42 (fds in x0, x1),
//! poll 230, kqueue 362, kevent 363; select 93, workq_open 367,
//! workq_kernreturn 368, kevent64 369, kevent_qos 374 and kevent_id 375 give
//! ENOSYS. Harness-only calls (`svc #0`, not Darwin; see [`harness`]) spawn,
//! join, exit a thread, exit the process and print a line.
//!
//! Blocking: a hub `Outcome::Block(id)` parks the thread on F03's
//! scheduler; the hub's wake callback unparks it; when it runs again the
//! harness calls `Hub::resume` (which may block again: a rewait). With every
//! thread blocked the harness idles in `wfi` until `Hub::next_deadline`, then
//! calls `Hub::advance`; with no deadline that is a deadlock (case FAIL).
//!
//! Output: `F07Q` lines; `F07Q STAT` lines carry timing-dependent numbers and
//! are not compared. Limits: no MMU, so EL0 can touch kernel memory and the
//! kernel reads user buffers by address (range-checked against RAM only).
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use tirol_events::abi::{self, errno::*, KEvent, PollFd, KEVENT_SIZE, POLLFD_SIZE};
use tirol_events::events::{Buf, Hub, Outcome, WaitId};
use tirol_traps::arch::{install_vectors, run_user, set_irq_hook, set_supervisor};
use tirol_traps::{Callbacks, ExceptionInfo, Fault, Outcome as TrapOutcome, PanicReason};
use tirol_traps::{TrapContext, TrapFrame};

mod threads;
mod user;

use threads::{Pick, Threads, NT};
use tirol_events::fdlayer::{self, FdLayer};
use tirol_vfs::Vfs;

// Vectors, entry and return are A07's (kernel/traps); this harness only
// registers callbacks and the EL0 IRQ hook (A07-1), as F03 does.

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

/// Same GICv3 bring-up as the F03 harness.
fn gic_init() {
    mmio_w(GICD, (1 << 4) | (1 << 1) | 1); // ARE, EnableGrp1, EnableGrp0
    let waker = GICR + 0x14;
    mmio_w(waker, mmio_r(waker) & !(1 << 1));
    while mmio_r(waker) & (1 << 2) != 0 {}
    mmio_w(GICR_SGI + 0x80, mmio_r(GICR_SGI + 0x80) | 1 << TIMER_INTID); // group 1
    let prio = GICR_SGI + 0x400 + TIMER_INTID as usize;
    // SAFETY: byte-wide GICR_IPRIORITYR entry of INTID 30.
    unsafe { write_volatile(prio as *mut u8, 0x80) };
    mmio_w(GICR_SGI + 0x100, 1 << TIMER_INTID); // ISENABLER0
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
/// these ticks always finds the hub deadline passed.
fn ns_to_ticks(ns: u64) -> u64 {
    let t = (ns as u128 * freq() as u128).div_ceil(1_000_000_000);
    t.min(u64::MAX as u128) as u64
}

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

// ---- kernel state ------------------------------------------------------------

/// 4 kqueues, 16 knotes, 4 concurrent waits, 8 poll entries (as the traces).
type EvHub = Hub<4, 16, 4, 8>;
/// Descriptors 0-15 of one process over F01's filesystem.
type Layer = FdLayer<&'static mut Vfs>;
const FD_MAX: i32 = 15;

/// F01's filesystem. Reused by every case: a case's files stay, its
/// descriptors do not.
static mut VFS: Vfs = Vfs::new();
const MAX_CHANGES: usize = 8;
const MAX_EVENTS: usize = 8;
const MAX_POLL: usize = 8;
const STACK: usize = 16 * 1024;
const WATCHDOG_MS: u64 = 3000;
/// break-idle: the planted idle loop re-resumes every wait this often.
const SPIN_US: u64 = 100;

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
    Kevent { id: WaitId, out: u64, n: usize },
    Poll { id: WaitId, fds: u64, n: usize },
    Join,
}

#[derive(Clone, Copy, Default)]
struct CaseStats {
    wfi: u64,
    idle: u64,
    spins: u64,
    irqs: u64,
    blocks: u64,
    resumes: u64,
    rewaits_by: [u64; NT],
    cur_rewaits: [u64; NT],
    max_rewaits: u64,
}

const LOG: usize = 16;

struct WakeLog {
    t: [u8; LOG],
    n: usize,
}

struct Kernel {
    hub: EvHub,
    /// F01 descriptors (set at the first case, renewed per case).
    files: Option<Layer>,
    sched: Threads,
    pending: [Pending; NT],
    log: WakeLog,
    st: CaseStats,
    case: usize,
    start: u64,
    watchdog: u64,
    last_advance: u64,
    last_spin: u64,
    failed: usize,
}

static mut K: Kernel = Kernel {
    hub: Hub::new(),
    files: None,
    sched: Threads::new(),
    pending: [Pending::None; NT],
    log: WakeLog { t: [0; LOG], n: 0 },
    st: CaseStats {
        wfi: 0,
        idle: 0,
        spins: 0,
        irqs: 0,
        blocks: 0,
        resumes: 0,
        rewaits_by: [0; NT],
        cur_rewaits: [0; NT],
        max_rewaits: 0,
    },
    case: 0,
    start: 0,
    watchdog: 0,
    last_advance: 0,
    last_spin: 0,
    failed: 0,
};

fn k() -> &'static mut Kernel {
    // SAFETY: used only from kmain and the trap handler, which run with
    // interrupts masked on one vCPU, and each entry takes this reference once:
    // there is never a second live reference.
    unsafe { &mut *addr_of_mut!(K) }
}

/// The hub's wake callback: unpark the thread blocked on `id`.
fn waker<'a>(sched: &'a mut Threads, log: &'a mut WakeLog) -> impl FnMut(WaitId) + 'a {
    move |id| {
        if cfg!(feature = "break-wake") {
            // Negative control: the wake is lost.
            return;
        }
        if let Some(t) = sched.wake(id) {
            if log.n < LOG {
                log.t[log.n] = t as u8;
                log.n += 1;
            }
        }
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

fn kevents_out(ptr: u64, evs: &[KEvent]) -> Result<(), i32> {
    for (i, e) in evs.iter().enumerate() {
        copy_out(ptr + (i * KEVENT_SIZE) as u64, &e.encode())?;
    }
    Ok(())
}

fn pollfds_in(ptr: u64, fds: &mut [PollFd]) -> Result<(), i32> {
    for (i, p) in fds.iter_mut().enumerate() {
        let mut b = [0u8; POLLFD_SIZE];
        copy_in(ptr + (i * POLLFD_SIZE) as u64, &mut b)?;
        *p = PollFd::decode(&b);
    }
    Ok(())
}

fn pollfds_out(ptr: u64, fds: &[PollFd]) -> Result<(), i32> {
    for (i, p) in fds.iter().enumerate() {
        copy_out(ptr + (i * POLLFD_SIZE) as u64, &p.encode())?;
    }
    Ok(())
}

/// Harness-only calls (`svc #0`, selector in x16). Not Darwin.
pub mod harness {
    /// spawn(pc, arg) -> tid (x0), or u64::MAX when the table is full.
    pub const SPAWN: u64 = 1;
    /// join(tid) -> the thread's exit value; blocks until it exits.
    pub const JOIN: u64 = 2;
    /// exit(value): end the calling thread.
    pub const EXIT: u64 = 3;
    /// exit_process(code): end the case; 0 means the case's checks passed.
    pub const EXIT_PROCESS: u64 = 4;
    /// print(ptr, len, stat): one line `F07Q <text>` (`F07Q STAT <text>`
    /// when stat != 0).
    pub const PRINT: u64 = 5;
}

enum End {
    Exit(u64),
    Fail(&'static str),
}

impl Kernel {
    fn wake_fd_changed(&mut self, fd: i32) {
        let Kernel {
            hub,
            files,
            sched,
            log,
            ..
        } = self;
        hub.fd_changed(files.as_ref().unwrap(), fd, &mut waker(sched, log));
    }

    fn advance(&mut self) {
        let now = now_ns();
        self.last_advance = now;
        let Kernel {
            hub, sched, log, ..
        } = self;
        hub.advance(now, &mut waker(sched, log));
    }

    fn close_fd(&mut self, fd: i32) -> Result<u64, i32> {
        let c = self.fs().close(fd)?;
        if !cfg!(feature = "break-close") {
            let Kernel {
                hub, sched, log, ..
            } = self;
            hub.fd_closed(fd, &mut waker(sched, log));
        }
        for p in c.iter() {
            self.wake_fd_changed(p);
        }
        Ok(0)
    }

    fn block_on(&mut self, t: usize, p: Pending, id: WaitId) -> Ret {
        self.pending[t] = p;
        self.st.blocks += 1;
        self.st.cur_rewaits[t] = 0;
        if self.sched.block_wait(t, id) {
            Ret::Blocked
        } else {
            // A park permit: the thread keeps running and resumes the wait.
            Ret::Resume
        }
    }

    fn sys_kevent(&mut self, t: usize, a: [u64; 6]) -> Ret {
        let (kq, ch, nch, evp, nev, ts) = (a[0] as i32, a[1], a[2] as i32, a[3], a[4] as i32, a[5]);
        if nch < 0 || nev < 0 || nch as usize > MAX_CHANGES {
            return Ret::Err(EINVAL);
        }
        let mut changes = [KEvent::default(); MAX_CHANGES];
        for (i, c) in changes[..nch as usize].iter_mut().enumerate() {
            let mut b = [0u8; KEVENT_SIZE];
            if let Err(e) = copy_in(ch + (i * KEVENT_SIZE) as u64, &mut b) {
                return Ret::Err(e);
            }
            *c = KEvent::decode(&b);
        }
        let timeout = if ts == 0 {
            None
        } else {
            let mut b = [0u8; 16];
            if let Err(e) = copy_in(ts, &mut b) {
                return Ret::Err(e);
            }
            let sec = i64::from_le_bytes(b[0..8].try_into().unwrap_or_default());
            let nsec = i64::from_le_bytes(b[8..16].try_into().unwrap_or_default());
            match abi::timespec_ns(sec, nsec) {
                Ok(v) => Some(v),
                Err(e) => return Ret::Err(e),
            }
        };
        // Larger event lists are clamped (a harness limit, not Darwin's).
        let n = (nev as usize).min(MAX_EVENTS);
        if let Err(e) = user_range(evp, n * KEVENT_SIZE) {
            if n > 0 {
                return Ret::Err(e);
            }
        }
        let mut out = [KEvent::default(); MAX_EVENTS];
        let now = now_ns();
        let Kernel {
            hub,
            files,
            sched,
            log,
            ..
        } = self;
        let r = hub.kevent(
            files.as_ref().unwrap(),
            kq,
            &changes[..nch as usize],
            &mut out[..n],
            timeout,
            now,
            &mut waker(sched, log),
        );
        match r {
            Ok(Outcome::Done(c)) => match kevents_out(evp, &out[..c]) {
                Ok(()) => Ret::Ok(c as u64, None),
                Err(e) => Ret::Err(e),
            },
            Ok(Outcome::Block(id)) => self.block_on(t, Pending::Kevent { id, out: evp, n }, id),
            Err(e) => Ret::Err(e),
        }
    }

    fn sys_poll(&mut self, t: usize, a: [u64; 6]) -> Ret {
        let (ptr, nfds, ms) = (a[0], a[1] as u32 as usize, a[2] as i32);
        if nfds > MAX_POLL {
            return Ret::Err(EINVAL);
        }
        let mut fds = [PollFd::default(); MAX_POLL];
        if let Err(e) = pollfds_in(ptr, &mut fds[..nfds]) {
            return Ret::Err(e);
        }
        let r = self.hub.poll(
            self.files.as_ref().unwrap(),
            &mut fds[..nfds],
            abi::poll_timeout_ns(ms),
            now_ns(),
        );
        match r {
            Ok(Outcome::Done(c)) => match pollfds_out(ptr, &fds[..nfds]) {
                Ok(()) => Ret::Ok(c as u64, None),
                Err(e) => Ret::Err(e),
            },
            Ok(Outcome::Block(id)) => self.block_on(
                t,
                Pending::Poll {
                    id,
                    fds: ptr,
                    n: nfds,
                },
                id,
            ),
            Err(e) => Ret::Err(e),
        }
    }

    fn sys_read(&mut self, a: [u64; 6]) -> Result<u64, i32> {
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

    fn sys_write(&mut self, a: [u64; 6]) -> Result<u64, i32> {
        let mut buf = [0u8; fdlayer::PIPE_CAP];
        let m = (a[2] as usize).min(buf.len());
        copy_in(a[1], &mut buf[..m])?;
        let (n, changed) = self.fs().write(a[0] as i32, &buf[..m])?;
        for p in changed.iter() {
            self.wake_fd_changed(p);
        }
        Ok(n as u64)
    }

    /// `open(path, flags, mode)` on F01; the path is NUL-terminated.
    fn sys_open(&mut self, a: [u64; 6]) -> Result<u64, i32> {
        let mut path = [0u8; 64];
        let mut n = 0;
        loop {
            if n == path.len() {
                return Err(63); // ENAMETOOLONG
            }
            copy_in(a[0] + n as u64, &mut path[n..n + 1])?;
            if path[n] == 0 {
                break;
            }
            n += 1;
        }
        let fd = self.fs().open(&path[..n], a[1] as u32, a[2] as u32)?;
        Ok(fd as u64)
    }

    fn sys_lseek(&mut self, a: [u64; 6]) -> Result<u64, i32> {
        let (off, changed) = self.fs().lseek(a[0] as i32, a[1] as i64, a[2] as i32)?;
        for p in changed.iter() {
            self.wake_fd_changed(p);
        }
        Ok(off as u64)
    }

    fn fs(&mut self) -> &mut Layer {
        self.files.as_mut().unwrap()
    }

    fn sys_kqueue(&mut self) -> Result<u64, i32> {
        let fd = self.fs().kqueue()?;
        if let Err(e) = self.hub.kqueue(fd) {
            let _ = self.fs().close(fd);
            return Err(e);
        }
        Ok(fd as u64)
    }

    /// Darwin BSD call of thread `t`.
    fn darwin(&mut self, t: usize) {
        let f = self.sched.ctx(t);
        let mut a = [0u64; 6];
        a.copy_from_slice(&f.x[..6]);
        let r = match f.x[16] {
            3 => self.sys_read(a).into(),
            4 => self.sys_write(a).into(),
            5 => self.sys_open(a).into(),
            6 => self.close_fd(a[0] as i32).into(),
            42 => match self.fs().pipe() {
                Ok((r, w)) => Ret::Ok(r as u64, Some(w as u64)),
                Err(e) => Ret::Err(e),
            },
            abi::SYS_POLL => self.sys_poll(t, a),
            abi::SYS_KQUEUE => self.sys_kqueue().into(),
            abi::SYS_KEVENT => self.sys_kevent(t, a),
            199 => self.sys_lseek(a).into(),
            // select, workq_open, workq_kernreturn, kevent64, kevent_qos,
            // kevent_id, and anything else: not provided.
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

    /// Harness call of thread `t`. Some(end) ends the case.
    fn harness(&mut self, t: usize) -> Option<End> {
        let f = self.sched.ctx(t);
        let (a0, a1, a2) = (f.x[0], f.x[1], f.x[2]);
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
            harness::EXIT => self.sched.exit(a0),
            harness::EXIT_PROCESS => return Some(End::Exit(a0)),
            harness::PRINT => {
                let mut b = [0u8; 160];
                let n = (a1 as usize).min(b.len());
                if copy_in(a0, &mut b[..n]).is_err() {
                    return Some(End::Fail("fault=print"));
                }
                let s = core::str::from_utf8(&b[..n]).unwrap_or("<non-utf8>");
                if a2 != 0 {
                    out!("F07Q STAT {s}");
                } else {
                    out!("F07Q {s}");
                }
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
            Pending::Kevent { id, out, n } => {
                self.st.resumes += 1;
                let mut buf = [KEvent::default(); MAX_EVENTS];
                let r = self.hub.resume(
                    self.files.as_ref().unwrap(),
                    id,
                    Buf::Kevent(&mut buf[..n]),
                    now_ns(),
                );
                let r = match r {
                    Ok(Outcome::Done(c)) => kevents_out(out, &buf[..c]).map(|()| c),
                    Ok(Outcome::Block(_)) => return self.rewait(t, id),
                    Err(e) => Err(e),
                };
                self.finish(t, r)
            }
            Pending::Poll { id, fds, n } => {
                self.st.resumes += 1;
                let mut buf = [PollFd::default(); MAX_POLL];
                if let Err(e) = pollfds_in(fds, &mut buf[..n]) {
                    self.hub.cancel(id);
                    return self.finish(t, Err(e));
                }
                let r = self.hub.resume(
                    self.files.as_ref().unwrap(),
                    id,
                    Buf::Poll(&mut buf[..n]),
                    now_ns(),
                );
                let r = match r {
                    Ok(Outcome::Done(c)) => pollfds_out(fds, &buf[..n]).map(|()| c),
                    Ok(Outcome::Block(_)) => return self.rewait(t, id),
                    Err(e) => Err(e),
                };
                self.finish(t, r)
            }
        }
    }

    fn rewait(&mut self, t: usize, id: WaitId) -> bool {
        self.st.rewaits_by[t] += 1;
        self.st.cur_rewaits[t] += 1;
        self.st.max_rewaits = self.st.max_rewaits.max(self.st.cur_rewaits[t]);
        if self.sched.block_wait(t, id) {
            false
        } else {
            self.finish_pending(t)
        }
    }

    fn finish(&mut self, t: usize, r: Result<usize, i32>) -> bool {
        self.pending[t] = Pending::None;
        let f = self.sched.ctx_mut(t);
        match r {
            Ok(c) => set_ok(f, c as u64, None),
            Err(e) => set_err(f, e),
        }
        true
    }

    /// Every live thread is blocked: sleep until the hub's next deadline.
    fn idle(&mut self) -> Result<(), &'static str> {
        self.st.idle += 1;
        let Some(nd) = self.hub.next_deadline(self.last_advance) else {
            return Err("deadlock");
        };
        let target = ns_to_ticks(nd);
        loop {
            let now = counter();
            if now >= self.watchdog {
                return Err("watchdog");
            }
            if now >= target {
                break;
            }
            if cfg!(feature = "break-idle") {
                // Negative control: spin, and every tick re-resume every
                // blocked wait as if it had been woken.
                let tick = ns_to_ticks(SPIN_US * 1000);
                if now >= self.last_spin + tick {
                    self.last_spin = now;
                    self.st.spins += 1;
                    let mut any = false;
                    for t in 0..NT {
                        if let Pending::Kevent { id, .. } | Pending::Poll { id, .. } =
                            self.pending[t]
                        {
                            any |= self.sched.wake(id).is_some();
                        }
                    }
                    if any {
                        return Ok(());
                    }
                }
                continue;
            }
            timer_at(target.min(self.watchdog));
            self.st.wfi += 1;
            wfi();
        }
        self.advance();
        Ok(())
    }

    /// Timer for the next hub deadline after the last advance, or the
    /// watchdog.
    fn program_timer(&self) {
        let mut cval = self.watchdog;
        if let Some(nd) = self.hub.next_deadline(self.last_advance) {
            cval = cval.min(ns_to_ticks(nd));
        }
        timer_at(cval);
    }

    /// EL0 IRQ `intid`, already acknowledged by A07 (which ends it after the
    /// hook returns).
    fn irq(&mut self, intid: u32) -> Option<End> {
        let mut end = None;
        if intid == TIMER_INTID {
            self.st.irqs += 1;
            if counter() >= self.watchdog {
                end = Some(End::Fail("watchdog"));
            } else {
                self.advance();
            }
            timer_off();
        }
        end
    }

    /// Run the next thread (or idle, or end the case) and load it into `f`.
    fn schedule(&mut self, f: &mut TrapFrame) {
        loop {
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
        Some((n, raw))
    }

    fn start_case(&mut self, i: usize) {
        if i >= user::CASES.len() {
            timer_off();
            out!("F07Q {}", if self.failed == 0 { "PASS" } else { "FAIL" });
            halt();
        }
        self.hub.reset();
        // A new process on the same F01 filesystem.
        let vfs = match self.files.take() {
            Some(l) => l.into_vfs(),
            // SAFETY: the only reference to VFS ever made; taken once, at the
            // first case, on the single core, and kept in `files` after.
            None => unsafe { &mut *addr_of_mut!(VFS) },
        };
        self.files = Some(FdLayer::new(vfs, FD_MAX));
        self.sched.reset();
        self.pending = [Pending::None; NT];
        self.log = WakeLog { t: [0; LOG], n: 0 };
        self.st = CaseStats::default();
        self.case = i;
        self.start = counter();
        self.watchdog = self.start + ns_to_ticks(WATCHDOG_MS * 1_000_000);
        self.last_advance = 0;
        self.last_spin = 0;
        let c = &user::CASES[i];
        out!("F07Q START {}", c.name);
        if self.spawn_thread(c.main as usize as u64, 0).is_none() {
            halt();
        }
    }

    /// Tear the process down, report, and start the next case.
    fn end_case(&mut self, end: End) {
        timer_off();
        let name = user::CASES[self.case].name;
        // Teardown: forget blocked waits, close every descriptor.
        for p in self.pending {
            if let Pending::Kevent { id, .. } | Pending::Poll { id, .. } = p {
                self.hub.cancel(id);
            }
        }
        let fds: [bool; 16] = core::array::from_fn(|f| self.fs().is_open(f as i32));
        for (fd, open) in fds.iter().enumerate().skip(3) {
            if *open {
                let _ = self.close_fd(fd as i32);
            }
        }
        let stats = self.hub.stats;
        let leak = self.hub.live_kqueues() + self.hub.live_knotes() + self.hub.live_waiters();
        let invariant = self.hub.check();
        let busy = stats.rewaits > self.st.blocks;
        let ok = matches!(end, End::Exit(0))
            && stats.stale == 0
            && leak == 0
            && invariant.is_ok()
            && !busy;
        if user::CASES[self.case].show_wakes {
            outp!("F07Q CHECK {name} wake_order=");
            for (i, &t) in self.log.t[..self.log.n].iter().enumerate() {
                outp!(
                    "{}{}",
                    if i > 0 { "," } else { "" },
                    user::NAMES[t as usize]
                );
            }
            outp!(" rewaits=");
            for t in 0..NT {
                outp!(
                    "{}{}:{}",
                    if t > 0 { "," } else { "" },
                    user::NAMES[t],
                    self.st.rewaits_by[t]
                );
            }
            out!();
        }
        if user::CASES[self.case].show_idle {
            let ok = |v: bool| if v { "OK" } else { "NO" };
            out!(
                "F07Q CHECK {name} idle_in_wfi={} rewaits<=blocks={}",
                ok(self.st.wfi > 0 && self.st.spins == 0),
                ok(!busy)
            );
        }
        outp!("F07Q CASE {name} {}", if ok { "PASS" } else { "FAIL" });
        match end {
            End::Exit(0) => {}
            End::Exit(c) => outp!(" exit={c}"),
            End::Fail(r) => outp!(" {r}"),
        }
        if stats.stale != 0 {
            outp!(" stale={}", stats.stale);
        }
        if leak != 0 {
            outp!(" leak={leak}");
        }
        if let Err(e) = invariant {
            if stats.stale == 0 {
                outp!(" invariant=\"{e}\"");
            }
        }
        if busy {
            outp!(" busy_loop");
        }
        out!();
        let s = &self.st;
        out!(
            "F07Q STAT {name} elapsed_us={} wfi={} idle={} spins={} irqs={} blocks={} resumes={} \
             rewaits={} max_rewaits_per_wait={} wakes={} timeouts={}",
            ticks_to_ns(counter() - self.start) / 1000,
            s.wfi,
            s.idle,
            s.spins,
            s.irqs,
            s.blocks,
            s.resumes,
            stats.rewaits,
            s.max_rewaits,
            stats.wakes,
            stats.timeouts
        );
        if !ok {
            self.failed += 1;
        }
        let next = self.case + 1;
        self.start_case(next);
    }
}

/// What brought the current EL0 thread into the kernel.
enum Entry {
    Svc(u16),
    Irq(u32),
    Fault(u64),
}

/// Common trap path: save the running thread's registers, handle the entry,
/// then load whichever thread runs next into `f` (A07 erets to it).
fn trap(f: &mut TrapFrame, e: Entry) -> TrapOutcome {
    let kk = k();
    let Some(cur) = kk.sched.current() else {
        out!("F07Q PANIC trap with no current thread elr={:x}", f.elr_el1);
        halt()
    };
    *kk.sched.ctx_mut(cur) = *f;
    let end = match e {
        Entry::Svc(0x80) => {
            kk.darwin(cur);
            None
        }
        Entry::Svc(0) => kk.harness(cur),
        Entry::Irq(intid) => kk.irq(intid),
        Entry::Svc(_) => user_fault(0x15, f),
        Entry::Fault(ec) => user_fault(ec, f),
    };
    if let Some(e) = end {
        kk.end_case(e);
    }
    kk.schedule(f);
    TrapOutcome::Resume
}

fn user_fault(ec: u64, f: &TrapFrame) -> Option<End> {
    out!("F07Q FAULT ec={ec:02x} elr={:x}", f.elr_el1);
    Some(End::Fail("fault"))
}

/// `svc #imm` from EL0 (A07 supervisor): 0x80 Darwin, 0 harness.
fn on_svc(f: &mut TrapFrame, imm: u16) -> TrapOutcome {
    trap(f, Entry::Svc(imm))
}

fn on_fault(f: &mut TrapFrame, info: &ExceptionInfo, _: Fault) -> TrapOutcome {
    trap(f, Entry::Fault(info.esr_el1 >> 26))
}

/// EL0 IRQ hook (A07-1).
fn on_irq(f: &mut TrapFrame, intid: u32) -> TrapOutcome {
    trap(f, Entry::Irq(intid))
}

fn on_panic(ctx: &TrapContext, reason: PanicReason) {
    let (esr, elr, far) = (ctx.info.esr_el1, ctx.frame.elr_el1, ctx.info.far_el1);
    out!("F07Q PANIC kernel exception esr={esr:x} elr={elr:x} far={far:x} {reason:?}");
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc: on_svc,
    user_fault: on_fault,
    kernel_panic: on_panic,
};

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    out!("F07Q BEGIN each case is one process; its tasks are EL0 threads of that process, not separate processes");
    // SAFETY: QEMU enters at EL1; A07's table is 2 KiB aligned by its entry.S.
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);
    set_irq_hook(on_irq);
    gic_init();
    let kk = k();
    kk.start_case(0);
    let mut frame = TrapFrame::zeroed();
    kk.schedule(&mut frame);
    loop {
        // SAFETY: frame targets EL0t (kernel-owned SPSR) at a harness entry
        // point; MMU off, see the module limits. Every callback resumes, so
        // run_user only returns for what A07 does not pass to a callback
        // (FIQ, SError, AArch32).
        match unsafe { run_user(&mut frame) } {
            Ok(TrapOutcome::Unsupported(u)) => {
                out!("F07Q UNSUPPORTED {u:?}");
                kk.end_case(End::Fail("fault=async"));
                kk.schedule(&mut frame);
            }
            other => {
                out!("F07Q PANIC run_user {other:?}");
                halt()
            }
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("F07Q PANIC rust");
    halt()
}
