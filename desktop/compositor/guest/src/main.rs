#![no_std]
#![no_main]

//! X01 guest harness. It boots on A01's path (same entry, link script and
//! `tirol_boot` checks) and places an 800x600 XRGB8888 framebuffer (stride
//! 3200) at the first free page of A01's plan, as V01 does. The X01 compositor
//! renders only its damage straight into that memory.
//!
//! Scanout: when QEMU offers a virtio-gpu on virtio-mmio, the framebuffer is
//! the backing of an M01 2D resource on scanout 0, and after each frame only
//! the painted (damaged) rectangles are transferred to the host and flushed.
//! Otherwise V01's ramfb shows the framebuffer directly.
//!
//! The Wayland client is the in-memory script (`tirol_compositor::script`)
//! until the guest runtime can run a real one.
//!
//! Serial record: TIROL BOOT, TIROL DISPLAY {VIRTIO-GPU|RAMFB} 800X600, the
//! compositor and client log, then `X01 GUEST DONE` or `TIROL FAIL X01 <reason>`.

extern crate alloc;

use alloc::boxed::Box;

use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicUsize, Ordering};

use tirol_boot::{is_pl011, parse_virt, plan, supports_16k, CpuFeatures, ImageSpans, Span};
use tirol_boot::{DTB_CAP, PAGE, RAM_BASE, UART_BASE};
use tirol_bootscreen::{dma_write_control, find_file, ramfb_config, DMA_ERROR, FB_BYTES};
use tirol_bootscreen::{FW_CFG_FILE_DIR, FW_CFG_ID, FW_CFG_ID_DMA, FW_CFG_SIGNATURE, RAMFB_FILE};
use tirol_bootscreen::{HEIGHT, WIDTH};
use tirol_compositor::fb::FrameBuffer;
use tirol_compositor::scene::Compositor;
use tirol_compositor::script::{run_scene, ScriptMemory};
use tirol_compositor::server::Server;
use tirol_virtio::mmio::{Mmio, Regs, DEVICE_ID, MAGIC, MAGIC_VALUE};
use tirol_virtio_gpu::gpu::{DmaArea, Gpu, Surface};
use tirol_virtio_gpu::proto::{MemEntry, Rect as GpuRect};
use tirol_virtio_gpu::transport::MmioTransport;

global_asm!(include_str!("../../../../kernel/boot/src/entry.S"));

/// QEMU virt fw_cfg MMIO window, as in V01.
const FW_CFG: u64 = 0x0902_0000;
/// Heap for the compositor (textures, protocol state, client pools).
const HEAP_BYTES: u64 = 16 << 20;
const SCALE: i32 = 2;
const BACKGROUND: u32 = 0x1d2b36;
/// QEMU virt's virtio-mmio windows (as in M01's harness).
const VIRTIO_BASE: usize = 0x0a00_0000;
const VIRTIO_STRIDE: usize = 0x200;
const VIRTIO_SLOTS: usize = 32;
const VIRTIO_GPU: u32 = 16;
/// The virtio-gpu 2D resource that scans out the framebuffer.
const RESOURCE: u32 = 1;

/// The M01 control queue and its message buffers (identity mapped, MMU off).
static mut GPU_DMA: DmaArea = DmaArea::new();

extern "C" {
    static __kernel_start: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
}

/// Bump allocator over one range of `BootInfo.free`; frees are ignored. The
/// run is bounded (one scripted client), so the heap only grows.
struct Bump {
    next: AtomicUsize,
    end: AtomicUsize,
}

// SAFETY: single vCPU with interrupts masked; the atomics make each
// allocation a plain read-modify-write. Returned blocks never overlap because
// `next` only moves forward, and null is returned when the range is used up.
unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let start = (self.next.load(Ordering::Relaxed) + l.align() - 1) & !(l.align() - 1);
        match start.checked_add(l.size()) {
            Some(end) if end <= self.end.load(Ordering::Relaxed) && start != 0 => {
                self.next.store(end, Ordering::Relaxed);
                start as *mut u8
            }
            _ => core::ptr::null_mut(),
        }
    }
    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}

#[global_allocator]
static HEAP: Bump = Bump {
    next: AtomicUsize::new(0),
    end: AtomicUsize::new(0),
};

struct Uart;

impl Write for Uart {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for byte in value.bytes() {
            // SAFETY: PL011 FR and DR at UART_BASE, 32-bit MMIO (A01 contract).
            unsafe {
                while read_volatile((UART_BASE + 0x18) as *const u32) & (1 << 5) != 0 {
                    core::hint::spin_loop();
                }
                write_volatile(UART_BASE as *mut u32, u32::from(byte));
            }
        }
        Ok(())
    }
}

fn halt() -> ! {
    loop {
        // SAFETY: no interrupt sources are enabled; the host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn fail(reason: &str) -> ! {
    let _ = writeln!(Uart, "TIROL FAIL X01 {reason}");
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let _ = Uart.write_str("TIROL PANIC\n");
    halt()
}

#[no_mangle]
extern "C" fn boot_fault() -> ! {
    let _ = Uart.write_str("TIROL FAIL EXCEPTION\n");
    halt()
}

// fw_cfg access, the same register protocol as V01's main.rs.
fn cfg_select(key: u16) {
    // SAFETY: 16-bit big-endian selector register of the fw_cfg window.
    unsafe { write_volatile((FW_CFG + 8) as *mut u16, key.to_be()) }
}

fn cfg_byte() -> u8 {
    // SAFETY: byte read of the fw_cfg data register; advances the item offset.
    unsafe { read_volatile(FW_CFG as *const u8) }
}

fn cfg_read<const N: usize>(key: u16) -> [u8; N] {
    cfg_select(key);
    let mut out = [0u8; N];
    out.iter_mut().for_each(|b| *b = cfg_byte());
    out
}

#[repr(C, align(16))]
struct DmaAccess {
    control: u32,
    length: u32,
    address: u64,
}

fn cfg_dma_write(key: u16, data: &[u8]) -> bool {
    let access = DmaAccess {
        control: dma_write_control(key).to_be(),
        length: (data.len() as u32).to_be(),
        address: (data.as_ptr() as u64).to_be(),
    };
    let desc = core::ptr::addr_of!(access) as u64;
    // SAFETY: MMU off, so pointers are physical. `access` and `data` outlive
    // the transfer, which QEMU finishes before clearing `control`; we poll it
    // with volatile reads. Writing the low word at +20 starts the transfer.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
        write_volatile((FW_CFG + 16) as *mut u32, ((desc >> 32) as u32).to_be());
        write_volatile((FW_CFG + 20) as *mut u32, (desc as u32).to_be());
        loop {
            let c = u32::from_be(read_volatile(core::ptr::addr_of!(access.control)));
            if c & DMA_ERROR != 0 {
                return false;
            }
            if c == 0 {
                return true;
            }
            core::hint::spin_loop();
        }
    }
}

fn console_ids() -> [u32; 8] {
    let mut ids = [0u32; 8];
    for (i, id) in ids.iter_mut().enumerate() {
        // SAFETY: as in A01: a 4 KiB PL011 window at UART_BASE; read-only ID registers.
        *id = unsafe { read_volatile((UART_BASE + 0xfe0 + 4 * i as u64) as *const u32) };
    }
    ids
}

/// Finds a virtio-gpu among QEMU virt's virtio-mmio windows and initialises
/// M01's driver on it (2D only: no features beyond VERSION_1).
fn probe_gpu() -> Option<Gpu<MmioTransport<Mmio>>> {
    for slot in 0..VIRTIO_SLOTS {
        // SAFETY: QEMU virt maps 32 virtio-mmio windows of 0x200 bytes at
        // VIRTIO_BASE; this harness is their only user.
        let mut regs = unsafe { Mmio::new(VIRTIO_BASE + slot * VIRTIO_STRIDE) };
        if regs.read(MAGIC) != MAGIC_VALUE || regs.read(DEVICE_ID) != VIRTIO_GPU {
            continue;
        }
        let t = match MmioTransport::new(regs) {
            Ok(t) => t,
            Err(e) => gpu_fail("transport", &e),
        };
        let dma = core::ptr::addr_of_mut!(GPU_DMA);
        // SAFETY: GPU_DMA is a static used only by this one driver, and with
        // the MMU off its address is its guest physical address.
        return match unsafe { Gpu::init(t, dma, dma as u64, 0) } {
            Ok(g) => Some(g),
            Err(e) => gpu_fail("init", &e),
        };
    }
    None
}

fn gpu_fail(what: &str, e: &dyn fmt::Debug) -> ! {
    let _ = writeln!(Uart, "TIROL FAIL X01 GPU {what} {e:?}");
    halt()
}

/// Where the framebuffer is shown.
enum Display {
    Ramfb,
    Gpu(Box<Gpu<MmioTransport<Mmio>>>),
}

impl Display {
    /// Makes the host see the framebuffer's `painted` rectangles. ramfb reads
    /// guest memory directly; virtio-gpu gets a transfer and a flush of each
    /// rectangle, so a region the compositor did not mark stays stale on the
    /// host.
    fn present(&mut self, painted: &[tirol_compositor::region::Rect], stride: i32) {
        let Display::Gpu(g) = self else { return };
        for r in painted {
            let rect = GpuRect {
                x: r.x as u32,
                y: r.y as u32,
                w: r.w as u32,
                h: r.h as u32,
            };
            let offset = (r.y as u64) * (stride as u64) + (r.x as u64) * 4;
            if let Err(e) = g.transfer_to_host_2d(RESOURCE, rect, offset) {
                gpu_fail("transfer", &e)
            }
            if let Err(e) = g.flush(RESOURCE, rect) {
                gpu_fail("flush", &e)
            }
        }
    }
}

#[no_mangle]
extern "C" fn boot() -> ! {
    let _ = Uart.write_str("TIROL BOOT\n");
    let current: u64;
    // SAFETY: the direct ELF boot path starts privileged.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) current, options(nomem, nostack)) }
    if current != 4 {
        fail("EL");
    }
    // SAFETY: as in A01: the first 2 MiB of RAM are reserved for QEMU's DTB.
    let dtb = unsafe { core::slice::from_raw_parts(RAM_BASE as *const u8, DTB_CAP) };
    let Some(facts) = parse_virt(dtb) else {
        fail("DTB")
    };
    if !is_pl011(console_ids()) {
        fail("CONSOLE");
    }
    let (midr, mmfr0, pfr0): (u64, u64, u64);
    // SAFETY: EL1 identification register reads with no side effects.
    unsafe {
        asm!("mrs {}, MIDR_EL1", out(reg) midr, options(nomem, nostack));
        asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) mmfr0, options(nomem, nostack));
        asm!("mrs {}, ID_AA64PFR0_EL1", out(reg) pfr0, options(nomem, nostack));
    }
    if !supports_16k(mmfr0) {
        fail("GRANULE");
    }
    // Linker-script symbols: only their addresses are taken.
    let spans = {
        let (start, bottom, top) = (
            core::ptr::addr_of!(__kernel_start) as u64,
            core::ptr::addr_of!(__stack_bottom) as u64,
            core::ptr::addr_of!(__stack_top) as u64,
        );
        ImageSpans {
            kernel: Span { start, end: bottom },
            stack: Span {
                start: bottom,
                end: top,
            },
        }
    };
    let info = match plan(&facts, &spans, 1, CpuFeatures { midr, mmfr0, pfr0 }) {
        Ok(info) => info,
        Err(e) => fail(e.name()),
    };

    let gpu = probe_gpu();
    let ramfb = if gpu.is_some() {
        None
    } else {
        if cfg_read::<4>(FW_CFG_SIGNATURE) != *b"QEMU"
            || u32::from_le_bytes(cfg_read::<4>(FW_CFG_ID)) & FW_CFG_ID_DMA == 0
        {
            fail("FWCFG");
        }
        cfg_select(FW_CFG_FILE_DIR);
        match find_file(cfg_byte, RAMFB_FILE) {
            Some((select, 28)) => Some(select),
            _ => fail("RAMFB"),
        }
    };

    // Framebuffer first (V01's placement), then the heap.
    let fb = (info.free.start + PAGE - 1) & !(PAGE - 1);
    let heap = (fb + FB_BYTES as u64 + PAGE - 1) & !(PAGE - 1);
    if heap
        .checked_add(HEAP_BYTES)
        .is_none_or(|end| end > info.free.end)
    {
        fail("FB_SPACE");
    }
    HEAP.next.store(heap as usize, Ordering::Relaxed);
    HEAP.end
        .store((heap + HEAP_BYTES) as usize, Ordering::Relaxed);
    // SAFETY: [fb, fb + FB_BYTES) lies in BootInfo.free, below the heap, and
    // is used by nothing else on this single vCPU; QEMU only reads it.
    let fbmem = unsafe { core::slice::from_raw_parts_mut(fb as *mut u8, FB_BYTES) };
    let (w, h) = (WIDTH as i32, HEIGHT as i32);
    let stride = w * 4;

    let mut server = Server::new(
        Compositor::new(w, h, SCALE, BACKGROUND),
        ScriptMemory::default(),
    );
    // First frame (the background), then show the live buffer.
    server.render(&mut FrameBuffer::new(fbmem, w, h, stride), 0);
    let mut display = match (gpu, ramfb) {
        (Some(mut g), _) => {
            let surface = match Surface::new(w as u32, h as u32, stride as u32) {
                Ok(s) => s,
                Err(e) => gpu_fail("surface", &e),
            };
            let backing = MemEntry {
                addr: fb,
                len: FB_BYTES as u32,
            };
            // Resource over the framebuffer, scanout 0, full first transfer.
            if let Err(e) = g.scanout_2d(0, RESOURCE, &surface, backing) {
                gpu_fail("scanout", &e)
            }
            let _ = writeln!(Uart, "TIROL DISPLAY VIRTIO-GPU {WIDTH}X{HEIGHT}");
            Display::Gpu(Box::new(g))
        }
        (None, Some(select)) => {
            if !cfg_dma_write(select, &ramfb_config(fb, w as u32, h as u32, stride as u32)) {
                fail("RAMFB_DMA");
            }
            let _ = writeln!(Uart, "TIROL DISPLAY RAMFB {WIDTH}X{HEIGHT}");
            Display::Ramfb
        }
        (None, None) => fail("DISPLAY"),
    };
    let _ = writeln!(Uart, "TIROL COMPOSITOR READY {w}x{h} scale {SCALE} guest");

    let mut frame = 0u32;
    let result = run_scene(&mut server, |s| {
        frame += 1;
        let painted = s.render(&mut FrameBuffer::new(fbmem, w, h, stride), frame);
        display.present(painted.rects(), stride);
        let b = painted.bounds();
        let _ = writeln!(
            Uart,
            "RENDER rects {} area {} bounds {},{} {}x{}",
            painted.rects().len(),
            painted.area(),
            b.x,
            b.y,
            b.w,
            b.h
        );
    });
    let (log, err) = match result {
        Ok(log) => (log, None),
        Err((log, e)) => (log, Some(e)),
    };
    for line in &log {
        let _ = writeln!(Uart, "{line}");
    }
    if let Some(e) = err {
        fail(&e);
    }
    // MMU and caches are off, so the stores are already visible to QEMU.
    // SAFETY: full-system barrier, no memory effects of its own.
    unsafe { asm!("dsb sy", options(nostack, preserves_flags)) }
    if let Display::Gpu(g) = &display {
        let _ = writeln!(
            Uart,
            "GPU commands {} device_errors {}",
            g.stats.commands, g.stats.device_errors
        );
    }
    let _ = Uart.write_str("X01 GUEST DONE\n");
    halt()
}
