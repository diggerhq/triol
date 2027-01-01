//! STUB (AZ03): the smallest RSDP/XSDT/FADT walk EC01 needs to reach the MCFG
//! and the DSDT. AZ03's `tirol-acpi` crate (kernel/acpi) owns this job; when
//! it lands, the guest takes `TableRef`s from `tirol_acpi::tables()` and this
//! module shrinks to `sum8` and the `Phys` trait it re-exports. Field offsets
//! follow the ACPI 6.5 specification (UEFI Forum, public).

use crate::{Error, Kind};

/// Read-only physical memory holding firmware tables.
pub trait Phys {
    /// The `len` bytes at `addr`, or `None` when any of them lies outside
    /// memory known to hold firmware tables.
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]>;
}

pub const NONE: [u8; 4] = *b"----";
pub const SDT_HEADER: usize = 36;
const MAX_TABLES: usize = 32;

pub fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
pub fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
pub fn u64_at(b: &[u8], o: usize) -> u64 {
    u32_at(b, o) as u64 | (u32_at(b, o + 4) as u64) << 32
}

/// Sum of bytes modulo 256; a valid checksummed range sums to zero.
pub fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

/// Map, length-check and checksum the table at `addr`.
pub fn table<P: Phys + ?Sized>(mem: &P, addr: u64) -> Result<&[u8], Error> {
    let head = mem
        .bytes(addr, SDT_HEADER)
        .ok_or(Error::table(Kind::TableUnmapped, NONE, addr))?;
    let sig = [head[0], head[1], head[2], head[3]];
    let len = u32_at(head, 4) as usize;
    if len < SDT_HEADER {
        return Err(Error::table(Kind::TableLength, sig, addr));
    }
    let b = mem
        .bytes(addr, len)
        .ok_or(Error::table(Kind::TableUnmapped, sig, addr))?;
    if sum8(b) != 0 {
        return Err(Error::table(Kind::TableChecksum, sig, addr));
    }
    Ok(b)
}

/// Addresses of the tables EC01 reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// None when the firmware publishes no MCFG (e.g. Azure Arm64, where PCI
    /// arrives over VMBus): a clean "no PCI" result, not an error.
    pub mcfg: Option<u64>,
    pub dsdt: u64,
    /// MADT, for the GIC and its ITSes (gic::madt).
    pub madt: Option<u64>,
    /// IORT, for requester ID -> ITS DeviceID (gic::iort_map).
    pub iort: Option<u64>,
    /// SSDTs, which may also hold host bridge devices.
    pub ssdt: [u64; 4],
    pub nssdt: usize,
}

pub fn find<P: Phys + ?Sized>(mem: &P, rsdp: u64) -> Result<Found, Error> {
    let r = mem
        .bytes(rsdp, 36)
        .ok_or(Error::table(Kind::TableUnmapped, NONE, rsdp))?;
    if &r[..8] != b"RSD PTR " || r[15] < 2 {
        return Err(Error::table(Kind::RsdpSignature, NONE, rsdp));
    }
    if sum8(&r[..20]) != 0 || sum8(r) != 0 {
        return Err(Error::table(Kind::RsdpChecksum, NONE, rsdp));
    }
    let xa = u64_at(r, 24);
    let x = table(mem, xa)?;
    if &x[..4] != b"XSDT" {
        return Err(Error::table(Kind::TableLength, NONE, xa));
    }
    let mut f = Found {
        mcfg: None,
        dsdt: 0,
        madt: None,
        iort: None,
        ssdt: [0; 4],
        nssdt: 0,
    };
    let n = ((x.len() - SDT_HEADER) / 8).min(MAX_TABLES);
    for i in 0..n {
        let a = u64_at(x, SDT_HEADER + 8 * i);
        let t = table(mem, a)?;
        match &t[..4] {
            b"MCFG" => f.mcfg = Some(a),
            b"APIC" => f.madt = Some(a),
            b"IORT" => f.iort = Some(a),
            b"SSDT" if f.nssdt < f.ssdt.len() => {
                f.ssdt[f.nssdt] = a;
                f.nssdt += 1;
            }
            b"FACP" => {
                // X_DSDT at 140 (ACPI 2.0+), else DSDT at 40.
                let d = if t.len() >= 148 { u64_at(t, 140) } else { 0 };
                f.dsdt = if d != 0 { d } else { u32_at(t, 40) as u64 };
            }
            _ => {}
        }
    }
    if f.dsdt == 0 {
        return Err(Error::table(Kind::MissingTable, *b"DSDT", xa));
    }
    table(mem, f.dsdt)?;
    Ok(f)
}
