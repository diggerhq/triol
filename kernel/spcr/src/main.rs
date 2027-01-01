//! AZ04 guest: boot QEMU virt through AAVMF and AZ02's UEFI stub and put the
//! console on the UART that ACPI SPCR names, found through SPCR alone.
//!
//! The stub enters here with its boot-info block (`TIROLUEF`). The guest
//! checks the block, takes the RSDP and the RAM spans from it, runs AZ03's
//! `discover`, and asks [`tirol_spcr::select`] whether the SPCR UART may be
//! the console. From then on every line goes to that UART only: the SPCR
//! record, `T0 BOOT 14`, `T0 END`, then PSCI SYSTEM_OFF.
//!
//! A refusal (wrong interface type, bad checksum, window in RAM, nothing at
//! the address, not a PL011) is one `TIROL ACPI FAIL <NAME> <SIG> <addr>`
//! line and `T0 PANIC spcr <NAME>` on the early console, never silence.
//!
//! Remaining stub: the early console is QEMU virt's first PL011. AZ02's
//! boot-info block names no UART and the UEFI map lists only flash and the
//! RTC as MMIO, so the guest can only check the constant against the map
//! (it must not overlap RAM) before it writes there.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::ptr::read_volatile;
use tirol_acpi::{report, Error, Kind, Phys};
use tirol_spcr::{overlaps_ram, select, Uart};
use tirol_uefi_handoff::{check_block, mem_type as mt, parse_header, Map, HEADER_LEN};

global_asm!(include_str!("entry.S"));

extern "C" {
    fn probe_read32(addr: u64) -> u64;
}

/// STUB: QEMU virt's first PL011 (docs/system/arm/virt.rst), the one AAVMF
/// also uses. Only refusals and pre-SPCR panics are written here.
const EARLY_UART: u64 = 0x0900_0000;
/// virt's second PL011 when QEMU has two `-serial` backends and secure=off;
/// otherwise an unassigned slot that aborts a load.
const UART1: u64 = 0x0904_0000;
/// virt's PL031 RTC: answers a load, but its ID words are not a PL011's.
const RTC: u64 = 0x0901_0000;
/// Memory the tables may live in (ACPI 6.5 §15: reclaim and NVS; EDK2 also
/// uses runtime data for some blobs).
const TABLE_MEM: [u32; 3] = [mt::ACPI_RECLAIM, mt::ACPI_NVS, mt::RUNTIME_DATA];
/// Descriptor types that are not RAM.
const NOT_RAM: [u32; 4] = [mt::RESERVED, mt::MMIO, mt::MMIO_PORT, mt::UNUSABLE];
const MAX_RAM: usize = 64;

/// Fault injection for the QEMU cases. The host patches byte 8 of a copy of
/// the ELF (`check.py`); the image built here always runs mode `n`.
#[used]
#[no_mangle]
static SPCR_MODE: [u8; 16] = *b"SPCRMODEn\0\0\0\0\0\0\0";

/// The early console, usable once `boot` has checked it lies outside RAM.
fn early() -> Uart {
    // SAFETY: EARLY_UART is virt's PL011 (stub, see module doc); boot() stops
    // before the first write if the UEFI map puts RAM there. Single CPU,
    // interrupts masked: no concurrent writer.
    unsafe { Uart::at(EARLY_UART) }
}

fn off() -> ! {
    // SAFETY: PSCI SYSTEM_OFF over HVC (QEMU virt without EL2/EL3, as AZ02's
    // probe does); QEMU exits with -no-reboot. Park if it returns.
    unsafe { asm!("hvc #0", inout("x0") 0x8400_0008u64 => _, options(nostack)) };
    loop {
        // SAFETY: interrupts stay masked; parks the CPU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn panic_line(what: &str, detail: &str) -> ! {
    let _ = writeln!(early(), "T0 PANIC {what} {detail}");
    off()
}

/// The named fallback: one refusal line on the early console, then stop.
fn refuse(e: Error) -> ! {
    let _ = report::fail(&mut early(), &e);
    panic_line("spcr", e.name())
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    panic_line("rust", "panic")
}

#[no_mangle]
extern "C" fn boot_fault(esr: u64, elr: u64, far: u64) -> ! {
    let _ = writeln!(
        early(),
        "T0 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}"
    );
    off()
}

fn probe(addr: u64) -> Option<u32> {
    // SAFETY: a 32-bit load from an MMIO register or a hole. The vector table
    // turns a data abort at the probe instruction into u64::MAX; no memory is
    // written and interrupts are masked, so nothing else observes the fault.
    let v = unsafe { probe_read32(addr) };
    (v != u64::MAX).then_some(v as u32)
}

/// SAFETY: `[addr, addr + len)` must be memory the firmware described; MMU off.
unsafe fn phys<'a>(addr: u64, len: usize) -> &'a [u8] {
    core::slice::from_raw_parts(addr as *const u8, len)
}

/// The parser's view of memory: ACPI and runtime-data descriptors of the
/// validated UEFI map, nothing else.
struct GuestMem<'a>(Map<'a>);

impl Phys for GuestMem<'_> {
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        let end = addr.checked_add(len as u64)?;
        if !self.0.covers(addr, end, &TABLE_MEM) {
            return None;
        }
        // SAFETY: covered by table memory of the map; nothing writes it while
        // the parser holds the slice (inject() runs before discovery).
        Some(unsafe { phys(addr, len) })
    }
}

fn mode() -> u8 {
    // SAFETY: a static in the image; volatile so the host's patch is seen.
    let b = unsafe { read_volatile(&SPCR_MODE) };
    if &b[..8] == b"SPCRMODE" {
        b[8]
    } else {
        b'n'
    }
}

/// Change the firmware's SPCR as a broken firmware would have left it.
fn inject(mem: &GuestMem<'_>, rsdp: u64, mode: u8, ram_lo: u64) {
    let Some(r) = tirol_acpi::tables(mem, rsdp)
        .ok()
        .and_then(|t| t.find(b"SPCR"))
    else {
        return;
    };
    // SAFETY: tables() checked the SPCR lies in table memory of the map; this
    // runs before any parser slice over it exists. Single CPU, no aliasing.
    let s = unsafe { core::slice::from_raw_parts_mut(r.addr as *mut u8, r.len as usize) };
    let base = |s: &mut [u8], a: u64| s[44..52].copy_from_slice(&a.to_le_bytes());
    match mode {
        // Interface type 0x00 (16550), which this kernel does not drive.
        b't' => s[36] = 0x00,
        // Base moved to virt's second UART slot (present or not, per case).
        b'u' => base(s, UART1),
        // Base moved to the RTC: answers, but is no UART.
        b'r' => base(s, RTC),
        // Base moved into RAM.
        b'm' => base(s, ram_lo),
        // One byte flipped, checksum left stale.
        b'c' => {
            s[58] ^= 0x01;
            return;
        }
        _ => return,
    }
    s[9] = 0;
    s[9] = 0u8.wrapping_sub(tirol_acpi::sum8(s));
}

/// RAM spans of the map (every type but reserved, MMIO and unusable),
/// adjacent descriptors merged.
fn ram_spans(map: &Map<'_>, out: &mut [(u64, u64); MAX_RAM]) -> Option<usize> {
    let mut n = 0;
    for d in map.iter().filter(|d| !NOT_RAM.contains(&d.ty)) {
        if let Some(i) = (0..n).find(|&i| out[i].1 == d.start) {
            out[i].1 = d.end();
        } else if let Some(i) = (0..n).find(|&i| out[i].0 == d.end()) {
            out[i].0 = d.start;
        } else if n == MAX_RAM {
            return None;
        } else {
            out[n] = (d.start, d.end());
            n += 1;
        }
    }
    Some(n)
}

#[no_mangle]
extern "C" fn boot(block: u64) -> ! {
    // ---- AZ02 hand-off: the block and its map, before any console write.
    // Nothing is printed until the map shows the early UART is not RAM.
    if block == 0 || block % 8 != 0 {
        off();
    }
    // SAFETY: the stub passes a page-aligned LoaderData block of at least
    // HEADER_LEN bytes; parse_header rejects anything without the magic.
    let Ok(info) = parse_header(unsafe { phys(block, HEADER_LEN) }) else {
        off()
    };
    if info.block_len < HEADER_LEN as u64 || info.block_len > 16 << 20 {
        off();
    }
    // SAFETY: block_len bounded above; the stub allocated that many bytes.
    let whole = unsafe { phys(block, info.block_len as usize) };
    let Ok(map) = check_block(&info, whole, block) else {
        off()
    };
    let mut ram = [(0u64, 0u64); MAX_RAM];
    let Some(nram) = ram_spans(&map, &mut ram) else {
        off()
    };
    let ram = &ram[..nram];
    if overlaps_ram(EARLY_UART, ram) {
        off();
    }

    let el: u64;
    // SAFETY: reading CurrentEL has no side effects.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack)) }
    if el != 4 {
        panic_line("boot", "EL");
    }
    if info.rsdp == 0 {
        refuse(Error::new(Kind::RsdpUnmapped, *b"----", 0));
    }
    let mem = GuestMem(map);
    let ram_lo = ram.iter().map(|r| r.0).min().unwrap_or(0) & !0xfff;
    inject(&mem, info.rsdp, mode(), ram_lo);

    // ---- ACPI only from here on. The DTB pointer is never dereferenced.
    let p = tirol_acpi::discover(&mem, info.rsdp, ram).unwrap_or_else(|e| refuse(e));
    let s = p.spcr;
    select(&s, ram, probe).unwrap_or_else(|e| refuse(e));
    let table = p.tables.find(b"SPCR").map_or(0, |t| t.addr);

    // The console is now the UART SPCR named; the early console stays silent.
    // SAFETY: select() confirmed a UART answers at s.base, outside RAM.
    let mut con = unsafe { Uart::at(s.base) };
    let _ = writeln!(
        con,
        "TIROL SPCR HANDOFF block={block:#x} rsdp={:#x} dtb={:#x} ram_spans={nram}",
        info.rsdp, info.dtb
    );
    let _ = writeln!(
        con,
        "TIROL SPCR CONSOLE type={} base={:#x} access={} width={} gsiv={} baud={} rev={} table={table:#x}",
        report::spcr_type(s.interface),
        s.base,
        s.access,
        s.width,
        s.gsiv,
        s.baud,
        s.revision
    );
    let _ = con.write_str("T0 BOOT 14\nT0 END\n");
    off()
}
