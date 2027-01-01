//! AZ04: the console UART named by the ACPI SPCR table.
//!
//! The table itself is found and parsed by AZ03 (`tirol_acpi::discover`,
//! from the RSDP in AZ02's `TIROLUEF` boot-info block). This crate decides
//! whether the UART that SPCR names may become the console ([`select`]) and
//! drives it ([`Uart`]): a polled, transmit-only PL011 / SBSA generic UART
//! driver with 32-bit accesses. Every refusal is an AZ03 [`Error`] with a
//! stable name, which the kernel prints on its early console instead of
//! losing output silently.
#![cfg_attr(not(test), no_std)]

use tirol_acpi::{Error, Kind, Spcr, SPCR_PL011};

/// Bytes of register window the driver may touch (PL011 ID registers end at 0xffc).
pub const WINDOW: u64 = 0x1000;
/// Register offsets shared by the PL011 and the SBSA generic UART subset.
pub const REG_DR: u64 = 0x00;
pub const REG_FR: u64 = 0x18;
pub const FR_TXFF: u32 = 1 << 5;
/// PrimeCell identification registers (PL011 TRM, 3.2).
pub const REG_ID: u64 = 0xfe0;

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

/// True if `[base, base + WINDOW)` overlaps one of the RAM spans (`[lo, hi)`).
pub fn overlaps_ram(base: u64, ram: &[(u64, u64)]) -> bool {
    let end = base.saturating_add(WINDOW);
    ram.iter().any(|&(lo, hi)| base < hi && lo < end)
}

/// May the UART that SPCR names become the console?
///
/// `discover` has already refused an unsupported interface type
/// (`SPCR_INTERFACE`), a non-MMIO or unaligned address and a base inside RAM
/// (`SPCR_ADDRESS`). This adds what needs the device itself: the whole
/// register window must lie outside RAM (`SPCR_ADDRESS`), the flag register
/// must answer a load (`SPCR_UNMAPPED`), and a PL011 must carry the PL011 ID
/// words (`SPCR_NOT_UART`). `read32` is a 32-bit load that returns `None` on
/// a data abort.
pub fn select(
    s: &Spcr,
    ram: &[(u64, u64)],
    mut read32: impl FnMut(u64) -> Option<u32>,
) -> Result<(), Error> {
    let e = |k| Error::new(k, *b"SPCR", s.base);
    if overlaps_ram(s.base, ram) {
        return Err(e(Kind::SpcrAddress));
    }
    read32(s.base + REG_FR).ok_or(e(Kind::SpcrUnmapped))?;
    if s.interface == SPCR_PL011 {
        let mut ids = [0u32; 8];
        for (i, id) in ids.iter_mut().enumerate() {
            *id = read32(s.base + REG_ID + 4 * i as u64).ok_or(e(Kind::SpcrUnmapped))?;
        }
        if !is_pl011(ids) {
            return Err(e(Kind::SpcrNotUart));
        }
    }
    Ok(())
}

/// Polled transmit-only driver for a PL011 or SBSA generic UART.
///
/// The firmware has already programmed baud rate and line control (SPCR
/// describes the configured console); the SBSA subset has no such registers
/// at all, so the driver never touches them. All accesses are 32-bit, which
/// both UARTs accept (the SBSA generic UART only those).
pub struct Uart {
    base: u64,
}

impl Uart {
    /// # Safety
    /// `base` must map a PL011-compatible register window of [`WINDOW`] bytes
    /// that no other code writes concurrently, with the MMU off or the window
    /// mapped as device memory. The base of an SPCR record [`select`]
    /// accepted qualifies.
    pub unsafe fn at(base: u64) -> Uart {
        Uart { base }
    }

    pub fn base(&self) -> u64 {
        self.base
    }

    pub fn write_byte(&mut self, byte: u8) {
        // SAFETY: Uart::at's contract; FR and DR are 32-bit registers.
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
