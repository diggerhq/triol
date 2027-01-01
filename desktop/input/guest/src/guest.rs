//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, interrupts masked.
//!
//! Input page (0x41000000, loaded by tools/drive.py): 16-byte T0 challenge, then at +0x10 a
//! little-endian u32 layout number (1 us, 2 de, 3 jp). Brings up every virtio-input device,
//! prints `T0 START 1` (drive.py starts injecting on it) and the challenge, then one
//! `T0 DATA 1 <n> <hex>` per NSEvent record (the `encode` line), `T0 UNSUPPORTED 1 ev_<t>_<c>`
//! for input with no macOS equivalent, and ends on the F24 marker.
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_input::encode::encode;
use tirol_input::evdev::Event;
use tirol_input::virtio_input::{DmaArea, VirtioInput};
use tirol_input::{layout::Layout, DeviceKind, Input, Output, LAYOUTS};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};

global_asm!(include_str!("../../../../drivers/virtio/src/entry.S"));

const UART: usize = 0x0900_0000;
const INPUT_PAGE: usize = 0x4100_0000;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const MAX_DEV: usize = 4;

static mut AREAS: [DmaArea; MAX_DEV] = [
    DmaArea::new(),
    DmaArea::new(),
    DmaArea::new(),
    DmaArea::new(),
];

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
    say!("T0 PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("T0 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

fn data(n: &mut u32, bytes: &[u8]) {
    let _ = write!(Console, "T0 DATA 1 {n} ");
    for b in bytes {
        let _ = write!(Console, "{b:02x}");
    }
    say!("");
    *n += 1;
}

fn fault(what: &str) -> ! {
    say!("T0 FAULT 1 {what}");
    say!("T0 CLEAN 0 0");
    say!("T0 END");
    power_off()
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("T0 BOOT 14");
    // SAFETY: drive.py loads the challenge and the layout number at INPUT_PAGE.
    let (challenge, layout) = unsafe {
        (
            read_volatile(INPUT_PAGE as *const [u8; 16]),
            read_volatile((INPUT_PAGE + 0x10) as *const u32),
        )
    };
    let layout: &'static Layout = match layout {
        1..=3 => &LAYOUTS[layout as usize - 1],
        _ => &LAYOUTS[0],
    };
    let mut devs: [Option<VirtioInput<Mmio>>; MAX_DEV] = [None, None, None, None];
    let mut n = 0;
    for slot in 0..VIRTIO_SLOTS {
        let base = VIRTIO_BASE + slot * VIRTIO_STRIDE;
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; the harness is
        // their only user.
        let mut regs = unsafe { Mmio::new(base) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) == 0 {
            continue;
        }
        if n == MAX_DEV {
            fault("DEV_TOO_MANY");
        }
        // SAFETY: one static area per device, identity-mapped (MMU off), used only by it.
        let area = unsafe { addr_of_mut!(AREAS[n]) };
        match unsafe { VirtioInput::init(regs, area, area as u64) } {
            Ok(d) => {
                devs[n] = Some(d);
                n += 1;
            }
            Err(_) => fault("DEV_INIT"),
        }
    }
    if n == 0 {
        fault("DEV_NONE");
    }
    let mut input = Input::new(layout);
    for d in devs.iter().flatten() {
        match d.kind {
            DeviceKind::Tablet => {
                input.tablet_x = d.abs_x;
                input.tablet_y = d.abs_y;
            }
            DeviceKind::Touch => input.touch.set_ranges(d.abs_x, d.abs_y),
            _ => {}
        }
    }
    say!("T0 START 1");
    let mut seq = 1;
    data(&mut seq, &challenge);
    let mut done = false;
    while !done {
        for d in devs.iter_mut().flatten() {
            let ev: Event = match d.poll() {
                Ok(Some(ev)) => ev,
                Ok(None) => continue,
                Err(_) => fault("DEV_PROTOCOL"),
            };
            if cfg!(feature = "raw") {
                let mut l = tirol_input::encode::Line::new();
                let _ = write!(
                    l,
                    "ev {:?} {} {} {}",
                    d.kind, ev.kind, ev.code, ev.value
                );
                data(&mut seq, l.as_bytes());
                if ev.kind == 1 && ev.code == tirol_input::keys::END_MARKER {
                    done = true;
                }
                continue;
            }
            input.feed(d.kind, ev, &mut |o| match o {
                Output::Event(e) => data(&mut seq, encode(&e).as_bytes()),
                Output::Unsupported(t, c) => say!("T0 UNSUPPORTED 1 ev_{t}_{c}"),
                Output::End => done = true,
            });
        }
    }
    say!("T0 EXIT 1 0");
    say!("T0 CLEAN 0 0");
    say!("T0 END");
    power_off()
}
