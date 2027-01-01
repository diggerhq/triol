//! The `TIROL ACPI` record: the same lines from the guest and from the host
//! dump reader, so check.py grades both with one parser.
//!
//! ```text
//! TIROL ACPI RSDP 0x<addr> rev=<n> oem=<6 chars> xsdt=0x<addr>
//! TIROL ACPI TABLE <SIG> 0x<addr> len=<n> rev=<n>      one per table
//! TIROL ACPI GIC v=<n> gicd=0x<a> gicr=0x<a> gicr_len=0x<n> gicr_ranges=<n> its=<n> cpus=<n>
//! TIROL ACPI TIMER el1_phys=<gsiv> el1_virt=<gsiv> el2_phys=<gsiv> platform=<n>
//! TIROL ACPI SPCR type=<pl011|sbsa32|sbsa> base=0x<a> access=<n> gsiv=<n> baud=<n>
//! TIROL ACPI DEVICE <path> hid=<id|-> cid=<id|->           one per device
//! TIROL ACPI NAMESPACE devices=<n> dropped=<n> partial=<n> unknown=0x<op>
//! TIROL ACPI VMBUS <path|absent>
//! ```
//!
//! A refusal is one line: `TIROL ACPI FAIL <NAME> <SIG> 0x<addr>`.

use crate::{Error, Platform, SPCR_PL011, SPCR_SBSA, SPCR_SBSA_32};
use core::fmt::{Result, Write};

fn sig<W: Write>(w: &mut W, s: &[u8; 4]) -> Result {
    for &c in s {
        w.write_char(if c.is_ascii_graphic() { c as char } else { '?' })?;
    }
    Ok(())
}

pub fn fail<W: Write>(w: &mut W, e: &Error) -> Result {
    write!(w, "TIROL ACPI FAIL {} ", e.name())?;
    sig(w, &e.sig)?;
    writeln!(w, " {:#x}", e.addr)
}

pub fn spcr_type(t: u8) -> &'static str {
    match t {
        SPCR_PL011 => "pl011",
        SPCR_SBSA_32 => "sbsa32",
        SPCR_SBSA => "sbsa",
        _ => "other",
    }
}

fn id(i: &crate::aml::Id) -> &str {
    if i.is_some() {
        i.as_str()
    } else {
        "-"
    }
}

pub fn write<W: Write>(w: &mut W, p: &Platform) -> Result {
    let t = &p.tables;
    write!(
        w,
        "TIROL ACPI RSDP {:#x} rev={} oem=",
        t.rsdp.addr, t.rsdp.revision
    )?;
    for &c in &t.rsdp.oem {
        w.write_char(if c.is_ascii_graphic() { c as char } else { '_' })?;
    }
    writeln!(w, " xsdt={:#x}", t.rsdp.xsdt)?;
    for r in core::iter::once(&t.xsdt).chain(t.iter()) {
        w.write_str("TIROL ACPI TABLE ")?;
        sig(w, &r.sig)?;
        writeln!(w, " {:#x} len={} rev={}", r.addr, r.len, r.revision)?;
    }
    let g = &p.gic;
    writeln!(
        w,
        "TIROL ACPI GIC v={} gicd={:#x} gicr={:#x} gicr_len={:#x} gicr_ranges={} its={} cpus={}",
        g.version, g.gicd, g.gicr, g.gicr_len, g.gicr_ranges, g.its, g.cpus
    )?;
    let m = &p.timer;
    writeln!(
        w,
        "TIROL ACPI TIMER el1_phys={} el1_virt={} el2_phys={} platform={}",
        m.el1_phys, m.el1_virt, m.el2_phys, m.platform_timers
    )?;
    let s = &p.spcr;
    writeln!(
        w,
        "TIROL ACPI SPCR type={} base={:#x} access={} gsiv={} baud={}",
        spcr_type(s.interface),
        s.base,
        s.access,
        s.gsiv,
        s.baud
    )?;
    let n = &p.namespace;
    for d in n.iter() {
        w.write_str("TIROL ACPI DEVICE ")?;
        d.path.write(w)?;
        writeln!(w, " hid={} cid={}", id(&d.hid), id(&d.cid))?;
    }
    writeln!(
        w,
        "TIROL ACPI NAMESPACE devices={} dropped={} partial={} unknown={:#x}",
        n.count, n.dropped, n.partial, n.first_unknown
    )?;
    w.write_str("TIROL ACPI VMBUS ")?;
    match n.vmbus() {
        Some(d) => d.path.write(w)?,
        None => w.write_str("absent")?,
    }
    w.write_char('\n')
}
