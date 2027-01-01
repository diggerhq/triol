//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts.
//!
//! Scans the 32 virtio-mmio windows, brings up every block device, assigns roles from the
//! volume headers, runs the staged job and reports on the PL011. The host checker does not
//! trust these lines: it re-reads the scratch image itself.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_virtio::blk::{Blk, DmaArea};
use tirol_virtio::job::{Job, JobError};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio::volume::{self, Kind};
use tirol_virtio::BlockIo;

global_asm!(include_str!("entry.S"));

const UART: usize = 0x0900_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const MAX_BLK: usize = 3;

static mut AREAS: [DmaArea; MAX_BLK] = [DmaArea::new(), DmaArea::new(), DmaArea::new()];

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

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing else to do; the host stops QEMU if PSCI did not.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("F9 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("F9 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

fn put_trace(line: &[u8]) {
    let _ = Console.write_str("F9 OP ");
    for &c in line {
        let c = if (0x20..0x7f).contains(&c) { c } else { b'?' };
        let _ = Console.write_char(c as char);
    }
    let _ = Console.write_char('\n');
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("F9 BOOT");
    let mut devs: [Option<(usize, Blk<Mmio>)>; MAX_BLK] = [None, None, None];
    let mut n = 0;
    let mut failed = false;
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        if n == MAX_BLK {
            say!("F9 DEV {slot} error too-many");
            failed = true;
            continue;
        }
        // SAFETY: one static area per device, identity-mapped (MMU off), used only by it.
        let area = unsafe { addr_of_mut!(AREAS[n]) };
        match unsafe { Blk::init(regs, area, area as u64) } {
            Ok(b) => {
                devs[n] = Some((slot, b));
                n += 1;
            }
            Err(e) => {
                say!("F9 DEV {slot} error {e:?}");
                failed = true;
            }
        }
    }
    let (mut base, mut input, mut scratch) = (None, None, None);
    for d in devs.into_iter().flatten() {
        let (slot, mut b) = d;
        let kind = volume::open(&mut b, false);
        say!(
            "F9 DEV {slot} {kind} sectors={} ro={}",
            b.sectors(),
            b.read_only() as u8,
            kind = match kind {
                Ok(v) => match v.kind {
                    Kind::Base => "base",
                    Kind::Input => "input",
                    Kind::Scratch => "scratch",
                },
                Err(_) => "unknown",
            }
        );
        match kind {
            Ok(v) if v.kind == Kind::Base && base.is_none() => base = Some(b),
            Ok(v) if v.kind == Kind::Input && input.is_none() => input = Some(b),
            Ok(v) if v.kind == Kind::Scratch && scratch.is_none() => scratch = Some(b),
            Err(e) => {
                say!("F9 DEV {slot} volume {e:?}");
                failed = true;
            }
            _ => failed = true,
        }
    }
    let (Some(mut base), Some(mut input), Some(mut scratch)) = (base, input, scratch) else {
        say!("F9 JOB ERR roles");
        say!("F9 OFF");
        power_off()
    };
    if failed {
        say!("F9 JOB ERR devices");
        say!("F9 OFF");
        power_off()
    }
    let r = match Job::open(&mut base, &mut input, &mut scratch) {
        Ok(mut job) => job.run(put_trace),
        Err(e) => Err(e),
    };
    match r {
        Ok(d) => say!(
            "F9 JOB END status={} records={} resets={}",
            d.status,
            d.records,
            d.resets
        ),
        Err(JobError::Full) => say!("F9 JOB FULL"),
        Err(JobError::Crash) => say!("F9 JOB CRASH"),
        Err(e) => say!("F9 JOB ERR {e:?}"),
    }
    for (name, s) in [
        ("base", base.stats),
        ("input", input.stats),
        ("scratch", scratch.stats),
    ] {
        say!(
            "F9 STATS {name} requests={} recoveries={} errors={}",
            s.requests,
            s.recoveries,
            s.errors
        );
    }
    say!("F9 OFF");
    power_off()
}
