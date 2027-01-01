//! Tirol UEFI boot-info block v0 (ticket AZ02) and the checks both sides share.
//!
//! The stub (`../stub`) fills a [`BootInfo`] header followed by the final UEFI
//! memory map, calls ExitBootServices, turns the MMU and caches off and jumps
//! to the kernel's ELF entry with `x0` = physical address of the header.
//! Kernels (`../probe` today, `kernel/boot` after a hand-off hook) validate it
//! with the functions here. Everything is allocation-free and host-testable.
//!
//! Written from the UEFI 2.10 specification (system table, memory map,
//! configuration table, ExitBootServices), ACPI 6.5 §5.2.5 (RSDP), the ELF-64
//! object format and ISO 3309 CRC-32. No code copied.
#![no_std]

#[cfg(test)]
mod tests;

/// `"TIROLUEF"` as a little-endian u64.
pub const MAGIC: u64 = u64::from_le_bytes(*b"TIROLUEF");
pub const VERSION: u32 = 0;
/// Size of the header; the memory map copy starts at this offset.
pub const HEADER_LEN: usize = core::mem::size_of::<BootInfo>();
pub const UEFI_PAGE: u64 = 4096;

/// The boot-info block header. All addresses are physical; the stub runs with
/// an identity map, so the values it stores are the same after the MMU is off.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BootInfo {
    /// [`MAGIC`].
    pub magic: u64,
    /// [`VERSION`].
    pub version: u32,
    /// [`HEADER_LEN`]; a consumer rejects a smaller value.
    pub header_len: u32,
    /// Bytes of the whole block (header plus map copy), rounded up to pages.
    pub block_len: u64,
    /// `EFI_SYSTEM_TABLE` (runtime services data). After a successful
    /// ExitBootServices its `BootServices` field is NULL and its CRC is fresh.
    pub system_table: u64,
    /// ACPI RSDP from the configuration table (ACPI 2.0 GUID preferred, else
    /// 1.0); 0 when the firmware published none.
    pub rsdp: u64,
    /// Flattened device tree from the configuration table; 0 when absent
    /// (AAVMF in ACPI mode publishes none).
    pub dtb: u64,
    /// Physical address of the memory map copy (inside this block).
    pub map: u64,
    /// Bytes of the memory map.
    pub map_len: u64,
    /// Stride of one descriptor as reported by GetMemoryMap (>= 40).
    pub desc_size: u64,
    /// Descriptor version reported by GetMemoryMap (1).
    pub desc_version: u32,
    /// [`FLAG_EBS_DONE`] when ExitBootServices returned success with `map_key`.
    pub flags: u32,
    /// MapKey that the successful ExitBootServices call consumed.
    pub map_key: u64,
    /// `[kernel_start, kernel_end)`: the pages the stub allocated for PT_LOAD.
    pub kernel_start: u64,
    pub kernel_end: u64,
    /// The ELF entry the stub jumped to.
    pub entry: u64,
    /// CurrentEL >> 2 observed by the stub before ExitBootServices.
    pub stub_el: u32,
    /// ExitBootServices attempts (1 unless the map changed in between).
    pub ebs_attempts: u32,
}

pub const FLAG_EBS_DONE: u32 = 1;

/// UEFI memory types (UEFI 2.10 §7.2, `EFI_MEMORY_TYPE`).
pub mod mem_type {
    pub const RESERVED: u32 = 0;
    pub const LOADER_CODE: u32 = 1;
    pub const LOADER_DATA: u32 = 2;
    pub const BOOT_CODE: u32 = 3;
    pub const BOOT_DATA: u32 = 4;
    pub const RUNTIME_CODE: u32 = 5;
    pub const RUNTIME_DATA: u32 = 6;
    pub const CONVENTIONAL: u32 = 7;
    pub const UNUSABLE: u32 = 8;
    pub const ACPI_RECLAIM: u32 = 9;
    pub const ACPI_NVS: u32 = 10;
    pub const MMIO: u32 = 11;
    pub const MMIO_PORT: u32 = 12;
    pub const PAL_CODE: u32 = 13;
    pub const PERSISTENT: u32 = 14;
    pub const UNACCEPTED: u32 = 15;
    pub const COUNT: u32 = 16;
}

/// Short lower-case names used in the `TIROL UEFI MEM` records.
pub fn type_name(t: u32) -> &'static str {
    const N: [&str; 16] = [
        "reserved",
        "loader_code",
        "loader_data",
        "boot_code",
        "boot_data",
        "rt_code",
        "rt_data",
        "conventional",
        "unusable",
        "acpi_reclaim",
        "acpi_nvs",
        "mmio",
        "mmio_port",
        "pal_code",
        "persistent",
        "unaccepted",
    ];
    N.get(t as usize).copied().unwrap_or("unknown")
}

/// One `EFI_MEMORY_DESCRIPTOR` (the first 40 bytes of each stride).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemDesc {
    pub ty: u32,
    pub start: u64,
    pub pages: u64,
    pub attr: u64,
}

impl MemDesc {
    pub fn end(&self) -> u64 {
        self.start.wrapping_add(self.pages.wrapping_mul(UEFI_PAGE))
    }
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// Why a block, map, RSDP or system table was rejected. `name()` is the
/// suffix of the probe's `T0 PANIC uefi_<name>` record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Magic,
    Version,
    Header,
    DescSize,
    MapLen,
    MapEmpty,
    Unaligned,
    Overflow,
    Overlap,
    MemType,
    /// The block or the kernel image is not described as loader memory in the
    /// map: the map predates an allocation (a stale map).
    StaleMap,
    NoEbsFlag,
    SystemTable,
    /// `SystemTable->BootServices` is still set: ExitBootServices did not succeed.
    BootServicesLive,
    NoRsdp,
    Rsdp,
    Elf,
}

impl Error {
    pub fn name(self) -> &'static str {
        match self {
            Error::Magic => "magic",
            Error::Version => "version",
            Error::Header => "header",
            Error::DescSize => "desc_size",
            Error::MapLen => "map_len",
            Error::MapEmpty => "map_empty",
            Error::Unaligned => "unaligned",
            Error::Overflow => "overflow",
            Error::Overlap => "overlap",
            Error::MemType => "mem_type",
            Error::StaleMap => "stale_map",
            Error::NoEbsFlag => "no_ebs_flag",
            Error::SystemTable => "system_table",
            Error::BootServicesLive => "boot_services_live",
            Error::NoRsdp => "no_rsdp",
            Error::Rsdp => "rsdp",
            Error::Elf => "elf",
        }
    }
}

/// Decode a header from raw bytes (at least [`HEADER_LEN`]).
pub fn parse_header(b: &[u8]) -> Result<BootInfo, Error> {
    let g = |o| u64_at(b, o).ok_or(Error::Header);
    let h = |o| u32_at(b, o).ok_or(Error::Header);
    let info = BootInfo {
        magic: g(0)?,
        version: h(8)?,
        header_len: h(12)?,
        block_len: g(16)?,
        system_table: g(24)?,
        rsdp: g(32)?,
        dtb: g(40)?,
        map: g(48)?,
        map_len: g(56)?,
        desc_size: g(64)?,
        desc_version: h(72)?,
        flags: h(76)?,
        map_key: g(80)?,
        kernel_start: g(88)?,
        kernel_end: g(96)?,
        entry: g(104)?,
        stub_el: h(112)?,
        ebs_attempts: h(116)?,
    };
    if info.magic != MAGIC {
        return Err(Error::Magic);
    }
    if info.version != VERSION {
        return Err(Error::Version);
    }
    if (info.header_len as usize) < HEADER_LEN || info.header_len % 8 != 0 {
        return Err(Error::Header);
    }
    Ok(info)
}

/// Encode a header into its byte form (the stub writes the struct in place;
/// this exists so host tests pin the layout).
pub fn encode_header(i: &BootInfo, out: &mut [u8; HEADER_LEN]) {
    let mut p = |o: usize, v: &[u8]| out[o..o + v.len()].copy_from_slice(v);
    p(0, &i.magic.to_le_bytes());
    p(8, &i.version.to_le_bytes());
    p(12, &i.header_len.to_le_bytes());
    p(16, &i.block_len.to_le_bytes());
    p(24, &i.system_table.to_le_bytes());
    p(32, &i.rsdp.to_le_bytes());
    p(40, &i.dtb.to_le_bytes());
    p(48, &i.map.to_le_bytes());
    p(56, &i.map_len.to_le_bytes());
    p(64, &i.desc_size.to_le_bytes());
    p(72, &i.desc_version.to_le_bytes());
    p(76, &i.flags.to_le_bytes());
    p(80, &i.map_key.to_le_bytes());
    p(88, &i.kernel_start.to_le_bytes());
    p(96, &i.kernel_end.to_le_bytes());
    p(104, &i.entry.to_le_bytes());
    p(112, &i.stub_el.to_le_bytes());
    p(116, &i.ebs_attempts.to_le_bytes());
}

/// A validated memory map.
#[derive(Clone, Copy)]
pub struct Map<'a> {
    bytes: &'a [u8],
    stride: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapSummary {
    pub count: usize,
    /// Pages of every type except MMIO, MMIO port and reserved.
    pub ram_pages: u64,
    pub conventional_pages: u64,
    pub loader_pages: u64,
    /// FNV-1a 64 over (type, start, pages) of every descriptor in order.
    pub digest: u64,
}

impl<'a> Map<'a> {
    /// Check the shape of every descriptor: stride, alignment, no wrap, no
    /// overlap, known types.
    pub fn new(bytes: &'a [u8], desc_size: u64) -> Result<Self, Error> {
        if !(40..=4096).contains(&desc_size) || desc_size % 8 != 0 {
            return Err(Error::DescSize);
        }
        let stride = desc_size as usize;
        if bytes.len() % stride != 0 {
            return Err(Error::MapLen);
        }
        if bytes.is_empty() {
            return Err(Error::MapEmpty);
        }
        let m = Map { bytes, stride };
        for (i, d) in m.iter().enumerate() {
            if d.ty >= mem_type::COUNT {
                return Err(Error::MemType);
            }
            if d.start % UEFI_PAGE != 0 || d.pages == 0 {
                return Err(Error::Unaligned);
            }
            let len = d.pages.checked_mul(UEFI_PAGE).ok_or(Error::Overflow)?;
            d.start.checked_add(len).ok_or(Error::Overflow)?;
            for e in m.iter().skip(i + 1) {
                if d.start < e.end() && e.start < d.end() {
                    return Err(Error::Overlap);
                }
            }
        }
        Ok(m)
    }

    pub fn len(&self) -> usize {
        self.bytes.len() / self.stride
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> MemDesc {
        let b = &self.bytes[i * self.stride..];
        // Lengths were checked in new(): every stride holds >= 40 bytes.
        MemDesc {
            ty: u32_at(b, 0).unwrap_or(u32::MAX),
            start: u64_at(b, 8).unwrap_or(0),
            pages: u64_at(b, 24).unwrap_or(0),
            attr: u64_at(b, 32).unwrap_or(0),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = MemDesc> + '_ {
        (0..self.len()).map(move |i| self.get(i))
    }

    /// True when every byte of `[start, end)` lies in descriptors whose type
    /// is in `types`.
    pub fn covers(&self, start: u64, end: u64, types: &[u32]) -> bool {
        let mut at = start;
        while at < end {
            match self
                .iter()
                .find(|d| types.contains(&d.ty) && d.start <= at && at < d.end())
            {
                Some(d) => at = d.end(),
                None => return false,
            }
        }
        true
    }

    pub fn summary(&self) -> MapSummary {
        let mut s = MapSummary {
            count: self.len(),
            digest: FNV_OFFSET,
            ..Default::default()
        };
        for d in self.iter() {
            use mem_type::*;
            if !matches!(d.ty, MMIO | MMIO_PORT | RESERVED) {
                s.ram_pages += d.pages;
            }
            if d.ty == CONVENTIONAL {
                s.conventional_pages += d.pages;
            }
            if matches!(d.ty, LOADER_CODE | LOADER_DATA) {
                s.loader_pages += d.pages;
            }
            for v in [u64::from(d.ty), d.start, d.pages] {
                s.digest = fnv1a(s.digest, &v.to_le_bytes());
            }
        }
        s
    }
}

pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
pub fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Check a block against its own map: the block and the kernel image must be
/// loader memory in the map it carries, otherwise the map predates those
/// allocations. Returns the validated map.
pub fn check_block<'a>(
    info: &BootInfo,
    block: &'a [u8],
    block_addr: u64,
) -> Result<Map<'a>, Error> {
    let off = info.map.checked_sub(block_addr).ok_or(Error::MapLen)? as usize;
    let end = off
        .checked_add(info.map_len as usize)
        .ok_or(Error::Overflow)?;
    if off < info.header_len as usize || end > block.len() || end as u64 > info.block_len {
        return Err(Error::MapLen);
    }
    let map = Map::new(&block[off..end], info.desc_size)?;
    let loader = [mem_type::LOADER_CODE, mem_type::LOADER_DATA];
    let block_end = block_addr
        .checked_add(info.block_len)
        .ok_or(Error::Overflow)?;
    if info.kernel_start >= info.kernel_end
        || !map.covers(block_addr, block_end, &loader)
        || !map.covers(info.kernel_start, info.kernel_end, &loader)
    {
        return Err(Error::StaleMap);
    }
    Ok(map)
}

/// ISO 3309 / UEFI CRC-32 (reflected, polynomial 0xEDB88320).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// `"IBI SYST"`.
pub const ST_SIGNATURE: u64 = 0x5453_5953_2049_4249;
/// Offset of `BootServices` in `EFI_SYSTEM_TABLE` (64-bit).
pub const ST_BOOT_SERVICES: usize = 96;
pub const ST_MIN_LEN: usize = 120;

/// Facts from the system table after hand-off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemTable {
    pub revision: u32,
    pub boot_services: u64,
    pub con_out: u64,
}

/// Validate `EFI_SYSTEM_TABLE` bytes (at least its `HeaderSize`) and require
/// that boot services are gone: ExitBootServices NULLs `BootServices`,
/// `ConIn` and `ConOut` and recomputes the header CRC.
pub fn check_system_table(b: &[u8]) -> Result<SystemTable, Error> {
    let sig = u64_at(b, 0).ok_or(Error::SystemTable)?;
    let revision = u32_at(b, 8).ok_or(Error::SystemTable)?;
    let size = u32_at(b, 12).ok_or(Error::SystemTable)? as usize;
    let crc = u32_at(b, 16).ok_or(Error::SystemTable)?;
    if sig != ST_SIGNATURE || size < ST_MIN_LEN || size > b.len() {
        return Err(Error::SystemTable);
    }
    let mut c = !0u32;
    for (i, byte) in b[..size].iter().enumerate() {
        let v = if (16..20).contains(&i) { 0 } else { *byte };
        c ^= u32::from(v);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            };
        }
    }
    if !c != crc {
        return Err(Error::SystemTable);
    }
    let st = SystemTable {
        revision,
        boot_services: u64_at(b, ST_BOOT_SERVICES).ok_or(Error::SystemTable)?,
        con_out: u64_at(b, 64).ok_or(Error::SystemTable)?,
    };
    if st.boot_services != 0 || st.con_out != 0 {
        return Err(Error::BootServicesLive);
    }
    Ok(st)
}

/// Facts from a validated RSDP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rsdp {
    pub revision: u8,
    pub oem: [u8; 6],
    pub rsdt: u32,
    /// 0 for revision 0.
    pub xsdt: u64,
}

/// Bytes an RSDP needs before [`check_rsdp`] can decide (ACPI 2.0+ size).
pub const RSDP_V2_LEN: usize = 36;

/// ACPI 6.5 §5.2.5.3: signature, the 20-byte checksum and, for revision >= 2,
/// the length and the extended checksum.
pub fn check_rsdp(b: &[u8]) -> Result<Rsdp, Error> {
    let head = b.get(..20).ok_or(Error::Rsdp)?;
    if &head[..8] != b"RSD PTR " || sum(head) != 0 {
        return Err(Error::Rsdp);
    }
    let revision = head[15];
    let mut oem = [0u8; 6];
    oem.copy_from_slice(&head[9..15]);
    let rsdt = u32_at(head, 16).ok_or(Error::Rsdp)?;
    let mut xsdt = 0;
    if revision >= 2 {
        let len = u32_at(b, 20).ok_or(Error::Rsdp)? as usize;
        if len < RSDP_V2_LEN || len > b.len() || sum(&b[..len]) != 0 {
            return Err(Error::Rsdp);
        }
        xsdt = u64_at(b, 24).ok_or(Error::Rsdp)?;
    }
    Ok(Rsdp {
        revision,
        oem,
        rsdt,
        xsdt,
    })
}

fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, x| a.wrapping_add(*x))
}

pub mod guid {
    /// A GUID in its in-memory (mixed-endian) byte form.
    pub type Guid = [u8; 16];

    pub const fn from_fields(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
        let a = d1.to_le_bytes();
        let b = d2.to_le_bytes();
        let c = d3.to_le_bytes();
        [
            a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4],
            d4[5], d4[6], d4[7],
        ]
    }

    pub const ACPI_20: Guid = from_fields(
        0x8868_e871,
        0xe4f1,
        0x11d3,
        [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81],
    );
    pub const ACPI_10: Guid = from_fields(
        0xeb9d_2d30,
        0x2d88,
        0x11d3,
        [0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d],
    );
    pub const DTB: Guid = from_fields(
        0xb1b6_21d5,
        0xf19c,
        0x41a5,
        [0x83, 0x0b, 0xd9, 0x15, 0x2c, 0x69, 0xaa, 0xe0],
    );
    pub const LOADED_IMAGE: Guid = from_fields(
        0x5b1b_31a1,
        0x9562,
        0x11d2,
        [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );
    pub const SIMPLE_FS: Guid = from_fields(
        0x964e_5b22,
        0x6459,
        0x11d2,
        [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
    );
}

/// Pick the RSDP and DTB out of configuration-table entries `(guid, ptr)`.
/// ACPI 2.0 wins over 1.0 regardless of order.
pub fn pick_tables(entries: impl Iterator<Item = (guid::Guid, u64)>) -> (u64, u64) {
    let (mut v2, mut v1, mut dtb) = (0, 0, 0);
    for (g, p) in entries {
        if g == guid::ACPI_20 && v2 == 0 {
            v2 = p;
        } else if g == guid::ACPI_10 && v1 == 0 {
            v1 = p;
        } else if g == guid::DTB && dtb == 0 {
            dtb = p;
        }
    }
    (if v2 != 0 { v2 } else { v1 }, dtb)
}

/// One loadable segment of the kernel ELF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    pub paddr: u64,
    pub offset: u64,
    pub filesz: u64,
    pub memsz: u64,
}

pub const MAX_SEGMENTS: usize = 8;

/// The PT_LOAD segments of an AArch64 ELF64 executable and the page span
/// `[start, end)` covering them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadPlan {
    pub entry: u64,
    pub segments: [Segment; MAX_SEGMENTS],
    pub count: usize,
    pub start: u64,
    pub end: u64,
}

/// Parse an ELF64 little-endian AArch64 `ET_EXEC`. Segments load at their
/// physical address; the entry must lie in a loaded segment; file ranges must
/// lie inside the file; segments must not overlap.
pub fn plan_elf(f: &[u8]) -> Result<LoadPlan, Error> {
    let e = Error::Elf;
    if f.get(..4) != Some(b"\x7fELF".as_slice()) || f.get(4) != Some(&2) || f.get(5) != Some(&1) {
        return Err(e);
    }
    let h16 = |o: usize| f.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    if h16(16) != Some(2) || h16(18) != Some(183) {
        return Err(e); // ET_EXEC, EM_AARCH64
    }
    let entry = u64_at(f, 24).ok_or(e)?;
    let phoff = u64_at(f, 32).ok_or(e)? as usize;
    let phentsize = h16(54).ok_or(e)? as usize;
    let phnum = h16(56).ok_or(e)? as usize;
    if phentsize < 56 {
        return Err(e);
    }
    let mut p = LoadPlan {
        entry,
        start: u64::MAX,
        ..Default::default()
    };
    for i in 0..phnum {
        let o = phoff
            .checked_add(i.checked_mul(phentsize).ok_or(e)?)
            .ok_or(e)?;
        let ph = f.get(o..o.checked_add(56).ok_or(e)?).ok_or(e)?;
        if u32_at(ph, 0) != Some(1) {
            continue; // PT_LOAD only
        }
        let s = Segment {
            offset: u64_at(ph, 8).ok_or(e)?,
            paddr: u64_at(ph, 24).ok_or(e)?,
            filesz: u64_at(ph, 32).ok_or(e)?,
            memsz: u64_at(ph, 40).ok_or(e)?,
        };
        if s.memsz == 0 {
            continue;
        }
        let file_end = s.offset.checked_add(s.filesz).ok_or(e)?;
        let mem_end = s.paddr.checked_add(s.memsz).ok_or(e)?;
        if s.filesz > s.memsz || file_end > f.len() as u64 || p.count == MAX_SEGMENTS {
            return Err(e);
        }
        for q in &p.segments[..p.count] {
            if s.paddr < q.paddr + q.memsz && q.paddr < mem_end {
                return Err(e);
            }
        }
        p.start = p.start.min(s.paddr & !(UEFI_PAGE - 1));
        p.end = p
            .end
            .max(mem_end.checked_add(UEFI_PAGE - 1).ok_or(e)? & !(UEFI_PAGE - 1));
        p.segments[p.count] = s;
        p.count += 1;
    }
    let in_text = p.segments[..p.count]
        .iter()
        .any(|s| s.paddr <= entry && entry < s.paddr + s.memsz);
    if p.count == 0 || !in_text || entry % 4 != 0 {
        return Err(e);
    }
    Ok(p)
}
