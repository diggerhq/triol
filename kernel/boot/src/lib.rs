#![no_std]

//! Narrow, allocation-free checks for the one-bank ARM virt boot profile.
//! This is not intended to validate general firmware device trees.

pub const RAM_BASE: u64 = 0x4000_0000;
pub const UART_BASE: u64 = 0x0900_0000;
pub const DTB_CAP: usize = 2 << 20;

#[derive(Debug, PartialEq, Eq)]
pub struct BootInfo {
    pub ram_bytes: u64,
    pub dtb_bytes: usize,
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
pub fn parse_virt(bytes: &[u8]) -> Option<BootInfo> {
    let total = be32(bytes, 4)? as usize;
    if be32(bytes, 0)? != 0xd00d_feed || !(40..=DTB_CAP).contains(&total) {
        return None;
    }
    let blob = bytes.get(..total)?;
    if be32(blob, 20)? != 17 {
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
    let (mut root_seen, mut has_console) = (false, false);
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
                        has_console |= base == UART_BASE && bytes >= 0x1c;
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
                && has_console
                && (addr_cells, size_cells) == (2, 2) =>
            {
                return Some(BootInfo {
                    ram_bytes: memory?,
                    dtb_bytes: total,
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
