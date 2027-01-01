#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_boot::{
    is_pl011, parse_virt, plan, supports_16k, CpuFeatures, ImageSpans, Span, DTB_CAP, INPUT_BASE,
    INPUT_LEN, RAM_BASE, UART_BASE,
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

#[no_mangle]
extern "C" fn boot() -> ! {
    let _ = Console.write_str("TIROL BOOT\n");

    let current: u64;
    // SAFETY: the direct ELF boot path starts privileged.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) current, options(nomem, nostack)) }
    if current != 4 {
        fail("EL");
    }
    let _ = Console.write_str("TIROL EL 1\n");

    // SAFETY: one vCPU, no DMA and no allocator. RAM starts at RAM_BASE.
    // This range is reserved for QEMU's DTB, below the first ELF load segment.
    let dtb = unsafe { core::slice::from_raw_parts(RAM_BASE as *const u8, DTB_CAP) };
    let facts = parse_virt(dtb).unwrap_or_else(|| fail("DTB"));
    if !is_pl011(console_ids()) {
        fail("CONSOLE");
    }
    let _ = writeln!(Console, "TIROL RAM_MIB {}", facts.ram_bytes >> 20);

    let mmfr0: u64;
    // SAFETY: the EL1 check above precedes this identification register read.
    unsafe { asm!("mrs {}, ID_AA64MMFR0_EL1", out(reg) mmfr0, options(nomem, nostack)) }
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
    let info = plan(&facts, &image_spans(), 1, cpu).unwrap_or_else(|e| fail(e.name()));
    if cfg!(feature = "layout-record") {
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
