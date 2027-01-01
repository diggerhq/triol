//! QEMU virt harness: MMU off (VA = PA), EL1, one vCPU, no interrupts. Entry and linker script
//! are M01's (`drivers/virtio-gpu/src/entry.S`, `link.ld`).
//!
//! Serial protocol (ASCII, LF), host grader in `readback.py`:
//!   RB BOOT / RB TRANSPORT mmio|pci / RB DISPLAY <w>x<h>
//!   RB CHECKPOINT <name>   frame complete on the host; the guest now waits for one byte on
//!                          the PL011 receiver (the host's ack after its screendump)
//!   RB DONE | RB FAIL <what> | RB PANIC <what>
use crate::scene::{Checkpoint, BACKGROUND, CHECKPOINTS, H, STALE, W};
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio_gpu::gpu::{DmaArea, Error, Gpu, Surface};
use tirol_virtio_gpu::pci::{self, Ecam, Window};
use tirol_virtio_gpu::proto::{MemEntry, Rect};
use tirol_virtio_gpu::transport::{MmioTransport, PciTransport, PhysIo, Transport};

global_asm!(include_str!("../../../../drivers/virtio-gpu/src/entry.S"));

const UART: usize = 0x0900_0000;
const UART_DR: usize = UART;
const UART_FR: usize = UART + 0x18;
const FR_RXFE: u32 = 1 << 4;
const FR_TXFF: u32 = 1 << 5;
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const VIRTIO_GPU: u32 = 16;
/// QEMU virt with `highmem=off`: low ECAM and the 32-bit PCI memory window.
const ECAM: u64 = 0x3f00_0000;
const PCI_MEM: (u64, u64) = (0x1000_0000, 0x3eff_0000);
const FB_BYTES: usize = (W * H * 4) as usize;
const RES: u32 = 1;

#[repr(C, align(4096))]
struct Fb([u8; FB_BYTES]);

static mut DMA: DmaArea = DmaArea::new();
static mut FB: Fb = Fb([0; FB_BYTES]);

struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt has a PL011 at UART; FR and DR are 32-bit MMIO registers.
            unsafe {
                while read_volatile(UART_FR as *const u32) & FR_TXFF != 0 {}
                write_volatile(UART_DR as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

macro_rules! say {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

/// Blocks until the host sends one byte.
fn wait_ack() {
    // SAFETY: PL011 FR and DR as above; reading DR pops one received byte.
    unsafe {
        while read_volatile(UART_FR as *const u32) & FR_RXFE != 0 {}
        let _ = read_volatile(UART_DR as *const u32);
    }
}

fn power_off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF through the HVC conduit QEMU virt advertises at EL1.
    unsafe { asm!("hvc #0", in("x0") 0x8400_0008u64, options(nostack)) };
    loop {
        // SAFETY: nothing left to do.
        unsafe { asm!("wfe", options(nostack, nomem)) }
    }
}

fn fail(what: &str, e: Error) -> ! {
    say!("RB FAIL {what} {e:?}");
    power_off()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    say!("RB PANIC {info}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_exception(esr: u64, elr: u64, far: u64) -> ! {
    say!("RB PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}");
    power_off()
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    say!("RB BOOT");
    let dma = addr_of_mut!(DMA);
    for slot in 0..VIRTIO_SLOTS {
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes here; only user.
        let mut regs = unsafe { Mmio::new(VIRTIO_BASE + slot * VIRTIO_STRIDE) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) != VIRTIO_GPU {
            continue;
        }
        let t = match MmioTransport::new(regs) {
            Ok(t) => t,
            Err(e) => {
                say!("RB FAIL transport mmio {e:?}");
                power_off()
            }
        };
        say!("RB TRANSPORT mmio");
        // SAFETY: the static DMA area is identity mapped (MMU off) and used only by this driver.
        match unsafe { Gpu::init(t, dma, dma as u64, 0) } {
            Ok(g) => run(g),
            Err(e) => fail("init", e),
        }
    }
    let mut win = Window {
        next: PCI_MEM.0,
        end: PCI_MEM.1,
    };
    match pci::probe(&mut Ecam { base: ECAM }, VIRTIO_GPU as u16, &mut win) {
        Ok((_, l)) => {
            say!("RB TRANSPORT pci");
            let t = PciTransport::new(PhysIo, l);
            // SAFETY: as above.
            match unsafe { Gpu::init(t, dma, dma as u64, 0) } {
                Ok(g) => run(g),
                Err(e) => fail("init", e),
            }
        }
        Err(e) => {
            say!("RB FAIL no virtio-gpu {e:?}");
            power_off()
        }
    }
}

fn draw(fb: *mut u8, c: &Checkpoint) {
    fill(fb, 0, 0, W, H, BACKGROUND);
    for it in c.items {
        fill(fb, it.r.x, it.r.y, it.r.w, it.r.h, it.rgb);
    }
}

fn fill(fb: *mut u8, x: u32, y: u32, w: u32, h: u32, rgb: u32) {
    // B8G8R8X8 in memory order.
    let px = [rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 0xff];
    for yy in y..(y + h).min(H) {
        for xx in x..(x + w).min(W) {
            let o = ((yy * W + xx) * 4) as usize;
            // SAFETY: xx < W and yy < H, so o + 4 <= FB_BYTES.
            unsafe { write_volatile(fb.add(o).cast::<[u8; 4]>(), px) };
        }
    }
}

fn push<T: Transport>(g: &mut Gpu<T>, r: Rect) {
    // The transfer offset is the byte offset of the rectangle's first pixel in the backing.
    let off = u64::from(r.y) * u64::from(W * 4) + u64::from(r.x) * 4;
    if let Err(e) = g.transfer_to_host_2d(RES, r, off) {
        fail("transfer", e)
    }
    if let Err(e) = g.flush(RES, r) {
        fail("flush", e)
    }
}

fn run<T: Transport>(mut g: Gpu<T>) -> ! {
    let m = match g.display_info() {
        Ok(m) => m[0],
        Err(e) => fail("display_info", e),
    };
    say!("RB DISPLAY {}x{}", m.r.w, m.r.h);
    if (m.r.w, m.r.h) != (W, H) {
        say!("RB FAIL display {}x{} want {W}x{H}", m.r.w, m.r.h);
        power_off()
    }
    let s = match Surface::new(W, H, W * 4) {
        Ok(s) => s,
        Err(e) => fail("surface", e),
    };
    let fb = addr_of_mut!(FB).cast::<u8>();
    let backing = MemEntry {
        addr: fb as u64,
        len: FB_BYTES as u32,
    };
    for (i, c) in CHECKPOINTS.iter().enumerate() {
        draw(fb, c);
        if i == 0 {
            if let Err(e) = g.scanout_2d(0, RES, &s, backing) {
                fail("scanout", e)
            }
        } else {
            for &(name, d) in c.damage.unwrap_or(&[]) {
                if cfg!(feature = "stale-rect") && (c.name, name) == STALE {
                    continue;
                }
                let r = Rect {
                    x: d.x,
                    y: d.y,
                    w: d.w,
                    h: d.h,
                };
                push(&mut g, r);
            }
        }
        say!("RB CHECKPOINT {}", c.name);
        wait_ack();
    }
    say!("RB DONE");
    power_off()
}
