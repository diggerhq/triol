//! Entry points of the public libxpc API that Tirol does not implement yet. Each is
//! reported as `T0 UNSUPPORTED <what>` (A08 v0 addendum: `[0-9a-z_]{1,32}`), never
//! stubbed as success. The list is checked by `tests/api.rs`.
pub const ENTRY_POINTS: &[&str] = &[
    "xpc_shmem_create",
    "xpc_shmem_map",
    "xpc_data_create_with_dispatch",
    "xpc_connection_set_target_queue",
    "xpc_connection_set_finalizer_f",
    "xpc_connection_get_audit_token",
    "xpc_connection_get_euid",
    "xpc_connection_get_pid",
    "xpc_connection_set_peer_req",
    "xpc_connection_copy_entitlement",
    "xpc_activity_register",
    "xpc_set_event_stream_handler",
    "xpc_transaction_begin",
    "xpc_pipe_create",
    "xpc_pipe_routine",
    "xpc_file_transfer_create",
    "xpc_mach_recv_create",
    "xpc_track_activity",
];

/// Gaps found at run time rather than by entry point.
pub const RUNTIME: &[&str] = &[
    "xpc_data_ool",
    "xpc_ool_ports",
    "xpc_pointer",
    "xpc_shmem",
    "xpc_error_object",
    "xpc_connection_object",
    "xpc_mach_recv",
    "xpc_serial_type",
    "xpc_no_ports",
    "xpc_send_failed",
    "xpc_reply_timeout",
    "xpc_nul_in_key",
    "xpc_fileport",
];

/// The T0 UNSUPPORTED name rule.
pub fn valid_name(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'_')
}
