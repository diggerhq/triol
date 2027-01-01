//! The EL0 test program: 8 pthreads, an os_unfair_lock-style mutex, a
//! condition variable and thread-specific data, built only on raw Darwin
//! system calls (`svc #0x80`, number in x16). It stands in for what
//! libpthread does on a Mac; it is not libpthread and not a Mac binary.
//!
//! Runs at EL0 with the MMU off, so it reaches its own statics directly. It
//! must not call kernel code: output goes through `write(1, ..)`.

use core::arch::asm;
use core::cell::UnsafeCell;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering::*};

use tirol_pthread::abi::{pth, sys, ulock::*};

pub const THREADS: usize = 8;
pub const ITERS: u64 = 50;
pub const PTHSIZE: u64 = 0x1000;
pub const TSD_OFF: u64 = 0xe0;
/// `_PTHREAD_TSD_SLOT_MACH_THREAD_SELF`.
pub const MTS_SLOT: u64 = 3;
/// The test's pthread_key_t.
const KEY: u64 = 10;
/// Join gate word inside each pthread_t (below the TSD).
const GATE: u64 = 0x40;
const STACK: usize = 0x4000;

/// Probe-only calls the guest kernel serves besides K01.
pub const SYS_EXIT: u64 = 1;
pub const SYS_WRITE: u64 = 4;
/// Mach trap `swtch_pri` (-59): a yield the kernel may or may not take.
pub const SYS_YIELD: u64 = (-59i64) as u64;

#[repr(C, align(16))]
pub struct Pthread(pub [u64; (PTHSIZE / 8) as usize]);

#[repr(C, align(16))]
struct Stack([u8; STACK]);

pub struct User<T>(UnsafeCell<T>);
// SAFETY: one vCPU. Shared data uses atomics, LOCK, or disjoint slots.
unsafe impl<T> Sync for User<T> {}
impl<T> User<T> {
    pub fn get(&self) -> *mut T {
        self.0.get()
    }
}

/// pthread_t of main (index THREADS) and of the 8 threads.
pub static PTH: User<[Pthread; THREADS + 1]> =
    User(UnsafeCell::new([const { Pthread([0; 512]) }; THREADS + 1]));
static STACKS: User<[Stack; THREADS + 1]> =
    User(UnsafeCell::new([const { Stack([0; STACK]) }; THREADS + 1]));
static REG: User<[u64; 7]> = User(UnsafeCell::new([0; 7]));
static LOCK: AtomicU32 = AtomicU32::new(0);
static COND: AtomicU32 = AtomicU32::new(0);
static GO: User<u32> = User(UnsafeCell::new(0));
static COUNTER: User<u64> = User(UnsafeCell::new(0));
static RESULT: User<[u64; THREADS]> = User(UnsafeCell::new([0; THREADS]));

pub fn pth_addr(i: usize) -> u64 {
    // SAFETY: address only.
    unsafe { addr_of_mut!((*PTH.get())[i]) as u64 }
}

pub fn main_stack_top() -> u64 {
    // SAFETY: address only.
    unsafe { addr_of_mut!((*STACKS.get())[THREADS]) as u64 + STACK as u64 }
}

fn stack_top(i: usize) -> u64 {
    // SAFETY: address only.
    unsafe { addr_of_mut!((*STACKS.get())[i]) as u64 + STACK as u64 }
}

/// One BSD call: (x0, carry).
#[inline(always)]
fn sys(nr: u64, a: [u64; 6]) -> (u64, bool) {
    let (x0, nzcv): (u64, u64);
    // SAFETY: the kernel preserves every register but x0/x1 and NZCV.
    unsafe {
        asm!(
            "svc #0x80",
            "mrs {f}, nzcv",
            f = out(reg) nzcv,
            inlateout("x0") a[0] => x0,
            inlateout("x1") a[1] => _,
            inlateout("x2") a[2] => _,
            inlateout("x3") a[3] => _,
            inlateout("x4") a[4] => _,
            inlateout("x5") a[5] => _,
            in("x16") nr,
            options(nostack),
        );
    }
    (x0, nzcv & (1 << 29) != 0)
}

fn tsd() -> *mut u64 {
    let v: u64;
    // SAFETY: TPIDRRO_EL0 is readable at EL0.
    unsafe { asm!("mrs {}, tpidrro_el0", out(reg) v, options(nomem, nostack)) };
    v as *mut u64
}

fn tsd_get(slot: u64) -> u64 {
    // SAFETY: the TSD base points into this thread's pthread_t.
    unsafe { read_volatile(tsd().add(slot as usize)) }
}

fn tsd_set(slot: u64, v: u64) {
    // SAFETY: as above.
    unsafe { write_volatile(tsd().add(slot as usize), v) }
}

fn exit(code: u64) -> ! {
    sys(SYS_EXIT, [code, 0, 0, 0, 0, 0]);
    loop {
        // exit never returns; if it did, trap to the kernel as a fault.
        // SAFETY: BRK only raises a debug exception.
        unsafe { asm!("brk #1", options(nomem, nostack)) };
    }
}

fn yield_() {
    sys(SYS_YIELD, [0; 6]);
}

// ---- output ---------------------------------------------------------------

struct Line {
    b: [u8; 64],
    n: usize,
}

impl Line {
    fn new() -> Self {
        Line { b: [0; 64], n: 0 }
    }
    fn s(&mut self, s: &str) -> &mut Self {
        for &c in s.as_bytes() {
            self.b[self.n] = c;
            self.n += 1;
        }
        self
    }
    fn hex(&mut self, mut v: u64) -> &mut Self {
        let mut d = [0u8; 16];
        let mut k = 0;
        loop {
            d[k] = b"0123456789abcdef"[(v & 15) as usize];
            k += 1;
            v >>= 4;
            if v == 0 {
                break;
            }
        }
        self.s("0x");
        while k > 0 {
            k -= 1;
            self.b[self.n] = d[k];
            self.n += 1;
        }
        self
    }
    fn dec(&mut self, mut v: u64) -> &mut Self {
        let mut d = [0u8; 20];
        let mut k = 0;
        loop {
            d[k] = b'0' + (v % 10) as u8;
            k += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while k > 0 {
            k -= 1;
            self.b[self.n] = d[k];
            self.n += 1;
        }
        self
    }
    fn put(&mut self) {
        self.s("\n");
        let (r, c) = sys(
            SYS_WRITE,
            [1, self.b.as_ptr() as u64, self.n as u64, 0, 0, 0],
        );
        if c || r != self.n as u64 {
            exit(80);
        }
    }
}

// ---- mutex (os_unfair_lock style, owner = thread port) ----------------------

fn lock(l: &AtomicU32) {
    let mut me = tsd_get(MTS_SLOT) as u32;
    loop {
        let mut cur = match l.compare_exchange(0, me, Acquire, Relaxed) {
            Ok(_) => return,
            Err(c) => c,
        };
        if cur & 1 != 0 {
            // Mark "has waiters" (bit 0 clear) before sleeping.
            if l.compare_exchange(cur, cur & !1, Relaxed, Relaxed).is_err() {
                continue;
            }
            cur &= !1;
        }
        let op = (UL_UNFAIR_LOCK | ULF_NO_ERRNO) as u64;
        let (r, _) = sys(
            sys::ULOCK_WAIT,
            [op, l.as_ptr() as u64, cur as u64, 0, 0, 0],
        );
        if (r as i64) < 0 {
            exit(81);
        }
        // Woken: take the lock marked "maybe waiters".
        me &= !1;
    }
}

fn unlock(l: &AtomicU32) {
    let old = l.swap(0, Release);
    if old == 0 {
        Line::new().s("FAIL cancel expected EINTR").put();
        exit(82);
    }
    if old & 1 == 0 {
        let op = (UL_UNFAIR_LOCK | ULF_NO_ERRNO) as u64;
        let (r, _) = sys(sys::ULOCK_WAKE, [op, l.as_ptr() as u64, 0, 0, 0, 0]);
        if r != 0 && r as i64 != -2 {
            exit(83);
        }
    }
}

// ---- condition variable (sequence word + UL_COMPARE_AND_WAIT) ---------------

fn wait_word(w: u64, v: u32) {
    let op = (UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64;
    let (r, _) = sys(sys::ULOCK_WAIT, [op, w, v as u64, 0, 0, 0]);
    if (r as i64) < 0 {
        exit(84);
    }
}

fn wake_all(w: u64) {
    let op = (UL_COMPARE_AND_WAIT | ULF_WAKE_ALL | ULF_NO_ERRNO) as u64;
    let (r, _) = sys(sys::ULOCK_WAKE, [op, w, 0, 0, 0, 0]);
    if r != 0 && r as i64 != -2 {
        exit(85);
    }
}

fn cond_wait(c: &AtomicU32, m: &AtomicU32) {
    let seq = c.load(Acquire);
    unlock(m);
    wait_word(c.as_ptr() as u64, seq);
    lock(m);
}

fn cond_broadcast(c: &AtomicU32) {
    c.fetch_add(1, Release);
    wake_all(c.as_ptr() as u64);
}

// ---- threads ------------------------------------------------------------------

/// The registered thread start: `_pthread_start(self, kport, fun, arg, stack, flags)`.
extern "C" fn thread_start(me: u64, kport: u64, fun: u64, arg: u64, _stack: u64, flags: u64) -> ! {
    if flags & pth::PTHREAD_START_TSD_BASE_SET as u64 == 0 {
        exit(70);
    }
    if tsd() as u64 != me + TSD_OFF {
        exit(71);
    }
    if tsd_get(MTS_SLOT) != kport {
        exit(72);
    }
    tsd_set(0, me);
    // SAFETY: `fun` is a `worker` address passed to bsdthread_create.
    let f: extern "C" fn(u64) = unsafe { core::mem::transmute(fun as usize) };
    f(arg);
    let gate = me + GATE;
    // SAFETY: the gate word lies inside this thread's pthread_t.
    unsafe { (*(gate as *const AtomicU32)).store(1, Release) };
    wake_all(gate);
    sys(sys::BSDTHREAD_TERMINATE, [0, 0, kport, 0, 0, 0]);
    exit(73);
}

extern "C" fn wq_start() -> ! {
    exit(74);
}

// Harness observation only, to order markcancel after a real enqueue.
pub const SYS_WAITERS: u64 = 0xffff_0001;
static CANCEL: AtomicU32 = AtomicU32::new(0);
static RACE: AtomicU32 = AtomicU32::new(0);
static RESULT_RACE: AtomicU32 = AtomicU32::new(0);

fn timed_probes() {
    use tirol_pthread::abi::{ctl, errno::*};
    let addr = &RACE as *const _ as u64;
    if sys(sys::ULOCK_WAIT, [1, addr, 0, 100, 0, 0]) != (ETIMEDOUT, true)
        || sys(
            sys::ULOCK_WAIT2,
            [1 | ULF_NO_ERRNO as u64, addr, 0, 100_000, 0, 0],
        ) != (ETIMEDOUT.wrapping_neg(), false)
        || sys(sys::SEMWAIT_SIGNAL, [7, 0, 1, 1, 0, 100_000]) != (ETIMEDOUT, true)
    {
        exit(80);
    }
    if sys(
        sys::BSDTHREAD_CTL,
        [ctl::SET_SELF, 0x4ff, 0, ctl::QOS, 0, 0],
    ) != (0, false)
        || sys(
            sys::BSDTHREAD_CTL,
            [ctl::GET_QOS, tsd_get(MTS_SLOT), 0, 0, 0, 0],
        ) != (0x4ff, false)
    {
        exit(81);
    }
}

fn peer_probes() {
    use tirol_pthread::abi::errno::*;
    if sys(
        sys::ULOCK_WAIT,
        [1, &CANCEL as *const _ as u64, 0, 100_000, 0, 0],
    ) != (EINTR, true)
        || sys(sys::PTHREAD_CANCELED, [0; 6]) != (0, false)
    {
        Line::new().s("FAIL cancel expected EINTR").put();
        exit(82);
    }
    let result = match sys(
        sys::ULOCK_WAIT2,
        [1, &RACE as *const _ as u64, 0, 1_000_000, 0, 0],
    ) {
        (0, false) => 1,
        (ETIMEDOUT, true) => 2,
        _ => exit(83),
    };
    RESULT_RACE.store(result, Release);
}

fn compete(seed: u64) {
    use tirol_pthread::abi::errno::*;
    let waiting =
        |word: &AtomicU32| sys(SYS_WAITERS, [word as *const _ as u64, 0, 0, 0, 0, 0]).0 != 0;
    while !waiting(&CANCEL) {
        yield_();
    }
    // SAFETY: thread 0 is blocked and its TSD port was installed by create.
    let port = unsafe { read_volatile((pth_addr(0) + TSD_OFF + MTS_SLOT * 8) as *const u64) };
    if sys(sys::PTHREAD_MARKCANCEL, [port, 0, 0, 0, 0, 0]) != (0, false) {
        exit(84);
    }
    while !waiting(&RACE) && RESULT_RACE.load(Acquire) == 0 {
        yield_();
    }
    if seed % 2 == 0 {
        // No SVC: only timer preemption can run the expired waiter.
        while RESULT_RACE.load(Acquire) == 0 {
            core::hint::spin_loop();
        }
    }
    let expect = match sys(sys::ULOCK_WAKE, [1, &RACE as *const _ as u64, 0, 0, 0, 0]) {
        (0, false) => 1,
        (ENOENT, true) => 2,
        _ => exit(85),
    };
    while RESULT_RACE.load(Acquire) == 0 {
        yield_();
    }
    if RESULT_RACE.load(Acquire) != expect
        || sys(sys::ULOCK_WAKE, [1, &RACE as *const _ as u64, 0, 0, 0, 0]) != (ENOENT, true)
    {
        exit(86);
    }
}

extern "C" fn worker(i: u64) {
    if i == 0 {
        peer_probes();
    }
    tsd_set(KEY, 0xa000 + i);
    lock(&LOCK);
    // SAFETY: GO is only touched under LOCK.
    while unsafe { read_volatile(GO.get()) } == 0 {
        cond_wait(&COND, &LOCK);
    }
    unlock(&LOCK);
    for _ in 0..ITERS {
        lock(&LOCK);
        // SAFETY: COUNTER is only touched under LOCK; the yield lets the
        // kernel switch threads inside the critical section.
        unsafe {
            let c = read_volatile(COUNTER.get());
            yield_();
            write_volatile(COUNTER.get(), c + 1);
        }
        unlock(&LOCK);
    }
    yield_();
    // SAFETY: each thread writes only its own slot.
    unsafe { write_volatile(addr_of_mut!((*RESULT.get())[i as usize]), tsd_get(KEY)) };
}

fn register() {
    use pth::reg::*;
    let r = REG.get() as u64;
    // SAFETY: REG is 56 bytes, 8-aligned; offsets from the registration ABI.
    unsafe {
        write_volatile((r + VERSION) as *mut u64, SIZE);
        write_volatile((r + TSD_OFFSET) as *mut u32, TSD_OFF as u32);
        write_volatile(
            (r + MACH_THREAD_SELF_OFFSET) as *mut u32,
            (MTS_SLOT * 8) as u32,
        );
    }
    let (v, c) = sys(
        sys::BSDTHREAD_REGISTER,
        [
            thread_start as usize as u64,
            wq_start as usize as u64,
            PTHSIZE,
            r,
            SIZE,
            0,
        ],
    );
    if c {
        exit(75);
    }
    Line::new().s("register features=").hex(v).put();
}

/// EL0 entry for main; the kernel set up its pthread_t, TSD base and port.
pub extern "C" fn main(_me: u64, seed: u64) -> ! {
    // A fresh run (the guest reruns this program once per seed).
    // SAFETY: no other thread exists yet.
    unsafe {
        for i in 0..THREADS {
            (*PTH.get())[i].0.fill(0);
        }
        write_volatile(GO.get(), 0);
        write_volatile(COUNTER.get(), 0);
        (*RESULT.get()).fill(0);
    }
    LOCK.store(0, Relaxed);
    COND.store(0, Relaxed);

    register();
    RESULT_RACE.store(0, Relaxed);
    timed_probes();
    tsd_set(KEY, 0xb00);
    for i in 0..THREADS {
        let p = pth_addr(i);
        let flags = pth::PTHREAD_START_CUSTOM as u64;
        let a = [worker as usize as u64, i as u64, stack_top(i), p, flags, 0];
        let (r, c) = sys(sys::BSDTHREAD_CREATE, a);
        if c || r != p {
            exit(76);
        }
        if i == 0 {
            compete(seed);
        }
        yield_();
    }
    lock(&LOCK);
    // SAFETY: GO is only touched under LOCK.
    unsafe { write_volatile(GO.get(), 1) };
    cond_broadcast(&COND);
    unlock(&LOCK);

    // Join: wait on each thread's gate word.
    for i in 0..THREADS {
        let gate = pth_addr(i) + GATE;
        // SAFETY: gate word inside thread i's pthread_t.
        let g = unsafe { &*(gate as *const AtomicU32) };
        while g.load(Acquire) == 0 {
            wait_word(gate, 0);
        }
    }
    for i in 0..THREADS {
        // SAFETY: all threads are past their gate.
        let v = unsafe { read_volatile(addr_of_mut!((*RESULT.get())[i])) };
        Line::new()
            .s("thread ")
            .dec(i as u64)
            .s(" tsd=")
            .hex(v)
            .put();
    }
    // SAFETY: all workers are done.
    let n = unsafe { read_volatile(COUNTER.get()) };
    Line::new()
        .s("joined=")
        .dec(THREADS as u64)
        .s(" counter=")
        .dec(n)
        .put();
    Line::new().s("main tsd=").hex(tsd_get(KEY)).put();
    exit(0);
}
