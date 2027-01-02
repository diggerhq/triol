//! Interface facts of the XPC wire format. Source: Darling libxpc
//! `internal-include/xpc/serialization.h`, `src/serialization.m` and the object classes'
//! `serialize:` methods at 42a9518 (pinned in `third_party/darling-libxpc`), which in turn
//! cite public write-ups of Apple's format. All numbers are little-endian; every field is
//! padded to 4 bytes; sizes never include the field that holds them.

/// `"@XPC"` read as a little-endian u32.
pub const MAGIC: u32 = 0x4058_5043;
pub const VERSION: u32 = 5;

pub const T_NULL: u32 = 0x01000;
pub const T_BOOL: u32 = 0x02000;
pub const T_INT64: u32 = 0x03000;
pub const T_UINT64: u32 = 0x04000;
pub const T_DOUBLE: u32 = 0x05000;
pub const T_POINTER: u32 = 0x06000;
pub const T_DATE: u32 = 0x07000;
pub const T_DATA: u32 = 0x08000;
pub const T_STRING: u32 = 0x09000;
pub const T_UUID: u32 = 0x0a000;
pub const T_FD: u32 = 0x0b000;
pub const T_SHMEM: u32 = 0x0c000;
pub const T_MACH_SEND: u32 = 0x0d000;
pub const T_ARRAY: u32 = 0x0e000;
pub const T_DICT: u32 = 0x0f000;
pub const T_ERROR: u32 = 0x10000;
pub const T_CONNECTION: u32 = 0x11000;
pub const T_ENDPOINT: u32 = 0x12000;
pub const T_MACH_RECV: u32 = 0x15000;
pub const T_FILE_TRANSFER: u32 = 0x1a000;

/// Mach message ids.
pub const ID_CHECKIN: i32 = 0x7730_3074; // "w00t"
pub const ID_MESSAGE: i32 = 0x1000_0000;
pub const ID_ASYNC_REPLY: i32 = 0x2000_0000;

/// Data larger than this goes out of line as a memory-entry send right (Darling
/// `XPC_DATA_INLINE_MAX`). Tirol has no memory entries yet: such data is unsupported.
pub const DATA_INLINE_MAX: usize = 0x4000;

/// Ports are grouped by send disposition, MOVE_RECEIVE (16) to MAKE_SEND_ONCE (21), in
/// that order. More than this many in one group go as an out-of-line port array
/// (Darling `OOL_PORT_THRESHOLD`), which F04 does not model.
pub const OOL_PORT_THRESHOLD: usize = 1;

/// Nesting limit of arrays and dictionaries on decode (Tirol's choice: bounded recursion).
pub const MAX_DEPTH: usize = 32;

/// Pad to a multiple of 4.
pub const fn pad4(n: usize) -> usize {
    (n + 3) & !3
}
