//! AZ04: the console UART named by the ACPI SPCR table.
//!
//! `parse` turns the raw bytes of one SPCR table into a checked [`Console`]
//! record, `check_placement` refuses a console window inside RAM, and [`Uart`]
//! drives the PL011 or SBSA generic UART it names with 32-bit polled MMIO.
//! Every refusal has a stable name ([`SpcrError::name`]) that the kernel
//! prints on its early console instead of losing output silently.
//!
//! Where the table bytes come from is not this crate's business: on Azure
//! it is AZ03's RSDP/XSDT walk from the AZ02 UEFI hand-off. The QEMU probe
//! uses the stand-in in [`standin`] until those land (see README, Stubs).
#![cfg_attr(not(test), no_std)]

pub mod standin;

/// Offsets into the SPCR table (Microsoft SPCR specification, revisions 1-4).
const HEADER_LEN: usize = 36;
const OFF_INTERFACE: usize = 36;
const OFF_GAS: usize = 40;
const OFF_INTERRUPT_TYPE: usize = 52;
const OFF_GSIV: usize = 54;
const OFF_BAUD: usize = 58;
const OFF_CLOCK: usize = 76;
/// Revision 1 and 2 tables are exactly this long; later revisions are longer.
pub const MIN_LEN: usize = 80;
/// Tables longer than this are refused rather than trusted.
pub const MAX_LEN: usize = 4096;
/// Bytes of register window the driver may touch (PL011 ID registers end at 0xffc).
pub const WINDOW: u64 = 0x1000;

/// DBG2 serial port subtypes this driver accepts.
pub const TYPE_PL011: u8 = 0x03;
pub const TYPE_SBSA_32: u8 = 0x0d;
pub const TYPE_SBSA: u8 = 0x0e;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interface {
    /// Arm PL011 UART (type 0x03). QEMU virt reports this.
    Pl011,
    /// SBSA generic UART, 32-bit access only (type 0x0d, deprecated in DBG2).
    Sbsa32,
    /// SBSA generic UART (type 0x0e).
    Sbsa,
}

impl Interface {
    pub fn name(self) -> &'static str {
        match self {
            Interface::Pl011 => "pl011",
            Interface::Sbsa32 => "sbsa32",
            Interface::Sbsa => "sbsa",
        }
    }
}

/// The checked console record. Unknown or reserved fields are not carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Console {
    pub revision: u8,
    pub interface_type: u8,
    pub interface: Interface,
    /// Physical base of the register window, 4-byte aligned, never zero.
    pub base: u64,
    pub bit_width: u8,
    pub access_size: u8,
    pub interrupt_type: u8,
    pub gsiv: u32,
    /// Configured baud rate, `None` for "as is" (code 0) or an unknown code.
    pub baud: Option<u32>,
    /// UART clock in Hz (revision 3 on), `None` when absent or zero.
    pub clock: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpcrError {
    /// Fewer bytes than the header or the minimum table, or a length field
    /// larger than the bytes given or [`MAX_LEN`].
    Length,
    Signature,
    Checksum,
    Revision(u8),
    /// An interface type this driver does not drive (for example 16550).
    Interface(u8),
    /// Base address not in system memory space.
    AddressSpace(u8),
    /// Register width, bit offset or access size the driver cannot honour.
    Access,
    /// Zero, unaligned or wrapping base.
    Address(u64),
    /// The register window overlaps RAM.
    InRam(u64),
    /// The window does not hold a PL011 (identification registers differ).
    NotPl011(u64),
}

impl SpcrError {
    /// Stable name printed after `TIROL FAIL`.
    pub fn name(self) -> &'static str {
        match self {
            SpcrError::Length => "SPCR_LENGTH",
            SpcrError::Signature => "SPCR_SIGNATURE",
            SpcrError::Checksum => "SPCR_CHECKSUM",
            SpcrError::Revision(_) => "SPCR_REVISION",
            SpcrError::Interface(_) => "SPCR_INTERFACE",
            SpcrError::AddressSpace(_) => "SPCR_ADDRESS_SPACE",
            SpcrError::Access => "SPCR_ACCESS",
            SpcrError::Address(_) => "SPCR_ADDRESS",
            SpcrError::InRam(_) => "SPCR_IN_RAM",
            SpcrError::NotPl011(_) => "SPCR_NOT_PL011",
        }
    }

    /// The offending value, if any, for the diagnostic line.
    pub fn value(self) -> Option<u64> {
        match self {
            SpcrError::Revision(v) | SpcrError::Interface(v) | SpcrError::AddressSpace(v) => {
                Some(u64::from(v))
            }
            SpcrError::Address(v) | SpcrError::InRam(v) | SpcrError::NotPl011(v) => Some(v),
            _ => None,
        }
    }
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn u64_at(b: &[u8], off: usize) -> u64 {
    u64::from(u32_at(b, off)) | (u64::from(u32_at(b, off + 4)) << 32)
}

/// Sum of all bytes modulo 256; a valid ACPI table sums to zero.
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

/// Length and checksum of a standard 36-byte ACPI header with `signature`.
/// Returns the table slice of exactly its declared length.
pub fn checked_table<'a>(bytes: &'a [u8], signature: &[u8; 4]) -> Result<&'a [u8], SpcrError> {
    if bytes.len() < HEADER_LEN {
        return Err(SpcrError::Length);
    }
    if &bytes[..4] != signature {
        return Err(SpcrError::Signature);
    }
    let len = u32_at(bytes, 4) as usize;
    if !(HEADER_LEN..=MAX_LEN).contains(&len) || len > bytes.len() {
        return Err(SpcrError::Length);
    }
    let table = &bytes[..len];
    if checksum(table) != 0 {
        return Err(SpcrError::Checksum);
    }
    Ok(table)
}

fn baud(code: u8) -> Option<u32> {
    match code {
        3 => Some(9600),
        4 => Some(19200),
        6 => Some(57600),
        7 => Some(115200),
        _ => None,
    }
}

/// Parse and check one SPCR table. Only the declared length is read.
pub fn parse(bytes: &[u8]) -> Result<Console, SpcrError> {
    let t = checked_table(bytes, b"SPCR")?;
    if t.len() < MIN_LEN {
        return Err(SpcrError::Length);
    }
    let revision = t[8];
    if revision == 0 {
        return Err(SpcrError::Revision(revision));
    }
    let interface_type = t[OFF_INTERFACE];
    let interface = match interface_type {
        TYPE_PL011 => Interface::Pl011,
        TYPE_SBSA_32 => Interface::Sbsa32,
        TYPE_SBSA => Interface::Sbsa,
        other => return Err(SpcrError::Interface(other)),
    };
    // Generic Address Structure: space id, bit width, bit offset, access size, address.
    let (space, bit_width, bit_offset, access_size) =
        (t[OFF_GAS], t[OFF_GAS + 1], t[OFF_GAS + 2], t[OFF_GAS + 3]);
    if space != 0 {
        return Err(SpcrError::AddressSpace(space));
    }
    // The driver always issues 32-bit accesses. A PL011 accepts them whatever
    // the table says; SBSA UARTs require them, so a narrower access is refused.
    let access_ok = match interface {
        Interface::Pl011 => matches!(access_size, 0 | 1 | 3) && matches!(bit_width, 8 | 32),
        Interface::Sbsa32 | Interface::Sbsa => matches!(access_size, 0 | 3) && bit_width == 32,
    };
    if bit_offset != 0 || !access_ok {
        return Err(SpcrError::Access);
    }
    let base = u64_at(t, OFF_GAS + 4);
    if base == 0 || base % 4 != 0 || base.checked_add(WINDOW).is_none() {
        return Err(SpcrError::Address(base));
    }
    let clock = if revision >= 3 && t.len() >= OFF_CLOCK + 4 {
        Some(u32_at(t, OFF_CLOCK)).filter(|c| *c != 0)
    } else {
        None
    };
    Ok(Console {
        revision,
        interface_type,
        interface,
        base,
        bit_width,
        access_size,
        interrupt_type: t[OFF_INTERRUPT_TYPE],
        gsiv: u32_at(t, OFF_GSIV),
        baud: baud(t[OFF_BAUD]),
        clock,
    })
}

/// Half-open physical range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: u64,
    pub end: u64,
}

/// Refuse a console whose register window overlaps any RAM range: the kernel
/// would be writing device registers into memory it also allocates.
pub fn check_placement(console: &Console, ram: &[Range]) -> Result<(), SpcrError> {
    let (start, end) = (console.base, console.base + WINDOW);
    if ram.iter().any(|r| start < r.end && r.start < end) {
        return Err(SpcrError::InRam(console.base));
    }
    Ok(())
}

/// PL011 peripheral ID (part 0x011, designer 0x41) and PrimeCell ID words
/// at 0xfe0..0xffc. The revision nibble in PeriphID2 is ignored.
pub fn is_pl011(ids: [u32; 8]) -> bool {
    let b = ids.map(|v| v & 0xff);
    b[0] == 0x11
        && b[1] == 0x10
        && b[2] & 0x0f == 0x04
        && b[3] == 0x00
        && b[4..] == [0x0d, 0xf0, 0x05, 0xb1]
}

/// Register offsets shared by the PL011 and the SBSA generic UART subset.
pub const REG_DR: u64 = 0x00;
pub const REG_FR: u64 = 0x18;
pub const FR_TXFF: u32 = 1 << 5;

/// Polled transmit-only driver for the window `Console::base`.
///
/// The firmware has already programmed baud rate and line control (SPCR
/// describes the configured console); the SBSA subset has no such registers
/// at all, so the driver never touches them. All accesses are 32-bit.
pub struct Uart {
    base: u64,
}

impl Uart {
    /// # Safety
    /// `console.base` must map a PL011-compatible register window of
    /// [`WINDOW`] bytes that no other code writes concurrently, with the MMU
    /// off or the window mapped as device memory.
    pub unsafe fn new(console: &Console) -> Uart {
        Uart { base: console.base }
    }

    /// # Safety
    /// As for [`Uart::new`].
    pub unsafe fn at(base: u64) -> Uart {
        Uart { base }
    }

    pub fn base(&self) -> u64 {
        self.base
    }

    /// Read the eight identification words at 0xfe0..0xffc.
    pub fn ids(&self) -> [u32; 8] {
        let mut ids = [0u32; 8];
        for (i, id) in ids.iter_mut().enumerate() {
            // SAFETY: Uart::new's contract covers the whole window.
            *id = unsafe {
                core::ptr::read_volatile((self.base + 0xfe0 + 4 * i as u64) as *const u32)
            };
        }
        ids
    }

    pub fn write_byte(&mut self, byte: u8) {
        // SAFETY: Uart::new's contract; FR and DR are 32-bit registers.
        unsafe {
            while core::ptr::read_volatile((self.base + REG_FR) as *const u32) & FR_TXFF != 0 {
                core::hint::spin_loop();
            }
            core::ptr::write_volatile((self.base + REG_DR) as *mut u32, u32::from(byte));
        }
    }
}

impl core::fmt::Write for Uart {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes() {
            self.write_byte(b);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
