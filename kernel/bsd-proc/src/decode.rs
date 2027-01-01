//! ESR_EL1 + B02 trap frame -> the process call it names, or `None` when the number is
//! not this router's. Pure; nothing here touches a process.
//!
//! Numbers and argument layouts are interface facts of xnu `bsd/kern/syscalls.master`
//! (restated, not copied). Like B02, x16 is matched whole: 0x1_0007 is not wait4.
use tirol_bsd::decode::{EC_SVC64, SVC_IMM};
use tirol_bsd::TrapFrame;

/// BSD numbers this router owns.
pub mod nr {
    pub const EXIT: u64 = 1;
    pub const READ: u64 = 3;
    pub const WRITE: u64 = 4;
    pub const CLOSE: u64 = 6;
    pub const WAIT4: u64 = 7;
    pub const GETPID: u64 = 20;
    pub const KILL: u64 = 37;
    pub const GETPPID: u64 = 39;
    pub const PIPE: u64 = 42;
    pub const EXECVE: u64 = 59;
    pub const SETPGID: u64 = 82;
    pub const SETSID: u64 = 147;
    pub const POSIX_SPAWN: u64 = 244;
    pub const PROC_INFO: u64 = 336;
    /// Every number above, for tests and the vectors.
    pub const OWNED: [u64; 14] = [
        EXIT,
        READ,
        WRITE,
        CLOSE,
        WAIT4,
        GETPID,
        KILL,
        GETPPID,
        PIPE,
        EXECVE,
        SETPGID,
        SETSID,
        POSIX_SPAWN,
        PROC_INFO,
    ];
}

/// One decoded call. `int` arguments are the low 32 bits of their register (xnu's
/// argument structs); pointers and sizes are whole registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// `void exit(int rval)`
    Exit {
        rval: i32,
    },
    /// `read(int fd, user_addr_t cbuf, user_size_t nbyte)`
    Read {
        fd: i32,
        buf: u64,
        len: u64,
    },
    /// `write(int fd, user_addr_t cbuf, user_size_t nbyte)`
    Write {
        fd: i32,
        buf: u64,
        len: u64,
    },
    /// `close(int fd)`
    Close {
        fd: i32,
    },
    /// `wait4(int pid, user_addr_t status, int options, user_addr_t rusage)`
    Wait4 {
        pid: i32,
        status: u64,
        options: i32,
        rusage: u64,
    },
    Getpid,
    Getppid,
    /// `kill(int pid, int signum, int posix)`
    Kill {
        pid: i32,
        sig: i32,
    },
    /// `pipe(void)`: read end in x0, write end in x1.
    Pipe,
    /// `execve(char *fname, char **argp, char **envp)`
    Execve {
        path: u64,
        argv: u64,
        envp: u64,
    },
    /// `setpgid(int pid, int pgid)`
    Setpgid {
        pid: i32,
        pgid: i32,
    },
    Setsid,
    /// `posix_spawn(pid_t *pid, const char *path, const struct _posix_spawn_args_desc
    /// *adesc, char **argv, char **envp)`
    PosixSpawn {
        pid: u64,
        path: u64,
        adesc: u64,
        argv: u64,
        envp: u64,
    },
    /// `proc_info(int32_t callnum, int32_t pid, uint32_t flavor, uint64_t arg,
    /// user_addr_t buffer, int32_t buffersize)`
    ProcInfo {
        callnum: i32,
        pid: i32,
        flavor: u32,
        arg: u64,
        buf: u64,
        size: i32,
    },
}

fn int(f: &TrapFrame, n: usize) -> i32 {
    f.x(n) as u32 as i32
}

/// The call for this exception, or `None` when it is not an `svc #0x80` with an owned
/// number in x16 (the B02 chain then handles it).
pub fn decode(esr: u64, f: &TrapFrame) -> Option<Call> {
    let ec = ((esr >> 26) & 0x3f) as u8;
    if ec != EC_SVC64 || (esr & 0xffff) as u16 != SVC_IMM {
        return None;
    }
    Some(match f.x(16) {
        nr::EXIT => Call::Exit { rval: int(f, 0) },
        nr::READ => Call::Read {
            fd: int(f, 0),
            buf: f.x(1),
            len: f.x(2),
        },
        nr::WRITE => Call::Write {
            fd: int(f, 0),
            buf: f.x(1),
            len: f.x(2),
        },
        nr::CLOSE => Call::Close { fd: int(f, 0) },
        nr::WAIT4 => Call::Wait4 {
            pid: int(f, 0),
            status: f.x(1),
            options: int(f, 2),
            rusage: f.x(3),
        },
        nr::GETPID => Call::Getpid,
        nr::GETPPID => Call::Getppid,
        nr::KILL => Call::Kill {
            pid: int(f, 0),
            sig: int(f, 1),
        },
        nr::PIPE => Call::Pipe,
        nr::EXECVE => Call::Execve {
            path: f.x(0),
            argv: f.x(1),
            envp: f.x(2),
        },
        nr::SETPGID => Call::Setpgid {
            pid: int(f, 0),
            pgid: int(f, 1),
        },
        nr::SETSID => Call::Setsid,
        nr::POSIX_SPAWN => Call::PosixSpawn {
            pid: f.x(0),
            path: f.x(1),
            adesc: f.x(2),
            argv: f.x(3),
            envp: f.x(4),
        },
        nr::PROC_INFO => Call::ProcInfo {
            callnum: int(f, 0),
            pid: int(f, 1),
            flavor: f.x(2) as u32,
            arg: f.x(3),
            buf: f.x(4),
            size: int(f, 5),
        },
        _ => return None,
    })
}
