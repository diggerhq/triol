//! Standalone QEMU probe for kernel/vmapi (F02). MMU off, EL1, QEMU virt.
//!
//! Measures the guest's own platform values (granule support, cache line, counter frequency,
//! CPUs and RAM from the device tree, RTC), derives `Platform`, the clock and the sysctl table
//! from them, and drives the VM calls through B01's `Machine`: real 16 KiB stage-1 tables in
//! guest RAM, real TLBI/DSB/ISB and cache maintenance, kernel aliases flipped for executable
//! frames. The MMU stays off here, so the tables are checked by B01's software walker and alias
//! checker, not by the hardware walker (B01's own harness proves the two agree).
//! Lines starting `F02Q MEASURED` vary by host and run; every other `F02Q` line is compared.
//! This is not the Tirol kernel.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

use core::cell::RefCell;
use tirol_vmapi::clock::{Clock, Counter, WallAnchor};
use tirol_vmapi::layout::MACOS_ARM64_16K as PROF;
use tirol_vmapi::platform::{Platform, Raw};
use tirol_vmapi::sysctl::{self, Value};
use tirol_vmapi::tirol_memory::{Asid, Error, FrameAllocator, FrameSource, Granule, Perm};
use tirol_vmapi::tirol_mmu::desc::{self, Prot, KOFF};
use tirol_vmapi::tirol_mmu::table::{self, Created, Walk};
use tirol_vmapi::tirol_mmu::{alias, Arch, Machine, Memory, Phys};
use tirol_vmapi::vm::{flags::*, Env, Kind, Vm};
use tirol_vmapi::Fail;

global_asm!(
    ".section .text.start, \"ax\"",
    ".global _start",
    "_start:",
    "    msr daifset, #0xf",
    "    ldr x0, =__stack_top",
    "    mov sp, x0",
    "    ldr x0, =__bss_start",
    "    ldr x1, =__bss_end",
    "1:  cmp x0, x1",
    "    b.hs 2f",
    "    stp xzr, xzr, [x0], #16",
    "    b 1b",
    "2:  b probe_main",
    ".ltorg",
);

const UART: usize = 0x0900_0000;
const RTC: usize = 0x0901_0000;
const DTB: usize = 0x4000_0000;

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011 at 0x09000000; MMU off, so device memory.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

macro_rules! sysreg {
    ($name:literal) => {{
        let v: u64;
        // SAFETY: reading an EL1-accessible ID or timer register has no side effects.
        unsafe { asm!(concat!("isb; mrs {}, ", $name), out(reg) v) };
        v
    }};
}

struct Cntvct;
impl Counter for Cntvct {
    fn ticks(&mut self) -> u64 {
        sysreg!("cntvct_el0")
    }
}

/// Counter that steps backwards once: the monotonic check must catch it on the guest too.
struct Backwards(u64);
impl Counter for Backwards {
    fn ticks(&mut self) -> u64 {
        self.0 = if self.0 == 0 {
            sysreg!("cntvct_el0")
        } else {
            self.0 - 1
        };
        self.0
    }
}

fn rtc_secs() -> u64 {
    // SAFETY: PL031 data register at QEMU virt 0x09010000.
    u64::from(unsafe { read_volatile(RTC as *const u32) })
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn cstr(b: &[u8], at: usize) -> Option<&[u8]> {
    let s = b.get(at..)?;
    Some(&s[..s.iter().position(|&c| c == 0)?])
}

/// Minimal flattened-device-tree walk: count `cpu@` nodes under `/cpus`, read `/memory@` reg
/// (two address and two size cells, as QEMU virt uses).
fn dtb_facts() -> Option<(u32, u64)> {
    // SAFETY: QEMU places the DTB at RAM base for an ELF kernel; read the header first.
    let hdr = unsafe { core::slice::from_raw_parts(DTB as *const u8, 40) };
    if be32(hdr, 0)? != 0xd00d_feed {
        return None;
    }
    let total = be32(hdr, 4)? as usize;
    // SAFETY: totalsize bytes of DTB, inside RAM below the kernel image.
    let b = unsafe { core::slice::from_raw_parts(DTB as *const u8, total) };
    let (st, strs) = (be32(b, 8)? as usize, be32(b, 12)? as usize);
    let (mut at, mut depth, mut in_cpus, mut in_mem) = (st, 0u32, 0u32, 0u32);
    let (mut ncpu, mut mem) = (0u32, 0u64);
    loop {
        let tok = be32(b, at)?;
        at += 4;
        match tok {
            1 => {
                let name = cstr(b, at)?;
                at = (at + name.len() + 1 + 3) & !3;
                depth += 1;
                if depth == 2 && name == b"cpus" {
                    in_cpus = depth;
                } else if in_cpus != 0 && depth == in_cpus + 1 && name.starts_with(b"cpu@") {
                    ncpu += 1;
                } else if depth == 2 && name.starts_with(b"memory@") {
                    in_mem = depth;
                }
            }
            2 => {
                if depth == in_cpus {
                    in_cpus = 0;
                }
                if depth == in_mem {
                    in_mem = 0;
                }
                depth = depth.checked_sub(1)?;
            }
            3 => {
                let len = be32(b, at)? as usize;
                let name = cstr(b, strs + be32(b, at + 4)? as usize)?;
                if in_mem != 0 && depth == in_mem && name == b"reg" && len >= 16 {
                    mem += (u64::from(be32(b, at + 16)?) << 32) | u64::from(be32(b, at + 20)?);
                }
                at = (at + 8 + len + 3) & !3;
            }
            4 => {}
            9 => return Some((ncpu, mem)),
            _ => return None,
        }
    }
}

const FRAMES: usize = 32;
const TABLES: usize = 16;
const KTABLES: usize = 8;
const PAGE: u64 = 16 * 1024;

#[repr(C, align(16384))]
struct Pool<const N: usize>([[u8; PAGE as usize]; N]);
static mut RAM: Pool<FRAMES> = Pool([[0; PAGE as usize]; FRAMES]);
static mut UTAB: Pool<TABLES> = Pool([[0; PAGE as usize]; TABLES]);
static mut KTAB: Pool<KTABLES> = Pool([[0; PAGE as usize]; KTABLES]);

fn pool_base<const N: usize>(p: *mut Pool<N>) -> u64 {
    p as u64
}

/// Guest RAM by physical address. The MMU is off, so a PA is also the address used here.
struct Pa;
impl Memory for Pa {
    fn load(&self, pa: u64) -> u64 {
        // SAFETY: B01 only passes slots of table frames taken from the static pools.
        unsafe { read_volatile(pa as *const u64) }
    }
    fn store(&mut self, pa: u64, v: u64) {
        // SAFETY: as for load; slots are 8-byte aligned.
        unsafe { write_volatile(pa as *mut u64, v) }
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<(), Error> {
        for (i, b) in buf.iter_mut().enumerate() {
            // SAFETY: Machine checked the kernel linear map covers these bytes (pool RAM).
            *b = unsafe { read_volatile((pa + i as u64) as *const u8) };
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<(), Error> {
        for (i, b) in data.iter().enumerate() {
            // SAFETY: Machine checked the kernel linear map is writable here.
            unsafe { write_volatile((pa + i as u64) as *mut u8, *b) };
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<(), Error> {
        let mut a = pa;
        while a < pa + len {
            self.store(a, 0);
            a += 8;
        }
        Ok(())
    }
}

/// Real maintenance instructions, counted.
#[derive(Default)]
struct Cpu {
    tlbi: u32,
    barriers: u32,
    icache: u32,
    ttbr0: u32,
}
const VA_FIELD: u64 = (1 << 44) - 1;
impl Arch for Cpu {
    fn tlbi_va(&mut self, asid: Asid, va: u64) {
        let arg = (u64::from(asid) << 48) | ((va >> 12) & VA_FIELD);
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi vae1is, {}", in(reg) arg, options(nostack)) }
        self.tlbi += 1;
    }
    fn tlbi_kva(&mut self, va: u64) {
        let arg = (va >> 12) & VA_FIELD;
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi vaae1is, {}", in(reg) arg, options(nostack)) }
        self.tlbi += 1;
    }
    fn tlbi_asid(&mut self, asid: Asid) {
        let arg = u64::from(asid) << 48;
        // SAFETY: TLB maintenance only.
        unsafe { asm!("dsb ishst", "tlbi aside1is, {}", in(reg) arg, options(nostack)) }
        self.tlbi += 1;
    }
    fn barrier(&mut self) {
        // SAFETY: barriers only.
        unsafe { asm!("dsb ish", "isb", options(nostack)) }
        self.barriers += 1;
    }
    fn sync_icache(&mut self, kva: u64, len: u64) {
        // MMU off: the linear alias KVA = PA + KOFF is reached at its PA.
        let pa = kva.wrapping_sub(KOFF);
        let line = 4u64 << ((sysreg!("ctr_el0") >> 16) & 0xf);
        let mut a = pa & !(line - 1);
        while a < pa + len {
            // SAFETY: cleaning a RAM line to PoU changes no contents.
            unsafe { asm!("dc cvau, {}", in(reg) a, options(nostack)) }
            a += line;
        }
        // SAFETY: cache maintenance and barriers only.
        unsafe { asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack)) }
        self.icache += 1;
    }
    fn set_ttbr0(&mut self, v: u64) {
        // SAFETY: the MMU is off; TTBR0 takes effect only once it is on.
        unsafe { asm!("msr ttbr0_el1, {}", "isb", in(reg) v, options(nostack)) }
        self.ttbr0 += 1;
    }
}

/// Bump allocator over the kernel table pool (never freed, like a boot-time pool).
struct Bump(u64, u64);
impl FrameSource for Bump {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> Result<u64, Error> {
        if self.0 >= self.1 {
            return Err(Error::OutOfMemory);
        }
        self.0 += PAGE;
        Ok(self.0 - PAGE)
    }
    fn free(&mut self, _: Asid, _: u64) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> Result<(), Error> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> Result<(), Error> {
        Ok(())
    }
}

type Mmu = RefCell<Machine<Pa, Cpu>>;

/// The machine: a kernel root whose linear map covers the data pool read/write.
fn machine(data: u64) -> Mmu {
    let k = pool_base(addr_of_mut!(KTAB));
    let mut pool = Bump(k, k + KTABLES as u64 * PAGE);
    let mut m = Pa;
    let kroot = table::new_table(&mut m, &mut pool, 1).unwrap();
    let empty = table::new_table(&mut m, &mut pool, 1).unwrap();
    let mut pa = data;
    while pa < data + FRAMES as u64 * PAGE {
        let mut c = Created::default();
        table::ensure(&mut m, &mut pool, 1, kroot, pa + KOFF, &mut c).unwrap();
        table::install(
            &mut m,
            kroot,
            pa + KOFF,
            desc::page(pa, Prot::K_RW, true).unwrap(),
        )
        .unwrap();
        pa += PAGE;
    }
    RefCell::new(Machine::new(m, Cpu::default(), kroot, empty))
}

fn uprot(m: &Mmu, asid: Asid, va: u64) -> &'static str {
    let m = m.borrow();
    let Ok(root) = m.root(asid) else {
        return "no-root";
    };
    match table::walk(&m.mem, root, va) {
        Walk::Page { desc: d, .. } => desc::prot_of(d).map_or("invalid", |p| p.name()),
        Walk::Missing(1) => "missing-l1",
        Walk::Missing(2) => "missing-l2",
        Walk::Missing(_) => "missing-l3",
        Walk::Bad(_) => "bad",
    }
}

fn kprot(m: &Mmu, pa: u64) -> &'static str {
    let m = m.borrow();
    match table::walk(&m.mem, m.kroot, pa + KOFF) {
        Walk::Page { desc: d, .. } => desc::prot_of(d).map_or("invalid", |p| p.name()),
        _ => "missing",
    }
}

fn show<T: fmt::Debug>(what: &str, r: Result<T, Fail>) {
    match r {
        Ok(v) => out!("F02Q VM {what} ok {v:x?}"),
        Err(Fail::Errno(e)) => out!("F02Q VM {what} errno={e}"),
        Err(Fail::Unsupported { what: tag, errno }) => {
            out!("F02Q VM {what} UNSUPPORTED {tag} errno={errno}")
        }
    }
}

fn vm_script() {
    let data = pool_base(addr_of_mut!(RAM));
    let tabs = pool_base(addr_of_mut!(UTAB));
    let mmu = machine(data);
    let mut fr =
        FrameAllocator::<FRAMES>::new(Granule::K16, data, FRAMES as u64 * PAGE, &[]).unwrap();
    let mut tb =
        FrameAllocator::<TABLES>::new(Granule::K16, tabs, TABLES as u64 * PAGE, &[]).unwrap();
    macro_rules! env {
        () => {
            Env {
                mmu: &mmu,
                frames: &mut fr,
                tables: &mut tb,
            }
        };
    }
    let mut vm: Vm<64> = Vm::new(env!(), 1, PROF).unwrap();
    out!("F02Q VM tables_after_new={}", tb.live_frames());
    const ANON: i32 = MAP_ANON | MAP_PRIVATE;
    const RW: i32 = PROT_READ | PROT_WRITE;
    // Dirty the data pool first so zero fill is observable.
    for f in 0..FRAMES as u64 {
        Pa.write(data + f * PAGE, &[0xAA; 64]).unwrap();
    }
    let a = vm.mmap(env!(), 0, 3 * PAGE, RW, ANON, -1, 0);
    show("mmap_anon", a);
    let a = a.unwrap();
    out!(
        "F02Q VM table a={} a+1={} a+3={} tables={}",
        uprot(&mmu, 1, a),
        uprot(&mmu, 1, a + PAGE),
        uprot(&mmu, 1, a + 3 * PAGE),
        tb.live_frames()
    );
    let mut z = [0xffu8; 16];
    vm.space().copy_in(&Phys(&mmu), a + PAGE, &mut z).unwrap();
    out!(
        "F02Q VM zero_fill {}",
        if z == [0; 16] { "ok" } else { "BAD" }
    );
    show("mprotect_r", vm.mprotect(&mmu, a, PAGE, PROT_READ));
    out!("F02Q VM table a_after_r={}", uprot(&mmu, 1, a));
    let denied = vm.space().copy_out(&mut Phys(&mmu), a, b"x").is_err();
    out!(
        "F02Q VM write_after_r {}",
        if denied { "denied" } else { "ALLOWED" }
    );
    show("mprotect_none", vm.mprotect(&mmu, a, PAGE, PROT_NONE));
    out!("F02Q VM table a_after_none={}", uprot(&mmu, 1, a));
    show(
        "mprotect_rx_anon",
        vm.mprotect(&mmu, a, PAGE, PROT_READ | PROT_EXEC),
    );
    show("mprotect_hole", vm.mprotect(&mmu, a, 4 * PAGE, PROT_READ));
    show(
        "mmap_shared",
        vm.mmap(env!(), 0, PAGE, RW, MAP_ANON | MAP_SHARED, -1, 0),
    );
    show("mmap_file", vm.mmap(env!(), 0, PAGE, RW, MAP_PRIVATE, 3, 0));
    show("mmap_wx", vm.mmap(env!(), 0, PAGE, 7, ANON, -1, 0));
    show(
        "mmap_badflag",
        vm.mmap(env!(), 0, PAGE, RW, ANON | 0x10_0000, -1, 0),
    );
    let cp = PROF.commpage.0;
    show(
        "mmap_fixed_commpage",
        vm.mmap(env!(), cp, PAGE, RW, ANON | MAP_FIXED, -1, 0),
    );
    out!("F02Q VM table commpage={}", uprot(&mmu, 1, cp));
    show(
        "mmap_hint_commpage",
        vm.mmap(env!(), cp - PAGE, 2 * PAGE, RW, ANON, -1, 0),
    );
    let img = 0x1_0000_0000;
    vm.install(env!(), img, PAGE, Perm::R, Perm::RX, Kind::Image)
        .unwrap();
    let ipa = vm.space().translate(img).unwrap().0;
    out!("F02Q VM alias image_r={}", kprot(&mmu, ipa));
    let before = mmu.borrow().arch.icache;
    show(
        "mprotect_image_rx",
        vm.mprotect(&mmu, img, PAGE, PROT_READ | PROT_EXEC),
    );
    out!(
        "F02Q VM alias image_rx={} table={} icache_syncs={}",
        kprot(&mmu, ipa),
        uprot(&mmu, 1, img),
        mmu.borrow().arch.icache - before
    );
    {
        let m = mmu.borrow();
        let root = m.root(1).unwrap();
        match alias::check(&m.mem, m.kroot, &[root]) {
            Ok(st) => out!(
                "F02Q VM wx_alias_check ok kernel_pages={} user_pages={}",
                st.kernel_pages,
                st.user_pages
            ),
            Err(v) => out!("F02Q VM wx_alias_check BAD {v:?}"),
        }
    }
    show(
        "mmap_fixed_over_image",
        vm.mmap(env!(), img, PAGE, RW, ANON | MAP_FIXED, -1, 0),
    );
    show("mprotect_image_rw", vm.mprotect(&mmu, img, PAGE, RW));
    show(
        "mmap_fixed_replace",
        vm.mmap(env!(), a + PAGE, PAGE, RW, ANON | MAP_FIXED, -1, 0),
    );
    let t0 = mmu.borrow().arch.tlbi;
    show("munmap_hole_span", vm.munmap(env!(), a - PAGE, 5 * PAGE));
    out!(
        "F02Q VM table after_munmap a={} a+2={} tlbi={}",
        uprot(&mmu, 1, a),
        uprot(&mmu, 1, a + 2 * PAGE),
        mmu.borrow().arch.tlbi - t0
    );
    show("munmap_image", vm.munmap(env!(), img, PAGE));
    show(
        "mmap_exhaust",
        vm.mmap(env!(), 0, 64 * PAGE, RW, ANON, -1, 0),
    );
    let s = vm.stats();
    out!(
        "F02Q VM stats calls={} ok={} errno={} unsupported={} mapped={} unmapped={} protected={}",
        s.mmap + s.munmap + s.mprotect,
        s.ok,
        s.errno,
        s.unsupported,
        s.pages_mapped,
        s.pages_unmapped,
        s.pages_protected
    );
    // Timing: 256 map/unmap cycles of one page, in counter ticks.
    let t0 = sysreg!("cntvct_el0");
    for _ in 0..256 {
        let p = vm.mmap(env!(), 0, PAGE, RW, ANON, -1, 0).unwrap();
        vm.munmap(env!(), p, PAGE).unwrap();
    }
    let t1 = sysreg!("cntvct_el0");
    out!("F02Q MEASURED vm_map_unmap_256 ticks={}", t1 - t0);
    vm.destroy(env!()).unwrap();
    out!(
        "F02Q VM destroy live_frames={} live_tables={} alias={}",
        fr.live_frames(),
        tb.live_frames(),
        kprot(&mmu, ipa)
    );
}

#[unsafe(no_mangle)]
extern "C" fn probe_main() -> ! {
    out!("F02Q BEGIN");
    let (ncpu, memsize) = dtb_facts().unwrap_or((0, 0));
    let raw = Raw {
        ctr_el0: sysreg!("ctr_el0"),
        id_aa64mmfr0_el1: sysreg!("id_aa64mmfr0_el1"),
        cntfrq_el0: sysreg!("cntfrq_el0"),
        ncpu,
        memsize,
    };
    out!(
        "F02Q RAW tgran16={} dminline={} cntfrq={} dt_cpus={} dt_mem={:#x}",
        (raw.id_aa64mmfr0_el1 >> 20) & 0xf,
        (raw.ctr_el0 >> 16) & 0xf,
        raw.cntfrq_el0 & 0xffff_ffff,
        ncpu,
        memsize
    );
    let p = match Platform::from_raw(raw, &PROF) {
        Ok(p) => p,
        Err(e) => {
            out!("F02Q PLATFORM error {e:?}");
            out!("F02Q END");
            halt();
        }
    };
    out!(
        "F02Q PLATFORM page={} ncpu={} memsize={:#x} dcache_line={} counter_hz={}",
        p.page_size(),
        p.ncpu,
        p.memsize,
        p.dcache_line,
        p.counter_hz
    );

    let anchor = WallAnchor {
        unix_secs: rtc_secs(),
        at: sysreg!("cntvct_el0"),
    };
    let mut clock = Clock::new(Cntvct, p.counter_hz, Some(anchor)).unwrap();
    let tb = clock.timebase();
    out!("F02Q CLOCK timebase={}/{}", tb.numer, tb.denom);
    let first = clock.absolute().unwrap();
    let mut ok = true;
    for _ in 0..10_000 {
        ok &= clock.absolute().is_ok();
    }
    let last = clock.absolute().unwrap();
    out!(
        "F02Q CLOCK monotonic_10000 {}",
        if ok && last > first { "ok" } else { "BAD" }
    );
    out!(
        "F02Q MEASURED clock_10000_reads ns={}",
        clock.ticks_to_ns(last - first)
    );
    let tv = clock.wall_at(last).unwrap();
    let rtc = rtc_secs();
    let near = (tv.sec as u64 as u32).abs_diff(rtc as u32) <= 2;
    out!(
        "F02Q CLOCK wall_vs_rtc {}",
        if near { "within_2s" } else { "BAD" }
    );
    out!(
        "F02Q MEASURED wall sec={} usec={} rtc={}",
        tv.sec,
        tv.usec,
        rtc
    );
    let mut back = Clock::new(Backwards(0), p.counter_hz, None).unwrap();
    let _ = back.absolute();
    let r = back.absolute();
    out!(
        "F02Q CLOCK backwards_counter {:?}",
        r.err().and_then(|f| f.unsupported())
    );
    let nowall = Clock::new(Cntvct, p.counter_hz, None).unwrap();
    out!(
        "F02Q CLOCK no_rtc {:?}",
        nowall.wall_at(0).err().and_then(|f| f.unsupported())
    );

    for name in sysctl::names() {
        match sysctl::by_name(name, &p) {
            Ok(Value::Int(v)) => out!("F02Q SYSCTL {name} int {v}"),
            Ok(Value::Quad(v)) => out!("F02Q SYSCTL {name} quad {v}"),
            Ok(Value::Str(s)) => out!("F02Q SYSCTL {name} str {s}"),
            Err(f) => out!(
                "F02Q SYSCTL {name} UNSUPPORTED {}",
                f.unsupported().unwrap_or("?")
            ),
        }
    }
    match sysctl::by_mib(&[6, 7], &p) {
        Ok(v) => out!("F02Q SYSCTL mib_6_7 {v:?}"),
        Err(f) => out!("F02Q SYSCTL mib_6_7 {f:?}"),
    }

    vm_script();
    out!("F02Q END");
    halt();
}

fn halt() -> ! {
    loop {
        // SAFETY: nothing else to do.
        unsafe { asm!("wfe") };
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("F02Q RUST_PANIC");
    out!("F02Q END");
    halt();
}
