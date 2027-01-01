//! AZ03 guest: boot QEMU virt through AAVMF and AZ02's UEFI stub, with no
//! device tree. The stub enters here with its boot-info block (`TIROLUEF`);
//! the guest checks the block, takes the RSDP and the memory map from it,
//! discovers the GIC, timer and console from ACPI alone, checks each device
//! answers, moves its console to the SPCR UART and prints `T0 BOOT 14` and
//! `T0 END`, then PSCI SYSTEM_OFF.
//!
//! The parser may read only memory the UEFI map types as ACPI or runtime
//! data; device windows named by the tables must lie outside the map's RAM.
//!
//! Remaining stub: refusals before SPCR is parsed print on the virt board's
//! fixed PL011 (the one AAVMF also uses); AZ04 owns console selection.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_acpi::{report, Error, Kind, Phys, SPCR_PL011};
use tirol_uefi_handoff::{check_block, mem_type as mt, parse_header, Map, HEADER_LEN};

global_asm!(include_str!("entry.S"));

extern "C" {
    fn probe_read32(addr: u64) -> u64;
}

/// QEMU virt's first PL011 (docs/system/arm/virt.rst): early failures only.
const EARLY_UART: u64 = 0x0900_0000;
/// Unassigned on virt with secure=off (the secure UART slot).
const HOLE: u64 = 0x0904_0000;
/// Memory the tables may live in (ACPI 6.5 §15: reclaim and NVS; EDK2 also
/// uses runtime data for some blobs).
const TABLE_MEM: [u32; 3] = [mt::ACPI_RECLAIM, mt::ACPI_NVS, mt::RUNTIME_DATA];
/// Descriptor types that are not RAM.
const NOT_RAM: [u32; 4] = [mt::RESERVED, mt::MMIO, mt::MMIO_PORT, mt::UNUSABLE];
const MAX_RAM: usize = 64;

/// Fault injection for the negative controls. The host patches byte 8 of a
/// copy of the ELF (`check.py`); the image built here always runs mode `n`.
#[used]
#[no_mangle]
static ACPI_MODE: [u8; 16] = *b"ACPIMODEn\0\0\0\0\0\0\0";

struct Uart(u64);

impl Write for Uart {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: self.0 is either the board's PL011 (early) or the SPCR
            // base after the probes below confirmed a PL011 answers there.
            // FR (+0x18) and DR (+0) are 32-bit MMIO registers; MMU off.
            unsafe {
                while read_volatile((self.0 + 0x18) as *const u32) & (1 << 5) != 0 {
                    core::hint::spin_loop();
                }
                write_volatile(self.0 as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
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
    let _ = writeln!(Uart(EARLY_UART), "T0 PANIC {what} {detail}");
    off()
}

fn refuse(e: Error) -> ! {
    let _ = report::fail(&mut Uart(EARLY_UART), &e);
    panic_line("acpi", e.name())
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    panic_line("rust", "panic")
}

#[no_mangle]
extern "C" fn boot_fault(esr: u64, elr: u64, far: u64) -> ! {
    let _ = writeln!(
        Uart(EARLY_UART),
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

/// SAFETY: `[addr, addr + len)` must be RAM the firmware described; MMU off.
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
    let b = unsafe { read_volatile(&ACPI_MODE) };
    if &b[..8] == b"ACPIMODE" {
        b[8]
    } else {
        b'n'
    }
}

fn fix_checksum(t: &mut [u8]) {
    t[9] = 0;
    t[9] = 0u8.wrapping_sub(tirol_acpi::sum8(t));
}

/// Mutate a firmware table as a broken firmware would have left it.
fn inject(mem: &GuestMem<'_>, rsdp: u64, mode: u8) {
    let Ok(t) = tirol_acpi::tables(mem, rsdp) else {
        return;
    };
    let table = |sig: &[u8; 4]| {
        let r = t.find(sig)?;
        // SAFETY: tables() checked the table lies in table memory of the map;
        // this runs before any parser slice over it exists.
        Some(unsafe { core::slice::from_raw_parts_mut(r.addr as *mut u8, r.len as usize) })
    };
    match mode {
        // MADT body byte flipped, checksum left stale.
        b'c' => {
            if let Some(m) = table(b"APIC") {
                m[44 + 8] ^= 0x01;
            }
        }
        // SPCR moved to an unassigned MMIO slot, checksum made valid.
        b'u' => {
            if let Some(s) = table(b"SPCR") {
                s[44..52].copy_from_slice(&HOLE.to_le_bytes());
                fix_checksum(s);
            }
        }
        // GICD moved to the same hole.
        b'g' => {
            if let Some(m) = table(b"APIC") {
                let mut o = 44;
                while o + 2 <= m.len() && m[o + 1] >= 2 {
                    if m[o] == 0x0c {
                        m[o + 8..o + 16].copy_from_slice(&HOLE.to_le_bytes());
                    }
                    o += m[o + 1] as usize;
                }
                fix_checksum(m);
            }
        }
        // RSDP checksum broken.
        b'r' => {
            if mem.bytes(rsdp, 20).is_some() {
                // SAFETY: the RSDP lies in table memory of the map.
                unsafe { *((rsdp + 9) as *mut u8) ^= 0x20 };
            }
        }
        _ => {}
    }
}

fn dump(w: &mut Uart, sig: &str, b: &[u8]) {
    for (i, chunk) in b.chunks(48).enumerate() {
        let _ = write!(w, "TIROL ACPI HEX {sig} {}", i * 48);
        let _ = w.write_char(' ');
        for x in chunk {
            let _ = write!(w, "{x:02x}");
        }
        let _ = w.write_char('\n');
    }
}

/// RAM spans of the map (every type but reserved, MMIO and unusable),
/// adjacent descriptors merged.
fn ram_spans(map: &Map<'_>, out: &mut [(u64, u64); MAX_RAM]) -> usize {
    let mut n = 0;
    for d in map.iter().filter(|d| !NOT_RAM.contains(&d.ty)) {
        if let Some(i) = (0..n).find(|&i| out[i].1 == d.start) {
            out[i].1 = d.end();
        } else if let Some(i) = (0..n).find(|&i| out[i].0 == d.end()) {
            out[i].0 = d.start;
        } else if n == MAX_RAM {
            panic_line("uefi", "ram_spans");
        } else {
            out[n] = (d.start, d.end());
            n += 1;
        }
    }
    n
}

#[no_mangle]
extern "C" fn boot(block: u64) -> ! {
    let el: u64;
    // SAFETY: reading CurrentEL has no side effects.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack)) }
    if el != 4 {
        panic_line("boot", "EL");
    }
    // ---- AZ02 hand-off: the block, its map, the RSDP. Same checks as
    // kernel/uefi/probe, minus the system-table CRC (AZ02's own gate).
    if block == 0 || block % 8 != 0 {
        panic_line("uefi", "no_block");
    }
    // SAFETY: the stub passes a page-aligned LoaderData block of at least
    // HEADER_LEN bytes; parse_header rejects anything without the magic.
    let info = parse_header(unsafe { phys(block, HEADER_LEN) })
        .unwrap_or_else(|e| panic_line("uefi", e.name()));
    if info.block_len < HEADER_LEN as u64 || info.block_len > 16 << 20 {
        panic_line("uefi", "header");
    }
    // SAFETY: block_len bounded above; the stub allocated that many bytes.
    let whole = unsafe { phys(block, info.block_len as usize) };
    let map = check_block(&info, whole, block).unwrap_or_else(|e| panic_line("uefi", e.name()));
    let mut ram = [(0u64, 0u64); MAX_RAM];
    let nram = ram_spans(&map, &mut ram);
    let ram = &ram[..nram];
    let ram_kib: u64 = ram.iter().map(|&(a, b)| (b - a) >> 10).sum();
    let _ = writeln!(
        Uart(EARLY_UART),
        "TIROL ACPI HANDOFF block={:#x} rsdp={:#x} dtb={:#x} descriptors={} ram_spans={} ram_kib={}",
        block,
        info.rsdp,
        info.dtb,
        map.len(),
        nram,
        ram_kib
    );
    if info.rsdp == 0 {
        refuse(Error::new(Kind::RsdpUnmapped, *b"----", 0));
    }
    let rsdp = info.rsdp;
    let mem = GuestMem(map);
    let mode = mode();
    inject(&mem, rsdp, mode);

    // ---- ACPI only from here on. The DTB pointer is never dereferenced.
    let p = tirol_acpi::discover(&mem, rsdp, ram).unwrap_or_else(|e| refuse(e));

    let s = p.spcr;
    let fr = probe(s.base + 0x18);
    if fr.is_none() {
        refuse(Error::new(Kind::SpcrUnmapped, *b"SPCR", s.base));
    }
    if s.interface == SPCR_PL011 {
        // PrimeCell peripheral and cell ID registers, 0xfe0..0xffc.
        let mut id = [0u32; 8];
        for (i, x) in id.iter_mut().enumerate() {
            *x = probe(s.base + 0xfe0 + 4 * i as u64)
                .unwrap_or_else(|| refuse(Error::new(Kind::SpcrUnmapped, *b"SPCR", s.base)));
        }
        let pl011 = id[0] & 0xff == 0x11
            && id[1] & 0xff == 0x10
            && id[2] & 0x0f == 0x04
            && id[4..] == [0x0d, 0xf0, 0x05, 0xb1];
        if !pl011 {
            refuse(Error::new(Kind::SpcrNotUart, *b"SPCR", s.base));
        }
    }
    let g = p.gic;
    // GICD_PIDR2 / GICR_PIDR2 at +0xffe8: ArchRev in bits [7:4], 3 or 4 for GICv3/v4.
    let d2 = probe(g.gicd + 0xffe8)
        .unwrap_or_else(|| refuse(Error::new(Kind::GicdUnmapped, *b"APIC", g.gicd)));
    if !matches!((d2 >> 4) & 0xf, 3 | 4) {
        refuse(Error::new(Kind::GicdNotV3, *b"APIC", g.gicd));
    }
    let r2 = probe(g.gicr + 0xffe8)
        .unwrap_or_else(|| refuse(Error::new(Kind::GicrUnmapped, *b"APIC", g.gicr)));
    if !matches!((r2 >> 4) & 0xf, 3 | 4) {
        refuse(Error::new(Kind::GicrNotV3, *b"APIC", g.gicr));
    }
    // GICR_TYPER[63:32] is the redistributor's affinity; compare with MPIDR.
    let aff = probe(g.gicr + 0xc).unwrap_or(0);
    let (freq, c0, c1, mpidr): (u64, u64, u64, u64);
    // SAFETY: EL1 reads of the generic timer and identification registers.
    unsafe {
        asm!("mrs {}, CNTFRQ_EL0", out(reg) freq, options(nomem, nostack));
        asm!("isb; mrs {}, CNTVCT_EL0", out(reg) c0, options(nomem, nostack));
        asm!("mrs {}, MPIDR_EL1", out(reg) mpidr, options(nomem, nostack));
    }
    let mut spin = 0u32;
    loop {
        // SAFETY: as above.
        let now: u64;
        unsafe { asm!("isb; mrs {}, CNTVCT_EL0", out(reg) now, options(nomem, nostack)) }
        spin += 1;
        if now != c0 || spin > 1_000_000 {
            c1 = now;
            break;
        }
    }
    if freq == 0 || c1 == c0 {
        panic_line("acpi", "TIMER_STOPPED");
    }

    // The console is now the UART SPCR named, confirmed above.
    let mut con = Uart(s.base);
    let _ = report::write(&mut con, &p);
    let _ = writeln!(
        con,
        "TIROL ACPI USE uart={:#x} gicd_pidr2={:#x} gicr_pidr2={:#x} gicr_aff={:#x} mpidr_aff={:#x} cntfrq={} counter_moves=1",
        s.base,
        d2,
        r2,
        aff,
        mpidr & 0xff_00ff_ffff,
        freq
    );
    if mode == b'd' {
        let r = mem.bytes(rsdp, 36).unwrap_or(&[]);
        dump(&mut con, "RSDP", r);
        for t in core::iter::once(&p.tables.xsdt).chain(p.tables.iter()) {
            let b = mem.bytes(t.addr, t.len as usize).unwrap_or(&[]);
            let sig = core::str::from_utf8(&t.sig).unwrap_or("????");
            let _ = writeln!(con, "TIROL ACPI BLOB {sig} {:#x} {}", t.addr, t.len);
            dump(&mut con, sig, b);
        }
    }
    let _ = con.write_str("T0 BOOT 14\nT0 END\n");
    off()
}
