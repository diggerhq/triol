//! F08-4 evidence kernel, adapted from integration/raw (B06): boots with the MMU off,
//! builds A01's BootInfo and B01's kernel map, installs A07's vectors, prepares A04-packed
//! Mach-O payloads (A05 plan) into B01-backed A06 spaces with B05's backend, starts them
//! with kernel/launch's `launch` (B07 checks + F08-4 TSD), installs its `El0Regs`
//! (TPIDRRO_EL0, CNTKCTL_EL1) and runs them at EL0, serving calls with B02 and printing
//! contract v0 T0 records on the PL011.
//!
//! Launches: 1 `tsd` probe, 2 A04 `success`, 3 `tsd` probe again (a fresh TSD on frames
//! launch 1 dirtied must read zero). Negative builds: `neg-no-tsd` starts with B07's
//! `from_prepared` (TPIDRRO_EL0 = 0), `neg-counter-trap` installs CNTKCTL_EL1 = 0.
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
use tirol_launch::{from_prepared, launch, Task};
use tirol_memory::Perm;
use tirol_memory::{
    Access, AddressSpace, Asid, Error, FrameAllocator, FrameSource, Granule, Probe, Result,
};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table;
use tirol_mmu::{Arch, Machine, Memory, Phys};
use tirol_tasks::{Backend, Config, B01};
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

static SUCCESS: &[u8] = include_bytes!(env!("TIROL_PAYLOAD_SUCCESS"));
static TSD_PROBE: &[u8] = include_bytes!(env!("TIROL_PAYLOAD_TSD"));

/// Where the initial thread's TSD goes: below B05 v0's challenge page, unmapped.
const TSD_VA: u64 = 0x7fff_ffe0_0000;

/// Slots per address space (segments + stack + guard + challenge + TSD).
const SLOTS: usize = 16;
/// User frames and translation-table frames, two disjoint A06 allocators in free RAM.
const USER_FRAMES: usize = 64;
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

/// What the trap callbacks need while a task runs at EL0.
struct Running {
    launch: u32,
    bsd: tirol_bsd::Task,
    space: *const AddressSpace<SLOTS>,
    fault: &'static str,
    svcs: u32,
}

static mut MACHINE: *const RefCell<Mach> = core::ptr::null();
static mut RUNNING: Option<Running> = None;

fn running() -> &'static mut Running {
    // SAFETY: see the module comment; set by kmain before run_user, cleared after.
    match unsafe { (*addr_of_mut!(RUNNING)).as_mut() } {
        Some(r) => r,
        None => panic_record(format_args!("trap without a running task")),
    }
}

/// SVC from EL0: B02 decodes and serves it against the running task.
fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let r = running();
    r.svcs += 1;
    // The A07 callback passes the classified immediate, not ESR_EL1. For EC 0x15 the
    // ISS is exactly imm16, so this reconstructs the architectural syndrome (IL=1).
    let esr = (0x15u64 << 26) | (1 << 25) | u64::from(imm);
    let mut f = tirol_bsd::TrapFrame::default();
    f.w.copy_from_slice(&frame.words());
    let x16 = f.w[16];
    // SAFETY: both pointers were set by kmain to live locals for this run.
    let (space, machine) = unsafe { (&*r.space, &*MACHINE) };
    let mut console = Console;
    let outcome = {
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
        "TIROL DIAG SVC launch={} imm={imm:#x} x16={x16} x0={:#x} c={} outcome={outcome:?}",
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
    let r = running();
    // SAFETY: set by kmain for this run.
    let space = unsafe { &*r.space };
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

// ---------------------------------------------------------------- kmain

struct Kernel<'a> {
    cell: &'a RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    challenge: [u8; 16],
}

impl Kernel<'_> {
    fn live(&self) -> usize {
        self.frames.live_frames() + self.tables.live_frames()
    }

    /// What B05's launch builds for an A04-packed image (segments, stack, guard and
    /// challenge page, as `kernel/tasks` v0), then B07/F08-4 `launch` with the TSD.
    fn launch(&mut self, image: &'static [u8], pid: i32, asid: Asid) -> Task<SLOTS> {
        let plan =
            tirol_image::parse(image).unwrap_or_else(|e| panic_record(format_args!("image {e:?}")));
        let cfg = Config::V0;
        let mut be = B01 {
            machine: self.cell,
            frames: &mut self.frames,
            tables: &mut self.tables,
        };
        let space = prepare(image, &plan, &cfg, &self.challenge, asid, &mut be)
            .unwrap_or_else(|e| panic_record(format_args!("prepare {e:?}")));
        let mut frame = TrapFrame::new_user(plan.pc(), cfg.stack_top);
        frame.x[0] = cfg.challenge_va;
        frame.x[1] = self.challenge.len() as u64;
        let task = if cfg!(feature = "neg-no-tsd") {
            from_prepared(pid, space, frame, &mut be)
        } else {
            launch(pid, space, frame, TSD_VA, &mut be)
        }
        .unwrap_or_else(|e| panic_record(format_args!("launch {e:?}")));
        diag!(
            "TIROL DIAG LAUNCH pid={pid} asid={asid} pc={:#x} sp={:#x} pages={} tpidrro={:#x} frames={} tables={}",
            task.frame().elr_el1,
            task.frame().sp_el0,
            task.space().mapped_pages(),
            task.el0_regs().tpidrro_el0,
            self.frames.live_frames(),
            self.tables.live_frames()
        );
        task
    }

    /// START, run at EL0 until a terminal outcome, the terminal record, then end the
    /// task (descriptors closed, address space destroyed). Returns descriptors left.
    fn run(&mut self, n: u32, mut task: Task<SLOTS>) -> usize {
        out!("T0 START {n}");
        let pid = Pid::new(task.pid()).unwrap_or_else(|| panic_record(format_args!("pid")));
        // SAFETY: single vCPU; the callbacks read this only during run_user below.
        unsafe {
            *addr_of_mut!(RUNNING) = Some(Running {
                launch: n,
                bsd: tirol_bsd::Task::new(pid),
                space: task.space() as *const _,
                fault: "",
                svcs: 0,
            })
        };
        let asid = task.space().asid();
        self.cell
            .borrow_mut()
            .activate(asid)
            .unwrap_or_else(|e| panic_record(format_args!("activate {e:?}")));
        let mut regs = task.el0_regs();
        if cfg!(feature = "neg-counter-trap") {
            regs.cntkctl_el1 = 0;
        }
        // SAFETY: EL1, this task's TTBR0 active, right before its first eret; single
        // vCPU with interrupts masked, so no other task's values are live.
        unsafe { tirol_launch::arch::install(&regs) };
        let mut frame = *task.frame();
        // SAFETY: B07 checked the frame (EL0t, kernel-owned SP and registers) and the
        // active TTBR0 maps only this task's user pages; kernel pages are EL1-only.
        let outcome = unsafe { traps::run_user(&mut frame) }
            .unwrap_or_else(|e| panic_record(format_args!("enter {e:?}")));
        self.cell.borrow_mut().deactivate();
        *task.frame_mut() = frame;
        // SAFETY: the run is over; nothing else references RUNNING.
        let r = unsafe { (*addr_of_mut!(RUNNING)).take() }.unwrap();
        match outcome {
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
        #[allow(clippy::drop_non_drop)] // ends the borrow of `self` before the B01 reborrow
        drop(r);
        let mut be = B01 {
            machine: self.cell,
            frames: &mut self.frames,
            tables: &mut self.tables,
        };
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

    // The host's challenge, from A01's reserved input page.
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
        challenge,
    };
    out!("TIROL READY");
    let baseline = k.live();

    out!("T0 BOOT {}", info.page_shift);
    diag!(
        "TIROL DIAG BASELINE frames={} tables={}",
        k.frames.live_frames(),
        k.tables.live_frames()
    );
    let mut descriptors = 0usize;
    let a = k.launch(TSD_PROBE, 1, 1);
    descriptors += k.run(1, a);
    let b = k.launch(SUCCESS, 2, 2);
    descriptors += k.run(2, b);
    let c = k.launch(TSD_PROBE, 3, 3);
    descriptors += k.run(3, c);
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

/// B05 v0's layout for one image, through B05's backend: segments staged R and filled,
/// stack page, guard page, challenge page, then final segment protections. Glue for
/// the A04-packed payloads here (every segment R-X); errors end the boot with PANIC.
fn prepare(
    image: &[u8],
    plan: &tirol_image::SegmentPlan,
    cfg: &Config,
    challenge: &[u8; INPUT_LEN],
    asid: Asid,
    be: &mut impl Backend,
) -> Result<AddressSpace<SLOTS>> {
    let page = be.granule().size();
    let mut s = be.create::<SLOTS>(asid, cfg.window)?;
    for seg in plan.segments() {
        if seg.initial != 5 || seg.maximum != 5 {
            return Err(Error::Unsupported);
        }
        be.map_zeroed(&mut s, seg.va, seg.memory_size, Perm::R, Perm::RX)?;
        let (o, n) = (seg.file_offset as usize, seg.file_size as usize);
        be.kernel_write(&s, seg.va, &image[o..o + n])?;
    }
    be.map_zeroed(&mut s, cfg.stack_top - page, page, Perm::RW, Perm::RW)?;
    s.map_guard(cfg.stack_top - 2 * page, page)?;
    be.map_zeroed(&mut s, cfg.challenge_va, page, Perm::R, Perm::R)?;
    be.kernel_write(&s, cfg.challenge_va, challenge)?;
    for seg in plan.segments() {
        be.protect(&mut s, seg.va, seg.memory_size, Perm::RX)?;
    }
    Ok(s)
}
