//! QEMU virt boot checker: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! Finds the system image (TWV1 base volume) and the app bundle (TWV1 input volume) on
//! virtio-blk, verifies the whole volume digests, then every file of the system tree
//! against the manifest whose SHA-256 is compiled in (`TIROL_IMAGE_ROOT`), then the bundle.
//! Records on the PL011 (see README "Serial records"):
//!
//!   Z0 BOOT <version> <root>
//!   Z0 SYSTEM ok files=N links=N bytes=N usr-lib=N framework=N service=N shell=N
//!   Z0 BUNDLE ok <bundle-manifest-sha> exec=<path> bytes=N
//!   T0 UNSUPPORTED 1 app_launch
//!   Z0 FAIL <what> [detail]
//!   Z0 OFF
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_sysboot::{check_exec, verify, Fail, Kind, Summary, CLASS_NAMES, MANIFEST_MAX};
use tirol_virtio::blk::{Blk, DmaArea};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio::volume::{self, Kind as VKind};
use tirol_virtio::BlockIo;

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const MAX_BLK: usize = 2;
const VERSION: &str = env!("TIROL_IMAGE_VERSION");
const ROOT_HEX: &str = env!("TIROL_IMAGE_ROOT");

static mut AREAS: [DmaArea; MAX_BLK] = [DmaArea::new(), DmaArea::new()];
static mut MBUF: [u8; MANIFEST_MAX] = [0; MANIFEST_MAX];

struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt has a PL011 at UART; FR (0x18) and DR are 32-bit MMIO.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

struct Hex<'a>(&'a [u8]);
impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Manifest paths are checked ASCII; anything else prints as '?'.
struct Ascii<'a>(&'a [u8]);
impl fmt::Display for Ascii<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &c in self.0 {
            f.write_char(if (0x21..0x7f).contains(&c) {
                c as char
            } else {
                '?'
            })?;
        }
        Ok(())
    }
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn fail(what: &str, detail: fmt::Arguments<'_>) -> ! {
    say!("Z0 FAIL {what} {detail}");
    say!("Z0 OFF");
    power_off()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    fail("panic", format_args!("-"))
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    fail(
        "exception",
        format_args!("esr={esr:#x} elr={elr:#x} far={far:#x}"),
    )
}

fn root() -> [u8; 32] {
    let h = ROOT_HEX.as_bytes();
    let mut r = [0u8; 32];
    let v = |c: u8| if c <= b'9' { c - b'0' } else { c - b'a' + 10 };
    for (i, o) in r.iter_mut().enumerate() {
        *o = v(h[2 * i]) << 4 | v(h[2 * i + 1]);
    }
    r
}

fn report(what: &str, e: Fail) -> ! {
    match e {
        Fail::File(i) => {
            // SAFETY: single-threaded; `verify` has returned, so MBUF is no longer borrowed.
            let m = unsafe { &*core::ptr::addr_of!(MBUF) };
            match tirol_sysboot::entry_path(m, i) {
                Some(p) => fail(what, format_args!("file {}", Ascii(p))),
                None => fail(what, format_args!("file #{i}")),
            }
        }
        Fail::Missing(c) => fail(what, format_args!("missing {c}")),
        other => fail(what, format_args!("{other:?}")),
    }
}

fn check(b: &mut Blk<Mmio>, kind: Kind, anchor: Option<&[u8; 32]>) -> Result<Summary, Fail> {
    // Whole-volume digest first (catches raw corruption), then the per-file manifest.
    let v = volume::open(b, true)?;
    // SAFETY: single-threaded harness; MBUF is only borrowed here, one call at a time.
    let buf = unsafe { &mut *addr_of_mut!(MBUF) };
    verify(b, &v, kind, anchor, buf)
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("Z0 BOOT {VERSION} {ROOT_HEX}");
    let (mut sys, mut app) = (None, None);
    let mut n = 0;
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        if n == MAX_BLK {
            fail("devices", format_args!("too-many"));
        }
        // SAFETY: one static area per device, identity-mapped (MMU off), used only by it.
        let area = unsafe { addr_of_mut!(AREAS[n]) };
        n += 1;
        let mut b = match unsafe { Blk::init(regs, area, area as u64) } {
            Ok(b) => b,
            Err(e) => fail("devices", format_args!("slot={slot} {e:?}")),
        };
        if !b.read_only() {
            fail("devices", format_args!("slot={slot} writable"));
        }
        match volume::open(&mut b, false) {
            Ok(v) if v.kind == VKind::Base && sys.is_none() => sys = Some(b),
            Ok(v) if v.kind == VKind::Input && app.is_none() => app = Some(b),
            Ok(v) => fail("devices", format_args!("slot={slot} role {:?}", v.kind)),
            Err(e) => fail("volume", format_args!("slot={slot} {e:?}")),
        }
    }
    let Some(mut sys) = sys else {
        fail("devices", format_args!("no-system-image"))
    };
    let s = match check(&mut sys, Kind::System, Some(&root())) {
        Ok(s) => s,
        Err(e) => report("system", e),
    };
    let _ = write!(
        Console,
        "Z0 SYSTEM ok files={} links={} bytes={}",
        s.files, s.links, s.bytes
    );
    for (i, c) in s.classes.iter().enumerate() {
        let _ = write!(Console, " {}={c}", CLASS_NAMES[i]);
    }
    say!("");
    let Some(mut app) = app else {
        say!("Z0 BUNDLE none");
        say!("Z0 OFF");
        power_off()
    };
    let a = match check(&mut app, Kind::Bundle, None) {
        Ok(a) => a,
        Err(e) => report("bundle", e),
    };
    let exec = a.exec.expect("bundle summary has exec");
    if let Err(e) = check_exec(&a.exec_head, a.exec_len) {
        fail("bundle", format_args!("exec {exec:?} {e:?}"));
    }
    say!(
        "Z0 BUNDLE ok {} exec={exec:?} bytes={}",
        Hex(&a.root),
        a.bytes
    );
    // No Mach-O launcher is linked into this image yet (C05/C06/L02 are separate tickets):
    // the entry point is reported, never faked.
    say!("T0 UNSUPPORTED 1 app_launch");
    say!("Z0 OFF");
    power_off()
}
