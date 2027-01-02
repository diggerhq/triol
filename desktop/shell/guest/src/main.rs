#![no_std]
#![no_main]

//! X03 guest harness. It boots on A01's path (same entry, link script and
//! `tirol_boot` checks), shows an 800x600 XRGB8888 framebuffer through V01's
//! ramfb, and runs the X03 shell over the replay script the runner loaded at
//! A01's input page: 16 challenge bytes, then the v0 input script
//! (`tirol_shell::input`).
//!
//! The windows belong to the X01 stand-in host (`tests/x01_stub`), because X01
//! has no window-management hooks yet; see the README's Stubs section.
//!
//! Serial: `T0 BOOT 14`, then only T0 v0 records. At each checkpoint the frame
//! is rendered before its record is sent, then the guest waits for one byte on
//! the PL011 receiver so the runner can take its screendump first.

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicUsize, Ordering};

use tirol_boot::{is_pl011, parse_virt, plan, supports_16k, CpuFeatures, ImageSpans, Span};
use tirol_boot::{DTB_CAP, INPUT_BASE, INPUT_LEN, PAGE, RAM_BASE, UART_BASE};
use tirol_bootscreen::{dma_write_control, find_file, ramfb_config, DMA_ERROR, FB_BYTES};
use tirol_bootscreen::{FW_CFG_FILE_DIR, FW_CFG_ID, FW_CFG_ID_DMA, FW_CFG_SIGNATURE, RAMFB_FILE};
use tirol_bootscreen::{HEIGHT, WIDTH};
use tirol_shell_x01_stub::{run, Records};

global_asm!(include_str!("../../../../kernel/boot/src/entry.S"));

/// QEMU virt fw_cfg MMIO window, as in V01.
const FW_CFG: u64 = 0x0902_0000;
/// Heap for the shell, the stub host and the record buffers.
const HEAP_BYTES: u64 = 8 << 20;

extern "C" {
    static __kernel_start: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
}

/// Bump allocator over one range of `BootInfo.free`; frees are ignored. The
/// replay is bounded (at most 512 events), so the heap only grows.
struct Bump {
    next: AtomicUsize,
    end: AtomicUsize,
}

// SAFETY: single vCPU with interrupts masked, so no allocation interleaves
// with another. Returned blocks never overlap because `next` only moves
// forward, and null is returned when the range is used up.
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

/// Blocks until the runner sends one byte, and discards it.
fn wait_rx() {
    // SAFETY: PL011 FR (bit 4 RXFE) and DR at UART_BASE, 32-bit MMIO; reading
    // DR pops one byte from the receive FIFO, which only this loop uses.
    unsafe {
        while read_volatile((UART_BASE + 0x18) as *const u32) & (1 << 4) != 0 {
            core::hint::spin_loop();
        }
        let _ = read_volatile(UART_BASE as *const u32);
    }
}

fn halt() -> ! {
    loop {
        // SAFETY: no interrupt sources are enabled; the host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

/// Boot failures before `T0 BOOT`: the A01 style failure line.
fn fail(reason: &str) -> ! {
    let _ = writeln!(Uart, "TIROL FAIL X03 {reason}");
    halt()
}

/// Failures after `T0 BOOT`: a typed T0 record.
fn panic_record(reason: &str) -> ! {
    let _ = writeln!(Uart, "T0 PANIC {reason}");
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    panic_record("RUST")
}

#[no_mangle]
extern "C" fn boot_fault() -> ! {
    panic_record("EXCEPTION")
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

fn send(lines: Vec<String>) {
    for l in lines {
        let _ = writeln!(Uart, "{l}");
    }
}

#[no_mangle]
extern "C" fn boot() -> ! {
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

    if cfg_read::<4>(FW_CFG_SIGNATURE) != *b"QEMU"
        || u32::from_le_bytes(cfg_read::<4>(FW_CFG_ID)) & FW_CFG_ID_DMA == 0
    {
        fail("FWCFG");
    }
    cfg_select(FW_CFG_FILE_DIR);
    let select = match find_file(cfg_byte, RAMFB_FILE) {
        Some((select, 28)) => select,
        _ => fail("RAMFB"),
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
    // SAFETY: [fb, fb + FB_BYTES) is page aligned, lies in BootInfo.free below
    // the heap, and is used by nothing else on this single vCPU; QEMU only
    // reads it. FB_BYTES is WIDTH * HEIGHT * 4, so the u32 view is exact.
    let px = unsafe { core::slice::from_raw_parts_mut(fb as *mut u32, WIDTH * HEIGHT) };
    px.fill(0);
    let (w, h) = (WIDTH as u32, HEIGHT as u32);
    if !cfg_dma_write(select, &ramfb_config(fb, w, h, w * 4)) {
        fail("RAMFB_DMA");
    }

    // A01 reserves one page at INPUT_BASE: 16 challenge bytes, then the
    // script. QEMU's loader wrote it before the vCPU started.
    // SAFETY: [INPUT_BASE, INPUT_BASE + PAGE) is A01's reserved input span,
    // read-only to this harness.
    let page = unsafe { core::slice::from_raw_parts(INPUT_BASE as *const u8, PAGE as usize) };
    let challenge: [u8; INPUT_LEN] = match page[..INPUT_LEN].try_into() {
        Ok(c) => c,
        Err(_) => fail("INPUT"),
    };

    let _ = Uart.write_str("T0 BOOT 14\n");
    let events = match tirol_shell::input::parse(&page[INPUT_LEN..]) {
        Ok(e) => e,
        Err(e) => panic_record(e.name()),
    };
    let out = Records::default();
    run(&events, &challenge, px, &out, send, |_, _| {
        // MMU and caches are off, so the frame is already visible to QEMU.
        // SAFETY: full-system barrier, no memory effects of its own.
        unsafe { asm!("dsb sy", options(nostack, preserves_flags)) }
        wait_rx();
    });
    halt()
}
