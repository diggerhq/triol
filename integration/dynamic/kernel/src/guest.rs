//! C06: controlled dynamic execution. The B06 boot sequence (A01, B01, A07), then a
//! dynamic program launched by C05 (C03 binds it against the C04 libSystem and a
//! controlled guest dylib, the guest dyld runs initializers and main), checked and
//! turned into a task by B07, run at EL0 with B08 FP/SIMD and B02 calls, and ended
//! through B05. T0 records go to the PL011.
//!
//! Glue only: every policy decision belongs to a linked crate. What this file adds
//! (beyond the B06 copy) is a heap, a table-building hardware sink for C05, the guest
//! store and the launch order.
//!
//! Unsafe rationale: single vCPU, interrupts masked, no reentrancy. The statics below
//! are written only by kmain between user runs and read by the trap callbacks during
//! a run, never concurrently. Raw pointers in them point to kmain's locals, and kmain
//! never returns.
use core::arch::{asm, global_asm};
use core::cell::RefCell;
use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use tirol_boot::{
    parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP, INPUT_BASE,
    INPUT_LEN, RAM_BASE, UART_BASE,
};
use tirol_bsd::serial::{exit_record, unsupported_record, ByteOut, T0};
use tirol_bsd::{handle_svc, Diagnostics, Pid};
use tirol_fpsimd::{arch as fp, FpState};
use tirol_launch::{from_prepared, Task};
use tirol_memory::{
    Access, AddressSpace, Asid, Error, FrameAllocator, FrameSource, Granule, Probe, Result,
};
use tirol_memory::{Action, HwSink, Layout};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table;
use tirol_mmu::Mmu;
use tirol_mmu::{Arch, Machine, Memory, Phys};
use tirol_start::{GuestStore, Kind, LaunchRequest, StartError};
use tirol_tasks::{Backend, B01};
extern crate alloc;
use alloc::string::String;
use tirol_traps::{
    arch as traps, AbortKind, Callbacks, ExceptionInfo, Fault, Outcome, PanicReason, TrapContext,
    TrapFrame,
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

static PROG: &[u8] = include_bytes!(env!("TIROL_C06_PROG"));
static LIBSYSTEM: &[u8] = include_bytes!(env!("TIROL_C06_LIBSYSTEM"));
static LIBC06: &[u8] = include_bytes!(env!("TIROL_C06_LIBC06"));
static LIBC06_NOINIT: &[u8] = include_bytes!(env!("TIROL_C06_LIBC06_NOINIT"));
static LIBC06_BADFIXUP: &[u8] = include_bytes!(env!("TIROL_C06_LIBC06_BADFIXUP"));
static DYLD: &[u8] = include_bytes!(env!("TIROL_C06_DYLD"));

/// Pages per address space: A06 keeps one slot per mapped page or guard page.
const SLOTS: usize = 256;
/// User frames and translation-table frames, two disjoint A06 allocators in free RAM.
const USER_FRAMES: usize = 256;
const TABLE_FRAMES: usize = 64;
/// Bytes one launch may write per stream before B02 reports `write_limit`.
const STREAM_ROOM: u64 = 4096;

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

/// Plain values passed from the MMU-off phase to kmain.
#[derive(Clone, Copy)]
struct Handoff {
    empty: u64,
    pool_next: u64,
    pool_end: u64,
}

static mut HANDOFF: core::mem::MaybeUninit<Handoff> = core::mem::MaybeUninit::uninit();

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
        // SAFETY: A01 profile: PL011 data register at UART_BASE (MMU off).
        unsafe { write_volatile(UART_BASE as *mut u32, u32::from(b)) }
    }
}

fn early_fail(code: &str) -> ! {
    early_puts("TIROL FAIL ");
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

/// Physical section spans from linker symbols seen at offset `off`.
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
/// the boot page, then switch on and continue high. Integer work only.
#[no_mangle]
extern "C" fn boot_early() -> ! {
    early_puts("TIROL BOOT\n");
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
    if sec.text.start >= KOFF {
        early_fail("NOT_PHYSICAL");
    }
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
    unsafe { addr_of_mut!(HANDOFF).write(core::mem::MaybeUninit::new(h)) };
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

impl Console {
    fn byte(b: u8) {
        let base = UART_BASE + KOFF;
        // SAFETY: the PL011 page is mapped Device-nGnRE at UART_BASE+KOFF.
        unsafe {
            while read_volatile((base + 0x18) as *const u32) & (1 << 5) != 0 {
                core::hint::spin_loop();
            }
            write_volatile(base as *mut u32, u32::from(b));
        }
    }
}

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        s.bytes().for_each(Console::byte);
        Ok(())
    }
}

impl ByteOut for Console {
    fn put(&mut self, bytes: &[u8]) {
        bytes.iter().copied().for_each(Console::byte);
    }
}

macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

/// Diagnostic lines: only in the `diag` build, where the T0 runner must reject them.
macro_rules! diag {
    ($($t:tt)*) => {{ if cfg!(feature = "diag") { out!($($t)*); } }};
}

/// A fatal kernel error after BOOT: a T0 PANIC record, then stop.
fn panic_record(what: fmt::Arguments<'_>) -> ! {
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
    panic_record(format_args!("rust {}", p.message()))
}

// ---------------------------------------------------------------- the running task

#[path = "../../../../runtime/abort/handler.rs"]
mod signals;

/// What the trap callbacks need while a task runs at EL0.
struct Running {
    signing: TaskSlot<'static>,
    launch: u32,
    bsd: tirol_bsd::Task,
    signals: signals::Record,
    files: tirol_file_io::Files<'static>,
    space: *const AddressSpace<SLOTS>,
    fault: &'static str,
    svcs: u32,
}

static mut MACHINE: *const RefCell<Mach> = core::ptr::null();
// Single CPU and one live task. Keep the large F01 backing store off the EL1 stack.
static mut VFS: tirol_file_io::Vfs = tirol_file_io::Vfs::new();
static mut RUNNING: Option<Running> = None;

fn running() -> &'static mut Running {
    // SAFETY: see the module comment; set by kmain before run_user, cleared after.
    match unsafe { (*addr_of_mut!(RUNNING)).as_mut() } {
        Some(r) => r,
        None => panic_record(format_args!("trap without a running task")),
    }
}

/// The running task's FP/SIMD file while the kernel serves its traps (B08).
static mut FP: FpState = FpState::INITIAL;

/// B08: every callback that may resume the task saves and restores its FP/SIMD file.
fn with_fp(f: impl FnOnce() -> Outcome) -> Outcome {
    if cfg!(feature = "neg-no-fp") {
        return f();
    }
    // SAFETY: EL1 trap path of the one running task, FPEN enabled by start_task;
    // FP is touched only here and in kmain between runs (module comment).
    unsafe { fp::preserve(&mut *addr_of_mut!(FP), |_| f()) }
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    with_fp(|| serve_svc(frame, imm))
}

/// SVC from EL0: B02 decodes and serves it against the running task.
fn serve_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let r = running();
    r.svcs += 1;
    // The return address of the SVC: where in the guest the call came from.
    let site = frame.elr_el1;
    // The A07 callback passes the classified immediate, not ESR_EL1. For EC 0x15 the
    // ISS is exactly imm16, so this reconstructs the architectural syndrome (IL=1).
    let esr = (0x15u64 << 26) | (1 << 25) | u64::from(imm);
    let pid = r.bsd.pid().get() as u32;
    let rejected = match r.signals.handle(pid, esr, &frame.x) {
        signals::Decision::Terminate(signal) => {
            diag!(
                "TIROL DIAG SIGNAL launch={} pid={pid} site={site:#x} signal={}",
                r.launch,
                signal as u8
            );
            // A07 Exit unwinds run_user. The task record carries the reason.
            return Outcome::Exit(0);
        }
        signals::Decision::AlreadyTerminated => {
            panic_record(format_args!("resumed terminated task"))
        }
        signals::Decision::WrongTarget => Some(3), // Darwin ESRCH
        signals::Decision::UnsupportedSignal | signals::Decision::UnsupportedMode => {
            Some(tirol_bsd::errno::EINVAL)
        }
        signals::Decision::PassThrough => None,
    };
    let mut f = tirol_bsd::TrapFrame::default();
    f.w.copy_from_slice(&frame.words());
    let x16 = f.w[16];
    // SAFETY: both pointers were set by kmain to live locals for this run.
    let (space, machine) = unsafe { (&*r.space, &*MACHINE) };
    let mut console = Console;
    let outcome = if let Some(errno) = rejected {
        f.set_err(errno);
        tirol_bsd::Outcome::Resume
    } else if imm == 0x80 && matches!(x16, 169 | 170) && r.signing.is_active() {
        signing::handle(
            &mut r.signing,
            pid as i32,
            &mut f,
            space,
            &mut Phys(machine),
        )
    } else if let Some(result) = r.files.handle(imm, &mut f, space, &mut Phys(machine)) {
        result
    } else {
        let mut t0 = T0::new(&mut console, r.launch, STREAM_ROOM, STREAM_ROOM);
        handle_svc(
            &mut r.bsd,
            space,
            &Phys(machine),
            &mut t0,
            &mut f,
            Diagnostics { esr, far: 0 },
        )
    };
    frame.x.copy_from_slice(&f.w[..31]);
    frame.sp_el0 = f.w[31];
    frame.elr_el1 = f.w[32];
    frame.spsr_el1 = f.w[33];
    diag!(
        "TIROL DIAG SVC launch={} site={site:#x} imm={imm:#x} x16={x16} x0={:#x} c={} outcome={outcome:?}",
        r.launch,
        frame.x[0],
        (frame.spsr_el1 >> 29) & 1
    );
    match outcome {
        tirol_bsd::Outcome::Resume => Outcome::Resume,
        tirol_bsd::Outcome::Exit { rval, .. } => Outcome::Exit(rval),
        tirol_bsd::Outcome::Unsupported(u) => {
            unsupported_record(&mut Console, r.launch, u);
            Outcome::Resume
        }
        tirol_bsd::Outcome::KernelPanic(p) => panic_record(format_args!("bsd {p:?}")),
    }
}

/// Stable FAULT reason names. GUARD: a translation fault on the task's guard page.
fn fault_name(fault: Fault, far: u64, space: &AddressSpace<SLOTS>) -> &'static str {
    let (kind, access, far_valid) = match fault {
        Fault::Data {
            kind,
            write,
            far_valid,
        } => (
            kind,
            if write { Access::Write } else { Access::Read },
            far_valid,
        ),
        Fault::Instruction { kind, far_valid } => (kind, Access::Exec, far_valid),
        Fault::PcAlignment | Fault::SpAlignment => return "ALIGNMENT",
        Fault::Undefined => return "UNDEFINED",
        Fault::IllegalState => return "ILLEGAL_STATE",
        Fault::Breakpoint(_) => return "BREAKPOINT",
    };
    match kind {
        AbortKind::Translation(_) if far_valid => match space.probe(far, access) {
            Probe::Guard => "GUARD",
            _ => "UNMAPPED",
        },
        AbortKind::Translation(_) => "UNMAPPED",
        AbortKind::Permission(_) => "PROTECTION",
        AbortKind::Alignment => "ALIGNMENT",
        _ => "ABORT",
    }
}

fn user_fault(frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    with_fp(|| serve_fault(frame, info, fault))
}

fn serve_fault(frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    let r = running();
    // SAFETY: set by kmain for this run.
    let space = unsafe { &*r.space };
    if matches!(
        fault,
        Fault::Instruction {
            kind: AbortKind::Permission(_),
            far_valid: true
        }
    ) && frame.elr_el1 == info.far_el1
        && r.signing.is_active()
    {
        diag!(
            "TIROL DIAG FETCH launch={} esr={:#x} far={:#x} elr={:#x}",
            r.launch,
            info.esr_el1,
            info.far_el1,
            frame.elr_el1
        );
        // SAFETY: the machine lives for this entire synchronous trap.
        if let Some(out) = signing::instruction(
            &mut r.signing,
            space,
            unsafe { &*MACHINE },
            info.far_el1,
            r.launch,
        ) {
            return out;
        }
    }
    r.fault = fault_name(fault, info.far_el1, space);
    diag!(
        "TIROL DIAG FAULT launch={} esr={:#x} far={:#x} elr={:#x} sp_el0={:#x} name={}",
        r.launch,
        info.esr_el1,
        info.far_el1,
        frame.elr_el1,
        frame.sp_el0,
        r.fault
    );
    Outcome::Fault(fault)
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

/// PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1. Returns only if
/// the call is refused; the caller then parks and the host stops QEMU.
fn system_off() {
    // SAFETY: SMCCC call; QEMU's PSCI emulation powers the machine off.
    unsafe {
        asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack));
    }
}

// ---------------------------------------------------------------- heap

/// C05 and C03 allocate (plans, the store blob, argument strings). A bump arena in
/// .bss: single vCPU, no reentrancy, so a plain cursor suffices. Freeing the most
/// recent block rewinds; anything else is kept until the kernel powers off.
const HEAP: usize = 4 << 20;

#[repr(C, align(16384))]
struct Arena([u8; HEAP]);

static mut ARENA: Arena = Arena([0; HEAP]);
static mut HEAP_NEXT: usize = 0;
static mut HEAP_HIGH: usize = 0;

struct Bumper;

// SAFETY: blocks never overlap (the cursor only moves past handed-out blocks, and
// rewinds only over the block being freed); single vCPU, no allocation from traps
// that interrupt another allocation (callbacks run only while kmain waits in run_user).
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

fn heap_high() -> usize {
    // SAFETY: plain read between runs.
    unsafe { *addr_of!(HEAP_HIGH) }
}

// ---------------------------------------------------------------- C05 hardware sink

/// C05 maps through A06 directly, so B01's `Mmu::map_zeroed` (which builds the
/// intermediate tables) is not in the path. This sink builds them with B01's
/// `table::ensure` before handing each `Map` to the machine; B01's `Mmu::destroy`
/// frees them with the rest of the tree. Errors stay sticky in `Machine::error`.
struct Tabled<'a> {
    cell: &'a RefCell<Mach>,
    tables: &'a mut FrameAllocator<TABLE_FRAMES>,
}

impl HwSink for Tabled<'_> {
    fn push(&mut self, a: Action) {
        let mut m = self.cell.borrow_mut();
        if m.error.is_some() {
            return;
        }
        if let Action::Map { asid, va, .. } = a {
            let mut c = table::Created::default();
            let r = m
                .root(asid)
                .and_then(|root| table::ensure(&mut m.mem, self.tables, asid, root, va, &mut c));
            if let Err(e) = r {
                m.error = Some(e);
                return;
            }
        }
        if let Err(e) = m.apply(a) {
            m.error = Some(e);
        }
    }
}

// ---------------------------------------------------------------- kmain

const MAIN: &str = "/bin/c06prog";
const LIBSYSTEM_PATH: &str = "/usr/lib/libSystem.B.dylib";
const LIBC06_PATH: &str = "/usr/lib/libc06.dylib";
const DYLD_PATH: &str = "/usr/lib/dyld";

/// Where C05 places each piece: main, libSystem, libc06, dyld, store, handoff,
/// stack top (the two sets of kernel/launch/c05's QEMU example).
struct Slides([u64; 7]);

const SET_A: Slides = Slides([
    0x1_0000_0000,
    0x2_0000_0000,
    0x2_1000_0000,
    0x3_0000_0000,
    0x5_0000_0000,
    0x5_8000_0000,
    0x6_0000_0000,
]);
const SET_B: Slides = Slides([
    0x7_2340_0000,
    0x9_8760_4000,
    0x8_0000_8000,
    0xA_BCD0_0000,
    0xB_0000_4000,
    0xC_0000_0000,
    0x7FFF_FFFF_C000,
]);

/// What each launch's store holds in place of libc06.
#[derive(Clone, Copy)]
enum Lib {
    Good,
    Missing,
    BadFixup,
}

fn store(lib: Lib, main: &[u8]) -> GuestStore {
    let mut s = GuestStore::new();
    let c06 = if cfg!(feature = "neg-no-init") {
        LIBC06_NOINIT
    } else {
        LIBC06
    };
    let mut add = |p: &str, k, b: &[u8]| {
        s.add(p, k, b.to_vec())
            .unwrap_or_else(|e| panic_record(format_args!("store {e:?}")))
    };
    add(MAIN, Kind::Executable, main);
    add(LIBSYSTEM_PATH, Kind::Dylib, LIBSYSTEM);
    match lib {
        Lib::Good => add(LIBC06_PATH, Kind::Dylib, c06),
        Lib::BadFixup => add(LIBC06_PATH, Kind::Dylib, LIBC06_BADFIXUP),
        Lib::Missing => {}
    }
    add(DYLD_PATH, Kind::Interpreter, DYLD);
    s
}

fn hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    b.iter()
        .flat_map(|x| {
            [
                D[usize::from(x >> 4)] as char,
                D[usize::from(x & 15)] as char,
            ]
        })
        .collect()
}

/// A refusal reason as a T0 FAULT reason: upper case, `[A-Z][A-Z0-9_]{0,31}`.
fn reason_name(e: &StartError) -> String {
    let mut r: String = e
        .reason()
        .chars()
        .map(|c| match c {
            'a'..='z' => c.to_ascii_uppercase(),
            'A'..='Z' | '0'..='9' => c,
            _ => '_',
        })
        .take(32)
        .collect();
    if !r.starts_with(|c: char| c.is_ascii_uppercase()) {
        r.insert(0, 'R');
        r.truncate(32);
    }
    r
}

struct Kernel<'a> {
    cell: &'a RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    arg: String,
}

struct Rndr;
impl tirol_commpage::entropy::Source for Rndr {
    fn next(&mut self) -> Option<u64> {
        let (word, ok): (u64, u64);
        // SAFETY: only called from EL1 after checking FEAT_RNG on this CPU.
        unsafe {
            asm!("mrs {word}, s3_3_c2_c4_0", "cset {ok}, ne",
                word = out(reg) word, ok = out(reg) ok, options(nostack));
        }
        (ok != 0).then_some(word)
    }
}

fn seed_guard(slot: &mut u64) -> core::result::Result<(), StartError> {
    let isa: u64;
    // SAFETY: ID_AA64ISAR0_EL1 is readable by the kernel at EL1.
    unsafe {
        asm!("mrs {}, id_aa64isar0_el1", out(reg) isa, options(nostack, nomem));
    }
    let present = isa >> 60 != 0 && !cfg!(feature = "neg-no-entropy");
    tirol_stack_protector::initialize(slot, &mut Rndr, present)
        .map_err(|_| StartError::EntropyUnavailable)
}

use tirol_start::launch::{launch_protected_enforced, Identity, Pending, Report, TaskSlot};
mod signing;
#[derive(Clone, Copy)]
enum Source {
    Ordinary(Lib),
    Enforced(&'static GuestStore),
}

fn boot_store(lib: Lib, main: &[u8]) -> Source {
    // Bounded by the fixed boot queue, never allocated in a trap or per query.
    Source::Enforced(alloc::boxed::Box::leak(alloc::boxed::Box::new(store(
        lib, main,
    ))))
}

enum Prepared {
    NoEntropy,
    Task(Task<SLOTS>, Option<Pending<'static>>),
    /// Refused before entry, with its T0 reason and the descriptors left (none).
    Refused(String),
}

impl Kernel<'_> {
    fn live(&self) -> usize {
        self.frames.live_frames() + self.tables.live_frames()
    }

    fn b01(
        &mut self,
    ) -> B01<'_, Lin, Cpu, FrameAllocator<USER_FRAMES>, FrameAllocator<TABLE_FRAMES>> {
        B01 {
            machine: self.cell,
            frames: &mut self.frames,
            tables: &mut self.tables,
        }
    }

    /// C05 prepares the space (C03 loads and binds, the guest dyld comes next), B07
    /// checks it and makes the task. A C05 refusal tears the space down here.
    fn prepare(&mut self, n: u32, pid: i32, source: Source, set: &Slides, leak: bool) -> Prepared {
        let asid = n as Asid;
        let s = &set.0;

        let mut space = self
            .b01()
            .create::<SLOTS>(
                asid,
                Layout {
                    lo: 1 << 32,
                    hi: 1 << 47,
                },
            )
            .unwrap_or_else(|e| panic_record(format_args!("create {e:?}")));
        let slides = [(MAIN, s[0]), (LIBSYSTEM_PATH, s[1]), (LIBC06_PATH, s[2])];
        let args = [MAIN, self.arg.as_str()];
        let req = LaunchRequest {
            main: MAIN,
            slides: &slides,
            interp_slide: s[3],
            store_va: s[4],
            handoff_va: s[5],
            stack_top: s[6],
            stack_size: 0x4_0000,
            args: &args,
            env: &[],
        };
        let r = {
            let mut hw = Tabled {
                cell: self.cell,
                tables: &mut self.tables,
            };
            match source {
                Source::Enforced(store) => launch_protected_enforced(
                    store,
                    &req,
                    &mut space,
                    &mut self.frames,
                    &mut Phys(self.cell),
                    &mut hw,
                    seed_guard,
                    &mut Report::default(),
                )
                .map(|(l, p)| (l, Some(p))),
                Source::Ordinary(lib) => tirol_start::launch::launch_protected(
                    &store(lib, PROG),
                    &req,
                    &mut space,
                    &mut self.frames,
                    &mut Phys(self.cell),
                    &mut hw,
                    seed_guard,
                )
                .map(|l| (l, None)),
            }
        };
        if let Some(e) = self.cell.borrow_mut().error.take() {
            panic_record(format_args!("hw {e:?} during launch {n}"));
        }
        let (l, pending) = match r {
            Ok(l) => l,
            Err(e) => {
                diag!(
                    "TIROL DIAG REFUSED launch={n} status={} pages={} {e:?}",
                    e.status(),
                    space.mapped_pages()
                );
                if leak {
                    // Negative control (neg-leak): the refused space is never destroyed.
                    core::mem::forget(space);
                } else {
                    Mmu::destroy(self.cell, space, &mut self.frames, &mut self.tables)
                        .unwrap_or_else(|e| panic_record(format_args!("destroy {e:?}")));
                }
                if matches!(e, StartError::EntropyUnavailable) {
                    return Prepared::NoEntropy;
                }
                return Prepared::Refused(reason_name(&e));
            }
        };
        for i in &l.program.images {
            diag!(
                "TIROL DIAG IMAGE launch={n} path={} base={:#x} slide={:#x}",
                i.path,
                i.base,
                i.slide
            );
            for m in &i.mapped {
                diag!(
                    "TIROL DIAG SEG launch={n} path={} va={:#x} len={:#x} perm={}",
                    i.path,
                    m.va,
                    m.len,
                    m.perm
                );
            }
        }
        diag!(
            "TIROL DIAG IMAGE launch={n} path={} base={:#x} slide={:#x}",
            l.interp_path,
            l.interp_base,
            s[3]
        );
        for &(img, loc, val) in &l.program.fixups {
            diag!("TIROL DIAG FIXUP launch={n} image={img} at={loc:#x} value={val:#x}");
        }
        let frame = l.entry.frame();
        drop(l);
        let mut be = self.b01();
        let task = from_prepared(pid, space, frame, &mut be)
            .unwrap_or_else(|e| panic_record(format_args!("from_prepared {e:?}")));
        diag!(
            "TIROL DIAG LAUNCH pid={pid} asid={asid} pc={:#x} sp={:#x} pages={} frames={} tables={} heap={}",
            task.frame().elr_el1,
            task.frame().sp_el0,
            task.space().mapped_pages(),
            self.frames.live_frames(),
            self.tables.live_frames(),
            heap_high()
        );
        Prepared::Task(task, pending)
    }

    /// START, then either the refusal or a run at EL0 until a terminal outcome, the
    /// terminal record and the end of the task. Returns descriptors left.
    fn run(&mut self, n: u32, p: Prepared, previous: &mut Option<Identity>) -> usize {
        out!("T0 START {n}");
        let (mut task, pending) = match p {
            Prepared::Task(t, pending) => (t, pending),
            Prepared::NoEntropy => {
                out!("T0 UNSUPPORTED {n} entropy_source");
                return 0;
            }
            Prepared::Refused(reason) => {
                out!("T0 FAULT {n} {reason}");
                return 0;
            }
        };
        let mut slots = TaskSlot::default();
        let published = if let Some(pending) = pending {
            let Some(key) = slots.publish(task.pid(), pending) else {
                let exit = task.exit(&mut self.b01()).expect("publication teardown");
                out!("T0 FAULT {n} SIGNATURE_PUBLICATION");
                return exit.handles_left;
            };
            signing::gate(&slots, task.space(), self.cell, n);
            let status = slots.status(key).unwrap();
            if let Some(old) = *previous {
                assert!(slots.status(old).is_none());
                assert!(!slots.remove(old));
                assert_eq!(slots.status(key), Some(status));
                diag!("LIFE STALE {n} {} {}", old.pid, old.generation);
            }
            diag!("LIFE ACTIVE {n} {} {} {status:x}", key.pid, key.generation);
            Some((key, status))
        } else {
            None
        };
        let pid = Pid::new(task.pid()).unwrap_or_else(|| panic_record(format_args!("pid")));
        #[cfg(feature = "stdin-fixture")]
        let input = include_bytes!(concat!(env!("TIROL_C06_FIXTURES"), "/stdin.bin"));
        #[cfg(not(feature = "stdin-fixture"))]
        let input = &[];
        // SAFETY: single vCPU; the callbacks read this only during run_user below.
        unsafe {
            *addr_of_mut!(RUNNING) = Some(Running {
                signing: slots,
                launch: n,
                bsd: tirol_bsd::Task::new(pid),
                signals: signals::Record::default(),
                // The previous Running has been dropped before this exclusive borrow.
                files: tirol_file_io::Files::with_stdin(&mut *addr_of_mut!(VFS), input),
                space: task.space() as *const _,
                fault: "",
                svcs: 0,
            })
        };
        #[cfg(feature = "stdin-fixture")]
        {
            let bytes = running()
                .files
                .stdin_remaining()
                .unwrap_or_else(|| fail("STDIN"));
            diag!(
                "TIROL DIAG STDIN launch={n} len={} bytes=x{}",
                bytes.len(),
                hex(bytes)
            );
        }
        let asid = task.space().asid();
        self.cell
            .borrow_mut()
            .activate(asid)
            .unwrap_or_else(|e| panic_record(format_args!("activate {e:?}")));
        if !cfg!(feature = "neg-no-fp") {
            // SAFETY: EL1, before the task's first eret; FP holds no other task.
            unsafe { fp::start_task(&mut *addr_of_mut!(FP)) };
        }
        let mut frame = *task.frame();
        // SAFETY: B07 checked the frame (EL0t, entry and stack inside the space) and
        // the active TTBR0 maps only this task's user pages; kernel pages are EL1-only.
        let outcome = unsafe { traps::run_user(&mut frame) }
            .unwrap_or_else(|e| panic_record(format_args!("enter {e:?}")));
        self.cell.borrow_mut().deactivate();
        *task.frame_mut() = frame;
        // SAFETY: the run is over; nothing else references RUNNING.
        let mut r = unsafe { (*addr_of_mut!(RUNNING)).take() }.unwrap();
        match outcome {
            Outcome::Exit(_) if r.signing.killed().is_some() => {
                let reason = r.signing.killed().unwrap();
                assert!(r.bsd.exit_code().is_none() && r.signals.signal().is_none());
                diag!(
                    "LIFE KILL {n} {} {} {}",
                    reason.namespace,
                    reason.code,
                    reason.description
                );
                out!("T0 SIGNAL {n} {}", reason.signal);
            }
            Outcome::Exit(_) if r.signals.signal().is_some() => {
                if r.bsd.exit_code().is_some() {
                    panic_record(format_args!("both signal and exit"));
                }
                out!("T0 SIGNAL {n} {}", r.signals.signal().unwrap() as u8);
            }
            Outcome::Exit(_) => match r.bsd.exit_code() {
                Some(code) => exit_record(&mut Console, n, code),
                None => panic_record(format_args!("exit without B02 exit")),
            },
            Outcome::Fault(_) => out!("T0 FAULT {n} {}", r.fault),
            Outcome::Unsupported(u) => {
                diag!("TIROL DIAG UNSUPPORTED launch={n} {u:?}");
                out!("T0 FAULT {n} UNSUPPORTED")
            }
            other => panic_record(format_args!("outcome {other:?}")),
        }
        let svcs = r.svcs;
        if let Some((key, status)) = published {
            let slots = &mut r.signing;
            if slots.killed().is_some() {
                let flags = slots.status(key).unwrap();
                diag!("LIFE INVALID {n} {flags:x}");
            } else {
                assert_eq!(slots.status(key), Some(status));
            }
            assert!(slots.remove(key));
            assert!(slots.status(key).is_none() && !slots.remove(key));
            *previous = Some(key);
            diag!("LIFE CLEARED {n} {} {}", key.pid, key.generation);
        }
        drop(r);
        // SAFETY: dropping Running released the sole VFS borrow and the task's FDs.
        let open = unsafe { (*addr_of_mut!(VFS)).live_open_files() };
        diag!("TIROL DIAG FILES launch={n} open={open}");
        if open != 0 {
            panic_record(format_args!("leaked VFS descriptions"));
        }
        let mut be = self.b01();
        let exit = task
            .exit(&mut be)
            .unwrap_or_else(|e| panic_record(format_args!("exit {e:?}")));
        diag!(
            "TIROL DIAG END launch={n} pid={} asid={asid} svcs={} released={} closed={} left={} frames={} tables={}",
            exit.pid,
            svcs,
            exit.frames_released,
            exit.closed_count,
            exit.handles_left,
            self.frames.live_frames(),
            self.tables.live_frames()
        );
        exit.handles_left
    }
}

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

    // A01: DTB facts and the boot plan, then B01's final kernel map.
    // SAFETY: the bootstrap map covers QEMU's DTB window read-only.
    let dtb = unsafe { core::slice::from_raw_parts((RAM_BASE + KOFF) as *const u8, DTB_CAP) };
    let facts = parse_virt(dtb).unwrap_or_else(|| fail("DTB"));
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
        .unwrap_or_else(|e| fail(e.name()));
    let regions = kmap::plan(&info, &sec).unwrap_or_else(|_| fail("KMAP_PLAN"));
    let mut bump = Bump {
        next: h.pool_next,
        end: h.pool_end,
    };
    let mut lin = Lin(KOFF);
    let kroot = table::new_table(&mut lin, &mut bump, 1).unwrap_or_else(|_| fail("POOL"));
    for r in &regions[..regions.len() - 1] {
        kmap::map_region(&mut lin, &mut bump, kroot, KOFF, r)
            .unwrap_or_else(|_| fail("KMAP_BUILD"));
    }
    // SAFETY: the final root maps this image, stack and console as the bootstrap did.
    unsafe {
        asm!("dsb ishst", "msr ttbr1_el1, {}", "isb", "tlbi vmalle1", "dsb ish", "isb",
             in(reg) kroot, options(nostack))
    }
    out!(
        "TIROL RAM_MIB {} FREE {:#x}",
        facts.ram_bytes >> 20,
        info.free.start
    );

    // The host's challenge, from A01's reserved input page, passed as argv[1] in hex.
    let mut challenge = [0u8; INPUT_LEN];
    // SAFETY: kmap maps the input page K_R at INPUT_BASE+KOFF.
    unsafe {
        core::ptr::copy_nonoverlapping(
            (INPUT_BASE + KOFF) as *const u8,
            challenge.as_mut_ptr(),
            INPUT_LEN,
        )
    };

    let cell = RefCell::new(Machine::new(Lin(KOFF), Cpu, kroot, h.empty));
    // SAFETY: cell lives until the end of kmain, which never returns.
    unsafe { *addr_of_mut!(MACHINE) = &cell as *const _ };
    let free = info.free.start;
    let uf = USER_FRAMES as u64 * PAGE;
    let mut k = Kernel {
        cell: &cell,
        frames: FrameAllocator::new(Granule::K16, free, uf, &[]).unwrap_or_else(|_| fail("FRAMES")),
        tables: FrameAllocator::new(Granule::K16, free + uf, TABLE_FRAMES as u64 * PAGE, &[])
            .unwrap_or_else(|_| fail("TABLES")),
        arg: hex(&challenge),
    };
    out!("TIROL READY");
    #[cfg(feature = "file-fixture")]
    {
        // SAFETY: boot is single-threaded and no task has been prepared yet.
        let mut seed = unsafe { tirol_file_io::Files::new(&mut *addr_of_mut!(VFS)) };
        seed.seed(
            b"data.bin",
            include_bytes!(concat!(env!("TIROL_C06_FIXTURES"), "/data.bin")),
        )
        .unwrap_or_else(|_| fail("VFS_SEED"));
    }
    let baseline = k.live();

    out!("T0 BOOT {}", info.page_shift);
    diag!(
        "TIROL DIAG BASELINE frames={} tables={}",
        k.frames.live_frames(),
        k.tables.live_frames()
    );
    let second = if cfg!(feature = "neg-same-slide") {
        &SET_A
    } else {
        &SET_B
    };
    let mut previous = None;
    let mut descriptors = 0usize;
    if cfg!(feature = "signature-fixture") {
        let good = boot_store(Lib::Good, PROG);
        let missing = boot_store(Lib::Missing, PROG);
        for (n, pid, source, set) in [
            (1, 41, good, &SET_A),
            (2, 41, missing, second),
            (3, 41, good, second),
            (4, 42, good, &SET_A),
        ] {
            let p = k.prepare(n, pid, source, set, false);
            descriptors += k.run(n, p, &mut previous);

            assert_eq!(k.live(), baseline);
            diag!("LIFE CLEAN {n} {descriptors}");
        }
    } else if cfg!(feature = "signature-refusal") {
        #[cfg(feature = "signature-refusal")]
        {
            let bad = boot_store(
                Lib::Good,
                include_bytes!(concat!(env!("TIROL_C06_FIXTURES"), "/refusal")),
            );
            let good = boot_store(Lib::Good, PROG);
            for (n, source, set) in [
                (1, bad, &SET_A),
                (2, good, &SET_A),
                (3, bad, second),
                (4, good, second),
            ] {
                let p = k.prepare(n, n as i32, source, set, false);
                descriptors += k.run(n, p, &mut previous);
                assert_eq!(k.live(), baseline);
                diag!("LIFE CLEAN {n} {descriptors}");
            }
        }
    } else {
        let missing = if cfg!(feature = "neg-with-dylib") {
            Lib::Good
        } else {
            Lib::Missing
        };
        let malformed = if cfg!(feature = "neg-good-fixup") {
            Lib::Good
        } else {
            Lib::BadFixup
        };
        let leak = cfg!(feature = "neg-leak");

        // 1, 2: the program under two slide sets. 3: libc06 absent. 4: libc06 with a
        // bind moved onto its read-only text (malformed fixup). Each is prepared just
        // before it runs, so only one space is live at a time.
        let source = |lib| {
            if cfg!(feature = "enforce-main") {
                boot_store(lib, PROG)
            } else {
                Source::Ordinary(lib)
            }
        };
        let good = source(Lib::Good);
        for (n, input, set) in [
            (1, good, &SET_A),
            (2, good, second),
            (3, source(missing), &SET_A),
            (4, source(malformed), &SET_A),
        ] {
            let p = k.prepare(n, n as i32, input, set, leak);
            descriptors += k.run(n, p, &mut previous);
        }
    }
    let frames = k.live() as i64 - baseline as i64;
    out!("T0 CLEAN {frames} {descriptors}");
    out!("T0 END");
    system_off();
    halt()
}

fn fail(code: &str) -> ! {
    out!("TIROL FAIL {code}");
    halt()
}
