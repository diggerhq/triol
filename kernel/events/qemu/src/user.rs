//! EL0 side: the cases. Everything here runs at EL0 and talks to the kernel
//! only through `svc` (Darwin calls on `svc #0x80`, harness calls on
//! `svc #0`) and through the process's shared memory (`SHARED`). It never
//! touches the console or kernel state.
//!
//! In every case the tasks are threads of one process: they share the
//! descriptor table, the kqueues and memory. Thread 0 ("M", the case main)
//! spawns the others ("A", "B"). F03's scheduler runs cooperatively here, so a
//! spawned thread first runs when the spawner blocks or exits; the cases rely
//! on that to make the interleaving exact.
//!
//! Deterministic results are printed as `CHECK` lines; timing numbers as
//! `STAT` lines (not compared). A failed check ends the process with a
//! distinct nonzero code, which the kernel reports as `FAIL exit=<code>`.

use core::arch::asm;
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

use tirol_events::abi::{self, errno::*, KEvent, PollFd, KEVENT_SIZE, POLLFD_SIZE};

use crate::harness;

pub struct Case {
    pub name: &'static str,
    pub main: extern "C" fn(u64) -> !,
    /// The kernel prints the wake order and per-thread rewaits.
    pub show_wakes: bool,
    /// The kernel prints whether idle used wfi and rewaits stayed bounded.
    pub show_idle: bool,
}

pub const NAMES: [&str; 3] = ["M", "A", "B"];

pub const CASES: &[Case] = &[
    Case {
        name: "pingpong",
        main: u_pingpong,
        show_wakes: false,
        show_idle: false,
    },
    Case {
        name: "poll",
        main: u_poll,
        show_wakes: false,
        show_idle: false,
    },
    Case {
        name: "timeout",
        main: u_timeout,
        show_wakes: false,
        show_idle: true,
    },
    Case {
        name: "close_race",
        main: u_close_race,
        show_wakes: false,
        show_idle: false,
    },
    Case {
        name: "reuse",
        main: u_reuse,
        show_wakes: false,
        show_idle: false,
    },
    Case {
        name: "file",
        main: u_file,
        show_wakes: false,
        show_idle: false,
    },
    Case {
        name: "order",
        main: u_order,
        show_wakes: true,
        show_idle: false,
    },
    Case {
        name: "unsupported",
        main: u_unsupported,
        show_wakes: false,
        show_idle: false,
    },
];

// ---- calls -----------------------------------------------------------------

/// Darwin BSD call: `svc #0x80`, number in x16, carry set on error.
#[inline(always)]
fn darwin(n: u64, a: [u64; 6]) -> Result<(u64, u64), i32> {
    let (r0, r1, c): (u64, u64, u64);
    // SAFETY: system call; the kernel changes only x0, x1 and NZCV, and reads
    // or writes only the buffers passed in (asm is not `nomem`).
    unsafe {
        asm!("svc #0x80", "cset {c}, cs",
             c = lateout(reg) c,
             inlateout("x0") a[0] => r0, inlateout("x1") a[1] => r1,
             in("x2") a[2], in("x3") a[3], in("x4") a[4], in("x5") a[5],
             in("x16") n, options(nostack));
    }
    if c != 0 {
        Err(r0 as i32)
    } else {
        Ok((r0, r1))
    }
}

/// Harness call (not Darwin): `svc #0`, selector in x16, result in x0.
#[inline(always)]
fn hcall(n: u64, a0: u64, a1: u64, a2: u64) -> u64 {
    let r0;
    // SAFETY: harness call; the kernel changes only x0.
    unsafe {
        asm!("svc #0", inlateout("x0") a0 => r0, in("x1") a1, in("x2") a2,
             in("x16") n, options(nostack));
    }
    r0
}

fn spawn(f: extern "C" fn(u64) -> !, arg: u64) -> u64 {
    hcall(harness::SPAWN, f as usize as u64, arg, 0)
}
fn join(t: u64) -> u64 {
    hcall(harness::JOIN, t, 0, 0)
}
fn exit_thread(v: u64) -> ! {
    hcall(harness::EXIT, v, 0, 0);
    // SAFETY: not reached; if the kernel returned, fault.
    unsafe { asm!("udf #0xf07", options(noreturn)) }
}
fn exit_process(code: u64) -> ! {
    hcall(harness::EXIT_PROCESS, code, 0, 0);
    // SAFETY: as above.
    unsafe { asm!("udf #0xf07", options(noreturn)) }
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
    hcall(harness::PRINT, l.b.as_ptr() as u64, l.n as u64, stat as u64);
}
macro_rules! check {
    ($($t:tt)*) => { print(false, format_args!($($t)*)) };
}
macro_rules! stat {
    ($($t:tt)*) => { print(true, format_args!($($t)*)) };
}

fn pipe() -> Result<(i32, i32), i32> {
    darwin(42, [0; 6]).map(|(r, w)| (r as i32, w as i32))
}
fn kqueue() -> Result<i32, i32> {
    darwin(abi::SYS_KQUEUE, [0; 6]).map(|(fd, _)| fd as i32)
}
fn close(fd: i32) -> Result<(), i32> {
    darwin(6, [fd as u64, 0, 0, 0, 0, 0]).map(|_| ())
}
fn read(fd: i32, buf: &mut [u8]) -> Result<usize, i32> {
    darwin(
        3,
        [
            fd as u64,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
            0,
            0,
            0,
        ],
    )
    .map(|(n, _)| n as usize)
}
fn write(fd: i32, buf: &[u8]) -> Result<usize, i32> {
    darwin(
        4,
        [fd as u64, buf.as_ptr() as u64, buf.len() as u64, 0, 0, 0],
    )
    .map(|(n, _)| n as usize)
}

/// `open(path, flags, mode)` on F01's filesystem; `path` without its NUL.
fn open(path: &[u8], flags: u32) -> Result<i32, i32> {
    let mut p = [0u8; 32];
    p[..path.len()].copy_from_slice(path);
    darwin(5, [p.as_ptr() as u64, flags as u64, 0o644, 0, 0, 0]).map(|(fd, _)| fd as i32)
}
fn lseek(fd: i32, off: i64, whence: i32) -> Result<i64, i32> {
    darwin(199, [fd as u64, off as u64, whence as u64, 0, 0, 0]).map(|(o, _)| o as i64)
}
const O_RDONLY: u32 = 0;
const O_RDWR: u32 = 2;
const O_CREAT: u32 = 0x200;
const O_TRUNC: u32 = 0x400;
const SEEK_END: i32 = 2;

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct RawEv([u8; KEVENT_SIZE]);

/// `kevent(kq, changes, nchanges, out, nevents, timeout)`; `timeout` is
/// `(sec, nsec)` or None for NULL (forever).
fn kevent(
    kq: i32,
    changes: &[KEvent],
    out: &mut [KEvent],
    timeout: Option<(i64, i64)>,
) -> Result<usize, i32> {
    let mut ch = [RawEv([0; KEVENT_SIZE]); 4];
    let mut ev = [RawEv([0; KEVENT_SIZE]); 4];
    for (r, c) in ch.iter_mut().zip(changes) {
        r.0 = c.encode();
    }
    #[repr(C, align(8))]
    struct Ts([i64; 2]);
    let ts = timeout.map(|(s, n)| Ts([s, n]));
    let tsp = ts.as_ref().map_or(0, |t| t as *const Ts as u64);
    let n = darwin(
        abi::SYS_KEVENT,
        [
            kq as u64,
            ch.as_ptr() as u64,
            changes.len().min(4) as u64,
            ev.as_mut_ptr() as u64,
            out.len().min(4) as u64,
            tsp,
        ],
    )?
    .0 as usize;
    for (o, r) in out.iter_mut().zip(&ev[..n.min(4)]) {
        *o = KEvent::decode(&r.0);
    }
    Ok(n)
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct RawPfd([u8; POLLFD_SIZE]);

fn poll(fds: &mut [PollFd], ms: i32) -> Result<usize, i32> {
    let mut raw = [RawPfd([0; POLLFD_SIZE]); 4];
    for (r, p) in raw.iter_mut().zip(fds.iter()) {
        r.0 = p.encode();
    }
    let n = darwin(
        abi::SYS_POLL,
        [
            raw.as_mut_ptr() as u64,
            fds.len().min(4) as u64,
            ms as u64,
            0,
            0,
            0,
        ],
    )?
    .0 as usize;
    for (p, r) in fds.iter_mut().zip(&raw) {
        *p = PollFd::decode(&r.0);
    }
    Ok(n)
}

/// Sleep: `poll(NULL, 0, ms)`.
fn sleep_ms(ms: i32) {
    let _ = poll(&mut [], ms);
}

fn ev(ident: i32, filter: i16, flags: u16) -> KEvent {
    KEvent {
        ident: ident as u64,
        filter,
        flags,
        ..KEvent::default()
    }
}

fn counter() -> u64 {
    let v: u64;
    // SAFETY: EL0 counter read, enabled by CNTKCTL_EL1.EL0PCTEN.
    unsafe { asm!("isb", "mrs {}, cntpct_el0", out(reg) v, options(nostack)) };
    v
}
fn ticks_per_ms() -> u64 {
    let v: u64;
    // SAFETY: EL0 read of CNTFRQ_EL0, enabled by CNTKCTL_EL1.
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) v, options(nostack)) };
    (v / 1000).max(1)
}

fn ename(e: i32) -> &'static str {
    match e {
        EBADF => "EBADF",
        EINVAL => "EINVAL",
        ENOTSUP => "ENOTSUP",
        ENOSYS => "ENOSYS",
        ENOENT => "ENOENT",
        32 => "EPIPE",
        35 => "EAGAIN",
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

// ---- 1, 2: pingpong over two pipes (kevent, then poll) ---------------------

const ROUNDS: u64 = 100;
const MSG: usize = 16;
/// Slots: 0 r1 (to M), 1 w1, 2 r2 (to A), 3 w2, 4 kq of M, 5 kq of A.
const S_R1: usize = 0;
const S_W1: usize = 1;
const S_R2: usize = 2;
const S_W2: usize = 3;
const S_KQ_M: usize = 4;
const S_KQ_A: usize = 5;

fn msg(round: u64, tag: u8) -> [u8; MSG] {
    let mut m = [tag; MSG];
    m[..8].copy_from_slice(&round.to_le_bytes());
    m
}

/// Wait until `fd` is readable, by kevent on `kq` (poll when `kq < 0`).
/// Err(code) on an unexpected result.
fn wait_readable(fd: i32, kq: i32) -> Result<(), u64> {
    if kq >= 0 {
        let mut out = [KEvent::default()];
        match kevent(kq, &[], &mut out, None) {
            Ok(1)
                if out[0].ident == fd as u64
                    && out[0].filter == abi::EVFILT_READ
                    && out[0].data == MSG as i64 =>
            {
                Ok(())
            }
            _ => Err(1),
        }
    } else {
        let mut p = [PollFd {
            fd,
            events: abi::POLLIN,
            revents: 0,
        }];
        match poll(&mut p, -1) {
            Ok(1) if p[0].revents == abi::POLLIN => Ok(()),
            _ => Err(2),
        }
    }
}

fn recv(fd: i32, round: u64, tag: u8) -> Result<(), u64> {
    let mut b = [0u8; MSG];
    match read(fd, &mut b) {
        Ok(MSG) if b == msg(round, tag) => Ok(()),
        Ok(MSG) => Err(3),
        _ => Err(4),
    }
}

fn send(fd: i32, round: u64, tag: u8) -> Result<(), u64> {
    match write(fd, &msg(round, tag)) {
        Ok(MSG) => Ok(()),
        _ => Err(5),
    }
}

/// Task A: send to M, wait, receive M's reply.
extern "C" fn pp_a(use_kevent: u64) -> ! {
    let (r2, w1) = (rd(S_R2) as i32, rd(S_W1) as i32);
    let kq = if use_kevent != 0 {
        rd(S_KQ_A) as i32
    } else {
        -1
    };
    for round in 0..ROUNDS {
        let r = send(w1, round, b'A')
            .and_then(|()| wait_readable(r2, kq))
            .and_then(|()| recv(r2, round, b'M'));
        if let Err(c) = r {
            exit_thread(10 + c);
        }
    }
    exit_thread(0)
}

fn pingpong(use_kevent: bool, name: &str) -> ! {
    let Ok((r1, w1)) = pipe() else {
        exit_process(1)
    };
    let Ok((r2, w2)) = pipe() else {
        exit_process(2)
    };
    for (slot, fd) in [(S_R1, r1), (S_W1, w1), (S_R2, r2), (S_W2, w2)] {
        wr(slot, fd as u64);
    }
    let mut kq = -1;
    if use_kevent {
        let (Ok(km), Ok(ka)) = (kqueue(), kqueue()) else {
            exit_process(3)
        };
        if kevent(km, &[ev(r1, abi::EVFILT_READ, abi::EV_ADD)], &mut [], None) != Ok(0)
            || kevent(ka, &[ev(r2, abi::EVFILT_READ, abi::EV_ADD)], &mut [], None) != Ok(0)
        {
            exit_process(4);
        }
        wr(S_KQ_M, km as u64);
        wr(S_KQ_A, ka as u64);
        kq = km;
    }
    let a = spawn(pp_a, use_kevent as u64);
    // M runs first: its first wait really blocks, then A runs.
    for round in 0..ROUNDS {
        let r = wait_readable(r1, kq)
            .and_then(|()| recv(r1, round, b'A'))
            .and_then(|()| send(w2, round, b'M'));
        if let Err(c) = r {
            exit_process(20 + c);
        }
    }
    let va = join(a);
    if va != 0 {
        exit_process(va);
    }
    check!(
        "CHECK {name} rounds={ROUNDS} messages={} bytes={} data=OK via={}",
        2 * ROUNDS,
        2 * ROUNDS * MSG as u64,
        if use_kevent {
            "kevent(EVFILT_READ)"
        } else {
            "poll(POLLIN)"
        }
    );
    exit_process(0)
}

extern "C" fn u_pingpong(_: u64) -> ! {
    pingpong(true, "pingpong")
}

extern "C" fn u_poll(_: u64) -> ! {
    pingpong(false, "poll")
}

// ---- 3: timeouts and EVFILT_TIMER ------------------------------------------

/// Slots: 0 r (never written), 1 kq of A; results 8.. from A.
const T_R: usize = 0;
const T_KQ_A: usize = 1;

/// Task A: poll and kevent with a 20 ms timeout, nothing ready.
extern "C" fn t_a(_: u64) -> ! {
    let (r, kq) = (rd(T_R) as i32, rd(T_KQ_A) as i32);
    let t0 = counter();
    let mut p = [PollFd {
        fd: r,
        events: abi::POLLIN,
        revents: 0,
    }];
    let pr = poll(&mut p, 20);
    let t1 = counter();
    let mut out = [KEvent::default()];
    let kr = kevent(kq, &[], &mut out, Some((0, 20_000_000)));
    let t2 = counter();
    wr(8, pr.map_or(u64::MAX, |n| n as u64));
    wr(9, t1 - t0);
    wr(10, kr.map_or(u64::MAX, |n| n as u64));
    wr(11, t2 - t1);
    exit_thread(0)
}

extern "C" fn u_timeout(_: u64) -> ! {
    let Ok((r, _w)) = pipe() else { exit_process(1) };
    let (Ok(km), Ok(ka)) = (kqueue(), kqueue()) else {
        exit_process(2)
    };
    wr(T_R, r as u64);
    wr(T_KQ_A, ka as u64);
    let a = spawn(t_a, 0);
    // M: a 5 ms periodic timer, four deliveries, while A sits in its timeouts.
    let t0 = counter();
    let timer = KEvent {
        ident: 1,
        filter: abi::EVFILT_TIMER,
        flags: abi::EV_ADD,
        data: 5,
        ..KEvent::default()
    };
    if kevent(km, &[timer], &mut [], None) != Ok(0) {
        exit_process(3);
    }
    let (mut deliveries, mut expirations) = (0u64, 0u64);
    for _ in 0..4 {
        let mut out = [KEvent::default()];
        match kevent(km, &[], &mut out, None) {
            Ok(1)
                if out[0].filter == abi::EVFILT_TIMER && out[0].ident == 1 && out[0].data >= 1 =>
            {
                deliveries += 1;
                expirations += out[0].data as u64;
            }
            _ => exit_process(4),
        }
    }
    let t1 = counter();
    let del = KEvent {
        flags: abi::EV_DELETE,
        ..timer
    };
    if kevent(km, &[del], &mut [], None) != Ok(0) {
        exit_process(5);
    }
    if join(a) != 0 {
        exit_process(6);
    }
    let ms = ticks_per_ms();
    let ok = |v: bool| if v { "OK" } else { "BAD" };
    let (pr, pe, kr, ke) = (rd(8), rd(9), rd(10), rd(11));
    let te = t1 - t0;
    check!(
        "CHECK timeout poll_20ms ret={pr} elapsed>=20ms {}",
        ok(pe >= 20 * ms)
    );
    check!(
        "CHECK timeout kevent_20ms ret={kr} elapsed>=20ms {}",
        ok(ke >= 20 * ms)
    );
    // Expirations are counted from the clock, never more than elapsed/period
    // (+1 for the partial period).
    let bounded = expirations >= 4 && expirations <= te / (5 * ms) + 1;
    check!(
        "CHECK timeout timer_5ms deliveries={deliveries} expirations_in_bounds {}",
        ok(bounded)
    );
    stat!(
        "timeout poll_elapsed_us={} kevent_elapsed_us={} timer_elapsed_us={} timer_expirations={expirations}",
        pe * 1000 / ms,
        ke * 1000 / ms,
        te * 1000 / ms
    );
    let all = pr == 0 && kr == 0 && pe >= 20 * ms && ke >= 20 * ms && deliveries == 4 && bounded;
    exit_process(if all { 0 } else { 7 })
}

// ---- 4: close while blocked ------------------------------------------------

/// Slots: 0 r, 1 w, 2 kq, 3 flag "M is about to block forever"; results 8...
extern "C" fn cr_b(_: u64) -> ! {
    let (r, w, kq) = (rd(0) as i32, rd(1) as i32, rd(2) as i32);
    // M is blocked in kevent(kq) with a READ knote on r: close r under it.
    let c1 = close(r);
    // The number comes straight back with a new pipe; write to it.
    let (r2, w2) = pipe().unwrap_or((-1, -1));
    let wn = write(w2, b"z");
    let epipe = write(w, b"y");
    wr(8, c1.is_ok() as u64);
    wr(9, (r2 == r) as u64);
    wr(10, wn.map_or(u64::MAX, |n| n as u64));
    wr(11, epipe.err().unwrap_or(0) as u64);
    // Wait (sleeping, not spinning) until M blocks in kevent with no timeout.
    while rd(3) == 0 {
        sleep_ms(5);
    }
    let c2 = close(kq);
    wr(12, c2.is_ok() as u64);
    exit_thread(0)
}

extern "C" fn u_close_race(_: u64) -> ! {
    let Ok((r, w)) = pipe() else { exit_process(1) };
    let Ok(kq) = kqueue() else { exit_process(2) };
    if kevent(kq, &[ev(r, abi::EVFILT_READ, abi::EV_ADD)], &mut [], None) != Ok(0) {
        exit_process(3);
    }
    wr(0, r as u64);
    wr(1, w as u64);
    wr(2, kq as u64);
    wr(3, 0);
    let b = spawn(cr_b, 0);
    let mut out = [KEvent::default()];
    // Blocks; B closes r and reuses its number meanwhile.
    let first = kevent(kq, &[], &mut out, Some((0, 30_000_000)));
    let again = kevent(kq, &[], &mut out, Some((0, 0)));
    wr(3, 1);
    // Blocks forever; B closes the kqueue under it.
    let gone = kevent(kq, &[], &mut out, None);
    if join(b) != 0 {
        exit_process(4);
    }
    let res = |r: Result<usize, i32>| match r {
        Ok(n) => (n as i64, "ok"),
        Err(e) => (-1, ename(e)),
    };
    let (f, a, g) = (res(first), res(again), res(gone));
    check!(
        "CHECK close_race B: close(read end)={} reused_fd={} write(new)={} write(old w)={}",
        rd(8),
        rd(9),
        rd(10),
        ename(rd(11) as i32)
    );
    check!(
        "CHECK close_race A: kevent(30ms)={} {} then kevent(0)={} {} (no stale event)",
        f.0,
        f.1,
        a.0,
        a.1
    );
    check!(
        "CHECK close_race A: kevent(forever) after close(kq)={} {} close(kq)={}",
        g.0,
        g.1,
        rd(12)
    );
    let ok = first == Ok(0) && again == Ok(0) && gone == Err(EBADF) && rd(12) == 1;
    exit_process(if ok { 0 } else { 5 })
}

// ---- 5: descriptor reuse ---------------------------------------------------

extern "C" fn ru_b(w: u64) -> ! {
    let n = write(w as i32, b"x");
    exit_thread(if n == Ok(1) { 0 } else { 1 })
}

extern "C" fn u_reuse(_: u64) -> ! {
    let Ok((n, _w)) = pipe() else { exit_process(1) };
    let Ok(kq) = kqueue() else { exit_process(2) };
    if kevent(kq, &[ev(n, abi::EVFILT_READ, abi::EV_ADD)], &mut [], None) != Ok(0) {
        exit_process(3);
    }
    if close(n).is_err() {
        exit_process(4);
    }
    let Ok((n2, w2)) = pipe() else {
        exit_process(5)
    };
    let b = spawn(ru_b, w2 as u64);
    if join(b) != 0 {
        exit_process(6);
    }
    let mut out = [KEvent::default()];
    let old = kevent(kq, &[], &mut out, Some((0, 0)));
    // A fresh knote on the new open file does fire.
    let fresh = kevent(
        kq,
        &[ev(n2, abi::EVFILT_READ, abi::EV_ADD)],
        &mut out,
        Some((0, 0)),
    );
    let fresh_ok = fresh == Ok(1) && out[0].ident == n2 as u64 && out[0].data == 1;
    check!(
        "CHECK reuse fd={n} new_fd={n2} old_knote_events={} new_knote_events={} data={}",
        old.map_or(-1, |v| v as i64),
        fresh.map_or(-1, |v| v as i64),
        out[0].data
    );
    let ok = n2 == n && old == Ok(0) && fresh_ok;
    exit_process(if ok { 0 } else { 7 })
}

// ---- 6: regular files (F01) ----------------------------------------------

extern "C" fn fi_a(w: u64) -> ! {
    let n = write(w as i32, b"hello");
    exit_thread(if n == Ok(5) { 0 } else { 1 })
}

/// M watches a file through its own descriptor; A appends through another.
/// Readiness is F01's size minus M's offset.
extern "C" fn u_file(_: u64) -> ! {
    let Ok(w) = open(b"/f", O_CREAT | O_RDWR | O_TRUNC) else {
        exit_process(1)
    };
    let Ok(r) = open(b"/f", O_RDONLY) else {
        exit_process(2)
    };
    let Ok(kq) = kqueue() else { exit_process(3) };
    let a = spawn(fi_a, w as u64);
    // Empty file: blocks until A's write.
    let mut out = [KEvent::default()];
    let woke = kevent(kq, &[ev(r, abi::EVFILT_READ, abi::EV_ADD)], &mut out, None);
    let woke_ok = woke == Ok(1) && out[0].ident == r as u64;
    let data = out[0].data;
    if join(a) != 0 {
        exit_process(4);
    }
    let mut buf = [0u8; 2];
    let _ = read(r, &mut buf);
    let after = kevent(kq, &[], &mut out, Some((0, 0)));
    let after_data = out[0].data;
    let _ = lseek(r, 0, SEEK_END);
    let at_end = kevent(kq, &[], &mut out, Some((0, 0)));
    // F01 gives the closed number to the next open; the old knote is gone.
    let _ = close(r);
    let Ok(g) = open(b"/g", O_CREAT | O_RDWR | O_TRUNC) else {
        exit_process(5)
    };
    let _ = write(g, b"xyz");
    let old = kevent(kq, &[], &mut out, Some((0, 0)));
    check!(
        "CHECK file fds={w},{r} woke={} data={data} read=\"{}\" after_read={} at_end={} reuse_fd={g} old_knote_events={}",
        woke.map_or(-1, |v| v as i64),
        core::str::from_utf8(&buf).unwrap_or("?"),
        if after == Ok(1) { after_data } else { -1 },
        at_end.map_or(-1, |v| v as i64),
        old.map_or(-1, |v| v as i64),
    );
    let ok = woke_ok
        && data == 5
        && buf == *b"he"
        && after == Ok(1)
        && after_data == 3
        && at_end == Ok(0)
        && g == r
        && old == Ok(0);
    exit_process(if ok { 0 } else { 6 })
}

// ---- 7: wake order ---------------------------------------------------------

/// Slots: 0 kq; results: 8 A's filter, 9 A's ident, 10 B's filter, 11 B's ident.
extern "C" fn or_a(_: u64) -> ! {
    let kq = rd(0) as i32;
    let mut out = [KEvent::default()];
    if kevent(kq, &[], &mut out, None) != Ok(1) {
        exit_thread(1);
    }
    wr(8, out[0].filter as i64 as u64);
    wr(9, out[0].ident);
    // Let B resume (and find nothing) before the second event exists.
    sleep_ms(5);
    let trig = KEvent {
        ident: 7,
        filter: abi::EVFILT_USER,
        fflags: abi::NOTE_TRIGGER,
        ..KEvent::default()
    };
    if kevent(kq, &[trig], &mut [], None) != Ok(0) {
        exit_thread(2);
    }
    exit_thread(0)
}

extern "C" fn or_b(_: u64) -> ! {
    let kq = rd(0) as i32;
    // Blocks after A, in the same kqueue; the change arms the one event.
    let timer = KEvent {
        ident: 9,
        filter: abi::EVFILT_TIMER,
        flags: abi::EV_ADD | abi::EV_ONESHOT,
        data: 10,
        ..KEvent::default()
    };
    let mut out = [KEvent::default()];
    if kevent(kq, &[timer], &mut out, None) != Ok(1) {
        exit_thread(1);
    }
    wr(10, out[0].filter as i64 as u64);
    wr(11, out[0].ident);
    exit_thread(0)
}

fn fname(f: i16) -> &'static str {
    match f {
        abi::EVFILT_READ => "read",
        abi::EVFILT_TIMER => "timer",
        abi::EVFILT_USER => "user",
        _ => "?",
    }
}

extern "C" fn u_order(_: u64) -> ! {
    let Ok(kq) = kqueue() else { exit_process(1) };
    let user = ev(7, abi::EVFILT_USER, abi::EV_ADD | abi::EV_CLEAR);
    if kevent(kq, &[user], &mut [], None) != Ok(0) {
        exit_process(2);
    }
    wr(0, kq as u64);
    let a = spawn(or_a, 0);
    let b = spawn(or_b, 0);
    let (va, vb) = (join(a), join(b));
    let (af, ai) = (rd(8) as i16, rd(9));
    let (bf, bi) = (rd(10) as i16, rd(11));
    check!(
        "CHECK order A(blocked first) got {} ident={ai}; B(blocked second) got {} ident={bi}",
        fname(af),
        fname(bf)
    );
    let ok = va == 0
        && vb == 0
        && af == abi::EVFILT_TIMER
        && ai == 9
        && bf == abi::EVFILT_USER
        && bi == 7;
    exit_process(if ok { 0 } else { 3 })
}

// ---- 8: unsupported --------------------------------------------------------

const UNSUPPORTED: [(u64, &str); 6] = [
    (abi::SYS_SELECT, "select"),
    (abi::SYS_KEVENT64, "kevent64"),
    (abi::SYS_KEVENT_QOS, "kevent_qos"),
    (abi::SYS_KEVENT_ID, "kevent_id"),
    (abi::SYS_WORKQ_OPEN, "workq_open"),
    (abi::SYS_WORKQ_KERNRETURN, "workq_kernreturn"),
];

/// Task A: the unsupported calls; results in slots 0..6 (errno, 0 = success).
extern "C" fn un_a(_: u64) -> ! {
    for (i, (n, _)) in UNSUPPORTED.iter().enumerate() {
        let r = darwin(*n, [0; 6]);
        wr(i, r.err().unwrap_or(0) as u64);
    }
    exit_thread(0)
}

extern "C" fn u_unsupported(_: u64) -> ! {
    let a = spawn(un_a, 0);
    if join(a) != 0 {
        exit_process(1);
    }
    let mut all = true;
    for (i, (n, name)) in UNSUPPORTED.iter().enumerate() {
        let e = rd(i) as i32;
        all &= e == ENOSYS;
        check!("CHECK unsupported {name}({n}) -> {}", ename(e));
    }
    let Ok(kq) = kqueue() else { exit_process(2) };
    let proc_ = KEvent {
        ident: 1,
        filter: abi::EVFILT_PROC,
        flags: abi::EV_ADD,
        fflags: 0x8000_0000, // NOTE_EXIT
        ..KEvent::default()
    };
    let mut out = [KEvent::default()];
    let r = kevent(kq, &[proc_], &mut out, None);
    let e = out[0];
    check!(
        "CHECK unsupported EVFILT_PROC kevent={} flags={:#x} data={} ({})",
        r.map_or(-1, |n| n as i64),
        e.flags,
        e.data,
        ename(e.data as i32)
    );
    all &= r == Ok(1) && e.flags & abi::EV_ERROR != 0 && e.data == ENOTSUP as i64;
    exit_process(if all { 0 } else { 3 })
}
