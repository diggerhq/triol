//! Signal numbers and default actions (xnu `bsd/sys/signal.h`, `bsd/sys/signalvar.h`
//! `sigprop[]`, revision 9b6e7590). Only default dispositions exist here: catching,
//! masking and Mach exceptions are K03.

pub const NSIG: i32 = 32;
pub const SIGHUP: i32 = 1;
pub const SIGINT: i32 = 2;
pub const SIGQUIT: i32 = 3;
pub const SIGABRT: i32 = 6;
pub const SIGKILL: i32 = 9;
pub const SIGSEGV: i32 = 11;
pub const SIGPIPE: i32 = 13;
pub const SIGTERM: i32 = 15;
pub const SIGURG: i32 = 16;
pub const SIGSTOP: i32 = 17;
pub const SIGCONT: i32 = 19;
pub const SIGCHLD: i32 = 20;
pub const SIGUSR1: i32 = 30;
pub const SIGUSR2: i32 = 31;

/// What the default disposition of a signal does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Default {
    /// SA_KILL (with or without SA_CORE): the process terminates with this signal.
    Kill,
    /// SA_IGNORE: nothing happens.
    Ignore,
    /// SA_STOP: job control, not modeled.
    Stop,
}

/// Default action of signal `s` in 1..NSIG, transcribed from `sigprop[]`.
pub fn default_action(s: i32) -> Default {
    match s {
        // SIGURG, SIGCHLD, SIGIO, SIGWINCH, SIGINFO: SA_IGNORE. SIGCONT is
        // SA_IGNORE|SA_CONT; nothing is ever stopped here, so it only ignores.
        16 | 19 | 20 | 23 | 28 | 29 => Default::Ignore,
        // SIGSTOP, SIGTSTP, SIGTTIN, SIGTTOU: SA_STOP.
        17 | 18 | 21 | 22 => Default::Stop,
        _ => Default::Kill,
    }
}
