//! L09 guest kernel: runs the Blocks runtime guest image at EL0 on K02's Mach VM (copied from L07).
//!
//! Boot is K02's probe (kernel/machvm/qemu), unchanged: A01 plan, B01 kernel map, A07
//! vectors, `tirol-machvm` for user maps. Each launch gets a fresh task and map, the image
//! (text R+X, data R+W) at its link address and a lazily filled stack. EL0 aborts go to
//! `Vm::fault`; `svc #0x80` serves the Darwin traps the image uses (kernelrpc VM traps,
//! task_self, exit, write, getpid, kill). `brk #0x4c09` is a Blocks runtime entry point Tirol
//! does not implement; it is reported as `T0 UNSUPPORTED` by its list name.
//! Output is the T0 protocol (docs/contracts.md); writes are hex in `T0 DATA`.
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
use tirol_mmu::table;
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

/// Resident user frames: K02 caps one Vm at MAX_PAGES (128); room for that plus slack.
const USER_FRAMES: usize = 160;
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

// ---------------------------------------------------------------- VM state and traps

struct Task {
    id: TaskId,
    map: MapId,
    asid: Asid,
    /// The task's own task-port name (what `mach_task_self()` returns).
    name: u32,
}

/// How a launch ended, as the trap callbacks saw it.
#[derive(Clone, Copy, Debug)]
enum End {
    Exit(i32),
    Signal(u32),
    Unsupported,
    Fault(&'static str),
}

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    ipc: Ipc,
    /// The running launch while at EL0: number, task, map, task-port name.
    cur: Option<(u32, TaskId, MapId, u32)>,
    end: Option<End>,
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

include!(concat!(::core::env!("OUT_DIR"), "/image.rs"));

/// Darwin BSD numbers the image uses; anything else is `bsd_<n>` unsupported.
const SYS_EXIT: u64 = 1;
const SYS_WRITE: u64 = 4;
const SYS_GETPID: u64 = 20;
const SYS_KILL: u64 = 37;
const TASK_SELF_TRAP: i64 = -28;
const SIGABRT: u64 = 6;
/// Carry flag in SPSR: the Darwin syscall error convention.
const PSR_C: u64 = 1 << 29;
const EBADF: u64 = 9;
const EINVAL: u64 = 22;
const ESRCH: u64 = 3;
/// `brk` immediate the Blocks runtime's unimplemented entry points use (x16 = list id).
const BRK_UNSUPPORTED: u16 = 0x4c09;
const STACK_SIZE: u64 = 4 * PAGE;
/// The pid launch n sees (no process table in this probe).
fn pid_of(n: u32) -> u64 {
    100 + u64::from(n)
}

fn bad(frame: &mut TrapFrame, errno: u64) -> Outcome {
    frame.x[0] = errno;
    frame.spsr_el1 |= PSR_C;
    Outcome::Resume
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let s = st();
    let Some((n, task, map, name)) = s.cur else {
        return Outcome::KernelPanic;
    };
    if imm != 0x80 {
        out!("T0 UNSUPPORTED {n} svc_{imm:x}");
        s.end = Some(End::Unsupported);
        return Outcome::Exit(0);
    }
    frame.spsr_el1 &= !PSR_C;
    let x16 = frame.x[16];
    if (x16 as i64) < 0 {
        if x16 as i64 == TASK_SELF_TRAP {
            frame.x[0] = u64::from(name);
            return Outcome::Resume;
        }
        let mut a = [0u64; 8];
        a.copy_from_slice(&frame.x[..8]);
        return match trap::kernelrpc(&mut s.vm, env!(s), &s.ipc, task, map, x16, &a) {
            Some(Ok(kr)) => {
                frame.x[0] = u64::from(kr);
                Outcome::Resume
            }
            Some(Err(Fail::Unsupported(what))) => {
                out!("T0 UNSUPPORTED {n} {what}");
                s.end = Some(End::Unsupported);
                Outcome::Exit(0)
            }
            Some(Err(f)) => {
                frame.x[0] = u64::from(f.kr());
                Outcome::Resume
            }
            None => {
                out!(
                    "T0 UNSUPPORTED {n} mach_trap_{}",
                    (x16 as i64).unsigned_abs()
                );
                s.end = Some(End::Unsupported);
                Outcome::Exit(0)
            }
        };
    }
    match x16 {
        SYS_EXIT => {
            s.end = Some(End::Exit(frame.x[0] as i32));
            Outcome::Exit(0)
        }
        SYS_WRITE => {
            let (fd, mut va, mut len) = (frame.x[0], frame.x[1], frame.x[2]);
            if fd != 1 && fd != 2 {
                return bad(frame, EBADF);
            }
            let total = len;
            let mut buf = [0u8; 64];
            while len > 0 {
                let k = len.min(buf.len() as u64) as usize;
                if s.vm.copy_in(env!(s), map, va, &mut buf[..k]).is_err() {
                    return bad(frame, 14); // EFAULT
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
            frame.x[0] = total;
            Outcome::Resume
        }
        SYS_GETPID => {
            frame.x[0] = pid_of(n);
            Outcome::Resume
        }
        SYS_KILL => {
            if frame.x[0] != pid_of(n) {
                return bad(frame, ESRCH);
            }
            if frame.x[1] != SIGABRT {
                out!("T0 UNSUPPORTED {n} kill_signal_{}", frame.x[1]);
                s.end = Some(End::Unsupported);
                return Outcome::Exit(0);
            }
            // Default SIGABRT disposition: the process ends with the signal.
            s.end = Some(End::Signal(SIGABRT as u32));
            Outcome::Exit(0)
        }
        _ => {
            out!("T0 UNSUPPORTED {n} bsd_{x16}");
            bad(frame, EINVAL)
        }
    }
}

fn user_fault(frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    let s = st();
    let Some((n, _, map, _)) = s.cur else {
        return Outcome::KernelPanic;
    };
    let access = match fault {
        Fault::Data { write: true, .. } => Access::Write,
        Fault::Data { .. } => Access::Read,
        Fault::Instruction { .. } => Access::Exec,
        Fault::Breakpoint(BRK_UNSUPPORTED) => {
            let id = frame.x[16];
            let what = UNSUPPORTED
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, w)| *w)
                .unwrap_or("blocks_unknown_stub");
            out!("T0 UNSUPPORTED {n} {what}");
            s.end = Some(End::Unsupported);
            return Outcome::Fault(fault);
        }
        Fault::Breakpoint(_) => {
            s.end = Some(End::Fault("BREAKPOINT"));
            return Outcome::Fault(fault);
        }
        _ => {
            s.end = Some(End::Fault("EXCEPTION"));
            return Outcome::Fault(fault);
        }
    };
    match s.vm.fault(env!(s), map, info.far_el1, access) {
        Ok(VmFault::Resolved) => Outcome::Resume,
        Ok(VmFault::Exception { .. }) => {
            s.end = Some(End::Fault("BAD_ACCESS"));
            Outcome::Fault(fault)
        }
        Err(Fail::Unsupported(what)) => {
            out!("T0 UNSUPPORTED {n} {what}");
            s.end = Some(End::Unsupported);
            Outcome::Fault(fault)
        }
        Err(f) => fail(format_args!("vm fault {f:?} far={:#x}", info.far_el1)),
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

fn kr<T>(what: &str, r: core::result::Result<T, Fail>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}

/// A fresh task: IPC space, machvm map, the image at its link address and a stack.
/// Returns the task and the initial stack pointer.
fn load(asid: Asid) -> (Task, u64) {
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
    let len = (IMAGE_MEM + PAGE - 1) & !(PAGE - 1);
    let at = kr(
        "allocate image",
        s.vm.allocate(env!(s), map, IMAGE_BASE, len, VM_FLAGS_FIXED),
    );
    if at != IMAGE_BASE {
        fail(format_args!("image at {at:#x}"));
    }
    kr("copy image", s.vm.copy_out(env!(s), map, IMAGE_BASE, IMAGE));
    kr(
        "protect text",
        s.vm.protect(
            env!(s),
            map,
            IMAGE_BASE,
            IMAGE_DATA_OFF,
            false,
            VM_PROT_READ | VM_PROT_EXECUTE,
        ),
    );
    let stack = kr(
        "allocate stack",
        s.vm.allocate(env!(s), map, 0, STACK_SIZE, VM_FLAGS_ANYWHERE),
    );
    (
        Task {
            id,
            map,
            asid,
            name,
        },
        stack + STACK_SIZE,
    )
}

/// Run launch `n` (the image's test selector) to its end and tear the task down.
fn launch(n: u32) {
    out!("T0 START {n}");
    let (t, sp) = load(n as Asid);
    let mut frame = TrapFrame {
        x: [0; 31],
        sp_el0: sp,
        elr_el1: IMAGE_ENTRY,
        spsr_el1: 0,
    };
    frame.x[0] = u64::from(n);
    {
        let s = st();
        s.cur = Some((n, t.id, t.map, t.name));
        s.end = None;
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
    match (outcome, s.end) {
        (Outcome::Exit(0), Some(End::Exit(code))) => out!("T0 EXIT {n} {code}"),
        (Outcome::Exit(0), Some(End::Signal(sig))) => out!("T0 SIGNAL {n} {sig}"),
        (Outcome::Exit(0), Some(End::Unsupported)) => {}
        (Outcome::Fault(_), Some(End::Unsupported)) => out!("T0 FAULT {n} BREAKPOINT"),
        (Outcome::Fault(_), Some(End::Fault(k))) => out!("T0 FAULT {n} {k}"),
        (Outcome::Unsupported(u), _) => out!("T0 UNSUPPORTED {n} {}", unsup_name(u)),
        (o, e) => fail(format_args!("launch {n} outcome {o:?} end {e:?}")),
    }
    kr("map_destroy", s.vm.map_destroy(env!(s), t.map));
    s.ipc.destroy_task(t.id);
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
        addr_of_mut!((*p).ipc).write(Ipc::default());
        addr_of_mut!((*p).cur).write(None);
        addr_of_mut!((*p).end).write(None);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    out!("T0 BOOT {}", PAGE.trailing_zeros());
    for n in 1..=LAUNCHES {
        launch(n);
    }
    let s = st();
    out!(
        "T0 CLEAN {} {} objects={} exec_frames={}",
        s.frames.live_frames() as i64 - base.0 as i64,
        s.tables.live_frames() as i64 - base.1 as i64,
        s.vm.live_objects(),
        s.cell.borrow().exec_frames()
    );
    out!("T0 END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}
