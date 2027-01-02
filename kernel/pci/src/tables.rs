//! Firmware tables through AZ03's parser (`tirol_acpi`, kernel/acpi): the
//! RSDP/XSDT/FADT walk and every checksum are AZ03's; this module picks out
//! the tables EC01 reads and keeps the little-endian field helpers the MCFG,
//! MADT, IORT and `_CRS` decoders share.

use crate::{Error, Kind};
pub use tirol_acpi::{sum8, Phys, SDT_HEADER};

pub const NONE: [u8; 4] = *b"----";

pub fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
pub fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
pub fn u64_at(b: &[u8], o: usize) -> u64 {
    u32_at(b, o) as u64 | (u32_at(b, o + 4) as u64) << 32
}

/// Map, length-check and checksum the table at `addr` (AZ03's `table`).
pub fn table<P: Phys + ?Sized>(mem: &P, addr: u64) -> Result<&[u8], Error> {
    Ok(tirol_acpi::table(mem, addr, None)?.1)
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

/// RSDP -> XSDT -> every table (AZ03's `tables`, all checksums verified),
/// then the ones EC01 needs. A DSDT is required; MCFG, MADT and IORT are not.
pub fn find<P: Phys + ?Sized>(mem: &P, rsdp: u64) -> Result<Found, Error> {
    let t = tirol_acpi::tables(mem, rsdp)?;
    let mut f = Found {
        mcfg: t.find(b"MCFG").map(|r| r.addr),
        dsdt: 0,
        madt: t.find(b"APIC").map(|r| r.addr),
        iort: t.find(b"IORT").map(|r| r.addr),
        ssdt: [0; 4],
        nssdt: 0,
    };
    f.dsdt = t
        .find(b"DSDT")
        .ok_or(Error::table(Kind::MissingTable, *b"DSDT", t.xsdt.addr))?
        .addr;
    for r in t.iter().filter(|r| &r.sig == b"SSDT") {
        if f.nssdt < f.ssdt.len() {
            f.ssdt[f.nssdt] = r.addr;
            f.nssdt += 1;
        }
    }
    Ok(f)
}
