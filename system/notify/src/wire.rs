//! Wire facts and Tirol v0 protocol numbers.
//!
//! notifyd facts come from Apple's libnotify `Libnotify-348.100.7` (APSL-2.0, commit
//! 715d461, file hashes in `PROVENANCE.json`), read as interface facts only; no code or
//! text is copied:
//!
//! - `notify_ipc.defs`: subsystem `notify_ipc` 1000 (two leading `skip`s), routine order
//!   and argument order, `notify_name` = `c_string[*:512]`, `ServerAuditToken` on every
//!   routine (the caller comes from the receive trailer, never the body).
//! - `notify.h` / `notify_internal.h`: status codes; `NOTIFY_TOKEN_INVALID`;
//!   `NOTIFY_STATUS_NO_NID` (60).
//! - `libnotify.h`: `NOTIFY_SERVICE_NAME`, `NOTIFY_IPC_VERSION` 3.
//! - `libnotify.c` `_internal_send`: a port delivery is an empty message
//!   (`mach_msg_empty_send_t`), COPY_SEND, with `msgh_id` = the client's token.
//! - `notifyd/notify_proc.c` `__notify_server_post_2`: posting a name nobody registered
//!   delivers nothing and answers `NOTIFY_STATUS_NO_NID` with name id `UINT64_MAX`.
//!
//! distnoted and pboard are closed-source on macOS and have no published MIG
//! interface. Their protocols here are Tirol v0 (original), numbered from 7100 and 7200.
//! The service names are the ones macOS registers with launchd as far as public
//! documentation shows; they are unverified against a Mac capture (see README).

// ---- notifyd (notify_ipc.defs) ----
pub const NOTIFY_SERVICE_NAME: &[u8] = b"com.apple.system.notification_center";
pub const NOTIFY_IPC_VERSION: u32 = 3;
pub const NOTIFY_SUBSYSTEM: i32 = 1000;
/// `c_string[*:512]` bound, including the terminating NUL.
pub const NOTIFY_NAME_MAX: usize = 512;

/// Routine names of subsystem 1000, in order from id 1000. `None` is a `skip`. The
/// bool says whether it is a `routine` (has a reply) rather than a `simpleroutine`.
pub const NOTIFY_ROUTINES: [(Option<&str>, bool); 33] = [
    (None, false),
    (None, false),
    (Some("check"), true),
    (Some("get_state"), true),
    (Some("suspend"), true),
    (Some("resume"), true),
    (Some("suspend_pid"), false),
    (Some("resume_pid"), false),
    (Some("post_2"), true),
    (Some("post_3"), false),
    (Some("post_4"), false),
    (Some("register_plain_2"), false),
    (Some("register_check_2"), true),
    (Some("register_signal_2"), false),
    (Some("register_fd_2"), false),
    (Some("register_mach_port_2"), false),
    (Some("cancel_2"), false),
    (Some("get_state_2"), true),
    (Some("get_state_3"), true),
    (Some("set_state_2"), false),
    (Some("set_state_3"), true),
    (Some("monitor_file_2"), false),
    (Some("regenerate"), true),
    (Some("checkin"), true),
    (Some("dump"), true),
    (Some("generate_common_port"), true),
    (Some("register_common_port"), false),
    (Some("register_mach_port_3"), true),
    (Some("filtered_checkin"), true),
    (Some("filtered_post"), false),
    (Some("filtered_regenerate"), true),
    (Some("filtered_set_state_2"), false),
    (Some("filtered_set_state_3"), true),
];

pub const N_CHECK: i32 = 1002;
pub const N_GET_STATE: i32 = 1003;
pub const N_SUSPEND: i32 = 1004;
pub const N_RESUME: i32 = 1005;
pub const N_SUSPEND_PID: i32 = 1006;
pub const N_RESUME_PID: i32 = 1007;
pub const N_POST_2: i32 = 1008;
pub const N_POST_3: i32 = 1009;
pub const N_POST_4: i32 = 1010;
pub const N_REGISTER_PLAIN_2: i32 = 1011;
pub const N_REGISTER_CHECK_2: i32 = 1012;
pub const N_REGISTER_MACH_PORT_2: i32 = 1015;
pub const N_CANCEL_2: i32 = 1016;
pub const N_GET_STATE_2: i32 = 1017;
pub const N_GET_STATE_3: i32 = 1018;
pub const N_SET_STATE_2: i32 = 1019;
pub const N_SET_STATE_3: i32 = 1020;
pub const N_CHECKIN: i32 = 1023;

// notify.h / notify_internal.h
pub const NOTIFY_STATUS_OK: u32 = 0;
pub const NOTIFY_STATUS_INVALID_NAME: u32 = 1;
pub const NOTIFY_STATUS_INVALID_TOKEN: u32 = 2;
pub const NOTIFY_STATUS_INVALID_PORT: u32 = 3;
pub const NOTIFY_STATUS_INVALID_REQUEST: u32 = 6;
pub const NOTIFY_STATUS_NOT_AUTHORIZED: u32 = 7;
pub const NOTIFY_STATUS_NO_NID: u32 = 60;
pub const NOTIFY_STATUS_FAILED: u32 = 1_000_000;
pub const NOTIFY_TOKEN_INVALID: i32 = -1;
pub const NAME_ID_NONE: u64 = u64::MAX;

// ---- distnoted (Tirol v0) ----
/// `NSDistributedNotificationCenter`'s per-user daemon. Unverified name.
pub const DN_SERVICE_NAME: &[u8] = b"com.apple.distributed_notifications@Uv3";
/// Register an observer. Complex: one port descriptor (MAKE_SEND, where deliveries go);
/// body NDR, observer id u32, behaviour u32, name bytes, object bytes. Routine.
pub const DN_ADD_OBSERVER: i32 = 7100;
/// Body NDR, observer id u32. Routine.
pub const DN_REMOVE_OBSERVER: i32 = 7101;
/// Body NDR, flags u32, name bytes, object bytes, userInfo bytes. Simpleroutine.
pub const DN_POST: i32 = 7102;
/// Body NDR, suspended u32 (0 or 1): the caller's `suspended` property. Routine.
pub const DN_SET_SUSPENDED: i32 = 7103;
/// Server to observer: NDR, observer id u32, name bytes, object bytes, userInfo bytes.
pub const DN_DELIVER: i32 = 7150;
/// `NSNotificationSuspensionBehavior` (public Foundation enum values).
pub const DN_DROP: u32 = 1;
pub const DN_COALESCE: u32 = 2;
pub const DN_HOLD: u32 = 3;
pub const DN_DELIVER_IMMEDIATELY: u32 = 4;
/// `NSNotificationDeliverImmediately` post option.
pub const DN_POST_IMMEDIATE: u32 = 1;
pub const DN_OK: u32 = 0;
pub const DN_BAD_REQUEST: u32 = 1;
pub const DN_EXISTS: u32 = 2;
pub const DN_NOT_FOUND: u32 = 3;
pub const DN_LIMIT: u32 = 4;

// ---- pboard (Tirol v0) ----
pub const PB_SERVICE_NAME: &[u8] = b"com.apple.pasteboard.1";
/// Take ownership and empty the pasteboard. Complex with zero or one port descriptor
/// (MAKE_SEND: the owner's promise port); body NDR, pasteboard name bytes. Routine:
/// reply change count u64.
pub const PB_CLEAR: i32 = 7200;
/// Add data for a type. Body NDR, change count u64, flags u32, pasteboard name bytes,
/// type bytes, data bytes (at most `PB_CHUNK`).
/// Routine. `PB_PROMISE` declares the type without data; otherwise the data is
/// appended (eager write, possibly in several chunks). Every pboard reply starts
/// with a status u32 and then the change count u64.
pub const PB_ADD: i32 = 7201;
/// The owner's answer to `PB_PROVIDE`: body as `PB_ADD`, `PB_LAST` on the final chunk.
pub const PB_FULFILL: i32 = 7202;
/// Body NDR, pasteboard name bytes. Reply change count u64, count u32, types as NUL
/// separated bytes.
pub const PB_TYPES: i32 = 7203;
/// Body NDR, offset u32, pasteboard name bytes, type bytes. Reply change count u64,
/// total u32, data bytes from `offset` (at most `PB_CHUNK`).
pub const PB_READ: i32 = 7204;
/// Body NDR, pasteboard name bytes. Reply change count u64.
pub const PB_CHANGE_COUNT: i32 = 7205;
/// Server to owner's promise port: NDR, change count u64, pasteboard name, type.
pub const PB_PROVIDE: i32 = 7250;
pub const PB_PROMISE: u32 = 1;
pub const PB_LAST: u32 = 2;
/// Largest data chunk in one message (F04 carries 256 inline bytes).
pub const PB_CHUNK: usize = 128;
pub const PB_OK: u32 = 0;
/// The type is not on the pasteboard, or was promised by an owner that quit: nil.
pub const PB_NO_TYPE: u32 = 1;
pub const PB_NOT_OWNER: u32 = 2;
pub const PB_STALE: u32 = 3;
pub const PB_TOO_BIG: u32 = 4;
pub const PB_BAD_REQUEST: u32 = 5;
pub const PB_LIMIT: u32 = 6;

/// Largest message a server builds or accepts: F04's send limit (24-byte header,
/// 4-byte count, four 12-byte descriptors, 256 inline bytes).
pub const MAX_SEND: usize = 332;
/// Receive buffer: largest message plus the 8-byte trailer.
pub const RCV_BUF: usize = MAX_SEND + 8;
