//! GICv3 ITS routing for MSI-X (Arm IHI 0069H, GICv3/v4 architecture
//! specification, chapters 5 and 6), and the two firmware tables that name
//! it: the MADT GIC structures (ACPI 6.5 section 5.2.12) and the IORT root
//! complex ID mappings (Arm DEN 0049E). Pure: the guest does the MMIO.
//!
//! STUB (AZ03): the MADT walk here keeps only what EC01 needs (GICD, GICR,
//! ITS bases); AZ03's `tirol_acpi` MADT parse replaces it.

use crate::tables::{u16_at, u32_at, u64_at, SDT_HEADER};
use crate::{Error, Kind};

pub const MAX_ITS: usize = 4;

/// What the MADT says about the interrupt controller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gic {
    pub gicd: u64,
    /// First GICR discovery range (one CPU on QEMU and in EC01's guest).
    pub gicr: u64,
    /// (ITS ID, physical base) per GIC ITS structure.
    pub its: [(u32, u64); MAX_ITS],
    pub nits: usize,
}

impl Gic {
    pub fn its(&self) -> &[(u32, u64)] {
        &self.its[..self.nits]
    }
}

pub fn madt(b: &[u8], addr: u64) -> Result<Gic, Error> {
    let bad = Error::table(Kind::MadtMalformed, *b"APIC", addr);
    let mut g = Gic::default();
    let mut o = SDT_HEADER + 8;
    while o < b.len() {
        if o + 2 > b.len() {
            return Err(bad);
        }
        let (t, l) = (b[o], b[o + 1] as usize);
        if l < 2 || o + l > b.len() {
            return Err(bad);
        }
        let s = &b[o..o + l];
        match t {
            // GICC: GICR base address at 68 when the GICR structure is absent.
            0x0b if l >= 76 && g.gicr == 0 => g.gicr = u64_at(s, 68),
            0x0c if l >= 16 => g.gicd = u64_at(s, 8),
            0x0e if l >= 16 => g.gicr = u64_at(s, 4),
            0x0f if l >= 16 && g.nits < MAX_ITS => {
                g.its[g.nits] = (u32_at(s, 4), u64_at(s, 8));
                g.nits += 1;
            }
            _ => {}
        }
        o += l;
    }
    if g.gicd == 0 || g.gicr == 0 {
        return Err(bad);
    }
    Ok(g)
}

/// Where a requester ID's MSIs go: the ITS and the DeviceID it sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsiTarget {
    pub its_id: u32,
    pub device_id: u32,
}

const IORT_ITS_GROUP: u8 = 0;
const IORT_ROOT_COMPLEX: u8 = 2;

/// Follow the IORT root complex node of `segment` for requester ID `rid`.
/// Only direct RC -> ITS group mappings are followed; an SMMU in between is
/// refused by name (EC01 does not program SMMUs).
pub fn iort_map(b: &[u8], addr: u64, segment: u16, rid: u16) -> Result<MsiTarget, Error> {
    let bad = Error::table(Kind::IortMalformed, *b"IORT", addr);
    if b.len() < 48 {
        return Err(bad);
    }
    let n = u32_at(b, 36) as usize;
    let mut o = u32_at(b, 40) as usize;
    let node = |o: usize| -> Result<&[u8], Error> {
        let h = b.get(o..o + 16).ok_or(bad)?;
        let l = u16_at(h, 1) as usize;
        b.get(o..o + l).filter(|_| l >= 16).ok_or(bad)
    };
    for _ in 0..n.min(64) {
        let s = node(o)?;
        if s[0] == IORT_ROOT_COMPLEX && s.len() >= 32 && u32_at(s, 28) == segment as u32 {
            let maps = u32_at(s, 8) as usize;
            let at = u32_at(s, 12) as usize;
            for i in 0..maps.min(64) {
                let m = s.get(at + 20 * i..at + 20 * i + 20).ok_or(bad)?;
                let (base, count, out, r, flags) = (
                    u32_at(m, 0),
                    u32_at(m, 4),
                    u32_at(m, 8),
                    u32_at(m, 12) as usize,
                    u32_at(m, 16),
                );
                let rid = rid as u32;
                // Single-mapping entries (flags bit 0) do not apply to RIDs.
                if flags & 1 != 0 || rid < base || rid - base > count {
                    continue;
                }
                let t = node(r)?;
                if t[0] != IORT_ITS_GROUP {
                    return Err(Error::table(Kind::IortNotIts, *b"IORT", addr));
                }
                if t.len() < 24 || u32_at(t, 16) == 0 {
                    return Err(bad);
                }
                return Ok(MsiTarget {
                    its_id: u32_at(t, 20),
                    device_id: out + (rid - base),
                });
            }
            return Err(Error::table(Kind::IortNoMapping, *b"IORT", addr));
        }
        o += s.len();
    }
    Err(Error::table(Kind::IortNoMapping, *b"IORT", addr))
}

// ---- ITS registers and commands (IHI 0069H 12.19, 5.3)

pub const GITS_CTLR: u64 = 0x0;
pub const GITS_TYPER: u64 = 0x8;
pub const GITS_CBASER: u64 = 0x80;
pub const GITS_CWRITER: u64 = 0x88;
pub const GITS_CREADR: u64 = 0x90;
pub const GITS_BASER: u64 = 0x100;
/// In the translation register frame (ITS base + 64 KiB).
pub const GITS_TRANSLATER: u64 = 0x1_0040;

pub const GICR_CTLR: u64 = 0x0;
pub const GICR_TYPER: u64 = 0x8;
pub const GICR_WAKER: u64 = 0x14;
pub const GICR_PROPBASER: u64 = 0x70;
pub const GICR_PENDBASER: u64 = 0x78;

/// First LPI INTID.
pub const LPI_BASE: u32 = 8192;

pub const BASER_TYPE_DEVICE: u64 = 1;
pub const BASER_TYPE_COLLECTION: u64 = 4;

pub fn baser_type(v: u64) -> u64 {
    (v >> 56) & 7
}
pub fn baser_entry_size(v: u64) -> u64 {
    ((v >> 48) & 0x1f) + 1
}
/// Flat table of `pages` 4 KiB pages at `pa`, valid, inner write-back.
pub fn baser(old: u64, pa: u64, pages: u64) -> u64 {
    let keep = old & (0x7 << 56 | 0x1f << 48);
    1 << 63 | 0b111 << 59 | keep | 0b01 << 10 | (pa & 0xffff_ffff_f000) | (pages - 1)
}
/// Command queue of `pages` 4 KiB pages at `pa`.
pub fn cbaser(pa: u64, pages: u64) -> u64 {
    1 << 63 | 0b111 << 59 | 0b01 << 10 | (pa & 0xffff_ffff_f000) | (pages - 1)
}
/// PROPBASER: `id_bits` INTID bits, configuration table at `pa`.
pub fn propbaser(pa: u64, id_bits: u32) -> u64 {
    0b111 << 7 | 0b01 << 10 | (pa & 0xffff_ffff_f000) | (id_bits as u64 - 1)
}
/// PENDBASER: pending table at `pa` (64 KiB aligned), PTZ set (it is zero).
pub fn pendbaser(pa: u64) -> u64 {
    1 << 62 | 0b111 << 7 | 0b01 << 10 | (pa & 0xffff_ffff_0000)
}
/// Bytes of LPI configuration table for `id_bits`.
pub const fn prop_size(id_bits: u32) -> usize {
    (1usize << id_bits) - LPI_BASE as usize
}
/// LPI configuration byte: priority, group 1 (implicit), enabled.
pub const fn lpi_config(priority: u8) -> u8 {
    (priority & 0xfc) | 1
}

pub type Command = [u64; 4];

/// MAPD: DeviceID -> ITT at `itt` (256-byte aligned) for `event_bits`.
pub fn mapd(device: u32, itt: u64, event_bits: u32) -> Command {
    [
        (device as u64) << 32 | 0x08,
        (event_bits.max(1) - 1) as u64,
        1 << 63 | (itt & 0xf_ffff_ffff_ff00),
        0,
    ]
}
/// MAPC: collection `icid` -> redistributor `rd` (PA if GITS_TYPER.PTA,
/// else processor number).
pub fn mapc(icid: u16, rd: u64, pta: bool) -> Command {
    let rd = if pta { rd >> 16 } else { rd };
    [
        0x09,
        0,
        1 << 63 | (rd & 0xf_ffff_ffff) << 16 | icid as u64,
        0,
    ]
}
/// MAPTI: (DeviceID, EventID) -> LPI `intid` in collection `icid`.
pub fn mapti(device: u32, event: u32, intid: u32, icid: u16) -> Command {
    [
        (device as u64) << 32 | 0x0a,
        (intid as u64) << 32 | event as u64,
        icid as u64,
        0,
    ]
}
pub fn sync(rd: u64, pta: bool) -> Command {
    let rd = if pta { rd >> 16 } else { rd };
    [0x05, 0, (rd & 0xf_ffff_ffff) << 16, 0]
}
pub fn invall(icid: u16) -> Command {
    [0x0d, 0, icid as u64, 0]
}
