//! Standalone QEMU probe for kernel/commpage (K10). MMU off, EL1, QEMU virt.
//!
//! Reads the CPU's own ID registers, counter, RTC and device tree, builds both commpages into
//! static 16 KiB frames, maps them into a user root with B01's table editor, then reads the
//! pages back only through the PA that B01's software walker returns for the user VA (a wrong
//! mapping shows up as wrong bytes). Time is read with real CNTVCT through the walked page,
//! entropy comes from RNDR. Every `K10Q` line is graded by `probe.py`, which derives its
//! expectations from the `K10Q RAW` line and its own layout table, not from this crate.
//! This is not the Tirol kernel.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};

use tirol_commpage::caps::IdRegs;
use tirol_commpage::entropy::{self, Source};
use tirol_commpage::layout::{self as l, AREA};
use tirol_commpage::map::{self, Frames};
use tirol_commpage::page::{self, Facts, TimeInit};
use tirol_commpage::sysctl::{self, Ctx, Value};
use tirol_commpage::time::{self, Commpage, Counter};
use tirol_commpage::tirol_memory::{Error, FrameAllocator, Granule};
use tirol_commpage::tirol_mmu::table::{self, Memory};
use tirol_commpage::{Fail, Ret};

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
const PAGE: u64 = 16 * 1024;
const ASID: u16 = 1;
/// Stand-in for the loader's stack top (the loader is not part of K10; see `## Stubs`).
const USRSTACK_STUB: u64 = 0x1_6FE0_0000;
const READS: u64 = 1_000_000;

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

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn cstr(b: &[u8], at: usize) -> Option<&[u8]> {
    let s = b.get(at..)?;
    Some(&s[..s.iter().position(|&c| c == 0)?])
}

/// CPU count (`cpu@` nodes under `/cpus`) and RAM (`/memory@` reg, 2+2 cells) from the DTB.
/// Same walk as F02's probe (kernel/vmapi/qemu).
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

const TABLES: usize = 8;
#[repr(C, align(16384))]
struct Frame([u8; PAGE as usize]);
#[repr(C, align(16384))]
struct Tables([[u8; PAGE as usize]; TABLES]);
static mut CP_RW: Frame = Frame([0; PAGE as usize]);
static mut CP_RO: Frame = Frame([0; PAGE as usize]);
static mut UTAB: Tables = Tables([[0; PAGE as usize]; TABLES]);

/// Guest RAM by physical address. The MMU is off, so a PA is also the address used here.
struct Pa;
impl Memory for Pa {
    fn load(&self, pa: u64) -> u64 {
        // SAFETY: B01 passes only 8-byte slots of table frames from the static pool.
        unsafe { read_volatile(pa as *const u64) }
    }
    fn store(&mut self, pa: u64, v: u64) {
        // SAFETY: as for load.
        unsafe { write_volatile(pa as *mut u64, v) }
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<(), Error> {
        for (i, b) in buf.iter_mut().enumerate() {
            // SAFETY: callers pass PAs of the static commpage or table frames.
            *b = unsafe { read_volatile((pa + i as u64) as *const u8) };
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<(), Error> {
        for (i, b) in data.iter().enumerate() {
            // SAFETY: as for read.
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

/// The RW commpage as a user program sees it: bytes at the PA the walk gave for `RW_BASE`.
struct Walked(u64);
impl Commpage for Walked {
    fn u8_at(&self, off: usize) -> u8 {
        let mut b = [0u8; 1];
        let _ = Pa.read(self.0 + off as u64, &mut b);
        b[0]
    }
    fn u64_at(&self, off: usize) -> u64 {
        let mut b = [0u8; 8];
        let _ = Pa.read(self.0 + off as u64, &mut b);
        u64::from_le_bytes(b)
    }
}

struct Cntvct;
impl Counter for Cntvct {
    fn ticks(&mut self) -> u64 {
        sysreg!("cntvct_el0")
    }
}

/// Counter that steps backwards once after the first read: the guest's monotonic check must
/// count it (negative control for the 10^6-read run).
struct Backwards(u32);
impl Counter for Backwards {
    fn ticks(&mut self) -> u64 {
        self.0 += 1;
        let t = sysreg!("cntvct_el0");
        if self.0 == 50 {
            t / 2
        } else {
            t
        }
    }
}

struct Rndr;
impl Source for Rndr {
    fn next(&mut self) -> Option<u64> {
        let (v, ok): (u64, u64);
        // SAFETY: RNDR (s3_3_c2_c4_0) only reads; Z is set when no value is available.
        unsafe { asm!("mrs {v}, s3_3_c2_c4_0", "cset {ok}, ne", v = out(reg) v, ok = out(reg) ok) };
        (ok == 1).then_some(v)
    }
}

fn unsupported<T>(r: &Ret<T>) {
    if let Err(Fail::Unsupported { what, .. }) = r {
        out!("T0 UNSUPPORTED k10 {}", what);
    }
}

fn hex_line(tag: &str, base: u64, off: usize, len: usize) {
    let _ = write!(Console, "K10Q DUMP {} {:03x} ", tag, off);
    let mut b = [0u8; 32];
    let _ = Pa.read(base + off as u64, &mut b[..len]);
    for x in &b[..len] {
        let _ = write!(Console, "{:02x}", x);
    }
    out!("");
}

fn show(name: &str, r: &Ret<Value>) {
    match r {
        Ok(Value::Int(v)) => out!("K10Q SYSCTL {} I {}", name, v),
        Ok(Value::Quad(v)) => out!("K10Q SYSCTL {} Q {}", name, v),
        Ok(Value::Str(s)) => out!("K10Q SYSCTL {} A {}", name, s),
        Ok(Value::Timeval { sec, usec }) => out!("K10Q SYSCTL {} S {} {}", name, sec, usec),
        Err(Fail::Errno(e)) => out!("K10Q SYSCTL {} ERR {}", name, e),
        Err(Fail::Unsupported { what, errno }) => {
            out!("K10Q SYSCTL {} ERR {} {}", name, errno, what);
            unsupported(r);
        }
    }
}

#[no_mangle]
extern "C" fn probe_main() -> ! {
    out!("K10Q BEGIN");
    let id = IdRegs {
        isar0: sysreg!("id_aa64isar0_el1"),
        isar1: sysreg!("id_aa64isar1_el1"),
        pfr0: sysreg!("id_aa64pfr0_el1"),
        mmfr2: sysreg!("id_aa64mmfr2_el1"),
    };
    let mmfr0 = sysreg!("id_aa64mmfr0_el1");
    let ctr = sysreg!("ctr_el0");
    let hz = sysreg!("cntfrq_el0");
    let Some((ncpu, memsize)) = dtb_facts() else {
        out!("K10Q FAIL dtb");
        out!("K10Q END");
        halt();
    };
    // SAFETY: PL031 data register at QEMU virt 0x09010000.
    let rtc = u64::from(unsafe { read_volatile(RTC as *const u32) });
    out!(
        "K10Q RAW isar0={:#x} isar1={:#x} pfr0={:#x} mmfr0={:#x} mmfr2={:#x} ctr={:#x} cntfrq={} ncpu={} memsize={}",
        id.isar0, id.isar1, id.pfr0, mmfr0, id.mmfr2, ctr, hz, ncpu, memsize
    );
    out!("K10Q MEASURED rtc={}", rtc);

    let boot = rtc * 1_000_000;
    let facts = Facts {
        id,
        mmfr0,
        ctr,
        ncpu,
        memsize,
    };
    let t = TimeInit {
        timebase_offset: 0,
        cont_timebase: 0,
        boottime_usec: boot,
    };
    let pages = match page::build(&facts, &t) {
        Ok(p) => p,
        Err(e) => {
            out!("K10Q FAIL build {:?}", e);
            out!("K10Q END");
            halt();
        }
    };
    let f = Frames {
        rw: core::ptr::addr_of_mut!(CP_RW) as u64,
        ro: core::ptr::addr_of_mut!(CP_RO) as u64,
    };
    let mut m = Pa;
    let _ = m.write(f.rw, &pages.rw);
    let _ = m.write(f.ro, &pages.ro);

    let tbase = core::ptr::addr_of_mut!(UTAB) as u64;
    let Ok(mut pool) =
        FrameAllocator::<TABLES>::new(Granule::K16, tbase, TABLES as u64 * PAGE, &[])
    else {
        out!("K10Q FAIL pool");
        out!("K10Q END");
        halt();
    };
    let root = table::new_table(&mut m, &mut pool, ASID).unwrap_or(0);
    if let Err(e) = map::map(&mut m, &mut pool, ASID, root, f) {
        out!("K10Q FAIL map {:?}", e);
        out!("K10Q END");
        halt();
    }
    let mut walked = [0u64; 2];
    for (i, (tag, va, fa)) in [("RW", l::RW_BASE, f.rw), ("RO", l::RO_BASE, f.ro)]
        .into_iter()
        .enumerate()
    {
        match map::lookup(&m, root, va) {
            Some((pa, prot)) => {
                out!(
                    "K10Q MAP {} va={:#x} prot={} frame={}",
                    tag,
                    va,
                    prot,
                    if pa == fa { "own" } else { "other" }
                );
                walked[i] = pa;
            }
            None => out!("K10Q MAP {} va={:#x} missing", tag, va),
        }
    }
    out!(
        "K10Q MAP NEXT {}",
        if map::lookup(&m, root, l::RW_BASE + PAGE).is_none() {
            "unmapped"
        } else {
            "mapped"
        }
    );
    // Page bytes through the walk only.
    for off in (0..0x300).step_by(32) {
        hex_line("RW", walked[0], off, 32);
    }
    for off in (0..0x100).step_by(32) {
        hex_line("RO", walked[1], off, 32);
    }
    let mut tail = 0u32;
    for off in (0x300..AREA as u64).step_by(8) {
        tail |= (m.load(walked[0] + off) != 0) as u32;
    }
    out!(
        "K10Q DUMP RW tail={}",
        if tail == 0 { "zero" } else { "nonzero" }
    );

    // Time through the walked page.
    let cp = Walked(walked[0]);
    let mut c = Cntvct;
    let r = time::monotonic(READS, || time::mach_absolute_time(&cp, &mut c));
    match r {
        Ok(run) => {
            out!("K10Q ABS reads={} backwards={}", run.reads, run.backwards);
            out!(
                "K10Q MEASURED abs repeats={} span={}",
                run.repeats,
                run.last - run.first
            );
        }
        Err(e) => out!("K10Q ABS fail {:?}", e),
    }
    let mut bc = Backwards(0);
    match time::monotonic(100, || time::mach_absolute_time(&cp, &mut bc)) {
        Ok(run) => out!(
            "K10Q ABS_NEG reads={} backwards={}",
            run.reads,
            run.backwards
        ),
        Err(e) => out!("K10Q ABS_NEG fail {:?}", e),
    }
    let a0 = time::mach_absolute_time(&cp, &mut c).unwrap_or(0);
    let k = time::mach_continuous_time(&cp, &mut c).unwrap_or(0);
    let a1 = time::mach_absolute_time(&cp, &mut c).unwrap_or(0);
    out!("K10Q CONT between={}", a0 <= k && k <= a1);
    let r = time::monotonic(10_000, || time::mach_continuous_time(&cp, &mut c));
    if let Ok(run) = r {
        out!("K10Q CONT reads={} backwards={}", run.reads, run.backwards);
    }
    match time::timebase(hz) {
        Ok(tb) => out!("K10Q TIMEBASE {} {}", tb.numer, tb.denom),
        Err(e) => out!("K10Q TIMEBASE fail {:?}", e),
    }
    // A page with no user timebase must not be read as if it had one.
    let mut none = pages.rw;
    none[l::USER_TIMEBASE.off] = l::USER_TIMEBASE_NONE;
    struct Bytes<'a>(&'a [u8]);
    impl Commpage for Bytes<'_> {
        fn u8_at(&self, off: usize) -> u8 {
            self.0[off]
        }
        fn u64_at(&self, off: usize) -> u64 {
            u64::from_le_bytes(self.0[off..off + 8].try_into().unwrap_or([0; 8]))
        }
    }
    let r = time::mach_absolute_time(&Bytes(&none), &mut c);
    out!(
        "K10Q ABS_NONE {}",
        r.err().and_then(|e| e.unsupported()).unwrap_or("served")
    );
    unsupported(&r);

    // Entropy.
    let rng = id.has(tirol_commpage::caps::Feat::Rng);
    out!("K10Q RNG {}", if rng { "present" } else { "absent" });
    for size in [0usize, 1, 32, 256, 257] {
        let mut got = [0u8; 256];
        let mut n = 0;
        let r = entropy::getentropy(&mut Rndr, rng, size, |b| {
            got[..b.len()].copy_from_slice(b);
            n = b.len();
            Ok(())
        });
        match &r {
            Ok(()) => {
                // Count distinct byte values: 256 random bytes with < 64 distinct is not random.
                let mut seen = [false; 256];
                for x in &got[..n] {
                    seen[*x as usize] = true;
                }
                let distinct = seen.iter().filter(|s| **s).count();
                out!(
                    "K10Q ENTROPY {} ok len={} distinct_ge_{}={}",
                    size,
                    n,
                    size.min(256) / 4,
                    distinct >= size / 4
                );
            }
            Err(Fail::Errno(e)) => out!("K10Q ENTROPY {} errno={}", size, e),
            Err(Fail::Unsupported { what, errno }) => {
                out!("K10Q ENTROPY {} errno={} {}", size, errno, what)
            }
        }
        unsupported(&r);
    }
    let r = entropy::getentropy(&mut Rndr, rng, 16, |_| Err(()));
    match r {
        Err(Fail::Errno(e)) => out!("K10Q ENTROPY fault errno={}", e),
        Err(Fail::Unsupported { what, errno }) => {
            out!("K10Q ENTROPY fault errno={} {}", errno, what)
        }
        Ok(()) => out!("K10Q ENTROPY fault ok"),
    }
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    let _ = entropy::getentropy(&mut Rndr, rng, 32, |x| {
        a.copy_from_slice(x);
        Ok(())
    });
    let _ = entropy::getentropy(&mut Rndr, rng, 32, |x| {
        b.copy_from_slice(x);
        Ok(())
    });
    if rng {
        out!("K10Q ENTROPY repeat_differs={}", a != b);
    }

    // Sysctls: every name K10 answers, the F02 names it delegates, explicit refusals.
    let ctx = Ctx {
        id,
        usrstack: USRSTACK_STUB,
        boottime_usec: boot,
    };
    let base = tirol_vmapi::platform::Platform {
        page_shift: 14,
        dcache_line: 4 << ((ctr >> 16) & 0xf),
        ncpu,
        memsize,
        counter_hz: hz,
    };
    let mut name = [0u8; 64];
    sysctl::names(|p, leaf| {
        let n = p.len() + leaf.len();
        name[..p.len()].copy_from_slice(p.as_bytes());
        name[p.len()..n].copy_from_slice(leaf.as_bytes());
        let s = core::str::from_utf8(&name[..n]).unwrap_or("?");
        show(s, &sysctl::by_name(s, &ctx, &base));
    });
    for s in [
        "hw.ncpu",
        "hw.activecpu",
        "hw.logicalcpu_max",
        "hw.pagesize",
        "hw.memsize",
        "hw.tbfrequency",
        "hw.machine",
        "hw.optional.arm.caps",
        "hw.optional.arm.FEAT_NOPE",
        "kern.osproductversion",
    ] {
        show(s, &sysctl::by_name(s, &ctx, &base));
    }
    out!("K10Q END");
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
    out!("K10Q RUST_PANIC");
    out!("K10Q END");
    halt();
}
