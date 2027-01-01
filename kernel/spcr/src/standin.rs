//! STUB until AZ02 (UEFI hand-off) and AZ03 (ACPI parsing) land.
//!
//! QEMU virt publishes its ACPI tables through fw_cfg as two blobs,
//! `etc/acpi/rsdp` and `etc/acpi/tables`, plus `etc/table-loader`, a script
//! that firmware runs to place them: each pointer field holds an offset into
//! its target blob until ADD_POINTER adds the blob's load address, and each
//! checksum is filled in by ADD_CHECKSUM. This module does exactly the
//! firmware's part for those two blobs, then walks RSDP -> XSDT -> SPCR, so
//! the probe sees the same bytes a UEFI kernel would find through the config
//! table. Written from QEMU's documented fw_cfg interface
//! (docs/specs/fw_cfg.rst) and the ACPI 6.x RSDP/XSDT layout.

use crate::{checked_table, SpcrError};

pub const CMD_LEN: usize = 128;
pub const NAME_LEN: usize = 56;
const CMD_ALLOCATE: u32 = 1;
const CMD_ADD_POINTER: u32 = 2;
const CMD_ADD_CHECKSUM: u32 = 3;
const CMD_WRITE_POINTER: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandInError {
    /// The loader script names a blob the stand-in did not load.
    LoaderFile,
    /// A command whose fields fall outside its blob, or a script whose length
    /// is not a multiple of 128.
    LoaderRange,
    /// WRITE_POINTER or an unknown command: not needed for virt's tables.
    LoaderCommand(u32),
    Rsdp,
    Xsdt,
    /// No SPCR entry in the XSDT.
    NoSpcr,
    /// An XSDT entry points outside the loaded blobs.
    Pointer(u64),
    Table(SpcrError),
}

impl StandInError {
    pub fn name(self) -> &'static str {
        match self {
            StandInError::LoaderFile => "ACPI_LOADER_FILE",
            StandInError::LoaderRange => "ACPI_LOADER_RANGE",
            StandInError::LoaderCommand(_) => "ACPI_LOADER_COMMAND",
            StandInError::Rsdp => "ACPI_RSDP",
            StandInError::Xsdt => "ACPI_XSDT",
            StandInError::NoSpcr => "ACPI_NO_SPCR",
            StandInError::Pointer(_) => "ACPI_POINTER",
            StandInError::Table(e) => e.name(),
        }
    }
}

/// One fw_cfg blob copied into guest memory at `addr`.
pub struct Blob<'a> {
    pub name: &'a [u8],
    pub addr: u64,
    pub data: &'a mut [u8],
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn name_field(field: &[u8]) -> &[u8] {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    &field[..end]
}

fn find(blobs: &[Blob], field: &[u8]) -> Result<usize, StandInError> {
    let name = name_field(field);
    blobs
        .iter()
        .position(|b| b.name == name)
        .ok_or(StandInError::LoaderFile)
}

/// Run QEMU's table-loader `script` over `blobs`, as firmware does.
pub fn apply_loader(script: &[u8], blobs: &mut [Blob]) -> Result<(), StandInError> {
    if script.len() % CMD_LEN != 0 {
        return Err(StandInError::LoaderRange);
    }
    for cmd in script.chunks_exact(CMD_LEN) {
        let kind = le32(cmd, 0);
        let body = &cmd[4..];
        match kind {
            0 => {}
            CMD_ALLOCATE => {
                find(blobs, &body[..NAME_LEN])?;
            }
            CMD_ADD_POINTER => {
                let dst = find(blobs, &body[..NAME_LEN])?;
                let src = find(blobs, &body[NAME_LEN..2 * NAME_LEN])?;
                let offset = le32(body, 2 * NAME_LEN) as usize;
                let size = body[2 * NAME_LEN + 4] as usize;
                if !matches!(size, 1 | 2 | 4 | 8) {
                    return Err(StandInError::LoaderRange);
                }
                let add = blobs[src].addr;
                let field = offset
                    .checked_add(size)
                    .and_then(|end| blobs[dst].data.get_mut(offset..end))
                    .ok_or(StandInError::LoaderRange)?;
                let mut raw = [0u8; 8];
                raw[..size].copy_from_slice(field);
                let value = u64::from_le_bytes(raw)
                    .checked_add(add)
                    .filter(|v| size == 8 || *v >> (8 * size) == 0)
                    .ok_or(StandInError::LoaderRange)?;
                field.copy_from_slice(&value.to_le_bytes()[..size]);
            }
            CMD_ADD_CHECKSUM => {
                let file = find(blobs, &body[..NAME_LEN])?;
                let offset = le32(body, NAME_LEN) as usize;
                let start = le32(body, NAME_LEN + 4) as usize;
                let len = le32(body, NAME_LEN + 8) as usize;
                let data = &mut *blobs[file].data;
                let sum = start
                    .checked_add(len)
                    .and_then(|end| data.get(start..end))
                    .map(crate::checksum)
                    .ok_or(StandInError::LoaderRange)?;
                let field = data.get_mut(offset).ok_or(StandInError::LoaderRange)?;
                *field = field.wrapping_sub(sum);
            }
            CMD_WRITE_POINTER => return Err(StandInError::LoaderCommand(kind)),
            other => return Err(StandInError::LoaderCommand(other)),
        }
    }
    Ok(())
}

/// Resolve a physical range inside one of the loaded blobs; anything else is
/// refused, so a bad pointer can never make the probe read arbitrary memory.
fn view<'a>(blobs: &'a [Blob], addr: u64, len: usize) -> Option<&'a [u8]> {
    blobs.iter().find_map(|b| {
        let off = usize::try_from(addr.checked_sub(b.addr)?).ok()?;
        b.data.get(off..off.checked_add(len)?)
    })
}

fn table_at<'a>(blobs: &'a [Blob], addr: u64) -> Option<&'a [u8]> {
    let head = view(blobs, addr, 8)?;
    view(blobs, addr, le32(head, 4) as usize)
}

/// After `apply_loader`: RSDP (blob `rsdp`) -> XSDT -> the SPCR table bytes
/// and their physical address.
pub fn find_spcr<'a>(blobs: &'a [Blob], rsdp: usize) -> Result<(u64, &'a [u8]), StandInError> {
    let r = &*blobs[rsdp].data;
    if r.len() < 36 || &r[..8] != b"RSD PTR " || r[15] < 2 {
        return Err(StandInError::Rsdp);
    }
    if crate::checksum(&r[..20]) != 0 || le32(r, 20) != 36 || crate::checksum(&r[..36]) != 0 {
        return Err(StandInError::Rsdp);
    }
    let xsdt_addr = u64::from(le32(r, 24)) | (u64::from(le32(r, 28)) << 32);
    let xsdt = table_at(blobs, xsdt_addr).ok_or(StandInError::Pointer(xsdt_addr))?;
    let xsdt = checked_table(xsdt, b"XSDT").map_err(|_| StandInError::Xsdt)?;
    if (xsdt.len() - 36) % 8 != 0 {
        return Err(StandInError::Xsdt);
    }
    for entry in xsdt[36..].chunks_exact(8) {
        let addr = u64::from(le32(entry, 0)) | (u64::from(le32(entry, 4)) << 32);
        let sig = view(blobs, addr, 4).ok_or(StandInError::Pointer(addr))?;
        if sig == b"SPCR" {
            let t = table_at(blobs, addr).ok_or(StandInError::Pointer(addr))?;
            return Ok((addr, t));
        }
    }
    Err(StandInError::NoSpcr)
}
