//! Numbers and byte layouts pinned against the Darwin headers named in
//! PROVENANCE.json (signal.h, _structs.h, exception_types.h). The syscall, trap
//! and MIG numbers are checked against the L04 facts by tools/facts.py.
use tirol_signals::abi::*;
use tirol_signals::exc;
use tirol_signals::layout::*;

#[test]
fn signal_numbers() {
    let want = [
        (SIGHUP, 1),
        (SIGINT, 2),
        (SIGQUIT, 3),
        (SIGILL, 4),
        (SIGTRAP, 5),
        (SIGABRT, 6),
        (SIGEMT, 7),
        (SIGFPE, 8),
        (SIGKILL, 9),
        (SIGBUS, 10),
        (SIGSEGV, 11),
        (SIGSYS, 12),
        (SIGPIPE, 13),
        (SIGALRM, 14),
        (SIGTERM, 15),
        (SIGURG, 16),
        (SIGSTOP, 17),
        (SIGTSTP, 18),
        (SIGCONT, 19),
        (SIGCHLD, 20),
        (SIGTTIN, 21),
        (SIGTTOU, 22),
        (SIGIO, 23),
        (SIGXCPU, 24),
        (SIGXFSZ, 25),
        (SIGVTALRM, 26),
        (SIGPROF, 27),
        (SIGWINCH, 28),
        (SIGINFO, 29),
        (SIGUSR1, 30),
        (SIGUSR2, 31),
    ];
    for (got, n) in want {
        assert_eq!(got, n);
    }
    assert_eq!(sigbit(SIGSEGV), 0x400);
    assert_eq!(CANTMASK, 0x1_0100);
}

#[test]
fn flags_and_masks() {
    assert_eq!(
        (SA_ONSTACK, SA_RESTART, SA_RESETHAND, SA_NODEFER, SA_SIGINFO),
        (1, 2, 4, 0x10, 0x40)
    );
    assert_eq!((SS_ONSTACK, SS_DISABLE, MINSIGSTKSZ), (1, 4, 32768));
    assert_eq!((SIG_BLOCK, SIG_UNBLOCK, SIG_SETMASK), (1, 2, 3));
    assert_eq!(EXC_MASK_ALL, 0x1bfe);
    assert_eq!(exc_mask(EXC_CRASH), 0x400);
    assert_eq!(EXC_MASK_VALID, 0x3ffe);
}

#[test]
fn struct_layouts() {
    assert_eq!((SIGINFO_SIZE, SI_ADDR), (104, 24));
    assert_eq!(UCONTEXT_SIZE, 56);
    assert_eq!(
        (
            UC_ONSTACK,
            UC_SIGMASK,
            UC_STACK,
            UC_LINK,
            UC_MCSIZE,
            UC_MCONTEXT
        ),
        (0, 4, 8, 32, 40, 48)
    );
    assert_eq!(MCONTEXT_SIZE, 816);
    assert_eq!((MC_FAR, MC_ESR, MC_EXCEPTION, MC_X0), (0, 8, 12, 16));
    assert_eq!(
        (MC_FP, MC_LR, MC_SP, MC_PC, MC_CPSR, MC_NEON),
        (248, 256, 264, 272, 280, 288)
    );
    assert_eq!(
        (FRAME_SIZE, FRAME_UCONTEXT, FRAME_MCONTEXT),
        (976, 104, 160)
    );
}

#[test]
fn action_encoding() {
    let a = Action {
        handler: 0x1122,
        tramp: 0x3344,
        mask: 0x55,
        flags: 0x41,
    };
    let b = a.encode_nsa();
    assert_eq!(Action::decode(&b), a);
    let o = a.encode_osa();
    assert_eq!(&o[..8], &0x1122u64.to_le_bytes());
    assert_eq!(&o[8..12], &0x55u32.to_le_bytes());
    assert_eq!(&o[12..16], &0x41u32.to_le_bytes());
}

#[test]
fn crash_code_packing() {
    assert_eq!(exc::crash_code(SIGSEGV, EXC_BAD_ACCESS, 1), 0x0b10_0001);
    assert_eq!(
        exc::crash_code(SIGBUS, EXC_BAD_ACCESS, 0x1234_5678),
        0x0a14_5678
    );
}
