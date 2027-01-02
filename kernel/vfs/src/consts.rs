//! Darwin interface constants (public `<fcntl.h>`, `<sys/stat.h>`, `<unistd.h>` values) and
//! this VFS's fixed capacities.

pub const O_RDONLY: u32 = 0x0;
pub const O_WRONLY: u32 = 0x1;
pub const O_RDWR: u32 = 0x2;
pub const O_ACCMODE: u32 = 0x3;
pub const O_NONBLOCK: u32 = 0x4;
pub const O_APPEND: u32 = 0x8;
pub const O_SHLOCK: u32 = 0x10;
pub const O_EXLOCK: u32 = 0x20;
pub const O_ASYNC: u32 = 0x40;
pub const O_NOFOLLOW: u32 = 0x100;
pub const O_CREAT: u32 = 0x200;
pub const O_TRUNC: u32 = 0x400;
pub const O_EXCL: u32 = 0x800;
pub const O_EVTONLY: u32 = 0x8000;
pub const O_NOCTTY: u32 = 0x20000;
pub const O_DIRECTORY: u32 = 0x100000;
pub const O_SYMLINK: u32 = 0x200000;
pub const O_CLOEXEC: u32 = 0x1000000;
pub const O_NOFOLLOW_ANY: u32 = 0x20000000;

/// Flags `open` accepts and models. Anything else is `Unsupported("open_flags")`.
pub const OPEN_MODELED: u32 = O_ACCMODE
    | O_NONBLOCK
    | O_APPEND
    | O_NOFOLLOW
    | O_CREAT
    | O_TRUNC
    | O_EXCL
    | O_NOCTTY
    | O_DIRECTORY
    | O_SYMLINK
    | O_CLOEXEC;
/// Status flags kept on the open file description (F_GETFL / F_SETFL).
pub const STATUS_FLAGS: u32 = O_NONBLOCK | O_APPEND;

pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;

pub const AT_FDCWD: i32 = -2;
pub const AT_SYMLINK_NOFOLLOW: u32 = 0x20;
pub const AT_SYMLINK_FOLLOW: u32 = 0x40;
pub const AT_REMOVEDIR: u32 = 0x80;

pub const F_DUPFD: i32 = 0;
pub const F_GETFD: i32 = 1;
pub const F_SETFD: i32 = 2;
pub const F_GETFL: i32 = 3;
pub const F_SETFL: i32 = 4;
pub const F_GETPATH: i32 = 50;
pub const F_DUPFD_CLOEXEC: i32 = 67;
pub const FD_CLOEXEC: u32 = 1;

pub const S_IFMT: u16 = 0o170000;
pub const S_IFIFO: u16 = 0o010000;
pub const S_IFDIR: u16 = 0o040000;
pub const S_IFREG: u16 = 0o100000;
pub const S_IFLNK: u16 = 0o120000;

/// Longest path component in bytes.
pub const NAME_MAX: usize = 255;
/// Path buffer size including the NUL: a path of PATH_MAX bytes or more is ENAMETOOLONG.
pub const PATH_MAX: usize = 1024;
/// Symlink expansions allowed in one lookup; the 33rd gives ELOOP.
pub const MAXSYMLINKS: u32 = 32;

// Capacities of this in-memory filesystem (project choices, reported in README).
pub const MAX_NODES: usize = 96;
pub const MAX_DIRENTS: usize = 128;
pub const BLOCK: usize = 512;
#[cfg(not(feature = "display-pools"))]
pub const MAX_BLOCKS: usize = 512;
/// C05 display-only store for a full 800 x 600 XRGB buffer and metadata.
#[cfg(feature = "display-pools")]
pub const MAX_BLOCKS: usize = 4096;
/// Blocks one file may index: files larger than FILE_BLOCKS * BLOCK bytes give EFBIG.
#[cfg(not(feature = "large-files"))]
pub const FILE_BLOCKS: usize = 64;
/// Display tests can use the entire existing store for one shared buffer.
#[cfg(feature = "large-files")]
pub const FILE_BLOCKS: usize = MAX_BLOCKS;
pub const MAX_FILE: u64 = (FILE_BLOCKS * BLOCK) as u64;
/// System-wide open file descriptions (ENFILE).
pub const MAX_OPEN: usize = 64;
/// Descriptors per process (EMFILE).
pub const FDS: usize = 64;
/// Fixed identity values reported by stat.
pub const DEV: i32 = 0x7469_726f; // "tiro"
pub const BLKSIZE: i32 = 4096;

/// Bounded anonymous pipe storage, in bytes.
pub const PIPE_CAPACITY: usize = 4096;
/// Atomic write bound shared with the F06 process model.
pub const PIPE_BUF: usize = 512;
