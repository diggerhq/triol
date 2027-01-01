//! Q06 probe: IOSurface with the MMU on and two tasks running at EL0.
//!
//! Boot, memory and console are K02's probe (kernel/machvm/qemu, itself from B06
//! integration/raw): A01 plan, B01 kernel map, A07 vectors, two K02 user maps (ASIDs 1
//! and 2), every EL0 abort resolved by `Vm::fault`. On top: the IOSurface service
//! (`tirol_iosurface::Root`) and F04's IPC for surface ports.
//!
//! STUB until K07 (kernel/iokit) lands: EL0 reaches the IOSurfaceRoot selector table
//! with `svc #0x5` (x0 = selector, x1..x6 scalars; x0 = IOReturn, x1..x4 outputs), a
//! stand-in for `IOConnectCallScalarMethod`. STUB until EL0 `mach_msg` works on K02
//! maps: the surface port moves from A to B by a kernel-side F04 send/receive with a
//! real port descriptor, not by EL0 mach_msg.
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
use tirol_iosurface::abi::*;
use tirol_iosurface::{client, Caller, Root};
use tirol_mach::{Ipc, TaskId};
use tirol_machvm::abi::{VM_FLAGS_ANYWHERE, VM_PROT_EXECUTE, VM_PROT_READ};
use tirol_machvm::{Access, Env, Fail, Fault as VmFault, MapId, Vm};
use tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Result};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory};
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
    static q06_user_start: u8;
    static q06_user_end: u8;
    static q06_store: u8;
    static q06_load: u8;
    static q06_call: u8;
    static q06_fill: u8;
    static q06_hash: u8;
    fn mmu_on(ttbr0: u64, ttbr1: u64, tcr: u64, mair: u64, sctlr: u64, lo: u64, hi: u64) -> !;
}

const USER_FRAMES: usize = 64;
const TABLE_FRAMES: usize = 64;
/// The VM's own ASID in the frame allocator (object pages are owned by the VM, not a task).
const OWNER: Asid = 200;
const LO: u64 = 0x1_0000_0000;
const HI: u64 = 0x7FFF_FE00_0000;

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
    early_puts("Q06Q FAIL ");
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
    out!("Q06Q FAIL {what}");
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
}

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    ipc: Ipc,
    root: Root,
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
        // STUB (K07): IOConnectCallScalarMethod on the IOSurfaceRoot user client.
        0x5 => {
            let Some((task, map)) = s.cur else {
                return Outcome::KernelPanic;
            };
            let mut a = [0u64; 6];
            a.copy_from_slice(&frame.x[1..7]);
            let mut o = [0u64; 4];
            let caller = Caller { task, map };
            let sel = frame.x[0] as u32;
            let r = client::call(
                &mut s.root,
                &mut s.vm,
                env!(s),
                &mut s.ipc,
                caller,
                sel,
                &a,
                &mut o,
            );
            frame.x[0] = match r {
                Ok(()) => 0,
                Err(f) => {
                    if let Some(what) = f.unsupported() {
                        out!("T0 UNSUPPORTED {LAUNCH} {what}");
                    }
                    u64::from(f.ret())
                }
            };
            frame.x[1..5].copy_from_slice(&o);
            Outcome::Resume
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
        "Q06Q FAIL trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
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

/// Offset of an EL0 routine in the code page.
fn entry(p: *const u8) -> u64 {
    sym(p) - sym(addr_of!(q06_user_start))
}

fn store(t: &Task, va: u64, v: u32) -> Step {
    step(t, entry(addr_of!(q06_store)), &[(0, va), (1, u64::from(v))])
}

fn load(t: &Task, va: u64) -> u32 {
    let (x, _) = done("load", step(t, entry(addr_of!(q06_load)), &[(0, va)]));
    x[1] as u32
}

/// EL0 IOSurfaceRoot call: (IOReturn, outputs).
fn call(t: &Task, sel: u32, args: &[u64]) -> (u32, [u64; 4]) {
    let mut regs = [(0usize, u64::from(sel)); 7];
    for (i, &v) in args.iter().enumerate() {
        regs[i + 1] = (i + 1, v);
    }
    let (x, _) = done(
        "call",
        step(t, entry(addr_of!(q06_call)), &regs[..args.len() + 1]),
    );
    (x[0] as u32, [x[1], x[2], x[3], x[4]])
}

/// EL0 fill of `len` bytes at `va` from `seed`: aborts resolved on the way.
fn fill(t: &Task, va: u64, len: u64, seed: u32) -> u32 {
    let regs = [(0, va), (1, len), (2, u64::from(seed))];
    done("fill", step(t, entry(addr_of!(q06_fill)), &regs)).1
}

/// EL0 FNV-1a over `len` bytes at `va`, 32-bit words.
fn hash(t: &Task, va: u64, len: u64) -> u64 {
    done(
        "hash",
        step(t, entry(addr_of!(q06_hash)), &[(0, va), (1, len)]),
    )
    .0[2]
}

/// The same hash, computed by the kernel through `Vm::copy_in`.
fn khash(t: &Task, va: u64, len: u64) -> u64 {
    let s = st();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buf = [0u8; 256];
    let mut off = 0;
    while off < len {
        let n = (len - off).min(256) as usize;
        kr(
            "copy_in",
            s.vm.copy_in(env!(s), t.map, va + off, &mut buf[..n]),
        );
        for w in buf[..n].chunks(4) {
            h ^= u64::from(u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        off += n as u64;
    }
    h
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
    let map = kr("map_create", s.vm.map_create(env!(s), asid, LO, HI));
    let code = kr(
        "allocate code",
        s.vm.allocate(env!(s), map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    let (start, end) = (sym(addr_of!(q06_user_start)), sym(addr_of!(q06_user_end)));
    // SAFETY: q06_user_start..q06_user_end is the EL0 program in this image's rodata.
    let bytes = unsafe { core::slice::from_raw_parts(start as *const u8, (end - start) as usize) };
    kr("copy code", s.vm.copy_out(env!(s), map, code, bytes));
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
        let root = Root::new(&mut (*p).ipc).unwrap_or_else(|_| fail(format_args!("Root::new")));
        addr_of_mut!((*p).root).write(root);
        addr_of_mut!((*p).cur).write(None);
        addr_of_mut!((*p).last).write([0; 31]);
        addr_of_mut!((*p).resolved).write(0);
        addr_of_mut!((*p).exc).write(None);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    out!("Q06Q BEGIN page={}", PAGE);
    scenario();
    let s = st();
    let left = (
        s.frames.live_frames() - base.0,
        s.tables.live_frames() - base.1,
    );
    out!(
        "Q06Q TEARDOWN frames={} tables={} objects={} entries={} surfaces={} exec_frames={}",
        left.0,
        left.1,
        s.vm.live_objects(),
        s.vm.live_entries(),
        s.root.live_surfaces(),
        s.cell.borrow().exec_frames()
    );
    out!("Q06Q END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}

/// `<launch>` in `T0 UNSUPPORTED <launch> <what>` for this probe's single launch.
const LAUNCH: u32 = 1;

/// STUB (EL0 mach_msg on K02 maps): A sends B a copy of its send right `name` in a
/// real F04 message with a port descriptor; returns B's name for it.
fn transfer(from: &Task, name: u32, to: &Task) -> u32 {
    use tirol_mach::abi::{COPY_SEND, HEADER_SIZE, RIGHT_RECEIVE};
    use tirol_mach::msg::{encode_send, parse_send, Desc};
    let s = st();
    let inbox = s.ipc.alloc_receive(to.id).unwrap_or_else(|| nope());
    let dest = s
        .ipc
        .insert_send(to.id, inbox, from.id)
        .unwrap_or_else(|| nope());
    let mut buf = [0u8; 128];
    let d = [Desc {
        name,
        disp: COPY_SEND,
    }];
    let n = encode_send(&mut buf, (dest, COPY_SEND), (0, 0), 0x5106, Some(&d), &[]);
    let m = parse_send(&buf[..n]).unwrap_or_else(|_| nope());
    s.ipc.send(from.id, &m).unwrap_or_else(|_| nope());
    let mut got = [0u8; 128];
    let mut len = 0;
    s.ipc
        .receive(to.id, inbox, 128, &mut |b| {
            got[..b.len()].copy_from_slice(b);
            len = b.len();
            true
        })
        .unwrap_or_else(|_| nope());
    s.ipc.deallocate(from.id, dest);
    s.ipc.mod_refs(to.id, inbox, RIGHT_RECEIVE, -1);
    let o = HEADER_SIZE + 4;
    if len < o + 4 {
        nope();
    }
    u32::from_le_bytes([got[o], got[o + 1], got[o + 2], got[o + 3]])
}

fn scenario() {
    let a = new_task(1);
    let b = new_task(2);

    // A: IOSurfaceCreate 64x64 BGRA (not global). Lazy: nothing mapped until touched.
    let (k, o) = call(&a, SEL_CREATE, &[64, 64, u64::from(PF_BGRA), 0, 0, 0]);
    let (id, va, size) = (o[0], o[1], o[2]);
    let s = st();
    let tag = kr("region", s.vm.region(a.map, va)).user_tag;
    out!(
        "Q06Q CREATE kr={k:#x} id={id} alloc={size:#x} bpr={} tag={tag} leaf={}",
        o[3],
        leaf(a.asid, va)
    );

    // Positive: A locks, fills every byte at EL0, unlocks (seed 0 -> 1).
    let (k1, l) = call(&a, SEL_LOCK, &[id, 0]);
    let resolved = fill(&a, va, size, 0x5106);
    let (k2, u) = call(&a, SEL_UNLOCK, &[id, 0]);
    out!(
        "Q06Q FILL lock={k1:#x} seed={} resolved={resolved} unlock={k2:#x} seed={}",
        l[0],
        u[0]
    );

    // B cannot find a non-global surface by id.
    let (k, _) = call(&b, SEL_LOOKUP, &[id]);
    out!("Q06Q LOOKUP_ID non_global kr={k:#x}");

    // The surface port moves A -> B; B looks the surface up from it.
    let (k, p) = call(&a, SEL_CREATE_PORT, &[id]);
    let pb = transfer(&a, p[0] as u32, &b);
    let (k2, o) = call(&b, SEL_LOOKUP_PORT, &[u64::from(pb)]);
    let vb = o[1];
    out!(
        "Q06Q LOOKUP_PORT create={k:#x} lookup={k2:#x} same_id={} alloc={:#x} b_leaf={}",
        o[0] == id,
        o[2],
        leaf(b.asid, vb)
    );

    // B reads the whole surface at EL0 under a read-only lock: identical bytes.
    let (k, l) = call(&b, SEL_LOCK, &[id, u64::from(K_IOSURFACE_LOCK_READ_ONLY)]);
    let (ha, hb) = (hash(&a, va, size), hash(&b, vb, size));
    out!(
        "Q06Q HASH lock_ro={k:#x} seed={} a={ha:#x} b={hb:#x} kernel={:#x} identical={} same_frame={}",
        l[0],
        khash(&a, va, size),
        ha == hb,
        leaf_pa(a.asid, va) == leaf_pa(b.asid, vb)
    );

    // Negative control: a write while B holds the read-only lock is refused, and the
    // surface is unchanged.
    let s = st();
    let scratch = kr(
        "allocate scratch",
        s.vm.allocate(env!(s), a.map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    done("scratch store", store(&a, scratch, 0x5a5a_5a5a));
    let before = load(&b, vb);
    let (k, _) = call(&a, SEL_WRITE, &[id, 0, scratch, 4]);
    out!(
        "Q06Q NEGATIVE write_read_only_locked kr={k:#x} unchanged={}",
        load(&b, vb) == before
    );
    let (k, _) = call(&a, SEL_UNLOCK, &[id, u64::from(K_IOSURFACE_LOCK_READ_ONLY)]);
    out!("Q06Q NEGATIVE unlock_without_lock kr={k:#x}");

    // Unlocked: the same write goes through and B sees it.
    let (k1, u) = call(&b, SEL_UNLOCK, &[id, u64::from(K_IOSURFACE_LOCK_READ_ONLY)]);
    let (k2, _) = call(&a, SEL_WRITE, &[id, 0, scratch, 4]);
    out!(
        "Q06Q WRITE unlock={k1:#x} seed={} write={k2:#x} b_sees={:#x}",
        u[0],
        load(&b, vb)
    );

    // Unimplemented entry point: traps as T0 UNSUPPORTED, returns kIOReturnUnsupported.
    let (k, _) = call(&a, SEL_SET_PURGEABLE, &[id, 0]);
    out!("Q06Q UNSUPPORTED set_purgeable kr={k:#x}");

    // A global biplanar 4:2:0 surface (video / Metal): B finds it by id.
    let (k, o) = call(
        &a,
        SEL_CREATE,
        &[64, 32, u64::from(PF_420V), 0, u64::from(CREATE_GLOBAL), 0],
    );
    let g = o[0];
    let (k2, lb) = call(&b, SEL_LOOKUP, &[g]);
    let get = |key: u32| call(&b, SEL_GET, &[g, u64::from(key)]).1[0];
    let plane1 = 1 << KEY_PLANE_SHIFT;
    out!(
        "Q06Q GLOBAL create={k:#x} lookup={k2:#x} alloc={:#x} planes={} y_bpr={} cbcr={}x{} bpe={} offset={}",
        lb[1],
        get(KEY_PLANE_COUNT),
        get(KEY_BYTES_PER_ROW),
        get(KEY_WIDTH | plane1),
        get(KEY_HEIGHT | plane1),
        get(KEY_BYTES_PER_ELEMENT | plane1),
        get(KEY_PLANE_OFFSET | plane1)
    );

    // Teardown: B releases, the port's last sender goes (F04 no-senders STUB), A exits.
    let (k1, _) = call(&b, SEL_RELEASE, &[id]);
    let (k2, _) = call(&b, SEL_RELEASE, &[g]);
    let s = st();
    s.ipc.deallocate(b.id, pb);
    s.ipc.deallocate(a.id, p[0] as u32);
    kr2(
        "no_senders",
        s.root.no_senders(&mut s.vm, env!(s), &mut s.ipc, id as u32),
    );
    let live = s.root.live_surfaces();
    kr2("task_exit a", s.root.task_exit(&mut s.vm, env!(s), a.id));
    kr2("task_exit b", s.root.task_exit(&mut s.vm, env!(s), b.id));
    out!(
        "Q06Q RELEASE b={k1:#x}/{k2:#x} after_no_senders={live} surfaces={} handles={}",
        s.root.live_surfaces(),
        s.root.live_handles()
    );
    kr("destroy a", s.vm.map_destroy(env!(s), a.map));
    kr("destroy b", s.vm.map_destroy(env!(s), b.map));
    s.ipc.destroy_task(a.id);
    s.ipc.destroy_task(b.id);
}

fn nope() -> ! {
    fail(format_args!("transfer"))
}

fn kr2<T>(what: &str, r: tirol_iosurface::Ret<T>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}
