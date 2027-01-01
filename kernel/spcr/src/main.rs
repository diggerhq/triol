//! AZ04 QEMU probe: find the console through SPCR alone and boot on it.
//!
//! Nothing is printed until the SPCR console is resolved. On success every
//! line goes to the UART the table names. On any refusal one named
//! `TIROL FAIL` line goes to the early console instead (the board's PL011 in
//! the QEMU virt profile), so a bad table is never silent.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use tirol_spcr::standin::{apply_loader, find_spcr, Blob, StandInError};
use tirol_spcr::{check_placement, checksum, is_pl011, parse, Interface, Range, Uart, MAX_LEN};

global_asm!(include_str!("entry.S"));

/// QEMU virt profile constants. STUB: on Azure the early console and RAM map
/// come from the AZ02 boot-info block, and the tables from its RSDP.
const EARLY_UART: u64 = 0x0900_0000;
const FW_CFG: u64 = 0x0902_0000;
const RAM: Range = Range {
    start: 0x4000_0000,
    end: 0x4000_0000 + (512 << 20),
};

const RSDP_CAP: usize = 64;
const TABLES_CAP: usize = 256 << 10;
const LOADER_CAP: usize = 16 << 10;
const OPT_CAP: usize = 16;

static mut RSDP: [u8; RSDP_CAP] = [0; RSDP_CAP];
static mut TABLES: [u8; TABLES_CAP] = [0; TABLES_CAP];
static mut LOADER: [u8; LOADER_CAP] = [0; LOADER_CAP];

fn halt() -> ! {
    loop {
        // SAFETY: no interrupt sources are enabled. The host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn early() -> Uart {
    // SAFETY: the QEMU virt profile has a PL011 at EARLY_UART; MMU is off.
    unsafe { Uart::at(EARLY_UART) }
}

fn fail(name: &str, value: Option<u64>) -> ! {
    let mut c = early();
    let _ = match value {
        Some(v) => writeln!(c, "TIROL FAIL {name} 0x{v:x}"),
        None => writeln!(c, "TIROL FAIL {name}"),
    };
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let _ = early().write_str("TIROL PANIC\n");
    halt()
}

#[no_mangle]
extern "C" fn probe_fault() -> ! {
    let (esr, far): (u64, u64);
    // SAFETY: EL1 syndrome register reads, no side effects.
    unsafe {
        asm!("mrs {}, ESR_EL1", out(reg) esr, options(nomem, nostack));
        asm!("mrs {}, FAR_EL1", out(reg) far, options(nomem, nostack));
    }
    let _ = writeln!(early(), "TIROL FAIL EXCEPTION 0x{esr:x} 0x{far:x}");
    halt()
}

// --- QEMU fw_cfg, MMIO flavour (docs/specs/fw_cfg.rst). STUB for AZ02/AZ03. ---

fn fw_select(key: u16) {
    // SAFETY: fw_cfg's 16-bit big-endian selector register at FW_CFG + 8.
    unsafe { write_volatile((FW_CFG + 8) as *mut u16, key.to_be()) }
}

fn fw_read(buf: &mut [u8]) {
    for b in buf {
        // SAFETY: fw_cfg's data register streams the selected item bytewise.
        *b = unsafe { read_volatile(FW_CFG as *const u8) };
    }
}

/// Look up `name` in the fw_cfg file directory: (selector, size).
fn fw_file(name: &[u8]) -> Option<(u16, usize)> {
    fw_select(0x0019);
    let mut n = [0u8; 4];
    fw_read(&mut n);
    for _ in 0..u32::from_be_bytes(n) {
        let mut e = [0u8; 64];
        fw_read(&mut e);
        let len = e[8..].iter().position(|b| *b == 0).unwrap_or(56);
        if &e[8..8 + len] == name {
            let size = u32::from_be_bytes([e[0], e[1], e[2], e[3]]) as usize;
            return Some((u16::from_be_bytes([e[4], e[5]]), size));
        }
    }
    None
}

fn fw_load<'a>(name: &'static [u8], buf: &'a mut [u8]) -> &'a mut [u8] {
    let (sel, size) = fw_file(name).unwrap_or_else(|| fail("ACPI_FW_CFG", None));
    if size > buf.len() {
        fail("ACPI_FW_CFG_SIZE", Some(size as u64));
    }
    fw_select(sel);
    fw_read(&mut buf[..size]);
    &mut buf[..size]
}

/// Test-only table corruption, chosen by the host through the fw_cfg file
/// `opt/tirol/spcr-mutation`. Absent in a normal boot.
fn mutation(buf: &mut [u8; OPT_CAP]) -> &[u8] {
    match fw_file(b"opt/tirol/spcr-mutation") {
        Some((sel, size)) if size <= OPT_CAP => {
            fw_select(sel);
            fw_read(&mut buf[..size]);
            &buf[..size]
        }
        Some(_) => fail("MUTATION", None),
        None => &[],
    }
}

fn set_base(t: &mut [u8], base: u64) {
    t[44..52].copy_from_slice(&base.to_le_bytes());
}

fn refix(t: &mut [u8]) {
    t[9] = 0;
    t[9] = 0u8.wrapping_sub(checksum(t));
}

#[no_mangle]
extern "C" fn probe() -> ! {
    let current: u64;
    // SAFETY: the direct ELF boot path starts privileged.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) current, options(nomem, nostack)) }
    if current != 4 {
        fail("EL", Some(current >> 2));
    }

    // SAFETY: single vCPU, interrupts masked; these buffers are touched only here.
    let (rsdp, tables, loader) = unsafe {
        (
            &mut *addr_of_mut!(RSDP),
            &mut *addr_of_mut!(TABLES),
            &mut *addr_of_mut!(LOADER),
        )
    };
    let rsdp_addr = rsdp.as_ptr() as u64;
    let tables_addr = tables.as_ptr() as u64;
    let rsdp = fw_load(b"etc/acpi/rsdp", rsdp);
    let tables = fw_load(b"etc/acpi/tables", tables);
    let script = fw_load(b"etc/table-loader", loader);
    let mut blobs = [
        Blob {
            name: b"etc/acpi/rsdp",
            addr: rsdp_addr,
            data: rsdp,
        },
        Blob {
            name: b"etc/acpi/tables",
            addr: tables_addr,
            data: tables,
        },
    ];
    let fail_standin = |e: StandInError| -> ! {
        let v = match e {
            StandInError::LoaderCommand(c) => Some(u64::from(c)),
            StandInError::Pointer(a) => Some(a),
            StandInError::Table(t) => t.value(),
            _ => None,
        };
        fail(e.name(), v)
    };
    apply_loader(script, &mut blobs).unwrap_or_else(|e| fail_standin(e));
    let (table_addr, found) = find_spcr(&blobs, 0).unwrap_or_else(|e| fail_standin(e));
    if found.len() > MAX_LEN {
        fail("SPCR_LENGTH", Some(found.len() as u64));
    }
    let mut copy = [0u8; MAX_LEN];
    let t = &mut copy[..found.len()];
    t.copy_from_slice(found);

    let mut opt = [0u8; OPT_CAP];
    match mutation(&mut opt) {
        b"" => {}
        b"type" => {
            t[36] = 0x00; // 16550: a valid DBG2 subtype this driver does not drive
            refix(t);
        }
        b"checksum" => t[45] ^= 0x01,
        b"ram" => {
            set_base(t, RAM.start);
            refix(t);
        }
        b"rtc" => {
            set_base(t, 0x0901_0000); // virt's PL031 RTC: a device, not a UART
            refix(t);
        }
        b"uart1" => {
            // virt's second PL011 (present with two -serial options): output
            // must follow the table to serial port 2 and leave port 1 empty.
            set_base(t, 0x0904_0000);
            refix(t);
        }
        _ => fail("MUTATION", None),
    }

    let console = parse(t).unwrap_or_else(|e| fail(e.name(), e.value()));
    check_placement(&console, &[RAM]).unwrap_or_else(|e| fail(e.name(), e.value()));
    // SAFETY: parse() and check_placement() accepted a 4 KiB window outside
    // RAM; the MMU is off and nothing else drives this UART.
    let mut uart = unsafe { Uart::new(&console) };
    if console.interface == Interface::Pl011 && !is_pl011(uart.ids()) {
        let e = tirol_spcr::SpcrError::NotPl011(console.base);
        fail(e.name(), e.value());
    }

    let _ = uart.write_str("TIROL BOOT\n");
    let _ = writeln!(
        uart,
        "TIROL SPCR v=0 rev={} type=0x{:02x} iface={} base=0x{:016x} width={} access={} baud={} gsiv={} table=0x{:x}",
        console.revision,
        console.interface_type,
        console.interface.name(),
        console.base,
        console.bit_width,
        console.access_size,
        console.baud.unwrap_or(0),
        console.gsiv,
        table_addr,
    );
    let _ = uart.write_str("TIROL CONSOLE SPCR\nTIROL READY\n");
    halt()
}
