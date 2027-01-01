//! K07 probe: the IOKit registry and a user client, reached from EL0 with the MMU on.
//!
//! Boot follows integration/raw (B06) as K02's probe does: A01 plan, B01 kernel map,
//! A07 vectors, `tirol-machvm` for the task's user map. The task runs a two-instruction
//! EL0 stub (`svc #0x80; svc #0`) for each Mach trap: `host_self_trap` (-29),
//! `mach_msg_trap` (-31) and `mach_port_deallocate` (-18). Messages to IOKit names go
//! to `tirol_iokit::Server` through a shim here (F04 has no kernel-object dispatch yet);
//! the request and reply live in the task's memory and are copied in and out by
//! `Vm::copy_in/copy_out`. The request bytes are written into the task by this harness,
//! standing in for IOKitLib (there is no user runtime yet).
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
use tirol_iokit::client::{self, dict, Reply};
use tirol_iokit::server::REPLY_MAX;
use tirol_iokit::wire::*;
use tirol_iokit::Server;
use tirol_mach::{Ipc, TaskId};
use tirol_machvm::abi::*;
use tirol_machvm::{Access, Env, Fail, Fault as VmFault, MapId, Vm};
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

const USER_FRAMES: usize = 64;
const TABLE_FRAMES: usize = 64;
/// The VM's own ASID in the frame allocator (object pages are owned by the VM, not a task).
const OWNER: Asid = 200;
const LO: u64 = 0x1_0000_0000;
const HI: u64 = 0x7FFF_FE00_0000;

/// The EL0 program: one Mach trap (x16 = -n), then back to the kernel.
const CODE_WORDS: [u32; 2] = [
    0xD400_1001, // svc #0x80
    0xD400_0001, // svc #0
];
/// The probe's launch number in `T0` records.
const LAUNCH: u32 = 1;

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
    early_puts("K07Q FAIL ");
    early_puts(code);
    early_puts("\n");
    halt()
}

fn halt() -> ! {
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off and does not return.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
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
    out!("K07Q FAIL {what}");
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

// ---------------------------------------------------------------- state and traps

const MACH_MSG_TRAP: u64 = (-31i64) as u64;
const HOST_SELF: u64 = HOST_SELF_TRAP as u64;
const PORT_DEALLOCATE: u64 = (-18i64) as u64;
const MSG_MAX: usize = 512;
/// `MACH_SEND_MSG | MACH_RCV_MSG`.
const SEND_RCV: u64 = 3;

struct State {
    cell: RefCell<Mach>,
    frames: FrameAllocator<USER_FRAMES>,
    tables: FrameAllocator<TABLE_FRAMES>,
    vm: Vm,
    ipc: Ipc,
    iokit: Server,
    /// The running task while at EL0: F04 id, map, own task-port name.
    cur: Option<(TaskId, MapId, u32)>,
    last: [u64; 31],
    /// `T0 UNSUPPORTED` records emitted so far.
    unsupported: u32,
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

/// What the IOKit server sees of the calling task.
struct TaskEnv<'a> {
    s: &'a mut Vm,
    cell: &'a RefCell<Mach>,
    frames: &'a mut FrameAllocator<USER_FRAMES>,
    tables: &'a mut FrameAllocator<TABLE_FRAMES>,
    map: MapId,
    task_port: u32,
}

impl tirol_iokit::Env for TaskEnv<'_> {
    fn is_own_task_port(&self, name: u32) -> bool {
        name == self.task_port
    }
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool {
        let env = Env {
            mmu: self.cell,
            frames: &mut *self.frames,
            tables: &mut *self.tables,
        };
        self.s.copy_out(env, self.map, addr, data).is_ok()
    }
}

fn unsupported(what: &str) {
    st().unsupported += 1;
    out!("T0 UNSUPPORTED {LAUNCH} {what}");
}

/// `mach_msg_trap` for messages to IOKit names: send, serve, receive the reply.
fn mach_msg(task: TaskId, map: MapId, task_port: u32, a: &[u64; 8]) -> u64 {
    let s = st();
    let (msg_va, option, send_size, rcv_size, rcv_name) = (a[0], a[1], a[2], a[3], a[4] as u32);
    let n = send_size as usize;
    if n > MSG_MAX || n < HEADER_SIZE {
        return u64::from(if n < HEADER_SIZE {
            MACH_SEND_MSG_TOO_SMALL
        } else {
            0x1000_000e // MACH_SEND_TOO_LARGE
        });
    }
    let mut msg = [0u8; MSG_MAX];
    if s.vm.copy_in(env!(s), map, msg_va, &mut msg[..n]).is_err() {
        return 0x1000_000c; // MACH_SEND_INVALID_MEMORY
    }
    let dest = u32::from_le_bytes([msg[8], msg[9], msg[10], msg[11]]);
    if !Server::is_ours(dest) {
        fail(format_args!("mach_msg to non-IOKit name {dest:#x}"));
    }
    if option != SEND_RCV {
        unsupported("iokit_send_only");
        return u64::from(MACH_SEND_INVALID_REPLY);
    }
    let mut out = [0u8; REPLY_MAX];
    let mut tenv = TaskEnv {
        s: &mut s.vm,
        cell: &s.cell,
        frames: &mut s.frames,
        tables: &mut s.tables,
        map,
        task_port,
    };
    let h = match s.iokit.handle(task.0, &msg[..n], &mut tenv, &mut out) {
        Ok(h) => h,
        Err(e) => return u64::from(e.code()),
    };
    if let Some(w) = h.what {
        unsupported(w.as_str());
    }
    if h.len == 0 {
        return 0;
    }
    let total = h.len + TRAILER_SIZE;
    let reply_port = u32::from_le_bytes([msg[12], msg[13], msg[14], msg[15]]);
    if rcv_name != reply_port || (rcv_size as usize) < total {
        s.iokit.discard(task.0, &out[..h.len]);
        return u64::from(MACH_RCV_TOO_LARGE);
    }
    if s.vm.copy_out(env!(s), map, msg_va, &out[..total]).is_err() {
        s.iokit.discard(task.0, &out[..h.len]);
        return 0x1000_4008; // MACH_RCV_INVALID_DATA
    }
    0
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    let s = st();
    match imm {
        0 => {
            s.last = frame.x;
            Outcome::Exit(0)
        }
        0x80 => {
            let Some((task, map, port)) = s.cur else {
                return Outcome::KernelPanic;
            };
            let mut a = [0u64; 8];
            a.copy_from_slice(&frame.x[..8]);
            frame.x[0] = match frame.x[16] {
                HOST_SELF => u64::from(s.iokit.host_self(task.0)),
                MACH_MSG_TRAP => mach_msg(task, map, port, &a),
                PORT_DEALLOCATE if a[0] as u32 == port && Server::is_ours(a[1] as u32) => {
                    s.iokit.deallocate(task.0, a[1] as u32) as u64
                }
                x => fail(format_args!("trap x16={x:#x}")),
            };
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
    let Some((_, map, _)) = s.cur else {
        return Outcome::KernelPanic;
    };
    match s.vm.fault(env!(s), map, info.far_el1, access) {
        Ok(VmFault::Resolved) => Outcome::Resume,
        other => fail(format_args!("EL0 fault at {:#x}: {other:?}", info.far_el1)),
    }
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "K07Q FAIL trap {reason:?} esr={:#x} far={:#x} elr={:#x}",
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

struct Task {
    id: TaskId,
    map: MapId,
    asid: Asid,
    code: u64,
    /// `mach_task_self()`.
    name: u32,
    /// `mig_get_reply_port()`: a receive right in the task.
    reply: u32,
    /// One page for request and reply.
    msg: u64,
    /// One page for property copyout.
    buf: u64,
}

fn kr<T>(what: &str, r: core::result::Result<T, Fail>) -> T {
    r.unwrap_or_else(|f| fail(format_args!("{what} {f:?}")))
}

/// Run one Mach trap at EL0 and return x0.
fn trap(t: &Task, n: i64, args: &[u64]) -> u64 {
    let mut frame = TrapFrame {
        x: [0; 31],
        sp_el0: 0,
        elr_el1: t.code,
        spsr_el1: 0,
    };
    frame.x[..args.len()].copy_from_slice(args);
    frame.x[16] = n as u64;
    {
        let s = st();
        s.cur = Some((t.id, t.map, t.name));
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
    match outcome {
        Outcome::Exit(0) => s.last[0],
        o => fail(format_args!("trap outcome {o:?}")),
    }
}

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
    let reply = s
        .ipc
        .alloc_receive(id)
        .unwrap_or_else(|| fail(format_args!("alloc_receive")));
    let map = kr("map_create", s.vm.map_create(env!(s), asid, LO, HI));
    let code = kr(
        "allocate code",
        s.vm.allocate(env!(s), map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    let mut bytes = [0u8; 8];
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
    let msg = kr(
        "allocate msg",
        s.vm.allocate(env!(s), map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    let buf = kr(
        "allocate buf",
        s.vm.allocate(env!(s), map, 0, PAGE, VM_FLAGS_ANYWHERE),
    );
    Task {
        id,
        map,
        asid,
        code,
        name,
        reply,
        msg,
        buf,
    }
}

// ---------------------------------------------------------------- the client side

/// One IOKit RPC: write the request into the task, `mach_msg` it from EL0 with
/// SEND|RCV on the task's reply port, read the reply back. Returns the trap result and
/// the reply bytes.
fn rpc(t: &Task, build: impl FnOnce(&mut [u8]) -> usize) -> (u64, [u8; REPLY_MAX]) {
    rpc_sized(t, REPLY_MAX as u64, build)
}

fn rpc_sized(
    t: &Task,
    rcv_size: u64,
    build: impl FnOnce(&mut [u8]) -> usize,
) -> (u64, [u8; REPLY_MAX]) {
    let mut m = [0u8; MSG_MAX];
    let n = build(&mut m);
    let s = st();
    kr(
        "write request",
        s.vm.copy_out(env!(s), t.map, t.msg, &m[..n]),
    );
    let x0 = trap(
        t,
        -31,
        &[
            t.msg,
            SEND_RCV,
            n as u64,
            rcv_size,
            u64::from(t.reply),
            0,
            0,
        ],
    );
    let mut r = [0u8; REPLY_MAX];
    let s = st();
    kr("read reply", s.vm.copy_in(env!(s), t.map, t.msg, &mut r));
    (x0, r)
}

fn port_of(what: &str, x0: u64, r: &[u8]) -> u32 {
    let rep = Reply { b: r };
    match (x0, rep.port()) {
        (0, Some((n, _))) if n != 0 => n,
        _ => fail(format_args!("{what}: kr={x0:#x} ret={:?}", rep.ret())),
    }
}

fn ret_of(x0: u64, r: &[u8]) -> u32 {
    if x0 != 0 {
        return x0 as u32;
    }
    Reply { b: r }.ret().unwrap_or(0) as u32
}

fn text(r: &[u8]) -> &str {
    let rep = Reply { b: r };
    rep.cstr(Reply::BODY)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("?")
}

fn simple(t: &Task, obj: u32, id: i32) -> (u64, [u8; REPLY_MAX]) {
    rpc(t, |b| client::simple(b, obj, t.reply, id))
}

fn next(t: &Task, it: u32) -> Option<u32> {
    let (x0, r) = simple(t, it, IO_ITERATOR_NEXT);
    let rep = Reply { b: &r };
    match rep.port() {
        Some((n, _)) if x0 == 0 => Some(n),
        _ if x0 == 0 && rep.ret() == Some(KIO_RETURN_NO_DEVICE) => None,
        _ => fail(format_args!("iterator_next kr={x0:#x} ret={:?}", rep.ret())),
    }
}

fn dealloc(t: &Task, name: u32) {
    let kr = trap(t, -18, &[u64::from(t.name), u64::from(name)]);
    if kr != 0 {
        fail(format_args!("deallocate {name:#x} kr={kr}"));
    }
}

/// `IORegistryEntryCreateCFProperty` over `get_property_bin_buf`, into the task's
/// buffer; the serialized value is read back from task memory.
fn cf_property<'a>(t: &Task, e: u32, key: &[u8], out: &'a mut [u8; 128]) -> (u32, &'a [u8]) {
    let (x0, r) = rpc(t, |b| {
        client::property_bin_buf(b, e, t.reply, b"", key, 0, t.buf, 4096)
    });
    let rep = Reply { b: &r };
    if x0 != 0 || !rep.complex() {
        return (ret_of(x0, &r), &[]);
    }
    let at = rep.after_desc(OOL_DESC_SIZE);
    let len = (rep.u64_at(at).unwrap_or(0) as usize).min(out.len());
    let s = st();
    kr(
        "read property",
        s.vm.copy_in(env!(s), t.map, t.buf, &mut out[..len]),
    );
    (0, &out[..len])
}

fn describe(v: &[u8]) -> (&'static str, &[u8]) {
    let Ok(mut r) = tirol_iokit::osser::Reader::new(v) else {
        return ("bad", &[]);
    };
    match r.item() {
        Ok(it) if it.end && r.at_end() => match it.ty {
            OSS_DATA => ("OSData", it.bytes),
            OSS_STRING => ("OSString", it.bytes),
            OSS_NUMBER => ("OSNumber", it.bytes),
            OSS_BOOLEAN => ("OSBoolean", &[]),
            _ => ("other", &[]),
        },
        _ => ("bad", &[]),
    }
}

struct Printable<'a>(&'a [u8]);

impl fmt::Display for Printable<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &b in self.0 {
            if (0x21..0x7f).contains(&b) && b != b'\\' {
                f.write_char(b as char)?;
            } else {
                write!(f, "\\x{b:02x}")?;
            }
        }
        Ok(())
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
        addr_of_mut!((*p).iokit).write(Server::new());
        addr_of_mut!((*p).unsupported).write(0);
    }
    let base = {
        let s = st();
        (s.frames.live_frames(), s.tables.live_frames())
    };
    out!("K07Q BEGIN page={}", PAGE);
    scenario();
    let s = st();
    let left = (
        s.frames.live_frames() - base.0,
        s.tables.live_frames() - base.1,
    );
    out!(
        "K07Q TEARDOWN frames={} tables={} objects={} exec_frames={} iokit_objects={}",
        left.0,
        left.1,
        s.vm.live_objects(),
        s.cell.borrow().exec_frames(),
        s.iokit.live_total()
    );
    out!("K07Q END");
    // PSCI SYSTEM_OFF through the HVC conduit QEMU virt offers at EL1.
    // SAFETY: SMCCC call; QEMU powers the machine off.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) }
    halt()
}

// ---------------------------------------------------------------- scenario

fn check(cond: bool, what: fmt::Arguments<'_>) {
    if !cond {
        fail(what);
    }
}

fn name_of(t: &Task, obj: u32, id: i32) -> ([u8; REPLY_MAX], u64) {
    let (x0, r) = simple(t, obj, id);
    check(
        x0 == 0 && Reply { b: &r }.ret() == Some(0),
        format_args!("name {id} kr={x0:#x}"),
    );
    (r, x0)
}

fn find(t: &Task, main: u32, name: &[u8]) -> u32 {
    let mut d = [0u8; 64];
    let n = dict::name(&mut d, name);
    let (x0, r) = rpc(t, |b| {
        client::matching(
            b,
            main,
            t.reply,
            IO_SERVICE_GET_MATCHING_SERVICE_BIN,
            &d[..n],
        )
    });
    port_of("find", x0, &r)
}

fn open(t: &Task, svc: u32, ty: u32) -> (u32, u32) {
    let (x0, r) = rpc(t, |b| client::open_extended(b, svc, t.reply, t.name, ty, 0));
    let rep = Reply { b: &r };
    check(x0 == 0 && rep.complex(), format_args!("open kr={x0:#x}"));
    let (name, _) = rep.port().unwrap_or((0, 0));
    (name, rep.word(rep.after_desc(PORT_DESC_SIZE)).unwrap_or(!0))
}

fn method(t: &Task, c: u32, sel: u32, out: &mut [u64; 16]) -> (u32, usize) {
    let (x0, r) = rpc(t, |b| {
        client::connect_method(b, c, t.reply, sel, &[], &[], 0, 16, 0)
    });
    let rep = Reply { b: &r };
    let ret = ret_of(x0, &r);
    if ret != 0 {
        return (ret, 0);
    }
    let n = (rep.word(Reply::BODY + 4).unwrap_or(0) as usize).min(16);
    for (i, v) in out.iter_mut().enumerate().take(n) {
        *v = rep.u64_at(Reply::BODY + 8 + 8 * i).unwrap_or(0);
    }
    (0, n)
}

fn scenario() {
    let t = new_task(1);

    // The probe: IOServiceGetMatchingServices(kIOMainPortDefault,
    // IOServiceMatching("IOPlatformExpertDevice")), then model and serial.
    let host = trap(&t, HOST_SELF_TRAP, &[]) as u32;
    let (x0, r) = simple(&t, host, HOST_GET_IO_MAIN);
    let main = port_of("host_get_io_main", x0, &r);
    out!("K07Q HOST host={host:#x} main={main:#x}");
    let mut d = [0u8; 64];
    let n = dict::class(&mut d, b"IOPlatformExpertDevice");
    let (x0, r) = rpc(&t, |b| {
        client::matching(
            b,
            main,
            t.reply,
            IO_SERVICE_GET_MATCHING_SERVICES_BIN,
            &d[..n],
        )
    });
    let it = port_of("matching", x0, &r);
    let mut found = [0u32; 4];
    let mut count = 0;
    while let Some(e) = next(&t, it) {
        if count < found.len() {
            found[count] = e;
        }
        count += 1;
    }
    out!("K07Q MATCH IOPlatformExpertDevice count={count}");
    check(count == 1, format_args!("match count {count}"));
    let pe = found[0];
    let (r, _) = name_of(&t, pe, IO_OBJECT_GET_CLASS);
    let (r2, _) = name_of(&t, pe, IO_REGISTRY_ENTRY_GET_NAME);
    let (x0, r3) = simple(&t, pe, IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID);
    let id = if x0 == 0 {
        Reply { b: &r3 }.u64_at(Reply::BODY).unwrap_or(0)
    } else {
        0
    };
    out!(
        "K07Q ENTRY class={} name={} id={id:#x}",
        text(&r),
        text(&r2)
    );
    for key in [&b"model"[..], b"IOPlatformSerialNumber", b"IOPlatformUUID"] {
        let mut buf = [0u8; 128];
        let (ret, v) = cf_property(&t, pe, key, &mut buf);
        check(ret == 0, format_args!("property ret={ret:#x}"));
        let (ty, bytes) = describe(v);
        out!(
            "K07Q PROP {} type={ty} text={}",
            Printable(key),
            Printable(bytes)
        );
    }

    // The tree under the platform expert.
    let (x0, r) = rpc(&t, |b| {
        client::with_name(
            b,
            pe,
            t.reply,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IOService",
        )
    });
    let kids = port_of("child iterator", x0, &r);
    let mut line = Line::new();
    while let Some(e) = next(&t, kids) {
        let (r, _) = name_of(&t, e, IO_REGISTRY_ENTRY_GET_NAME);
        line.push(text(&r));
        dealloc(&t, e);
    }
    out!("K07Q TREE tirol-virt children={}", line.as_str());
    let positive = st().unsupported;
    out!("K07Q POSITIVE unsupported={positive}");
    check(positive == 0, format_args!("probe hit unsupported"));

    // The display user client.
    let disp = find(&t, main, b"display0");
    let (c, res) = open(&t, disp, 0);
    let (r, _) = name_of(&t, c, IO_OBJECT_GET_CLASS);
    out!("K07Q OPEN display0 result={res:#x} class={}", text(&r));
    let mut v = [0u64; 16];
    let (ret, n) = method(&t, c, 0, &mut v);
    out!(
        "K07Q METHOD sel=0 ret={ret:#x} scalars={},{},{},{:#x}",
        v[0],
        v[1],
        v[2],
        v[3]
    );
    check(
        ret == 0 && n == 4,
        format_args!("get_mode ret={ret:#x} n={n}"),
    );

    // Negative: an unimplemented selector.
    let before = st().unsupported;
    let (ret, _) = method(&t, c, 7, &mut v);
    out!("K07Q NEGATIVE method sel=7 ret={ret:#x}");
    check(
        ret == KIO_RETURN_UNSUPPORTED as u32 && st().unsupported == before + 1,
        format_args!("sel 7"),
    );
    // Negative: a device with no user client.
    let gpu = find(&t, main, b"gpu0");
    let (g, res) = open(&t, gpu, 0);
    out!("K07Q NEGATIVE open gpu0 result={res:#x} connection={g:#x}");
    check(
        res == KIO_RETURN_UNSUPPORTED as u32 && g == 0,
        format_args!("gpu open"),
    );
    // Negative: a receive buffer too small for the reply is refused, reply destroyed.
    let (x0, _) = rpc_sized(&t, 40, |b| {
        client::with_name(
            b,
            pe,
            t.reply,
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR,
            b"IOService",
        )
    });
    let live = st().iokit.live(t.id.0);
    out!("K07Q NEGATIVE rcv_too_large kr={x0:#x} live={live}");

    // Close, then the connection is not open.
    let (x0, r) = simple(&t, c, IO_SERVICE_CLOSE);
    let closed = ret_of(x0, &r);
    let (after, _) = method(&t, c, 0, &mut v);
    out!("K07Q CLOSE ret={closed:#x} after={after:#x}");
    check(
        closed == 0 && after == KIO_RETURN_NOT_OPEN as u32,
        format_args!("close"),
    );

    for n in [c, gpu, disp, kids, pe, it, main, host] {
        dealloc(&t, n);
    }
    let s = st();
    let left = s.iokit.live(t.id.0);
    out!("K07Q RELEASED iokit_names={left}");
    check(
        left == 0 && live == 8,
        format_args!("left={left} live={live}"),
    );
    s.iokit.destroy_task(t.id.0);
    s.ipc.deallocate(t.id, t.reply);
    s.ipc.destroy_task(t.id);
    kr("destroy", s.vm.map_destroy(env!(s), t.map));
}

/// Comma-joined short names.
struct Line {
    b: [u8; 96],
    n: usize,
}

impl Line {
    fn new() -> Self {
        Line { b: [0; 96], n: 0 }
    }
    fn push(&mut self, s: &str) {
        if self.n > 0 && self.n < self.b.len() {
            self.b[self.n] = b',';
            self.n += 1;
        }
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
    }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("?")
    }
}
