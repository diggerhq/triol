//! VSTOR (storvsc/storvsp) packet layout: interface facts from the public Hyper-V storage
//! protocol description, cross-checked against FreeBSD's BSD-2-Clause `hv_vstorage.h`
//! (facts only, no code). `CONFIRM` marks values to check first on Azure.

/// VSTOR operations (`vstor_packet.operation`).
pub const OP_COMPLETE_IO: u32 = 1;
pub const OP_REMOVE_DEVICE: u32 = 2;
pub const OP_EXECUTE_SRB: u32 = 3;
pub const OP_BEGIN_INITIALIZATION: u32 = 7;
pub const OP_END_INITIALIZATION: u32 = 8;
pub const OP_QUERY_PROTOCOL_VERSION: u32 = 9;
pub const OP_QUERY_PROPERTIES: u32 = 10;
pub const OP_ENUMERATE_BUS: u32 = 11;

/// `vstor_packet.flags`: the sender wants a completion.
pub const FLAG_REQUEST_COMPLETION: u32 = 1;

/// Protocol versions, newest first (major << 8 | minor). Only the Windows 8 and later
/// layout (52-byte SRB with the win8 extension) is implemented; older hosts are refused.
/// CONFIRM: which one Azure Arm64 accepts.
pub const VERSIONS: [u16; 3] = [0x0602, 0x0600, 0x0501];

/// Packet: operation u32, flags u32, status u32, then a 52-byte union.
pub const PKT_LEN: usize = 64;
pub const P_OP: usize = 0;
pub const P_FLAGS: usize = 4;
pub const P_STATUS: usize = 8;
pub const P_UNION: usize = 12;

/// Union as protocol version: major_minor u16, revision u16.
pub const V_MAJOR_MINOR: usize = P_UNION;
pub const V_REVISION: usize = P_UNION + 2;

/// Union as channel properties (24 bytes).
pub const PROP_MAX_CHANNELS: usize = P_UNION + 4;
pub const PROP_FLAGS: usize = P_UNION + 8;
pub const PROP_MAX_TRANSFER: usize = P_UNION + 12;
pub const PROP_LEN: usize = P_UNION + 24;

/// Union as SCSI request block (win8 layout, 52 bytes).
pub const SRB_LEN: u16 = 52;
pub const S_LENGTH: usize = P_UNION;
pub const S_SRB_STATUS: usize = P_UNION + 2;
pub const S_SCSI_STATUS: usize = P_UNION + 3;
pub const S_PORT: usize = P_UNION + 4;
pub const S_PATH: usize = P_UNION + 5;
pub const S_TARGET: usize = P_UNION + 6;
pub const S_LUN: usize = P_UNION + 7;
pub const S_CDB_LEN: usize = P_UNION + 8;
pub const S_SENSE_LEN: usize = P_UNION + 9;
pub const S_DATA_IN: usize = P_UNION + 10;
pub const S_TRANSFER_LEN: usize = P_UNION + 12;
/// CDB on the way out, sense data on the way back (union of 20 bytes).
pub const S_CDB: usize = P_UNION + 16;
pub const CDB_MAX: usize = 16;
pub const SENSE_MAX: u8 = 20;
pub const S_QUEUE_TAG: usize = P_UNION + 38;
pub const S_QUEUE_ACTION: usize = P_UNION + 39;
pub const S_SRB_FLAGS: usize = P_UNION + 40;
pub const S_TIMEOUT: usize = P_UNION + 44;

/// `data_in`.
pub const DATA_WRITE: u8 = 0;
pub const DATA_READ: u8 = 1;
pub const DATA_NONE: u8 = 2;

/// SRB flags (win8 extension).
pub const SRB_FLAGS_DISABLE_SYNCH_TRANSFER: u32 = 0x08;
pub const SRB_FLAGS_DATA_IN: u32 = 0x40;
pub const SRB_FLAGS_DATA_OUT: u32 = 0x80;
/// Untagged request, simple queue action.
pub const QUEUE_TAG_UNTAGGED: u8 = 0xff;
pub const QUEUE_ACTION_SIMPLE: u8 = 0x20;
/// Seconds; the host's own timeout for the request.
pub const SRB_TIMEOUT_S: u32 = 60;

/// SRB status (low 6 bits; 0x80 = autosense valid, 0x40 = queue frozen).
pub const SRB_STATUS_SUCCESS: u8 = 0x01;
pub const SRB_STATUS_MASK: u8 = 0x3f;
pub const SRB_STATUS_AUTOSENSE_VALID: u8 = 0x80;
