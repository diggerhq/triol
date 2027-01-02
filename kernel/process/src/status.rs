//! wait(2) status words (xnu `bsd/sys/wait.h`: `W_EXITCODE(ret, sig) = ret << 8 | sig`,
//! `WTERMSIG = status & 0177`, `WCOREFLAG = 0200`). wait4 copies out `0xffff & p_xstat`.

/// Status of a process that called `exit(code)`: only the low 8 bits of `code` survive.
pub const fn exited(code: i32) -> i32 {
    (code & 0xff) << 8
}

/// Status of a process ended by signal `sig`. The core flag is never set: Tirol writes no
/// core files (the default `RLIMIT_CORE` soft limit on macOS is 0, so none is written there).
pub const fn signaled(sig: i32) -> i32 {
    sig & 0x7f
}

pub const fn wifexited(s: i32) -> bool {
    s & 0x7f == 0
}
pub const fn wexitstatus(s: i32) -> i32 {
    (s >> 8) & 0xff
}
pub const fn wifsignaled(s: i32) -> bool {
    s & 0x7f != 0x7f && s & 0x7f != 0
}
pub const fn wtermsig(s: i32) -> i32 {
    s & 0x7f
}
