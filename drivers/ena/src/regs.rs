//! ENA register map, admin opcodes, feature ids and descriptor layouts.
//!
//! Written from the public ENA documentation and from reading the FreeBSD ena(4) driver
//! and its BSD-licensed `ena_com` headers as a reference for field positions. No code is
//! copied; names follow the public field names. The host model uses these same constants,
//! so it cannot catch a misread field: the one EC2 run is the check for that.

/// PCI vendor id of Amazon.
pub const PCI_VENDOR_AMAZON: u16 = 0x1d0f;
/// ENA physical and virtual function device ids.
pub const PCI_DEVICE_IDS: [u16; 4] = [0x0ec2, 0x1ec2, 0xec20, 0xec21];

// BAR0 registers (byte offsets).
pub const REG_VERSION: u32 = 0x00;
pub const REG_CONTROLLER_VERSION: u32 = 0x04;
pub const REG_CAPS: u32 = 0x08;
pub const REG_AQ_BASE_LO: u32 = 0x10;
pub const REG_AQ_BASE_HI: u32 = 0x14;
pub const REG_AQ_CAPS: u32 = 0x18;
pub const REG_ACQ_BASE_LO: u32 = 0x20;
pub const REG_ACQ_BASE_HI: u32 = 0x24;
pub const REG_ACQ_CAPS: u32 = 0x28;
pub const REG_AQ_DB: u32 = 0x2c;
pub const REG_AENQ_CAPS: u32 = 0x34;
pub const REG_AENQ_BASE_LO: u32 = 0x38;
pub const REG_AENQ_BASE_HI: u32 = 0x3c;
pub const REG_AENQ_HEAD_DB: u32 = 0x40;
pub const REG_INTR_MASK: u32 = 0x4c;
pub const REG_DEV_CTL: u32 = 0x54;
pub const REG_DEV_STS: u32 = 0x58;

// DEV_CTL / DEV_STS bits.
pub const DEV_CTL_RESET: u32 = 1 << 0;
pub const DEV_STS_READY: u32 = 1 << 0;
pub const DEV_STS_RESET_IN_PROGRESS: u32 = 1 << 3;
pub const DEV_STS_FATAL: u32 = 1 << 5;

/// CAPS bits 5:1: reset timeout in units of 100 ms.
pub fn caps_reset_timeout_100ms(caps: u32) -> u32 {
    (caps >> 1) & 0x1f
}
/// CAPS bits 15:8: DMA address width.
pub fn caps_dma_width(caps: u32) -> u32 {
    (caps >> 8) & 0xff
}

// Admin opcodes.
pub const OP_CREATE_SQ: u8 = 1;
pub const OP_CREATE_CQ: u8 = 3;
pub const OP_GET_FEATURE: u8 = 8;
pub const OP_SET_FEATURE: u8 = 9;

// Feature ids.
pub const FEAT_DEVICE_ATTRIBUTES: u8 = 1;
pub const FEAT_MAX_QUEUES_NUM: u8 = 2;
pub const FEAT_LLQ: u8 = 4;
pub const FEAT_MTU: u8 = 14;
pub const FEAT_AENQ_CONFIG: u8 = 26;

// Admin completion status.
pub const ADMIN_SUCCESS: u8 = 0;

// AENQ groups.
pub const AENQ_LINK_CHANGE: u16 = 0;
pub const AENQ_FATAL_ERROR: u16 = 1;
pub const AENQ_WARNING: u16 = 2;
pub const AENQ_NOTIFICATION: u16 = 3;
pub const AENQ_KEEP_ALIVE: u16 = 4;
/// Highest group this driver knows; anything above is counted as unknown.
pub const AENQ_KNOWN_MAX: u16 = 6;

// Entry sizes in bytes.
pub const AQ_ENTRY: usize = 64;
pub const ACQ_ENTRY: usize = 64;
pub const AENQ_ENTRY: usize = 64;
pub const TX_DESC: usize = 16;
pub const TX_CDESC: usize = 8;
pub const RX_DESC: usize = 16;
pub const RX_CDESC: usize = 16;

// Create SQ fields.
pub const SQ_DIR_TX: u8 = 1;
pub const SQ_DIR_RX: u8 = 2;
pub const PLACEMENT_HOST: u8 = 1;
pub const PLACEMENT_DEV: u8 = 3;
pub const COMPLETION_DESC: u8 = 0;

/// DEVICE_ATTRIBUTES.supported_features bit for a feature id.
pub fn feature_bit(id: u8) -> u32 {
    1u32 << id
}

// TX descriptor len_ctrl bits.
pub const TX_PHASE: u32 = 1 << 26;
pub const TX_FIRST: u32 = 1 << 28;
pub const TX_LAST: u32 = 1 << 29;
pub const TX_COMP_REQ: u32 = 1 << 30;

// RX descriptor ctrl bits.
pub const RX_PHASE: u8 = 1 << 0;
pub const RX_FIRST: u8 = 1 << 2;
pub const RX_LAST: u8 = 1 << 3;
pub const RX_COMP_REQ: u8 = 1 << 4;

// RX completion status bits.
pub const RXC_PHASE: u32 = 1 << 24;
pub const RXC_FIRST: u32 = 1 << 26;
pub const RXC_LAST: u32 = 1 << 27;

/// Interrupt unmask register value (bit 30), no moderation delay.
pub const INTR_UNMASK: u32 = 1 << 30;

/// Expected phase bit for the entry at free-running counter `c` in a ring of `depth`.
pub fn phase_for(c: u32, depth: u32) -> bool {
    (c / depth) % 2 == 0
}

pub fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
pub fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
pub fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
/// ena_common_mem_addr: low 32 bits, then high 16 bits.
pub fn put_addr(b: &mut [u8], o: usize, a: u64) {
    put32(b, o, a as u32);
    put16(b, o + 4, (a >> 32) as u16);
}
pub fn get_addr(b: &[u8], o: usize) -> u64 {
    le32(b, o) as u64 | ((le16(b, o + 4) as u64) << 32)
}
