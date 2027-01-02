//! Public interface values of copyfile.h and removefile.h (Apple's APSL-2.0 open-source headers,
//! read as interface facts; nothing is copied from their code).

// ----- copyfile_flags_t

pub const COPYFILE_ACL: u32 = 1 << 0;
pub const COPYFILE_STAT: u32 = 1 << 1;
pub const COPYFILE_XATTR: u32 = 1 << 2;
pub const COPYFILE_DATA: u32 = 1 << 3;
pub const COPYFILE_SECURITY: u32 = COPYFILE_STAT | COPYFILE_ACL;
pub const COPYFILE_METADATA: u32 = COPYFILE_SECURITY | COPYFILE_XATTR;
pub const COPYFILE_ALL: u32 = COPYFILE_METADATA | COPYFILE_DATA;

pub const COPYFILE_NOCACHE: u32 = 1 << 14;
pub const COPYFILE_RECURSIVE: u32 = 1 << 15;
pub const COPYFILE_CHECK: u32 = 1 << 16;
pub const COPYFILE_EXCL: u32 = 1 << 17;
pub const COPYFILE_NOFOLLOW_SRC: u32 = 1 << 18;
pub const COPYFILE_NOFOLLOW_DST: u32 = 1 << 19;
pub const COPYFILE_MOVE: u32 = 1 << 20;
pub const COPYFILE_UNLINK: u32 = 1 << 21;
pub const COPYFILE_NOFOLLOW: u32 = COPYFILE_NOFOLLOW_SRC | COPYFILE_NOFOLLOW_DST;
pub const COPYFILE_PACK: u32 = 1 << 22;
pub const COPYFILE_UNPACK: u32 = 1 << 23;
pub const COPYFILE_CLONE: u32 = 1 << 24;
pub const COPYFILE_CLONE_FORCE: u32 = 1 << 25;
pub const COPYFILE_RUN_IN_PLACE: u32 = 1 << 26;
pub const COPYFILE_DATA_SPARSE: u32 = 1 << 27;
pub const COPYFILE_PRESERVE_DST_TRACKED: u32 = 1 << 28;
pub const COPYFILE_VERBOSE: u32 = 1 << 30;

// ----- copyfile_state_get / set keys

pub const COPYFILE_STATE_SRC_FD: u32 = 1;
pub const COPYFILE_STATE_SRC_FILENAME: u32 = 2;
pub const COPYFILE_STATE_DST_FD: u32 = 3;
pub const COPYFILE_STATE_DST_FILENAME: u32 = 4;
pub const COPYFILE_STATE_QUARANTINE: u32 = 5;
pub const COPYFILE_STATE_STATUS_CB: u32 = 6;
pub const COPYFILE_STATE_STATUS_CTX: u32 = 7;
pub const COPYFILE_STATE_COPIED: u32 = 8;
pub const COPYFILE_STATE_XATTRNAME: u32 = 9;
pub const COPYFILE_STATE_WAS_CLONED: u32 = 10;

// ----- status callback: what, stage, return

pub const COPYFILE_RECURSE_FILE: i32 = 1;
pub const COPYFILE_RECURSE_DIR: i32 = 2;
pub const COPYFILE_RECURSE_DIR_CLEANUP: i32 = 3;
pub const COPYFILE_COPY_DATA: i32 = 4;
pub const COPYFILE_COPY_XATTR: i32 = 5;
pub const COPYFILE_RECURSE_ERROR: i32 = 6;

pub const COPYFILE_START: i32 = 1;
pub const COPYFILE_FINISH: i32 = 2;
pub const COPYFILE_ERR: i32 = 3;
pub const COPYFILE_PROGRESS: i32 = 4;

pub const COPYFILE_CONTINUE: i32 = 0;
pub const COPYFILE_SKIP: i32 = 1;
pub const COPYFILE_QUIT: i32 = 2;

// ----- removefile_flags_t

pub const REMOVEFILE_RECURSIVE: u32 = 1 << 0;
pub const REMOVEFILE_KEEP_PARENT: u32 = 1 << 1;
pub const REMOVEFILE_SECURE_7_PASS: u32 = 1 << 2;
pub const REMOVEFILE_SECURE_35_PASS: u32 = 1 << 3;
pub const REMOVEFILE_SECURE_1_PASS: u32 = 1 << 4;
pub const REMOVEFILE_SECURE_3_PASS: u32 = 1 << 5;
pub const REMOVEFILE_SECURE_1_PASS_ZERO: u32 = 1 << 6;
pub const REMOVEFILE_CROSS_MOUNT: u32 = 1 << 7;
pub const REMOVEFILE_ALLOW_LONG_PATHS: u32 = 1 << 8;
pub const REMOVEFILE_CLEAR_PURGEABLE: u32 = 1 << 9;
pub const REMOVEFILE_SYSTEM_DISCARDED: u32 = 1 << 10;
pub const REMOVEFILE_RECURSIVE_SLIM: u32 = 1 << 11;
pub const REMOVEFILE_SECURE: u32 = REMOVEFILE_SECURE_7_PASS
    | REMOVEFILE_SECURE_35_PASS
    | REMOVEFILE_SECURE_1_PASS
    | REMOVEFILE_SECURE_3_PASS
    | REMOVEFILE_SECURE_1_PASS_ZERO;

pub const REMOVEFILE_PROCEED: i32 = 0;
pub const REMOVEFILE_SKIP: i32 = 1;
pub const REMOVEFILE_STOP: i32 = 2;

// ----- xattr names with special handling

pub const XATTR_FINDERINFO_NAME: &[u8] = b"com.apple.FinderInfo";
pub const XATTR_RESOURCEFORK_NAME: &[u8] = b"com.apple.ResourceFork";
pub const XATTR_QUARANTINE_NAME: &[u8] = b"com.apple.quarantine";
/// The name an ACL travels under inside an AppleDouble file.
pub const XATTR_SECURITY_NAME: &[u8] = b"com.apple.acl.text";
pub const XATTR_MAXNAMELEN: usize = 127;
