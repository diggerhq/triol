//! SCSI commands the driver issues (SPC-4 and SBC-3 public command layouts). Multi-byte CDB
//! fields are big-endian.

pub const TEST_UNIT_READY: u8 = 0x00;
pub const READ_CAPACITY_10: u8 = 0x25;
pub const READ_16: u8 = 0x88;
pub const WRITE_16: u8 = 0x8a;
pub const SYNCHRONIZE_CACHE_10: u8 = 0x35;
pub const SERVICE_ACTION_IN_16: u8 = 0x9e;
pub const SA_READ_CAPACITY_16: u8 = 0x10;

/// SCSI status.
pub const GOOD: u8 = 0x00;
pub const CHECK_CONDITION: u8 = 0x02;

/// Sense keys.
pub const KEY_NOT_READY: u8 = 0x2;
pub const KEY_UNIT_ATTENTION: u8 = 0x6;

pub fn test_unit_ready() -> ([u8; 16], u8) {
    ([0; 16], 6)
}

pub fn read_capacity_10() -> ([u8; 16], u8) {
    let mut c = [0u8; 16];
    c[0] = READ_CAPACITY_10;
    (c, 10)
}

pub fn read_capacity_16(alloc: u32) -> ([u8; 16], u8) {
    let mut c = [0u8; 16];
    c[0] = SERVICE_ACTION_IN_16;
    c[1] = SA_READ_CAPACITY_16;
    c[10..14].copy_from_slice(&alloc.to_be_bytes());
    (c, 16)
}

pub fn rw_16(write: bool, lba: u64, blocks: u32) -> ([u8; 16], u8) {
    let mut c = [0u8; 16];
    c[0] = if write { WRITE_16 } else { READ_16 };
    c[2..10].copy_from_slice(&lba.to_be_bytes());
    c[10..14].copy_from_slice(&blocks.to_be_bytes());
    (c, 16)
}

pub fn synchronize_cache_10() -> ([u8; 16], u8) {
    let mut c = [0u8; 16];
    c[0] = SYNCHRONIZE_CACHE_10;
    (c, 10)
}

/// (key, asc, ascq) from fixed (0x70/0x71) or descriptor (0x72/0x73) format sense data.
pub fn sense(s: &[u8]) -> Option<(u8, u8, u8)> {
    match s.first().map(|b| b & 0x7f) {
        Some(0x70) | Some(0x71) if s.len() >= 14 => Some((s[2] & 0x0f, s[12], s[13])),
        Some(0x72) | Some(0x73) if s.len() >= 4 => Some((s[1] & 0x0f, s[2], s[3])),
        _ => None,
    }
}

/// READ CAPACITY(10) data: (last LBA, block length).
pub fn parse_capacity_10(d: &[u8; 8]) -> (u32, u32) {
    (
        u32::from_be_bytes([d[0], d[1], d[2], d[3]]),
        u32::from_be_bytes([d[4], d[5], d[6], d[7]]),
    )
}

/// READ CAPACITY(16) data: (last LBA, block length).
pub fn parse_capacity_16(d: &[u8; 32]) -> (u64, u32) {
    let mut l = [0u8; 8];
    l.copy_from_slice(&d[0..8]);
    (
        u64::from_be_bytes(l),
        u32::from_be_bytes([d[8], d[9], d[10], d[11]]),
    )
}
