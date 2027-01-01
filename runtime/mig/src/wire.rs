//! Interface facts, each with its source. Facts only; no code or text copied
//! (A11 decision 2, hashes in `PROVENANCE.json`).
//!
//! - Mach message layout and dispositions: XNU `xnu-12377.121.6` `osfmk/mach/message.h`
//!   (the same facts F04 pinned in `kernel/mach/src/abi.rs`; restated here because guest
//!   runtime code must not link kernel code).
//! - MIG error codes and `mig_reply_error_t` (header, NDR record, RetCode): XNU
//!   `osfmk/mach/mig_errors.h`. NDR record fields: `osfmk/mach/ndr.h`.
//! - Reply id = request id + 100: MIG convention, visible in every XNU `*.defs`-generated
//!   header; checked against `mig.h`'s `mig_routine_descriptor` use.
//! - Bootstrap: launchd `launchd-842.92.1` (Apache-2.0) `src/job.defs` (subsystem `job`
//!   400: create_server 400, reboot2 401, check_in2 402, register2 403, look_up2 404),
//!   `src/job_types.defs` (`name_t` = `c_string[128]`, `uuid_t` = 16 bytes, `pid_t` =
//!   `integer_t`) and `liblaunch/bootstrap.h` (error codes, `BOOTSTRAP_MAX_NAME_LEN`).

// ---- Mach message (message.h) ----
pub const HEADER_SIZE: usize = 24;
pub const DESC_SIZE: usize = 12;
pub const TRAILER_SIZE: usize = 8;
pub const BITS_REMOTE_MASK: u32 = 0x0000_001f;
pub const BITS_LOCAL_MASK: u32 = 0x0000_1f00;
pub const BITS_VOUCHER_MASK: u32 = 0x001f_0000;
pub const BITS_COMPLEX: u32 = 0x8000_0000;
pub const DESC_PORT: u8 = 0;
pub const PORT_NULL: u32 = 0;
pub const PORT_DEAD: u32 = !0;

pub const MOVE_RECEIVE: u8 = 16;
pub const MOVE_SEND: u8 = 17;
pub const MOVE_SEND_ONCE: u8 = 18;
pub const COPY_SEND: u8 = 19;
pub const MAKE_SEND: u8 = 20;
pub const MAKE_SEND_ONCE: u8 = 21;
/// Received right types share the MOVE_* values.
pub const PORT_RECEIVE: u8 = MOVE_RECEIVE;
pub const PORT_SEND: u8 = MOVE_SEND;
pub const PORT_SEND_ONCE: u8 = MOVE_SEND_ONCE;

pub const SEND_MSG: u32 = 0x1;
pub const RCV_MSG: u32 = 0x2;
pub const SEND_TIMEOUT: u32 = 0x10;
pub const RCV_TIMEOUT: u32 = 0x100;
pub const MSG_SUCCESS: u32 = 0;
pub const SEND_INVALID_DEST: u32 = 0x1000_0003;
pub const RCV_TIMED_OUT: u32 = 0x1000_4003;

// mach_port_right_t (port.h) and kern_return_t (kern_return.h)
pub const RIGHT_SEND: u32 = 0;
pub const RIGHT_RECEIVE: u32 = 1;
pub const RIGHT_DEAD_NAME: u32 = 4;
pub const KERN_SUCCESS: i32 = 0;

// ---- MIG (mig_errors.h, ndr.h) ----
pub const MIG_TYPE_ERROR: i32 = -300;
pub const MIG_REPLY_MISMATCH: i32 = -301;
pub const MIG_BAD_ID: i32 = -303;
pub const MIG_BAD_ARGUMENTS: i32 = -304;
pub const MIG_NO_REPLY: i32 = -305;
/// `NDR_record` for this target: mig_vers 0, if_vers 0, reserved 0, mig_encoding 0,
/// int_rep 1 (little-endian), char_rep 0 (ASCII), float_rep 0 (IEEE), reserved 0.
pub const NDR: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];
pub const REPLY_ID_DELTA: i32 = 100;
/// `mig_reply_error_t`: header, NDR, RetCode.
pub const ERROR_REPLY_SIZE: usize = HEADER_SIZE + 8 + 4;

// ---- Bootstrap (job.defs, bootstrap.h) ----
pub const JOB_SUBSYSTEM: i32 = 400;
pub const CHECK_IN2: i32 = 402;
pub const LOOK_UP2: i32 = 404;
pub const NAME_LEN: usize = 128;
pub const UUID_LEN: usize = 16;
pub const BOOTSTRAP_NOT_PRIVILEGED: i32 = 1100;
pub const BOOTSTRAP_UNKNOWN_SERVICE: i32 = 1102;
pub const BOOTSTRAP_SERVICE_ACTIVE: i32 = 1103;
pub const BOOTSTRAP_NO_MEMORY: i32 = 1105;

/// check_in2 request: header, NDR, servicename, flags (u64 at 4-byte alignment; MIG
/// messages are packed to 4).
pub const CHECK_IN2_REQ: usize = HEADER_SIZE + 8 + NAME_LEN + 8;
/// check_in2 reply: header, body count, one port descriptor, NDR, instanceid.
pub const CHECK_IN2_REP: usize = HEADER_SIZE + 4 + DESC_SIZE + 8 + UUID_LEN;
/// look_up2 request: header, NDR, servicename, targetpid, instanceid, flags.
/// (`servercreds` comes from the receive trailer, not the body.)
pub const LOOK_UP2_REQ: usize = HEADER_SIZE + 8 + NAME_LEN + 4 + UUID_LEN + 8;
/// look_up2 reply: header, body count, one port descriptor (no plain out arguments).
pub const LOOK_UP2_REP: usize = HEADER_SIZE + 4 + DESC_SIZE;

/// Largest message this crate builds or accepts (fits F04's 332-byte send limit).
pub const MAX_MSG: usize = 256;
