//! Boots with the MMU off at PA, builds the kernel map from A01's BootInfo,
//! switches to the TTBR1 linear map and probes EL0 and EL1 permissions.
//!
//! Before the MMU is on: no formatting, no trait objects, no statics holding
//! pointers (the image is linked high, so absolute addresses are not yet
//! valid); only PC-relative addressing. See README.
use core::arch::{asm, global_asm};
use core::cell::RefCell;
use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use tirol_boot::{
    parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP, INPUT_BASE,
    INPUT_LEN, RAM_BASE, UART_BASE,
};
use tirol_memory::{
    AddressSpace, Asid, Error, FrameAllocator, FrameSource, Granule, Layout, Perm, Result,
};
use tirol_mmu::desc::{self, Prot, KOFF, PAGE};
use tirol_mmu::kmap::{self, Sections};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{alias, esr, par, Arch, Machine, Memory, Mmu};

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
    fn enter_user(run: *mut Run);
}

// ---------------------------------------------------------------- memory

/// Physical memory seen through a fixed offset: 0 with the MMU off, KOFF after.
struct Lin(u64);

impl Memory for Lin {
    fn load(&self, pa: u64) -> u64 {
        // SAFETY: callers pass table slots inside frames they own; the offset
        // is the current linear view of RAM (identity before the MMU is on).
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

// ---------------------------------------------------------------- arch

const VA_FIELD: u64 = (1 << 44) - 1;

struct Cpu;

impl Arch for Cpu {
    fn tlbi_va(&mut self, asid: Asid, va: u64) {
        let arg = (u64::from(asid) << 48) | ((va >> 12) & VA_FIELD);
        // SAFETY: TLB maintenance has no memory effects visible to Rust.
        unsafe { asm!("dsb ishst", "tlbi vae1is, {}", in(reg) arg, options(nostack)) }
    }
    fn tlbi_kva(&mut self, va: u64) {
        let arg = (va >> 12) & VA_FIELD;
        // SAFETY: as above; all ASIDs, one global kernel page.
        unsafe { asm!("dsb ishst", "tlbi vaae1is, {}", in(reg) arg, options(nostack)) }
    }
    fn tlbi_asid(&mut self, asid: Asid) {
        let arg = u64::from(asid) << 48;
        // SAFETY: as above.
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
        // SAFETY: EL1 keeps running from TTBR1; only EL0 translations change.
        unsafe { asm!("dsb ish", "msr ttbr0_el1, {}", "isb", in(reg) v, options(nostack)) }
    }
}

// ---------------------------------------------------------------- handoff

const POOL_TABLES: usize = 32;

#[repr(C, align(16384))]
struct Pool([[u64; 2048]; POOL_TABLES]);

static mut POOL: Pool = Pool([[0; 2048]; POOL_TABLES]);

/// State passed from the MMU-off phase to kmain (plain values, no pointers).
#[derive(Clone, Copy)]
struct Handoff {
    boot_root: u64,
    empty: u64,
    boot_pages: usize,
    pool_next: u64,
    pool_end: u64,
    tcr: u64,
    sctlr: u64,
}

static mut HANDOFF: core::mem::MaybeUninit<Handoff> = core::mem::MaybeUninit::uninit();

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

/// Raw console for the MMU-off phase: physical PL011, bytes only.
fn early_puts(s: &str) {
    for b in s.bytes() {
        // SAFETY: A01 profile: PL011 data register at UART_BASE (MMU off).
        unsafe { write_volatile(UART_BASE as *mut u32, u32::from(b)) }
    }
}

fn fail(code: &str) -> ! {
    let _ = writeln!(Console, "TIROL FAIL {code}");
    halt()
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

/// Physical section spans from linker symbols. `off` is the distance between
/// the current view of a symbol and its physical address (0 with the MMU off,
/// KOFF after).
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

/// MMU-off phase. Only integer work on linker symbols and the table code: no
/// DTB parsing, formatting or data holding absolute pointers, because the
/// image is linked at PA + KOFF and absolute addresses are not valid yet.
/// Maps just enough to reach kmain: the image (text RX, rodata R, data and
/// stack RW, guard unmapped), QEMU's DTB window R and the PL011; the boot page
/// is identity-mapped in TTBR0.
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
    let mut pages = 0;
    for (pa, prot) in regions {
        let r = kmap::Region { name: "", pa, prot };
        pages += kmap::map_region(&mut m, &mut bump, kroot, KOFF, &r)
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
    // M, C, SA, SA0, I, WXN on; A (alignment faults) off.
    sctlr |= 1 | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 12) | (1 << 19);
    sctlr &= !(1 << 1);
    let h = Handoff {
        boot_root: kroot,
        empty,
        boot_pages: pages,
        pool_next: bump.next,
        pool_end: bump.end,
        tcr,
        sctlr,
    };
    // SAFETY: single vCPU; kmain reads it only after this write completes.
    unsafe { addr_of_mut!(HANDOFF).write(core::mem::MaybeUninit::new(h)) };
    early_puts("MMU BOOTSTRAP\n");
    // SAFETY: the bootstrap tables map this image linearly in TTBR1 and its
    // boot page identically in TTBR0; mmu_on continues at the linked address.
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

#[panic_handler]
fn panic(p: &core::panic::PanicInfo<'_>) -> ! {
    let sctlr: u64;
    // SAFETY: EL1 system register read.
    unsafe { asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack)) }
    if sctlr & 1 == 0 {
        early_fail("PANIC");
    }
    out!("TIROL PANIC {}", p.message());
    halt()
}

#[no_mangle]
extern "C" fn kernel_fault(esr: u64, far: u64, elr: u64) -> ! {
    out!("TIROL FAIL KFAULT esr={esr:#x} far={far:#x} elr={elr:#x}");
    halt()
}

// ---------------------------------------------------------------- AT

#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    E1R,
    E1W,
    E0R,
    E0W,
}

fn at(kind: At, va: u64) -> u64 {
    let p: u64;
    // SAFETY: address translation instructions report through PAR_EL1 only.
    unsafe {
        match kind {
            At::E1R => asm!("at s1e1r, {}", in(reg) va, options(nostack)),
            At::E1W => asm!("at s1e1w, {}", in(reg) va, options(nostack)),
            At::E0R => asm!("at s1e0r, {}", in(reg) va, options(nostack)),
            At::E0W => asm!("at s1e0w, {}", in(reg) va, options(nostack)),
        }
        asm!("isb", "mrs {}, par_el1", out(reg) p, options(nostack));
    }
    p
}

/// "ok:<pa>" or "fault:<fsc>", for comparison with the software walk.
struct AtRes(u64);

impl fmt::Display for AtRes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if par::fault(self.0) {
            write!(f, "fault:{:#04x}", par::fst(self.0))
        } else {
            write!(f, "ok:{:#x}", par::pa(self.0))
        }
    }
}

// ---------------------------------------------------------------- checks

static mut FAILS: u32 = 0;

fn check(name: &str, ok: bool, detail: fmt::Arguments<'_>) {
    out!(
        "MMU CHECK {name} {} {detail}",
        if ok { "PASS" } else { "FAIL" }
    );
    if !ok {
        // SAFETY: single vCPU, no reentrancy.
        unsafe { *addr_of_mut!(FAILS) += 1 };
    }
}

/// Compare a software walk with the hardware translation for one VA.
fn cross(m: &Lin, root: u64, va: u64, el0: bool, write: bool) -> (bool, AtRes, Walk) {
    let w = table::walk(m, root, va);
    let kind = match (el0, write) {
        (false, false) => At::E1R,
        (false, true) => At::E1W,
        (true, false) => At::E0R,
        (true, true) => At::E0W,
    };
    let p = at(kind, va);
    let sw_ok = match w {
        Walk::Page { desc: d, .. } => {
            let a = desc::access(d);
            match (el0, write) {
                (false, false) => true,
                (false, true) => a.el1_w,
                (true, false) => a.el0_r,
                (true, true) => a.el0_w,
            }
        }
        _ => false,
    };
    let agree = match (w, par::fault(p)) {
        (Walk::Page { pa, .. }, false) => {
            sw_ok && par::pa(p) == pa & !(PAGE - 1) | (pa & (PAGE - 1) & !0xfff)
        }
        (Walk::Page { .. }, true) => !sw_ok && par::fst(p) & 0x3c == 0x0c,
        (Walk::Missing(l), true) => par::fst(p) == esr::translation(u64::from(l)),
        _ => false,
    };
    (agree, AtRes(p), w)
}

// ---------------------------------------------------------------- user probes

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Run {
    pc: u64,
    sp: u64,
    x0: u64,
    esr: u64,
    far: u64,
    elr: u64,
    x1: u64,
}

const TEXT: u64 = 0x1_0000_0000;
const DATA: u64 = TEXT + PAGE;
const GUARD: u64 = TEXT + 3 * PAGE;
const STACK: u64 = TEXT + 4 * PAGE;
const FAR_VA: u64 = 1 << 36;
const LAYOUT: Layout = Layout {
    lo: 1 << 32,
    hi: 1 << 40,
};

const LDR: u32 = 0xF940_0001; // ldr x1, [x0]
const STR: u32 = 0xF900_0001; // str x1, [x0]
const SVC: u32 = 0xD400_0001; // svc #0
const BLR: u32 = 0xD63F_0000; // blr x0
const fn movz_x1(imm: u16) -> u32 {
    0xD280_0001 | ((imm as u32) << 5)
}
const MAGIC: u16 = 0x5a;
const P_READ: u64 = 0x00; // x1 = [x0]
const P_WRITE: u64 = 0x08; // [x0] = MAGIC
const P_EXEC: u64 = 0x14; // branch to x0
const P_IMM: u64 = 0x1c; // x1 = immediate (rewritten for the icache check)

fn program(imm: u16) -> [u8; 36] {
    let words = [
        LDR,
        SVC,
        movz_x1(MAGIC),
        STR,
        SVC,
        BLR,
        SVC,
        movz_x1(imm),
        SVC,
    ];
    let mut b = [0u8; 36];
    for (i, w) in words.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    b
}

fn run(entry: u64, x0: u64) -> Run {
    let mut r = Run {
        pc: TEXT + entry,
        sp: STACK + PAGE,
        x0,
        ..Run::default()
    };
    // SAFETY: TTBR0 holds an active user space whose text contains the probe
    // routines; enter_user saves the callee-saved state and returns here on
    // the next EL0 synchronous exception.
    unsafe { enter_user(&mut r) };
    r
}

struct Expect {
    ec: u64,
    fsc: Option<u64>,
    wnr: Option<bool>,
    far: Option<u64>,
    x1: Option<u64>,
}

const SVC_OK: Expect = Expect {
    ec: esr::EC_SVC64,
    fsc: None,
    wnr: None,
    far: None,
    x1: None,
};

fn probe(name: &str, entry: u64, x0: u64, e: Expect) -> Run {
    let r = run(entry, x0);
    let ec = esr::ec(r.esr);
    let mut ok = ec == e.ec;
    if ec != esr::EC_SVC64 {
        ok &= e.fsc.is_none_or(|f| esr::fsc(r.esr) == f);
        ok &= e.wnr.is_none_or(|w| esr::wnr(r.esr) == w);
        ok &= e.far.is_none_or(|f| r.far == f);
    }
    ok &= e.x1.is_none_or(|x| r.x1 == x);
    check(
        name,
        ok,
        format_args!(
            "ec={ec:#x} fsc={:#04x} wnr={} far={:#x} elr={:#x} x1={:#x}",
            esr::fsc(r.esr),
            u8::from(esr::wnr(r.esr)),
            r.far,
            r.elr,
            r.x1
        ),
    );
    r
}

fn dabt(fsc: u64, wnr: bool, far: u64) -> Expect {
    Expect {
        ec: esr::EC_DABT_LOWER,
        fsc: Some(fsc),
        wnr: Some(wnr),
        far: Some(far),
        x1: None,
    }
}

fn iabt(fsc: u64, far: u64) -> Expect {
    Expect {
        ec: esr::EC_IABT_LOWER,
        fsc: Some(fsc),
        wnr: None,
        far: Some(far),
        x1: None,
    }
}

/// Fails the n-th allocation (for rollback coverage).
struct Failing<'a, F> {
    inner: &'a mut F,
    calls: usize,
    fail_at: usize,
}

impl<F: FrameSource> FrameSource for Failing<'_, F> {
    fn granule(&self) -> Granule {
        self.inner.granule()
    }
    fn alloc(&mut self, o: Asid) -> Result<u64> {
        self.calls += 1;
        if self.calls - 1 == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        self.inner.alloc(o)
    }
    fn free(&mut self, o: Asid, pa: u64) -> Result<()> {
        self.inner.free(o, pa)
    }
    fn claim_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.claim_asid(a)
    }
    fn release_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.release_asid(a)
    }
}

type M = Machine<Lin, Cpu>;

fn alias_check(cell: &RefCell<M>) -> core::result::Result<alias::Stats, alias::Violation> {
    let m = cell.borrow();
    let mut roots = [0; 4];
    let n = m.roots(&mut roots);
    alias::check(&m.mem, m.kroot, &roots[..n])
}

fn prot_name(w: Walk) -> &'static str {
    match w {
        Walk::Page { desc: d, .. } => desc::prot_of(d).map_or("?", |p| p.name()),
        Walk::Missing(_) => "none",
        Walk::Bad(_) => "bad",
    }
}

// ---------------------------------------------------------------- kmain

#[no_mangle]
extern "C" fn kmain() -> ! {
    // SAFETY: written by boot_early before the MMU was switched on.
    let h = unsafe { addr_of!(HANDOFF).read().assume_init() };
    let pc: u64;
    // SAFETY: reading the program counter.
    unsafe { asm!("adr {}, .", out(reg) pc, options(nomem, nostack)) }
    out!(
        "MMU ON pc={pc:#x} tcr={:#x} mair={:#x} sctlr={:#x}",
        h.tcr,
        desc::MAIR,
        h.sctlr
    );
    check("high-half", pc >= KOFF, format_args!("pc={pc:#x}"));

    // Leave the boot identity map: TTBR0 -> empty root, drop its global entry.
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
    let idva = sections(KOFF).0.boot.start;
    check(
        "idmap-gone",
        par::fault(at(At::E1R, idva)),
        format_args!("va={idva:#x} at={}", AtRes(at(At::E1R, idva))),
    );

    // Now in the high half: A01 DTB parse and plan, then the final map.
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
    let cpu = CpuFeatures { midr, mmfr0, pfr0 };
    let info: BootInfo = plan(&facts, &image, 1, cpu).unwrap_or_else(|e| fail(e.name()));
    out!("TIROL RAM_MIB {}", facts.ram_bytes >> 20);
    let mut input = [0u8; INPUT_LEN];
    let regions = kmap::plan(&info, &sec).unwrap_or_else(|_| fail("KMAP_PLAN"));
    let mut bump = Bump {
        next: h.pool_next,
        end: h.pool_end,
    };
    let mut lin = Lin(KOFF);
    let kroot = table::new_table(&mut lin, &mut bump, 1).unwrap_or_else(|_| fail("POOL"));
    let mut kpages = 0;
    for r in &regions[..regions.len() - 1] {
        kpages += kmap::map_region(&mut lin, &mut bump, kroot, KOFF, r)
            .unwrap_or_else(|_| fail("KMAP_BUILD"));
    }
    // Same translations for everything in use (code, stack, UART), so the
    // root can be swapped directly; then drop every cached bootstrap entry.
    // SAFETY: the new root maps this image, stack and console as before.
    unsafe {
        asm!("dsb ishst", "msr ttbr1_el1, {}", "isb", "tlbi vmalle1", "dsb ish", "isb",
             in(reg) kroot, options(nostack))
    }
    out!(
        "MMU FINAL root={kroot:#x} bootstrap_root={:#x} bootstrap_pages={}",
        h.boot_root,
        h.boot_pages
    );

    // A01 boot map evidence, then ours.
    // SAFETY: the input page is mapped K_R at INPUT_BASE+KOFF.
    unsafe {
        core::ptr::copy_nonoverlapping(
            (INPUT_BASE + KOFF) as *const u8,
            input.as_mut_ptr(),
            INPUT_LEN,
        )
    };
    let _ = tirol_boot::write_records(&info, &input, &mut Console);
    for r in &regions {
        let root = if r.name == "boot-idmap" {
            "ttbr0"
        } else {
            "ttbr1"
        };
        out!(
            "MMU KMAP {} {:#x} {:#x} {} {root}",
            r.name,
            r.pa.start,
            r.pa.end,
            r.prot.name()
        );
    }
    out!(
        "MMU KTABLES pages={kpages} pool_tables={} guard={:#x}",
        (bump.next - (h.pool_next - 3 * PAGE)) / PAGE,
        sec.guard.start
    );

    let cell = RefCell::new(Machine::new(Lin(KOFF), Cpu, kroot, h.empty));

    // Kernel side: software walk vs AT for every region and the guard.
    for r in &regions[..regions.len() - 1] {
        for va in [r.pa.start + KOFF, r.pa.end - PAGE + KOFF] {
            for (el0, w) in [(false, false), (false, true), (true, false)] {
                let (ok, a, walk) = cross(&lin, kroot, va, el0, w);
                let acc = ["e1r", "e1w", "e0r", "e0w"][usize::from(el0) * 2 + usize::from(w)];
                check(
                    "kwalk",
                    ok,
                    format_args!("{} {va:#x} {acc} at={a} sw={}", r.name, prot_name(walk)),
                );
            }
        }
    }
    for (what, va) in [
        ("stack-guard", sec.guard.start + KOFF),
        ("above-stack", info.stack.end + KOFF),
        ("above-ram", info.ram.end + KOFF),
        ("l1-hole", (1 << 36) + KOFF),
    ] {
        let (ok, a, walk) = cross(&lin, kroot, va, false, false);
        let expect_missing = matches!(walk, Walk::Missing(_));
        check(
            "kunmapped",
            ok && expect_missing,
            format_args!("{what} {va:#x} at={a}"),
        );
    }
    match alias_check(&cell) {
        Ok(s) => check(
            "kernel-wx",
            s.kernel_pages == kpages,
            format_args!("pages={} user={}", s.kernel_pages, s.user_pages),
        ),
        Err(v) => check("kernel-wx", false, format_args!("{v:?}")),
    }

    // User frames and tables from free RAM: two disjoint A06 allocators.
    let free = info.free.start;
    let mut frames = FrameAllocator::<64>::new(Granule::K16, free, 64 * PAGE, &[]).expect("frames");
    let mut tables =
        FrameAllocator::<32>::new(Granule::K16, free + 64 * PAGE, 32 * PAGE, &[]).expect("tables");

    let mut s = AddressSpace::<16>::new(&mut frames, 1, LAYOUT).expect("space");
    cell.borrow_mut().create(&mut tables, 1).expect("root");
    let (f, t) = (&mut frames, &mut tables);
    Mmu::map_zeroed(&cell, &mut s, f, t, TEXT, PAGE, Perm::RX, Perm::RX).expect("text");
    Mmu::kernel_write(&cell, &s, TEXT, &program(1)).expect("program");
    Mmu::map_zeroed(&cell, &mut s, f, t, DATA, PAGE, Perm::RW, Perm::RW).expect("data");
    s.map_guard(GUARD, PAGE).expect("guard");
    Mmu::map_zeroed(&cell, &mut s, f, t, STACK, PAGE, Perm::RW, Perm::RW).expect("stack");
    let text_pa = s.translate(TEXT).unwrap().0;
    let data_pa = s.translate(DATA).unwrap().0;
    out!(
        "MMU USER asid=1 text={TEXT:#x}->{text_pa:#x} data={DATA:#x}->{data_pa:#x} guard={GUARD:#x} stack={STACK:#x} tables={}",
        tables.owned_by(1)
    );
    let root1 = cell.borrow().root(1).unwrap();
    cell.borrow_mut().activate(1).expect("activate");
    for (what, va) in [
        ("text", TEXT),
        ("data", DATA),
        ("stack", STACK),
        ("guard", GUARD),
    ] {
        for (el0, w) in [(true, false), (true, true), (false, false)] {
            let (ok, a, walk) = cross(&lin, root1, va, el0, w);
            let acc = ["e1r", "e1w", "e0r", "e0w"][usize::from(el0) * 2 + usize::from(w)];
            check(
                "uwalk",
                ok,
                format_args!("{what} {va:#x} {acc} at={a} sw={}", prot_name(walk)),
            );
        }
    }

    // W^X: the kernel alias of the user text frame must be read-only.
    let alias_ro = par::fault(at(At::E1W, text_pa + KOFF));
    check(
        "text-alias-ro",
        alias_ro,
        format_args!(
            "kva={:#x} e1w={}",
            text_pa + KOFF,
            AtRes(at(At::E1W, text_pa + KOFF))
        ),
    );
    match alias_check(&cell) {
        Ok(s) => check(
            "alias-scan",
            true,
            format_args!("kernel={} user={}", s.kernel_pages, s.user_pages),
        ),
        Err(v) => check("alias-scan", false, format_args!("{v:?}")),
    }
    // Negative control for the scanner: inject a writable alias, expect detection.
    {
        let mut m = cell.borrow_mut();
        let kroot = m.kroot;
        let good = table::walk(&m.mem, kroot, text_pa + KOFF);
        let rw = desc::page(text_pa, Prot::K_RW, true).unwrap();
        let old = table::replace(&mut m.mem, kroot, text_pa + KOFF, rw).unwrap();
        m.arch.tlbi_kva(text_pa + KOFF);
        m.arch.barrier();
        drop(m);
        let seen = alias_check(&cell);
        check(
            "alias-scan-negative",
            matches!(seen, Err(alias::Violation::Alias { .. })),
            format_args!("injected={:#x} seen={seen:?}", text_pa + KOFF),
        );
        let mut m = cell.borrow_mut();
        let _ = good;
        table::replace(&mut m.mem, kroot, text_pa + KOFF, old).unwrap();
        m.arch.tlbi_kva(text_pa + KOFF);
        m.arch.barrier();
    }

    // EL0 probes.
    let kdata = sym(addr_of!(HANDOFF) as *const u8);
    let ktext = kmain as usize as u64;
    probe(
        "exec-text+read-text",
        P_READ,
        TEXT,
        Expect {
            x1: Some(u64::from(LDR) | (u64::from(SVC) << 32)),
            ..SVC_OK
        },
    );
    probe("write-data", P_WRITE, DATA, SVC_OK);
    probe(
        "read-data",
        P_READ,
        DATA,
        Expect {
            x1: Some(u64::from(MAGIC)),
            ..SVC_OK
        },
    );
    probe("write-stack", P_WRITE, STACK + 8, SVC_OK);
    probe("exec-data", P_EXEC, DATA, iabt(esr::permission(3), DATA));
    probe(
        "write-text",
        P_WRITE,
        TEXT + 0x100,
        dabt(esr::permission(3), true, TEXT + 0x100),
    );
    probe(
        "guard",
        P_READ,
        GUARD + 8,
        dabt(esr::translation(3), false, GUARD + 8),
    );
    probe(
        "unmapped-l2",
        P_READ,
        TEXT + (1 << 25),
        dabt(esr::translation(2), false, TEXT + (1 << 25)),
    );
    probe(
        "unmapped-l1",
        P_READ,
        FAR_VA,
        dabt(esr::translation(1), false, FAR_VA),
    );
    probe(
        "kernel-data",
        P_READ,
        kdata,
        dabt(esr::permission(3), false, kdata),
    );
    probe(
        "kernel-uart",
        P_WRITE,
        UART_BASE + KOFF,
        dabt(esr::permission(3), true, UART_BASE + KOFF),
    );
    probe(
        "kernel-text",
        P_EXEC,
        ktext,
        iabt(esr::permission(3), ktext),
    );

    // TLB: the RW translation was used above; after protect(R) a write must fault.
    Mmu::protect(&cell, &mut s, DATA, PAGE, Perm::R).expect("protect");
    probe(
        "protect-then-write",
        P_WRITE,
        DATA,
        dabt(esr::permission(3), true, DATA),
    );
    probe(
        "protect-then-read",
        P_READ,
        DATA,
        Expect {
            x1: Some(u64::from(MAGIC)),
            ..SVC_OK
        },
    );

    // Instruction cache: rewrite an immediate the CPU has already executed.
    probe(
        "icache-before",
        P_IMM,
        0,
        Expect {
            x1: Some(1),
            ..SVC_OK
        },
    );
    Mmu::kernel_write(&cell, &s, TEXT, &program(2)).expect("rewrite");
    probe(
        "icache-after",
        P_IMM,
        0,
        Expect {
            x1: Some(2),
            ..SVC_OK
        },
    );
    check(
        "text-alias-ro-after-write",
        par::fault(at(At::E1W, text_pa + KOFF)),
        format_args!("flips={}", cell.borrow().counts.alias_flips),
    );

    // ASID isolation: a second space with its own text at the same VA.
    let mut s2 = AddressSpace::<16>::new(&mut frames, 2, LAYOUT).expect("space2");
    cell.borrow_mut().create(&mut tables, 2).expect("root2");
    Mmu::map_zeroed(
        &cell,
        &mut s2,
        &mut frames,
        &mut tables,
        TEXT,
        PAGE,
        Perm::RX,
        Perm::RX,
    )
    .expect("t2");
    Mmu::kernel_write(&cell, &s2, TEXT, &program(3)).expect("p2");
    Mmu::map_zeroed(
        &cell,
        &mut s2,
        &mut frames,
        &mut tables,
        STACK,
        PAGE,
        Perm::RW,
        Perm::RW,
    )
    .expect("st2");
    cell.borrow_mut().activate(2).expect("act2");
    probe(
        "asid2-text",
        P_IMM,
        0,
        Expect {
            x1: Some(3),
            ..SVC_OK
        },
    );
    probe(
        "asid2-no-data",
        P_READ,
        DATA,
        dabt(esr::translation(3), false, DATA),
    );
    cell.borrow_mut().activate(1).expect("act1");
    probe(
        "asid1-text",
        P_IMM,
        0,
        Expect {
            x1: Some(2),
            ..SVC_OK
        },
    );

    // Unmap: the translation must be gone, not cached.
    Mmu::unmap(&cell, &mut s, &mut frames, DATA, PAGE).expect("unmap");
    probe(
        "unmap-then-read",
        P_READ,
        DATA,
        dabt(esr::translation(3), false, DATA),
    );

    // Partial failure: every allocation of a map that needs two new tables and
    // two frames fails once; nothing may remain.
    for (which, fail_at) in [("table", 0), ("table", 1), ("frame", 0), ("frame", 1)] {
        let (f0, t0, p0) = (frames.live_frames(), tables.live_frames(), s.mapped_pages());
        let r = if which == "table" {
            let mut ft = Failing {
                inner: &mut tables,
                calls: 0,
                fail_at,
            };
            Mmu::map_zeroed(
                &cell,
                &mut s,
                &mut frames,
                &mut ft,
                FAR_VA,
                2 * PAGE,
                Perm::RW,
                Perm::RW,
            )
        } else {
            let mut ff = Failing {
                inner: &mut frames,
                calls: 0,
                fail_at,
            };
            Mmu::map_zeroed(
                &cell,
                &mut s,
                &mut ff,
                &mut tables,
                FAR_VA,
                2 * PAGE,
                Perm::RW,
                Perm::RW,
            )
        };
        let walk = table::walk(&lin, root1, FAR_VA);
        let hw = at(At::E0R, FAR_VA);
        let ok = r == Err(Error::OutOfMemory)
            && frames.live_frames() == f0
            && tables.live_frames() == t0
            && s.mapped_pages() == p0
            && walk == Walk::Missing(1)
            && par::fault(hw)
            && par::fst(hw) == esr::translation(1);
        check(
            "rollback",
            ok,
            format_args!(
                "{which}@{fail_at} r={r:?} frames={}/{f0} tables={}/{t0} at={}",
                frames.live_frames(),
                tables.live_frames(),
                AtRes(hw)
            ),
        );
    }
    probe(
        "after-rollback",
        P_READ,
        FAR_VA,
        dabt(esr::translation(1), false, FAR_VA),
    );
    match alias_check(&cell) {
        Ok(st) => check("alias-scan-2", true, format_args!("user={}", st.user_pages)),
        Err(v) => check("alias-scan-2", false, format_args!("{v:?}")),
    }

    // Cleanup: destroy both spaces; nothing may stay live.
    let exec_before = cell.borrow().exec_frames();
    Mmu::destroy(&cell, s, &mut frames, &mut tables).expect("destroy1");
    Mmu::destroy(&cell, s2, &mut frames, &mut tables).expect("destroy2");
    let clean = frames.live_frames() == 0
        && tables.live_frames() == 0
        && frames.live_asids() == 0
        && cell.borrow().exec_frames() == 0;
    check(
        "clean",
        clean,
        format_args!(
            "frames={} tables={} asids={} exec={}->{}",
            frames.live_frames(),
            tables.live_frames(),
            frames.live_asids(),
            exec_before,
            cell.borrow().exec_frames()
        ),
    );
    check(
        "text-alias-rw-after-release",
        !par::fault(at(At::E1W, text_pa + KOFF)),
        format_args!("e1w={}", AtRes(at(At::E1W, text_pa + KOFF))),
    );
    match alias_check(&cell) {
        Ok(st) => check(
            "alias-scan-final",
            st.user_pages == 0,
            format_args!("kernel={}", st.kernel_pages),
        ),
        Err(v) => check("alias-scan-final", false, format_args!("{v:?}")),
    }
    let c = cell.borrow().counts;
    out!(
        "MMU COUNTS tlbi_va={} tlbi_kva={} tlbi_asid={} icache_syncs={} alias_flips={}",
        c.tlbi_va,
        c.tlbi_kva,
        c.tlbi_asid,
        c.syncs,
        c.alias_flips
    );
    // SAFETY: single vCPU.
    let fails = unsafe { *addr_of!(FAILS) };
    out!("MMU END fails={fails}");
    halt()
}
