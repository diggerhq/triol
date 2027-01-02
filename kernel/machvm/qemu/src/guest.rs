//! K02 probe: the Mach VM interface with the MMU on and two tasks running at EL0.
//!
//! Boot follows integration/raw (B06): A01 plan, B01 kernel map, A07 vectors. Then
//! `tirol-machvm` owns two user maps (ASIDs 1 and 2) on B01's `Machine`. Each step
//! runs a few hand-assembled EL0 instructions; every EL0 abort goes to `Vm::fault`,
//! which resolves it (zero fill, shared page, copy-on-write break) or returns the
//! EXC_BAD_ACCESS the task would get. `svc #0x80` with x16 = -10 is the kernelrpc
//! allocate trap, served by `trap::kernelrpc` with F04's port names.
//!
//! Unsafe rationale: single vCPU, interrupts masked, no reentrancy. `ST` is written
//! once by kmain; kmain and the trap callbacks take it in turn, never at once (kmain
//! holds no reference to it across `run_user`).
use core::arch::{asm, global_asm};
use core::cell::RefCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use tirol_boot::{
    parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP, RAM_BASE,
    UART_BASE,
};
use tirol_mach::{Ipc, TaskId};
use tirol_machvm::abi::*;
use tirol_machvm::{trap, Access, Env, Fail, Fault as VmFault, MapId, Vm};
use tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Result};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory};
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

const USER_FRAMES: usize = 64;
const TABLE_FRAMES: usize = 64;
/// The VM's own ASID in the frame allocator (object pages are owned by the VM, not a task).
const OWNER: Asid = 200;
const LO: u64 = 0x1_0000_0000;
const HI: u64 = 0x7FFF_FE00_0000;

/// The EL0 program, one copy per task at CODE. Entry points: STORE, LOAD, RPC.
const CODE_WORDS: [u32; 6] = [
    0xB900_0001, // STORE: str w1, [x0]
    0xD400_0001, //        svc #0       (step done)
    0xB940_0001, // LOAD:  ldr w1, [x0]
    0xD400_0001, //        svc #0
    0xD400_1001, // RPC:   svc #0x80    (Mach trap, x16 = -n)
    0xD400_0001, //        svc #0
];
const STORE: u64 = 0;
const LOAD: u64 = 8;
const RPC: u64 = 16;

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
    early_puts("K02Q FAIL ");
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
    out!("K02Q FAIL {what}");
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

// ---------------------------------------------------------------- VM state and traps

struct Task {
    id: TaskId,
    map: MapId,
    asid: Asid,
    code: u64,
    /// The task's own task-port name (what `mach_task_self()` returns).
    name: u32,
}

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    ipc: Ipc,
    /// The running task while at EL0.
    cur: Option<(TaskId, MapId)>,
    /// Registers at the step's final `svc #0`.
    last: [u64; 31],
    /// EL0 aborts `Vm::fault` resolved during the current step.
    resolved: u32,
    /// The exception a step ended with.
    exc: Option<(u32, u32, u64)>,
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

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let s = st();
    match imm {
        0 => {
            s.last = frame.x;
            Outcome::Exit(0)
        }
        0x80 => {
            let Some((task, map)) = s.cur else {
                return Outcome::KernelPanic;
            };
            let mut a = [0u64; 8];
            a.copy_from_slice(&frame.x[..8]);
            match trap::kernelrpc(&mut s.vm, env!(s), &s.ipc, task, map, frame.x[16], &a) {
                Some(Ok(kr)) => {
                    frame.x[0] = u64::from(kr);
                    Outcome::Resume
                }
                Some(Err(f)) => fail(format_args!("kernelrpc {f:?}")),
                None => fail(format_args!("trap x16={:#x}", frame.x[16])),
            }
        }
        _ => fail(format_args!("svc #{imm:#x}")),
    }
}

fn user_fault(_: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    let s = st();
    let access = match fault {
        Fault::Data { write: true, .. } => Access::Write,
        Fault::Data { .. } => Access::Read,
        Fault::Instruction { .. } => Access::Exec,
        _ => return Outcome::Fault(fault),
    };
    let Some((_, map)) = s.cur else {
        return Outcome::KernelPanic;
    };
    match s.vm.fault(env!(s), map, info.far_el1, access) {
        Ok(VmFault::Resolved) => {
            s.resolved += 1;
            Outcome::Resume
        }
        Ok(VmFault::Exception {
            exception,
            code,
            subcode,
        }) => {
            s.exc = Some((exception, code, subcode));
            Outcome::Fault(fault)
        }
        Err(f) => fail(format_args!("vm fault {f:?}")),
    }
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "K02Q FAIL trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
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

/// How a step ended.
enum Step {
    /// `svc #0`: registers at that point, aborts resolved on the way.
    Done([u64; 31], u32),
    /// The task took EXC_BAD_ACCESS (exception, code, subcode).
    Exc(u32, u32, u64),
}

/// Run `t` at EL0 from `t.code + entry` with the given registers.
fn step(t: &Task, entry: u64, regs: &[(usize, u64)]) -> Step {
    let mut frame = TrapFrame {
        x: [0; 31],
        sp_el0: 0,
        elr_el1: t.code + entry,
        spsr_el1: 0,
    };
    for &(i, v) in regs {
        frame.x[i] = v;
    }
    {
        let s = st();
        s.cur = Some((t.id, t.map));
        s.resolved = 0;
        s.exc = None;
        s.cell
            .borrow_mut()
            .activate(t.asid)
            .unwrap_or_else(|e| fail(format_args!("activate {e:?}")));
    }
    // SAFETY: the active TTBR0 holds only this task's machvm mappings (EL0 pages);
    // kernel memory is TTBR1 and EL1-only. The frame targets EL0t.
    let outcome = unsafe { traps::run_user(&mut frame) }
        .unwrap_or_else(|e| fail(format_args!("enter {e:?}")));
    let s = st();
    s.cell.borrow_mut().deactivate();
    s.cur = None;
    match (outcome, s.exc) {
        (Outcome::Exit(0), None) => Step::Done(s.last, s.resolved),
        (Outcome::Fault(_), Some((e, c, sub))) => Step::Exc(e, c, sub),
        (o, _) => fail(format_args!("step outcome {o:?}")),
    }
}

fn store(t: &Task, va: u64, v: u32) -> Step {
    step(t, STORE, &[(0, va), (1, u64::from(v))])
}

fn load(t: &Task, va: u64) -> Step {
    step(t, LOAD, &[(0, va)])
}

fn done(what: &str, s: Step) -> ([u64; 31], u32) {
    match s {
        Step::Done(x, n) => (x, n),
        Step::Exc(e, c, sub) => fail(format_args!("{what}: exception {e} code {c} at {sub:#x}")),
    }
}

/// Hardware leaf permissions of `va` in `asid`'s tables, as EL0 sees them.
fn leaf(asid: Asid, va: u64) -> &'static str {
    let s = st();
    let m = s.cell.borrow();
    let root = m
        .root(asid)
        .unwrap_or_else(|e| fail(format_args!("root {e:?}")));
    match table::walk(&m.mem, root, va) {
        Walk::Page { desc: d, .. } => match desc::prot_of(d) {
            Some(Prot::U_R) => "u-r",
            Some(Prot::U_RW) => "u-rw",
            Some(Prot::U_RX) => "u-rx",
            _ => "other",
        },
        Walk::Missing(_) => "missing",
        Walk::Bad(_) => "bad",
    }
}

fn leaf_pa(asid: Asid, va: u64) -> u64 {
    let s = st();
    let m = s.cell.borrow();
    match table::walk(&m.mem, m.root(asid).unwrap_or(0), va) {
        Walk::Page { pa, .. } => pa,
        _ => 0,
    }
}

fn kr<T>(what: &str, r: core::result::Result<T, Fail>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}

/// A task: its IPC space, its machvm map and its code page (written, then R+X).
fn new_task(asid: Asid) -> Task {
    let s = st();
    let id = s
        .ipc
        .create_task()
        .unwrap_or_else(|| fail(format_args!("create_task")));
    let name = s
        .ipc
        .task_self(id)
        .unwrap_or_else(|| fail(format_args!("task_self")));
    let map = kr("map_create", s.vm.map_create(env!(s), asid, LO, HI));
    let code = kr(
        "allocate code",
        s.vm.allocate(env!(s), map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    let mut bytes = [0u8; 24];
    for (i, w) in CODE_WORDS.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    kr("copy code", s.vm.copy_out(env!(s), map, code, &bytes));
    kr(
        "protect code",
        s.vm.protect(
            env!(s),
            map,
            code,
            PAGE,
            false,
            VM_PROT_READ | VM_PROT_EXECUTE,
        ),
    );
    Task {
        id,
        map,
        asid,
        code,
        name,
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
        addr_of_mut!((*p).ipc).write(Ipc::default());
        addr_of_mut!((*p).cur).write(None);
        addr_of_mut!((*p).last).write([0; 31]);
        addr_of_mut!((*p).resolved).write(0);
        addr_of_mut!((*p).exc).write(None);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    out!("K02Q BEGIN page={}", PAGE);
    scenario();
    let s = st();
    let left = (
        s.frames.live_frames() - base.0,
        s.tables.live_frames() - base.1,
    );
    out!(
        "K02Q TEARDOWN frames={} tables={} objects={} exec_frames={}",
        left.0,
        left.1,
        s.vm.live_objects(),
        s.cell.borrow().exec_frames()
    );
    out!("K02Q END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}

fn scenario() {
    let a = new_task(1);
    let b = new_task(2);
    out!(
        "K02Q TASKS a.code={} b.code={}",
        leaf(a.asid, a.code),
        leaf(b.asid, b.code)
    );

    // EL0 mach_vm_allocate (trap -10) with a malloc tag; the address is copied out to
    // a scratch page the kernel allocated in A.
    let s = st();
    let scratch = kr(
        "allocate scratch",
        s.vm.allocate(env!(s), a.map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    let flags =
        u64::from(VM_FLAGS_ANYWHERE | VM_FLAGS_PURGABLE | vm_make_tag(VM_MEMORY_MALLOC_TINY));
    let (x, _) = done(
        "allocate trap",
        step(
            &a,
            RPC,
            &[
                (0, u64::from(a.name)),
                (1, scratch),
                (2, PAGE),
                (3, flags),
                (16, (-10i64) as u64),
            ],
        ),
    );
    let s = st();
    let mut ab = [0u8; 8];
    kr("copy_in", s.vm.copy_in(env!(s), a.map, scratch, &mut ab));
    let va = u64::from_le_bytes(ab);
    out!(
        "K02Q TRAP mach_vm_allocate kr={} lazy={}",
        x[0],
        leaf(a.asid, va)
    );

    // EL0 store: the first touch is a translation fault that Vm::fault zero-fills.
    let (_, n) = done("A store", store(&a, va, 0x4141_4141));
    out!("K02Q A store resolved={n} leaf={}", leaf(a.asid, va));

    // Positive: a memory entry from A mapped shared into B; both see each other's writes.
    let s = st();
    let (h, size) = kr(
        "make_memory_entry",
        s.vm.make_memory_entry(env!(s), a.map, PAGE, va, VM_PROT_DEFAULT),
    );
    // Kernel-side publication and transfer. EL0 still performs the actual loads and stores.
    let name = kr("publish entry", s.vm.publish_entry(&mut s.ipc, a.id, h));
    kr(
        "claim",
        s.vm.claim_entry(&s.ipc, a.id, name, a.name, VM_LEDGER_TAG_GRAPHICS, 0),
    );
    let other = s
        .ipc
        .insert_send(a.id, name, b.id)
        .unwrap_or_else(|| fail(format_args!("transfer entry")));
    if s.ipc.task_of_name(a.id, name).is_some()
        || s.vm.entry_for_port(&s.ipc, b.id, b.name) != Err(Fail::Kern(KERN_INVALID_RIGHT))
        || s.ipc.deallocate(a.id, name) != KERN_SUCCESS
        || kr("still held", s.vm.reap_entry_ports(env!(s), &mut s.ipc)) != 0
    {
        fail(format_args!("entry right or type"));
    }
    if s.vm
        .claim_entry(&s.ipc, b.id, other, b.name, VM_LEDGER_TAG_GRAPHICS, 0)
        != Err(Fail::Kern(KERN_NO_ACCESS))
    {
        fail(format_args!("foreign claim"));
    }
    let received = kr("resolve entry", s.vm.entry_for_port(&s.ipc, b.id, other));
    let vb = kr(
        "map_entry",
        s.vm.map_entry(
            env!(s),
            b.map,
            0,
            PAGE,
            0,
            VM_FLAGS_ANYWHERE,
            Some(received),
            0,
            false,
            VM_PROT_DEFAULT,
            VM_PROT_DEFAULT,
            VM_INHERIT_SHARE,
        ),
    );
    if s.ipc.deallocate(b.id, other) != KERN_SUCCESS
        || kr("last sender", s.vm.reap_entry_ports(env!(s), &mut s.ipc)) != 1
        || s.ipc.audit().is_err()
    {
        fail(format_args!("entry cleanup"));
    }
    let balance = kr("ledger", s.vm.ledger(&s.ipc, a.id, VM_LEDGER_TAG_GRAPHICS));
    if balance.objects != 1 || balance.nonvolatile_bytes != PAGE {
        fail(format_args!("shared charge"));
    }
    out!("K02Q ENTRY size={size:#x}");
    let (x, _) = done("B load", load(&b, vb));
    out!(
        "K02Q B load {:#x} same_frame={}",
        x[1] as u32,
        leaf_pa(a.asid, va) == leaf_pa(b.asid, vb)
    );
    done("B store", store(&b, vb + 4, 0x4242_4242));
    let (x, _) = done("A load", load(&a, va + 4));
    out!("K02Q A load {:#x}", x[1] as u32);
    let s = st();
    let r = kr("region", s.vm.region(a.map, va));
    out!(
        "K02Q REGION a tag={} prot={}/{} share_mode={} resident={}",
        r.user_tag,
        r.protection,
        r.max_protection,
        r.share_mode,
        r.pages_resident
    );

    // Copy-on-write: mach_vm_read of A's page into B, then A writes.
    let snap = kr("read", s.vm.read(env!(s), a.map, va, PAGE, b.map));
    out!(
        "K02Q COW before a={} b.snap={}",
        leaf(a.asid, va),
        leaf(b.asid, snap)
    );
    let (_, n) = done("A cow store", store(&a, va, 0x4343_4343));
    let (x1, _) = done("B snap load", load(&b, snap));
    let (x2, _) = done("B shared load", load(&b, vb));
    out!(
        "K02Q COW break resolved={n} a={} snap={:#x} shared={:#x}",
        leaf(a.asid, va),
        x1[1] as u32,
        x2[1] as u32
    );

    // Negative control: store through a read-only mapping.
    let s = st();
    kr(
        "protect",
        s.vm.protect(env!(s), a.map, va, PAGE, false, VM_PROT_READ),
    );
    match store(&a, va + 0x10, 1) {
        Step::Exc(e, c, sub) => out!(
            "K02Q NEGATIVE store_to_read_only exception={e} code={c} subcode=+{:#x} leaf={}",
            sub - va,
            leaf(a.asid, va)
        ),
        Step::Done(..) => out!("K02Q NEGATIVE store_to_read_only SUCCEEDED"),
    }
    match load(&a, LO - PAGE) {
        Step::Exc(e, c, _) => out!("K02Q NEGATIVE load_unmapped exception={e} code={c}"),
        Step::Done(..) => out!("K02Q NEGATIVE load_unmapped SUCCEEDED"),
    }
    // A trap naming another task's port acts on nothing.
    let s = st();
    let foreign = s
        .ipc
        .insert_send(a.id, a.name, b.id)
        .unwrap_or_else(|| fail(format_args!("insert_send")));
    let (x, _) = done(
        "foreign trap",
        step(
            &b,
            RPC,
            &[
                (0, u64::from(foreign)),
                (1, vb),
                (2, PAGE),
                (3, 1),
                (16, (-10i64) as u64),
            ],
        ),
    );
    out!("K02Q NEGATIVE foreign_task_allocate kr={:#x}", x[0]);

    let s = st();
    kr("destroy a", s.vm.map_destroy(env!(s), a.map));
    kr("destroy b", s.vm.map_destroy(env!(s), b.map));
    if kr(
        "final ledger",
        s.vm.ledger(&s.ipc, a.id, VM_LEDGER_TAG_GRAPHICS),
    ) != Default::default()
    {
        fail(format_args!("leaked charge"));
    }
    for task in [a.id, b.id] {
        kr(
            "task teardown",
            s.vm.ipc_update(env!(s), &mut s.ipc, |ipc| ipc.destroy_task(task)),
        );
    }
    if s.ipc.live_ports() != 0 {
        fail(format_args!("leaked ports"));
    }
}
