//! Guest interrupt setup after enumeration: MSI-X through the GICv3 ITS
//! (MADT ITS + IORT), or INTx through GICD SPIs (`_PRT` + link `_CRS`) when
//! the MADT has no ITS or there is no IORT. One CPU; MMU off, so every
//! table below is plain uncached RAM the ITS and redistributor read.
//!
//! Delivery is proven end to end: the NVMe controller runs an admin
//! Identify, and its completion must arrive at ICC_IAR1_EL1 as the LPI (or
//! SPI) this module routed, with interrupts masked at PSTATE so the CPU
//! only polls the acknowledge register.

use crate::{refuse, Ecam, Uart};
use core::arch::asm;
use core::fmt::Write;
use core::ptr::{read_volatile, write_volatile};
use tirol_pci::gic::{self, Gic};
use tirol_pci::{aml, config, irq, msix, Config, Error, Function, Kind, Topology};

// Scratch RAM above the stand-in firmware's table window (main.rs WINDOW_END).
const CMDQ: u64 = 0x4400_0000;
const PROP: u64 = 0x4401_0000;
const PEND: u64 = 0x4402_0000; // 64 KiB aligned
const DEVTAB: u64 = 0x4403_0000;
const COLTAB: u64 = 0x4404_0000;
const ITT: u64 = 0x4405_0000;
const ITT_END: u64 = 0x4406_0000;
const NVME_SQ: u64 = 0x4406_0000;
const NVME_CQ: u64 = 0x4406_1000;
const NVME_ID: u64 = 0x4406_2000;
/// LPI INTIDs 8192..16383.
const ID_BITS: u32 = 14;
const PRIORITY: u8 = 0xa0;
const SPURIOUS: u32 = 1023;

fn r32(a: u64) -> u32 {
    // SAFETY: an aligned 32-bit load of a GIC/NVMe register or scratch RAM.
    unsafe { read_volatile(a as *const u32) }
}
fn w32(a: u64, v: u32) {
    // SAFETY: as r32, a store.
    unsafe { write_volatile(a as *mut u32, v) }
}
fn r64(a: u64) -> u64 {
    // SAFETY: an aligned 64-bit load of a GIC/NVMe register or scratch RAM.
    unsafe { read_volatile(a as *const u64) }
}
fn w64(a: u64, v: u64) {
    // SAFETY: as r64, a store.
    unsafe { write_volatile(a as *mut u64, v) }
}
fn zero(a: u64, len: u64) {
    for p in (a..a + len).step_by(8) {
        w64(p, 0);
    }
}

fn dsb() {
    // SAFETY: barriers only.
    unsafe { asm!("dsb sy", "isb", options(nostack, preserves_flags)) }
}

fn ticks() -> (u64, u64) {
    let (now, hz): (u64, u64);
    // SAFETY: reading the generic timer counter and frequency.
    unsafe {
        asm!("isb", "mrs {}, cntvct_el0", out(reg) now, options(nomem, nostack));
        asm!("mrs {}, cntfrq_el0", out(reg) hz, options(nomem, nostack));
    }
    (now, hz)
}

/// Poll `done` for up to `ms` milliseconds of counter time.
fn wait(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let (start, hz) = ticks();
    let limit = hz / 1000 * ms;
    loop {
        if done() {
            return true;
        }
        if ticks().0.wrapping_sub(start) > limit {
            return done();
        }
        core::hint::spin_loop();
    }
}

// ---- CPU interface (ICC_*_EL1 by encoding, IHI 0069H 12.2)

fn iar1() -> u32 {
    let v: u64;
    // SAFETY: ICC_IAR1_EL1 acknowledges the highest-priority pending group 1 interrupt.
    unsafe { asm!("mrs {}, S3_0_C12_C12_0", out(reg) v, options(nostack)) }
    v as u32
}
fn eoir1(intid: u32) {
    // SAFETY: ICC_EOIR1_EL1 ends the interrupt iar1 returned.
    unsafe { asm!("msr S3_0_C12_C12_1, {}", "isb", in(reg) intid as u64, options(nostack)) }
}
fn cpu_interface() {
    // SAFETY: ICC_SRE_EL1.SRE on (system-register interface), priority mask
    // open, group 1 enabled. PSTATE.I stays set: nothing is taken, only polled.
    unsafe {
        asm!(
            "mrs {t}, S3_0_C12_C12_5",
            "orr {t}, {t}, #1",
            "msr S3_0_C12_C12_5, {t}",
            "isb",
            "mov {t}, #0xff",
            "msr S3_0_C4_C6_0, {t}",
            "mov {t}, #1",
            "msr S3_0_C12_C12_7, {t}",
            "isb",
            t = out(reg) _,
            options(nostack),
        )
    }
}

// ---- distributor and redistributor

const GICD_CTLR: u64 = 0x0;
const GICD_IGROUPR: u64 = 0x80;
const GICD_ISENABLER: u64 = 0x100;
const GICD_IPRIORITYR: u64 = 0x400;
const GICD_ICFGR: u64 = 0xc00;
const GICD_IROUTER: u64 = 0x6000;

fn gicd_enable(gicd: u64) -> Result<(), Error> {
    // ARE (bit 4) and EnableGrp1 (bit 1) in the single-security-state view
    // QEMU virt with secure=off presents (DS = 1); RWP (bit 31) clears when done.
    let c = r32(gicd + GICD_CTLR);
    w32(gicd + GICD_CTLR, c | 1 << 4 | 1 << 1);
    if !wait(100, || r32(gicd + GICD_CTLR) & 1 << 31 == 0) {
        return Err(Error::table(Kind::ItsTimeout, *b"GICD", gicd));
    }
    Ok(())
}

fn wake(gicr: u64) -> Result<(), Error> {
    let w = r32(gicr + gic::GICR_WAKER);
    w32(gicr + gic::GICR_WAKER, w & !(1 << 1));
    if !wait(100, || r32(gicr + gic::GICR_WAKER) & 1 << 2 == 0) {
        return Err(Error::table(Kind::ItsTimeout, *b"GICR", gicr));
    }
    Ok(())
}

/// Level-triggered SPI `intid`, group 1, routed to CPU 0 (affinity 0.0.0.0).
fn spi(gicd: u64, intid: u32) {
    let (n, i) = (intid as u64 / 32, intid % 32);
    w32(
        gicd + GICD_IGROUPR + 4 * n,
        r32(gicd + GICD_IGROUPR + 4 * n) | 1 << i,
    );
    let p = gicd + GICD_IPRIORITYR + (intid as u64 & !3);
    let sh = 8 * (intid % 4);
    w32(p, r32(p) & !(0xff << sh) | (PRIORITY as u32) << sh);
    let c = gicd + GICD_ICFGR + 4 * (intid as u64 / 16);
    w32(c, r32(c) & !(2 << (2 * (intid % 16))));
    w64(gicd + GICD_IROUTER + 8 * intid as u64, 0);
    w32(gicd + GICD_ISENABLER + 4 * n, 1 << i);
    dsb();
}

// ---- ITS

struct Its {
    id: u32,
    base: u64,
    /// MAPC target: redistributor PA (PTA) or processor number.
    rd: u64,
    pta: bool,
    ite: u64,
    cwriter: u64,
}

impl Its {
    fn init(id: u32, base: u64, gicr: u64, devices: u32) -> Result<Its, Error> {
        let e = |k| Error::table(k, *b"ITS ", base);
        w32(base + gic::GITS_CTLR, 0);
        if !wait(100, || r32(base + gic::GITS_CTLR) & 1 << 31 != 0) {
            return Err(e(Kind::ItsTimeout));
        }
        let typer = r64(base + gic::GITS_TYPER);
        let pta = typer & 1 << 19 != 0;
        let ite = ((typer >> 4) & 0xf) + 1;
        let devbits = ((typer >> 13) & 0x1f) + 1;
        if u64::from(devices) > 1 << devbits {
            return Err(e(Kind::ItsNoTable));
        }
        let (mut dev, mut col) = (false, false);
        for n in 0..8u64 {
            let a = base + gic::GITS_BASER + 8 * n;
            let old = r64(a);
            let (pa, bytes) = match gic::baser_type(old) {
                gic::BASER_TYPE_DEVICE => (DEVTAB, u64::from(devices) * gic::baser_entry_size(old)),
                gic::BASER_TYPE_COLLECTION => (COLTAB, gic::baser_entry_size(old)),
                _ => continue,
            };
            let pages = bytes.div_ceil(4096).max(1);
            if pages > 16 {
                return Err(e(Kind::ItsNoTable));
            }
            zero(pa, pages * 4096);
            w64(a, gic::baser(old, pa, pages));
            if r64(a) >> 63 == 0 {
                return Err(e(Kind::ItsNoTable));
            }
            match gic::baser_type(old) {
                gic::BASER_TYPE_DEVICE => dev = true,
                _ => col = true,
            }
        }
        // A collection table is optional when GITS_TYPER.HCC covers ICID 0.
        if !dev || (!col && (typer >> 24) & 0xff == 0) {
            return Err(e(Kind::ItsNoTable));
        }
        zero(CMDQ, 4096);
        w64(base + gic::GITS_CBASER, gic::cbaser(CMDQ, 1));
        w64(base + gic::GITS_CWRITER, 0);
        w32(base + gic::GITS_CTLR, 1);
        let rd = if pta {
            gicr
        } else {
            (r64(gicr + gic::GICR_TYPER) >> 8) & 0xffff
        };
        Ok(Its {
            id,
            base,
            rd,
            pta,
            ite,
            cwriter: 0,
        })
    }

    fn cmd(&mut self, c: gic::Command) -> Result<(), Error> {
        for (i, w) in c.iter().enumerate() {
            w64(CMDQ + self.cwriter + 8 * i as u64, *w);
        }
        self.cwriter = (self.cwriter + 32) % 4096;
        dsb();
        w64(self.base + gic::GITS_CWRITER, self.cwriter);
        let (b, cw) = (self.base, self.cwriter);
        let ok = wait(100, || r64(b + gic::GITS_CREADR) & 0xf_ffe0 == cw);
        if !ok || r64(b + gic::GITS_CREADR) & 1 != 0 {
            return Err(Error::table(Kind::ItsTimeout, *b"ITS ", self.base));
        }
        Ok(())
    }
}

/// Redistributor LPI tables: configuration (all disabled until mapped) and
/// pending (zero, PTZ), then EnableLPIs.
fn lpis_on(gicr: u64) {
    zero(PROP, gic::prop_size(ID_BITS) as u64);
    zero(PEND, 0x1_0000);
    w64(gicr + gic::GICR_PROPBASER, gic::propbaser(PROP, ID_BITS));
    w64(gicr + gic::GICR_PENDBASER, gic::pendbaser(PEND));
    dsb();
    w32(gicr + gic::GICR_CTLR, r32(gicr + gic::GICR_CTLR) | 1);
    dsb();
}

// ---- NVMe admin Identify: the interrupt source for the delivery test

fn nvme_identify(
    cfg: &mut Ecam,
    topo: &Topology,
    f: &Function,
    intid: u32,
    kind: Kind,
) -> Result<u16, Error> {
    let err = Error::at(kind, f.bdf);
    let base = topo.cpu(f.bar(0).ok_or(err)?);
    let cmd = cfg.read16(f.bdf, config::COMMAND);
    cfg.write16(
        f.bdf,
        config::COMMAND,
        cmd | config::CMD_MEM | config::CMD_MASTER,
    );
    let dstrd = (r64(base) >> 32) & 0xf;
    w32(base + 0x14, 0);
    if !wait(2000, || r32(base + 0x1c) & 1 == 0) {
        return Err(err);
    }
    zero(NVME_SQ, 0x3000);
    w32(base + 0x24, 3 << 16 | 3);
    w64(base + 0x28, NVME_SQ);
    w64(base + 0x30, NVME_CQ);
    w32(base + 0x14, 1 | 6 << 16 | 4 << 20);
    if !wait(2000, || r32(base + 0x1c) & 3 == 1) {
        return Err(err);
    }
    // Identify Controller: opcode 6, CID 1, PRP1 = NVME_ID, CNS 1.
    w32(NVME_SQ, 0x06 | 1 << 16);
    w64(NVME_SQ + 24, NVME_ID);
    w32(NVME_SQ + 40, 1);
    dsb();
    w32(base + 0x1000, 1);
    let mut got = SPURIOUS;
    wait(2000, || {
        got = iar1();
        got != SPURIOUS
    });
    let cq = r32(NVME_CQ + 12);
    // Consume the completion (CQ0 head doorbell) before EOI, so a level INTx drops.
    w32(base + 0x1000 + (4 << dstrd), 1);
    dsb();
    if got != SPURIOUS {
        eoir1(got);
    }
    if got != intid || cq >> 16 & 1 != 1 || cq >> 17 != 0 {
        let _ = writeln!(
            Uart,
            "TIROL PCI IRQ MISSED {} want={intid} got={got} cqe_status={:#x}",
            f.bdf,
            cq >> 16
        );
        return Err(err);
    }
    Ok(r32(NVME_ID) as u16)
}

fn is_nvme(f: &Function) -> bool {
    f.class == 0x01_08_02
}

// ---- entry

pub struct Acpi<'a> {
    pub madt: Option<(&'a [u8], u64)>,
    pub iort: Option<(&'a [u8], u64)>,
    pub bodies: &'a [&'a [u8]],
}

pub fn setup(cfg: &mut Ecam, topo: &Topology, acpi: &Acpi<'_>) {
    let Some((mb, ma)) = acpi.madt else {
        let _ = writeln!(Uart, "TIROL PCI IRQ NONE reason=NO_MADT");
        return;
    };
    let g = gic::madt(mb, ma).unwrap_or_else(|e| refuse(e));
    let mode = match (g.nits, acpi.iort) {
        (0, _) => "intx reason=NO_ITS",
        (_, None) => "intx reason=NO_IORT",
        _ => "its",
    };
    let _ = writeln!(
        Uart,
        "TIROL PCI IRQ GIC gicd={:#x} gicr={:#x} its={} iort={} mode={mode}",
        g.gicd,
        g.gicr,
        g.nits,
        acpi.iort.is_some() as u8
    );
    wake(g.gicr).unwrap_or_else(|e| refuse(e));
    gicd_enable(g.gicd).unwrap_or_else(|e| refuse(e));
    cpu_interface();
    match acpi.iort {
        Some(iort) if g.nits > 0 => its(cfg, topo, &g, iort).unwrap_or_else(|e| refuse(e)),
        _ => intx(cfg, topo, &g, acpi.bodies).unwrap_or_else(|e| refuse(e)),
    }
}

fn its(cfg: &mut Ecam, topo: &Topology, g: &Gic, (ib, ia): (&[u8], u64)) -> Result<(), Error> {
    const NONE: Option<gic::MsiTarget> = None;
    let mut target = [NONE; tirol_pci::enumerate::MAX_FUNCTIONS];
    let mut devices = 1;
    for (i, f) in topo.iter().enumerate() {
        if f.msix.is_some() {
            let t = gic::iort_map(ib, ia, topo.host.ecam.seg, f.bdf.rid()).map_err(|mut e| {
                e.bdf = Some(f.bdf);
                e
            })?;
            if !g.its().iter().any(|&(id, _)| id == t.its_id) {
                return Err(Error::at(Kind::IortNotIts, f.bdf));
            }
            devices = devices.max(t.device_id + 1);
            target[i] = Some(t);
        }
    }
    lpis_on(g.gicr);
    let mut its: [Option<Its>; gic::MAX_ITS] = [None, None, None, None];
    for (k, &(id, base)) in g.its().iter().enumerate() {
        if target.iter().flatten().any(|t| t.its_id == id) {
            let mut x = Its::init(id, base, g.gicr, devices)?;
            x.cmd(gic::mapc(0, x.rd, x.pta))?;
            x.cmd(gic::sync(x.rd, x.pta))?;
            its[k] = Some(x);
        }
    }
    let (mut lpi, mut itt) = (gic::LPI_BASE, ITT);
    let mut first = [0u32; tirol_pci::enumerate::MAX_FUNCTIONS];
    for (i, f) in topo.iter().enumerate() {
        let (Some(t), Some(m)) = (target[i], msix::table(topo, f)) else {
            continue;
        };
        let x = its
            .iter_mut()
            .flatten()
            .find(|x| x.id == t.its_id)
            .ok_or(Error::at(Kind::IortNotIts, f.bdf))?;
        let bits = irq::event_bits(m.vectors);
        let size = ((1u64 << bits) * x.ite).next_multiple_of(256);
        let last = lpi + u32::from(m.vectors) - 1;
        if itt + size > ITT_END || last >= 1 << ID_BITS {
            return Err(Error::at(Kind::ItsNoTable, f.bdf));
        }
        zero(itt, size);
        x.cmd(gic::mapd(t.device_id, itt, bits))?;
        for ev in 0..u32::from(m.vectors) {
            let p = PROP + u64::from(lpi + ev - gic::LPI_BASE);
            // SAFETY: a byte of the LPI configuration table zeroed in lpis_on.
            unsafe { write_volatile(p as *mut u8, gic::lpi_config(PRIORITY)) };
            x.cmd(gic::mapti(t.device_id, ev, lpi + ev, 0))?;
            let e = msix::entry(x.base + gic::GITS_TRANSLATER, ev, true);
            for (j, d) in e.iter().enumerate() {
                w32(m.table + msix::entry_offset(ev as u16) + 4 * j as u64, *d);
            }
        }
        let _ = writeln!(
            Uart,
            "TIROL PCI MSI {} its={} devid={:#x} vectors={} lpi={}-{} doorbell={:#x}",
            f.bdf,
            t.its_id,
            t.device_id,
            m.vectors,
            lpi,
            last,
            x.base + gic::GITS_TRANSLATER
        );
        first[i] = lpi;
        lpi = last + 1;
        itt += size;
    }
    for x in its.iter_mut().flatten() {
        x.cmd(gic::invall(0))?;
        x.cmd(gic::sync(x.rd, x.pta))?;
    }
    // Delivery: NVMe vector 0 (the admin completion queue) unmasked.
    let Some((i, f)) = topo
        .iter()
        .enumerate()
        .find(|(i, f)| is_nvme(f) && first[*i] != 0)
    else {
        let _ = writeln!(Uart, "TIROL PCI IRQ TEST none");
        return Ok(());
    };
    let m = msix::table(topo, f).ok_or(Error::at(Kind::NoInterrupt, f.bdf))?;
    w32(m.table + msix::entry_offset(0) + 12, 0);
    msix::enable(cfg, f);
    let vid = nvme_identify(cfg, topo, f, first[i], Kind::LpiNotDelivered)?;
    let _ = writeln!(
        Uart,
        "TIROL PCI IRQ DELIVERED {} msix vector=0 intid={} identify_vid={vid:#06x}",
        f.bdf, first[i]
    );
    Ok(())
}

/// The GSI of root-bus `slot`, pin `pin` (0 = INTA) from the host bridge's
/// `_PRT`, and the link device name when it goes through one.
fn prt_gsi(topo: &Topology, bodies: &[&[u8]], slot: u8, pin: u8) -> Option<(u32, Option<[u8; 4]>)> {
    let (blk, s, e) = topo.host.prt?;
    match aml::prt_lookup(bodies.get(blk)?, (s, e), slot, pin)? {
        aml::PrtSource::Gsi(g) => Some((g, None)),
        aml::PrtSource::Link(n, index) => bodies.iter().enumerate().find_map(|(k, b)| {
            let mut w = aml::Found::new();
            w.want = Some(n);
            aml::walk(b, k, &mut w);
            let aml::Crs::Buffer(o, l) = w.want_crs else {
                return None;
            };
            Some((aml::crs_interrupt(b.get(o..o + l)?, index)?, Some(n)))
        }),
    }
}

fn intx(cfg: &mut Ecam, topo: &Topology, g: &Gic, bodies: &[&[u8]]) -> Result<(), Error> {
    let mut test = None;
    for f in topo.iter().filter(|f| f.pin != 0) {
        let route = irq::intx_root(topo, f)
            .and_then(|(slot, pin)| Some((slot, pin, prt_gsi(topo, bodies, slot, pin)?)));
        let Some((slot, pin, (gsi, link))) = route else {
            let _ = writeln!(Uart, "TIROL PCI INTX {} pin={} none", f.bdf, f.pin);
            continue;
        };
        let _ = write!(
            Uart,
            "TIROL PCI INTX {} pin={} root_slot={slot} root_pin={} gsi={gsi}",
            f.bdf,
            (b'A' + f.pin - 1) as char,
            (b'A' + pin) as char
        );
        match link {
            Some(n) => {
                let _ = writeln!(Uart, " link={}", core::str::from_utf8(&n).unwrap_or("?"));
            }
            None => {
                let _ = writeln!(Uart);
            }
        }
        if is_nvme(f) && test.is_none() {
            test = Some((*f, gsi));
        }
    }
    let Some((f, gsi)) = test else {
        let _ = writeln!(Uart, "TIROL PCI IRQ TEST none");
        return Ok(());
    };
    if !(32..1020).contains(&gsi) {
        return Err(Error::at(Kind::NoInterrupt, f.bdf));
    }
    spi(g.gicd, gsi);
    msix::disable(cfg, &f);
    let c = cfg.read16(f.bdf, config::COMMAND);
    cfg.write16(f.bdf, config::COMMAND, c & !config::CMD_INTX_DISABLE);
    let vid = nvme_identify(cfg, topo, &f, gsi, Kind::IntxNotDelivered)?;
    let _ = writeln!(
        Uart,
        "TIROL PCI IRQ DELIVERED {} intx pin={} intid={gsi} identify_vid={vid:#06x}",
        f.bdf,
        (b'A' + f.pin - 1) as char
    );
    Ok(())
}
