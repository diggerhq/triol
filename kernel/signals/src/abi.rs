//! Darwin numbers used by K03. Syscall numbers, trap numbers and MIG ids are checked
//! against `runtime/libsystem_kernel/facts/xnu-l04.json` (L04, xnu-12377.121.6) by
//! `tests/facts.rs`. Signal, flag, errno and exception values are public header facts
//! (`sys/signal.h`, `sys/errno.h`, `mach/exception_types.h`, `mach/kern_return.h`).

// ---- BSD syscalls (x16 > 0)
pub const SYS_EXIT: u64 = 1;
pub const SYS_WRITE: u64 = 4;
pub const SYS_GETPID: u64 = 20;
pub const SYS_KILL: u64 = 37;
pub const SYS_SIGACTION: u64 = 46;
pub const SYS_SIGPROCMASK: u64 = 48;
pub const SYS_SIGPENDING: u64 = 52;
pub const SYS_SIGALTSTACK: u64 = 53;
pub const SYS_MPROTECT: u64 = 74;
pub const SYS_SETITIMER: u64 = 83;
pub const SYS_SIGSUSPEND: u64 = 111;
pub const SYS_SIGRETURN: u64 = 184;
pub const SYS_PTHREAD_KILL: u64 = 328;
pub const SYS_PTHREAD_SIGMASK: u64 = 329;

// ---- Mach traps (x16 = -n)
pub const TRAP_THREAD_SELF: i64 = -27;
pub const TRAP_TASK_SELF: i64 = -28;
pub const TRAP_HOST_SELF: i64 = -29;

// ---- signals
pub const NSIG: u32 = 32;
pub const SIGHUP: u32 = 1;
pub const SIGINT: u32 = 2;
pub const SIGQUIT: u32 = 3;
pub const SIGILL: u32 = 4;
pub const SIGTRAP: u32 = 5;
pub const SIGABRT: u32 = 6;
pub const SIGEMT: u32 = 7;
pub const SIGFPE: u32 = 8;
pub const SIGKILL: u32 = 9;
pub const SIGBUS: u32 = 10;
pub const SIGSEGV: u32 = 11;
pub const SIGSYS: u32 = 12;
pub const SIGPIPE: u32 = 13;
pub const SIGALRM: u32 = 14;
pub const SIGTERM: u32 = 15;
pub const SIGURG: u32 = 16;
pub const SIGSTOP: u32 = 17;
pub const SIGTSTP: u32 = 18;
pub const SIGCONT: u32 = 19;
pub const SIGCHLD: u32 = 20;
pub const SIGTTIN: u32 = 21;
pub const SIGTTOU: u32 = 22;
pub const SIGIO: u32 = 23;
pub const SIGXCPU: u32 = 24;
pub const SIGXFSZ: u32 = 25;
pub const SIGVTALRM: u32 = 26;
pub const SIGPROF: u32 = 27;
pub const SIGWINCH: u32 = 28;
pub const SIGINFO: u32 = 29;
pub const SIGUSR1: u32 = 30;
pub const SIGUSR2: u32 = 31;

pub const SIG_DFL: u64 = 0;
pub const SIG_IGN: u64 = 1;

pub const SA_ONSTACK: u32 = 0x1;
pub const SA_RESTART: u32 = 0x2;
pub const SA_RESETHAND: u32 = 0x4;
pub const SA_NOCLDSTOP: u32 = 0x8;
pub const SA_NODEFER: u32 = 0x10;
pub const SA_NOCLDWAIT: u32 = 0x20;
pub const SA_SIGINFO: u32 = 0x40;
/// Flags sigaction keeps (xnu `setsigvec` reconstructs exactly these on read back).
pub const SA_KEPT: u32 =
    SA_ONSTACK | SA_RESTART | SA_RESETHAND | SA_NOCLDSTOP | SA_NODEFER | SA_NOCLDWAIT | SA_SIGINFO;

pub const SIG_BLOCK: u64 = 1;
pub const SIG_UNBLOCK: u64 = 2;
pub const SIG_SETMASK: u64 = 3;

pub const SS_ONSTACK: u32 = 0x1;
pub const SS_DISABLE: u32 = 0x4;
pub const MINSIGSTKSZ: u64 = 32768;

/// `infostyle` values passed to the trampoline and back to sigreturn.
pub const UC_TRAD: u32 = 1;
pub const UC_FLAVOR: u32 = 30;
pub const UC_SET_ALT_STACK: u32 = 0x4000_0000;
pub const UC_RESET_ALT_STACK: u32 = 0x8000_0000;

pub const SEGV_MAPERR: i32 = 1;
pub const SEGV_ACCERR: i32 = 2;
pub const BUS_ADRERR: i32 = 2;
pub const ILL_ILLOPC: i32 = 1;
pub const TRAP_BRKPT: i32 = 1;

pub const ITIMER_REAL: u64 = 0;

// ---- errno
pub const EPERM: i32 = 1;
pub const ESRCH: i32 = 3;
pub const EINTR: i32 = 4;
pub const ENOMEM: i32 = 12;
pub const EFAULT: i32 = 14;
pub const EINVAL: i32 = 22;

// ---- Mach exceptions
pub const EXC_BAD_ACCESS: u32 = 1;
pub const EXC_BAD_INSTRUCTION: u32 = 2;
pub const EXC_ARITHMETIC: u32 = 3;
pub const EXC_EMULATION: u32 = 4;
pub const EXC_SOFTWARE: u32 = 5;
pub const EXC_BREAKPOINT: u32 = 6;
pub const EXC_SYSCALL: u32 = 7;
pub const EXC_MACH_SYSCALL: u32 = 8;
pub const EXC_RPC_ALERT: u32 = 9;
pub const EXC_CRASH: u32 = 10;
pub const EXC_RESOURCE: u32 = 11;
pub const EXC_GUARD: u32 = 12;
pub const EXC_CORPSE_NOTIFY: u32 = 13;
/// Slots 0..EXC_TYPES_COUNT (slot 0 unused).
pub const EXC_TYPES_COUNT: usize = 14;

pub const fn exc_mask(exc: u32) -> u32 {
    1 << exc
}
/// `EXC_MASK_ALL` (EXC_MASK_MACHINE is 0 on arm).
pub const EXC_MASK_ALL: u32 = exc_mask(EXC_BAD_ACCESS)
    | exc_mask(EXC_BAD_INSTRUCTION)
    | exc_mask(EXC_ARITHMETIC)
    | exc_mask(EXC_EMULATION)
    | exc_mask(EXC_SOFTWARE)
    | exc_mask(EXC_BREAKPOINT)
    | exc_mask(EXC_SYSCALL)
    | exc_mask(EXC_MACH_SYSCALL)
    | exc_mask(EXC_RPC_ALERT)
    | exc_mask(EXC_RESOURCE)
    | exc_mask(EXC_GUARD);
pub const EXC_MASK_VALID: u32 = EXC_MASK_ALL | exc_mask(EXC_CRASH) | exc_mask(EXC_CORPSE_NOTIFY);

pub const EXCEPTION_DEFAULT: u32 = 1;
pub const EXCEPTION_STATE: u32 = 2;
pub const EXCEPTION_STATE_IDENTITY: u32 = 3;
pub const EXCEPTION_IDENTITY_PROTECTED: u32 = 4;
pub const MACH_EXCEPTION_CODES: u32 = 0x8000_0000;
pub const MACH_EXCEPTION_MASK: u32 = 0xe000_0000;

/// arm thread state flavors accepted by `*_set_exception_ports` (ARM_THREAD_STATE=1 ..
/// ARM_PAGEIN_STATE=27); THREAD_STATE_NONE is 5.
pub const THREAD_STATE_NONE: u32 = 5;
pub const ARM_THREAD_STATE64: u32 = 6;
pub const FLAVOR_MAX: u32 = 27;

/// EXC_SOFTWARE codes for BSD-originated software exceptions.
pub const EXC_UNIX_BAD_SYSCALL: i64 = 0x10000;
pub const EXC_UNIX_BAD_PIPE: i64 = 0x10001;
pub const EXC_UNIX_ABORT: i64 = 0x10002;
pub const EXC_SOFT_SIGNAL: i64 = 0x10003;

// ---- kern_return_t
pub const KERN_SUCCESS: u32 = 0;
pub const KERN_INVALID_ADDRESS: u32 = 1;
pub const KERN_PROTECTION_FAILURE: u32 = 2;
pub const KERN_INVALID_ARGUMENT: u32 = 4;
pub const KERN_FAILURE: u32 = 5;
pub const MIG_BAD_ARGUMENTS: u32 = (-304i32) as u32;
pub const MIG_BAD_ID: u32 = (-303i32) as u32;
pub const MIG_TYPE_ERROR: u32 = (-300i32) as u32;

// ---- MIG ids (L04 facts)
pub const MIG_TASK_SET_EXCEPTION_PORTS: u32 = 3413;
pub const MIG_THREAD_SET_EXCEPTION_PORTS: u32 = 3613;
pub const MIG_HOST_SET_EXCEPTION_PORTS: u32 = 414;
/// `exc.defs` subsystem 2401 and `mach_exc.defs` subsystem 2405 (first routine each).
pub const MIG_EXCEPTION_RAISE: u32 = 2401;
pub const MIG_MACH_EXCEPTION_RAISE: u32 = 2405;
pub const MIG_REPLY_DELTA: u32 = 100;

// ---- Mach message constants
pub const MACH_MSGH_BITS_COMPLEX: u32 = 0x8000_0000;
pub const MACH_MSG_TYPE_MOVE_SEND: u8 = 17;
pub const MACH_MSG_TYPE_MOVE_SEND_ONCE: u8 = 18;
pub const MACH_MSG_TYPE_COPY_SEND: u8 = 19;
pub const MACH_MSG_TYPE_MAKE_SEND: u8 = 20;
pub const MACH_MSG_TYPE_MAKE_SEND_ONCE: u8 = 21;
pub const MACH_MSG_PORT_DESCRIPTOR: u8 = 0;
/// NDR_record: int_rep little endian, everything else 0.
pub const NDR: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];

pub const fn sigbit(sig: u32) -> u32 {
    1 << (sig - 1)
}
/// Signals that can never be caught, ignored or blocked (`sigcantmask`).
pub const CANTMASK: u32 = sigbit(SIGKILL) | sigbit(SIGSTOP);
