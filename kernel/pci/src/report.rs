//! Serial records, one fact per line, graded by check.py.

use crate::enumerate::Topology;
use crate::host::{cpu_range, HostBridge, McfgEntry};
use crate::Error;
use core::fmt::{Result, Write};

fn name<W: Write>(w: &mut W, s: &[u8; 4]) -> Result {
    w.write_str(core::str::from_utf8(s).unwrap_or("????"))
}

pub fn mcfg<W: Write>(w: &mut W, e: &McfgEntry) -> Result {
    writeln!(
        w,
        "TIROL PCI MCFG seg={} ecam={:#x} bus={}-{}",
        e.seg, e.base, e.start, e.end
    )
}

pub fn host<W: Write>(w: &mut W, h: &HostBridge) -> Result {
    w.write_str("TIROL PCI HOST ")?;
    name(w, &h.name[0])?;
    w.write_char('.')?;
    name(w, &h.name[1])?;
    write!(
        w,
        " pcie={} seg={} uid={} bus={}-{}",
        h.pcie as u8, h.ecam.seg, h.uid, h.bus.0, h.bus.1
    )?;
    for (k, r) in [
        ("mem32", h.res.mem32),
        ("mem64", h.res.mem64),
        ("io", h.res.io),
    ] {
        match r {
            Some(r) => {
                let (lo, hi) = cpu_range(&r);
                write!(w, " {k}={lo:#x}-{hi:#x}")?;
                if r.offset != 0 {
                    write!(w, " {k}_bus={:#x}-{:#x}", r.base, r.end())?;
                }
            }
            None => write!(w, " {k}=-")?,
        }
    }
    w.write_char('\n')
}

fn win<W: Write>(w: &mut W, k: &str, r: Option<(u64, u64)>) -> Result {
    match r {
        Some((a, b)) => write!(w, " {k}={a:#x}-{b:#x}"),
        None => write!(w, " {k}=-"),
    }
}

pub fn topology<W: Write>(w: &mut W, t: &Topology) -> Result {
    for f in t.iter() {
        write!(
            w,
            "TIROL PCI FN {} {:04x}:{:04x} class={:06x} rev={} hdr={}",
            f.bdf, f.vendor, f.device, f.class, f.revision, f.header
        )?;
        match f.pcie_type {
            Some(p) => write!(w, " pcie_type={p}")?,
            None => w.write_str(" pcie_type=-")?,
        }
        writeln!(w, " pin={}", f.pin)?;
        for b in f.bars() {
            write!(
                w,
                "TIROL PCI BAR {} {} {}{} size={:#x} addr={:#x}",
                f.bdf,
                b.index,
                b.kind.name(),
                if b.prefetch { " pref" } else { "" },
                b.size,
                b.addr
            )?;
            if t.cpu(b) != b.addr {
                write!(w, " cpu={:#x}", t.cpu(b))?;
            }
            w.write_char('\n')?;
        }
        if let Some(br) = f.bridge {
            write!(
                w,
                "TIROL PCI BRIDGE {} bus={}-{} pref64={}",
                f.bdf, br.secondary, br.subordinate, br.pref64 as u8
            )?;
            win(w, "io", br.io)?;
            win(w, "mem", br.mem)?;
            win(w, "pref", br.pref)?;
            w.write_char('\n')?;
        }
        if let Some(m) = f.msix {
            writeln!(
                w,
                "TIROL PCI MSIX {} vectors={} table=bar{}+{:#x} pba=bar{}+{:#x}",
                f.bdf, m.vectors, m.table_bar, m.table_off, m.pba_bar, m.pba_off
            )?;
        }
    }
    writeln!(
        w,
        "TIROL PCI SUMMARY functions={} buses={}-{}",
        t.count, t.host.bus.0, t.last_bus
    )
}

/// `TIROL PCI FAIL <NAME> ...` with whatever the error locates.
pub fn fail<W: Write>(w: &mut W, e: &Error) -> Result {
    write!(w, "TIROL PCI FAIL {}", e.name())?;
    match e.bdf {
        Some(b) => {
            write!(w, " {b}")?;
            if e.bar == 0xff {
                w.write_str(" window")?;
            } else if e.size != 0 {
                write!(w, " bar={}", e.bar)?;
            }
            if e.size != 0 {
                write!(w, " size={:#x}", e.size)?;
            }
        }
        None => {
            w.write_char(' ')?;
            name(w, &e.sig)?;
            write!(w, " {:#x}", e.addr)?;
        }
    }
    if let Some((a, b, owner)) = e.window {
        write!(w, " window={a:#x}-{b:#x}")?;
        match owner {
            Some(o) => write!(w, " of={o}")?,
            None => w.write_str(" of=host")?,
        }
    }
    w.write_char('\n')
}
