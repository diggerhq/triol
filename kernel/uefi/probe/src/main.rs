//! AZ02 hand-off probe: the kernel the UEFI stub enters. It checks the entry
//! state and the boot-info block independently of the stub's claims, prints
//! what it received, then `T0 BOOT 14` and `T0 END`, then PSCI SYSTEM_OFF.
//!
//! Checks, in order (first failure prints `T0 PANIC uefi_<reason>`):
//! EL1 with MMU and caches off and interrupts masked; block header; map shape
//! and freshness (the block and kernel pages are loader memory in the map);
//! the system table's CRC and `BootServices == NULL` (ExitBootServices really
//! succeeded); RSDP signature and checksums.
//!
//! Original code. Register facts from the Arm ARM (CurrentEL, SCTLR_EL1,
//! DAIF, CNTV_CTL_EL0, CNTP_CTL_EL0); PSCI SYSTEM_OFF from Arm DEN0022.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_uefi_handoff::{
    check_block, check_rsdp, check_system_table, parse_header, type_name, Error, HEADER_LEN,
    RSDP_V2_LEN, ST_MIN_LEN,
};

/// QEMU virt's PL011 (the firmware already configured it). AZ04 replaces
/// this with the console named by ACPI SPCR.
const UART: u64 = 0x0900_0000;

global_asm!(
    r#"
.section .text.boot, "ax"
.global _start
_start:
    msr     daifset, #0xf
    mov     x19, x0                 // boot-info block from the stub
    ldr     x1, =__stack_top
    mov     sp, x1
    adr     x1, vectors
    msr     vbar_el1, x1
    isb
    ldr     x1, =__bss_start
    ldr     x2, =__bss_end
1:  cmp     x1, x2
    b.hs    2f
    stp     xzr, xzr, [x1], #16
    b       1b
2:  mov     x0, x19
    b       probe_main
    .ltorg

.balign 2048
vectors:
    .rept 16
    b       probe_exception
    .space  124
    .endr
"#
);

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: PL011 DR/FR on QEMU virt; MMU off so MMIO is Device memory.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}

fn off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF over HVC (QEMU virt without EL2/EL3); QEMU
    // exits with -no-reboot. Park if it returns.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) };
    loop {
        // SAFETY: interrupts are masked; parks the CPU.
        unsafe { asm!("wfe", options(nomem, nostack)) }
    }
}

fn fail(reason: &str) -> ! {
    let _ = writeln!(Console, "T0 PANIC uefi_{reason}");
    off()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    fail("rust_panic")
}

#[no_mangle]
extern "C" fn probe_exception() -> ! {
    fail("exception")
}

macro_rules! sysreg {
    ($r:literal) => {{
        let v: u64;
        // SAFETY: EL1-readable system register, no side effects.
        unsafe { asm!(concat!("mrs {}, ", $r), out(reg) v, options(nomem, nostack)) };
        v
    }};
}

/// SAFETY: `[addr, addr + len)` must be RAM the firmware described; MMU off.
unsafe fn phys<'a>(addr: u64, len: usize) -> &'a [u8] {
    core::slice::from_raw_parts(addr as *const u8, len)
}

#[no_mangle]
extern "C" fn probe_main(block: u64) -> ! {
    if (sysreg!("CurrentEL") >> 2) & 3 != 1 {
        fail("el");
    }
    let sctlr = sysreg!("SCTLR_EL1");
    if sctlr & 1 != 0 || sctlr & (1 << 2) != 0 {
        fail("mmu_on");
    }
    if sysreg!("DAIF") & (0xf << 6) != (0xf << 6) {
        fail("irq_unmasked");
    }
    if block == 0 || block % 8 != 0 {
        fail("no_block");
    }
    // SAFETY: the stub passes a page-aligned LoaderData block of at least
    // HEADER_LEN bytes; parse_header rejects anything without the magic.
    let head = unsafe { phys(block, HEADER_LEN) };
    let info = parse_header(head).unwrap_or_else(|e| fail(e.name()));
    if info.block_len < HEADER_LEN as u64 || info.block_len > 16 << 20 {
        fail("header");
    }
    // SAFETY: block_len bounded above; the stub allocated that many bytes.
    let whole = unsafe { phys(block, info.block_len as usize) };
    let map = check_block(&info, whole, block).unwrap_or_else(|e| fail(e.name()));

    // The system table must be RAM the map describes (runtime data).
    let rt = [
        tirol_uefi_handoff::mem_type::RUNTIME_DATA,
        tirol_uefi_handoff::mem_type::RUNTIME_CODE,
    ];
    if !map.covers(
        info.system_table,
        info.system_table + ST_MIN_LEN as u64,
        &rt,
    ) {
        fail("system_table");
    }
    // SAFETY: covered by a runtime-data descriptor of the validated map.
    let st = unsafe { phys(info.system_table, ST_MIN_LEN) };
    let st = check_system_table(st).unwrap_or_else(|e| fail(e.name()));

    if info.rsdp == 0 {
        fail(Error::NoRsdp.name());
    }
    if map
        .iter()
        .all(|d| d.start > info.rsdp || d.end() < info.rsdp + RSDP_V2_LEN as u64)
    {
        fail("rsdp_unmapped");
    }
    // SAFETY: inside one descriptor of the validated map.
    let rsdp =
        check_rsdp(unsafe { phys(info.rsdp, RSDP_V2_LEN) }).unwrap_or_else(|e| fail(e.name()));

    let cntv = sysreg!("CNTV_CTL_EL0");
    let cntp = sysreg!("CNTP_CTL_EL0");

    let c = &mut Console;
    let _ = writeln!(
        c,
        "TIROL UEFI INFO v={} block=0x{:x} st=0x{:x} st_rev=0x{:x} key=0x{:x} ebs_attempts={} stub_el={} kernel=0x{:x}-0x{:x} entry=0x{:x} dtb=0x{:x}",
        info.version, block, info.system_table, st.revision, info.map_key, info.ebs_attempts, info.stub_el,
        info.kernel_start, info.kernel_end, info.entry, info.dtb
    );
    let oem = core::str::from_utf8(&rsdp.oem).unwrap_or("?").trim_end();
    let _ = writeln!(
        c,
        "TIROL UEFI RSDP 0x{:x} rev={} oem={} rsdt=0x{:x} xsdt=0x{:x}",
        info.rsdp, rsdp.revision, oem, rsdp.rsdt, rsdp.xsdt
    );
    for d in map.iter() {
        let _ = writeln!(
            c,
            "TIROL UEFI MEM {} 0x{:x} 0x{:x} 0x{:x}",
            type_name(d.ty),
            d.start,
            d.end(),
            d.attr
        );
    }
    let s = map.summary();
    let _ = writeln!(
        c,
        "TIROL UEFI MAP n={} desc={} ram_kib={} conventional_kib={} loader_kib={} digest=0x{:016x}",
        s.count,
        info.desc_size,
        s.ram_pages * 4,
        s.conventional_pages * 4,
        s.loader_pages * 4,
        s.digest
    );
    let _ = writeln!(
        c,
        "TIROL UEFI EBS boot_services=0x0 cntv_ctl=0x{:x} cntp_ctl=0x{:x}",
        cntv, cntp
    );
    let _ = writeln!(c, "T0 BOOT 14");
    let _ = writeln!(c, "T0 END");
    off()
}
