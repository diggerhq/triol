//! AZ03 guest: boot QEMU virt without reading its device tree. The stand-in
//! firmware step runs QEMU's ACPI table-loader over fw_cfg (what AAVMF does
//! before it publishes the RSDP); the kernel step then discovers the GIC,
//! timer and console from ACPI alone, checks each device answers, moves its
//! console to the SPCR UART and prints `T0 BOOT 14`.
//!
//! STUB (until AZ02): the RSDP address and the RAM span come from the fw_cfg
//! step below instead of AZ02's boot-info block, and the early console used
//! for failures before SPCR is known is the virt board's fixed PL011.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use tirol_acpi::loader::{self, Files};
use tirol_acpi::{report, Error, Kind, Phys, SPCR_PL011};

global_asm!(include_str!("entry.S"));

extern "C" {
    fn probe_read32(addr: u64) -> u64;
}

/// QEMU virt board facts (docs/system/arm/virt.rst): the fw_cfg MMIO
/// window and the first PL011. Only the stand-in firmware step and the
/// early failure console use them.
const FW_CFG: u64 = 0x0902_0000;
const EARLY_UART: u64 = 0x0900_0000;
const RAM_BASE: u64 = 0x4000_0000;
/// link.ld keeps the first 2 MiB of RAM free for QEMU's DTB.
const DTB_RESERVED: u64 = 0x20_0000;
/// The host loads 16 bytes here (A01's input page) to pick a fault injection.
const INPUT_BASE: u64 = 0x4100_0000;
/// Where the stand-in firmware places the ACPI blobs: the only memory the
/// parser may read (the UEFI memory map's ACPI regions play this part later).
const WINDOW: u64 = 0x4200_0000;
const WINDOW_END: u64 = 0x4400_0000;
/// Unassigned on virt with secure=off (the secure UART slot).
const HOLE: u64 = 0x0904_0000;

struct Uart(u64);

impl Write for Uart {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: self.0 is either the board's PL011 (early) or the SPCR
            // base after probe() confirmed a PL011 or SBSA UART answers there.
            // FR (+0x18) and DR (+0) are 32-bit MMIO registers.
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

fn halt() -> ! {
    loop {
        // SAFETY: interrupts stay masked; the host runner stops QEMU.
        unsafe { asm!("wfe", options(nostack, nomem, preserves_flags)) }
    }
}

fn panic_line(what: &str, detail: &str) -> ! {
    let _ = writeln!(Uart(EARLY_UART), "T0 PANIC {what} {detail}");
    halt()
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
    halt()
}

fn probe(addr: u64) -> Option<u32> {
    // SAFETY: a 32-bit load from an MMIO register or a hole. The vector table
    // turns a data abort at the probe instruction into u64::MAX; no memory is
    // written and interrupts are masked, so nothing else observes the fault.
    let v = unsafe { probe_read32(addr) };
    (v != u64::MAX).then_some(v as u32)
}

// ---- stand-in firmware: fw_cfg and the table-loader (QEMU docs/specs/fw_cfg.rst)

fn fwcfg_select(key: u16) {
    // SAFETY: the fw_cfg selector is a 16-bit big-endian MMIO register at +8.
    unsafe { write_volatile((FW_CFG + 8) as *mut u16, key.to_be()) }
}

fn fwcfg_read(buf: &mut [u8]) {
    for b in buf {
        // SAFETY: byte reads of the fw_cfg data register stream the selected item.
        *b = unsafe { read_volatile(FW_CFG as *const u8) };
    }
}

const MAX_FILES: usize = 4;

struct Blobs {
    name: [[u8; loader::NAME]; MAX_FILES],
    key: [u16; MAX_FILES],
    size: [usize; MAX_FILES],
    addr: [u64; MAX_FILES],
    n: usize,
    next: u64,
}

impl Files for Blobs {
    fn index(&self, name: &[u8]) -> Option<usize> {
        (0..self.n).find(|&i| loader::file_name(&self.name[i]) == name && self.addr[i] != 0)
    }
    fn addr(&self, i: usize) -> u64 {
        self.addr[i]
    }
    fn data(&mut self, i: usize) -> &mut [u8] {
        // SAFETY: addr[i]..+size[i] was allocated inside WINDOW by alloc()
        // for this blob alone; blobs never overlap and nothing else aliases it.
        unsafe { core::slice::from_raw_parts_mut(self.addr[i] as *mut u8, self.size[i]) }
    }
}

/// Look up a fw_cfg file by name in the directory (key 0x19).
fn fwcfg_file(name: &[u8]) -> Option<(u16, usize)> {
    fwcfg_select(0x19);
    let mut n = [0u8; 4];
    fwcfg_read(&mut n);
    for _ in 0..u32::from_be_bytes(n) {
        let mut e = [0u8; 64];
        fwcfg_read(&mut e);
        if loader::file_name(&e[8..]) == name {
            let size = u32::from_be_bytes([e[0], e[1], e[2], e[3]]) as usize;
            return Some((u16::from_be_bytes([e[4], e[5]]), size));
        }
    }
    None
}

fn firmware() -> Result<u64, &'static str> {
    fwcfg_select(0);
    let mut sig = [0u8; 4];
    fwcfg_read(&mut sig);
    if &sig != b"QEMU" {
        return Err("FWCFG_SIGNATURE");
    }
    let (lk, ls) = fwcfg_file(b"etc/table-loader").ok_or("FWCFG_NO_LOADER")?;
    if ls > 0x4000 {
        return Err("FWCFG_LOADER_SIZE");
    }
    let mut script = [0u8; 0x4000];
    let script = &mut script[..ls];
    fwcfg_select(lk);
    fwcfg_read(script);
    let mut b = Blobs {
        name: [[0; loader::NAME]; MAX_FILES],
        key: [0; MAX_FILES],
        size: [0; MAX_FILES],
        addr: [0; MAX_FILES],
        n: 0,
        next: WINDOW,
    };
    for (name, align) in loader::allocations(script) {
        if b.n == MAX_FILES {
            return Err("FWCFG_FILES");
        }
        let (key, size) = fwcfg_file(name).ok_or("FWCFG_NO_FILE")?;
        let align = u64::from(align.max(16));
        if !align.is_power_of_two() {
            return Err("FWCFG_ALIGN");
        }
        let at = (b.next + align - 1) & !(align - 1);
        let end = at + size as u64;
        if end > WINDOW_END {
            return Err("FWCFG_WINDOW");
        }
        b.name[b.n][..name.len()].copy_from_slice(name);
        b.key[b.n] = key;
        b.size[b.n] = size;
        b.addr[b.n] = at;
        b.n += 1;
        b.next = end;
        fwcfg_select(key);
        let i = b.n - 1;
        fwcfg_read(b.data(i));
    }
    let skipped = loader::link(script, &mut b).map_err(|e| e.name())?;
    let rsdp = b.index(b"etc/acpi/rsdp").ok_or("FWCFG_NO_RSDP")?;
    let _ = writeln!(
        Uart(EARLY_UART),
        "TIROL FIRMWARE fwcfg blobs={} window={:#x}-{:#x} write_pointer_skipped={}",
        b.n,
        WINDOW,
        b.next,
        skipped
    );
    // Record the end so GuestMem only exposes what was loaded.
    // SAFETY: single-threaded boot; LOADED is read only after this store.
    unsafe { LOADED_END = b.next };
    Ok(b.addr(rsdp))
}

static mut LOADED_END: u64 = WINDOW;

/// The parser's view of memory: the loaded window, nothing else.
struct GuestMem;

impl Phys for GuestMem {
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        // SAFETY: written once in firmware() before any parser call.
        let end = unsafe { LOADED_END };
        let last = addr.checked_add(len as u64)?;
        if addr < WINDOW || last > end {
            return None;
        }
        // SAFETY: the range lies in RAM the stand-in firmware filled and that
        // nothing writes while the parser holds the slice.
        Some(unsafe { core::slice::from_raw_parts(addr as *const u8, len) })
    }
}

// ---- fault injection (negative controls), chosen by the host's input page

fn mode() -> u8 {
    let mut b = [0u8; 16];
    for (i, x) in b.iter_mut().enumerate() {
        // SAFETY: A01's input page, in RAM below WINDOW and outside the image.
        *x = unsafe { read_volatile((INPUT_BASE + i as u64) as *const u8) };
    }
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

/// Mutate a loaded table as a broken firmware would have left it.
fn inject(rsdp: u64, mode: u8) {
    let Ok(t) = tirol_acpi::tables(&GuestMem, rsdp) else {
        return;
    };
    let table = |sig: &[u8; 4]| {
        let r = t.find(sig)?;
        // SAFETY: the table lies in the loaded window (checked by tables()).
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
            // SAFETY: the RSDP blob is in the loaded window.
            unsafe { *((rsdp + 9) as *mut u8) ^= 0x20 };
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

#[no_mangle]
extern "C" fn boot() -> ! {
    let el: u64;
    // SAFETY: reading CurrentEL has no side effects.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack)) }
    if el != 4 {
        panic_line("boot", "EL");
    }
    // QEMU still places a device tree at the base of RAM for ELF kernels.
    // Erase it first so nothing below can have used it.
    for a in (RAM_BASE..RAM_BASE + DTB_RESERVED).step_by(8) {
        // SAFETY: the 2 MiB below the image (link.ld) hold only QEMU's DTB.
        unsafe { write_volatile(a as *mut u64, 0) };
    }
    let _ = writeln!(
        Uart(EARLY_UART),
        "TIROL DTB erased {:#x}-{:#x}",
        RAM_BASE,
        RAM_BASE + DTB_RESERVED
    );
    let mode = mode();
    let rsdp = firmware().unwrap_or_else(|e| panic_line("firmware", e));
    inject(rsdp, mode);

    // ---- kernel step: ACPI only from here on.
    // STUB (AZ02): the RAM span should come from the UEFI memory map; here it
    // is the part of virt RAM this image and the firmware window occupy.
    let ram = [(RAM_BASE, WINDOW_END)];
    let p = tirol_acpi::discover(&GuestMem, rsdp, &ram).unwrap_or_else(|e| refuse(e));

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
        // SAFETY: RSDP blob in the loaded window, length checked by discover().
        let r = GuestMem.bytes(rsdp, 36).unwrap_or(&[]);
        dump(&mut con, "RSDP", r);
        for t in core::iter::once(&p.tables.xsdt).chain(p.tables.iter()) {
            let b = GuestMem.bytes(t.addr, t.len as usize).unwrap_or(&[]);
            let sig = core::str::from_utf8(&t.sig).unwrap_or("????");
            let _ = writeln!(con, "TIROL ACPI BLOB {sig} {:#x} {}", t.addr, t.len);
            dump(&mut con, sig, b);
        }
    }
    let _ = con.write_str("T0 BOOT 14\n");
    halt()
}
