//! Named refusals. `Kind::name()` is the token printed on the console
//! (`TIROL PCI FAIL <NAME> ...`, `T0 PANIC pci <NAME>`) and graded by check.py.

use crate::config::Bdf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    // Firmware tables (STUB side, until AZ03's parser is linked).
    RsdpSignature,
    RsdpChecksum,
    TableUnmapped,
    TableLength,
    TableChecksum,
    MissingTable,
    // MCFG.
    McfgLength,
    McfgEmpty,
    McfgAlign,
    McfgBusRange,
    McfgOverlapsRam,
    McfgNoSegment,
    // Host bridge device and its _CRS.
    NoHostBridge,
    CrsMissing,
    CrsMethod,
    CrsMalformed,
    CrsNoMemory,
    CrsBusRange,
    WindowOverlapsRam,
    WindowOverlapsEcam,
    // Enumeration and placement.
    TooManyFunctions,
    TooManyBuses,
    HeaderType,
    CapLoop,
    BarSize,
    BarNoFit,
    BridgeWindowNoFit,
    MsixTable,
    // Interrupt routing.
    MadtMalformed,
    IortMalformed,
    IortNoMapping,
    IortNotIts,
    ItsNoTable,
    ItsTimeout,
    LpiNotDelivered,
    IntxNotDelivered,
    NoInterrupt,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::RsdpSignature => "RSDP_SIGNATURE",
            Kind::RsdpChecksum => "RSDP_CHECKSUM",
            Kind::TableUnmapped => "TABLE_UNMAPPED",
            Kind::TableLength => "TABLE_LENGTH",
            Kind::TableChecksum => "ACPI_CHECKSUM",
            Kind::MissingTable => "MISSING_TABLE",
            Kind::McfgLength => "MCFG_LENGTH",
            Kind::McfgEmpty => "MCFG_EMPTY",
            Kind::McfgAlign => "MCFG_ALIGN",
            Kind::McfgBusRange => "MCFG_BUS_RANGE",
            Kind::McfgOverlapsRam => "MCFG_OVERLAPS_RAM",
            Kind::McfgNoSegment => "MCFG_NO_SEGMENT",
            Kind::NoHostBridge => "NO_HOST_BRIDGE",
            Kind::CrsMissing => "CRS_MISSING",
            Kind::CrsMethod => "CRS_METHOD",
            Kind::CrsMalformed => "CRS_MALFORMED",
            Kind::CrsNoMemory => "CRS_NO_MEMORY",
            Kind::CrsBusRange => "CRS_BUS_RANGE",
            Kind::WindowOverlapsRam => "WINDOW_OVERLAPS_RAM",
            Kind::WindowOverlapsEcam => "WINDOW_OVERLAPS_ECAM",
            Kind::TooManyFunctions => "TOO_MANY_FUNCTIONS",
            Kind::TooManyBuses => "TOO_MANY_BUSES",
            Kind::HeaderType => "HEADER_TYPE",
            Kind::CapLoop => "CAP_LOOP",
            Kind::BarSize => "BAR_SIZE",
            Kind::BarNoFit => "BAR_NO_FIT",
            Kind::BridgeWindowNoFit => "BRIDGE_WINDOW_NO_FIT",
            Kind::MsixTable => "MSIX_TABLE",
            Kind::MadtMalformed => "MADT_MALFORMED",
            Kind::IortMalformed => "IORT_MALFORMED",
            Kind::IortNoMapping => "IORT_NO_MAPPING",
            Kind::IortNotIts => "IORT_NOT_ITS",
            Kind::ItsNoTable => "ITS_NO_TABLE",
            Kind::ItsTimeout => "ITS_TIMEOUT",
            Kind::LpiNotDelivered => "LPI_NOT_DELIVERED",
            Kind::IntxNotDelivered => "INTX_NOT_DELIVERED",
            Kind::NoInterrupt => "NO_INTERRUPT",
        }
    }
}

/// A refusal and where it happened. Table errors carry the table address in
/// `addr`; placement errors carry the function, the BAR (or 0xff for a bridge
/// window), the size that did not fit and the window it had to fit in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub sig: [u8; 4],
    pub addr: u64,
    pub bdf: Option<Bdf>,
    pub bar: u8,
    pub size: u64,
    /// The window (start, end inclusive) and the bridge that owns it (None:
    /// the host bridge).
    pub window: Option<(u64, u64, Option<Bdf>)>,
}

impl Error {
    pub const fn table(kind: Kind, sig: [u8; 4], addr: u64) -> Self {
        Error {
            kind,
            sig,
            addr,
            bdf: None,
            bar: 0,
            size: 0,
            window: None,
        }
    }
    pub const fn at(kind: Kind, bdf: Bdf) -> Self {
        Error {
            kind,
            sig: *b"----",
            addr: 0,
            bdf: Some(bdf),
            bar: 0,
            size: 0,
            window: None,
        }
    }
    pub fn name(&self) -> &'static str {
        self.kind.name()
    }
}
