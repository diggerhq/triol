//! Standalone QEMU guest for R02 (runtime/dispatch). MMU off, one vCPU, EL1.
//! Adapted from L06's guest (runtime/libpthread/qemu, PR #211).
//!
//! QEMU's loader places one EL0 program ELF at `PROG`: the R02 libdispatch, one
//! test and the stand-ins for libpthread's workqueue glue, malloc and the Blocks
//! runtime, statically linked (there is no Tirol dyld yet). Its first bytes are a
//! [`Header`]. For each seed the kernel restores the program's writable range,
//! gives main a zeroed launch TSD (slot 0 holds its own address), and runs the
//! start code at EL0. Calls are served by K01's `Process::dispatch` on the
//! F03/F04 stubs: bsdthread_register, workq_open, workq_kernreturn (the
//! workqueue pool creates and parks threads, stacks mapped here by `map_stack`)
//! and ulock. The guest adds `write`, `exit` (from any thread: it ends the
//! process), `mmap`/`munmap`, `swtch_pri` and `thread_self_trap`. Each seed picks
//! a preemption rate; the kernel preempts after a call with probability 1/k.
//!
//! `brk #0x5202` from libdispatch is an entry point R02 does not implement
//! (`UNSUPPORTED dispatch:<name>`); `brk #0x5203` is a libdispatch client crash
//! (`CRASH dispatch:<reason>`, as Darwin's DISPATCH_CLIENT_CRASH); `brk #0x5209`
//! is a test stand-in refusing something (`UNSUPPORTED stub:<id>`). Each ends the
//! seed.
//!
//! Prints `R02 s=<seed> <line>` for each line the program writes, and
//! `R02 STAT s=<seed> ...` when a seed ends. When every thread is blocked the
//! kernel prints `ALL_BLOCKED` and hangs (as a deadlocked process would); the
//! runner reports that as a timeout. The `wq-one` feature caps the workqueue pool
//! at one thread (the negative control). This is R02 evidence only, not the Tirol
//! kernel.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{read_volatile, write_volatile};

use tirol_pthread::env::{Fault as MemFault, Ports, Threads, Tid, UserMem, Vm};
use tirol_pthread::process::{Env, Outcome as K01, Process};
use tirol_pthread::stubs::ports::StubPorts;
use tirol_pthread::threads::{F03Threads, Next};
use tirol_traps::arch::{install_vectors, run_user, set_supervisor};
use tirol_traps::frame::SPSR_C;
use tirol_traps::*;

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
    "2:  b guest_main",
    ".ltorg",
);

/// QEMU virt RAM (-m 512M); user copies must stay inside it.
const RAM: core::ops::Range<u64> = 0x4000_0000..0x6000_0000;
const UART: usize = 0x0900_0000;
/// Where tools/run.py links the EL0 program; its header comes first.
const PROG: u64 = 0x4400_0000;
const MAGIC: u64 = u64::from_le_bytes(*b"R02PROG1");
/// Anonymous memory for mmap: thread stacks and pthread_t regions.
const ARENA: core::ops::Range<u64> = 0x5000_0000..0x5C00_0000;
const MAIN_STACK_TOP: u64 = 0x5C10_0000;
/// The launch TSD: 512 words, the minimum docs/decisions.md promises.
const LAUNCH_TSD: u64 = 0x5C10_0000;
const LAUNCH_TSD_BYTES: u64 = 512 * 8;
/// Pristine copies of the writable ranges, taken once at boot.
const SAVE: u64 = 0x5E00_0000;
const SAVE_END: u64 = 0x6000_0000;
const PAGE: u64 = 0x4000;
const MAX_MAPS: usize = 64;
/// Workqueue pool cap (K01 policy input).
#[cfg(not(feature = "wq-one"))]
const WQ_THREADS: usize = 4;
#[cfg(feature = "wq-one")]
const WQ_THREADS: usize = 1;
const POISON: u8 = 0xa5;

const SYS_EXIT: u64 = 1;
const SYS_WRITE: u64 = 4;
const SYS_MUNMAP: u64 = 73;
const SYS_MMAP: u64 = 197;
const SWTCH_PRI: u64 = (-59i64) as u64;
const THREAD_SELF_TRAP: u64 = (-27i64) as u64;
const ENOMEM: u64 = 12;
const EINVAL: u64 = 22;

/// Seed end codes, shown in the STAT line.
const END_EXIT0: i32 = 0;
const END_UNSUPPORTED: i32 = 80;
const END_CRASH: i32 = 81;
const END_STUB: i32 = 82;

/// The EL0 program's header (tests/stubs/crt.c), at `PROG`.
#[repr(C)]
struct Header {
    magic: u64,
    entry: u64,
    seeds: u64,
    nranges: u64,
    /// (va, bytes with content, bytes in total; the rest is zero fill)
    ranges: [[u64; 3]; 4],
}

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011 at 0x09000000; MMU off, so device memory.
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

/// copyin/copyout with the MMU off: any RAM address, any alignment.
struct RawMem;

fn range_ok(va: u64, n: u64) -> Result<(), MemFault> {
    match va.checked_add(n) {
        Some(end) if va >= RAM.start && end <= RAM.end => Ok(()),
        _ => Err(MemFault),
    }
}

impl UserMem for RawMem {
    fn read_u32(&self, va: u64) -> Result<u32, MemFault> {
        range_ok(va, 4)?;
        // SAFETY: inside RAM; read_unaligned copes with any alignment.
        Ok(unsafe { (va as *const u32).read_unaligned() })
    }
    fn read_u64(&self, va: u64) -> Result<u64, MemFault> {
        range_ok(va, 8)?;
        // SAFETY: as above.
        Ok(unsafe { (va as *const u64).read_unaligned() })
    }
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), MemFault> {
        range_ok(va, 4)?;
        // SAFETY: as above.
        unsafe { (va as *mut u32).write_unaligned(v) };
        Ok(())
    }
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), MemFault> {
        range_ok(va, 8)?;
        // SAFETY: as above.
        unsafe { (va as *mut u64).write_unaligned(v) };
        Ok(())
    }
}

fn fill(va: u64, n: u64, b: u8) {
    // SAFETY: callers pass ranges inside RAM that no kernel data occupies
    // (arena, launch TSD, program/dylib ranges checked at boot).
    unsafe { core::ptr::write_bytes(va as *mut u8, b, n as usize) };
}

fn copy(dst: u64, src: u64, n: u64) {
    // SAFETY: as for `fill`; the save area never overlaps a user range.
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, dst as *mut u8, n as usize) };
}

/// Anonymous mappings: a bump allocator over `ARENA` with a page bitmap per
/// mapping, so a double or stray unmap and a leak at seed end are visible.
/// Unmapped pages are poisoned, so use after unmap reads garbage.
#[derive(Clone, Copy)]
struct Map {
    base: u64,
    pages: u64,
    live: u64,
}

struct Arena {
    next: u64,
    maps: [Option<Map>; MAX_MAPS],
    bad_unmaps: u64,
    mapped: u64,
    wq_stacks: u64,
}

impl Arena {
    fn new() -> Self {
        Self {
            next: ARENA.start,
            maps: [None; MAX_MAPS],
            bad_unmaps: 0,
            mapped: 0,
            wq_stacks: 0,
        }
    }
    fn map(&mut self, len: u64) -> Option<u64> {
        let pages = len.div_ceil(PAGE);
        if pages == 0 || pages > 64 || self.next + pages * PAGE > ARENA.end {
            return None;
        }
        let slot = self.maps.iter_mut().find(|m| m.is_none())?;
        let base = self.next;
        self.next += pages * PAGE;
        fill(base, pages * PAGE, 0);
        let live = if pages == 64 {
            u64::MAX
        } else {
            (1 << pages) - 1
        };
        *slot = Some(Map { base, pages, live });
        self.mapped += pages;
        Some(base)
    }
    fn unmap(&mut self, va: u64, len: u64) -> bool {
        if va % PAGE != 0 || len == 0 {
            self.bad_unmaps += 1;
            return false;
        }
        let pages = len.div_ceil(PAGE);
        for m in self.maps.iter_mut() {
            let Some(mp) = m else { continue };
            if va < mp.base || va + pages * PAGE > mp.base + mp.pages * PAGE {
                continue;
            }
            let first = (va - mp.base) / PAGE;
            let bits = if pages == 64 {
                u64::MAX
            } else {
                ((1u64 << pages) - 1) << first
            };
            if mp.live & bits != bits {
                self.bad_unmaps += 1;
                return false;
            }
            mp.live &= !bits;
            fill(va, pages * PAGE, POISON);
            if mp.live == 0 {
                *m = None;
            }
            return true;
        }
        self.bad_unmaps += 1;
        false
    }
}

struct ArenaVm<'a>(&'a mut Arena);

impl Vm for ArenaVm<'_> {
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64> {
        // Workqueue thread stacks. MMU off: the guard cannot trap, so it is
        // poisoned instead (a stack overflow into it reads garbage).
        if guard >= len {
            return None;
        }
        let base = self.0.map(len)?;
        self.0.wq_stacks += 1;
        fill(base, guard, POISON);
        Some(base)
    }
    fn unmap(&mut self, va: u64, len: u64) -> bool {
        self.0.unmap(va, len)
    }
    fn page_size(&self) -> u64 {
        PAGE
    }
}

struct K {
    threads: F03Threads<16>,
    ports: StubPorts<16>,
    proc_: Process,
    arena: Arena,
    seed: u64,
    rng: u64,
    k: u64,
    main: Tid,
    calls: u64,
    blocks: u64,
    line: [u8; 160],
    n: usize,
    exited_on_main: bool,
}

impl K {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

struct Global(UnsafeCell<MaybeUninit<K>>);
// SAFETY: one vCPU, interrupts masked; only the boot path and the trap
// callbacks touch it, never at the same time.
unsafe impl Sync for Global {}
static G: Global = Global(UnsafeCell::new(MaybeUninit::uninit()));

fn k() -> &'static mut K {
    // SAFETY: initialised by run_seed before any user code runs.
    unsafe { (*G.0.get()).assume_init_mut() }
}

fn header() -> &'static Header {
    // SAFETY: QEMU's loader placed the program at PROG before boot; checked
    // for MAGIC before any other field is used.
    unsafe { &*(PROG as *const Header) }
}

fn ok(f: &mut TrapFrame, v: u64) {
    f.spsr_el1 &= !SPSR_C;
    f.x[0] = v;
}

fn err(f: &mut TrapFrame, e: u64) {
    f.spsr_el1 |= SPSR_C;
    f.x[0] = e;
}

fn set_tpidrro(v: u64) {
    // SAFETY: EL1 write of the EL0 read-only thread register.
    unsafe { asm!("msr tpidrro_el0, {}", in(reg) v, options(nomem, nostack)) };
}

/// Save `f` for the current thread when `save`, then load whatever runs next.
fn switch(k: &mut K, f: &mut TrapFrame, save: bool) -> Outcome {
    if save {
        let t = k.threads.current();
        *k.threads.frame_mut(t) = *f;
    }
    match k.threads.schedule() {
        Next::Run(t) => {
            *f = *k.threads.frame_mut(t);
            set_tpidrro(k.threads.tpidrro(t));
            Outcome::Resume
        }
        Next::AllBlocked => loop {
            if k.n != usize::MAX {
                out!("R02 s={} ALL_BLOCKED live={} wq_live={} wq_idle={} wq_pending={}",
                    k.seed, k.threads.live(), k.proc_.wq.live(), k.proc_.wq.idle(), k.proc_.wq.pending);
                k.n = usize::MAX;
            }
            // A real hang: live threads, none runnable, no timeouts.
            // SAFETY: parks the vCPU forever.
            unsafe { asm!("wfe", options(nomem, nostack)) };
        },
        Next::Empty => Outcome::Exit(91),
    }
}

fn user_svc(f: &mut TrapFrame, imm: u16) -> Outcome {
    let k = k();
    if imm != 0x80 {
        out!("R02 s={} FAIL svc imm {imm:#x}", k.seed);
        return Outcome::Exit(92);
    }
    k.calls += 1;
    match f.x[16] {
        SYS_WRITE => {
            let (buf, len) = (f.x[1], f.x[2]);
            if f.x[0] != 1 || range_ok(buf, len).is_err() {
                return Outcome::Exit(93);
            }
            for i in 0..len {
                // SAFETY: checked inside RAM.
                let c = unsafe { read_volatile((buf + i) as *const u8) };
                if c == b'\n' {
                    let s = core::str::from_utf8(&k.line[..k.n]).unwrap_or("<bad utf8>");
                    out!("R02 s={} {}", k.seed, s);
                    k.n = 0;
                } else if k.n < k.line.len() {
                    k.line[k.n] = c;
                    k.n += 1;
                }
            }
            ok(f, len);
        }
        SYS_EXIT => {
            // exit(3) from any thread ends the process (dispatch_main never
            // returns, so a queue item is what exits).
            let code = f.x[0] as i32;
            if code != 0 {
                out!("R02 s={} EXIT {code}", k.seed);
            }
            k.exited_on_main = k.threads.current() == k.main;
            return Outcome::Exit(code);
        }
        SYS_MMAP => {
            let (addr, len, prot, flags, fd) = (f.x[0], f.x[1], f.x[2], f.x[3], f.x[4] as i32);
            if addr != 0 || prot != 3 || flags != 0x1002 || fd != -1 || f.x[5] != 0 {
                err(f, EINVAL);
            } else {
                match k.arena.map(len) {
                    Some(va) => ok(f, va),
                    None => err(f, ENOMEM),
                }
            }
        }
        SYS_MUNMAP => {
            if k.arena.unmap(f.x[0], f.x[1]) {
                ok(f, 0);
            } else {
                err(f, EINVAL);
            }
        }
        THREAD_SELF_TRAP => {
            let t = k.threads.current();
            let port = k.ports.thread_port(t).unwrap_or(0);
            ok(f, u64::from(port));
        }
        SWTCH_PRI => {
            ok(f, 0);
            if k.next() % 2 == 0 {
                k.threads.preempt();
                return switch(k, f, true);
            }
            return Outcome::Resume;
        }
        _ => {
            let t = k.threads.current();
            let r = {
                let mut env = Env {
                    threads: &mut k.threads,
                    ports: &mut k.ports,
                    mem: &mut RawMem,
                    vm: &mut ArenaVm(&mut k.arena),
                };
                k.proc_.dispatch(&mut env, f)
            };
            match r {
                K01::Resume => {}
                K01::Blocked => {
                    k.blocks += 1;
                    return switch(k, f, true);
                }
                K01::ThreadExit => {
                    k.ports.thread_ended(t);
                    return switch(k, f, false);
                }
                K01::Unsupported(w) => {
                    out!("R02 s={} UNSUPPORTED kernel:{w}", k.seed);
                    return Outcome::Exit(END_UNSUPPORTED);
                }
                K01::NotMine => {
                    out!("R02 s={} FAIL call {}", k.seed, f.x[16] as i64);
                    return Outcome::Exit(96);
                }
            }
        }
    }
    if k.next() % k.k == 0 {
        k.threads.preempt();
        return switch(k, f, true);
    }
    Outcome::Resume
}

/// libdispatch's `brk #0x5202` ids (src/internal.h U_*).
fn unsupported_name(id: u64) -> &'static str {
    match id {
        1 => "dispatch_after",
        2 => "dispatch_time_delta",
        3 => "timed_wait",
        4 => "dispatch_source",
        5 => "set_target_queue_custom",
        6 => "queue_attr",
        7 => "global_queue_flags",
        8 => "main_sync_from_main",
        9 => "kernel_error",
        _ => "?",
    }
}

/// libdispatch's `brk #0x5203` ids (src/internal.h C_*).
fn crash_name(id: u64) -> &'static str {
    match id {
        1 => "over_release",
        2 => "unbalanced_group_leave",
        3 => "over_resume",
        4 => "release_while_suspended",
        5 => "semaphore_destroyed_while_in_use",
        6 => "dispatch_main_not_on_main_thread",
        7 => "out_of_memory",
        8 => "release_global_object",
        9 => "dispatch_sync_deadlock",
        10 => "dispatch_assert_queue",
        11 => "timer_missing_handler",
        _ => "?",
    }
}

fn user_fault(f: &mut TrapFrame, _: &ExceptionInfo, fault: Fault) -> Outcome {
    let k = k();
    match fault {
        Fault::Breakpoint(0x5202) => {
            out!("R02 s={} UNSUPPORTED dispatch:{}", k.seed, unsupported_name(f.x[16]));
            return Outcome::Exit(END_UNSUPPORTED);
        }
        Fault::Breakpoint(0x5203) => {
            out!("R02 s={} CRASH dispatch:{}", k.seed, crash_name(f.x[16]));
            return Outcome::Exit(END_CRASH);
        }
        Fault::Breakpoint(0x5209) => {
            out!("R02 s={} UNSUPPORTED stub:{}", k.seed, f.x[16]);
            return Outcome::Exit(END_STUB);
        }
        _ => {}
    }
    out!("R02 s={} FAULT {:?} elr={:#x}", k.seed, fault, f.elr_el1);
    Outcome::Fault(fault)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "R02 KPANIC ec={:02x} reason={:?}",
        classify::esr_ec(ctx.info.esr_el1),
        reason
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

/// Restore every writable range to its boot contents (or zero fill).
fn restore(h: &Header) {
    let mut save = SAVE;
    for r in &h.ranges[..h.nranges as usize] {
        let [va, file, total] = *r;
        copy(va, save, file);
        fill(va + file, total - file, 0);
        save += file.next_multiple_of(16);
    }
}

fn snapshot(h: &Header) -> bool {
    let mut save = SAVE;
    if h.nranges as usize > h.ranges.len() {
        return false;
    }
    for r in &h.ranges[..h.nranges as usize] {
        let [va, file, total] = *r;
        if file > total || range_ok(va, total).is_err() || save + file > SAVE_END {
            return false;
        }
        let end = va + total;
        let clash = |a: u64, b: u64| va < b && a < end;
        if clash(ARENA.start, ARENA.end)
            || clash(MAIN_STACK_TOP - 0x10_0000, LAUNCH_TSD + LAUNCH_TSD_BYTES)
            || clash(SAVE, SAVE_END)
            || va < PROG
        {
            return false;
        }
        copy(save, va, file);
        save += file.next_multiple_of(16);
    }
    true
}

fn run_seed(h: &Header, seed: u64) -> (i32, bool) {
    // SAFETY: no user code is running; this (re)initialises the state.
    unsafe {
        (*G.0.get()).write(K {
            threads: F03Threads::new(),
            ports: StubPorts::default(),
            proc_: Process::new(WQ_THREADS),
            arena: Arena::new(),
            seed,
            rng: seed,
            k: 0,
            main: 0,
            calls: 0,
            blocks: 0,
            line: [0; 160],
            n: 0,
            exited_on_main: false,
        });
    }
    let k = k();
    k.k = 2 + k.next() % 32;
    restore(h);

    // Launch state (F08-4 shape): a zeroed TSD whose slot 0 holds its own
    // address in TPIDRRO_EL0, and a stack. libpthread's __pthread_init adopts it.
    fill(LAUNCH_TSD, LAUNCH_TSD_BYTES, 0);
    let _ = RawMem.write_u64(LAUNCH_TSD, LAUNCH_TSD);
    let f0 = TrapFrame::new_user(h.entry, MAIN_STACK_TOP);
    k.main = k.threads.adopt_main(f0);
    k.threads.set_tpidrro(k.main, LAUNCH_TSD);
    set_tpidrro(LAUNCH_TSD);

    let mut f = f0;
    // SAFETY: MMU off, one vCPU; the program runs at EL0 over its own image,
    // the dylib, the arena and the launch stack/TSD.
    let r = unsafe { run_user(&mut f) };
    let k = self::k();
    let code = match r {
        Ok(Outcome::Exit(c)) => c,
        _ => 99,
    };
    // Workqueue threads stay parked in the pool, so they are not leaks; the
    // pool must never exceed its cap and no unmap may be stray.
    let clean = code != END_EXIT0
        || (k.proc_.wq.live() <= WQ_THREADS
            && k.threads.live() == 1 + k.proc_.wq.live()
            && k.arena.bad_unmaps == 0);
    out!(
        "R02 STAT s={seed} k={} calls={} switches={} blocks={} wq_threads={} wq_stacks={} threads={} end={} on_main={} clean={}",
        k.k,
        k.calls,
        k.threads.switches(),
        k.blocks,
        k.proc_.wq.live(),
        k.arena.wq_stacks,
        k.threads.live(),
        code,
        k.exited_on_main,
        clean
    );
    (code, clean)
}

#[unsafe(no_mangle)]
extern "C" fn guest_main() -> ! {
    let h = header();
    if h.magic != MAGIC || !snapshot(h) {
        out!("R02 BAD_PROGRAM");
        halt();
    }
    out!("R02 BEGIN seeds={}", h.seeds);
    // SAFETY: QEMU's ELF boot enters at EL1 (virtualization=off, secure=off).
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);
    let mut unclean = 0;
    for seed in 0..h.seeds {
        let (_, clean) = run_seed(h, seed);
        if !clean {
            unclean += 1;
        }
    }
    out!("R02 END unclean={unclean}");
    halt();
}

fn halt() -> ! {
    // PSCI SYSTEM_OFF through HVC (QEMU virt, EL1 guest): ends QEMU promptly.
    // SAFETY: no return expected; if PSCI is absent we park below.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nomem, nostack)) };
    loop {
        // SAFETY: nothing else to do.
        unsafe { asm!("wfe", options(nomem, nostack)) };
    }
}

#[panic_handler]
fn panic(p: &core::panic::PanicInfo<'_>) -> ! {
    out!("R02 RUST_PANIC {p}");
    halt();
}
