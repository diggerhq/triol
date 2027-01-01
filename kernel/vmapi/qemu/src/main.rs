//! Standalone QEMU probe for kernel/vmapi (F02). MMU off, EL1, QEMU virt.
//!
//! Measures the guest's own platform values (granule support, cache line, counter frequency,
//! CPUs and RAM from the device tree, RTC), derives `Platform`, the clock and the sysctl table
//! from them, and drives the VM calls against the A06 model over a RAM buffer.
//! Lines starting `F02Q MEASURED` vary by host and run; every other `F02Q` line is compared.
//! This is not the Tirol kernel and applies no page tables (that is B01's evidence).
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

use tirol_vmapi::clock::{Clock, Counter, WallAnchor};
use tirol_vmapi::layout::MACOS_ARM64_16K as PROF;
use tirol_vmapi::platform::{Platform, Raw};
use tirol_vmapi::sysctl::{self, Value};
use tirol_vmapi::tirol_memory::{Action, FrameAllocator, Granule, HwSink, Perm, SliceMemory};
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

#[derive(Default)]
struct Count {
    maps: u32,
    protects: u32,
    unmaps: u32,
    released: u32,
    sync: u32,
    other: u32,
}
impl HwSink for Count {
    fn push(&mut self, a: Action) {
        match a {
            Action::Map { .. } => self.maps += 1,
            Action::Protect { .. } => self.protects += 1,
            Action::Unmap { .. } => self.unmaps += 1,
            Action::FrameReleased { .. } => self.released += 1,
            Action::SyncInstructions { .. } => self.sync += 1,
            _ => self.other += 1,
        }
    }
}

const FRAMES: usize = 32;
const PAGE: u64 = 16 * 1024;

#[repr(C, align(16384))]
struct Ram([u8; FRAMES * PAGE as usize]);
static mut RAM: Ram = Ram([0; FRAMES * PAGE as usize]);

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
    // SAFETY: single-threaded probe; RAM is only reached through this one slice.
    let ram: &mut [u8] = unsafe { &mut (*addr_of_mut!(RAM)).0 };
    let base = ram.as_ptr() as u64;
    let mut mem = SliceMemory::new(base, ram).unwrap();
    let mut fr =
        FrameAllocator::<FRAMES>::new(Granule::K16, base, FRAMES as u64 * PAGE, &[]).unwrap();
    let mut hw = Count::default();
    let mut vm: Vm<64> = Vm::new(&mut fr, 1, PROF).unwrap();
    macro_rules! env {
        () => {
            Env {
                frames: &mut fr,
                mem: &mut mem,
                hw: &mut hw,
            }
        };
    }
    const ANON: i32 = MAP_ANON | MAP_PRIVATE;
    const RW: i32 = PROT_READ | PROT_WRITE;
    let a = vm.mmap(env!(), 0, 3 * PAGE, RW, ANON, -1, 0);
    show("mmap_anon", a);
    let a = a.unwrap();
    let mut z = [0xffu8; 16];
    vm.space().copy_in(&mem, a + PAGE, &mut z).unwrap();
    out!(
        "F02Q VM zero_fill {}",
        if z == [0; 16] { "ok" } else { "BAD" }
    );
    show("mprotect_r", vm.mprotect(&mut hw, a, PAGE, PROT_READ));
    let denied = vm.space().copy_out(&mut mem, a, b"x").is_err();
    out!(
        "F02Q VM write_after_r {}",
        if denied { "denied" } else { "ALLOWED" }
    );
    show(
        "mprotect_rx_anon",
        vm.mprotect(&mut hw, a, PAGE, PROT_READ | PROT_EXEC),
    );
    show(
        "mprotect_hole",
        vm.mprotect(&mut hw, a, 4 * PAGE, PROT_READ),
    );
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
    show(
        "mmap_hint_commpage",
        vm.mmap(env!(), cp - PAGE, 2 * PAGE, RW, ANON, -1, 0),
    );
    vm.install(env!(), 0x1_0000_0000, PAGE, Perm::RX, Perm::RX, Kind::Image)
        .unwrap();
    show(
        "mmap_fixed_over_image",
        vm.mmap(env!(), 0x1_0000_0000, PAGE, RW, ANON | MAP_FIXED, -1, 0),
    );
    show(
        "mprotect_image_rw",
        vm.mprotect(&mut hw, 0x1_0000_0000, PAGE, RW),
    );
    show(
        "mmap_fixed_replace",
        vm.mmap(env!(), a + PAGE, PAGE, RW, ANON | MAP_FIXED, -1, 0),
    );
    show("munmap_hole_span", vm.munmap(env!(), a - PAGE, 5 * PAGE));
    show("munmap_image", vm.munmap(env!(), 0x1_0000_0000, PAGE));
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
    out!(
        "F02Q VM actions map={} protect={} unmap={} released={} sync={} other={} total={}",
        hw.maps,
        hw.protects,
        hw.unmaps,
        hw.released,
        hw.sync,
        hw.other,
        s.hw_actions
    );
    // Timing: 256 map/unmap cycles of one page, in counter ticks.
    let t0 = sysreg!("cntvct_el0");
    for _ in 0..256 {
        let p = vm.mmap(env!(), 0, PAGE, RW, ANON, -1, 0).unwrap();
        vm.munmap(env!(), p, PAGE).unwrap();
    }
    let t1 = sysreg!("cntvct_el0");
    out!("F02Q MEASURED vm_map_unmap_256 ticks={}", t1 - t0);
    vm.destroy(&mut fr, &mut hw).unwrap();
    out!("F02Q VM destroy live_frames={}", fr.live_frames());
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
