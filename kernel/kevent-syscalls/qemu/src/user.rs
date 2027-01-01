//! EL0 side: the cases. Everything here runs at EL0 and talks to the kernel
//! only through `svc` (Darwin calls on `svc #0x80`, harness calls on
//! `svc #0`) and through the process's shared memory (`SHARED`). It never
//! touches the console or kernel state. It uses `tirol_kevent_ext::abi` only
//! as a libc would use `<sys/event.h>`: constants and the wire layouts.
//!
//! In every case the tasks are threads of one process: they share the
//! descriptor table, the kqueues, the Mach port names and memory. Thread 0
//! ("M", the case main) spawns the others; workqueue threads are started by
//! the kernel. The scheduler is cooperative, so a spawned thread first runs
//! when the spawner blocks or exits; the cases rely on that to make the
//! interleaving exact.
//!
//! Deterministic results are printed as `CHECK` lines; timing numbers as
//! `STAT` lines (not compared). A failed check ends the thread or process
//! with a distinct nonzero code, which the kernel reports as
//! `FAIL exit=<code>` (a workqueue thread's as `wq_fail=<n>`).

use core::arch::asm;
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

use tirol_kevent_ext::abi::{self, errno::*, Kev, KEVENT64_SIZE, KEVENT_QOS_SIZE};

use crate::harness;

pub struct Case {
    pub name: &'static str,
    pub main: extern "C" fn(u64) -> !,
    /// The kernel prints whether idle used wfi.
    pub show_idle: bool,
}

pub const CASES: &[Case] = &[
    Case {
        name: "mach_source",
        main: u_mach_source,
        show_idle: false,
    },
    Case {
        name: "dispatch_after",
        main: u_dispatch_after,
        show_idle: true,
    },
    Case {
        name: "timer_workloop",
        main: u_timer_workloop,
        show_idle: false,
    },
    Case {
        name: "read_source",
        main: u_read_source,
        show_idle: false,
    },
    Case {
        name: "user",
        main: u_user,
        show_idle: false,
    },
    Case {
        name: "unsupported",
        main: u_unsupported,
        show_idle: false,
    },
];

// ---- calls -----------------------------------------------------------------

/// Darwin BSD call: `svc #0x80`, number in x16, carry set on error.
#[inline(always)]
fn darwin(n: u64, a: [u64; 8]) -> Result<(u64, u64), i32> {
    let (r0, r1, c): (u64, u64, u64);
    // SAFETY: system call; the kernel changes only x0, x1 and NZCV, and reads
    // or writes only the buffers passed in (asm is not `nomem`).
    unsafe {
        asm!("svc #0x80", "cset {c}, cs",
             c = lateout(reg) c,
             inlateout("x0") a[0] => r0, inlateout("x1") a[1] => r1,
             in("x2") a[2], in("x3") a[3], in("x4") a[4], in("x5") a[5],
             in("x6") a[6], in("x7") a[7],
             in("x16") n, options(nostack));
    }
    if c != 0 {
        Err(r0 as i32)
    } else {
        Ok((r0, r1))
    }
}

/// Harness call (not Darwin): `svc #0`, selector in x16, results in x0, x1.
#[inline(always)]
fn hcall(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> (u64, u64) {
    let (r0, r1);
    // SAFETY: harness call; the kernel changes only x0 and x1, and reads or
    // writes only the buffers passed in.
    unsafe {
        asm!("svc #0", inlateout("x0") a0 => r0, inlateout("x1") a1 => r1,
             in("x2") a2, in("x3") a3, in("x16") n, options(nostack));
    }
    (r0, r1)
}

fn spawn(f: extern "C" fn(u64) -> !, arg: u64) -> u64 {
    hcall(harness::SPAWN, f as usize as u64, arg, 0, 0).0
}
fn join(t: u64) -> u64 {
    hcall(harness::JOIN, t, 0, 0, 0).0
}
fn exit_thread(v: u64) -> ! {
    hcall(harness::EXIT, v, 0, 0, 0);
    // SAFETY: not reached; if the kernel returned, fault.
    unsafe { asm!("udf #0x404", options(noreturn)) }
}
/// Darwin `exit(rval)` (BSD 1, served through B02's decoder).
fn exit_process(code: u64) -> ! {
    let _ = darwin(1, [code, 0, 0, 0, 0, 0, 0, 0]);
    // SAFETY: as above.
    unsafe { asm!("udf #0x404", options(noreturn)) }
}

/// Workqueue thread entry: `(kind, id, events, n)`.
type WqEntry = extern "C" fn(u64, u64, u64, u64) -> !;
const WQ_KIND_WORKQ: u64 = 1;
const WQ_KIND_WORKLOOP: u64 = 2;

fn wq_register(f: WqEntry) {
    hcall(harness::WQ_REGISTER, f as usize as u64, 0, 0, 0);
}
fn wq_wait(n: u64) -> u64 {
    hcall(harness::WQ_WAIT, n, 0, 0, 0).0
}
/// Mach trap (`svc #0x80`, x16 = -n, result in x0, carry not used).
#[inline(always)]
fn mach_trap(n: u32, a: [u64; 6]) -> u64 {
    let r0: u64;
    // SAFETY: Mach trap; the kernel changes only x0, and reads or writes only
    // the buffers passed in.
    unsafe {
        asm!("svc #0x80",
             inlateout("x0") a[0] => r0, in("x1") a[1], in("x2") a[2],
             in("x3") a[3], in("x4") a[4], in("x5") a[5],
             in("x16") -(i64::from(n)) as u64, options(nostack));
    }
    r0
}
const MACH_REPLY_PORT: u32 = 26;
const TASK_SELF: u32 = 28;
const PORT_DEALLOCATE: u32 = 18;
const PORT_MOD_REFS: u32 = 19;
const MACH_MSG: u32 = 31;
const MACH_SEND_MSG: u64 = 0x1;
const MACH_RCV_MSG: u64 = 0x2;
const MACH_RCV_TIMEOUT: u64 = 0x100;
const MACH_MSG_TYPE_MAKE_SEND: u32 = 20;
const MACH_PORT_RIGHT_RECEIVE: u64 = 1;

/// `mach_reply_port()`: a new receive right, or MACH_PORT_NULL (mapped to
/// u64::MAX as the cases expect).
fn port_alloc() -> u64 {
    match mach_trap(MACH_REPLY_PORT, [0; 6]) {
        0 => u64::MAX,
        n => n,
    }
}
/// `mach_msg(SEND_MSG)` of a simple message: MAKE_SEND to `name`, msgh_id
/// `id`, `data` inline.
fn port_send(name: u64, id: u32, data: &[u8]) -> u64 {
    let mut m = [0u8; 24 + 64];
    let size = 24 + data.len();
    if size > m.len() {
        return 0x1000_0002; // MACH_SEND_INVALID_DATA
    }
    m[0..4].copy_from_slice(&MACH_MSG_TYPE_MAKE_SEND.to_le_bytes());
    m[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    m[8..12].copy_from_slice(&(name as u32).to_le_bytes());
    m[20..24].copy_from_slice(&id.to_le_bytes());
    m[24..size].copy_from_slice(data);
    mach_trap(
        MACH_MSG,
        [m.as_ptr() as u64, MACH_SEND_MSG, size as u64, 0, 0, 0],
    )
}
/// `mach_msg(RCV_MSG|RCV_TIMEOUT, timeout 0)`: (return code, received size
/// including the trailer).
fn port_recv(name: u64, buf: &mut [u8]) -> (u64, u64) {
    let kr = mach_trap(
        MACH_MSG,
        [
            buf.as_mut_ptr() as u64,
            MACH_RCV_MSG | MACH_RCV_TIMEOUT,
            0,
            buf.len() as u64,
            name,
            0,
        ],
    );
    if kr != 0 {
        return (kr, 0);
    }
    let size = u64::from(u32at(buf, 4));
    if size as usize + 8 > buf.len() {
        return (kr, size);
    }
    let trailer = u64::from(u32at(buf, size as usize + 4));
    (kr, size + trailer)
}
/// Drop the receive right: `mach_port_mod_refs(mach_task_self(), name,
/// MACH_PORT_RIGHT_RECEIVE, -1)`, then release the task-self reference.
fn port_destroy(name: u64) -> u64 {
    let me = mach_trap(TASK_SELF, [0; 6]);
    let kr = mach_trap(
        PORT_MOD_REFS,
        [me, name, MACH_PORT_RIGHT_RECEIVE, u64::from(u32::MAX), 0, 0],
    );
    let kd = mach_trap(PORT_DEALLOCATE, [me, me, 0, 0, 0, 0]);
    if kr != 0 {
        kr
    } else {
        kd
    }
}

struct Line {
    b: [u8; 160],
    n: usize,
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
fn print(stat: bool, args: fmt::Arguments<'_>) {
    let mut l = Line { b: [0; 160], n: 0 };
    let _ = l.write_fmt(args);
    hcall(
        harness::PRINT,
        l.b.as_ptr() as u64,
        l.n as u64,
        stat as u64,
        0,
    );
}
macro_rules! check {
    ($($t:tt)*) => { print(false, format_args!($($t)*)) };
}
macro_rules! stat {
    ($($t:tt)*) => { print(true, format_args!($($t)*)) };
}

/// Err(code) unless `c`.
fn need(c: bool, code: u64) -> Result<(), u64> {
    if c {
        Ok(())
    } else {
        Err(code)
    }
}

fn pipe() -> Result<(i32, i32), i32> {
    darwin(42, [0; 8]).map(|(r, w)| (r as i32, w as i32))
}
fn kqueue() -> Result<i32, i32> {
    darwin(tirol_events::abi::SYS_KQUEUE, [0; 8]).map(|(fd, _)| fd as i32)
}
fn close(fd: i32) -> Result<(), i32> {
    darwin(6, [fd as u64, 0, 0, 0, 0, 0, 0, 0]).map(|_| ())
}
fn read(fd: i32, buf: &mut [u8]) -> Result<usize, i32> {
    let a = [
        fd as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
        0,
        0,
        0,
        0,
        0,
    ];
    darwin(3, a).map(|(n, _)| n as usize)
}
fn write(fd: i32, buf: &[u8]) -> Result<usize, i32> {
    let a = [
        fd as u64,
        buf.as_ptr() as u64,
        buf.len() as u64,
        0,
        0,
        0,
        0,
        0,
    ];
    darwin(4, a).map(|(n, _)| n as usize)
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Raw64([u8; KEVENT64_SIZE]);
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct RawQos([u8; KEVENT_QOS_SIZE]);

const LIST: usize = 4;

/// `kevent64(kq, changes, n, out, n, flags, timeout)`; timeout None is NULL
/// (forever).
fn kevent64(
    kq: i32,
    changes: &[Kev],
    out: &mut [Kev],
    flags: u32,
    timeout: Option<(i64, i64)>,
) -> Result<usize, i32> {
    let mut ch = [Raw64([0; KEVENT64_SIZE]); LIST];
    let mut ev = [Raw64([0; KEVENT64_SIZE]); LIST];
    for (r, c) in ch.iter_mut().zip(changes) {
        r.0 = c.encode64();
    }
    #[repr(C, align(8))]
    struct Ts([i64; 2]);
    let ts = timeout.map(|(s, n)| Ts([s, n]));
    let tsp = ts.as_ref().map_or(0, |t| t as *const Ts as u64);
    let n = darwin(
        abi::SYS_KEVENT64,
        [
            kq as u64,
            ch.as_ptr() as u64,
            changes.len().min(LIST) as u64,
            ev.as_mut_ptr() as u64,
            out.len().min(LIST) as u64,
            u64::from(flags),
            tsp,
            0,
        ],
    )?
    .0 as usize;
    for (o, r) in out.iter_mut().zip(&ev[..n.min(LIST)]) {
        *o = Kev::decode64(&r.0);
    }
    Ok(n)
}

/// `kevent_qos(kq, ...)` (nr 374) or `kevent_id(id, ...)` (nr 375), with no
/// data_out buffer.
fn kqos(
    nr: u64,
    kq_or_id: u64,
    changes: &[Kev],
    out: &mut [Kev],
    flags: u32,
) -> Result<usize, i32> {
    let mut ch = [RawQos([0; KEVENT_QOS_SIZE]); LIST];
    let mut ev = [RawQos([0; KEVENT_QOS_SIZE]); LIST];
    for (r, c) in ch.iter_mut().zip(changes) {
        r.0 = c.encode_qos();
    }
    let n = darwin(
        nr,
        [
            kq_or_id,
            ch.as_ptr() as u64,
            changes.len().min(LIST) as u64,
            ev.as_mut_ptr() as u64,
            out.len().min(LIST) as u64,
            0,
            0,
            u64::from(flags),
        ],
    )?
    .0 as usize;
    for (o, r) in out.iter_mut().zip(&ev[..n.min(LIST)]) {
        *o = Kev::decode_qos(&r.0);
    }
    Ok(n)
}
fn kevent_qos(kq: i32, changes: &[Kev], out: &mut [Kev], flags: u32) -> Result<usize, i32> {
    kqos(abi::SYS_KEVENT_QOS, kq as i64 as u64, changes, out, flags)
}
fn kevent_id(id: u64, changes: &[Kev], out: &mut [Kev], flags: u32) -> Result<usize, i32> {
    kqos(abi::SYS_KEVENT_ID, id, changes, out, flags)
}

/// Events a workqueue thread was started with.
fn wq_events(evs: u64, n: u64) -> ([Kev; LIST], usize) {
    let mut out = [Kev::default(); LIST];
    let n = (n as usize).min(LIST);
    for (i, o) in out[..n].iter_mut().enumerate() {
        let mut b = [0u8; KEVENT_QOS_SIZE];
        for (j, x) in b.iter_mut().enumerate() {
            // SAFETY: the kernel put `n` kevent_qos_s records at `evs`, on
            // top of this thread's own stack.
            *x = unsafe { read_volatile((evs as usize + i * KEVENT_QOS_SIZE + j) as *const u8) };
        }
        *o = Kev::decode_qos(&b);
    }
    (out, n)
}

fn counter() -> u64 {
    let v: u64;
    // SAFETY: EL0 counter read, enabled by CNTKCTL_EL1.EL0PCTEN.
    unsafe { asm!("isb", "mrs {}, cntpct_el0", out(reg) v, options(nostack)) };
    v
}
fn cntfrq() -> u64 {
    let v: u64;
    // SAFETY: EL0 read of CNTFRQ_EL0, enabled by CNTKCTL_EL1.
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) v, options(nostack)) };
    v.max(1)
}
/// ns of the physical counter: the kernel's clock.
fn now_ns() -> u64 {
    (counter() as u128 * 1_000_000_000 / cntfrq() as u128) as u64
}

/// The Mach timebase the guest publishes: ns = ticks * 125 / 3 (24 MHz, as
/// Apple silicon), over the same clock as the kernel's.
const TB_NUMER: u64 = 125;
const TB_DENOM: u64 = 3;

/// `mach_absolute_time()`: the physical counter in the 125/3 timebase.
fn mach_now() -> u64 {
    now_ns() * TB_DENOM / TB_NUMER
}
fn ms_to_mach(ms: u64) -> u64 {
    ms * 1_000_000 * TB_DENOM / TB_NUMER
}

fn ename(e: i32) -> &'static str {
    match e {
        EBADF => "EBADF",
        EINVAL => "EINVAL",
        ENOTSUP => "ENOTSUP",
        ENOSYS => "ENOSYS",
        ENOENT => "ENOENT",
        _ => "E?",
    }
}

// ---- shared memory of the process ------------------------------------------

static mut SHARED: [u64; 16] = [0; 16];

fn rd(i: usize) -> u64 {
    // SAFETY: aligned word of a static array; one vCPU, threads switch only
    // in the kernel.
    unsafe { read_volatile(addr_of_mut!(SHARED[i])) }
}
fn wr(i: usize, v: u64) {
    // SAFETY: as above.
    unsafe { write_volatile(addr_of_mut!(SHARED[i]), v) }
}

/// Message buffer for the direct receive: written by the kernel.
static mut RBUF: [u8; 64] = [0; 64];

fn rbuf_addr() -> u64 {
    addr_of_mut!(RBUF) as u64
}
fn rbuf() -> [u8; 64] {
    let mut b = [0u8; 64];
    for (i, x) in b.iter_mut().enumerate() {
        // SAFETY: bytes of a static the kernel writes while this thread is
        // in a call; read after the call returned.
        *x = unsafe { read_volatile((rbuf_addr() as usize + i) as *const u8) };
    }
    b
}

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

// ---- 1: mach_source ----------------------------------------------------------

const S_KQ: usize = 0;
const S_PORT: usize = 1;
/// Set by the sender just before it sends: the receiver checks it after it
/// wakes, so it knows it blocked before the message existed.
const S_SENT: usize = 2;

const MSG1: &[u8; 8] = b"k04-ping";
const MSG2: &[u8; 8] = b"k04-pong";
const ID1: u32 = 0x4b04;
const ID2: u32 = 0x4b05;
/// A received simple message: 24-byte header, 8 bytes of body, 8-byte
/// trailer.
const RCV_SIZE: u64 = 40;

fn machport(port: u64, flags: u16, fflags: u32, ext: [u64; 4]) -> Kev {
    Kev {
        ident: port,
        filter: abi::EVFILT_MACHPORT,
        flags,
        fflags,
        ext,
        ..Kev::default()
    }
}

/// Receiver, round 1: register EVFILT_MACHPORT and wait in the same
/// kevent64 (NULL timeout); then receive with the harness call.
fn ms_round1(kq: i32, port: u64) -> Result<(), u64> {
    let ch = [machport(port, abi::EV_ADD | abi::EV_DISPATCH, 0, [0; 4])];
    let mut out = [Kev::default()];
    let n = kevent64(kq, &ch, &mut out, 0, None).map_err(|_| 10u64)?;
    need(rd(S_SENT) == 1, 11)?;
    need(n == 1, 12)?;
    let e = out[0];
    need(e.ident == port && e.filter == abi::EVFILT_MACHPORT, 13)?;
    check!(
        "CHECK mach_source round=1 kevent64 woke n={n} filter={} data={} flags={:#x} fflags={:#x}",
        e.filter,
        e.data,
        e.flags,
        e.fflags
    );
    need(
        e.data == 1 && e.fflags == 0 && e.flags == abi::EV_DISPATCH,
        14,
    )?;
    let mut b = [0u8; 64];
    let (kr, sz) = port_recv(port, &mut b);
    need(kr == 0 && sz == RCV_SIZE, 15)?;
    need(u32at(&b, 20) == ID1 && &b[24..32] == MSG1, 16)?;
    check!(
        "CHECK mach_source round=1 received kr={kr} size={sz} id={:#x} body={}",
        u32at(&b, 20),
        core::str::from_utf8(&b[24..32]).unwrap_or("?")
    );
    Ok(())
}

/// Receiver, round 2: re-arm the (dispatch-disabled) knote with
/// MACH_RCV_MSG into RBUF and wait; the message arrives in the event.
fn ms_round2(kq: i32, port: u64) -> Result<(), u64> {
    let ch = [machport(
        port,
        abi::EV_ADD | abi::EV_ENABLE | abi::EV_DISPATCH,
        abi::MACH_RCV_MSG,
        [rbuf_addr(), 64, 0, 0],
    )];
    let mut out = [Kev::default()];
    let n = kevent64(kq, &ch, &mut out, 0, None).map_err(|_| 20u64)?;
    need(rd(S_SENT) == 2, 21)?;
    need(n == 1, 22)?;
    let e = out[0];
    need(e.ident == port && e.filter == abi::EVFILT_MACHPORT, 23)?;
    let b = rbuf();
    check!(
        "CHECK mach_source round=2 kevent64 woke n={n} fflags(kr)={:#x} data={} ext0=rbuf:{} ext1={} id={:#x} body={}",
        e.fflags,
        e.data,
        e.ext[0] == rbuf_addr(),
        e.ext[1],
        u32at(&b, 20),
        core::str::from_utf8(&b[24..32]).unwrap_or("?")
    );
    need(e.fflags == 0 && e.data == 0, 24)?;
    need(e.ext[0] == rbuf_addr() && e.ext[1] == RCV_SIZE, 25)?;
    need(u32at(&b, 20) == ID2 && &b[24..32] == MSG2, 26)?;
    // The direct receive dequeued it.
    let mut x = [0u8; 64];
    let (kr, _) = port_recv(port, &mut x);
    need(kr == 0x1000_4003, 27)?;
    Ok(())
}

extern "C" fn ms_receiver(round: u64) -> ! {
    let (kq, port) = (rd(S_KQ) as i32, rd(S_PORT));
    let r = if round == 1 {
        ms_round1(kq, port)
    } else {
        ms_round2(kq, port)
    };
    exit_thread(r.err().unwrap_or(0))
}

extern "C" fn ms_sender(round: u64) -> ! {
    let port = rd(S_PORT);
    let (id, body) = if round == 1 { (ID1, MSG1) } else { (ID2, MSG2) };
    wr(S_SENT, round);
    let kr = port_send(port, id, body);
    exit_thread(if kr == 0 { 0 } else { 30 })
}

extern "C" fn u_mach_source(_: u64) -> ! {
    let Ok(kq) = kqueue() else { exit_process(1) };
    let port = port_alloc();
    if port == u64::MAX {
        exit_process(2);
    }
    wr(S_KQ, kq as u64);
    wr(S_PORT, port);
    for round in 1..=2u64 {
        // FIFO: the receiver runs (and blocks) before the sender sends.
        let a = spawn(ms_receiver, round);
        let b = spawn(ms_sender, round);
        let ra = join(a);
        let rb = join(b);
        if ra != 0 {
            exit_process(ra);
        }
        if rb != 0 {
            exit_process(rb);
        }
    }
    let del = [machport(port, abi::EV_DELETE, 0, [0; 4])];
    if kevent64(kq, &del, &mut [], 0, None) != Ok(0) {
        exit_process(3);
    }
    if port_destroy(port) != 0 {
        exit_process(4);
    }
    if close(kq).is_err() {
        exit_process(5);
    }
    exit_process(0)
}

// ---- 2: dispatch_after ---------------------------------------------------------

const DA_IDENT: u64 = 0xda01;
const DA_UDATA: u64 = 0xd15a_7c40;
const S_DEADLINE: usize = 3;

fn da_service(kind: u64, evs: u64, n: u64) -> Result<(), u64> {
    let now = now_ns();
    let (e, n) = wq_events(evs, n);
    need(kind == WQ_KIND_WORKQ && n == 1, 40)?;
    let e = e[0];
    let dl = rd(S_DEADLINE);
    let due = abi::mach_to_ns(dl, TB_NUMER as u32, TB_DENOM as u32);
    check!(
        "CHECK dispatch_after workq thread kind=workq n={n} ident={:#x} filter={} udata={:#x} data={} flags={:#x} after_deadline={}",
        e.ident,
        e.filter,
        e.udata,
        e.data,
        e.flags,
        now >= due
    );
    stat!("dispatch_after late_us={}", now.saturating_sub(due) / 1000);
    need(e.ident == DA_IDENT && e.filter == abi::EVFILT_TIMER, 41)?;
    need(e.udata == DA_UDATA && e.data == 1, 42)?;
    need(e.flags == abi::EV_ONESHOT | abi::EV_UDATA_SPECIFIC, 43)?;
    need(now >= due, 44)
}

extern "C" fn da_wq(kind: u64, _id: u64, evs: u64, n: u64) -> ! {
    exit_thread(da_service(kind, evs, n).err().unwrap_or(0))
}

extern "C" fn u_dispatch_after(_: u64) -> ! {
    wq_register(da_wq);
    let dl = mach_now() + ms_to_mach(10);
    wr(S_DEADLINE, dl);
    let ch = [Kev {
        ident: DA_IDENT,
        filter: abi::EVFILT_TIMER,
        flags: abi::EV_ADD | abi::EV_ONESHOT | abi::EV_UDATA_SPECIFIC,
        fflags: abi::NOTE_ABSOLUTE | abi::NOTE_MACHTIME | abi::NOTE_LEEWAY,
        data: dl as i64,
        udata: DA_UDATA,
        ext: [0, ms_to_mach(1), 0, 0],
        ..Kev::default()
    }];
    let t0 = now_ns();
    let r = kevent_qos(
        -1,
        &ch,
        &mut [Kev::default()],
        abi::KEVENT_FLAG_WORKQ | abi::KEVENT_FLAG_ERROR_EVENTS,
    );
    let t1 = now_ns();
    let due = abi::mach_to_ns(dl, TB_NUMER as u32, TB_DENOM as u32);
    check!(
        "CHECK dispatch_after kevent_qos(-1, WORKQ) = {:?} returned_before_deadline={}",
        r,
        t1 < due
    );
    stat!("dispatch_after call_us={}", (t1 - t0) / 1000);
    if r != Ok(0) {
        exit_process(1);
    }
    if t1 >= due {
        exit_process(2);
    }
    let done = wq_wait(1);
    check!("CHECK dispatch_after workq threads done={done}");
    exit_process(if done == 1 { 0 } else { 3 })
}

// ---- 3: timer_workloop -----------------------------------------------------------

const WLID: u64 = 0x0000_0b0b_1000_0001;
const TW_IDENT: u64 = 0x71;
const TW_PERIOD_MS: i64 = 2;
const TW_FIRINGS: u64 = 3;
const S_DELIVERIES: usize = 4;
const S_EXPIRATIONS: usize = 5;

fn tw_timer(flags: u16) -> Kev {
    Kev {
        ident: TW_IDENT,
        filter: abi::EVFILT_TIMER,
        flags,
        data: TW_PERIOD_MS,
        ..Kev::default()
    }
}

fn tw_service(kind: u64, id: u64, evs: u64, n: u64) -> Result<(), u64> {
    let (e, n) = wq_events(evs, n);
    need(kind == WQ_KIND_WORKLOOP && id == WLID && n == 1, 50)?;
    let e = e[0];
    need(
        e.ident == TW_IDENT && e.filter == abi::EVFILT_TIMER && e.data >= 1,
        51,
    )?;
    let k = rd(S_DELIVERIES) + 1;
    wr(S_DELIVERIES, k);
    wr(S_EXPIRATIONS, rd(S_EXPIRATIONS) + e.data as u64);
    check!(
        "CHECK timer_workloop delivery={k} kind=workloop id={:#x} ident={:#x} filter={} expirations>=1:{}",
        id,
        e.ident,
        e.filter,
        e.data >= 1
    );
    if k == TW_FIRINGS {
        let r = kevent_id(
            WLID,
            &[tw_timer(abi::EV_DELETE)],
            &mut [],
            abi::KEVENT_FLAG_WORKLOOP,
        );
        check!("CHECK timer_workloop EV_DELETE from delivery={k} = {r:?}");
        need(r == Ok(0), 52)?;
    }
    need(k <= TW_FIRINGS, 53)
}

extern "C" fn tw_wq(kind: u64, id: u64, evs: u64, n: u64) -> ! {
    exit_thread(tw_service(kind, id, evs, n).err().unwrap_or(0))
}

extern "C" fn u_timer_workloop(_: u64) -> ! {
    wq_register(tw_wq);
    let r = kevent_id(
        WLID,
        &[tw_timer(abi::EV_ADD)],
        &mut [Kev::default()],
        abi::KEVENT_FLAG_WORKLOOP | abi::KEVENT_FLAG_ERROR_EVENTS,
    );
    check!("CHECK timer_workloop kevent_id(add 2 ms repeating timer) = {r:?}");
    if r != Ok(0) {
        exit_process(1);
    }
    let done = wq_wait(TW_FIRINGS);
    // The workloop has no knotes and no request left: it is gone.
    let r = kevent_id(
        WLID,
        &[],
        &mut [],
        abi::KEVENT_FLAG_WORKLOOP | abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST,
    );
    check!(
        "CHECK timer_workloop done={done} deliveries={} kevent_id(MUST_EXIST) = {}",
        rd(S_DELIVERIES),
        match r {
            Ok(n) =>
                if n == 0 {
                    "Ok(0)"
                } else {
                    "Ok(n)"
                },
            Err(e) => ename(e),
        }
    );
    stat!("timer_workloop expirations={}", rd(S_EXPIRATIONS));
    if done != TW_FIRINGS || rd(S_DELIVERIES) != TW_FIRINGS {
        exit_process(2);
    }
    exit_process(if r == Err(ENOENT) { 0 } else { 3 })
}

// ---- 4: read_source ---------------------------------------------------------------

const RS_MSG: &[u8; 12] = b"hello, k04!\n";
const RS_UDATA: u64 = 0x5ead;
const S_RFD: usize = 6;
const S_WFD: usize = 7;

fn rs_read(flags: u16) -> Kev {
    Kev {
        ident: rd(S_RFD),
        filter: abi::EVFILT_READ,
        flags,
        udata: RS_UDATA,
        ..Kev::default()
    }
}

fn rs_service(kind: u64, evs: u64, n: u64) -> Result<(), u64> {
    let (e, n) = wq_events(evs, n);
    need(kind == WQ_KIND_WORKQ && n == 1, 60)?;
    let e = e[0];
    check!(
        "CHECK read_source workq thread n={n} filter={} ident=rfd:{} udata={:#x} data={} flags={:#x}",
        e.filter,
        e.ident == rd(S_RFD),
        e.udata,
        e.data,
        e.flags
    );
    need(e.filter == abi::EVFILT_READ && e.ident == rd(S_RFD), 61)?;
    need(e.udata == RS_UDATA && e.data == RS_MSG.len() as i64, 62)?;
    let mut b = [0u8; 32];
    let got = read(rd(S_RFD) as i32, &mut b).map_err(|_| 63u64)?;
    need(got == RS_MSG.len() && &b[..got] == RS_MSG, 64)?;
    let r = kevent_qos(
        -1,
        &[rs_read(abi::EV_DELETE | abi::EV_UDATA_SPECIFIC)],
        &mut [],
        abi::KEVENT_FLAG_WORKQ,
    );
    need(r == Ok(0), 65)
}

extern "C" fn rs_wq(kind: u64, _id: u64, evs: u64, n: u64) -> ! {
    exit_thread(rs_service(kind, evs, n).err().unwrap_or(0))
}

extern "C" fn rs_writer(_: u64) -> ! {
    let r = write(rd(S_WFD) as i32, RS_MSG);
    exit_thread(if r == Ok(RS_MSG.len()) { 0 } else { 70 })
}

extern "C" fn u_read_source(_: u64) -> ! {
    let Ok((r, w)) = pipe() else { exit_process(1) };
    wr(S_RFD, r as u64);
    wr(S_WFD, w as u64);
    wq_register(rs_wq);
    let add = rs_read(abi::EV_ADD | abi::EV_DISPATCH | abi::EV_UDATA_SPECIFIC);
    let res = kevent_qos(
        -1,
        &[add],
        &mut [Kev::default()],
        abi::KEVENT_FLAG_WORKQ | abi::KEVENT_FLAG_ERROR_EVENTS,
    );
    check!("CHECK read_source kevent_qos(-1, WORKQ, add EVFILT_READ) = {res:?}");
    if res != Ok(0) {
        exit_process(2);
    }
    let b = spawn(rs_writer, 0);
    let done = wq_wait(1);
    let rb = join(b);
    check!("CHECK read_source writer={rb} workq threads done={done}");
    if rb != 0 || done != 1 {
        exit_process(3);
    }
    if close(r).is_err() || close(w).is_err() {
        exit_process(4);
    }
    exit_process(0)
}

// ---- 5: user --------------------------------------------------------------------

const U_IDENT: u64 = 7;
const U_FFLAGS: u32 = 0x123;
const S_UKQ: usize = 8;
const S_TRIGGERED: usize = 9;

fn user_ev(flags: u16, fflags: u32) -> Kev {
    Kev {
        ident: U_IDENT,
        filter: abi::EVFILT_USER,
        flags,
        fflags,
        ..Kev::default()
    }
}

extern "C" fn u_waiter(_: u64) -> ! {
    let mut out = [Kev::default()];
    let r = kevent_qos(rd(S_UKQ) as i32, &[], &mut out, 0);
    let e = out[0];
    check!(
        "CHECK user kevent_qos woke = {r:?} after_trigger={} ident={} filter={} fflags={:#x} flags={:#x}",
        rd(S_TRIGGERED) == 1,
        e.ident,
        e.filter,
        e.fflags,
        e.flags
    );
    let ok = r == Ok(1)
        && rd(S_TRIGGERED) == 1
        && e.ident == U_IDENT
        && e.filter == abi::EVFILT_USER
        && e.fflags == U_FFLAGS
        && e.flags == abi::EV_CLEAR;
    exit_thread(if ok { 0 } else { 80 })
}

extern "C" fn u_trigger(_: u64) -> ! {
    wr(S_TRIGGERED, 1);
    let ch = [user_ev(0, abi::NOTE_TRIGGER | abi::NOTE_FFCOPY | U_FFLAGS)];
    let r = kevent_qos(rd(S_UKQ) as i32, &ch, &mut [], 0);
    exit_thread(if r == Ok(0) { 0 } else { 81 })
}

extern "C" fn u_user(_: u64) -> ! {
    let Ok(kq) = kqueue() else { exit_process(1) };
    wr(S_UKQ, kq as u64);
    if kevent_qos(kq, &[user_ev(abi::EV_ADD | abi::EV_CLEAR, 0)], &mut [], 0) != Ok(0) {
        exit_process(2);
    }
    // FIFO: the waiter blocks before the trigger runs.
    let a = spawn(u_waiter, 0);
    let b = spawn(u_trigger, 0);
    let ra = join(a);
    let rb = join(b);
    if ra != 0 {
        exit_process(ra);
    }
    if rb != 0 {
        exit_process(rb);
    }
    if kevent_qos(kq, &[user_ev(abi::EV_DELETE, 0)], &mut [], 0) != Ok(0) {
        exit_process(3);
    }
    if close(kq).is_err() {
        exit_process(4);
    }
    exit_process(0)
}

// ---- 6: unsupported -----------------------------------------------------------------

fn show(r: Result<usize, i32>) -> &'static str {
    match r {
        Ok(_) => "Ok",
        Err(e) => ename(e),
    }
}

extern "C" fn u_unsupported(_: u64) -> ! {
    let mut bad = 0;
    // KEVENT_FLAG_STACK_DATA on a workq call.
    let r = kevent_qos(
        -1,
        &[],
        &mut [],
        abi::KEVENT_FLAG_WORKQ | abi::KEVENT_FLAG_STACK_DATA,
    );
    check!(
        "CHECK unsupported kevent_qos(WORKQ|STACK_DATA) = {}",
        show(r)
    );
    bad |= u64::from(r != Err(ENOTSUP));
    // KEVENT_FLAG_PARKING on a workloop call.
    let r = kevent_id(
        0x77,
        &[],
        &mut [],
        abi::KEVENT_FLAG_WORKLOOP | abi::KEVENT_FLAG_PARKING,
    );
    check!(
        "CHECK unsupported kevent_id(WORKLOOP|PARKING) = {}",
        show(r)
    );
    bad |= u64::from(r != Err(ENOTSUP)) << 1;
    // An EVFILT_WORKLOOP knote.
    let wl = Kev {
        ident: 1,
        filter: abi::EVFILT_WORKLOOP,
        flags: abi::EV_ADD,
        ..Kev::default()
    };
    let r = kevent_id(0x77, &[wl], &mut [], abi::KEVENT_FLAG_WORKLOOP);
    check!("CHECK unsupported kevent_id(EVFILT_WORKLOOP) = {}", show(r));
    bad |= u64::from(r != Err(ENOTSUP)) << 2;
    // MACH_RCV_MSG into the stack data buffer (ext[0] == 0).
    let Ok(kq) = kqueue() else { exit_process(100) };
    let port = port_alloc();
    let ch = [machport(
        port,
        abi::EV_ADD,
        abi::MACH_RCV_MSG,
        [0, 64, 0, 0],
    )];
    let r = kevent64(kq, &ch, &mut [], 0, None);
    check!(
        "CHECK unsupported kevent64(MACHPORT MACH_RCV_MSG ext0=0) = {}",
        show(r)
    );
    bad |= u64::from(r != Err(ENOTSUP)) << 3;
    if port_destroy(port) != 0 || close(kq).is_err() {
        exit_process(101);
    }
    exit_process(if bad == 0 { 0 } else { 10 + bad })
}
