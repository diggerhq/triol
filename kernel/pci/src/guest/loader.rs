//! Copied from kernel/acpi/src/loader.rs (AZ03, same repository) as part of
//! the STUB firmware step; delete when AZ02/AZ03 hand over the RSDP.
//!
//! QEMU's fw_cfg ACPI table-loader script (`etc/table-loader`), the same
//! protocol EDK2's QEMU platform driver runs to install the tables AAVMF then
//! publishes. The guest runs it itself so that QEMU's unmodified tables reach
//! the parser without a device tree while AZ02's UEFI stub is not merged.
//!
//! Command layout (128 bytes, little-endian) per QEMU docs/specs/fw_cfg.rst
//! and hw/acpi/bios-linker-loader.c (public interface facts, no code copied):
//! u32 command, then
//! 1 ALLOCATE:     file[56], align u32, zone u8
//! 2 ADD_POINTER:  dest[56], src[56], offset u32, size u8
//! 3 ADD_CHECKSUM: file[56], offset u32, start u32, length u32
//! 4 WRITE_POINTER: writes a guest address back to QEMU; not needed for
//!   discovery and reported as skipped.

pub const ENTRY: usize = 128;
pub const NAME: usize = 56;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderError {
    Truncated,
    UnknownCommand(u32),
    UnknownFile,
    Bounds,
    PointerSize,
}

impl LoaderError {
    pub fn name(&self) -> &'static str {
        match self {
            LoaderError::Truncated => "LOADER_TRUNCATED",
            LoaderError::UnknownCommand(_) => "LOADER_COMMAND",
            LoaderError::UnknownFile => "LOADER_FILE",
            LoaderError::Bounds => "LOADER_BOUNDS",
            LoaderError::PointerSize => "LOADER_POINTER",
        }
    }
}

/// The blobs the script refers to, already allocated at their final
/// physical addresses.
pub trait Files {
    /// Index of the blob called `name` (NUL-padded as in the script).
    fn index(&self, name: &[u8]) -> Option<usize>;
    fn addr(&self, i: usize) -> u64;
    fn data(&mut self, i: usize) -> &mut [u8];
}

pub fn file_name(raw: &[u8]) -> &[u8] {
    let n = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    &raw[..n]
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Each ALLOCATE command in order: (name, alignment).
pub fn allocations(script: &[u8]) -> impl Iterator<Item = (&[u8], u32)> {
    script.chunks_exact(ENTRY).filter_map(|e| {
        (u32_at(e, 0) == 1).then(|| (file_name(&e[4..4 + NAME]), u32_at(e, 4 + NAME)))
    })
}

/// Apply pointer and checksum commands. Returns how many WRITE_POINTER
/// commands were skipped.
pub fn link<F: Files>(script: &[u8], files: &mut F) -> Result<usize, LoaderError> {
    if script.len() % ENTRY != 0 {
        return Err(LoaderError::Truncated);
    }
    let mut skipped = 0;
    for e in script.chunks_exact(ENTRY) {
        match u32_at(e, 0) {
            0 => {}
            1 => {
                files
                    .index(file_name(&e[4..4 + NAME]))
                    .ok_or(LoaderError::UnknownFile)?;
            }
            2 => {
                let d = files
                    .index(file_name(&e[4..4 + NAME]))
                    .ok_or(LoaderError::UnknownFile)?;
                let s = files
                    .index(file_name(&e[4 + NAME..4 + 2 * NAME]))
                    .ok_or(LoaderError::UnknownFile)?;
                let off = u32_at(e, 4 + 2 * NAME) as usize;
                let size = e[8 + 2 * NAME] as usize;
                if !matches!(size, 1 | 2 | 4 | 8) {
                    return Err(LoaderError::PointerSize);
                }
                let base = files.addr(s);
                let buf = files.data(d);
                let f = buf
                    .get_mut(off..off.checked_add(size).ok_or(LoaderError::Bounds)?)
                    .ok_or(LoaderError::Bounds)?;
                let mut v = [0u8; 8];
                v[..size].copy_from_slice(f);
                let n = u64::from_le_bytes(v).wrapping_add(base);
                f.copy_from_slice(&n.to_le_bytes()[..size]);
            }
            3 => {
                let i = files
                    .index(file_name(&e[4..4 + NAME]))
                    .ok_or(LoaderError::UnknownFile)?;
                let off = u32_at(e, 4 + NAME) as usize;
                let start = u32_at(e, 8 + NAME) as usize;
                let len = u32_at(e, 12 + NAME) as usize;
                let buf = files.data(i);
                let end = start.checked_add(len).ok_or(LoaderError::Bounds)?;
                if end > buf.len() || off >= buf.len() {
                    return Err(LoaderError::Bounds);
                }
                buf[off] = 0;
                let s = tirol_pci::tables::sum8(&buf[start..end]);
                buf[off] = 0u8.wrapping_sub(s);
            }
            4 => skipped += 1,
            c => return Err(LoaderError::UnknownCommand(c)),
        }
    }
    Ok(skipped)
}
