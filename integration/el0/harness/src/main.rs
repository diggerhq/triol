//! B03 disposable QEMU harness: EL0 without Mach-O.
//!
//! Boots at EL1 on QEMU virt, checks the 16 KiB granule, builds page tables
//! with B01 (`kernel/mmu`: descriptor encoding, table editor, TCR/MAIR and the
//! W^X alias checker), turns the MMU on, installs the A07
//! vectors and enters raw EL0 instruction probes through `run_user`. Every
//! result is printed as an `EL0Q` line; `run.py` compares the transcript with
//! `expect/pass.txt`. The run ends with a deliberate EL1 abort on a user guard
//! address, which must be a kernel panic (the privileged abort decision).
//!
//! Unsafe rationale: single vCPU, EL1, interrupts masked, no allocator. The
//! page tables and user frames are 16 KiB-aligned statics owned by this file;
//! both are written only before the MMU is enabled, never concurrently with
//! EL0 code. Afterwards the kernel alias of every user frame is read-only.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use tirol_memory::{Asid, FrameSource, Granule};
use tirol_mmu::alias;
use tirol_mmu::desc::{self, Prot, PAGE};
use tirol_mmu::table::{self, Memory};
use tirol_traps::arch::{install_vectors, probe_addr, run_user, set_supervisor, EnterError};
use tirol_traps::frame::{SPSR_C, SPSR_MODE_MASK, USER_SPSR};
use tirol_traps::probe::*;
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
    "2:  b el0_main",
    ".ltorg",
);

// B03's own EL0 probe, copied to user text at TEXT + B03_OFF. Position
// independent. `.org` makes the assembler reject any entry that overflows.
global_asm!(
    ".section .text.tirol_b03_probe, \"ax\"",
    ".balign 64",
    ".global tirol_b03_probe",
    "tirol_b03_probe:",
    // 0x00 STORE: str x1 -> [x0], then report "no fault".
    "    str x1, [x0]",
    "    svc #0x13",
    "    b .",
    ".org tirol_b03_probe + 0x10",
    // 0x10 JUMP: branch to x0 (NX and unmapped-text checks).
    "    br x0",
    "    b .",
    ".org tirol_b03_probe + 0x20",
    // 0x20 STACK_GUARD (contract v0, A04 row): read initial SP minus two pages.
    "    mov x0, sp",
    "    sub x0, x0, #0x8000",
    "    ldr x1, [x0]",
    "    svc #0x13",
    ".org tirol_b03_probe + 0x30",
    // 0x30 STACK_RW: push and pop through SP_EL0.
    "    mov x2, #0x5a",
    "    str x2, [sp, #-16]!",
    "    ldr x3, [sp], #16",
    "    cmp x2, x3",
    "    b.ne 1f",
    "    svc #0x13",
    "1:  svc #0x1f",
    "    b .",
    ".org tirol_b03_probe + 0x50",
    ".global tirol_b03_probe_end",
    "tirol_b03_probe_end:",
);

unsafe extern "C" {
    static tirol_b03_probe: u8;
    static tirol_b03_probe_end: u8;
}

const B03_OFF: u64 = 0x100;
const B03_STORE: u64 = B03_OFF;
const B03_JUMP: u64 = B03_OFF + 0x10;
const B03_STACK_GUARD: u64 = B03_OFF + 0x20;
const B03_STACK_RW: u64 = B03_OFF + 0x30;
const B03_LEN: usize = 0x50;

// User window (VA). One L3 table; the guard page below the stack is unmapped.
const USER_BASE: u64 = 0x1_0000_0000;
const TEXT: u64 = USER_BASE;
const RODATA: u64 = USER_BASE + PAGE;
const GUARD: u64 = USER_BASE + 2 * PAGE;
const STACK: u64 = USER_BASE + 3 * PAGE;
const STACK_TOP: u64 = STACK + PAGE;
const DATA: u64 = USER_BASE + 4 * PAGE;
const USER_END: u64 = USER_BASE + 5 * PAGE;

// Identity-mapped kernel side (QEMU virt).
const UART: u64 = 0x0900_0000;
const RODATA_PATTERN: [u64; 2] = [0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210];
const STORE_VALUE: u64 = 0x5107_e0b3_0000_0b03;
const SVC_13: u32 = 0xd400_0261; // svc #0x13
const B_SELF: u32 = 0x1400_0000; // b .
const NX_SLOT: u64 = 0x100;
const NO_FAR: u64 = u64::MAX;

#[repr(C, align(16384))]
#[derive(Clone, Copy)]
struct Page([u64; 2048]);

struct Pages<const N: usize>(UnsafeCell<[Page; N]>);
// SAFETY: single vCPU; see the module comment for when each page is written.
unsafe impl<const N: usize> Sync for Pages<N> {}
impl<const N: usize> Pages<N> {
    const fn new() -> Self {
        Self(UnsafeCell::new([Page([0; 2048]); N]))
    }
    fn addr(&self, i: usize) -> u64 {
        assert!(i < N);
        self.0.get() as u64 + i as u64 * PAGE
    }
}

/// Table frames for B01's editor: TTBR0 root, L2, three L3 (UART, kernel,
/// user) and the empty TTBR1 root, with slack.
const POOL_TABLES: usize = 8;
static POOL: Pages<POOL_TABLES> = Pages::new();
const F_TEXT: usize = 0;
const F_RODATA: usize = 1;
const F_STACK: usize = 2;
const F_DATA: usize = 3;
const F_GUARD_NEG: usize = 4;
#[unsafe(link_section = ".bss.tirol_user_frames")]
static FRAMES: Pages<5> = Pages::new();

static KSECRET: AtomicU64 = AtomicU64::new(0x6b5e_c7e7);

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011, mapped as privileged Device memory.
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

fn halt() -> ! {
    loop {
        // SAFETY: parks the vCPU.
        unsafe { asm!("wfe", options(nomem, nostack)) };
    }
}

/// Symbolic location, so the transcript does not depend on link addresses.
struct Loc(u64);

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let a = self.0;
        let user = [
            ("text", TEXT),
            ("rodata", RODATA),
            ("guard", GUARD),
            ("stack", STACK),
            ("data", DATA),
        ];
        if (USER_BASE..USER_END).contains(&a) {
            let (name, base) = user[((a - USER_BASE) / PAGE) as usize];
            return write!(f, "{name}+{:x}", a - base);
        }
        let kp = probe_addr();
        if (kp..kp + 64).contains(&a) {
            return write!(f, "kprobe+{:x}", a - kp);
        }
        if a == KSECRET.as_ptr() as u64 {
            return f.write_str("ksecret");
        }
        if a == UART {
            return f.write_str("uart");
        }
        if a == NO_FAR {
            return f.write_str("-");
        }
        write!(f, "{a:#x}")
    }
}

// ---------------------------------------------------------------- supervisor

static LAST_X1: AtomicU64 = AtomicU64::new(0);
static LAST_FAR: AtomicU64 = AtomicU64::new(0);
static FIXUP_NEXT_FAULT: AtomicBool = AtomicBool::new(false);

fn first_bad(frame: &TrapFrame, skip_x0: bool) -> Option<usize> {
    let s = sentinels();
    (usize::from(skip_x0)..31).find(|&n| frame.x[n] != s[n])
}

fn check_round_trip(imm: u16, frame: &TrapFrame, elr_off: u64, spsr: u64, skip_x0: bool) {
    if frame.elr_el1 != TEXT + elr_off {
        out!("EL0Q SVC {imm:02x} BAD elr={}", Loc(frame.elr_el1));
    } else if frame.spsr_el1 != spsr {
        out!("EL0Q SVC {imm:02x} BAD spsr={:#x}", frame.spsr_el1);
    } else if skip_x0 && frame.x[0] != RESULT_X0 {
        out!("EL0Q SVC {imm:02x} BAD x0");
    } else if let Some(n) = first_bad(frame, skip_x0) {
        out!("EL0Q SVC {imm:02x} BAD x{n}");
    } else if frame.sp_el0 != SENTINEL_SP {
        out!("EL0Q SVC {imm:02x} BAD sp_el0");
    } else {
        out!("EL0Q SVC {imm:02x} OK");
    }
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    match imm {
        SVC_CHECK_ENTRY => check_round_trip(imm, frame, 4, USER_SPSR, false),
        SVC_CHECK_KEPT => {
            check_round_trip(imm, frame, 8, USER_SPSR, false);
            frame.x[0] = RESULT_X0;
            frame.spsr_el1 |= SPSR_C;
        }
        SVC_CHECK_RESULT => check_round_trip(imm, frame, 0x10, USER_SPSR | SPSR_C, true),
        SVC_NO_FAULT => {
            LAST_X1.store(frame.x[1], Ordering::Relaxed);
            return Outcome::Exit(13);
        }
        SVC_FAIL => return Outcome::Exit(99),
        SVC_BSD if frame.x[16] == EXIT_SELECTOR => return Outcome::Exit(frame.x[0] as i32),
        other => {
            out!("EL0Q SVC {other:02x} UNEXPECTED");
            return Outcome::Exit(98);
        }
    }
    Outcome::Resume
}

fn user_fault(frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    LAST_FAR.store(info.far_el1, Ordering::Relaxed);
    if matches!(fault, Fault::Data { .. }) && FIXUP_NEXT_FAULT.swap(false, Ordering::Relaxed) {
        // Skip the faulting load and resume the same run.
        out!(
            "EL0Q FIXUP {:?} elr={} far={}",
            fault,
            Loc(frame.elr_el1),
            Loc(info.far_el1)
        );
        frame.elr_el1 += 4;
        return Outcome::Resume;
    }
    Outcome::Fault(fault)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "EL0Q KPANIC vector={} ec={:02x} far={} reason={:?}",
        ctx.info.vector,
        classify::esr_ec(ctx.info.esr_el1),
        Loc(ctx.info.far_el1),
        reason
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

// ---------------------------------------------------------------- memory

unsafe extern "C" {
    static __text_start: u8;
    static __rodata_start: u8;
    static __data_start: u8;
    static __user_start: u8;
    static __user_end: u8;
    static __stack_top: u8;
}

fn sym(s: &u8) -> u64 {
    s as *const u8 as u64
}

/// Identity physical access for B01's table editor. Used with the MMU off.
struct Phys;

impl Memory for Phys {
    fn load(&self, pa: u64) -> u64 {
        // SAFETY: B01 only passes table slots inside POOL.
        unsafe { read_volatile(pa as *const u64) }
    }
    fn store(&mut self, pa: u64, value: u64) {
        // SAFETY: as above; the MMU is off while tables are written.
        unsafe { write_volatile(pa as *mut u64, value) }
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> tirol_memory::Result<()> {
        for (i, b) in buf.iter_mut().enumerate() {
            // SAFETY: as above.
            *b = unsafe { read_volatile((pa + i as u64) as *const u8) };
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> tirol_memory::Result<()> {
        for (i, b) in data.iter().enumerate() {
            // SAFETY: as above.
            unsafe { write_volatile((pa + i as u64) as *mut u8, *b) };
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> tirol_memory::Result<()> {
        let mut a = pa;
        while a < pa + len {
            self.store(a, 0);
            a += 8;
        }
        Ok(())
    }
}

/// Bump allocator over POOL. The harness never frees a table.
struct Pool(usize);

impl FrameSource for Pool {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> tirol_memory::Result<u64> {
        if self.0 == POOL_TABLES {
            return Err(tirol_memory::Error::OutOfMemory);
        }
        self.0 += 1;
        Ok(POOL.addr(self.0 - 1))
    }
    fn free(&mut self, _: Asid, _: u64) -> tirol_memory::Result<()> {
        Err(tirol_memory::Error::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Err(tirol_memory::Error::Unsupported)
    }
    fn release_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Err(tirol_memory::Error::Unsupported)
    }
}

struct Tables {
    ttbr0: u64,
    ttbr1: u64,
    wx: Result<alias::Stats, alias::Violation>,
}

/// Map one page through B01: `ensure` the L1/L2 path, encode, `install`.
fn map(pool: &mut Pool, root: u64, va: u64, pa: u64, prot: Prot, global: bool) {
    let mut created = table::Created::default();
    table::ensure(&mut Phys, pool, 0, root, va, &mut created).expect("table pool");
    let d = desc::page(pa, prot, global).expect("B01 refused a harness mapping");
    table::install(&mut Phys, root, va, d).expect("page already mapped");
}

fn map_range(pool: &mut Pool, root: u64, lo: u64, hi: u64, prot: Prot) {
    let mut a = lo;
    while a < hi {
        map(pool, root, a, a, prot, true);
        a += PAGE;
    }
}

/// Negative controls edit a B01-encoded leaf by hand, bypassing its refusals.
fn hand_edit(root: u64, va: u64, f: impl Fn(u64) -> u64) {
    let table::Walk::Page { desc: d, .. } = table::walk(&Phys, root, va) else {
        panic!("hand_edit on unmapped page");
    };
    table::replace(&mut Phys, root, va, f(d)).expect("hand_edit");
}

/// TTBR0 holds the identity-mapped harness kernel (global, EL1 only) and the
/// user window (nG, ASID 0). TTBR1 is an empty root: every high address faults.
fn build_tables() -> Tables {
    let mut pool = Pool(0);
    let root = table::new_table(&mut Phys, &mut pool, 0).expect("pool");
    let ttbr1 = table::new_table(&mut Phys, &mut pool, 0).expect("pool");
    // SAFETY: linker symbols; only their addresses are used.
    let (text, rodata, data, user_lo, user_hi, top) = unsafe {
        (
            sym(&__text_start),
            sym(&__rodata_start),
            sym(&__data_start),
            sym(&__user_start),
            sym(&__user_end),
            sym(&__stack_top),
        )
    };
    map_range(&mut pool, root, text, rodata, Prot::K_RX);
    map_range(&mut pool, root, rodata, data, Prot::K_R);
    map_range(&mut pool, root, data, user_lo, Prot::K_RW);
    // The kernel may read user frames (to check EL0 stores) but never write
    // or execute them once the MMU is on.
    map_range(&mut pool, root, user_lo, user_hi, Prot::K_R);
    map_range(&mut pool, root, user_hi, top, Prot::K_RW);
    map(&mut pool, root, UART, UART, Prot::K_DEV, true);

    map(
        &mut pool,
        root,
        TEXT,
        FRAMES.addr(F_TEXT),
        Prot::U_RX,
        false,
    );
    map(
        &mut pool,
        root,
        RODATA,
        FRAMES.addr(F_RODATA),
        Prot::U_R,
        false,
    );
    if cfg!(feature = "neg-map-guard") {
        map(
            &mut pool,
            root,
            GUARD,
            FRAMES.addr(F_GUARD_NEG),
            Prot::U_RW,
            false,
        );
    }
    map(
        &mut pool,
        root,
        STACK,
        FRAMES.addr(F_STACK),
        Prot::U_RW,
        false,
    );
    map(
        &mut pool,
        root,
        DATA,
        FRAMES.addr(F_DATA),
        Prot::U_RW,
        false,
    );

    if cfg!(feature = "neg-exec-stack") {
        // Negative control: a user-executable stack (and no WXN, see enable).
        hand_edit(root, STACK, |d| d & !desc::UXN);
    }
    if cfg!(feature = "neg-kernel-uxn") {
        // Negative control: kernel text executable at EL0.
        let mut a = text;
        while a < rodata {
            hand_edit(root, a, |d| d & !desc::UXN);
            a += PAGE;
        }
    }
    let wx = alias::check(&Phys, ttbr1, &[root]);
    Tables {
        ttbr0: root,
        ttbr1,
        wx,
    }
}

fn mmfr0() -> u64 {
    let v: u64;
    // SAFETY: read-only ID register.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) v, options(nomem, nostack)) };
    v
}

/// ID_AA64MMFR0_EL1.TGran16 (bits 23:20): 0 means no 16 KiB stage-1 granule.
fn granule16(mmfr0: u64) -> u64 {
    (mmfr0 >> 20) & 0xf
}

/// Turn the MMU on with B01's TCR and MAIR and the SCTLR bits B01's guest
/// uses (M, C, SA, SA0, I, WXN set; A clear). Identity mapped, so execution
/// continues at the next instruction.
///
/// # Safety
/// EL1, MMU off, `t` maps this code, the stack, the statics and the UART.
unsafe fn enable(t: &Tables, mmfr0: u64) -> u64 {
    let tcr = desc::tcr(mmfr0 & 0xf);
    let mut sctlr: u64;
    // SAFETY: system register read.
    unsafe { asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack)) };
    sctlr |= 1 | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 12) | (1 << 19);
    sctlr &= !(1 << 1);
    if cfg!(feature = "neg-exec-stack") {
        sctlr &= !(1 << 19);
    }
    // SAFETY: per the function contract.
    unsafe {
        asm!(
            "msr mair_el1, {mair}",
            "msr tcr_el1, {tcr}",
            "msr ttbr0_el1, {t0}",
            "msr ttbr1_el1, {t1}",
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "ic iallu",
            "dsb nsh",
            "isb",
            "msr sctlr_el1, {sctlr}",
            "isb",
            mair = in(reg) desc::MAIR,
            tcr = in(reg) tcr,
            t0 = in(reg) t.ttbr0,
            t1 = in(reg) t.ttbr1,
            sctlr = in(reg) sctlr,
            options(nostack),
        )
    };
    sctlr
}

/// Clean the user frames to PoU through their read-only kernel alias and
/// invalidate the I-cache (same sequence as B01's `sync_icache`).
fn sync_user_icache() {
    let ctr: u64;
    // SAFETY: CTR_EL0 read.
    unsafe { asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack)) };
    let line = 4u64 << ((ctr >> 16) & 0xf);
    let (lo, hi) = (FRAMES.addr(0), FRAMES.addr(4) + PAGE);
    let mut a = lo;
    while a < hi {
        // SAFETY: cleaning a mapped line changes no contents.
        unsafe { asm!("dc cvau, {}", in(reg) a, options(nostack)) };
        a += line;
    }
    // SAFETY: cache maintenance and barriers only.
    unsafe { asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack)) };
}

/// Kernel-side write to a user frame. MMU off only (the alias is read-only).
fn poke<T>(frame: usize, off: u64, v: T) {
    assert!(off + size_of::<T>() as u64 <= PAGE);
    // SAFETY: inside the frame (checked), MMU off, no EL0 code yet.
    unsafe { write_volatile((FRAMES.addr(frame) + off) as *mut T, v) }
}

/// Kernel-side read through the read-only alias of a user frame.
fn peek(frame: usize, off: u64) -> u64 {
    assert!(off + 8 <= PAGE);
    // SAFETY: inside the frame (checked).
    unsafe { read_volatile((FRAMES.addr(frame) + off) as *const u64) }
}

fn fill_user() -> bool {
    let a07 = probe_addr();
    for (i, w) in PROBE_WORDS.iter().enumerate() {
        // SAFETY: reading the kernel's own text (64 bytes).
        let got = unsafe { read_volatile((a07 + 4 * i as u64) as *const u32) };
        poke(F_TEXT, 4 * i as u64, got);
        if got != *w {
            return false;
        }
    }
    let (b03, end) = (
        core::ptr::addr_of!(tirol_b03_probe) as u64,
        core::ptr::addr_of!(tirol_b03_probe_end) as u64,
    );
    if end - b03 != B03_LEN as u64 {
        return false;
    }
    for i in 0..B03_LEN as u64 / 4 {
        // SAFETY: reading the kernel's own text (B03_LEN bytes).
        let w = unsafe { read_volatile((b03 + 4 * i) as *const u32) };
        poke(F_TEXT, B03_OFF + 4 * i, w);
    }
    // A valid instruction pair in every non-executable page, so an NX
    // failure would show up as a clean Exit(13) instead of a fault.
    for f in [F_RODATA, F_STACK, F_DATA, F_GUARD_NEG] {
        poke(f, NX_SLOT, SVC_13);
        poke(f, NX_SLOT + 4, B_SELF);
    }
    poke(F_RODATA, 0, RODATA_PATTERN[0]);
    poke(F_RODATA, 8, RODATA_PATTERN[1]);
    true
}

// ---------------------------------------------------------------- launches

struct Run {
    result: Result<Outcome, EnterError>,
    frame: TrapFrame,
}

fn launch(pc: u64, regs: [u64; 31], sp: u64) -> Run {
    let mut frame = TrapFrame::new_user(pc, sp);
    frame.x = regs;
    // SAFETY: user PCs are inside the EL0 text page or deliberately target
    // non-executable memory; every other address the probes touch is either
    // a user page or a privileged mapping EL0 cannot reach.
    let result = unsafe { run_user(&mut frame) };
    Run { result, frame }
}

fn regs_with(x0: u64, x1: Option<u64>) -> [u64; 31] {
    let mut r = sentinels();
    r[0] = x0;
    if let Some(v) = x1 {
        r[1] = v;
    }
    r
}

/// True when the frame returned by a fault equals what went in, except x0
/// when the probe computes it, and still targets EL0t.
fn kept(run: &Run, regs: &[u64; 31], sp: u64, x0_after: Option<u64>) -> &'static str {
    let mut want = *regs;
    if let Some(v) = x0_after {
        want[0] = v;
    }
    if run.frame.x == want && run.frame.sp_el0 == sp && run.frame.spsr_el1 & SPSR_MODE_MASK == 0 {
        "KEPT"
    } else {
        "LOST"
    }
}

fn relaunch(after: &str) {
    let run = launch(TEXT + ENTRY_EXIT as u64, [0; 31], STACK_TOP);
    out!("EL0Q RELAUNCH {after} {:?}", run.result);
}

/// One user fault case followed by a fresh good launch.
fn fault_case(name: &str, pc: u64, x0: u64, x1: Option<u64>, x0_after: Option<u64>) {
    let regs = regs_with(x0, x1);
    LAST_FAR.store(0, Ordering::Relaxed);
    let run = launch(pc, regs, STACK_TOP);
    // FAR is only meaningful for aborts (UNKNOWN for BRK, UDF, ...).
    let abort = matches!(
        run.result,
        Ok(Outcome::Fault(
            Fault::Data { .. } | Fault::Instruction { .. }
        ))
    );
    let far = LAST_FAR.load(Ordering::Relaxed);
    out!(
        "EL0Q CASE {name} {:?} elr={} far={} regs={}",
        run.result,
        Loc(run.frame.elr_el1),
        if abort { Loc(far) } else { Loc(NO_FAR) },
        kept(&run, &regs, STACK_TOP, x0_after)
    );
    relaunch(name);
}

#[unsafe(no_mangle)]
extern "C" fn el0_main() -> ! {
    out!("EL0Q BEGIN");
    let mmfr0 = mmfr0();
    if granule16(mmfr0) == 0 {
        out!("EL0Q FAIL GRANULE tgran16={}", granule16(mmfr0));
        halt();
    }
    // User frames are filled while the MMU is off; afterwards the kernel
    // alias is read-only.
    let probes = fill_user();
    let tables = build_tables();
    // SAFETY: EL1 (QEMU ELF boot), MMU off, tables map code, data, stack and UART.
    unsafe { enable(&tables, mmfr0) };
    let sctlr: u64;
    // SAFETY: read-only system register.
    unsafe { asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack)) };
    out!(
        "EL0Q MMU {} page_shift={} va_bits={} wxn={}",
        if sctlr & 1 == 1 { "ON" } else { "OFF" },
        desc::SHIFT,
        desc::VA_BITS,
        (sctlr >> 19) & 1
    );
    match tables.wx {
        Ok(_) => out!("EL0Q WX CLEAN"),
        Err(v) => out!("EL0Q WX {v:?}"),
    }
    sync_user_icache();
    out!("EL0Q PROBES {}", if probes { "MATCH" } else { "DIFFER" });
    // SAFETY: EL1; replaces the (absent) boot vectors.
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);

    // SVC, resume and register preservation (A07 round trip at EL0 with MMU).
    let run = launch(TEXT + ENTRY_ROUND_TRIP as u64, sentinels(), SENTINEL_SP);
    let regs = if first_bad(&run.frame, true).is_none()
        && run.frame.x[0] == RESULT_X0
        && run.frame.sp_el0 == SENTINEL_SP
    {
        "KEPT"
    } else {
        "LOST"
    };
    out!(
        "EL0Q CASE round_trip {:?} elr={} regs={regs}",
        run.result,
        Loc(run.frame.elr_el1)
    );
    relaunch("round_trip");
    if cfg!(feature = "neg-early-abort") {
        // Negative control: an unplanned kernel fault between two user launches.
        // SAFETY: deliberately faulting read; the trap layer must panic.
        let _ = unsafe { read_volatile(GUARD as *const u64) };
    }
    let run = launch(TEXT + ENTRY_EXIT as u64, [0; 31], STACK_TOP);
    out!(
        "EL0Q CASE exit {:?} elr={}",
        run.result,
        Loc(run.frame.elr_el1)
    );

    // Positive controls: what EL0 may do.
    LAST_X1.store(0, Ordering::Relaxed);
    let run = launch(TEXT + ENTRY_LOAD as u64, regs_with(RODATA, None), STACK_TOP);
    let read = LAST_X1.load(Ordering::Relaxed) == RODATA_PATTERN[0];
    out!(
        "EL0Q CASE rodata_read {:?} x1={}",
        run.result,
        if read { "PATTERN" } else { "WRONG" }
    );
    let run = launch(
        TEXT + B03_STORE,
        regs_with(DATA + 0x40, Some(STORE_VALUE)),
        STACK_TOP,
    );
    out!(
        "EL0Q CASE data_write {:?} stored={}",
        run.result,
        if peek(F_DATA, 0x40) == STORE_VALUE {
            "yes"
        } else {
            "no"
        }
    );
    let run = launch(TEXT + B03_STACK_RW, [0; 31], STACK_TOP);
    out!("EL0Q CASE stack_rw {:?}", run.result);

    // Faults. Each must end only its own launch; the next launch runs clean.
    let load = TEXT + ENTRY_LOAD as u64;
    let store = TEXT + B03_STORE;
    let jump = TEXT + B03_JUMP;
    fault_case("guard_read", load, GUARD + 0x10, None, None);
    fault_case(
        "stack_guard",
        TEXT + B03_STACK_GUARD,
        0,
        None,
        Some(STACK_TOP - 2 * PAGE),
    );
    fault_case("kernel_read", load, KSECRET.as_ptr() as u64, None, None);
    fault_case("mmio_read", load, UART, None, None);
    fault_case("text_write", store, TEXT + 0x38, Some(STORE_VALUE), None);
    fault_case(
        "rodata_write",
        store,
        RODATA + 0x20,
        Some(STORE_VALUE),
        None,
    );
    fault_case("nx_stack", jump, STACK + NX_SLOT, None, None);
    fault_case("nx_data", jump, DATA + NX_SLOT, None, None);
    fault_case("nx_rodata", jump, RODATA + NX_SLOT, None, None);
    fault_case("exec_guard", jump, GUARD + NX_SLOT, None, None);
    fault_case(
        "exec_kernel",
        jump,
        probe_addr() + ENTRY_EXIT as u64,
        None,
        None,
    );
    fault_case("brk", TEXT + ENTRY_BRK as u64, 0, None, None);

    // A fault the supervisor handles: skip the load and resume the same run.
    FIXUP_NEXT_FAULT.store(true, Ordering::Relaxed);
    LAST_X1.store(0, Ordering::Relaxed);
    let run = launch(load, regs_with(GUARD + 0x10, None), STACK_TOP);
    FIXUP_NEXT_FAULT.store(false, Ordering::Relaxed);
    out!(
        "EL0Q CASE fault_resume {:?} elr={} x1={}",
        run.result,
        Loc(run.frame.elr_el1),
        if LAST_X1.load(Ordering::Relaxed) == sentinel(1) {
            "KEPT"
        } else {
            "CHANGED"
        }
    );

    // The kernel state survived every fault.
    out!(
        "EL0Q KSECRET {}",
        if KSECRET.load(Ordering::Relaxed) == 0x6b5e_c7e7 {
            "INTACT"
        } else {
            "CHANGED"
        }
    );

    out!("EL0Q KERNEL_ABORT_NEXT");
    // SAFETY: deliberate EL1 data abort on the unmapped user guard page. The
    // trap layer must classify it as a kernel panic and halt.
    let v = unsafe { read_volatile(GUARD as *const u64) };
    out!("EL0Q RETURNED_FROM_KERNEL_ABORT {v:#x}");
    halt();
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("EL0Q RUST_PANIC");
    halt();
}
