//! The implemented ServiceManagement surface and the trap for everything else.

use alloc::string::String;

/// Symbols this crate implements. Objective-C members are named `SMAppService.<selector>`.
pub const IMPLEMENTED: &[&str] = &[
    "SMAppService.mainAppService",
    "SMAppService.loginItemServiceWithIdentifier:",
    "SMAppService.agentServiceWithPlistName:",
    "SMAppService.daemonServiceWithPlistName:",
    "SMAppService.registerAndReturnError:",
    "SMAppService.unregisterAndReturnError:",
    "SMAppService.status",
    "SMLoginItemSetEnabled",
];

/// Known ServiceManagement symbols outside the implemented set (not exhaustive; any name
/// missing from [`IMPLEMENTED`] traps the same way).
pub const UNSUPPORTED_KNOWN: &[&str] = &[
    "SMJobBless",
    "SMJobSubmit",
    "SMJobRemove",
    "SMJobCopyDictionary",
    "SMCopyAllJobDictionaries",
    "SMAppService.statusForLegacyURL:",
    "SMAppService.openSystemSettingsLoginItems",
    "SMAppService.unregisterWithCompletionHandler:",
];

pub fn is_implemented(symbol: &str) -> bool {
    IMPLEMENTED.contains(&symbol)
}

/// The `what` field for an unsupported symbol: `sm_` followed by the symbol lower-cased,
/// every byte outside `[0-9a-z]` replaced by `_`, runs of `_` collapsed and trailing `_`
/// dropped, truncated to the contract's 32 bytes.
pub fn trap_name(symbol: &str) -> String {
    let mut out = String::from("sm_");
    for c in symbol.bytes() {
        let c = c.to_ascii_lowercase();
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
            c as char
        } else {
            '_'
        };
        if c == '_' && out.ends_with('_') {
            continue;
        }
        out.push(c);
    }
    out.truncate(32);
    while out.len() > 3 && out.ends_with('_') {
        out.pop();
    }
    out
}

/// The serial record for an unsupported symbol (A08 v0 addendum).
pub fn trap_line(launch: u32, symbol: &str) -> String {
    alloc::format!("T0 UNSUPPORTED {} {}", launch, trap_name(symbol))
}
