//! F03-2 guest: a B05 task's second thread on its own stack, MMU on.
//!
//! Boot follows kernel/machvm/qemu (K02, from integration/raw B06): A01 plan, B01
//! kernel map, A07 vectors. Each case launches a real B05 task (ASID 1) through
//! B01's `Machine` (16 KiB stage-1 tables, TLBI, hardware walker) and runs it at
//! EL0 under F03's `Scheduler`. The main thread asks for a second thread; the
//! kernel gives it its own stack with `map_thread_stack` (B05-1
//! `Task::space_mut`), and returns it with `unmap_thread_stack` (B05-1
//! `Backend::unmap`) when the scheduler's ledger releases the thread. Threads
//! switch inside the SVC callback: the live frame is saved to the thread's
//! context and the next thread's frame loaded before `eret`.
//!
//! Cases: `second_stack` (the worker fills and reads back its whole page; the
//! kernel checks the page is its own frame and the guard is unmapped in the
//! hardware tables), `guard` (a store just below the stack faults at the guard
//! and the process is torn down), `overlap` (stacks over the live second stack,
//! the task's stack and its guard are refused with nothing leaked) and `stale`
//! (after join the main thread loads from the released stack: it must fault, so
//! the translation is gone from the tables and the TLB). After every case the
//! frames, tables and ASID come back.
//!
//! Unsafe rationale: single vCPU, interrupts masked, no reentrancy. `ST` is
//! written once by kmain; kmain and the trap callbacks take it in turn.
//! This is F03-2 evidence only, not the Tirol kernel.
use core::arch::{asm, global_asm};
use core::cell::RefCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use tirol_boot::{
    parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP, RAM_BASE,
    UART_BASE,
};
use tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Result};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory};
use tirol_tasks::{launch, Config, Task, B01};
use tirol_threads::sched::{
    Call, Delivery, Error as SchedError, ExitStatus, Pick, Resources, Scheduler, Tid,
};
use tirol_threads::state::ThreadContext;
use tirol_threads_b05::{end_process, first_thread, map_thread_stack, unmap_thread_stack};
use tirol_traps::{
    arch as traps, Callbacks, ExceptionInfo, Fault, Outcome, PanicReason, TrapContext, TrapFrame,
};

global_asm!(include_str!("entry.S"));
global_asm!(include_str!("user.S"));

extern "C" {
    static __kernel_start: u8;
    static __boot_start: u8;
    static __boot_end: u8;
    static __text_end: u8;
    static __rodata_end: u8;
    static __rw_end: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
    static f3s_user_start: u8;
    static f3s_user_worker: u8;
    static f3s_user_end: u8;
    fn mmu_on(ttbr0: u64, ttbr1: u64, tcr: u64, mair: u64, sctlr: u64, lo: u64, hi: u64) -> !;
}

const USER_FRAMES: usize = 64;
const TABLE_FRAMES: usize = 64;
/// Address-space slots per task (as the B05 host tests).
const P: usize = 64;
/// Thread slots: main, worker, and room for the refused overlap spawns.
const THREADS: usize = 4;
const ASID: Asid = 1;
const CFG: Config = Config::V0;
/// The task's own stack top (B05) and the second thread's: one page stack and
/// one guard page each, back to back.
const TOP: u64 = CFG.stack_top;
const TOP2: u64 = TOP - 2 * PAGE;
/// The one-page image: Mach-O header, then the EL0 program at PC.
const TEXT: u64 = 0x10_0000;
const CODE_OFF: u64 = 0x1000;
const CHAL: [u8; 16] = *b"f03-2-second-stk";

const CASES: [&str; 4] = ["second_stack", "guard", "overlap", "stale"];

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
    early_puts("F03S FAIL ");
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
    out!("F03S FAIL {what}");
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

// ---------------------------------------------------------------- task, threads and traps

type Sched = Scheduler<ThreadContext, THREADS>;

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    task: Option<Task<P>>,
    s: Sched,
    /// Resource records handed back (and unmapped) so far in this case.
    released: u32,
    /// EL0 fault that ended the case: fault address.
    far: Option<u64>,
}

static mut ST: MaybeUninit<State> = MaybeUninit::uninit();

fn st() -> &'static mut State {
    // SAFETY: see the module comment; initialised by kmain before the first use.
    unsafe { (*addr_of_mut!(ST)).assume_init_mut() }
}

macro_rules! be {
    ($s:expr) => {
        B01 {
            machine: &$s.cell,
            frames: &mut $s.frames,
            tables: &mut $s.tables,
        }
    };
}

fn task() -> &'static mut Task<P> {
    st().task
        .as_mut()
        .unwrap_or_else(|| fail(format_args!("no task")))
}

const SYS_SPAWN: u64 = 1;
const SYS_JOIN: u64 = 2;
const SYS_EXIT_THREAD: u64 = 3;
const SYS_REPORT: u64 = 4;
const SYS_EXIT_PROCESS: u64 = 5;

fn mem_code(e: Error) -> u64 {
    match e {
        Error::Range => 1,
        Error::Protection => 2,
        Error::OutOfMemory => 3,
        Error::Unsupported => 4,
    }
}

fn sched_code(e: SchedError) -> u64 {
    10 + e as u64
}

/// `va` relative to the task's stack top, for a host-independent transcript.
struct Rel(u64);
impl fmt::Display for Rel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == TOP {
            write!(f, "top")
        } else if self.0 < TOP {
            write!(f, "top-{:#x}", TOP - self.0)
        } else {
            write!(f, "top+{:#x}", self.0 - TOP)
        }
    }
}

/// Hardware translation of `va` in the task's tables (B01 software walk of the
/// tables the MMU uses).
fn walk(va: u64) -> Walk {
    let s = st();
    let m = s.cell.borrow();
    let root = m
        .root(ASID)
        .unwrap_or_else(|e| fail(format_args!("root {e:?}")));
    table::walk(&m.mem, root, va)
}

fn word_at(pa: u64) -> u64 {
    // SAFETY: `pa` is a user frame from the allocator, covered by the kernel's
    // linear map at KOFF (kmap plan of free RAM).
    unsafe { read_volatile((pa + KOFF) as *const u64) }
}

/// Hand every released thread record back to the task: its stack and guard.
fn drain() {
    let s = st();
    while let Some(r) = s.s.take_released() {
        let task = s
            .task
            .as_mut()
            .unwrap_or_else(|| fail(format_args!("no task")));
        let r = release(task, &mut be!(s), r);
        r.unwrap_or_else(|e| fail(format_args!("unmap stack {e:?}")));
        s.released += 1;
    }
}

#[cfg(not(feature = "leak-frame"))]
fn release<B: tirol_tasks::Backend>(task: &mut Task<P>, be: &mut B, r: Resources) -> Result<()> {
    unmap_thread_stack(task, be, r)
}

/// Negative control: the guard goes back, the stack page (and its frame) stays.
#[cfg(feature = "leak-frame")]
fn release<B: tirol_tasks::Backend>(task: &mut Task<P>, be: &mut B, r: Resources) -> Result<()> {
    if r.stack == 0 {
        return Ok(());
    }
    be.unmap(task.space_mut(), r.stack - 2 * PAGE, PAGE)
}

#[cfg(not(feature = "overlap-stack"))]
fn map_stack<B: tirol_tasks::Backend>(
    task: &mut Task<P>,
    be: &mut B,
    top: u64,
) -> Result<Resources> {
    map_thread_stack(task, be, top)
}

/// Negative control: a range that is already mapped is taken as "already
/// backed" and handed to the new thread, so its stack overlaps a live one.
#[cfg(feature = "overlap-stack")]
fn map_stack<B: tirol_tasks::Backend>(
    task: &mut Task<P>,
    be: &mut B,
    top: u64,
) -> Result<Resources> {
    match map_thread_stack(task, be, top) {
        Err(Error::Range) if top % PAGE == 0 && top != 0 => Ok(Resources { stack: top, tls: 0 }),
        r => r,
    }
}

fn set(f: &mut TrapFrame, x0: u64, x1: u64) {
    f.x[0] = x0;
    f.x[1] = x1;
}

/// After a call: release what exited, then run whatever the scheduler picks.
fn reschedule(frame: &mut TrapFrame) -> Outcome {
    drain();
    let s = st();
    match s.s.pick() {
        Pick::Same(_) => Outcome::Resume,
        Pick::Switch { save, load } => {
            if let Some(slot) = save {
                s.s.ctx_mut(slot).frame = *frame;
            }
            *frame = s.s.ctx(load).frame;
            match s.s.take_delivery(load) {
                None => {}
                Some(Ok(Delivery::Joined(ExitStatus::Value(v)))) => set(frame, v, 0),
                Some(Ok(Delivery::Joined(ExitStatus::Canceled))) => set(frame, 0, 99),
                Some(Ok(Delivery::Woken)) => set(frame, 0, 0),
                Some(Err(e)) => set(frame, 0, sched_code(e)),
            }
            Outcome::Resume
        }
        Pick::ProcessExit => Outcome::Exit(0),
        Pick::Deadlock => fail(format_args!("deadlock")),
    }
}

fn spawn(f: &mut TrapFrame) {
    let (pc, top, arg) = (f.x[0], f.x[1], f.x[2]);
    let s = st();
    let before = (s.frames.live_frames(), s.tables.live_frames());
    let task = s
        .task
        .as_mut()
        .unwrap_or_else(|| fail(format_args!("no task")));
    match map_stack(task, &mut be!(s), top) {
        Err(e) => {
            out!(
                "F03S SPAWN refused top={} err={e:?} frames={} tables={} mapped={} guards={}",
                Rel(top),
                s.frames.live_frames() - before.0,
                s.tables.live_frames() - before.1,
                task.space().mapped_pages(),
                task.space().guard_pages()
            );
            set(f, 0, mem_code(e));
        }
        Ok(r) => {
            let mut frame = TrapFrame::new_user(pc, top);
            frame.x[0] = arg;
            match s.s.spawn(ThreadContext::from_entry(frame), r) {
                Ok(t) => {
                    out!(
                        "F03S SPAWN tid={:#x} top={} frames=+{} mapped={} guards={}",
                        t.raw(),
                        Rel(top),
                        s.frames.live_frames() - before.0,
                        task.space().mapped_pages(),
                        task.space().guard_pages()
                    );
                    set(f, t.raw(), 0);
                }
                Err(e) => {
                    unmap_thread_stack(task, &mut be!(s), r)
                        .unwrap_or_else(|e| fail(format_args!("unmap {e:?}")));
                    set(f, 0, sched_code(e));
                }
            }
        }
    }
}

/// The exiting thread's stack, seen through the hardware tables: the word below
/// its SP holds the marker, the page is not the task's own stack frame, and the
/// page below it is unmapped (the guard).
fn exit_probe(f: &TrapFrame) {
    let sp = f.sp_el0;
    let (pa, pa_main) = match (walk(sp - 8), walk(TOP - 8)) {
        (Walk::Page { pa, .. }, Walk::Page { pa: m, .. }) => (pa, m),
        _ => fail(format_args!("exit: stack not mapped")),
    };
    let guard = match walk(sp - PAGE - 8) {
        Walk::Missing(_) => "missing",
        Walk::Page { .. } => "MAPPED",
        Walk::Bad(_) => "bad",
    };
    let prot = match walk(sp - 8) {
        Walk::Page { desc: d, .. } => match desc::prot_of(d) {
            Some(Prot::U_RW) => "u-rw",
            _ => "other",
        },
        _ => "none",
    };
    out!(
        "F03S EXIT sp={} value={} word={:#x} leaf={prot} own_frame={} guard={guard}",
        Rel(sp),
        Rel(f.x[0]),
        word_at(pa),
        (pa & !(PAGE - 1)) != (pa_main & !(PAGE - 1))
    );
}

fn user_svc(f: &mut TrapFrame, imm: u16) -> Outcome {
    if imm != 0 {
        fail(format_args!("svc #{imm:#x}"));
    }
    let s = st();
    match f.x[16] {
        SYS_SPAWN => spawn(f),
        SYS_JOIN => match Tid::from_raw(f.x[0]).map(|t| s.s.join(t)) {
            None => set(f, 0, sched_code(SchedError::NoThread)),
            Some(Ok(Call::Blocked)) => {}
            Some(Ok(Call::Done(Delivery::Joined(ExitStatus::Value(v))))) => set(f, v, 0),
            Some(Ok(Call::Done(_))) => set(f, 0, 99),
            Some(Err(e)) => set(f, 0, sched_code(e)),
        },
        SYS_EXIT_THREAD => {
            exit_probe(f);
            s.s.exit(ExitStatus::Value(f.x[0]))
                .unwrap_or_else(|e| fail(format_args!("exit {e:?}")));
        }
        SYS_REPORT => {
            let t = task();
            out!(
                "F03S USER {:#x} {:#x} {:#x} {:#x} frames={} mapped={} guards={} released={}",
                f.x[0],
                f.x[1],
                f.x[2],
                f.x[3],
                s.frames.live_frames(),
                t.space().mapped_pages(),
                t.space().guard_pages(),
                s.released
            );
        }
        SYS_EXIT_PROCESS => return Outcome::Exit(f.x[0] as i32),
        n => fail(format_args!("call {n}")),
    }
    reschedule(f)
}

fn user_fault(_: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    st().far = Some(info.far_el1);
    Outcome::Fault(fault)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "F03S FAIL trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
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

// ---------------------------------------------------------------- image

static mut IMAGE: [u8; PAGE as usize] = [0; PAGE as usize];

/// One-page executable (as the B05 host tests): header, one r-x segment over the
/// file, thread state with PC, and the EL0 program at PC.
fn image() -> (&'static [u8], u64) {
    // SAFETY: single vCPU; only kmain touches IMAGE, before any task exists.
    let b = unsafe { &mut *addr_of_mut!(IMAGE) };
    let w32 = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let w64 = |b: &mut [u8], at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    let (seg, thr) = (32usize, 32 + 72);
    for (at, v) in [
        (0, 0xfeed_facf),
        (4, 0x0100_000c),
        (8, 0),
        (12, 2),
        (16, 2),
        (20, 72 + 288),
    ] {
        w32(b, at, v);
    }
    w32(b, seg, 0x19);
    w32(b, seg + 4, 72);
    b[seg + 8..seg + 14].copy_from_slice(b"__TEXT");
    w64(b, seg + 24, TEXT);
    w64(b, seg + 32, PAGE);
    w64(b, seg + 40, 0);
    w64(b, seg + 48, PAGE);
    w32(b, seg + 56, 5);
    w32(b, seg + 60, 5);
    w32(b, thr, 5);
    w32(b, thr + 4, 288);
    w32(b, thr + 8, 6);
    w32(b, thr + 12, 68);
    w64(b, thr + 272, TEXT + CODE_OFF);
    let (start, worker, end) = (
        sym(addr_of!(f3s_user_start)),
        sym(addr_of!(f3s_user_worker)),
        sym(addr_of!(f3s_user_end)),
    );
    // SAFETY: the program lies in this image's rodata between the two symbols.
    let code = unsafe { core::slice::from_raw_parts(start as *const u8, (end - start) as usize) };
    b[CODE_OFF as usize..CODE_OFF as usize + code.len()].copy_from_slice(code);
    let _ = worker;
    (&b[..], TEXT + CODE_OFF)
}

// ---------------------------------------------------------------- cases

fn run_case(case: usize, img: &[u8], base: (usize, usize)) {
    let name = CASES[case];
    out!("F03S CASE {name}");
    let plan = tirol_image::parse(img).unwrap_or_else(|e| fail(format_args!("A05 {e:?}")));
    let s = st();
    let mut task = launch::<P>(img, &plan, &CFG, &CHAL, 7, ASID, &mut be!(s))
        .unwrap_or_else(|e| fail(format_args!("launch {e:?}")));
    let launched = s.frames.live_frames();
    task.frame_mut().x[2] = case as u64;
    task.frame_mut().x[3] = TOP2;
    s.released = 0;
    s.far = None;
    s.s = Sched::new(ThreadContext::from_entry(TrapFrame::zeroed()), u32::MAX);
    let main = first_thread(&mut s.s, &task).unwrap_or_else(|e| fail(format_args!("{e:?}")));
    s.task = Some(task);
    let mut frame = match s.s.pick() {
        Pick::Switch { load, .. } if load == main.slot => s.s.ctx(load).frame,
        p => fail(format_args!("first pick {p:?}")),
    };
    s.cell
        .borrow_mut()
        .activate(ASID)
        .unwrap_or_else(|e| fail(format_args!("activate {e:?}")));
    // SAFETY: TTBR0 holds only this task's B01 tables (EL0 pages); the kernel is
    // TTBR1 and EL1-only. The frame targets EL0t.
    let outcome = unsafe { traps::run_user(&mut frame) }
        .unwrap_or_else(|e| fail(format_args!("enter {e:?}")));
    let s = st();
    s.cell.borrow_mut().deactivate();
    match (outcome, s.far) {
        (Outcome::Exit(c), None) => out!("F03S DONE {name} exit={c}"),
        (Outcome::Fault(_), Some(far)) => out!("F03S DONE {name} fault far={}", Rel(far)),
        (o, _) => fail(format_args!("outcome {o:?}")),
    }
    // Process end: reap every thread, hand back each thread's stack, then end the
    // task. Thread stacks must be gone before the task's own teardown, so a
    // stack page still mapped here is a leak even though `Task::exit` would
    // return its frame.
    let reaped = s.s.teardown();
    drain();
    let task = s
        .task
        .take()
        .unwrap_or_else(|| fail(format_args!("no task")));
    out!(
        "F03S TEARDOWN reaped={reaped} released={} leaked_frames={} mapped={} guards={}",
        s.released,
        s.frames.live_frames() as i64 - launched as i64,
        task.space().mapped_pages(),
        task.space().guard_pages()
    );
    let end = end_process(&mut s.s, task, &mut be!(s), |_| {
        fail(format_args!("release after teardown"))
    })
    .unwrap_or_else(|e| fail(format_args!("end_process {e:?}")));
    let mut roots = [0; tirol_mmu::machine::MAX_SPACES];
    let spaces = s.cell.borrow().roots(&mut roots);
    out!(
        "F03S CLEAN frames={} tables={} spaces={spaces} handles_left={}",
        s.frames.live_frames() as i64 - base.0 as i64,
        s.tables.live_frames() as i64 - base.1 as i64,
        end.task.handles_left
    );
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
    let image_spans = ImageSpans {
        kernel: Span {
            start: sec.text.start,
            end: stack.start,
        },
        stack,
    };
    let info: BootInfo = plan(&facts, &image_spans, 1, CpuFeatures { midr, mmfr0, pfr0 })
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
        addr_of_mut!((*p).tables).write(tables);
        addr_of_mut!((*p).cell).write(RefCell::new(Machine::new(Lin(KOFF), Cpu, kroot, h.empty)));
        addr_of_mut!((*p).task).write(None);
        addr_of_mut!((*p).s).write(Sched::new(
            ThreadContext::from_entry(TrapFrame::zeroed()),
            u32::MAX,
        ));
        addr_of_mut!((*p).released).write(0);
        addr_of_mut!((*p).far).write(None);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    let (img, pc) = image();
    out!(
        "F03S BEGIN page={:#x} top={:#x} second={} pc={:#x}",
        PAGE,
        TOP,
        Rel(TOP2),
        pc
    );
    for case in 0..CASES.len() {
        run_case(case, img, base);
    }
    out!("F03S END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}
