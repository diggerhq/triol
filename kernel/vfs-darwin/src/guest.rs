//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! Adapted from drivers/virtio/src/guest.rs (F09). Finds the one TWV1 input volume the host
//! staged from `vectors/`, runs each scenario script on its own fresh volume and prints every
//! result line as `K5 OUT <scenario> <line>`; unimplemented entry points print
//! `T0 UNSUPPORTED 1 <what>`. The host checker grades the lines (check.py).
//!
//! When the host also attaches a virtio-fs device (the opt-in share run, check_share.py),
//! the share is mounted at `/Volumes/<tag>` and `share.txt` runs on it as `K5 OUT share`.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_vfs_darwin::run::{run, Which};
use tirol_vfs_darwin::script::{Interp, Sink};
use tirol_vfs_darwin::share::{Share, ShareInterp};
use tirol_vfs_darwin::virtiofs::{FsArea, VirtioFs, DEVICE_FS};
use tirol_vfs_darwin::{Case, DarwinFs};
use tirol_virtio::blk::{Blk, DmaArea};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_BLOCK, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio::volume::{self, Kind};

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const SCRIPT_MAX: usize = 16 * 1024;

static mut AREA: DmaArea = DmaArea::new();
static mut SCRIPT: [u8; SCRIPT_MAX] = [0; SCRIPT_MAX];
// One static volume per scenario: each is a few hundred KiB, more than the 256 KiB stack.
static mut FS_OPS: DarwinFs = Which::Ops.fresh();
static mut FS_CI: DarwinFs = Which::CaseCi.fresh();
static mut FS_CS: DarwinFs = Which::CaseCs.fresh();
static mut FS_UNSUP: DarwinFs = Which::Unsup.fresh();
static mut INTERP: Interp = Interp::new();
static mut FS_AREA: FsArea = FsArea::new();
static mut SHARE_INTERP: ShareInterp = ShareInterp::new();

extern "C" {
    static __stack_bottom: u8;
}

const PAINT: u64 = 0x6b30_355f_7374_6b21;
const PAINT_WORDS: usize = (0x4_0000 - 0x4000) / 8; // all but the top 16 KiB

/// Paints the bottom of the stack; `stack_left` later counts untouched words.
fn paint_stack() {
    let b = core::ptr::addr_of!(__stack_bottom) as *mut u64;
    for i in 0..PAINT_WORDS {
        // SAFETY: the .stack section starts at __stack_bottom and is 256 KiB; the painted words
        // lie below this frame (the harness has just started, its frame is small).
        unsafe { write_volatile(b.add(i), PAINT) };
    }
}

/// Bytes at the bottom of the stack never written since `paint_stack` (0 means overflow risk).
fn stack_left() -> usize {
    let b = core::ptr::addr_of!(__stack_bottom) as *const u64;
    let mut n = 0;
    // SAFETY: reads within the painted range only.
    while n < PAINT_WORDS && unsafe { read_volatile(b.add(n)) } == PAINT {
        n += 1;
    }
    n * 8
}

struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            put(b);
        }
        Ok(())
    }
}

fn put(b: u8) {
    // SAFETY: QEMU virt has a PL011 at UART; FR (0x18) and DR are 32-bit MMIO.
    unsafe {
        while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
        write_volatile(UART as *mut u32, u32::from(b));
    }
}

macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn stop(why: &str) -> ! {
    say!("K5 ERR {why}");
    say!("K5 OFF");
    power_off()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("K5 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("K5 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

struct Serial {
    tag: &'static str,
}

impl Sink for Serial {
    fn line(&mut self, s: &[u8]) {
        let _ = write!(Console, "K5 OUT {} ", self.tag);
        for &c in s {
            // Script output is printable ASCII already (escaped as \xHH); guard anyway.
            put(if (0x20..0x7f).contains(&c) { c } else { b'?' });
        }
        put(b'\n');
    }
    fn unsupported(&mut self, what: &str) {
        say!("T0 UNSUPPORTED 1 {what}");
    }
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("K5 BOOT");
    paint_stack();
    let mut input = None;
    let mut share_dev = None;
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        if regs.read(DEVICE_ID) == DEVICE_FS {
            if share_dev.is_some() {
                stop("devices");
            }
            let area = addr_of_mut!(FS_AREA);
            // SAFETY: the one static virtio-fs area, identity-mapped, used only by this device.
            match unsafe { VirtioFs::init(regs, area, area as u64) } {
                Ok(f) => share_dev = Some(f),
                Err(_) => stop("virtiofs"),
            }
            continue;
        }
        if input.is_some() || regs.read(DEVICE_ID) != DEVICE_BLOCK {
            stop("devices");
        }
        let area = addr_of_mut!(AREA);
        // SAFETY: the one static DMA area, identity-mapped (MMU off), used only by this device.
        match unsafe { Blk::init(regs, area, area as u64) } {
            Ok(b) => input = Some(b),
            Err(_) => stop("blk"),
        }
    }
    let Some(mut dev) = input else {
        stop("no-device")
    };
    let vol = match volume::open(&mut dev, true) {
        Ok(v) if v.kind == Kind::Input => v,
        _ => stop("volume"),
    };
    let scenarios: [(Which, &str, &[u8], *mut DarwinFs); 4] = [
        (Which::Ops, "ops", b"ops.txt", addr_of_mut!(FS_OPS)),
        (
            Which::CaseCi,
            "case-ci",
            b"case-ci.txt",
            addr_of_mut!(FS_CI),
        ),
        (
            Which::CaseCs,
            "case-cs",
            b"case-cs.txt",
            addr_of_mut!(FS_CS),
        ),
        (Which::Unsup, "unsup", b"unsup.txt", addr_of_mut!(FS_UNSUP)),
    ];
    for (which, tag, name, fs) in scenarios {
        let e = match volume::find(&mut dev, &vol, name) {
            Ok(Some(e)) if e.len as usize <= SCRIPT_MAX => e,
            _ => stop("script"),
        };
        let len = e.len as usize;
        // SAFETY: single-threaded harness; SCRIPT, INTERP and each FS_* are only touched here,
        // one scenario at a time, and each FS_* is used exactly once.
        let (script, it, fs) = unsafe {
            let s = &mut *addr_of_mut!(SCRIPT);
            (s, &mut *addr_of_mut!(INTERP), &mut *fs)
        };
        if volume::read_at(&mut dev, &e, 0, &mut script[..len]).is_err() {
            stop("read");
        }
        *it = Interp::new();
        say!("K5 RUN {tag}");
        run(fs, it, which, &script[..len], &mut Serial { tag });
        say!("K5 END {tag}");
    }
    if let Some(fsdev) = share_dev {
        let e = match volume::find(&mut dev, &vol, b"share.txt") {
            Ok(Some(e)) if e.len as usize <= SCRIPT_MAX => e,
            _ => stop("share-script"),
        };
        let len = e.len as usize;
        // SAFETY: single-threaded; the scenarios above are done with SCRIPT, and SHARE_INTERP
        // is only touched here.
        let (script, it) =
            unsafe { (&mut *addr_of_mut!(SCRIPT), &mut *addr_of_mut!(SHARE_INTERP)) };
        if volume::read_at(&mut dev, &e, 0, &mut script[..len]).is_err() {
            stop("read");
        }
        let mut tag = [0u8; 36];
        let tl = fsdev.tag().len();
        tag[..tl].copy_from_slice(fsdev.tag());
        say!("K5 RUN share");
        match Share::mount(fsdev, &tag[..tl], Case::Insensitive) {
            Ok(mut sh) => it.run(&mut sh, &script[..len], &mut Serial { tag: "share" }),
            Err(_) => stop("mount"),
        }
        say!("K5 END share");
    }
    let left = stack_left();
    say!("K5 STACK untouched={left}");
    if left == 0 {
        stop("stack");
    }
    say!("K5 OFF");
    power_off()
}
