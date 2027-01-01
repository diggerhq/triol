//! `posix_spawnattr_t` as the kernel receives it, and the flag check.
//!
//! Flag values are interface facts from xnu `bsd/sys/spawn.h` (xnu-12377.1.9, APSL-2.0;
//! see PROVENANCE.json). The flags word is a C `short`: 16 bits.

use crate::errno::{Errno, Error, Result};

pub const POSIX_SPAWN_RESETIDS: u16 = 0x0001;
pub const POSIX_SPAWN_SETPGROUP: u16 = 0x0002;
pub const POSIX_SPAWN_SETSIGDEF: u16 = 0x0004;
pub const POSIX_SPAWN_SETSIGMASK: u16 = 0x0008;
pub const POSIX_SPAWN_SETEXEC: u16 = 0x0040;
pub const POSIX_SPAWN_START_SUSPENDED: u16 = 0x0080;
pub const _POSIX_SPAWN_DISABLE_ASLR: u16 = 0x0100;
pub const _POSIX_SPAWN_NANO_ALLOCATOR: u16 = 0x0200;
pub const POSIX_SPAWN_SETSID: u16 = 0x0400;
pub const _POSIX_SPAWN_RESLIDE: u16 = 0x0800;
pub const _POSIX_SPAWN_ALLOW_DATA_EXEC: u16 = 0x2000;
pub const POSIX_SPAWN_CLOEXEC_DEFAULT: u16 = 0x4000;
pub const _POSIX_SPAWN_HIGH_BITS_ASLR: u16 = 0x8000;

/// Flags this crate carries out.
pub const IMPLEMENTED: u16 = POSIX_SPAWN_RESETIDS
    | POSIX_SPAWN_SETPGROUP
    | POSIX_SPAWN_SETSIGDEF
    | POSIX_SPAWN_SETSIGMASK
    | POSIX_SPAWN_SETEXEC
    | POSIX_SPAWN_SETSID
    | POSIX_SPAWN_CLOEXEC_DEFAULT;

/// Darwin flags with a meaning this crate does not model: `Unsupported`, never ignored.
pub const KNOWN_UNIMPLEMENTED: [(u16, &str); 6] = [
    (POSIX_SPAWN_START_SUSPENDED, "spawn_start_suspended"),
    (_POSIX_SPAWN_DISABLE_ASLR, "spawn_disable_aslr"),
    (_POSIX_SPAWN_NANO_ALLOCATOR, "spawn_nano_allocator"),
    (_POSIX_SPAWN_RESLIDE, "spawn_reslide"),
    (_POSIX_SPAWN_ALLOW_DATA_EXEC, "spawn_allow_data_exec"),
    (_POSIX_SPAWN_HIGH_BITS_ASLR, "spawn_high_bits_aslr"),
];

/// Bits with no Darwin meaning on a release kernel: 0x0010 and 0x0020 (`SETSCHEDPARAM`,
/// `SETSCHEDULER`, `#if 0` in spawn.h) and 0x1000 (`_POSIX_SPAWN_FORCE_4K_PAGES`, DEBUG or
/// DEVELOPMENT kernels only). xnu ignores them; this crate fails the spawn with EINVAL
/// (project rule, K11 brief). See README "Divergences".
pub const UNDEFINED: u16 = 0x0010 | 0x0020 | 0x1000;

/// Signals that cannot be masked (`sigcantmask`: SIGKILL 9, SIGSTOP 17).
pub const SIGCANTMASK: u32 = (1 << (9 - 1)) | (1 << (17 - 1));

/// The parts of `struct _posix_spawnattr` the kernel acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attr {
    pub flags: u16,
    /// `psa_pgroup`, used with `SETPGROUP`.
    pub pgroup: i32,
    /// `psa_sigdefault`, used with `SETSIGDEF`: bit `sig - 1`.
    pub sigdefault: u32,
    /// `psa_sigmask`, used with `SETSIGMASK`.
    pub sigmask: u32,
}

impl Attr {
    pub const NONE: Attr = Attr {
        flags: 0,
        pgroup: 0,
        sigdefault: 0,
        sigmask: 0,
    };

    pub fn flags(flags: u16) -> Attr {
        Attr {
            flags,
            ..Attr::NONE
        }
    }

    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }

    /// Accepts the attribute or says why not, before anything is changed.
    ///
    /// - an undefined bit is EINVAL;
    /// - a Darwin flag this crate does not model is `Unsupported`;
    /// - `SETSIGMASK` with a mask that still blocks something after `sigcantmask` is
    ///   removed is `Unsupported("spawn_sigmask")`: masks are K03's. An empty mask is the
    ///   state every process here already has, so it is carried out exactly.
    /// - `SETSIGDEF` is carried out exactly: with no handlers or ignored signals yet
    ///   (K03), every disposition is already the default.
    pub fn check(&self) -> Result<()> {
        if self.flags & UNDEFINED != 0 {
            return Err(Errno::EINVAL.into());
        }
        for (bit, what) in KNOWN_UNIMPLEMENTED {
            if self.flags & bit != 0 {
                return Err(Error::Unsupported(what));
            }
        }
        debug_assert_eq!(self.flags & !IMPLEMENTED, 0);
        if self.has(POSIX_SPAWN_SETSIGMASK) && self.sigmask & !SIGCANTMASK != 0 {
            return Err(Error::Unsupported("spawn_sigmask"));
        }
        Ok(())
    }
}
