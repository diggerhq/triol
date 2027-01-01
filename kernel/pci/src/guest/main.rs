//! EC01 guest: find the PCIe host bridge from ACPI on QEMU virt, enumerate
//! ECAM, assign BARs and bridge windows, and print every function.
//!
//! STUB (AZ02): the stand-in firmware step runs QEMU's ACPI table-loader over
//! fw_cfg to get the RSDP (what AAVMF does before it publishes it), and the
//! RAM span comes from probing (ram_size) instead of the UEFI memory map.
//! STUB (AZ03): the RSDP -> XSDT -> MCFG/DSDT walk is `tirol_pci::tables`.
//! The console is the virt board's fixed PL011 (AZ03 moves it to SPCR).
#![no_std]
#![no_main]

mod irq;
mod loader;

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use loader::Files;
use tirol_pci::tables::{self, Phys};
use tirol_pci::{aml, enumerate, host_bridge, report, Bdf, Config, Error, Mcfg, Topology};

global_asm!(include_str!("../entry.S"));

extern "C" {
    fn probe_read32(addr: u64) -> u64;
}

const FW_CFG: u64 = 0x0902_0000;
const UART: u64 = 0x0900_0000;
const RAM_BASE: u64 = 0x4000_0000;
const DTB_RESERVED: u64 = 0x20_0000;
const INPUT_BASE: u64 = 0x4100_0000;
const WINDOW: u64 = 0x4200_0000;
const WINDOW_END: u64 = 0x4400_0000;

struct Uart;

impl Write for Uart {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: the virt board's PL011; FR (+0x18) and DR (+0) are
            // 32-bit MMIO registers.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {
                    core::hint::spin_loop();
                }
                write_volatile(UART as *mut u32, u32::from(b));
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
    let _ = writeln!(Uart, "T0 PANIC {what} {detail}");
    halt()
}

fn refuse(e: Error) -> ! {
    let _ = report::fail(&mut Uart, &e);
    panic_line("pci", e.name())
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    panic_line("rust", "panic")
}

#[no_mangle]
extern "C" fn boot_fault(esr: u64, elr: u64, far: u64) -> ! {
    let _ = writeln!(
        Uart,
        "T0 PANIC exception esr={esr:#x} elr={elr:#x} far={far:#x}"
    );
    halt()
}

// ---- stand-in firmware (STUB for AZ02): fw_cfg, docs/specs/fw_cfg.rst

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
        // SAFETY: addr[i]..+size[i] was allocated inside WINDOW for this blob
        // alone; blobs never overlap and nothing else aliases it.
        unsafe { core::slice::from_raw_parts_mut(self.addr[i] as *mut u8, self.size[i]) }
    }
}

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

/// virt RAM is one span from RAM_BASE up to at most 255 GiB (the high ECAM
/// and MMIO start at 256 GiB), and loads between its end and there take a
/// data abort (unassigned). Find the end by binary search at 1 MiB granularity, as
/// a firmware would size memory before it hands over its map.
fn ram_size() -> u64 {
    let (mut lo, mut hi) = (1u64, 255 * 1024 + 1); // MiB: lo present, hi absent
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        // SAFETY: a 32-bit load; a data abort returns u64::MAX via the fixup.
        let v = unsafe { probe_read32(RAM_BASE + (mid << 20) - 4) };
        if v == u64::MAX {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo << 20
}

static mut LOADED_END: u64 = WINDOW;

/// Returns (RSDP address, RAM size).
fn firmware() -> Result<(u64, u64), &'static str> {
    fwcfg_select(0);
    let mut sig = [0u8; 4];
    fwcfg_read(&mut sig);
    if &sig != b"QEMU" {
        return Err("FWCFG_SIGNATURE");
    }
    let ram = ram_size();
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
        b.size[b.n] = size;
        b.addr[b.n] = at;
        b.n += 1;
        b.next = end;
        fwcfg_select(key);
        let i = b.n - 1;
        fwcfg_read(b.data(i));
    }
    loader::link(script, &mut b).map_err(|e| e.name())?;
    let rsdp = b.index(b"etc/acpi/rsdp").ok_or("FWCFG_NO_RSDP")?;
    // SAFETY: single-threaded boot; read only after this store.
    unsafe { LOADED_END = b.next };
    Ok((b.addr(rsdp), ram))
}

/// The table parser's view of memory: the loaded window, nothing else.
struct GuestMem;

impl Phys for GuestMem {
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        // SAFETY: written once in firmware() before any parser call.
        let end = unsafe { LOADED_END };
        let last = addr.checked_add(len as u64)?;
        if addr < WINDOW || last > end {
            return None;
        }
        // SAFETY: RAM the stand-in firmware filled; nothing writes it while
        // the parser holds the slice.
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
    if &b[..8] == b"PCI-MODE" {
        b[8]
    } else {
        b'n'
    }
}

fn table_mut(addr: u64) -> &'static mut [u8] {
    let len = GuestMem
        .bytes(addr, 8)
        .map_or(0, |h| tables::u32_at(h, 4) as usize);
    if GuestMem.bytes(addr, len).is_none() {
        return &mut [];
    }
    // SAFETY: the table lies in the loaded window (checked just above).
    unsafe { core::slice::from_raw_parts_mut(addr as *mut u8, len) }
}

fn fix_checksum(t: &mut [u8]) {
    t[9] = 0;
    t[9] = 0u8.wrapping_sub(tables::sum8(t));
}

/// Mutate the loaded tables as a broken firmware would have left them.
fn inject(f: &tables::Found, mode: u8) {
    match (mode, f.madt, f.iort) {
        // The MADT's ITS structures retyped as reserved: a GIC without an
        // ITS, as on Azure Arm64. MSI-X is off; INTx must carry interrupts.
        (b'i', Some(a), _) => {
            let t = table_mut(a);
            let mut o = 44;
            while o + 2 <= t.len() && t[o + 1] >= 2 {
                if t[o] == 0x0f {
                    t[o] = 0x7f;
                }
                o += t[o + 1] as usize;
            }
            fix_checksum(t);
        }
        // IORT root complex ID mappings broken: 'o' moves every input base to
        // 0x8000 (no RID below maps: refused by name); 'd' moves every output
        // base to 1 (each DeviceID off by one: the ITS drops the NVMe's MSI,
        // which the delivery test must notice).
        (b'o' | b'd', _, Some(a)) => {
            let (field, v) = if mode == b'o' { (0, 0x8000u32) } else { (8, 1) };
            let t = table_mut(a);
            if t.len() >= 48 {
                let mut o = tables::u32_at(t, 40) as usize;
                for _ in 0..tables::u32_at(t, 36).min(64) {
                    let Some(l) = t.get(o + 1..o + 3) else { break };
                    let l = u16::from_le_bytes([l[0], l[1]]) as usize;
                    if l < 16 {
                        break;
                    }
                    if t[o] == 2 {
                        let (n, at) =
                            (tables::u32_at(t, o + 8), tables::u32_at(t, o + 12) as usize);
                        for i in 0..n.min(64) as usize {
                            let m = o + at + 20 * i + field;
                            if m + 4 <= (o + l).min(t.len()) {
                                t[m..m + 4].copy_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                    o += l;
                }
                fix_checksum(t);
            }
        }
        _ => {}
    }
    let Some(mcfg) = f.mcfg else { return };
    let m = table_mut(mcfg);
    let d = table_mut(f.dsdt);
    if m.len() < 60 || d.len() < 40 {
        return;
    }
    match mode {
        // MCFG removed from the XSDT (as on Azure Arm64): no PCI, boot on.
        b'm' => {
            m[..4].copy_from_slice(b"XXXX");
            fix_checksum(m);
        }
        // MCFG ECAM base moved onto RAM.
        b'r' => {
            m[44..52].copy_from_slice(&RAM_BASE.to_le_bytes());
            fix_checksum(m);
        }
        // MCFG covers buses 0-15 only; the _CRS says 0-255.
        b'b' => {
            m[55] = 15;
            fix_checksum(m);
        }
        // PCI0 _CRS 32-bit window cut to 4 KiB: no BAR fits.
        b'w' => {
            // DWordMemory: tag 0x87, length 0x17; _MIN at +10, _MAX +14, _LEN +22.
            let mut i = 36;
            while i + 26 <= d.len() {
                if d[i] == 0x87 && d[i + 1] == 0x17 && d[i + 2] == 0 && d[i + 3] == 0 {
                    let min = tables::u32_at(d, i + 10);
                    d[i + 14..i + 18].copy_from_slice(&(min + 0xfff).to_le_bytes());
                    d[i + 22..i + 26].copy_from_slice(&0x1000u32.to_le_bytes());
                    break;
                }
                i += 1;
            }
            fix_checksum(d);
        }
        _ => {}
    }
}

// ---- ECAM

struct Ecam {
    base: u64,
    start: u8,
}

impl Ecam {
    fn addr(&self, f: Bdf, off: u16) -> u64 {
        self.base + (f.ecam_offset() - ((self.start as u64) << 20)) + u64::from(off & 0xffc)
    }
}

impl Config for Ecam {
    fn read32(&mut self, f: Bdf, off: u16) -> u32 {
        // SAFETY: a 32-bit load inside the ECAM window the MCFG named (bus
        // range checked by host_bridge). A data abort reads as all ones,
        // which enumeration treats as an absent function.
        let v = unsafe { probe_read32(self.addr(f, off)) };
        v as u32
    }
    fn write32(&mut self, f: Bdf, off: u16, v: u32) {
        // SAFETY: a 32-bit store to a config register of a function the scan found.
        unsafe { write_volatile(self.addr(f, off) as *mut u32, v) }
    }
}

static mut TOPO: Option<Topology> = None;

#[no_mangle]
extern "C" fn boot() -> ! {
    let el: u64;
    // SAFETY: reading CurrentEL has no side effects.
    unsafe { asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack)) }
    if el != 4 {
        panic_line("boot", "EL");
    }
    // QEMU places a device tree at the base of RAM for ELF kernels; erase it
    // so nothing below can have used it.
    for a in (RAM_BASE..RAM_BASE + DTB_RESERVED).step_by(8) {
        // SAFETY: the 2 MiB below the image (link.ld) hold only QEMU's DTB.
        unsafe { write_volatile(a as *mut u64, 0) };
    }
    let mode = mode();
    let (rsdp, ram_size) = firmware().unwrap_or_else(|e| panic_line("firmware", e));
    let ram = [(RAM_BASE, RAM_BASE + ram_size)];
    let _ = writeln!(
        Uart,
        "TIROL PCI FIRMWARE dtb=erased ram={:#x}-{:#x} mode={}",
        RAM_BASE,
        RAM_BASE + ram_size - 1,
        mode as char
    );
    let t = tables::find(&GuestMem, rsdp).unwrap_or_else(|e| refuse(e));
    inject(&t, mode);

    // ---- kernel step: ACPI and config space only from here on.
    let t = tables::find(&GuestMem, rsdp).unwrap_or_else(|e| refuse(e));
    let Some(ma) = t.mcfg else {
        // No MCFG: this platform has no ECAM PCIe (Azure Arm64 uses VMBus).
        let _ = Uart.write_str("TIROL PCI NONE reason=NO_MCFG\nT0 BOOT 14\n");
        halt()
    };
    let mb = tables::table(&GuestMem, ma).unwrap_or_else(|e| refuse(e));
    let mcfg = Mcfg::parse(mb, ma, &ram).unwrap_or_else(|e| refuse(e));
    let dsdt = tables::table(&GuestMem, t.dsdt).unwrap_or_else(|e| refuse(e));
    let mut bodies: [&[u8]; 5] = [&dsdt[36..], &[], &[], &[], &[]];
    let mut found = aml::Found::new();
    aml::walk(bodies[0], 0, &mut found);
    for i in 0..t.nssdt {
        if let Ok(s) = tables::table(&GuestMem, t.ssdt[i]) {
            bodies[i + 1] = &s[36..];
            aml::walk(bodies[i + 1], i + 1, &mut found);
        }
    }
    let mut functions = 0;
    for e in mcfg.iter() {
        let _ = report::mcfg(&mut Uart, e);
        let h = host_bridge(e, &found, &bodies, &ram).unwrap_or_else(|e| refuse(e));
        let _ = report::host(&mut Uart, &h);
        let mut cfg = Ecam {
            base: e.base,
            start: e.start,
        };
        // SAFETY: single-threaded boot; TOPO is only touched here.
        let topo = unsafe { &mut *core::ptr::addr_of_mut!(TOPO) }.insert(Topology::new(h));
        enumerate(&mut cfg, topo).unwrap_or_else(|e| refuse(e));
        let _ = report::topology(&mut Uart, topo);
        functions += topo.count;
    }
    if functions == 0 {
        panic_line("pci", "NO_FUNCTIONS");
    }
    // Interrupts for the (single, on virt) host bridge's functions.
    let sdt = |a: Option<u64>| a.and_then(|a| tables::table(&GuestMem, a).ok().map(|b| (b, a)));
    let acpi = irq::Acpi {
        madt: sdt(t.madt),
        iort: sdt(t.iort),
        bodies: &bodies,
    };
    // SAFETY: single-threaded boot; the enumeration above is finished.
    if let Some(topo) = unsafe { &*core::ptr::addr_of!(TOPO) } {
        let mut cfg = Ecam {
            base: topo.host.ecam.base,
            start: topo.host.ecam.start,
        };
        irq::setup(&mut cfg, topo, &acpi);
    }
    let _ = Uart.write_str("T0 BOOT 14\n");
    halt()
}
