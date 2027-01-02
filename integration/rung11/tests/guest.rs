//! EL1 display fixture only. No client, compositor, or user task.
#![no_std]
#![no_main]

use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID};
use tirol_virtio_gpu::{
    gpu::{DmaArea, Gpu, Surface},
    proto::MemEntry,
    transport::MmioTransport,
};

core::arch::global_asm!(include_str!("../../../drivers/virtio-gpu/src/entry.S"));
static mut DMA: DmaArea = DmaArea::new();
static mut FRAME: [u32; 800 * 600] = [0; 800 * 600];

fn serial(bytes: &[u8]) {
    for b in bytes {
        // SAFETY: QEMU virt PL011, exclusively used by this single CPU.
        unsafe {
            while read_volatile(0x09000018 as *const u32) & 32 != 0 {}
            write_volatile(0x09000000 as *mut u32, u32::from(*b));
        }
    }
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[no_mangle]
extern "C" fn harness_exception() -> ! {
    serial(b"T0 PANIC fixture fault\n");
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    harness_exception()
}

#[no_mangle]
extern "C" fn harness_main() -> ! {
    serial(b"T0 BOOT 14\nT0 START 1\nT0 DATA 1 1 ");
    for i in 0..16 {
        // SAFETY: M01 link.ld excludes the A01 loader page from the image.
        let byte = unsafe { read_volatile((0x41000000 + i) as *const u8) };
        let hex = b"0123456789abcdef";
        serial(&[hex[(byte >> 4) as usize], hex[(byte & 15) as usize]]);
    }
    serial(b"\n");
    let regs = (0..32)
        // SAFETY: QEMU virt MMIO slots, no other drivers or interrupts.
        .map(|i| unsafe { Mmio::new(0x0a000000 + i * 512) })
        .find_map(|mut r| (r.read(DEVICE_ID) == 16).then_some(r))
        .unwrap();
    let transport = MmioTransport::new(regs).unwrap();
    let dma = addr_of_mut!(DMA);
    // SAFETY: identity mapped static DMA area owned by this single driver.
    let mut gpu = unsafe { Gpu::init(transport, dma, dma as u64, 0) }.unwrap();
    // SAFETY: only this CPU writes the static frame, before handing it to M01.
    let frame = unsafe { &mut *addr_of_mut!(FRAME) };
    frame.fill(0x1d2b36);
    // Q03-3 host output, never the golden. Blank control keeps the white surface.
    let rgba = include_bytes!(env!("RUNG11_RGBA"));
    assert_eq!(rgba.len(), 640 * 160 * 4);
    for (i, px) in rgba.chunks_exact(4).enumerate() {
        let rgb = u32::from_be_bytes([0, px[0], px[1], px[2]]);
        frame[(24 + i / 640) * 800 + 32 + i % 640] =
            if cfg!(feature = "blank") { 0xffffff } else { rgb };
    }
    let backing = MemEntry {
        addr: frame.as_ptr() as u64,
        len: 800 * 600 * 4,
    };
    let surface = Surface::new(800, 600, 3200).unwrap();
    gpu.scanout_2d(0, 1, &surface, backing).unwrap();
    serial(b"T0 EXIT 1 0\nT0 END\n");
    halt()
}
