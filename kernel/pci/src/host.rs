//! MCFG (PCI Firmware Specification 3.x, "MCFG table") plus the host bridge
//! device from the DSDT: one [`HostBridge`] per ECAM segment group.

use crate::aml::{self, Crs};
use crate::crs::{self, Range, Resources};
use crate::tables::{u16_at, u64_at, NONE, SDT_HEADER};
use crate::{Error, Kind};

pub const MAX_SEGMENTS: usize = 4;
const MCFG: [u8; 4] = *b"MCFG";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct McfgEntry {
    /// ECAM base: the address of bus 0, even when `start` is not 0.
    pub base: u64,
    pub seg: u16,
    pub start: u8,
    pub end: u8,
}

impl McfgEntry {
    /// The bytes of config space this entry maps: buses start..=end, 1 MiB each.
    pub fn span(&self) -> (u64, u64) {
        let lo = self.base + ((self.start as u64) << 20);
        (lo, self.base + ((self.end as u64 + 1) << 20) - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mcfg {
    pub entries: [McfgEntry; MAX_SEGMENTS],
    pub count: usize,
}

fn overlaps(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

impl Mcfg {
    /// Parse a checksummed MCFG and refuse entries no ECAM could have:
    /// misaligned, an empty bus range, or config space lying over RAM.
    pub fn parse(b: &[u8], addr: u64, ram: &[(u64, u64)]) -> Result<Mcfg, Error> {
        let e = |k| Error::table(k, MCFG, addr);
        if b.len() < SDT_HEADER + 8 || (b.len() - SDT_HEADER - 8) % 16 != 0 {
            return Err(e(Kind::McfgLength));
        }
        let n = (b.len() - SDT_HEADER - 8) / 16;
        if n == 0 {
            return Err(e(Kind::McfgEmpty));
        }
        let mut m = Mcfg::default();
        for i in 0..n.min(MAX_SEGMENTS) {
            let o = SDT_HEADER + 8 + 16 * i;
            let x = McfgEntry {
                base: u64_at(b, o),
                seg: u16_at(b, o + 8),
                start: b[o + 10],
                end: b[o + 11],
            };
            let at = |k| Error::table(k, MCFG, x.base);
            if x.base & 0xf_ffff != 0 || x.base == 0 {
                return Err(at(Kind::McfgAlign));
            }
            if x.end < x.start {
                return Err(at(Kind::McfgBusRange));
            }
            if ram.iter().any(|&(lo, hi)| overlaps(x.span(), (lo, hi - 1))) {
                return Err(at(Kind::McfgOverlapsRam));
            }
            m.entries[i] = x;
            m.count += 1;
        }
        Ok(m)
    }
    pub fn iter(&self) -> impl Iterator<Item = &McfgEntry> {
        self.entries[..self.count].iter()
    }
}

/// One PCIe root complex: its ECAM, bus range and the windows its `_CRS`
/// says it forwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostBridge {
    pub name: [[u8; 4]; 2],
    pub pcie: bool,
    pub ecam: McfgEntry,
    /// Buses this bridge decodes: the `_CRS` bus range (within the MCFG's).
    pub bus: (u8, u8),
    pub res: Resources,
    pub uid: u64,
    /// The host bridge's `_PRT` package: (body, start, end), for INTx.
    pub prt: Option<(usize, usize, usize)>,
}

/// Pair an MCFG entry with the host bridge device of the same segment
/// (`_SEG`, default 0) whose bus range starts inside it. `bodies[i]` are the
/// AML bodies `found` was walked over (0 = DSDT).
pub fn host_bridge(
    entry: &McfgEntry,
    found: &aml::Found,
    bodies: &[&[u8]],
    ram: &[(u64, u64)],
) -> Result<HostBridge, Error> {
    let e = |k| Error::table(k, *b"DSDT", entry.base);
    let mut seen = None;
    for d in found.iter().filter(|d| d.seg == entry.seg as u64) {
        let (s, l) = match d.crs {
            Crs::Buffer(s, l) => (s, l),
            Crs::Method => {
                seen.get_or_insert(Kind::CrsMethod);
                continue;
            }
            Crs::None => {
                seen.get_or_insert(Kind::CrsMissing);
                continue;
            }
        };
        let body = bodies.get(d.block).ok_or(e(Kind::CrsMalformed))?;
        let b = body.get(s..s + l).ok_or(e(Kind::CrsMalformed))?;
        let res = crs::decode(b).ok_or(e(Kind::CrsMalformed))?;
        let bus = res.bus.unwrap_or((d.bbn as u8, entry.end));
        if bus.0 < entry.start || bus.0 > entry.end {
            // Another bridge in the same segment; keep looking.
            seen.get_or_insert(Kind::CrsBusRange);
            continue;
        }
        if bus.1 > entry.end || bus.1 < bus.0 {
            return Err(e(Kind::CrsBusRange));
        }
        if res.mem32.is_none() && res.mem64.is_none() {
            return Err(e(Kind::CrsNoMemory));
        }
        let ecam = entry.span();
        for r in [res.mem32, res.mem64, res.io].into_iter().flatten() {
            let cpu = (r.cpu(r.base), r.cpu(r.end()));
            if ram.iter().any(|&(lo, hi)| overlaps(cpu, (lo, hi - 1))) {
                return Err(Error::table(Kind::WindowOverlapsRam, *b"DSDT", cpu.0));
            }
            if overlaps(cpu, ecam) {
                return Err(Error::table(Kind::WindowOverlapsEcam, *b"DSDT", cpu.0));
            }
        }
        return Ok(HostBridge {
            prt: d.prt.map(|(a, b)| (d.block, a, b)),
            name: d.name,
            pcie: d.pcie,
            ecam: *entry,
            bus,
            res,
            uid: d.uid,
        });
    }
    Err(Error::table(
        seen.unwrap_or(Kind::NoHostBridge),
        NONE,
        entry.base,
    ))
}

/// Host window CPU range (inclusive) for the report.
pub fn cpu_range(r: &Range) -> (u64, u64) {
    (r.cpu(r.base), r.cpu(r.end()))
}
