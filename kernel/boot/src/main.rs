#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_boot::{parse_virt, supports_16k, DTB_CAP, RAM_BASE, UART_BASE};

global_asm!(include_str!("entry.S"));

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
    let info = parse_virt(dtb).unwrap_or_else(|| fail("DTB"));
    let _ = writeln!(Console, "TIROL RAM_MIB {}", info.ram_bytes >> 20);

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
    let _ = Console.write_str("TIROL READY\n");
    halt()
}
