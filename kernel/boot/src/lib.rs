#![no_std]

//! Narrow, allocation-free checks for the one-bank ARM virt boot profile.
//! This is not intended to validate general firmware device trees.

use core::fmt::{self, Write};

pub mod uefi;

pub const RAM_BASE: u64 = 0x4000_0000;
pub const UART_BASE: u64 = 0x0900_0000;
/// The virt board contract maps the PL011 in one 4 KiB MMIO window.
pub const UART_LEN: u64 = 0x1000;
pub const DTB_CAP: usize = 2 << 20;
pub const PAGE_SHIFT: u32 = 14;
pub const PAGE: u64 = 1 << PAGE_SHIFT;
/// Fixed physical address of the 16 KiB input page. The host runner writes
/// 16 random bytes here with QEMU's generic loader before the CPU starts.
/// It lies above the linker budget (`__kernel_end <= 0x41000000`).
pub const INPUT_BASE: u64 = 0x4100_0000;
pub const INPUT_LEN: usize = 16;

/// Facts read from the device tree. Sizes are in bytes.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct DtbFacts {
    pub ram_bytes: u64,
    pub dtb_bytes: usize,
    pub console: Span,
}

/// A half-open physical interval `[start, end)`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}

impl Span {
    /// Returns `None` when `start + len` overflows.
    pub fn new(start: u64, len: u64) -> Option<Span> {
        Some(Span {
            start,
            end: start.checked_add(len)?,
        })
    }

    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    pub fn overlaps(&self, other: &Span) -> bool {
        self.start < other.end && other.start < self.end
    }

    pub fn contains(&self, other: &Span) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    fn page_aligned(&self) -> bool {
        (self.start | self.end) & (PAGE - 1) == 0
    }
}

/// Spans taken from linker symbols of the running image.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct ImageSpans {
    /// Text, read-only data, data and BSS: `[__kernel_start, __stack_bottom)`.
    pub kernel: Span,
    /// The boot stack: `[__stack_bottom, __stack_top)`.
    pub stack: Span,
}

/// CPU identification registers read at EL1.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct CpuFeatures {
    pub midr: u64,
    pub mmfr0: u64,
    pub pfr0: u64,
}

/// The v0 boot handoff for B01 (MMU) and A08 (runner). Every span is
/// half-open and physical. The MMU is still off, so virtual equals physical.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct BootInfo {
    pub ram: Span,
    /// Bytes the device tree actually occupies (its `totalsize`).
    pub dtb: Span,
    /// The whole window below the kernel kept for the device tree.
    pub dtb_reserved: Span,
    pub kernel: Span,
    pub stack: Span,
    pub input: Span,
    pub console: Span,
    /// The page-aligned RAM left for the frame allocator.
    pub free: Span,
    pub el: u8,
    pub page_shift: u32,
    pub cpu: CpuFeatures,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum LayoutError {
    /// A span's end wrapped or lies below its start.
    Overflow,
    /// A reserved RAM span is not 16 KiB aligned.
    Unaligned,
    /// A reserved span is not inside the memory bank.
    OutsideRam,
    /// Two reserved spans intersect, or the console is inside RAM.
    Overlap,
    /// No usable frame remains above the reserved spans.
    NoFreeFrames,
    /// The physical address range register cannot reach the end of RAM.
    AddressRange,
}

impl LayoutError {
    pub fn name(&self) -> &'static str {
        match self {
            LayoutError::Overflow => "OVERFLOW",
            LayoutError::Unaligned => "UNALIGNED",
            LayoutError::OutsideRam => "OUTSIDE_RAM",
            LayoutError::Overlap => "OVERLAP",
            LayoutError::NoFreeFrames => "NO_FREE_FRAMES",
            LayoutError::AddressRange => "PA_RANGE",
        }
    }
}

/// Physical address bits advertised by ID_AA64MMFR0_EL1.PARange.
pub fn pa_bits(mmfr0: u64) -> Option<u32> {
    Some(match mmfr0 & 0xf {
        0 => 32,
        1 => 36,
        2 => 40,
        3 => 42,
        4 => 44,
        5 => 48,
        6 => 52,
        7 => 56,
        _ => return None,
    })
}

fn align_up(value: u64) -> Option<u64> {
    Some(value.checked_add(PAGE - 1)? & !(PAGE - 1))
}

/// Build and validate the v0 handoff. Fails closed: every reserved RAM span
/// is page aligned, inside the bank and disjoint from every other reserved
/// span, the console lies outside RAM and at least one free frame remains.
pub fn plan(
    facts: &DtbFacts,
    image: &ImageSpans,
    el: u8,
    cpu: CpuFeatures,
) -> Result<BootInfo, LayoutError> {
    let ram = Span::new(RAM_BASE, facts.ram_bytes).ok_or(LayoutError::Overflow)?;
    let dtb = Span::new(RAM_BASE, facts.dtb_bytes as u64).ok_or(LayoutError::Overflow)?;
    let dtb_reserved = Span::new(RAM_BASE, DTB_CAP as u64).ok_or(LayoutError::Overflow)?;
    let input = Span::new(INPUT_BASE, PAGE).ok_or(LayoutError::Overflow)?;
    let reserved = [dtb_reserved, image.kernel, image.stack, input];
    for span in &reserved {
        if span.is_empty() {
            return Err(LayoutError::Overflow);
        }
        if !span.page_aligned() {
            return Err(LayoutError::Unaligned);
        }
        if !ram.contains(span) {
            return Err(LayoutError::OutsideRam);
        }
    }
    if !dtb_reserved.contains(&dtb) {
        return Err(LayoutError::OutsideRam);
    }
    for (i, a) in reserved.iter().enumerate() {
        if reserved[i + 1..].iter().any(|b| a.overlaps(b)) {
            return Err(LayoutError::Overlap);
        }
    }
    if facts.console.is_empty() {
        return Err(LayoutError::Overflow);
    }
    if facts.console.overlaps(&ram) {
        return Err(LayoutError::Overlap);
    }
    let top = reserved
        .iter()
        .map(|s| s.end)
        .max()
        .ok_or(LayoutError::NoFreeFrames)?;
    let free = Span {
        start: align_up(top).ok_or(LayoutError::Overflow)?,
        end: ram.end & !(PAGE - 1),
    };
    if free.len() < PAGE {
        return Err(LayoutError::NoFreeFrames);
    }
    let bits = pa_bits(cpu.mmfr0).ok_or(LayoutError::AddressRange)?;
    if (ram.end - 1) >> bits != 0 {
        return Err(LayoutError::AddressRange);
    }
    Ok(BootInfo {
        ram,
        dtb,
        dtb_reserved,
        kernel: image.kernel,
        stack: image.stack,
        input,
        console: facts.console,
        free,
        el,
        page_shift: PAGE_SHIFT,
        cpu,
    })
}

/// PL011 peripheral and PrimeCell identification registers at offsets
/// 0xfe0..0xffc, low byte of each. The revision nibble of PeriphID2 may vary.
pub fn is_pl011(ids: [u32; 8]) -> bool {
    let b = ids.map(|v| v & 0xff);
    b[0] == 0x11
        && b[1] == 0x10
        && b[2] & 0x0f == 0x04
        && b[3] == 0x00
        && b[4..] == [0x0d, 0xf0, 0x05, 0xb1]
}

/// Emit the v0 structured boot record: one `TIROL INFO` line, the spans in a
/// fixed order, the 16 input bytes in lower-case hex and a closing `LAYOUT`.
pub fn write_records(
    info: &BootInfo,
    input: &[u8; INPUT_LEN],
    out: &mut impl Write,
) -> fmt::Result {
    writeln!(
        out,
        "TIROL INFO v=0 el={} page_shift={} midr=0x{:016x} mmfr0=0x{:016x} pfr0=0x{:016x}",
        info.el, info.page_shift, info.cpu.midr, info.cpu.mmfr0, info.cpu.pfr0
    )?;
    for (name, span) in spans(info) {
        writeln!(
            out,
            "TIROL SPAN {name} 0x{:016x} 0x{:016x}",
            span.start, span.end
        )?;
    }
    out.write_str("TIROL INPUT ")?;
    for byte in input {
        write!(out, "{byte:02x}")?;
    }
    writeln!(out, "\nTIROL LAYOUT v=0 spans={}", spans(info).len())
}

/// The spans of a handoff in record order.
pub fn spans(info: &BootInfo) -> [(&'static str, Span); 8] {
    [
        ("ram", info.ram),
        ("dtb", info.dtb),
        ("dtb_reserved", info.dtb_reserved),
        ("kernel", info.kernel),
        ("stack", info.stack),
        ("input", info.input),
        ("console", info.console),
        ("free", info.free),
    ]
}

/// ID_AA64MMFR0_EL1.TGran16, not the stage-two field TGran16_2.
pub fn supports_16k(mmfr0: u64) -> bool {
    matches!((mmfr0 >> 20) & 0xf, 1 | 2)
}

fn be32(bytes: &[u8], offset: usize) -> Option<u32> {
    let four = bytes.get(offset..)?.get(..4)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

fn padded(len: usize) -> Option<usize> {
    Some(len.checked_add(3)? & !3)
}

fn cstr(bytes: &[u8]) -> Option<&[u8]> {
    bytes.get(..bytes.iter().position(|&byte| byte == 0)?)
}

fn bank(reg: &[u8]) -> Option<(u64, u64)> {
    let address = u64::from_be_bytes(reg.get(..8)?.try_into().ok()?);
    let size = u64::from_be_bytes(reg.get(8..)?.try_into().ok()?);
    address.checked_add(size)?;
    Some((address, size))
}

/// Parse a v17 DTB with two-cell addresses and sizes. No pointers from the
/// tree are dereferenced. Check that our fixed early console is present too.
pub fn parse_virt(bytes: &[u8]) -> Option<DtbFacts> {
    let total = be32(bytes, 4)? as usize;
    if be32(bytes, 0)? != 0xd00d_feed || !(40..=DTB_CAP).contains(&total) {
        return None;
    }
    let blob = bytes.get(..total)?;
    if be32(blob, 20)? != 17 {
        return None;
    }
    // Fail closed on firmware memory reservations: none are expected on this
    // board, and silently ignoring one could hand reserved RAM to the allocator.
    let rsv = be32(blob, 16)? as usize;
    if rsv < 40 || rsv & 7 != 0 || blob.get(rsv..)?.get(..16)?.iter().any(|&b| b != 0) {
        return None;
    }
    let start = be32(blob, 8)? as usize;
    let names = be32(blob, 12)? as usize;
    let size = be32(blob, 36)? as usize;
    if start < 40 || start & 3 != 0 || start.checked_add(size)? > names {
        return None;
    }
    let mut data = blob.get(start..)?.get(..size)?;
    let strings = blob.get(names..)?.get(..be32(blob, 32)? as usize)?;
    let mut depth = 0u32;
    let (mut addr_cells, mut size_cells) = (0, 0);
    let mut root_seen = false;
    let mut console = None;
    let (mut is_ram, mut is_uart, mut reg) = (false, false, None);
    let mut memory = None;
    loop {
        let token = be32(data, 0)?;
        data = data.get(4..)?;
        match token {
            1 => {
                let name = cstr(data)?;
                data = data.get(padded(name.len() + 1)?..)?;
                if depth == 0 {
                    if root_seen || !name.is_empty() {
                        return None;
                    }
                    root_seen = true;
                }
                if depth == 1 {
                    is_ram = false;
                    is_uart = false;
                    reg = None;
                }
                depth = depth.checked_add(1)?;
            }
            2 => {
                if depth == 2 {
                    if is_ram {
                        let (base, bytes) = bank(reg?)?;
                        if memory.is_some()
                            || base != RAM_BASE
                            || bytes < 16 << 20
                            || bytes & ((1 << 20) - 1) != 0
                        {
                            return None;
                        }
                        memory = Some(bytes);
                    }
                    if is_uart {
                        let (base, bytes) = bank(reg?)?;
                        if base == UART_BASE {
                            if console.is_some() || bytes != UART_LEN {
                                return None;
                            }
                            console = Span::new(base, bytes);
                        }
                    }
                }
                depth = depth.checked_sub(1)?;
            }
            3 if depth != 0 => {
                let len = be32(data, 0)? as usize;
                let name = cstr(strings.get(be32(data, 4)? as usize..)?)?;
                let value = data.get(8..)?.get(..len)?;
                data = data.get(8..)?.get(padded(len)?..)?;
                match (depth, name) {
                    (1, b"#address-cells") => addr_cells = be32(value, 0)?,
                    (1, b"#size-cells") => size_cells = be32(value, 0)?,
                    (2, b"device_type") => is_ram = value == b"memory\0",
                    (2, b"compatible") => {
                        is_uart = value.split(|&b| b == 0).any(|s| s == b"arm,pl011");
                    }
                    (2, b"reg") => reg = Some(value),
                    _ => {}
                }
            }
            4 => {}
            9 if depth == 0
                && data.is_empty()
                && console.is_some()
                && (addr_cells, size_cells) == (2, 2) =>
            {
                return Some(DtbFacts {
                    ram_bytes: memory?,
                    dtb_bytes: total,
                    console: console?,
                });
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests;
