//! Tables with fixed layouts: RSDP, SDT header, XSDT, MADT, GTDT, SPCR.
//! Field offsets follow the ACPI 6.5 specification (UEFI Forum, public).

use crate::aml::{self, Namespace};

/// Read-only access to physical memory holding firmware tables.
pub trait Phys {
    /// The `len` bytes at physical `addr`, or `None` when any of them lies
    /// outside memory the caller knows to hold firmware tables.
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]>;
}

/// Why discovery refused the tables. `name()` is the stable token printed on
/// the console and graded by check.py.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    RsdpUnmapped,
    RsdpSignature,
    RsdpChecksum,
    RsdpRevision,
    RsdpExtChecksum,
    TableUnmapped,
    TableLength,
    TableChecksum,
    XsdtSignature,
    TooManyTables,
    DuplicateTable,
    MissingTable,
    MadtEntry,
    GicVersion,
    NoGicd,
    NoGicr,
    NoCpu,
    GtdtLength,
    SpcrLength,
    SpcrInterface,
    SpcrAddressSpace,
    SpcrAddress,
    SpcrUnmapped,
    SpcrNotUart,
    GicdUnmapped,
    GicdNotV3,
    GicrUnmapped,
    GicrNotV3,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::RsdpUnmapped => "RSDP_UNMAPPED",
            Kind::RsdpSignature => "RSDP_SIGNATURE",
            Kind::RsdpChecksum => "RSDP_CHECKSUM",
            Kind::RsdpRevision => "RSDP_REVISION",
            Kind::RsdpExtChecksum => "RSDP_EXT_CHECKSUM",
            Kind::TableUnmapped => "TABLE_UNMAPPED",
            Kind::TableLength => "TABLE_LENGTH",
            Kind::TableChecksum => "ACPI_CHECKSUM",
            Kind::XsdtSignature => "XSDT_SIGNATURE",
            Kind::TooManyTables => "TOO_MANY_TABLES",
            Kind::DuplicateTable => "DUPLICATE_TABLE",
            Kind::MissingTable => "MISSING_TABLE",
            Kind::MadtEntry => "MADT_ENTRY",
            Kind::GicVersion => "GIC_VERSION",
            Kind::NoGicd => "NO_GICD",
            Kind::NoGicr => "NO_GICR",
            Kind::NoCpu => "NO_CPU",
            Kind::GtdtLength => "GTDT_LENGTH",
            Kind::SpcrLength => "SPCR_LENGTH",
            Kind::SpcrInterface => "SPCR_INTERFACE",
            Kind::SpcrAddressSpace => "SPCR_ADDRESS_SPACE",
            Kind::SpcrAddress => "SPCR_ADDRESS",
            Kind::SpcrUnmapped => "SPCR_UNMAPPED",
            Kind::SpcrNotUart => "SPCR_NOT_UART",
            Kind::GicdUnmapped => "GICD_UNMAPPED",
            Kind::GicdNotV3 => "GICD_NOT_V3",
            Kind::GicrUnmapped => "GICR_UNMAPPED",
            Kind::GicrNotV3 => "GICR_NOT_V3",
        }
    }
}

/// A refusal: what, in which table (or `*` padding), at which address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub sig: [u8; 4],
    pub addr: u64,
}

impl Error {
    pub const fn new(kind: Kind, sig: [u8; 4], addr: u64) -> Self {
        Error { kind, sig, addr }
    }
    pub fn name(&self) -> &'static str {
        self.kind.name()
    }
}

const NONE: [u8; 4] = *b"----";

pub(crate) fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
pub(crate) fn u64_at(b: &[u8], o: usize) -> u64 {
    u32_at(b, o) as u64 | (u32_at(b, o + 4) as u64) << 32
}

/// Sum of bytes modulo 256; a valid ACPI checksummed range sums to zero.
pub fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

pub const SDT_HEADER: usize = 36;
pub const MAX_TABLES: usize = 32;

/// One checksummed table reached from the XSDT (or the DSDT from the FADT).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRef {
    pub sig: [u8; 4],
    pub addr: u64,
    pub len: u32,
    pub revision: u8,
}

impl TableRef {
    const EMPTY: TableRef = TableRef {
        sig: NONE,
        addr: 0,
        len: 0,
        revision: 0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rsdp {
    pub addr: u64,
    pub revision: u8,
    pub oem: [u8; 6],
    pub xsdt: u64,
}

/// Validate the RSDP at `addr`. XSDT is required (revision >= 2): 64-bit Arm
/// platforms have no RSDT-only firmware.
pub fn rsdp<P: Phys + ?Sized>(mem: &P, addr: u64) -> Result<Rsdp, Error> {
    let e = |k| Error::new(k, NONE, addr);
    let b = mem.bytes(addr, 20).ok_or(e(Kind::RsdpUnmapped))?;
    if &b[..8] != b"RSD PTR " {
        return Err(e(Kind::RsdpSignature));
    }
    if sum8(b) != 0 {
        return Err(e(Kind::RsdpChecksum));
    }
    if b[15] < 2 {
        return Err(e(Kind::RsdpRevision));
    }
    let b = mem.bytes(addr, 36).ok_or(e(Kind::RsdpUnmapped))?;
    let len = u32_at(b, 20) as usize;
    if len < 36 {
        return Err(e(Kind::RsdpRevision));
    }
    let b = mem.bytes(addr, len).ok_or(e(Kind::RsdpUnmapped))?;
    if sum8(b) != 0 {
        return Err(e(Kind::RsdpExtChecksum));
    }
    let mut oem = [0; 6];
    oem.copy_from_slice(&b[9..15]);
    Ok(Rsdp {
        addr,
        revision: b[15],
        oem,
        xsdt: u64_at(b, 24),
    })
}

/// Map, length-check and checksum one table. `want` is the expected signature
/// when the pointer says what it should be (XSDT, DSDT).
pub fn table<'a, P: Phys + ?Sized>(
    mem: &'a P,
    addr: u64,
    want: Option<[u8; 4]>,
) -> Result<(TableRef, &'a [u8]), Error> {
    let head = mem.bytes(addr, SDT_HEADER).ok_or(Error::new(
        Kind::TableUnmapped,
        want.unwrap_or(NONE),
        addr,
    ))?;
    let mut sig = [0; 4];
    sig.copy_from_slice(&head[..4]);
    if let Some(w) = want {
        if w != sig {
            return Err(Error::new(Kind::XsdtSignature, sig, addr));
        }
    }
    let len = u32_at(head, 4);
    if (len as usize) < SDT_HEADER {
        return Err(Error::new(Kind::TableLength, sig, addr));
    }
    let b = mem
        .bytes(addr, len as usize)
        .ok_or(Error::new(Kind::TableUnmapped, sig, addr))?;
    if sum8(b) != 0 {
        return Err(Error::new(Kind::TableChecksum, sig, addr));
    }
    Ok((
        TableRef {
            sig,
            addr,
            len,
            revision: head[8],
        },
        b,
    ))
}

/// Every table the firmware published, all checksums verified.
#[derive(Clone, Copy, Debug)]
pub struct Tables {
    pub rsdp: Rsdp,
    pub xsdt: TableRef,
    pub list: [TableRef; MAX_TABLES],
    pub count: usize,
}

impl Tables {
    pub fn iter(&self) -> impl Iterator<Item = &TableRef> {
        self.list[..self.count].iter()
    }
    pub fn find(&self, sig: &[u8; 4]) -> Option<TableRef> {
        self.iter().find(|t| &t.sig == sig).copied()
    }
}

/// RSDP -> XSDT -> every entry, plus FACP's X_DSDT (or DSDT) pointer.
pub fn tables<P: Phys + ?Sized>(mem: &P, rsdp_addr: u64) -> Result<Tables, Error> {
    let rsdp = rsdp(mem, rsdp_addr)?;
    let (xsdt, xb) = table(mem, rsdp.xsdt, Some(*b"XSDT"))?;
    let mut t = Tables {
        rsdp,
        xsdt,
        list: [TableRef::EMPTY; MAX_TABLES],
        count: 0,
    };
    let entries = (xb.len() - SDT_HEADER) / 8;
    let push = |t: &mut Tables, r: TableRef| -> Result<(), Error> {
        // Two copies of a table the kernel consumes would be ambiguous.
        // Others (QEMU lists PPTT twice, SSDTs repeat) are kept as listed.
        const SINGLE: [&[u8; 4]; 5] = [b"FACP", b"DSDT", b"APIC", b"GTDT", b"SPCR"];
        if SINGLE.contains(&&r.sig) && t.find(&r.sig).is_some() {
            return Err(Error::new(Kind::DuplicateTable, r.sig, r.addr));
        }
        if t.count == MAX_TABLES {
            return Err(Error::new(Kind::TooManyTables, r.sig, r.addr));
        }
        t.list[t.count] = r;
        t.count += 1;
        Ok(())
    };
    for i in 0..entries {
        let a = u64_at(xb, SDT_HEADER + 8 * i);
        let (r, _) = table(mem, a, None)?;
        push(&mut t, r)?;
    }
    if let Some(facp) = t.find(b"FACP") {
        let fb = mem.bytes(facp.addr, facp.len as usize).unwrap_or(&[]);
        // X_DSDT at 140 (ACPI 2.0+) wins over the 32-bit DSDT at 40.
        let x = if fb.len() >= 148 { u64_at(fb, 140) } else { 0 };
        let d = if x != 0 {
            x
        } else if fb.len() >= 44 {
            u32_at(fb, 40) as u64
        } else {
            0
        };
        if d != 0 {
            let (r, _) = table(mem, d, Some(*b"DSDT"))?;
            push(&mut t, r)?;
        }
    }
    Ok(t)
}

pub const MAX_CPUS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gic {
    /// MADT GICD `GIC version` (0 = not stated, discover from PIDR2).
    pub version: u8,
    pub gicd: u64,
    /// First GICR discovery range (or the first GICC's GICR base when the
    /// MADT describes redistributors per CPU).
    pub gicr: u64,
    pub gicr_len: u64,
    pub gicr_ranges: u32,
    pub its: u32,
    /// Enabled (or online-capable) GICC entries.
    pub cpus: u32,
    pub boot_mpidr: u64,
}

/// MADT: one GICD, GICv3 redistributors, CPU interfaces.
pub fn madt(b: &[u8], addr: u64) -> Result<Gic, Error> {
    let e = |k, at: usize| Error::new(k, *b"APIC", addr + at as u64);
    if b.len() < 44 {
        return Err(e(Kind::TableLength, 0));
    }
    let mut g = Gic::default();
    let mut gicd = 0;
    let mut o = 44;
    while o < b.len() {
        if o + 2 > b.len() {
            return Err(e(Kind::MadtEntry, o));
        }
        let (ty, len) = (b[o], b[o + 1] as usize);
        if len < 2 || o + len > b.len() {
            return Err(e(Kind::MadtEntry, o));
        }
        let x = &b[o..o + len];
        match ty {
            0x0b => {
                if len < 76 {
                    return Err(e(Kind::MadtEntry, o));
                }
                let flags = u32_at(x, 12);
                // Bit 0 enabled, bit 3 online capable (ACPI 6.5).
                if flags & 0b1001 != 0 {
                    if g.cpus == 0 {
                        g.boot_mpidr = u64_at(x, 68);
                    }
                    g.cpus += 1;
                    if g.gicr_ranges == 0 && g.gicr == 0 {
                        g.gicr = u64_at(x, 60);
                    }
                }
            }
            0x0c => {
                if len < 24 {
                    return Err(e(Kind::MadtEntry, o));
                }
                gicd += 1;
                if gicd > 1 {
                    return Err(e(Kind::MadtEntry, o));
                }
                g.gicd = u64_at(x, 8);
                g.version = x[20];
            }
            0x0e => {
                if len < 16 {
                    return Err(e(Kind::MadtEntry, o));
                }
                if g.gicr_ranges == 0 {
                    g.gicr = u64_at(x, 4);
                    g.gicr_len = u32_at(x, 12) as u64;
                }
                g.gicr_ranges += 1;
            }
            0x0f => g.its += 1,
            _ => {}
        }
        o += len;
    }
    if gicd == 0 || g.gicd == 0 {
        return Err(e(Kind::NoGicd, 0));
    }
    // 0: firmware did not say; the guest confirms through GICD_PIDR2.
    // 4: GICv4 is programmed through the GICv3 interface.
    if !matches!(g.version, 0 | 3 | 4) {
        return Err(e(Kind::GicVersion, 0));
    }
    if g.cpus == 0 {
        return Err(e(Kind::NoCpu, 0));
    }
    if g.gicr == 0 {
        return Err(e(Kind::NoGicr, 0));
    }
    Ok(g)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timer {
    pub el1_secure: u32,
    pub el1_phys: u32,
    pub el1_phys_flags: u32,
    pub el1_virt: u32,
    pub el1_virt_flags: u32,
    pub el2_phys: u32,
    pub platform_timers: u32,
}

/// GTDT: the generic timer interrupts (GSIVs) and their trigger flags.
pub fn gtdt(b: &[u8], addr: u64) -> Result<Timer, Error> {
    if b.len() < 96 {
        return Err(Error::new(Kind::GtdtLength, *b"GTDT", addr));
    }
    Ok(Timer {
        el1_secure: u32_at(b, 48),
        el1_phys: u32_at(b, 56),
        el1_phys_flags: u32_at(b, 60),
        el1_virt: u32_at(b, 64),
        el1_virt_flags: u32_at(b, 68),
        el2_phys: u32_at(b, 72),
        platform_timers: u32_at(b, 88),
    })
}

/// SPCR interface types this kernel drives (Microsoft Debug Port Table 2
/// serial subtypes): Arm PL011 and the Arm SBSA generic UARTs.
pub const SPCR_PL011: u8 = 0x03;
pub const SPCR_SBSA_32: u8 = 0x0d;
pub const SPCR_SBSA: u8 = 0x0e;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spcr {
    pub interface: u8,
    pub base: u64,
    /// GAS access size: 1 byte, 2 half, 3 word, 4 dword.
    pub access: u8,
    pub width: u8,
    pub gsiv: u32,
    /// 0 = as is, 3 = 9600 ... 7 = 115200.
    pub baud: u8,
    pub revision: u8,
}

/// SPCR: which UART the firmware left as console.
pub fn spcr(b: &[u8], addr: u64) -> Result<Spcr, Error> {
    let e = |k| Error::new(k, *b"SPCR", addr);
    if b.len() < 80 {
        return Err(e(Kind::SpcrLength));
    }
    let s = Spcr {
        interface: b[36],
        base: u64_at(b, 44),
        access: b[43],
        width: b[41],
        gsiv: u32_at(b, 54),
        baud: b[58],
        revision: b[8],
    };
    if !matches!(s.interface, SPCR_PL011 | SPCR_SBSA_32 | SPCR_SBSA) {
        return Err(e(Kind::SpcrInterface));
    }
    // GAS address space 0 = system memory (MMIO).
    if b[40] != 0 {
        return Err(e(Kind::SpcrAddressSpace));
    }
    if s.base == 0 || s.base & 0xfff != 0 {
        return Err(Error::new(Kind::SpcrAddress, *b"SPCR", s.base));
    }
    Ok(s)
}

/// Everything the kernel takes from ACPI to boot without a device tree.
#[derive(Debug)]
pub struct Platform {
    pub tables: Tables,
    pub gic: Gic,
    pub timer: Timer,
    pub spcr: Spcr,
    pub namespace: Namespace,
}

/// Full discovery from an RSDP address. `ram` lists the physical RAM spans
/// (from the UEFI memory map); a console or GIC window inside RAM is refused
/// with `SPCR_ADDRESS`/`GICD_UNMAPPED` before anything touches it.
pub fn discover<P: Phys + ?Sized>(
    mem: &P,
    rsdp_addr: u64,
    ram: &[(u64, u64)],
) -> Result<Platform, Error> {
    let tables = tables(mem, rsdp_addr)?;
    let need = |sig: &[u8; 4]| {
        let t = tables
            .find(sig)
            .ok_or(Error::new(Kind::MissingTable, *sig, 0))?;
        // table() already mapped it once; this cannot fail.
        Ok::<_, Error>((t, mem.bytes(t.addr, t.len as usize).unwrap_or(&[])))
    };
    let (m, mb) = need(b"APIC")?;
    let gic = madt(mb, m.addr)?;
    let (g, gb) = need(b"GTDT")?;
    let timer = gtdt(gb, g.addr)?;
    let (s, sb) = need(b"SPCR")?;
    let spcr = spcr(sb, s.addr)?;
    let in_ram = |a: u64| ram.iter().any(|&(lo, hi)| a >= lo && a < hi);
    if in_ram(spcr.base) {
        return Err(Error::new(Kind::SpcrAddress, *b"SPCR", spcr.base));
    }
    if in_ram(gic.gicd) {
        return Err(Error::new(Kind::GicdUnmapped, *b"APIC", gic.gicd));
    }
    if in_ram(gic.gicr) {
        return Err(Error::new(Kind::GicrUnmapped, *b"APIC", gic.gicr));
    }
    let mut namespace = Namespace::new();
    for t in tables.iter() {
        if &t.sig == b"DSDT" || &t.sig == b"SSDT" {
            let b = mem.bytes(t.addr, t.len as usize).unwrap_or(&[]);
            aml::walk(&b[SDT_HEADER..], &mut namespace);
        }
    }
    Ok(Platform {
        tables,
        gic,
        timer,
        spcr,
        namespace,
    })
}
