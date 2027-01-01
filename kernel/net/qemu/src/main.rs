//! K06 QEMU guest harness: EL0 processes issuing Darwin BSD socket calls (`svc #0x80`,
//! number in x16, arguments x0..x5, carry + errno on error) into `tirol-net`, with F10's
//! virtio-net driver on an isolated QEMU hub and F10's fixture host (DNS) on the other port.
//!
//! Not the Tirol kernel. MMU off (VA = PA), EL1, one vCPU, no interrupts. Each case runs
//! one or two processes (separate descriptor tables, one address space) round-robin: a
//! call the layer says would block is rewound and retried after the others ran and the
//! fixture host was serviced. Records, one per line:
//!   `K06Q CASE <name> PASS|FAIL <detail>`, `K06Q PASS|FAIL`, `K06Q PANIC <why>`,
//!   `T0 UNSUPPORTED <pid> <what>` (the launch is the pid) (the caller is then terminated),
//!   `K06Q SIGNAL <pid> <signal>` (SIGPIPE's default action: terminate).
//! EL0 output (`write(1, ...)`) goes to the same UART as `K06U` lines.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use tirol_net::abi::errno::*;
use tirol_net::fdt::{Console, Fdt, VfsFiles};
use tirol_net::stack::{Net, Obj};
use tirol_net::sys::{Bsd, Proc, Ret, UserMem};
use tirol_network::fixture::{FixtureHost, CLIENT_MAC, FIXTURE_MAC};
use tirol_network::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_network::virtio_net::{NetDma, VirtioNet};
use tirol_network::{Env, NetError, Nic};
use tirol_vfs::Vfs;

mod user;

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

/// The stub's frame: x0..x30, sp_el0, elr_el1, spsr_el1 (then kind and esr, unused here).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Frame {
    x: [u64; 31],
    sp_el0: u64,
    elr_el1: u64,
    spsr_el1: u64,
}

const ZERO_FRAME: Frame = Frame {
    x: [0; 31],
    sp_el0: 0,
    elr_el1: 0,
    spsr_el1: 0,
};

unsafe extern "C" {
    static k06_vectors: u8;
    fn k06_launch(frame: *const Frame) -> !;
}

// ---- console, time, power ------------------------------------------------------------

const UART: usize = 0x0900_0000;

struct Uart;
impl Write for Uart {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        put(s.as_bytes());
        Ok(())
    }
}

fn put(b: &[u8]) {
    for &c in b {
        // SAFETY: QEMU virt PL011 data/flag registers; MMU off (device memory), used only
        // by the kernel with interrupts masked.
        unsafe {
            while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
            write_volatile(UART as *mut u32, u32::from(c));
        }
    }
}

macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Uart, $($t)*); }};
}

/// Console descriptors (F01 `Slot::Console`) of EL0 processes.
struct UartConsole;
impl Console for UartConsole {
    fn write(&mut self, _stream: u8, data: &[u8]) {
        put(data);
    }
}

fn ms() -> u64 {
    let (cnt, frq): (u64, u64);
    // SAFETY: CNTVCT_EL0 and CNTFRQ_EL0 are readable at EL1 and have no side effects.
    unsafe {
        asm!("isb", "mrs {c}, cntvct_el0", "mrs {f}, cntfrq_el0", c = out(reg) cnt,
             f = out(reg) frq, options(nostack, nomem));
    }
    cnt / (frq / 1000).max(1)
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing left to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("msr daifset, #0xf", "wfe", options(nostack, nomem)) }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    out!("K06Q PANIC {}", info.message());
    power_off()
}

// ---- devices ---------------------------------------------------------------------------

const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;

type Dev = VirtioNet<Mmio>;

static mut AREAS: [NetDma; 2] = [NetDma::new(), NetDma::new()];

/// Both NICs on the hub: (client, fixture host).
fn devices() -> (Dev, Dev) {
    let (mut client, mut fx) = (None, None);
    let mut n = 0;
    for slot in 0..VIRTIO_SLOTS {
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; this
        // harness is their only user.
        let mut regs = unsafe { Mmio::new(VIRTIO_BASE + slot * VIRTIO_STRIDE) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 || n == 2 {
            continue;
        }
        // SAFETY: one static DMA area per device, identity mapped (MMU off), used only by it.
        let area = unsafe { addr_of_mut!(AREAS[n]) };
        // SAFETY: as above; `area` is exclusively owned by the driver from here on.
        match unsafe { VirtioNet::init(regs, area, area as u64) } {
            Ok(d) => {
                n += 1;
                if d.mac() == CLIENT_MAC {
                    client = Some(d);
                } else if d.mac() == FIXTURE_MAC {
                    fx = Some(d);
                }
            }
            Err(e) => out!("K06Q PANIC virtio slot {slot}: {e:?}"),
        }
    }
    match (client, fx) {
        (Some(c), Some(f)) => (c, f),
        _ => {
            out!("K06Q PANIC expected the client and fixture NICs on the hub");
            power_off()
        }
    }
}

/// Waiting calls service the fixture host.
pub struct Lab {
    fx: FixtureHost<Dev>,
    fault: Option<NetError>,
}
impl Env for Lab {
    fn now(&mut self) -> u64 {
        ms()
    }
    fn idle(&mut self) {
        if let Err(e) = self.fx.service() {
            self.fault.get_or_insert(e);
        }
    }
}

// ---- user memory -----------------------------------------------------------------------

const RAM: core::ops::Range<u64> = 0x4000_0000..0x5000_0000;

/// EL0 memory: identity mapped RAM, bounds-checked (a bad pointer is EFAULT, not a fault).
struct Mem;
impl Mem {
    fn ok(addr: u64, n: usize) -> bool {
        addr.checked_add(n as u64)
            .is_some_and(|end| addr >= RAM.start && end <= RAM.end)
    }
}
impl UserMem for Mem {
    fn copyin(&self, addr: u64, out: &mut [u8]) -> bool {
        if !Self::ok(addr, out.len()) {
            return false;
        }
        // SAFETY: inside guest RAM (checked), identity mapped; EL0 is stopped in the trap.
        unsafe { core::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len()) };
        true
    }
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
        if !Self::ok(addr, data.len()) {
            return false;
        }
        // SAFETY: as for copyin.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), addr as *mut u8, data.len()) };
        true
    }
}

// ---- processes and cases --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    Exit(i32),
    Signal(i32),
    Trap(&'static str),
    Fault,
    Timeout,
}

pub struct Prog {
    pub pid: i32,
    pub main: extern "C" fn(u64) -> !,
    pub arg: u64,
    pub expect: End,
}

pub struct Case {
    pub name: &'static str,
    pub progs: &'static [Prog],
}

const NT: usize = 2;
const USTACK: usize = 64 * 1024;
const CASE_MS: u64 = 10_000;

#[repr(C, align(16))]
struct Stacks([[u8; USTACK]; NT]);
static mut STACKS: Stacks = Stacks([[0; USTACK]; NT]);

struct Task {
    frame: Frame,
    proc: Proc,
    end: Option<End>,
    expect: End,
    blocked_since: Option<u64>,
    /// Timeout of the call that blocked (us, 0: none).
    block_us: u64,
}

static mut VFS: Vfs = Vfs::new();
static mut KPROC: Option<tirol_vfs::Proc> = None;

struct Kernel {
    bsd: Bsd<Dev, Lab>,
    tasks: [Option<Task>; NT],
    cur: usize,
    case: usize,
    case_start: u64,
    failed: u32,
}

static mut K: Option<Kernel> = None;

fn k() -> &'static mut Kernel {
    // SAFETY: one vCPU, interrupts masked, and only the trap path and kmain touch K, never
    // at the same time.
    unsafe { (*addr_of_mut!(K)).as_mut().unwrap() }
}

fn files() -> VfsFiles<'static, UartConsole> {
    // SAFETY: as for `k`: the kernel's F01 and its process are used from one path at a time.
    unsafe {
        VfsFiles {
            vfs: &mut *addr_of_mut!(VFS),
            kproc: (*addr_of_mut!(KPROC)).as_mut().unwrap(),
            console: UartConsole,
        }
    }
}

const SPSR_EL0T_MASKED: u64 = 0x3c0;
const CARRY: u64 = 1 << 29;

impl Kernel {
    fn start_case(&mut self, c: usize) {
        self.case = c;
        self.case_start = ms();
        let case = &user::CASES[c];
        for (i, p) in case.progs.iter().enumerate() {
            let mut fdt = Fdt::new();
            let f = files();
            for fd in 0..3 {
                let h = f.vfs.dup(f.kproc, fd).expect("console dup");
                fdt.install_at(fd, Obj::File(h as u32)).expect("console fd");
            }
            let mut frame = ZERO_FRAME;
            frame.x[0] = p.arg;
            frame.elr_el1 = p.main as usize as u64;
            // SAFETY: address arithmetic only.
            frame.sp_el0 = unsafe { addr_of!(STACKS.0[i]) as u64 } + USTACK as u64;
            frame.spsr_el1 = SPSR_EL0T_MASKED;
            self.tasks[i] = Some(Task {
                frame,
                proc: Proc { pid: p.pid, fdt },
                end: None,
                expect: p.expect,
                blocked_since: None,
                block_us: 0,
            });
        }
        self.cur = 0;
    }

    fn terminate(&mut self, i: usize, e: End) {
        let t = self.tasks[i].as_mut().unwrap();
        if t.end.is_some() {
            return;
        }
        t.end = Some(e);
        self.bsd.exit(&mut files(), &mut t.proc);
    }

    /// The Darwin call in `f` from task `cur`. Returns true when the call blocked.
    fn darwin(&mut self, f: &mut Frame) -> bool {
        let cur = self.cur;
        let nr = f.x[16];
        let a = [f.x[0], f.x[1], f.x[2], f.x[3], f.x[4], f.x[5]];
        let t = self.tasks[cur].as_mut().unwrap();
        // Calls outside the socket layer that the cases need: exit, open, getpid.
        let r = match nr {
            1 => {
                self.terminate(cur, End::Exit(a[0] as i32));
                return false;
            }
            5 => open(&mut t.proc, a[0], a[1] as u32, a[2] as u32),
            20 => Ret::Ok(t.proc.pid as u64),
            _ => {
                let to = t.block_us;
                let expired = t
                    .blocked_since
                    .is_some_and(|s| to != 0 && ms().saturating_sub(s) * 1000 >= to);
                self.bsd
                    .syscall(&mut files(), &mut t.proc, &mut Mem, nr, a, expired)
            }
        };
        let t = self.tasks[cur].as_mut().unwrap();
        if !matches!(r, Ret::Block { .. }) {
            t.blocked_since = None;
        }
        match r {
            Ret::Ok(v) => {
                f.x[0] = v;
                f.x[1] = 0;
                f.spsr_el1 &= !CARRY;
            }
            Ret::Err(e) => {
                f.x[0] = e as u64;
                f.spsr_el1 |= CARRY;
            }
            Ret::Signal { signal, .. } => {
                // SIGPIPE's default action (no handlers in this slice): terminate.
                out!("K06Q SIGNAL {} {}", t.proc.pid, signal);
                self.terminate(cur, End::Signal(signal));
            }
            Ret::Block { timeout_us } => {
                t.blocked_since.get_or_insert(ms());
                t.block_us = timeout_us;
                // Re-run the svc when this task is next scheduled.
                f.elr_el1 -= 4;
                return true;
            }
            Ret::Unsupported(what) => {
                let pid = t.proc.pid;
                if what == "syscall" {
                    out!("T0 UNSUPPORTED {pid} bsd_{nr}");
                } else {
                    out!("T0 UNSUPPORTED {pid} {what}");
                }
                self.terminate(cur, End::Trap(what));
            }
        }
        false
    }

    fn live(&self) -> impl Iterator<Item = usize> + '_ {
        (0..NT).filter(|&i| self.tasks[i].as_ref().is_some_and(|t| t.end.is_none()))
    }

    fn end_case(&mut self) {
        let case = &user::CASES[self.case];
        let mut ok = true;
        let _ = write!(Uart, "K06Q CASE {} ", case.name);
        let mut detail = heapless_line();
        for i in 0..NT {
            if let Some(t) = self.tasks[i].take() {
                let end = t.end.unwrap_or(End::Timeout);
                if end != t.expect {
                    ok = false;
                }
                let _ = write!(detail, " {}={:?}", t.proc.pid, end);
            }
        }
        let live = self.bsd.net.live();
        if live != 0 {
            ok = false;
            let _ = write!(detail, " leaked_sockets={live}");
        }
        if let Some(e) = self.bsd.net.env.fault.take() {
            ok = false;
            let _ = write!(detail, " fixture={e:?}");
        }
        if !ok {
            self.failed += 1;
        }
        out!("{}{}", if ok { "PASS" } else { "FAIL" }, detail.as_str());
        if self.case + 1 < user::CASES.len() {
            self.start_case(self.case + 1);
        } else {
            out!("K06Q {}", if self.failed == 0 { "PASS" } else { "FAIL" });
            power_off();
        }
    }

    /// Pick the next runnable task after `cur` into `f`.
    fn schedule(&mut self, f: &mut Frame, blocked: bool) {
        if let Some(t) = self.tasks[self.cur].as_mut() {
            t.frame = *f;
        }
        if blocked {
            self.bsd.net.env.idle();
        }
        if ms().saturating_sub(self.case_start) > CASE_MS {
            for i in 0..NT {
                if self.tasks[i].as_ref().is_some_and(|t| t.end.is_none()) {
                    self.terminate(i, End::Timeout);
                }
            }
        }
        loop {
            let next = (1..=NT)
                .map(|d| (self.cur + d) % NT)
                .find(|&i| self.live().any(|j| j == i));
            match next {
                Some(i) => {
                    self.cur = i;
                    *f = self.tasks[i].as_ref().unwrap().frame;
                    return;
                }
                None => self.end_case(),
            }
        }
    }
}

/// `open(2)` (nr 5) through F01 on the kernel process; the handle goes into the caller's
/// table. Harness glue: the path-based calls are F01's, not this ticket's.
fn open(p: &mut Proc, path: u64, flags: u32, mode: u32) -> Ret {
    let mut buf = [0u8; 256];
    let mut n = 0;
    while n < buf.len() {
        let mut c = [0u8];
        if !Mem.copyin(path + n as u64, &mut c) {
            return Ret::Err(EFAULT);
        }
        if c[0] == 0 {
            break;
        }
        buf[n] = c[0];
        n += 1;
    }
    let mut f = files();
    match f.open(&buf[..n], flags, mode) {
        Ok(h) => match p.fdt.install(Obj::File(h), false, 0) {
            Ok(fd) => Ret::Ok(fd as u64),
            Err(_) => {
                tirol_net::fdt::Files::close(&mut f, h);
                Ret::Err(EMFILE)
            }
        },
        Err(tirol_net::stack::E::Errno(e)) => Ret::Err(e),
        Err(_) => Ret::Err(EINVAL),
    }
}

/// A fixed line buffer for case details.
struct Line {
    b: [u8; 256],
    n: usize,
}
fn heapless_line() -> Line {
    Line { b: [0; 256], n: 0 }
}
impl Line {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("?")
    }
}
impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let k = s.len().min(self.b.len() - self.n);
        self.b[self.n..self.n + k].copy_from_slice(&s.as_bytes()[..k]);
        self.n += k;
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "C" fn k06_trap(frame: *mut Frame, kind: u64, esr: u64) {
    // SAFETY: the stub passes the frame it just built on the kernel stack; it is ours until
    // we return, and it is restored from whatever we leave in it.
    let f = unsafe { &mut *frame };
    if kind == 0 {
        let far: u64;
        // SAFETY: diagnostic read of an EL1 system register.
        unsafe { asm!("mrs {}, far_el1", out(reg) far, options(nostack)) };
        out!(
            "K06Q PANIC kernel exception esr={esr:#x} elr={:#x} far={far:#x}",
            f.elr_el1
        );
        power_off();
    }
    let kk = k();
    let mut blocked = false;
    match (kind, esr >> 26, esr & 0xffff) {
        (1, 0x15, 0x80) => blocked = kk.darwin(f),
        _ => {
            out!(
                "K06Q FAULT pid={} kind={kind} esr={esr:#x} elr={:#x}",
                kk.tasks[kk.cur].as_ref().map_or(0, |t| t.proc.pid),
                f.elr_el1
            );
            kk.terminate(kk.cur, End::Fault);
        }
    }
    kk.schedule(f, blocked);
}

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    out!("K06Q BEGIN processes share one address space (MMU off); descriptor tables are separate");
    // SAFETY: QEMU enters at EL1; the stub's vectors are 2 KiB aligned.
    unsafe {
        asm!("msr vbar_el1, {}", "isb", in(reg) addr_of!(k06_vectors) as u64, options(nostack));
    }
    let (client, fxdev) = devices();
    #[cfg(not(feature = "tcp"))]
    let policy = tirol_network::fixture::client_policy();
    #[cfg(feature = "tcp")]
    let policy = {
        use tirol_network::{policy::Segment, Ipv4, Policy};
        Policy::with_segment(
            Segment::new(Ipv4([10, 0, 2, 15]), 24)
                .unwrap()
                .allow(Ipv4([10, 0, 2, 2]))
                .unwrap(),
        )
    };
    // SAFETY: single-threaded boot; nothing else holds VFS or KPROC yet.
    unsafe {
        let vfs = &mut *addr_of_mut!(VFS);
        let mut kp = vfs.new_proc();
        tirol_net::dns::install(vfs, &mut kp, &policy).expect("resolv.conf");
        *addr_of_mut!(KPROC) = Some(kp);
    }
    let lab = Lab {
        fx: FixtureHost::new(fxdev),
        fault: None,
    };
    let net = match Net::new(policy, Some(client), lab) {
        Ok(n) => n,
        Err(e) => {
            out!("K06Q PANIC net: {e:?}");
            power_off()
        }
    };
    // SAFETY: as above.
    unsafe {
        *addr_of_mut!(K) = Some(Kernel {
            bsd: Bsd::new(net),
            tasks: [const { None }; NT],
            cur: 0,
            case: 0,
            case_start: 0,
            failed: 0,
        });
    }
    let kk = k();
    #[cfg(feature = "tcp")]
    {
        use tirol_net_adapter::Adapter;
        static mut TCP: Adapter<8> = Adapter::new(
            tirol_network::Ipv4([10, 0, 2, 2]),
            [0x52, 0x55, 10, 0, 2, 2],
            12345,
        );
        // SAFETY: one boot CPU, interrupts masked. Exclusive ownership passes to Net once.
        kk.bsd
            .net
            .register(unsafe { &mut *addr_of_mut!(TCP) })
            .unwrap();
    }
    kk.start_case(0);
    let frame = kk.tasks[0].as_ref().unwrap().frame;
    // SAFETY: the frame enters EL0t at a harness program with its own stack.
    unsafe { k06_launch(&frame) }
}
