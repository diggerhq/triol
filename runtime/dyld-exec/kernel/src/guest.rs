//! L02-3 kernel: runs L02's guest dyld at EL0 on K02's Mach VM.
//!
//! Boot is K02's probe (kernel/machvm/qemu) as L07 uses it, unchanged: A01 plan, B01
//! kernel map, A07 vectors, `tirol-machvm` for user memory, B08 for the task's FP/SIMD
//! file. Each launch gets a fresh machvm map holding only what an exec hands an
//! interpreter: `/usr/lib/dyld` (looked up with C05's `interp::resolve` in a C05
//! `GuestStore`), the store blob (read-only), the TDH0 handoff page (read-only) and a
//! C05 argument block on the stack. dyld maps every other image itself; its
//! mmap/mprotect/munmap become `Vm::allocate`/`protect`/`deallocate`, and EL0 aborts go
//! to `Vm::fault`. Output is the T0 protocol (docs/contracts.md); writes are hex in
//! `T0 DATA`.
//!
//! Unsafe rationale: single vCPU, interrupts masked, no reentrancy. `ST` is written
//! once by kmain; kmain and the trap callbacks take it in turn, never at once (kmain
//! holds no reference to it across `run_user`). The heap is a bump arena reset between
//! launches, when nothing allocated during the launch is alive.
extern crate alloc;

use alloc::vec::Vec;
use core::arch::{asm, global_asm};
use core::cell::RefCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use tirol_boot::{
    parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP, RAM_BASE,
    UART_BASE,
};
use tirol_fpsimd::{arch as fp, FpState};
use tirol_link_plan::{macho, trie};
use tirol_machvm::abi::*;
use tirol_machvm::vm::MAX_ENTRIES;
use tirol_machvm::{Access, Env, Fail, Fault as VmFault, MapId, Vm};
use tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Result};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table;
use tirol_mmu::{Arch, Machine, Memory};
use tirol_start::{interp, stack, GuestStore, Kind};
use tirol_traps::{
    arch as traps, Callbacks, ExceptionInfo, Fault, Outcome, PanicReason, TrapContext, TrapFrame,
};

global_asm!(include_str!("entry.S"));

extern "C" {
    static __kernel_start: u8;
    static __boot_start: u8;
    static __boot_end: u8;
    static __text_end: u8;
    static __rodata_end: u8;
    static __rw_end: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
    fn mmu_on(ttbr0: u64, ttbr1: u64, tcr: u64, mair: u64, sctlr: u64, lo: u64, hi: u64) -> !;
}

/// Resident user frames: K02 caps one Vm at MAX_PAGES (128); room for that plus slack.
const USER_FRAMES: usize = 160;
const TABLE_FRAMES: usize = 64;
/// The VM's own ASID in the frame allocator (object pages are owned by the VM, not a task).
const OWNER: Asid = 200;
const LO: u64 = 0x1_0000_0000;
const HI: u64 = 1 << 47;

// ---------------------------------------------------------------- memory and arch

/// Physical memory through a fixed offset: 0 with the MMU off, KOFF after.
struct Lin(u64);

impl Memory for Lin {
    fn load(&self, pa: u64) -> u64 {
        // SAFETY: table slots inside frames the caller owns, through the linear map.
        unsafe { read_volatile((pa + self.0) as *const u64) }
    }
    fn store(&mut self, pa: u64, v: u64) {
        // SAFETY: as for load; table frames are 8-byte aligned RAM.
        unsafe { write_volatile((pa + self.0) as *mut u64, v) }
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        for (i, b) in buf.iter_mut().enumerate() {
            // SAFETY: Machine checked the kernel mapping before calling.
            *b = unsafe { read_volatile((pa + self.0 + i as u64) as *const u8) };
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        for (i, b) in data.iter().enumerate() {
            // SAFETY: Machine checked the kernel mapping is writable.
            unsafe { write_volatile((pa + self.0 + i as u64) as *mut u8, *b) };
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        let mut a = pa;
        while a < pa + len {
            self.store(a, 0);
            a += 8;
        }
        Ok(())
    }
}

const VA_FIELD: u64 = (1 << 44) - 1;

struct Cpu;

impl Arch for Cpu {
    fn tlbi_va(&mut self, asid: Asid, va: u64) {
        let arg = (u64::from(asid) << 48) | ((va >> 12) & VA_FIELD);
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi vae1is, {}", in(reg) arg, options(nostack)) }
    }
    fn tlbi_kva(&mut self, va: u64) {
        let arg = (va >> 12) & VA_FIELD;
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi vaae1is, {}", in(reg) arg, options(nostack)) }
    }
    fn tlbi_asid(&mut self, asid: Asid) {
        let arg = u64::from(asid) << 48;
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi aside1is, {}", in(reg) arg, options(nostack)) }
    }
    fn barrier(&mut self) {
        // SAFETY: barriers only.
        unsafe { asm!("dsb ish", "isb", options(nostack)) }
    }
    fn sync_icache(&mut self, kva: u64, len: u64) {
        let ctr: u64;
        // SAFETY: CTR_EL0 read.
        unsafe { asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack)) }
        let line = 4u64 << ((ctr >> 16) & 0xf);
        let mut a = kva & !(line - 1);
        while a < kva + len {
            // SAFETY: cleaning a mapped kernel line to PoU changes no contents.
            unsafe { asm!("dc cvau, {}", in(reg) a, options(nostack)) }
            a += line;
        }
        // SAFETY: cache maintenance and barriers only.
        unsafe { asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack)) }
    }
    fn set_ttbr0(&mut self, v: u64) {
        // SAFETY: EL1 runs from TTBR1; only EL0 translations change.
        unsafe { asm!("dsb ish", "msr ttbr0_el1, {}", "isb", in(reg) v, options(nostack)) }
    }
}

type Mach = Machine<Lin, Cpu>;

// ---------------------------------------------------------------- MMU-off phase

const POOL_TABLES: usize = 32;

#[repr(C, align(16384))]
struct Pool([[u64; 2048]; POOL_TABLES]);

static mut POOL: Pool = Pool([[0; 2048]; POOL_TABLES]);

#[derive(Clone, Copy)]
struct Handoff {
    empty: u64,
    pool_next: u64,
    pool_end: u64,
}

static mut HANDOFF: MaybeUninit<Handoff> = MaybeUninit::uninit();

/// Kernel-table pool (never freed): bootstrap and final TTBR1 tables.
struct Bump {
    next: u64,
    end: u64,
}

impl FrameSource for Bump {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> Result<u64> {
        if self.next >= self.end {
            return Err(Error::OutOfMemory);
        }
        self.next += PAGE;
        Ok(self.next - PAGE)
    }
    fn free(&mut self, _: Asid, _: u64) -> Result<()> {
        Err(Error::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
}

fn sym(p: *const u8) -> u64 {
    p as u64
}

fn early_puts(s: &str) {
    for b in s.bytes() {
        // SAFETY: PL011 data register at UART_BASE (MMU off).
        unsafe { write_volatile(UART_BASE as *mut u32, u32::from(b)) }
    }
}

fn early_fail(code: &str) -> ! {
    early_puts("T0 PANIC early ");
    early_puts(code);
    early_puts("\n");
    halt()
}

fn halt() -> ! {
    loop {
        // SAFETY: interrupts are masked; the host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn sysreg_mmfr0() -> u64 {
    let v: u64;
    // SAFETY: EL1 identification register.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) v, options(nomem, nostack)) }
    v
}

fn sections(off: u64) -> (Sections, Span) {
    let span = |a: u64, b: u64| Span {
        start: a - off,
        end: b - off,
    };
    let (ks, bs, be, te, re, we, sb, st) = (
        sym(addr_of!(__kernel_start)),
        sym(addr_of!(__boot_start)),
        sym(addr_of!(__boot_end)),
        sym(addr_of!(__text_end)),
        sym(addr_of!(__rodata_end)),
        sym(addr_of!(__rw_end)),
        sym(addr_of!(__stack_bottom)),
        sym(addr_of!(__stack_top)),
    );
    (
        Sections {
            text: span(ks, te),
            rodata: span(te, re),
            rw: span(re, we),
            guard: span(we, sb),
            boot: span(bs, be),
        },
        span(sb, st),
    )
}

/// MMU off: bootstrap TTBR1 map of the image, DTB window and PL011, identity map of
/// the boot page, then switch on and continue high.
#[no_mangle]
extern "C" fn boot_early() -> ! {
    let el: u64;
    // SAFETY: CurrentEL is readable at any EL.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack)) }
    if el != 4 {
        early_fail("EL");
    }
    let mmfr0 = sysreg_mmfr0();
    if !supports_16k(mmfr0) {
        early_fail("GRANULE");
    }
    let (sec, stack) = sections(0);
    let pool = sym(addr_of!(POOL) as *const u8);
    let mut bump = Bump {
        next: pool,
        end: pool + POOL_TABLES as u64 * PAGE,
    };
    let mut m = Lin(0);
    let kroot = table::new_table(&mut m, &mut bump, 1).unwrap_or_else(|_| early_fail("POOL"));
    let idroot = table::new_table(&mut m, &mut bump, 1).unwrap_or_else(|_| early_fail("POOL"));
    let empty = table::new_table(&mut m, &mut bump, 1).unwrap_or_else(|_| early_fail("POOL"));
    let span = |a: u64, b: u64| Span { start: a, end: b };
    let regions = [
        (span(RAM_BASE, RAM_BASE + DTB_CAP as u64), Prot::K_R),
        (sec.text, Prot::K_RX),
        (sec.rodata, Prot::K_R),
        (sec.rw, Prot::K_RW),
        (stack, Prot::K_RW),
        (span(UART_BASE, UART_BASE + PAGE), Prot::K_DEV),
    ];
    for (pa, prot) in regions {
        let r = kmap::Region { name: "", pa, prot };
        kmap::map_region(&mut m, &mut bump, kroot, KOFF, &r)
            .unwrap_or_else(|_| early_fail("BOOTSTRAP_MAP"));
    }
    let id = kmap::Region {
        name: "",
        pa: sec.boot,
        prot: Prot::K_RX,
    };
    kmap::map_region(&mut m, &mut bump, idroot, 0, &id).unwrap_or_else(|_| early_fail("IDMAP"));
    let tcr = desc::tcr(mmfr0 & 0xf);
    let mut sctlr: u64;
    // SAFETY: EL1 system register read.
    unsafe { asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack)) }
    // M, C, SA, SA0, I, WXN on; A off (as B01).
    sctlr |= 1 | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 12) | (1 << 19);
    sctlr &= !(1 << 1);
    let h = Handoff {
        empty,
        pool_next: bump.next,
        pool_end: bump.end,
    };
    // SAFETY: single vCPU; kmain reads it only after this write.
    unsafe { addr_of_mut!(HANDOFF).write(MaybeUninit::new(h)) };
    // SAFETY: the bootstrap tables map this image in TTBR1 and its boot page in TTBR0.
    unsafe {
        mmu_on(
            idroot,
            kroot,
            tcr,
            desc::MAIR,
            sctlr,
            sec.text.start,
            stack.end,
        )
    }
}

// ---------------------------------------------------------------- console

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let base = UART_BASE + KOFF;
        for b in s.bytes() {
            // SAFETY: the PL011 page is mapped Device-nGnRE at UART_BASE+KOFF.
            unsafe {
                while read_volatile((base + 0x18) as *const u32) & (1 << 5) != 0 {
                    core::hint::spin_loop();
                }
                write_volatile(base as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

fn fail(what: fmt::Arguments<'_>) -> ! {
    out!("T0 PANIC {what}");
    halt()
}

#[panic_handler]
fn panic(p: &core::panic::PanicInfo<'_>) -> ! {
    let sctlr: u64;
    // SAFETY: EL1 system register read.
    unsafe { asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack)) }
    if sctlr & 1 == 0 {
        early_fail("PANIC");
    }
    fail(format_args!("panic {}", p.message()))
}

// ---------------------------------------------------------------- heap

/// C05 and A12 allocate (store entries, the store blob, parsed segments, the argument
/// block). A bump arena in .bss, rewound to its mark after each launch.
const HEAP: usize = 4 << 20;

#[repr(C, align(16384))]
struct Arena([u8; HEAP]);

static mut ARENA: Arena = Arena([0; HEAP]);
static mut HEAP_NEXT: usize = 0;
static mut HEAP_HIGH: usize = 0;

struct Bumper;

// SAFETY: blocks never overlap (the cursor only moves past handed-out blocks; it is
// rewound only by `heap_reset`, called when no block from after the mark is alive);
// single vCPU, and traps never allocate while kmain is allocating (callbacks run only
// while kmain waits in run_user).
unsafe impl core::alloc::GlobalAlloc for Bumper {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        let base = addr_of_mut!(ARENA) as usize;
        // SAFETY: see the impl comment.
        let next = unsafe { &mut *addr_of_mut!(HEAP_NEXT) };
        let start = (base + *next + l.align() - 1) & !(l.align() - 1);
        let end = start - base + l.size();
        if end > HEAP {
            return core::ptr::null_mut();
        }
        *next = end;
        // SAFETY: as above.
        unsafe {
            let high = &mut *addr_of_mut!(HEAP_HIGH);
            *high = (*high).max(end);
        }
        start as *mut u8
    }
    unsafe fn dealloc(&self, p: *mut u8, l: core::alloc::Layout) {
        let base = addr_of_mut!(ARENA) as usize;
        // SAFETY: see the impl comment.
        let next = unsafe { &mut *addr_of_mut!(HEAP_NEXT) };
        if p as usize + l.size() == base + *next {
            *next = p as usize - base;
        }
    }
}

#[global_allocator]
static ALLOC: Bumper = Bumper;

fn heap_mark() -> usize {
    // SAFETY: plain read between launches.
    unsafe { *addr_of!(HEAP_NEXT) }
}

/// Only between launches, once every value allocated after `mark` is dropped.
fn heap_reset(mark: usize) {
    // SAFETY: as documented; nothing else runs.
    unsafe { *addr_of_mut!(HEAP_NEXT) = mark }
}

fn heap_high() -> usize {
    // SAFETY: plain read between launches.
    unsafe { *addr_of!(HEAP_HIGH) }
}

// ---------------------------------------------------------------- launch table

/// One launch, written by tools/run.py (see README.md). `files` are store entries
/// (path, C05 kind, index into BLOBS) in store order.
struct Case {
    name: &'static str,
    /// dyld, store, handoff, arena, arena size, stack top.
    lay: [u64; 6],
    lazy: bool,
    handoff_version: u16,
    main: &'static str,
    args: &'static [&'static str],
    env: &'static [&'static str],
    apple: &'static [&'static str],
    files: &'static [(&'static str, u32, usize)],
}

include!(concat!(::core::env!("OUT_DIR"), "/cases.rs"));

// ---------------------------------------------------------------- VM state and traps

/// How a launch ended, as the trap callbacks saw it.
#[derive(Clone, Copy, Debug)]
enum End {
    Exit(i32),
    /// abort_with_payload: the process ends with SIGABRT.
    Abort,
    Unsupported,
    Fault(&'static str),
}

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    /// The running launch while at EL0: number and map.
    cur: Option<(u32, MapId)>,
    end: Option<End>,
    /// neg-skip-text-rx: whether the one skipped R+X request has happened.
    skipped: bool,
    /// Calls served this launch (kept for the diagnostic only).
    calls: [u32; 3],
}

static mut ST: MaybeUninit<State> = MaybeUninit::uninit();

fn st() -> &'static mut State {
    // SAFETY: see the module comment; initialised by kmain before the first use.
    unsafe { (*addr_of_mut!(ST)).assume_init_mut() }
}

macro_rules! env {
    ($s:expr) => {
        Env {
            mmu: &$s.cell,
            frames: &mut $s.frames,
            tables: &mut $s.tables,
        }
    };
}

/// Darwin BSD numbers L02's dyld and fixtures use; anything else is `bsd_<n>`.
const SYS_EXIT: u64 = 1;
const SYS_WRITE: u64 = 4;
const SYS_GETPID: u64 = 20;
const SYS_MUNMAP: u64 = 73;
const SYS_MPROTECT: u64 = 74;
const SYS_MMAP: u64 = 197;
const SYS_ABORT_WITH_PAYLOAD: u64 = 521;
/// Test configuration only (L02 harness call): resident frames of the task's map.
const DIAG_FRAMES: u64 = 0x7f01;
/// Carry flag in SPSR: the Darwin syscall error convention.
const PSR_C: u64 = 1 << 29;
const ENOMEM: u64 = 12;
const EACCES: u64 = 13;
const EFAULT: u64 = 14;
const EBADF: u64 = 9;
const EINVAL: u64 = 22;
const ENOSYS: u64 = 78;
const PROT_READ: u64 = 1;
const PROT_WRITE: u64 = 2;
const PROT_EXEC: u64 = 4;
const MAP_PRIVATE_FIXED_ANON: u64 = 0x1012;
/// dyld's abort namespace and its "unsupported" code (L02 README).
const OS_REASON_DYLD: u64 = 6;
const DYLD_UNSUPPORTED: u64 = 0x7f;
const STACK_PAGES: u64 = 16;
const PID: u64 = 77;
const DYLD_PATH: &str = "/usr/lib/dyld";
const DYLD_ENTRY: &str = "__dyld_start";

fn bad(frame: &mut TrapFrame, errno: u64) -> Outcome {
    frame.x[0] = errno;
    frame.spsr_el1 |= PSR_C;
    Outcome::Resume
}

fn ok(frame: &mut TrapFrame, v: u64) -> Outcome {
    frame.x[0] = v;
    frame.spsr_el1 &= !PSR_C;
    Outcome::Resume
}

/// `[va, va+len)` page aligned, non-empty, inside the 47-bit user range.
fn range_ok(va: u64, len: u64) -> bool {
    len != 0
        && va % PAGE == 0
        && len % PAGE == 0
        && va.checked_add(len).is_some_and(|e| e <= 1 << 47)
}

/// Entries in `map`, walked with `Vm::region` (K02 has no per-map count).
fn entries(vm: &Vm, map: MapId) -> usize {
    let (mut at, mut k) = (0u64, 0);
    while let Ok(r) = vm.region(map, at) {
        k += 1;
        at = r.start + r.size;
    }
    k
}

/// What a K02 answer means to a BSD memory call. A capacity refusal is also named on
/// the serial line: Darwin would not refuse here, so it is a Tirol limit, not an answer.
fn errno(n: u32, map: MapId, f: Fail) -> u64 {
    match f {
        Fail::Kern(KERN_RESOURCE_SHORTAGE) => {
            if entries(&st().vm, map) >= MAX_ENTRIES {
                out!("T0 UNSUPPORTED {n} machvm_map_entries_full");
            } else {
                out!("T0 UNSUPPORTED {n} machvm_resource_shortage");
            }
            ENOMEM
        }
        Fail::Kern(KERN_PROTECTION_FAILURE) => EACCES,
        Fail::Kern(KERN_INVALID_ARGUMENT) => EINVAL,
        Fail::Kern(_) => ENOMEM,
        Fail::Unsupported(what) => {
            out!("T0 UNSUPPORTED {n} {what}");
            EINVAL
        }
        Fail::Hw(e) => fail(format_args!("machvm hardware {e:?}")),
    }
}

/// B08: every callback that may resume the task saves and restores its FP/SIMD file.
static mut FP: FpState = FpState::INITIAL;

fn with_fp(f: impl FnOnce() -> Outcome) -> Outcome {
    // SAFETY: EL1 trap path of the one running task, FPEN enabled by start_task; FP is
    // touched only here and in launch() before the first eret.
    unsafe { fp::preserve(&mut *addr_of_mut!(FP), |_| f()) }
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    with_fp(|| serve_svc(frame, imm))
}

fn serve_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let s = st();
    let Some((n, map)) = s.cur else {
        return Outcome::KernelPanic;
    };
    if imm != 0x80 {
        out!("T0 UNSUPPORTED {n} svc_{imm:x}");
        s.end = Some(End::Unsupported);
        return Outcome::Exit(0);
    }
    let x16 = frame.x[16];
    if (x16 as i64) < 0 {
        out!(
            "T0 UNSUPPORTED {n} mach_trap_{}",
            (x16 as i64).unsigned_abs()
        );
        return bad(frame, ENOSYS);
    }
    let a = frame.x;
    match x16 {
        SYS_EXIT => {
            s.end = Some(End::Exit(a[0] as i32));
            Outcome::Exit(0)
        }
        SYS_WRITE => {
            let (fd, mut va, mut len) = (a[0], a[1], a[2]);
            if fd != 1 && fd != 2 {
                return bad(frame, EBADF);
            }
            if len > 65536 {
                return bad(frame, EFAULT);
            }
            let total = len;
            let mut buf = [0u8; 64];
            while len > 0 {
                let k = len.min(buf.len() as u64) as usize;
                if s.vm.copy_in(env!(s), map, va, &mut buf[..k]).is_err() {
                    return bad(frame, EFAULT);
                }
                let mut line = Console;
                let _ = write!(line, "T0 DATA {n} {fd} ");
                for b in &buf[..k] {
                    let _ = write!(line, "{b:02x}");
                }
                let _ = writeln!(line);
                va += k as u64;
                len -= k as u64;
            }
            ok(frame, total)
        }
        SYS_GETPID => ok(frame, PID),
        SYS_MMAP => {
            let (va, len, prot, flags, fd, off) = (a[0], a[1], a[2], a[3], a[4], a[5]);
            if flags != MAP_PRIVATE_FIXED_ANON || fd as i64 != -1 || off != 0 {
                out!("T0 UNSUPPORTED {n} mmap_flags");
                return bad(frame, EINVAL);
            }
            if !range_ok(va, len) {
                return bad(frame, EINVAL);
            }
            if prot & (PROT_WRITE | PROT_EXEC) == PROT_WRITE | PROT_EXEC {
                return bad(frame, EACCES);
            }
            if prot == 0 || prot & !7 != 0 {
                return bad(frame, EINVAL);
            }
            s.calls[0] += 1;
            // Fixed, no overwrite: an occupied range is ENOMEM, as Darwin without MAP_FIXED
            // replacement would; dyld never asks to replace.
            match s.vm.allocate(env!(s), map, va, len, VM_FLAGS_FIXED) {
                Ok(_) => {}
                Err(f) => return bad(frame, errno(n, map, f)),
            }
            if prot != PROT_READ | PROT_WRITE {
                if let Err(f) = s.vm.protect(env!(s), map, va, len, false, prot as u32) {
                    let _ = s.vm.deallocate(env!(s), map, va, len);
                    return bad(frame, errno(n, map, f));
                }
            }
            ok(frame, va)
        }
        SYS_MPROTECT => {
            let (va, len, prot) = (a[0], a[1], a[2]);
            if !range_ok(va, len) {
                return bad(frame, EINVAL);
            }
            if prot & (PROT_WRITE | PROT_EXEC) == PROT_WRITE | PROT_EXEC {
                return bad(frame, EACCES);
            }
            if prot & !7 != 0 {
                return bad(frame, EINVAL);
            }
            s.calls[1] += 1;
            if cfg!(feature = "neg-skip-text-rx") && prot == PROT_READ | PROT_EXEC && !s.skipped {
                s.skipped = true;
                return ok(frame, 0);
            }
            match s.vm.protect(env!(s), map, va, len, false, prot as u32) {
                Ok(()) => ok(frame, 0),
                Err(f) => bad(frame, errno(n, map, f)),
            }
        }
        SYS_MUNMAP => {
            let (va, len) = (a[0], a[1]);
            if !range_ok(va, len) {
                return bad(frame, EINVAL);
            }
            s.calls[2] += 1;
            match s.vm.deallocate(env!(s), map, va, len) {
                Ok(()) => ok(frame, 0),
                Err(f) => bad(frame, errno(n, map, f)),
            }
        }
        SYS_ABORT_WITH_PAYLOAD => {
            // (namespace, code, payload, payload_size, reason, flags)
            if a[0] == OS_REASON_DYLD && a[1] == DYLD_UNSUPPORTED {
                let mut p = [0u8; 27];
                let k = (a[3] as usize).min(p.len());
                let got = s.vm.copy_in(env!(s), map, a[2], &mut p[..k]).is_ok();
                let p = &p[..k];
                let k = p.iter().position(|&c| c == 0).unwrap_or(k);
                let p = &p[..k];
                if got
                    && !p.is_empty()
                    && p.iter()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
                {
                    let what = core::str::from_utf8(p).unwrap_or("x");
                    out!("T0 UNSUPPORTED {n} dyld_{what}");
                } else {
                    out!("T0 UNSUPPORTED {n} dyld_unnamed");
                }
            }
            s.end = Some(End::Abort);
            Outcome::Exit(0)
        }
        DIAG_FRAMES => ok(frame, s.vm.resident_frames() as u64),
        _ => {
            out!("T0 UNSUPPORTED {n} bsd_{x16}");
            bad(frame, ENOSYS)
        }
    }
}

fn user_fault(frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    with_fp(|| serve_fault(frame, info, fault))
}

fn serve_fault(_frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    let s = st();
    let Some((n, map)) = s.cur else {
        return Outcome::KernelPanic;
    };
    let access = match fault {
        Fault::Data { write: true, .. } => Access::Write,
        Fault::Data { .. } => Access::Read,
        Fault::Instruction { .. } => Access::Exec,
        Fault::Breakpoint(_) => {
            s.end = Some(End::Fault("BREAKPOINT"));
            return Outcome::Fault(fault);
        }
        _ => {
            s.end = Some(End::Fault("EXCEPTION"));
            return Outcome::Fault(fault);
        }
    };
    let far = info.far_el1;
    match s.vm.fault(env!(s), map, far, access) {
        Ok(VmFault::Resolved) => Outcome::Resume,
        Ok(VmFault::Exception { .. }) => {
            // An instruction fetch from a mapped, writable, non-executable page: code
            // that was never made R+X (the W^X check this ticket names).
            let wx = access == Access::Exec
                && s.vm.region(map, far).is_ok_and(|r| {
                    r.start <= far
                        && far - r.start < r.size
                        && r.protection & VM_PROT_WRITE != 0
                        && r.protection & VM_PROT_EXECUTE == 0
                });
            s.end = Some(End::Fault(if wx { "WX_VIOLATION" } else { "BAD_ACCESS" }));
            Outcome::Fault(fault)
        }
        Err(Fail::Unsupported(what)) => {
            out!("T0 UNSUPPORTED {n} {what}");
            s.end = Some(End::Unsupported);
            Outcome::Fault(fault)
        }
        Err(f) => fail(format_args!("vm fault {f:?} far={far:#x}")),
    }
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "T0 PANIC trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
        ctx.info.esr_el1,
        ctx.info.far_el1,
        ctx.frame.elr_el1
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

// ---------------------------------------------------------------- exec of dyld

/// Why an exec was refused before EL0 (a loader refusal, `T0 FAULT n <reason>`).
type Refusal = &'static str;

fn page_up(v: u64) -> u64 {
    (v + PAGE - 1) & !(PAGE - 1)
}

/// Map `data` at `va` (fresh, fixed), then set `prot` unless it is the default R+W.
fn place(
    map: MapId,
    va: u64,
    size: u64,
    data: &[u8],
    prot: u32,
) -> core::result::Result<(), Refusal> {
    let s = st();
    let size = page_up(size.max(data.len() as u64));
    s.vm.allocate(env!(s), map, va, size, VM_FLAGS_FIXED)
        .map_err(|_| "EXEC_MAP")?;
    if !data.is_empty() {
        s.vm.copy_out(env!(s), map, va, data)
            .map_err(|_| "EXEC_COPY")?;
    }
    if prot != VM_PROT_READ | VM_PROT_WRITE {
        s.vm.protect(env!(s), map, va, size, false, prot)
            .map_err(|_| "EXEC_PROTECT")?;
    }
    Ok(())
}

/// TDH0, L02's handoff v0 (runtime/dyld README): 72-byte header, then the main path.
fn handoff(c: &Case, store_size: u64) -> Vec<u8> {
    let [dyld, store, _, arena, arena_size, _] = c.lay;
    let mut h = Vec::with_capacity(72 + c.main.len() + 1);
    h.extend_from_slice(&0x3048_4454u32.to_le_bytes());
    h.extend_from_slice(&c.handoff_version.to_le_bytes());
    h.extend_from_slice(&72u16.to_le_bytes());
    h.extend_from_slice(&(72 + c.main.len() as u32 + 1).to_le_bytes());
    h.extend_from_slice(&u32::from(c.lazy).to_le_bytes());
    for v in [PAGE, store, store_size, arena, arena_size] {
        h.extend_from_slice(&v.to_le_bytes());
    }
    h.extend_from_slice(&72u32.to_le_bytes());
    h.extend_from_slice(&(c.main.len() as u32).to_le_bytes());
    h.extend_from_slice(&dyld.to_le_bytes());
    h.extend_from_slice(c.main.as_bytes());
    h.push(0);
    h
}

/// What an exec of an interpreter does: build the C05 store, find dyld in it, map
/// dyld's segments, the store, the handoff and the argument block. Returns (pc, sp, x0).
fn exec(c: &Case, map: MapId) -> core::result::Result<(u64, u64, u64), Refusal> {
    let [dyld, store_va, handoff_va, _, _, stack_top] = c.lay;
    let mut store = GuestStore::new();
    for (path, kind, blob) in c.files {
        let kind = match kind {
            1 => Kind::Executable,
            2 => Kind::Dylib,
            _ => Kind::Interpreter,
        };
        store
            .add(path, kind, BLOBS[*blob].to_vec())
            .map_err(|_| "STORE")?;
    }
    let e = interp::resolve(Some(DYLD_PATH), &store).map_err(|_| "NO_INTERPRETER")?;
    // C05's interp::shape wants `__tirol_start`; L02's dyld exports `__dyld_start`
    // (README "Findings"), so the entry is looked up here with A12's parsers.
    let img = macho::parse(&e.bytes).map_err(|_| "INTERPRETER_MALFORMED")?;
    let t = img
        .exports_trie
        .or(img.dyld_info.map(|d| d.export))
        .ok_or("INTERPRETER_NO_EXPORTS")?;
    let (o, len) = (t.off as usize, t.size as usize);
    let bytes = e.bytes.get(o..o + len).ok_or("INTERPRETER_MALFORMED")?;
    let ex = trie::exports(bytes, o as u64).map_err(|_| "INTERPRETER_MALFORMED")?;
    let off = ex
        .iter()
        .find(|x| x.name == DYLD_ENTRY && !x.absolute)
        .ok_or("INTERPRETER_NO_ENTRY")?
        .offset;
    let base = img.base();
    let slide = dyld.checked_sub(base).ok_or("INTERPRETER_LAYOUT")?;
    let pc = dyld + off;
    let mut in_text = false;
    for sg in &img.segments {
        if sg.vmsize == 0 {
            continue;
        }
        let file = e
            .bytes
            .get(sg.fileoff as usize..(sg.fileoff + sg.filesize) as usize)
            .ok_or("INTERPRETER_MALFORMED")?;
        let va = sg.vmaddr + slide;
        place(map, va, sg.vmsize, file, sg.initprot & 7)?;
        in_text |= sg.initprot & 7 == 5 && pc >= va && pc - va < sg.vmsize;
    }
    if !in_text {
        return Err("INTERPRETER_ENTRY");
    }
    let blob = store.blob();
    place(map, store_va, blob.len() as u64, &blob, VM_PROT_READ)?;
    let h = handoff(c, blob.len() as u64);
    place(map, handoff_va, PAGE, &h, VM_PROT_READ)?;
    let block = stack::build(stack_top, c.args, c.env, c.apple).map_err(|_| "ARGS")?;
    let sbase = stack_top - STACK_PAGES * PAGE;
    if block.sp < sbase {
        return Err("ARGS");
    }
    place(
        map,
        sbase,
        STACK_PAGES * PAGE,
        &[],
        VM_PROT_READ | VM_PROT_WRITE,
    )?;
    let s = st();
    s.vm.copy_out(env!(s), map, block.sp, &block.bytes)
        .map_err(|_| "EXEC_COPY")?;
    Ok((pc, block.sp, handoff_va))
}

/// Run launch `n` to its end and tear its map down.
fn launch(n: u32, c: &Case) {
    out!("T0 START {n}");
    let asid = n as Asid;
    let map = {
        let s = st();
        kr("map_create", s.vm.map_create(env!(s), asid, LO, HI))
    };
    let mark = heap_mark();
    let entry = exec(c, map);
    heap_reset(mark);
    let (pc, sp, x0) = match entry {
        Ok(v) => v,
        Err(why) => {
            out!("T0 FAULT {n} {why}");
            let s = st();
            kr("map_destroy", s.vm.map_destroy(env!(s), map));
            return;
        }
    };
    let mut frame = TrapFrame {
        x: [0; 31],
        sp_el0: sp,
        elr_el1: pc,
        spsr_el1: 0,
    };
    frame.x[0] = x0;
    {
        let s = st();
        s.cur = Some((n, map));
        s.end = None;
        s.skipped = false;
        s.calls = [0; 3];
        s.cell
            .borrow_mut()
            .activate(asid)
            .unwrap_or_else(|e| fail(format_args!("activate {e:?}")));
        // SAFETY: EL1, before the task's first eret; FP holds no other task.
        unsafe { fp::start_task(&mut *addr_of_mut!(FP)) };
    }
    // SAFETY: the active TTBR0 holds only this task's machvm mappings (EL0 pages);
    // kernel memory is TTBR1 and EL1-only. The frame targets EL0t.
    let outcome = unsafe { traps::run_user(&mut frame) }
        .unwrap_or_else(|e| fail(format_args!("enter {e:?}")));
    let s = st();
    s.cell.borrow_mut().deactivate();
    s.cur = None;
    match (outcome, s.end) {
        (Outcome::Exit(0), Some(End::Exit(code))) => out!("T0 EXIT {n} {code}"),
        (Outcome::Exit(0), Some(End::Abort)) => out!("T0 SIGNAL {n} 6"),
        (Outcome::Exit(0), Some(End::Unsupported)) => {}
        (Outcome::Fault(_), Some(End::Unsupported)) => out!("T0 FAULT {n} UNSUPPORTED"),
        (Outcome::Fault(_), Some(End::Fault(k))) => out!("T0 FAULT {n} {k}"),
        (Outcome::Unsupported(u), _) => out!("T0 UNSUPPORTED {n} {}", unsup_name(u)),
        (o, e) => fail(format_args!("launch {n} outcome {o:?} end {e:?}")),
    }
    kr("map_destroy", s.vm.map_destroy(env!(s), map));
}

fn kr<T>(what: &str, r: core::result::Result<T, Fail>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}

fn unsup_name(u: tirol_traps::Unsupported) -> &'static str {
    match u {
        tirol_traps::Unsupported::FpSimd => "fp_simd",
        _ => "el0_exception",
    }
}
// ---------------------------------------------------------------- kmain

#[no_mangle]
extern "C" fn kmain() -> ! {
    // SAFETY: written by boot_early before the MMU was switched on.
    let h = unsafe { addr_of!(HANDOFF).read().assume_init() };
    let mut cpu = Cpu;
    cpu.set_ttbr0(h.empty);
    // SAFETY: TLB maintenance; nothing runs from TTBR0 any more.
    unsafe {
        asm!(
            "dsb ishst",
            "tlbi vmalle1",
            "dsb ish",
            "isb",
            options(nostack)
        )
    }
    // SAFETY: A07 vectors; we are at EL1 on SP_EL1.
    unsafe { traps::install_vectors() };
    traps::set_supervisor(&CALLBACKS);

    // SAFETY: the bootstrap map covers QEMU's DTB window read-only.
    let dtb = unsafe { core::slice::from_raw_parts((RAM_BASE + KOFF) as *const u8, DTB_CAP) };
    let facts = parse_virt(dtb).unwrap_or_else(|| fail(format_args!("DTB")));
    let mmfr0 = sysreg_mmfr0();
    let (midr, pfr0): (u64, u64);
    // SAFETY: EL1 identification registers.
    unsafe {
        asm!("mrs {}, MIDR_EL1", out(reg) midr, options(nomem, nostack));
        asm!("mrs {}, ID_AA64PFR0_EL1", out(reg) pfr0, options(nomem, nostack));
    }
    let (sec, stack) = sections(KOFF);
    let image = ImageSpans {
        kernel: Span {
            start: sec.text.start,
            end: stack.start,
        },
        stack,
    };
    let info: BootInfo = plan(&facts, &image, 1, CpuFeatures { midr, mmfr0, pfr0 })
        .unwrap_or_else(|e| fail(format_args!("{}", e.name())));
    let regions = kmap::plan(&info, &sec).unwrap_or_else(|_| fail(format_args!("KMAP_PLAN")));
    let mut bump = Bump {
        next: h.pool_next,
        end: h.pool_end,
    };
    let mut lin = Lin(KOFF);
    let kroot =
        table::new_table(&mut lin, &mut bump, 1).unwrap_or_else(|_| fail(format_args!("POOL")));
    for r in &regions[..regions.len() - 1] {
        kmap::map_region(&mut lin, &mut bump, kroot, KOFF, r)
            .unwrap_or_else(|_| fail(format_args!("KMAP_BUILD")));
    }
    // SAFETY: the final root maps this image, stack and console as the bootstrap did.
    unsafe {
        asm!("dsb ishst", "msr ttbr1_el1, {}", "isb", "tlbi vmalle1", "dsb ish", "isb",
             in(reg) kroot, options(nostack))
    }

    let free = info.free.start;
    let uf = USER_FRAMES as u64 * PAGE;
    let frames = FrameAllocator::new(Granule::K16, free, uf, &[])
        .unwrap_or_else(|_| fail(format_args!("FRAMES")));
    let tables = FrameAllocator::new(Granule::K16, free + uf, TABLE_FRAMES as u64 * PAGE, &[])
        .unwrap_or_else(|_| fail(format_args!("TABLES")));
    // Built in place: the state is larger than a debug kmain frame can copy around.
    // SAFETY: single vCPU; nothing reads ST before these writes, and every field is
    // written before st() is first called.
    unsafe {
        let p = (*addr_of_mut!(ST)).as_mut_ptr();
        addr_of_mut!((*p).frames).write(frames);
        addr_of_mut!((*p).vm).write(kr("Vm::new", Vm::new(&mut (*p).frames, OWNER)));
        addr_of_mut!((*p).tables).write(tables);
        addr_of_mut!((*p).cell).write(RefCell::new(Machine::new(Lin(KOFF), Cpu, kroot, h.empty)));
        addr_of_mut!((*p).cur).write(None);
        addr_of_mut!((*p).end).write(None);
        addr_of_mut!((*p).skipped).write(false);
        addr_of_mut!((*p).calls).write([0; 3]);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    out!("T0 BOOT {}", PAGE.trailing_zeros());
    for (i, c) in CASES.iter().enumerate() {
        let _ = c.name;
        launch(i as u32 + 1, c);
    }
    let s = st();
    out!(
        "T0 CLEAN {} {} objects={} exec_frames={} heap_high={}",
        s.frames.live_frames() as i64 - base.0 as i64,
        s.tables.live_frames() as i64 - base.1 as i64,
        s.vm.live_objects(),
        s.cell.borrow().exec_frames(),
        heap_high()
    );
    out!("T0 END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}
