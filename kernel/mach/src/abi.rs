//! Darwin interface constants. Values read from the XNU files A02 pinned
//! (`xnu-12377.121.6`, commit 9b6e7590…, APSL-2.0, hashes in `spec/arm64/sources.json`):
//! `osfmk/kern/syscall_sw.c`, `osfmk/mach/message.h`, `osfmk/mach/port.h`,
//! `osfmk/mach/kern_return.h`. Facts only; no code copied (A11 decision 2).

// Mach trap indices (x16 = -index, sign-extended).
pub const TRAP_PORT_DEALLOCATE: u32 = 18;
pub const TRAP_PORT_MOD_REFS: u32 = 19;
pub const TRAP_REPLY_PORT: u32 = 26;
pub const TRAP_TASK_SELF: u32 = 28;
pub const TRAP_MACH_MSG: u32 = 31;

// kern_return_t
pub const KERN_SUCCESS: u32 = 0;
pub const KERN_INVALID_ARGUMENT: u32 = 4;
pub const KERN_INVALID_NAME: u32 = 15;
pub const KERN_INVALID_RIGHT: u32 = 17;
pub const KERN_INVALID_VALUE: u32 = 18;
pub const KERN_UREFS_OVERFLOW: u32 = 19;

// mach_port_right_t
pub const RIGHT_SEND: u32 = 0;
pub const RIGHT_RECEIVE: u32 = 1;
pub const RIGHT_SEND_ONCE: u32 = 2;
pub const RIGHT_PORT_SET: u32 = 3;
pub const RIGHT_DEAD_NAME: u32 = 4;

pub const PORT_NULL: u32 = 0;
pub const PORT_DEAD: u32 = !0;
/// Largest user reference count (16-bit field in the entry).
pub const UREFS_MAX: u32 = 0xffff;
/// MACH_PORT_QLIMIT_DEFAULT (= QLIMIT_BASIC).
pub const QLIMIT_DEFAULT: usize = 5;

// mach_msg_type_name_t dispositions (send side) and received types.
pub const MOVE_RECEIVE: u8 = 16;
pub const MOVE_SEND: u8 = 17;
pub const MOVE_SEND_ONCE: u8 = 18;
pub const COPY_SEND: u8 = 19;
pub const MAKE_SEND: u8 = 20;
pub const MAKE_SEND_ONCE: u8 = 21;
pub const PORT_RECEIVE: u8 = MOVE_RECEIVE;
pub const PORT_SEND: u8 = MOVE_SEND;
pub const PORT_SEND_ONCE: u8 = MOVE_SEND_ONCE;

// msgh_bits
pub const BITS_REMOTE_MASK: u32 = 0x0000_001f;
pub const BITS_LOCAL_MASK: u32 = 0x0000_1f00;
pub const BITS_VOUCHER_MASK: u32 = 0x001f_0000;
pub const BITS_COMPLEX: u32 = 0x8000_0000;
pub const BITS_USER: u32 = 0x801f_1f1f;

pub const DESC_PORT: u8 = 0;
pub const HEADER_SIZE: usize = 24;
pub const DESC_SIZE: usize = 12;
/// mach_msg_trailer_t format 0: type u32 = 0, size u32 = 8.
pub const TRAILER_SIZE: usize = 8;

// mach_msg options
pub const SEND_MSG: u32 = 0x1;
pub const RCV_MSG: u32 = 0x2;
pub const SEND_TIMEOUT: u32 = 0x10;
pub const RCV_TIMEOUT: u32 = 0x100;

// mach_msg_return_t
pub const MSG_SUCCESS: u32 = 0;
pub const SEND_INVALID_DATA: u32 = 0x1000_0002;
pub const SEND_INVALID_DEST: u32 = 0x1000_0003;
pub const SEND_TIMED_OUT: u32 = 0x1000_0004;
pub const SEND_INVALID_VOUCHER: u32 = 0x1000_0005;
pub const SEND_MSG_TOO_SMALL: u32 = 0x1000_0008;
pub const SEND_INVALID_REPLY: u32 = 0x1000_0009;
pub const SEND_INVALID_RIGHT: u32 = 0x1000_000a;
pub const SEND_NO_BUFFER: u32 = 0x1000_000d;
pub const SEND_TOO_LARGE: u32 = 0x1000_000e;
pub const SEND_INVALID_TYPE: u32 = 0x1000_000f;
pub const SEND_INVALID_HEADER: u32 = 0x1000_0010;
pub const RCV_INVALID_NAME: u32 = 0x1000_4002;
pub const RCV_TIMED_OUT: u32 = 0x1000_4003;
pub const RCV_TOO_LARGE: u32 = 0x1000_4004;
pub const RCV_INVALID_DATA: u32 = 0x1000_4008;
pub const RCV_PORT_DIED: u32 = 0x1000_4009;
pub const RCV_HEADER_ERROR: u32 = 0x1000_400b;
pub const MSG_IPC_SPACE: u32 = 0x0000_2000;

pub const KERN_ALREADY_IN_SET: u32 = 11;
pub const KERN_NOT_IN_SET: u32 = 12;

pub const MACH_PORT_LIMITS_INFO: u32 = 1;
pub const QLIMIT_MAX: u32 = 1024;
