//! A01-1: accept the AZ02 UEFI boot-info block (`kernel/uefi` README,
//! "Hand-off contract v0") as an alternative to the DTB at `RAM_BASE`.
//!
//! The stub enters `_start` at EL1 with the MMU off and `x0` = the physical
//! address of a page-aligned block: a 120-byte little-endian header (magic
//! `TIROLUEF`, version 0) followed by the final UEFI memory map. This module
//! decodes the wire bytes itself and trusts none of the stub's claims: the map
//! must describe the block and the loaded kernel as loader memory (else it is
//! stale), the system table's CRC must hold with `BootServices`, `ConIn`,
//! `ConOut` and `StdErr` NULL (else ExitBootServices did not succeed), and the
//! RSDP checksums must hold. Written from the UEFI 2.10 specification (§4.3
//! system table, §7.2 memory map) and ACPI 6.5 §5.2.5; no code copied from
//! `kernel/uefi`. Allocation-free; all reads go through [`Phys`].

use crate::{pa_bits, BootInfo, CpuFeatures, ImageSpans, LayoutError, Span, INPUT_BASE, PAGE};
use crate::{RAM_BASE, UART_BASE, UART_LEN};

pub const MAGIC: [u8; 8] = *b"TIROLUEF";
pub const VERSION: u32 = 0;
pub const HEADER_LEN: usize = 120;
/// Upper bound on `block_len` (the stub uses one or two pages).
pub const BLOCK_MAX: u64 = 16 << 20;
pub const EFI_PAGE: u64 = 4096;
/// Upper bound on descriptors, so every walk is bounded.
pub const MAX_DESC: usize = 1024;
/// `FLAG_EBS_DONE`: the stub claims ExitBootServices returned success.
pub const FLAG_EBS: u32 = 1;

/// `EFI_MEMORY_TYPE` values used here (UEFI 2.10 §7.2).
pub mod ty {
    pub const RESERVED: u32 = 0;
    pub const LOADER_CODE: u32 = 1;
    pub const LOADER_DATA: u32 = 2;
    pub const BOOT_CODE: u32 = 3;
    pub const BOOT_DATA: u32 = 4;
    pub const RUNTIME_CODE: u32 = 5;
    pub const RUNTIME_DATA: u32 = 6;
    pub const CONVENTIONAL: u32 = 7;
    pub const ACPI_RECLAIM: u32 = 9;
    pub const ACPI_NVS: u32 = 10;
    pub const MMIO: u32 = 11;
    pub const MMIO_PORT: u32 = 12;
    /// One past the last type UEFI 2.10 defines (`EfiUnacceptedMemoryType`).
    pub const COUNT: u32 = 16;
}

/// Memory the kernel may hand to its frame allocator after ExitBootServices.
pub const USABLE: [u32; 3] = [ty::CONVENTIONAL, ty::BOOT_CODE, ty::BOOT_DATA];

/// Read-only access to guest physical memory. The kernel reads directly (MMU
/// off); host tests use a byte buffer. `None` means "not readable".
pub trait Phys {
    fn read(&self, addr: u64, len: usize) -> Option<&[u8]>;
}

/// Why a block was not trusted. [`UefiError::name`] is the suffix of the
/// boot probe's `TIROL FAIL` line, [`UefiError::t0`] the reason of a
/// `T0 PANIC` record for kernels that speak T0.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum UefiError {
    /// `x0` is neither 0, the DTB address nor a page-aligned RAM address.
    Pointer,
    Magic,
    Version,
    Header,
    /// `block_len` is unaligned, too small, too large or wraps.
    Block,
    /// The map is not inside the block, or its stride, version or size is wrong.
    Map,
    /// A descriptor has an unknown type, is unaligned, empty, wraps or overlaps.
    Descriptor,
    /// The block or the kernel pages are not loader memory in the map.
    StaleMap,
    /// The stub itself does not claim ExitBootServices succeeded.
    NoEbsFlag,
    /// The system table is missing, outside runtime memory or fails its CRC.
    SystemTable,
    /// ExitBootServices did not take effect: boot services are still present.
    BootServicesLive,
    NoRsdp,
    /// RSDP outside ACPI/runtime memory, bad signature or a checksum fails.
    Rsdp,
    /// No RAM bank starts at `RAM_BASE`, or the block lies outside it.
    Ram,
    /// This image's spans are not the loader pages the map describes.
    Kernel,
    /// The fixed input page is not free memory in the map.
    Input,
    Layout(LayoutError),
}

impl UefiError {
    pub fn name(&self) -> &'static str {
        match self {
            UefiError::Pointer => "UEFI_POINTER",
            UefiError::Magic => "UEFI_MAGIC",
            UefiError::Version => "UEFI_VERSION",
            UefiError::Header => "UEFI_HEADER",
            UefiError::Block => "UEFI_BLOCK",
            UefiError::Map => "UEFI_MAP",
            UefiError::Descriptor => "UEFI_DESCRIPTOR",
            UefiError::StaleMap => "UEFI_STALE_MAP",
            UefiError::NoEbsFlag => "UEFI_NO_EBS_FLAG",
            UefiError::SystemTable => "UEFI_SYSTEM_TABLE",
            UefiError::BootServicesLive => "UEFI_BOOT_SERVICES_LIVE",
            UefiError::NoRsdp => "UEFI_NO_RSDP",
            UefiError::Rsdp => "UEFI_RSDP",
            UefiError::Ram => "UEFI_RAM",
            UefiError::Kernel => "UEFI_KERNEL",
            UefiError::Input => "UEFI_INPUT",
            UefiError::Layout(e) => e.name(),
        }
    }

    /// Lower-case form for `T0 PANIC boot_<reason>`: `uefi_magic`, ...
    pub fn t0(&self) -> &'static str {
        match self {
            UefiError::Pointer => "uefi_pointer",
            UefiError::Magic => "uefi_magic",
            UefiError::Version => "uefi_version",
            UefiError::Header => "uefi_header",
            UefiError::Block => "uefi_block",
            UefiError::Map => "uefi_map",
            UefiError::Descriptor => "uefi_descriptor",
            UefiError::StaleMap => "uefi_stale_map",
            UefiError::NoEbsFlag => "uefi_no_ebs_flag",
            UefiError::SystemTable => "uefi_system_table",
            UefiError::BootServicesLive => "uefi_boot_services_live",
            UefiError::NoRsdp => "uefi_no_rsdp",
            UefiError::Rsdp => "uefi_rsdp",
            UefiError::Ram => "uefi_ram",
            UefiError::Kernel => "uefi_kernel",
            UefiError::Input => "uefi_input",
            UefiError::Layout(LayoutError::Overflow) => "uefi_layout_overflow",
            UefiError::Layout(LayoutError::Unaligned) => "uefi_layout_unaligned",
            UefiError::Layout(LayoutError::OutsideRam) => "uefi_layout_outside_ram",
            UefiError::Layout(LayoutError::Overlap) => "uefi_layout_overlap",
            UefiError::Layout(LayoutError::NoFreeFrames) => "uefi_layout_no_free_frames",
            UefiError::Layout(LayoutError::AddressRange) => "uefi_layout_pa_range",
        }
    }
}

/// Where the boot description comes from, decided from `x0` at entry.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Source {
    /// `x0` is 0 (QEMU's bare-metal ELF path) or `RAM_BASE` (a DTB pointer):
    /// read the device tree at `RAM_BASE` exactly as A01 does.
    Dtb,
    /// Anything else must be a valid AZ02 block at this address; there is no
    /// fallback to a DTB, because after ExitBootServices the RAM at
    /// `RAM_BASE` is free memory that may still hold a stale tree.
    Uefi(u64),
}

pub fn source(x0: u64) -> Source {
    if x0 == 0 || x0 == RAM_BASE {
        Source::Dtb
    } else {
        Source::Uefi(x0)
    }
}

/// One `EFI_MEMORY_DESCRIPTOR`: type and the half-open physical span.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Desc {
    pub ty: u32,
    pub span: Span,
    pub attr: u64,
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..)?.get(..4)?.try_into().ok()?))
}

fn le64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..)?.get(..8)?.try_into().ok()?))
}

/// A memory map whose every descriptor passed [`MemoryMap::new`].
#[derive(Clone, Copy)]
pub struct MemoryMap<'a> {
    bytes: &'a [u8],
    stride: usize,
}

impl<'a> MemoryMap<'a> {
    pub fn new(bytes: &'a [u8], desc_size: u64) -> Result<Self, UefiError> {
        if !(40..=4096).contains(&desc_size) || desc_size % 8 != 0 {
            return Err(UefiError::Map);
        }
        let stride = desc_size as usize;
        let count = bytes.len() / stride;
        if bytes.len() % stride != 0 || count == 0 || count > MAX_DESC {
            return Err(UefiError::Map);
        }
        let map = MemoryMap { bytes, stride };
        for i in 0..count {
            let b = &bytes[i * stride..];
            let kind = le32(b, 0).ok_or(UefiError::Map)?;
            let start = le64(b, 8).ok_or(UefiError::Map)?;
            let pages = le64(b, 24).ok_or(UefiError::Map)?;
            let len = pages.checked_mul(EFI_PAGE).ok_or(UefiError::Descriptor)?;
            if kind >= ty::COUNT || start % EFI_PAGE != 0 || pages == 0 {
                return Err(UefiError::Descriptor);
            }
            let span = Span::new(start, len).ok_or(UefiError::Descriptor)?;
            if map.iter().take(i).any(|d| d.span.overlaps(&span)) {
                return Err(UefiError::Descriptor);
            }
        }
        Ok(map)
    }

    pub fn len(&self) -> usize {
        self.bytes.len() / self.stride
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Descriptors in map order. Shapes were checked in `new`.
    pub fn iter(&self) -> impl Iterator<Item = Desc> + 'a {
        let (bytes, stride) = (self.bytes, self.stride);
        (0..bytes.len() / stride).map(move |i| {
            let b = &bytes[i * stride..];
            let start = le64(b, 8).unwrap_or(0);
            let pages = le64(b, 24).unwrap_or(0);
            Desc {
                ty: le32(b, 0).unwrap_or(u32::MAX),
                span: Span {
                    start,
                    end: start.wrapping_add(pages.wrapping_mul(EFI_PAGE)),
                },
                attr: le64(b, 32).unwrap_or(0),
            }
        })
    }

    /// True when every byte of `span` lies in descriptors of the given types.
    pub fn covers(&self, span: Span, types: &[u32]) -> bool {
        let mut at = span.start;
        while at < span.end {
            match self
                .iter()
                .find(|d| types.contains(&d.ty) && d.span.start <= at && at < d.span.end)
            {
                Some(d) => at = d.span.end,
                None => return false,
            }
        }
        !span.is_empty()
    }
}

fn is_ram(kind: u32) -> bool {
    !matches!(kind, ty::RESERVED | ty::MMIO | ty::MMIO_PORT)
}

/// What the kernel takes from a trusted block. Addresses are physical.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Handoff {
    /// `[x0, x0 + block_len)`, loader data in the map.
    pub block: Span,
    /// The memory map copy inside the block.
    pub map: Span,
    pub desc_size: u64,
    pub desc_count: usize,
    pub map_key: u64,
    pub ebs_attempts: u32,
    /// `EFI_SYSTEM_TABLE`, runtime memory, CRC valid, boot services NULL.
    pub system_table: u64,
    /// The RSDP (ACPI 2.0 or 1.0) with its checksums verified.
    pub rsdp: u64,
    pub rsdp_revision: u8,
    pub rsdt: u32,
    /// 0 for an ACPI 1.0 RSDP.
    pub xsdt: u64,
    /// The firmware's FDT pointer; 0 with AAVMF in ACPI mode. Not used here.
    pub fdt: u64,
    /// The RAM bank at `RAM_BASE`: contiguous RAM descriptors from there.
    pub ram: Span,
    /// `[kernel_start, kernel_end)` the stub allocated, loader memory in the map.
    pub loaded: Span,
}

impl Handoff {
    /// The validated map again, for ACPI and memory consumers (AZ03/AZ04).
    pub fn memory_map<'a>(&self, phys: &'a impl Phys) -> Option<MemoryMap<'a>> {
        let bytes = phys.read(self.map.start, self.map.len() as usize)?;
        MemoryMap::new(bytes, self.desc_size).ok()
    }
}

/// The RSDP bytes ACPI 2.0+ needs.
pub const RSDP_LEN: usize = 36;
const RSDP_HOMES: [u32; 4] = [
    ty::ACPI_RECLAIM,
    ty::ACPI_NVS,
    ty::RUNTIME_DATA,
    ty::RUNTIME_CODE,
];
const RUNTIME: [u32; 2] = [ty::RUNTIME_DATA, ty::RUNTIME_CODE];

fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, x| a.wrapping_add(*x))
}

/// UEFI table-header CRC-32 (ISO 3309, reflected 0xEDB88320) over `b` with
/// the CRC field at 16..20 taken as zero.
fn header_crc(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for (i, &byte) in b.iter().enumerate() {
        c ^= u32::from(if (16..20).contains(&i) { 0 } else { byte });
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
        }
    }
    !c
}

/// `"IBI SYST"`.
const ST_SIGNATURE: &[u8; 8] = b"IBI SYST";
const ST_MIN: usize = 120;
/// `ConIn`, `ConOut`, `StdErr`, `BootServices` in `EFI_SYSTEM_TABLE` (64-bit).
const ST_GONE: [usize; 4] = [48, 64, 80, 96];

/// Validate the block at `addr` and everything it points to. `mmfr0` bounds
/// the addresses that may be read before the map is known.
pub fn accept(addr: u64, phys: &impl Phys, mmfr0: u64) -> Result<Handoff, UefiError> {
    let bits = pa_bits(mmfr0).ok_or(UefiError::Pointer)?;
    if addr < RAM_BASE || addr % EFI_PAGE != 0 || addr >> bits != 0 {
        return Err(UefiError::Pointer);
    }
    let head = phys.read(addr, HEADER_LEN).ok_or(UefiError::Header)?;
    let g = |at| le64(head, at).ok_or(UefiError::Header);
    let h = |at| le32(head, at).ok_or(UefiError::Header);
    if head[..8] != MAGIC {
        return Err(UefiError::Magic);
    }
    if h(8)? != VERSION {
        return Err(UefiError::Version);
    }
    let header_len = u64::from(h(12)?);
    let block_len = g(16)?;
    if header_len < HEADER_LEN as u64 || header_len % 8 != 0 || header_len > block_len {
        return Err(UefiError::Header);
    }
    if block_len > BLOCK_MAX || block_len % EFI_PAGE != 0 {
        return Err(UefiError::Block);
    }
    let block = Span::new(addr, block_len).ok_or(UefiError::Block)?;
    if (block.end - 1) >> bits != 0 {
        return Err(UefiError::Block);
    }
    let (st_addr, rsdp, fdt) = (g(24)?, g(32)?, g(40)?);
    let map_span = Span::new(g(48)?, g(56)?).ok_or(UefiError::Map)?;
    let desc_size = g(64)?;
    let (desc_version, flags, map_key) = (h(72)?, h(76)?, g(80)?);
    let loaded = Span {
        start: g(88)?,
        end: g(96)?,
    };
    let ebs_attempts = h(116)?;
    let body = Span {
        start: addr + header_len,
        end: block.end,
    };
    if desc_version != 1 || !body.contains(&map_span) {
        return Err(UefiError::Map);
    }
    let bytes = phys
        .read(map_span.start, map_span.len() as usize)
        .ok_or(UefiError::Map)?;
    let map = MemoryMap::new(bytes, desc_size)?;

    // Freshness: a map taken before the block or the kernel pages were
    // allocated describes them as free memory.
    let loader = [ty::LOADER_DATA, ty::LOADER_CODE];
    if !map.covers(block, &[ty::LOADER_DATA])
        || loaded.start % EFI_PAGE != 0
        || !map.covers(loaded, &loader)
    {
        return Err(UefiError::StaleMap);
    }
    if flags & FLAG_EBS == 0 {
        return Err(UefiError::NoEbsFlag);
    }

    // ExitBootServices really happened: the firmware recomputed the system
    // table CRC after clearing the boot-time pointers.
    let st_min = Span::new(st_addr, ST_MIN as u64).ok_or(UefiError::SystemTable)?;
    if st_addr % 8 != 0 || !map.covers(st_min, &RUNTIME) {
        return Err(UefiError::SystemTable);
    }
    let st = phys.read(st_addr, ST_MIN).ok_or(UefiError::SystemTable)?;
    let st_len = le32(st, 12).ok_or(UefiError::SystemTable)? as usize;
    let st_span = Span::new(st_addr, st_len as u64).ok_or(UefiError::SystemTable)?;
    if st[..8] != *ST_SIGNATURE || !(ST_MIN..=4096).contains(&st_len) {
        return Err(UefiError::SystemTable);
    }
    if !map.covers(st_span, &RUNTIME) {
        return Err(UefiError::SystemTable);
    }
    let st = phys.read(st_addr, st_len).ok_or(UefiError::SystemTable)?;
    if header_crc(st) != le32(st, 16).ok_or(UefiError::SystemTable)? {
        return Err(UefiError::SystemTable);
    }
    if ST_GONE.iter().any(|&at| le64(st, at) != Some(0)) {
        return Err(UefiError::BootServicesLive);
    }

    if rsdp == 0 {
        return Err(UefiError::NoRsdp);
    }
    let head20 = Span::new(rsdp, 20).ok_or(UefiError::Rsdp)?;
    if !map.covers(head20, &RSDP_HOMES) {
        return Err(UefiError::Rsdp);
    }
    let r = phys.read(rsdp, 20).ok_or(UefiError::Rsdp)?;
    if r[..8] != *b"RSD PTR " || sum8(r) != 0 {
        return Err(UefiError::Rsdp);
    }
    let (rsdp_revision, rsdt) = (r[15], le32(r, 16).ok_or(UefiError::Rsdp)?);
    let mut xsdt = 0;
    if rsdp_revision >= 2 {
        let first = phys.read(rsdp, RSDP_LEN).ok_or(UefiError::Rsdp)?;
        let len = le32(first, 20).ok_or(UefiError::Rsdp)? as usize;
        let whole = Span::new(rsdp, len as u64).ok_or(UefiError::Rsdp)?;
        if !(RSDP_LEN..=4096).contains(&len) || !map.covers(whole, &RSDP_HOMES) {
            return Err(UefiError::Rsdp);
        }
        let all = phys.read(rsdp, len).ok_or(UefiError::Rsdp)?;
        if sum8(all) != 0 {
            return Err(UefiError::Rsdp);
        }
        xsdt = le64(all, 24).ok_or(UefiError::Rsdp)?;
    }

    // The bank at RAM_BASE: follow contiguous RAM descriptors upward.
    let mut end = RAM_BASE;
    while let Some(d) = map.iter().find(|d| is_ram(d.ty) && d.span.start == end) {
        end = d.span.end;
    }
    let ram = Span {
        start: RAM_BASE,
        end,
    };
    if ram.is_empty() || !ram.contains(&block) || !ram.contains(&loaded) {
        return Err(UefiError::Ram);
    }
    Ok(Handoff {
        block,
        map: map_span,
        desc_size,
        desc_count: map.len(),
        map_key,
        ebs_attempts,
        system_table: st_addr,
        rsdp,
        rsdp_revision,
        rsdt,
        xsdt,
        fdt,
        ram,
        loaded,
    })
}

fn round_out(s: Span) -> Option<Span> {
    Some(Span {
        start: s.start & !(PAGE - 1),
        end: s.end.checked_add(PAGE - 1)? & !(PAGE - 1),
    })
}

/// Build the v0 [`BootInfo`] from a trusted block instead of a DTB.
///
/// Field meanings under UEFI: `dtb` is the boot-info block itself (the
/// firmware description the kernel keeps; there is no tree) and
/// `dtb_reserved` that block rounded out to 16 KiB. `ram` is the bank at
/// `RAM_BASE`. `free` is the longest 16 KiB-aligned run of conventional or
/// boot-services memory in that bank clear of every reserved span; runtime,
/// ACPI and loader regions are never in it. The console is the profile's
/// PL011 (checked by PrimeCell ID at run time; AZ04 replaces it with SPCR).
pub fn plan_uefi(
    h: &Handoff,
    map: &MemoryMap<'_>,
    image: &ImageSpans,
    el: u8,
    cpu: CpuFeatures,
) -> Result<BootInfo, UefiError> {
    use LayoutError as L;
    let e = UefiError::Layout;
    let input = Span::new(INPUT_BASE, PAGE).ok_or(e(L::Overflow))?;
    let dtb_reserved = round_out(h.block).ok_or(e(L::Overflow))?;
    let console = Span::new(UART_BASE, UART_LEN).ok_or(e(L::Overflow))?;
    let image_span = Span {
        start: image.kernel.start,
        end: image.stack.end,
    };
    if image.kernel.end != image.stack.start || !h.loaded.contains(&image_span) {
        return Err(UefiError::Kernel);
    }
    if !map.covers(input, &USABLE) {
        return Err(UefiError::Input);
    }
    let reserved = [dtb_reserved, image.kernel, image.stack, input];
    for span in &reserved {
        if span.is_empty() {
            return Err(e(L::Overflow));
        }
        if (span.start | span.end) & (PAGE - 1) != 0 {
            return Err(e(L::Unaligned));
        }
        if !h.ram.contains(span) {
            return Err(e(L::OutsideRam));
        }
    }
    for (i, a) in reserved.iter().enumerate() {
        if reserved[i + 1..].iter().any(|b| a.overlaps(b)) {
            return Err(e(L::Overlap));
        }
    }
    if console.overlaps(&h.ram) {
        return Err(e(L::Overlap));
    }
    let free = longest_free(map, h.ram, &reserved);
    if free.len() < PAGE {
        return Err(e(L::NoFreeFrames));
    }
    let bits = pa_bits(cpu.mmfr0).ok_or(e(L::AddressRange))?;
    if (h.ram.end - 1) >> bits != 0 {
        return Err(e(L::AddressRange));
    }
    Ok(BootInfo {
        ram: h.ram,
        dtb: h.block,
        dtb_reserved,
        kernel: image.kernel,
        stack: image.stack,
        input,
        console,
        free,
        el,
        page_shift: crate::PAGE_SHIFT,
        cpu,
    })
}

/// The longest run of [`USABLE`] memory inside `ram`, cut by `reserved` and
/// aligned inward to 16 KiB. Empty when there is none.
pub fn longest_free(map: &MemoryMap<'_>, ram: Span, reserved: &[Span]) -> Span {
    let mut best = Span { start: 0, end: 0 };
    for d in map.iter().filter(|d| USABLE.contains(&d.ty)) {
        // Only start runs at a descriptor no usable descriptor ends at.
        if map
            .iter()
            .any(|p| USABLE.contains(&p.ty) && p.span.end == d.span.start)
        {
            continue;
        }
        let mut end = d.span.end;
        while let Some(n) = map
            .iter()
            .find(|n| USABLE.contains(&n.ty) && n.span.start == end)
        {
            end = n.span.end;
        }
        let run = Span {
            start: d.span.start.max(ram.start),
            end: end.min(ram.end),
        };
        // Candidate pieces start at the run start or at a reserved end.
        let starts = core::iter::once(run.start).chain(reserved.iter().map(|r| r.end));
        for s in starts.filter(|&s| run.start <= s && s < run.end) {
            if reserved.iter().any(|r| r.start <= s && s < r.end) {
                continue;
            }
            let stop = reserved
                .iter()
                .filter(|r| r.start >= s)
                .map(|r| r.start)
                .fold(run.end, u64::min);
            let Some(start) = s.checked_add(PAGE - 1).map(|v| v & !(PAGE - 1)) else {
                continue;
            };
            let piece = Span {
                start,
                end: stop & !(PAGE - 1),
            };
            if piece.start < piece.end && piece.len() > best.len() {
                best = piece;
            }
        }
    }
    best
}

/// `TIROL UEFI` lines the layout-record build prints before its spans.
pub fn write_records(h: &Handoff, out: &mut impl core::fmt::Write) -> core::fmt::Result {
    writeln!(
        out,
        "TIROL UEFI BLOCK 0x{:016x} 0x{:016x} st=0x{:x} key=0x{:x} ebs_attempts={} fdt=0x{:x}",
        h.block.start, h.block.end, h.system_table, h.map_key, h.ebs_attempts, h.fdt
    )?;
    writeln!(
        out,
        "TIROL UEFI RSDP 0x{:x} rev={} rsdt=0x{:x} xsdt=0x{:x}",
        h.rsdp, h.rsdp_revision, h.rsdt, h.xsdt
    )?;
    writeln!(
        out,
        "TIROL UEFI MAP 0x{:x} n={} desc={}",
        h.map.start, h.desc_count, h.desc_size
    )
}

#[cfg(test)]
mod tests;
