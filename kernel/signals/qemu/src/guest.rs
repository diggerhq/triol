//! K03 probe: BSD signals and Mach exception ports for one task with two EL0 threads.
//!
//! Boot is kernel/machvm's K02 harness (integration/raw, B06): A01 plan, B01 kernel
//! map, A07 vectors, then `tirol-machvm` owns one user map (ASID 1). The EL0 program
//! is `probe.S`: a main thread that installs handlers and faults, and an exception
//! server thread. A small cooperative scheduler runs them. Every `svc #0x80` returns
//! to the scheduler, which serves the signal syscalls through `tirol_signals::sys`,
//! a few Mach traps, and a `mach_msg` stand-in that carries exception raises and
//! set-exception-ports requests (F04 cannot send kernel-originated messages yet; see
//! README "Stubs"). Before each return to EL0 the scheduler calls `Proc::deliver`.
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
use tirol_machvm::abi::{VM_FLAGS_ANYWHERE, VM_PROT_EXECUTE, VM_PROT_READ};
use tirol_machvm::{Access, Env, Fail, Fault as VmFault, MapId, Vm};
use tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Result};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table;
use tirol_mmu::{Arch, Machine, Memory};
use tirol_signals::abi::*;
use tirol_signals::crash::{CrashReport, LINE};
use tirol_signals::exc::{self, ExcPorts, RaiseNames, Triage, HOST, TASK, THREAD};
use tirol_signals::proc::{Delivery, Proc};
use tirol_signals::sys::{self, Sys};
use tirol_signals::{Regs, UserMem, CPSR_NZCV};
use tirol_traps::{
    arch as traps, Callbacks, ExceptionInfo, Fault, Outcome, PanicReason, TrapContext, TrapFrame,
};

global_asm!(include_str!("entry.S"));
global_asm!(include_str!("probe.S"));

extern "C" {
    static __kernel_start: u8;
    static __boot_start: u8;
    static __boot_end: u8;
    static __text_end: u8;
    static __rodata_end: u8;
    static __rw_end: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
    static k03_probe_start: u8;
    static k03_probe_end: u8;
    static k03_main: u8;
    static k03_server: u8;
    fn mmu_on(ttbr0: u64, ttbr1: u64, tcr: u64, mair: u64, sctlr: u64, lo: u64, hi: u64) -> !;
}

const USER_FRAMES: usize = 64;
const TABLE_FRAMES: usize = 64;
const OWNER: Asid = 200;
const ASID: Asid = 1;
const LO: u64 = 0x1_0000_0000;
const HI: u64 = 0x7FFF_FE00_0000;
const PID: i32 = 100;
const SALT: u64 = 0x5a5a_1234_0000_0000;

// Port names in the task's space: a fixed stand-in for F04's space (README, Stubs).
const TASK_PORT: u32 = 0x103;
const THREAD_PORTS: [u32; 2] = [0x203, 0x303];
const HOST_PORT: u32 = 0x403;
const EXC_PORT: u32 = 0x503;
const MIG_REPLY_PORT: u32 = 0x603;
const RAISE_REPLY_PORT: u32 = 0x703;
const MACH_MSG_SUCCESS: u64 = 0;
const MACH_SEND_INVALID_DEST: u64 = 0x1000_0003;
const MACH_RCV_INVALID_NAME: u64 = 0x1000_4002;
const MACH_SEND_MSG: u64 = 1;
const MACH_RCV_MSG: u64 = 2;
const ENOSYS: i32 = 78;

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
    early_puts("K03Q FAIL ");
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
    out!("K03Q FAIL {what}");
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

// ---------------------------------------------------------------- state

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Ready,
    /// In `mach_msg` receive on the exception port: buffer and its size.
    Recv(u64, u64),
    /// Waiting for the reply to a raise.
    Reply,
    /// In sigsuspend.
    Suspended,
    Dead,
}

#[derive(Clone, Copy)]
struct Th {
    regs: Regs,
    run: Run,
}

/// The raise a thread waits on.
#[derive(Clone, Copy)]
struct Raise {
    t: usize,
    triage: Triage,
    id: u32,
    far: u64,
    esr: u32,
    /// EXC_CRASH: a notification, nobody waits.
    notify: bool,
}

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    map: MapId,
    proc: Proc,
    th: [Th; 2],
    ports: [ExcPorts<u32>; 4],
    queued: Option<([u8; exc::RAISE64_SIZE], usize)>,
    raise: Option<Raise>,
    clock: u64,
    exiting: Option<u32>,
    /// The exception the last EL0 abort produced: exception, code, subcode, far, esr.
    exc: Option<(u32, u32, u64, u64, u32)>,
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

/// User memory of the task through machvm's copyin/copyout (map permissions apply).
struct Um<'a> {
    vm: &'a mut Vm,
    cell: &'a RefCell<Mach>,
    frames: &'a mut FrameAllocator<USER_FRAMES>,
    tables: &'a mut FrameAllocator<TABLE_FRAMES>,
    map: MapId,
}

impl UserMem for Um<'_> {
    fn read(&mut self, va: u64, buf: &mut [u8]) -> bool {
        let env = Env {
            mmu: self.cell,
            frames: &mut *self.frames,
            tables: &mut *self.tables,
        };
        self.vm.copy_in(env, self.map, va, buf).is_ok()
    }
    fn write(&mut self, va: u64, data: &[u8]) -> bool {
        let env = Env {
            mmu: self.cell,
            frames: &mut *self.frames,
            tables: &mut *self.tables,
        };
        self.vm.copy_out(env, self.map, va, data).is_ok()
    }
}

macro_rules! um {
    ($s:expr) => {
        Um {
            vm: &mut $s.vm,
            cell: &$s.cell,
            frames: &mut $s.frames,
            tables: &mut $s.tables,
            map: $s.map,
        }
    };
}

struct KEnv(u64);

impl tirol_signals::env::Env for KEnv {
    fn thread_of_port(&self, port: u32) -> Option<usize> {
        THREAD_PORTS.iter().position(|&p| p == port)
    }
    fn pid_exists(&self, _: i32) -> bool {
        false
    }
    fn now_us(&self) -> u64 {
        self.0
    }
}

fn user_svc(_: &mut TrapFrame, imm: u16) -> Outcome {
    if imm == 0x80 {
        // Served by the scheduler outside trap context; the frame keeps the registers.
        Outcome::Exit(0)
    } else {
        fail(format_args!("svc #{imm:#x}"))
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
    match s.vm.fault(env!(s), s.map, info.far_el1, access) {
        Ok(VmFault::Resolved) => Outcome::Resume,
        Ok(VmFault::Exception {
            exception,
            code,
            subcode,
        }) => {
            s.exc = Some((exception, code, subcode, info.far_el1, info.esr_el1 as u32));
            Outcome::Fault(fault)
        }
        Err(f) => fail(format_args!("vm fault {f:?}")),
    }
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "K03Q FAIL trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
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

fn kr<T>(what: &str, r: core::result::Result<T, Fail>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}

fn unsupported(what: &str) {
    out!("T0 UNSUPPORTED 1 {what}");
}

// ---------------------------------------------------------------- EL0 entry

/// Run thread `t` at EL0 until its next svc or unresolved abort.
fn enter(t: usize) -> Outcome {
    let r = st().th[t].regs;
    let mut frame = TrapFrame {
        x: r.x,
        sp_el0: r.sp,
        elr_el1: r.pc,
        spsr_el1: r.cpsr & CPSR_NZCV,
    };
    {
        let s = st();
        s.exc = None;
        s.cell
            .borrow_mut()
            .activate(ASID)
            .unwrap_or_else(|e| fail(format_args!("activate {e:?}")));
    }
    // SAFETY: the active TTBR0 holds only this task's machvm mappings (EL0 pages);
    // kernel memory is TTBR1 and EL1-only. The frame targets EL0t.
    let o = unsafe { traps::run_user(&mut frame) }
        .unwrap_or_else(|e| fail(format_args!("enter {e:?}")));
    let s = st();
    s.cell.borrow_mut().deactivate();
    let r = &mut s.th[t].regs;
    r.x = frame.x;
    r.sp = frame.sp_el0;
    r.pc = frame.elr_el1;
    r.cpsr = frame.spsr_el1 & CPSR_NZCV;
    o
}

// ---------------------------------------------------------------- exceptions

/// Walk the exception ports from where `r.triage` stopped: queue a raise to the next
/// registered port, or fall back to the BSD signal.
fn triage(mut r: Raise) {
    let s = st();
    loop {
        let levels = [&s.ports[r.t], &s.ports[2], &s.ports[3]];
        match r.triage.next(levels) {
            exc::Step::Raise { level, slot } => {
                let lvl = ["thread", "task", "host"][level];
                out!(
                    "K03Q K raise thread={} level={lvl} exc={} code={:#x} subcode={:#x}",
                    r.t,
                    r.triage.exc,
                    r.triage.code,
                    r.triage.subcode
                );
                if slot.port != EXC_PORT {
                    fail(format_args!("raise to unknown port {:#x}", slot.port));
                }
                let mut b = [0u8; exc::RAISE64_SIZE];
                let names = RaiseNames {
                    reply: RAISE_REPLY_PORT,
                    local: EXC_PORT,
                    thread: THREAD_PORTS[r.t],
                    task: TASK_PORT,
                };
                let n = exc::encode_raise(&mut b, slot.behavior, names, &r.triage);
                r.id = layout_get32(&b, 20);
                s.queued = Some((b, n));
                s.raise = Some(r);
                if !r.notify {
                    s.th[r.t].run = Run::Reply;
                }
                pump();
                return;
            }
            exc::Step::Unsupported(w) => unsupported(w),
            exc::Step::Unhandled => {
                s.raise = None;
                if r.notify {
                    return;
                }
                let mut f = exc::to_signal(r.triage.exc, r.triage.code, r.triage.subcode);
                f.far = r.far;
                f.esr = r.esr;
                let what = s.proc.fault(r.t, f);
                out!("K03Q K unhandled thread={} -> {what:?}", r.t);
                s.th[r.t].run = Run::Ready;
                return;
            }
        }
    }
}

fn layout_get32(b: &[u8], off: usize) -> u32 {
    tirol_signals::layout::get32(b, off)
}

/// Hand a queued raise to a thread blocked in receive on the exception port.
fn pump() {
    let s = st();
    let Some((b, n)) = s.queued else { return };
    let Some(t) = (0..2).find(|&t| matches!(s.th[t].run, Run::Recv(..))) else {
        return;
    };
    let Run::Recv(buf, size) = s.th[t].run else {
        return;
    };
    if (n as u64) > size || !um!(s).write(buf, &b[..n]) {
        fail(format_args!("raise copyout"));
    }
    s.queued = None;
    s.th[t].regs.x[0] = MACH_MSG_SUCCESS;
    s.th[t].run = Run::Ready;
}

// ---------------------------------------------------------------- traps

fn mach_msg(t: usize) {
    let s = st();
    let a = s.th[t].regs.x;
    let (msg, opt, ssize, rsize, rname) = (a[0], a[1], a[2], a[3], a[4] as u32);
    if opt & MACH_SEND_MSG != 0 {
        let mut b = [0u8; exc::RAISE64_SIZE];
        let n = (ssize as usize).min(b.len());
        if !um!(s).read(msg, &mut b[..n]) {
            s.th[t].regs.x[0] = MACH_SEND_INVALID_DEST;
            return;
        }
        let remote = layout_get32(&b, 8);
        let level = match remote {
            TASK_PORT => Some(TASK),
            HOST_PORT => Some(HOST),
            p => THREAD_PORTS.iter().position(|&q| q == p).map(|_| THREAD),
        };
        if let Some(level) = level {
            // MIG *_set_exception_ports served by the kernel object.
            let (ret, reply, id) = match exc::parse_set(&b[..n]) {
                Ok(r) => {
                    let slot = match level {
                        THREAD => THREAD_PORTS.iter().position(|&q| q == remote).unwrap_or(0),
                        TASK => 2,
                        _ => 3,
                    };
                    let port = (r.port != 0).then_some(r.port);
                    let ret = s.ports[slot].set(r.mask, port, r.behavior, r.flavor, |_| {});
                    (ret.err().unwrap_or(KERN_SUCCESS), r.reply, r.id)
                }
                Err(e) => (e, layout_get32(&b, 12), layout_get32(&b, 20)),
            };
            out!("K03Q K set_exception_ports target={remote:#x} kr={ret}");
            if opt & MACH_RCV_MSG != 0 {
                let mut rb = [0u8; exc::REPLY_SIZE];
                exc::encode_reply(&mut rb, reply, id, ret);
                if rsize < rb.len() as u64 || !um!(s).write(msg, &rb) {
                    fail(format_args!("mig reply copyout"));
                }
            }
            s.th[t].regs.x[0] = MACH_MSG_SUCCESS;
            return;
        }
        if remote == RAISE_REPLY_PORT {
            s.th[t].regs.x[0] = MACH_MSG_SUCCESS;
            let Some(r) = s.raise.take() else {
                fail(format_args!("reply with no raise"));
            };
            let ret = exc::parse_reply(&b[..n], r.id);
            out!("K03Q K reply thread={} ret={ret:?}", r.t);
            if r.notify {
                return;
            }
            if ret == Some(KERN_SUCCESS) {
                // Handled: the faulting instruction runs again.
                s.th[r.t].run = Run::Ready;
            } else {
                triage(r);
            }
            return;
        }
        s.th[t].regs.x[0] = MACH_SEND_INVALID_DEST;
        return;
    }
    if opt & MACH_RCV_MSG != 0 {
        if rname != EXC_PORT {
            s.th[t].regs.x[0] = MACH_RCV_INVALID_NAME;
            return;
        }
        s.th[t].run = Run::Recv(msg, rsize);
        pump();
        return;
    }
    unsupported("mach_msg_options");
    s.th[t].regs.x[0] = MACH_SEND_INVALID_DEST;
}

fn record(b: &[u8; 32]) {
    let g32 = |o| layout_get32(b, o);
    let g64 = |o| tirol_signals::layout::get64(b, o);
    let (tag, a, x, y, z) = (g32(0), g32(4), g64(8), g64(16), g64(24));
    match tag {
        1 => out!("K03Q EL0 task_set_exception_ports case={x} kr={a}"),
        2 => out!("K03Q EL0 server id={z} exc={a} code={x:#x} subcode={y:#x}"),
        3 => out!("K03Q EL0 sigsegv signo={a} si_code={x} si_addr={y:#x} ss_flags={z}"),
        4 => out!("K03Q EL0 server mprotect ret={a} carry={x}"),
        5 => out!("K03Q EL0 store retried value={a:#x}"),
        6 => out!("K03Q EL0 sigalrm signo={a}"),
        7 => out!("K03Q EL0 sigusr signo={a} si_code={x} si_pid={y}"),
        8 => out!("K03Q EL0 sigsuspend errno={a} carry={x}"),
        9 => out!("K03Q EL0 sigpending set={a:#x}"),
        10 => out!("K03Q EL0 mark {a}"),
        11 => out!("K03Q EL0 setitimer_virtual errno={a} carry={x}"),
        _ => out!("K03Q EL0 tag={tag} a={a}"),
    }
}

fn svc(t: usize) {
    let s = st();
    let n = s.th[t].regs.x[16];
    match n as i64 {
        -27 => s.th[t].regs.x[0] = u64::from(THREAD_PORTS[t]),
        -28 => s.th[t].regs.x[0] = u64::from(TASK_PORT),
        -29 => s.th[t].regs.x[0] = u64::from(HOST_PORT),
        -31 => mach_msg(t),
        _ if n == SYS_WRITE => {
            let a = s.th[t].regs.x;
            let mut b = [0u8; 32];
            if a[0] != 1 || a[2] != 32 || !um!(s).read(a[1], &mut b) {
                fail(format_args!("write"));
            }
            record(&b);
            s.th[t].regs.ok(32);
        }
        _ if n == SYS_GETPID => s.th[t].regs.ok(PID as u64),
        _ if n == SYS_MPROTECT => {
            let a = s.th[t].regs.x;
            let r = s.vm.protect(env!(s), s.map, a[0], a[1], false, a[2] as u32);
            match r {
                Ok(()) => s.th[t].regs.ok(0),
                Err(_) => s.th[t].regs.err(EINVAL),
            }
        }
        _ => {
            let kenv = KEnv(s.clock);
            let mut mem = um!(s);
            match sys::syscall(&mut s.proc, t, &mut s.th[t].regs, &mut mem, &kenv) {
                Sys::Done => {}
                Sys::Block => s.th[t].run = Run::Suspended,
                Sys::Remote { .. } => fail(format_args!("remote kill")),
                Sys::Unsupported(w) => {
                    unsupported(w);
                    s.th[t].regs.err(ENOSYS);
                }
                Sys::NotMine => {
                    if (n as i64) < 0 {
                        out!("T0 UNSUPPORTED 1 mach_trap_{}", (n as i64).unsigned_abs());
                    } else {
                        out!("T0 UNSUPPORTED 1 bsd_{n}");
                    }
                    s.th[t].regs.err(ENOSYS);
                }
            }
        }
    }
}

/// The process dies of `sig`: crash record, EXC_CRASH notification, exit status.
fn terminate(t: usize, sig: u32, core: bool) {
    let s = st();
    let fault = s.proc.last_fault.filter(|f| f.sig == sig);
    let mut line = [0u8; LINE];
    let rep = CrashReport::new(PID, t, sig, fault, &s.th[t].regs);
    out!("K03Q {}", rep.format(&mut line));
    out!("K03Q K terminate signal={sig} core={core}");
    // Divergence (README): xnu stops the other threads in exit and sends EXC_CRASH to
    // a port outside the dying task. Here only the crashing thread stops, so the
    // in-task server thread can receive the notification; the run ends when nothing
    // is ready.
    s.exiting = Some(sig);
    s.th[t].run = Run::Dead;
    s.proc.remove_thread(t);
    if core {
        let (e, c, sub) = fault.map_or((0, 0, 0), |f| (f.exc, f.code, f.subcode));
        triage(Raise {
            t,
            triage: Triage::new(EXC_CRASH, exc::crash_code(sig, e, c), sub),
            id: 0,
            far: 0,
            esr: 0,
            notify: true,
        });
    }
}

// ---------------------------------------------------------------- scheduler

fn schedule() {
    let mut last = 1;
    loop {
        let s = st();
        for t in 0..2 {
            if s.th[t].run == Run::Suspended && s.proc.next(t).is_some() {
                s.th[t].run = Run::Ready;
            }
        }
        let pick = (1..=2)
            .map(|i| (last + i) % 2)
            .find(|&t| s.th[t].run == Run::Ready);
        let Some(t) = pick else {
            if s.exiting.is_some() {
                return;
            }
            match s.proc.timer_deadline() {
                Some(d) if s.clock < d => {
                    s.clock = d;
                    let fired = s.proc.tick(d);
                    out!("K03Q K clock {}us timer_fired={fired}", s.clock);
                    continue;
                }
                _ => fail(format_args!("deadlock")),
            }
        };
        last = t;
        let mut mem = um!(s);
        match s.proc.deliver(t, &mut s.th[t].regs, &mut mem) {
            Delivery::Nothing => {}
            Delivery::Caught { first, last, count } => {
                out!("K03Q K deliver thread={t} first={first} last={last} count={count}")
            }
            Delivery::Terminate { sig, core } => {
                terminate(t, sig, core);
                continue;
            }
            Delivery::Unsupported(w) => {
                unsupported(w);
                fail(format_args!("stop signal"));
            }
        }
        match enter(t) {
            Outcome::Exit(0) => svc(t),
            Outcome::Fault(_) => {
                let s = st();
                let Some((e, c, sub, far, esr)) = s.exc else {
                    fail(format_args!(
                        "fault without exception pc={:#x}",
                        s.th[t].regs.pc
                    ));
                };
                triage(Raise {
                    t,
                    triage: Triage::new(e, i64::from(c), sub as i64),
                    id: 0,
                    far,
                    esr,
                    notify: false,
                });
            }
            o => fail(format_args!(
                "thread {t} outcome {o:?} pc={:#x}",
                st().th[t].regs.pc
            )),
        }
    }
}

// ---------------------------------------------------------------- kmain

fn alloc(pages: u64) -> u64 {
    let s = st();
    kr(
        "allocate",
        s.vm.allocate(env!(s), s.map, 0, pages * PAGE, VM_FLAGS_ANYWHERE),
    )
}

fn scenario() {
    let s = st();
    let start = sym(addr_of!(k03_probe_start));
    let end = sym(addr_of!(k03_probe_end));
    let len = (end - start) as usize;
    if len as u64 > PAGE {
        fail(format_args!("probe too large"));
    }
    // SAFETY: the probe blob lies in this image's rodata between the two symbols.
    let probe = unsafe { core::slice::from_raw_parts(start as *const u8, len) };
    let code = alloc(1);
    kr("copy probe", s.vm.copy_out(env!(s), s.map, code, probe));
    kr(
        "protect code",
        s.vm.protect(
            env!(s),
            s.map,
            code,
            PAGE,
            false,
            VM_PROT_READ | VM_PROT_EXECUTE,
        ),
    );
    let data = alloc(1);
    let target = alloc(1);
    kr(
        "protect target",
        s.vm.protect(env!(s), s.map, target, PAGE, false, VM_PROT_READ),
    );
    let alt = alloc(2);
    let main_stack = alloc(2);
    let server_stack = alloc(1);
    out!(
        "K03Q LAYOUT probe={len} target={target:#x} alt=+{:#x}",
        alt - code
    );

    let entry = |sym_addr: u64| code + (sym_addr - start);
    let mut m = Regs::default();
    m.pc = entry(sym(addr_of!(k03_main)));
    m.sp = main_stack + 2 * PAGE;
    m.x[19] = data;
    m.x[20] = target;
    m.x[21] = alt;
    m.x[22] = u64::from(EXC_PORT);
    m.x[23] = u64::from(MIG_REPLY_PORT);
    let mut v = Regs::default();
    v.pc = entry(sym(addr_of!(k03_server)));
    v.sp = server_stack + PAGE;
    v.x[19] = data;
    v.x[22] = u64::from(EXC_PORT);
    s.th[0] = Th {
        regs: m,
        run: Run::Ready,
    };
    s.th[1] = Th {
        regs: v,
        run: Run::Ready,
    };
    if s.proc.add_thread(0) != Some(1) {
        fail(format_args!("add_thread"));
    }
    schedule();
    let s = st();
    out!(
        "K03Q EXIT signal={} server_blocked_in_receive={}",
        s.exiting.unwrap_or(0),
        matches!(s.th[1].run, Run::Recv(..))
    );
    kr("destroy", s.vm.map_destroy(env!(s), s.map));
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
        addr_of_mut!((*p).map).write(MapId(0));
        addr_of_mut!((*p).proc).write(Proc::new(PID, SALT));
        addr_of_mut!((*p).th).write(
            [Th {
                regs: Regs::default(),
                run: Run::Dead,
            }; 2],
        );
        addr_of_mut!((*p).ports).write(core::array::from_fn(|_| ExcPorts::default()));
        addr_of_mut!((*p).queued).write(None);
        addr_of_mut!((*p).raise).write(None);
        addr_of_mut!((*p).clock).write(0);
        addr_of_mut!((*p).exiting).write(None);
        addr_of_mut!((*p).exc).write(None);
    }
    let s = st();
    let base = (s.frames.live_frames(), s.tables.live_frames());
    s.map = kr("map_create", s.vm.map_create(env!(s), ASID, LO, HI));
    out!("K03Q BEGIN page={}", PAGE);
    scenario();
    let s = st();
    out!(
        "K03Q TEARDOWN frames={} tables={} objects={}",
        s.frames.live_frames() - base.0,
        s.tables.live_frames() - base.1,
        s.vm.live_objects()
    );
    out!("K03Q END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}
