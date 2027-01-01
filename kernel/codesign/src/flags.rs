//! Code-signing status flags (`csflags`) and csops operation numbers: public interface
//! facts (see README "Sources"). Names follow the Darwin interface so probes line up.

pub const CS_VALID: u32 = 0x0000_0001;
pub const CS_ADHOC: u32 = 0x0000_0002;
pub const CS_GET_TASK_ALLOW: u32 = 0x0000_0004;
pub const CS_INSTALLER: u32 = 0x0000_0008;
pub const CS_FORCED_LV: u32 = 0x0000_0010;
pub const CS_INVALID_ALLOWED: u32 = 0x0000_0020;
pub const CS_HARD: u32 = 0x0000_0100;
pub const CS_KILL: u32 = 0x0000_0200;
pub const CS_CHECK_EXPIRATION: u32 = 0x0000_0400;
pub const CS_RESTRICT: u32 = 0x0000_0800;
pub const CS_ENFORCEMENT: u32 = 0x0000_1000;
pub const CS_REQUIRE_LV: u32 = 0x0000_2000;
pub const CS_ENTITLEMENTS_VALIDATED: u32 = 0x0000_4000;
pub const CS_NVRAM_UNRESTRICTED: u32 = 0x0000_8000;
pub const CS_RUNTIME: u32 = 0x0001_0000;
pub const CS_LINKER_SIGNED: u32 = 0x0002_0000;
pub const CS_EXEC_SET_HARD: u32 = 0x0010_0000;
pub const CS_EXEC_SET_KILL: u32 = 0x0020_0000;
pub const CS_EXEC_SET_ENFORCEMENT: u32 = 0x0040_0000;
pub const CS_EXEC_INHERIT_SIP: u32 = 0x0080_0000;
pub const CS_KILLED: u32 = 0x0100_0000;
pub const CS_NO_UNTRUSTED_HELPERS: u32 = 0x0200_0000;
pub const CS_PLATFORM_BINARY: u32 = 0x0400_0000;
pub const CS_PLATFORM_PATH: u32 = 0x0800_0000;
pub const CS_DEBUGGED: u32 = 0x1000_0000;
pub const CS_SIGNED: u32 = 0x2000_0000;
pub const CS_DEV_CODE: u32 = 0x4000_0000;

/// CodeDirectory flags honoured from a Mach-O main binary. `CS_ADHOC` is not among them:
/// macOS 27.2.1 reports no `CS_ADHOC` in `csops` STATUS for `codesign -s -` binaries
/// (Mac capture, README); ad-hoc-ness stays readable from the signature.
pub const CS_ALLOWED_MACHO: u32 = CS_HARD
    | CS_KILL
    | CS_CHECK_EXPIRATION
    | CS_RESTRICT
    | CS_ENFORCEMENT
    | CS_REQUIRE_LV
    | CS_RUNTIME
    | CS_LINKER_SIGNED;

/// Added at exec to every signed main binary (macOS 27.2.1 capture: linker-signed,
/// ad-hoc and hardened-runtime binaries all report these).
pub const CS_EXEC_DEFAULT: u32 = CS_VALID | CS_SIGNED | CS_KILL | CS_NO_UNTRUSTED_HELPERS;

/// Added at exec when the CodeDirectory asks for the hardened runtime (same capture).
pub const CS_RUNTIME_IMPLIES: u32 = CS_HARD | CS_ENFORCEMENT | CS_FORCED_LV;

/// Flags a process may add to itself with `CS_OPS_SET_STATUS`.
pub const CS_SET_STATUS_ALLOWED: u32 =
    CS_HARD | CS_KILL | CS_RESTRICT | CS_ENFORCEMENT | CS_REQUIRE_LV;

pub const CS_OPS_STATUS: u32 = 0;
pub const CS_OPS_MARKINVALID: u32 = 1;
pub const CS_OPS_MARKHARD: u32 = 2;
pub const CS_OPS_MARKKILL: u32 = 3;
pub const CS_OPS_PIDPATH: u32 = 4;
pub const CS_OPS_CDHASH: u32 = 5;
pub const CS_OPS_PIDOFFSET: u32 = 6;
pub const CS_OPS_ENTITLEMENTS_BLOB: u32 = 7;
pub const CS_OPS_MARKRESTRICT: u32 = 8;
pub const CS_OPS_SET_STATUS: u32 = 9;
pub const CS_OPS_BLOB: u32 = 10;
pub const CS_OPS_IDENTITY: u32 = 11;
pub const CS_OPS_CLEARINSTALLER: u32 = 12;
pub const CS_OPS_CLEARPLATFORM: u32 = 13;
pub const CS_OPS_TEAMID: u32 = 14;
pub const CS_OPS_CLEAR_LV: u32 = 15;
pub const CS_OPS_DER_ENTITLEMENTS_BLOB: u32 = 16;
pub const CS_OPS_VALIDATION_CATEGORY: u32 = 17;

/// Execution-segment flags in a CodeDirectory (0x20400+).
pub const CS_EXECSEG_MAIN_BINARY: u64 = 0x1;
