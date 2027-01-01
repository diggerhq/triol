#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_boot::uefi::{self, Phys, Source};
use tirol_boot::{
    is_pl011, parse_virt, plan, supports_16k, BootInfo, CpuFeatures, ImageSpans, Span, DTB_CAP,
    INPUT_BASE, INPUT_LEN, RAM_BASE, UART_BASE,
};

global_asm!(include_str!("entry.S"));

extern "C" {
    static __kernel_start: u8;
    static __stack_bottom: u8;
    static __stack_top: u8;
}

/// Image spans from linker symbols. Only the addresses are taken.
fn image_spans() -> ImageSpans {
    // addr_of! takes each symbol address without reading through it.
    let (start, bottom, top) = (
        core::ptr::addr_of!(__kernel_start) as u64,
        core::ptr::addr_of!(__stack_bottom) as u64,
        core::ptr::addr_of!(__stack_top) as u64,
    );
    let span = |a: u64, b: u64| Span { start: a, end: b };
    ImageSpans {
        kernel: span(start, bottom),
        stack: span(bottom, top),
    }
}

fn console_ids() -> [u32; 8] {
    let mut ids = [0u32; 8];
    for (i, id) in ids.iter_mut().enumerate() {
        // SAFETY: the device tree confirmed a PL011 window of UART_LEN bytes
        // at UART_BASE. The ID registers are read-only 32-bit MMIO at 0xfe0..0xffc.
        *id = unsafe { read_volatile((UART_BASE + 0xfe0 + 4 * i as u64) as *const u32) };
    }
    ids
}

struct Console;

impl Write for Console {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for byte in value.bytes() {
            // SAFETY: the selected virt profile has a PL011 at UART_BASE. FR and
            // DR are 32-bit MMIO registers, never mapped as ordinary RAM.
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
        // SAFETY: no interrupt sources are enabled. The host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn fail(reason: &str) -> ! {
    let _ = writeln!(Console, "TIROL FAIL {reason}");
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let _ = Console.write_str("TIROL PANIC\n");
    halt()
}

#[no_mangle]
extern "C" fn boot_fault() -> ! {
    fail("EXCEPTION")
}

/// Physical memory with the MMU off (virtual equals physical).
struct Direct;

impl Phys for Direct {
    fn read(&self, addr: u64, len: usize) -> Option<&[u8]> {
        addr.checked_add(len as u64)?;
        if addr == 0 {
            return None;
        }
        // SAFETY: uefi::accept only asks for the header at a page-aligned RAM
        // address inside the CPU's physical range, then only for ranges the
        // map it has already validated describes as RAM (block, system table,
        // RSDP). Nothing writes them while the single vCPU runs masked.
        Some(unsafe { core::slice::from_raw_parts(addr as *const u8, len) })
    }
}

/// Test builds only: corrupt the real block before it is checked, so the
/// negative controls exercise the same path as a real bad hand-off.
fn tamper(block: u64) {
    let flip = |addr: u64| {
        // SAFETY: test-only features; the address is inside the stub's
        // block, the RSDP or the system table (RAM, MMU off, single vCPU).
        unsafe { write_volatile(addr as *mut u8, read_volatile(addr as *const u8) ^ 0x20) }
    };
    let field = |off: u64| {
        // SAFETY: as above, an 8-byte header field of the block.
        unsafe { read_volatile((block + off) as *const u64) }
    };
    if cfg!(feature = "uefi-tamper-magic") {
        flip(block);
    }
    if cfg!(feature = "uefi-tamper-rsdp") {
        flip(field(32) + 9); // first OEMID byte: the 20-byte checksum fails
    }
    if cfg!(feature = "uefi-tamper-st") {
        flip(field(24) + 32); // FirmwareRevision: the header CRC fails
    }
}

#[no_mangle]
extern "C" fn boot(x0: u64) -> ! {
    let _ = Console.write_str("TIROL BOOT\n");

    let current: u64;
    // SAFETY: the direct ELF boot path starts privileged.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) current, options(nomem, nostack)) }
    if current != 4 {
        fail("EL");
    }
    let _ = Console.write_str("TIROL EL 1\n");

    let mmfr0: u64;
    // SAFETY: the EL1 check above precedes this identification register read.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) mmfr0, options(nomem, nostack)) }

    // Err: the A01 device tree path. Ok: a trusted AZ02 block.
    let (ram_bytes, handoff) = match uefi::source(x0) {
        Source::Dtb => {
            // SAFETY: one vCPU, no DMA and no allocator. RAM starts at RAM_BASE.
            // This range is reserved for QEMU's DTB, below the first ELF load segment.
            let dtb = unsafe { core::slice::from_raw_parts(RAM_BASE as *const u8, DTB_CAP) };
            let facts = parse_virt(dtb).unwrap_or_else(|| fail("DTB"));
            (facts.ram_bytes, Err(facts))
        }
        Source::Uefi(block) => {
            tamper(block);
            let h = uefi::accept(block, &Direct, mmfr0).unwrap_or_else(|e| fail(e.name()));
            let _ = writeln!(Console, "TIROL UEFI RSDP 0x{:x}", h.rsdp);
            (h.ram.len(), Ok(h))
        }
    };
    if !is_pl011(console_ids()) {
        fail("CONSOLE");
    }
    let _ = writeln!(Console, "TIROL RAM_MIB {}", ram_bytes >> 20);

    if !supports_16k(mmfr0) {
        fail("GRANULE");
    }
    let _ = Console.write_str("TIROL GRANULE_KIB 16\n");

    if cfg!(feature = "force-panic") {
        panic!("intentional runner control");
    }

    let (midr, pfr0): (u64, u64);
    // SAFETY: EL1 identification register reads with no side effects.
    unsafe {
        asm!("mrs {}, MIDR_EL1", out(reg) midr, options(nomem, nostack));
        asm!("mrs {}, ID_AA64PFR0_EL1", out(reg) pfr0, options(nomem, nostack));
    }
    let cpu = CpuFeatures { midr, mmfr0, pfr0 };
    let info: BootInfo = match handoff {
        Err(facts) => plan(&facts, &image_spans(), 1, cpu).unwrap_or_else(|e| fail(e.name())),
        Ok(h) => {
            let map = h.memory_map(&Direct).unwrap_or_else(|| fail("UEFI_MAP"));
            uefi::plan_uefi(&h, &map, &image_spans(), 1, cpu).unwrap_or_else(|e| fail(e.name()))
        }
    };
    if cfg!(feature = "layout-record") {
        if let Ok(h) = handoff {
            let _ = uefi::write_records(&h, &mut Console);
        }
        let mut input = [0u8; INPUT_LEN];
        // SAFETY: plan() verified the input page lies inside RAM and outside
        // every image, stack and DTB span. Nothing else writes it after the
        // host loader, and the single vCPU runs with interrupts masked.
        unsafe {
            core::ptr::copy_nonoverlapping(INPUT_BASE as *const u8, input.as_mut_ptr(), INPUT_LEN)
        };
        let _ = tirol_boot::write_records(&info, &input, &mut Console);
    }
    let _ = Console.write_str("TIROL READY\n");
    halt()
}
