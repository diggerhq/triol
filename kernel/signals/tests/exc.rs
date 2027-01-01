//! Exception port tables, triage order, message bytes and the signal mapping.
#![allow(clippy::field_reassign_with_default)]
use tirol_signals::abi::*;
use tirol_signals::crash::{CrashReport, LINE};
use tirol_signals::exc::*;
use tirol_signals::layout::{get32, get64};
use tirol_signals::Regs;

const MCODES: u32 = MACH_EXCEPTION_CODES | EXCEPTION_DEFAULT;

#[test]
fn validate_rejects() {
    assert_eq!(validate(exc_mask(EXC_BAD_ACCESS), MCODES, 0), Ok(()));
    assert_eq!(
        validate(exc_mask(EXC_CRASH), EXCEPTION_DEFAULT, THREAD_STATE_NONE),
        Ok(())
    );
    assert_eq!(
        validate(1, MCODES, 0),
        Err(KERN_INVALID_ARGUMENT),
        "bit 0 is not an exception"
    );
    assert_eq!(validate(1 << 14, MCODES, 0), Err(KERN_INVALID_ARGUMENT));
    assert_eq!(
        validate(exc_mask(EXC_BAD_ACCESS), 0, 0),
        Err(KERN_INVALID_ARGUMENT)
    );
    assert_eq!(
        validate(exc_mask(EXC_BAD_ACCESS), 5, 0),
        Err(KERN_INVALID_ARGUMENT)
    );
    assert_eq!(
        validate(exc_mask(EXC_BAD_ACCESS), 1, 28),
        Err(KERN_INVALID_ARGUMENT)
    );
}

#[test]
fn set_replaces_and_releases() {
    let mut t = ExcPorts::<u32>::default();
    let mut rel = vec![];
    t.set(
        exc_mask(EXC_BAD_ACCESS) | exc_mask(EXC_CRASH),
        Some(7),
        MCODES,
        0,
        |p| rel.push(p),
    )
    .unwrap();
    assert_eq!(
        t.get(EXC_BAD_ACCESS),
        Some(Slot {
            port: 7,
            behavior: MCODES,
            flavor: 0
        })
    );
    assert_eq!(t.get(EXC_BREAKPOINT), None);
    t.set(exc_mask(EXC_BAD_ACCESS), None, MCODES, 0, |p| rel.push(p))
        .unwrap();
    assert_eq!(t.get(EXC_BAD_ACCESS), None);
    assert_eq!(t.get(EXC_CRASH).map(|s| s.port), Some(7));
    assert_eq!(rel, [7]);
    assert_eq!(
        t.set(1, Some(8), MCODES, 0, |_| panic!()),
        Err(KERN_INVALID_ARGUMENT)
    );
    assert_eq!(
        t.get(EXC_CRASH).map(|s| s.port),
        Some(7),
        "failed set changes nothing"
    );
}

#[test]
fn triage_thread_task_host() {
    let mut th = ExcPorts::<u32>::default();
    let mut task = ExcPorts::<u32>::default();
    let mut host = ExcPorts::<u32>::default();
    let m = exc_mask(EXC_BAD_ACCESS);
    th.set(m, Some(1), MCODES, 0, |_| {}).unwrap();
    task.set(m, Some(2), EXCEPTION_DEFAULT, 0, |_| {}).unwrap();
    host.set(m, Some(3), MCODES, 0, |_| {}).unwrap();
    let mut t = Triage::new(EXC_BAD_ACCESS, 1, 0x10);
    let mut seen = vec![];
    while let Step::Raise { level, slot } = t.next([&th, &task, &host]) {
        seen.push((level, slot.port));
    }
    assert_eq!(seen, [(THREAD, 1), (TASK, 2), (HOST, 3)]);
    // Only the task level: thread is skipped.
    let empty = ExcPorts::<u32>::default();
    let mut t = Triage::new(EXC_BAD_ACCESS, 1, 0x10);
    assert!(matches!(
        t.next([&empty, &task, &empty]),
        Step::Raise { level: TASK, .. }
    ));
    assert_eq!(t.next([&empty, &task, &empty]), Step::Unhandled);
    // A state behavior is unsupported, not silently skipped.
    task.set(
        m,
        Some(2),
        EXCEPTION_STATE_IDENTITY,
        ARM_THREAD_STATE64,
        |_| {},
    )
    .unwrap();
    let mut t = Triage::new(EXC_BAD_ACCESS, 1, 0x10);
    assert_eq!(
        t.next([&empty, &task, &empty]),
        Step::Unsupported("exc_behavior_state")
    );
}

#[test]
fn raise_message_bytes() {
    let n = RaiseNames {
        reply: 0x1303,
        local: 0x1103,
        thread: 0x1203,
        task: 0x103,
    };
    let t = Triage::new(EXC_BAD_ACCESS, 1, -8);
    let mut b = [0u8; RAISE64_SIZE];
    assert_eq!(encode_raise(&mut b, MCODES, n, &t), 84);
    assert_eq!(get32(&b, 0), 0x8000_1112);
    assert_eq!(
        &[
            get32(&b, 4),
            get32(&b, 8),
            get32(&b, 12),
            get32(&b, 16),
            get32(&b, 20)
        ],
        &[84, 0x1303, 0x1103, 0, 2405]
    );
    assert_eq!(get32(&b, 24), 2);
    assert_eq!((get32(&b, 28), b[38], b[39]), (0x1203, 17, 0));
    assert_eq!((get32(&b, 40), b[50], b[51]), (0x103, 17, 0));
    assert_eq!(&b[52..60], &NDR);
    assert_eq!((get32(&b, 60), get32(&b, 64)), (EXC_BAD_ACCESS, 2));
    assert_eq!((get64(&b, 68), get64(&b, 76)), (1, (-8i64) as u64));
    assert_eq!(encode_raise(&mut b, EXCEPTION_DEFAULT, n, &t), 76);
    assert_eq!((get32(&b, 4), get32(&b, 20)), (76, 2401));
    assert_eq!((get32(&b, 68), get32(&b, 72)), (1, (-8i32) as u32));
    assert_eq!(&b[76..], &[0; 8]);
}

#[test]
fn reply_roundtrip_and_mismatch() {
    let mut r = [0u8; REPLY_SIZE];
    encode_reply(&mut r, 0x1303, 2405, KERN_FAILURE);
    assert_eq!(get32(&r, 20), 2505);
    assert_eq!(parse_reply(&r, 2405), Some(KERN_FAILURE));
    assert_eq!(parse_reply(&r, 2401), None, "reply to another routine");
    assert_eq!(parse_reply(&r[..32], 2405), None);
    r[3] = 0x80;
    assert_eq!(parse_reply(&r, 2405), None, "complex reply");
}

#[test]
fn set_request_roundtrip_and_errors() {
    let req = SetPorts {
        id: MIG_TASK_SET_EXCEPTION_PORTS,
        target: 0x103,
        reply: 0x1403,
        port: 0x1103,
        disposition: MACH_MSG_TYPE_MAKE_SEND,
        mask: exc_mask(EXC_BAD_ACCESS),
        behavior: MCODES,
        flavor: THREAD_STATE_NONE,
    };
    let mut b = [0u8; SET_PORTS_SIZE];
    encode_set(&mut b, &req);
    assert_eq!(get32(&b, 0), 0x8000_1513);
    assert_eq!(parse_set(&b), Ok(req));
    let mut bad = b;
    bad[20..24].copy_from_slice(&3414u32.to_le_bytes());
    assert_eq!(parse_set(&bad), Err(MIG_BAD_ID));
    let mut bad = b;
    bad[24] = 2;
    assert_eq!(parse_set(&bad), Err(MIG_TYPE_ERROR));
    assert_eq!(parse_set(&b[..59]), Err(MIG_BAD_ARGUMENTS));
}

#[test]
fn exception_to_signal() {
    let f = to_signal(EXC_BAD_ACCESS, KERN_INVALID_ADDRESS.into(), 0x1234);
    assert_eq!((f.sig, f.si_code, f.addr), (SIGSEGV, SEGV_MAPERR, 0x1234));
    let f = to_signal(EXC_BAD_ACCESS, KERN_PROTECTION_FAILURE.into(), 0x5000);
    assert_eq!((f.sig, f.si_code, f.addr), (SIGBUS, BUS_ADRERR, 0x5000));
    assert_eq!(to_signal(EXC_BAD_INSTRUCTION, 1, 0).sig, SIGILL);
    assert_eq!(to_signal(EXC_ARITHMETIC, 1, 0).sig, SIGFPE);
    assert_eq!(to_signal(EXC_BREAKPOINT, 1, 0).sig, SIGTRAP);
    assert_eq!(to_signal(EXC_SOFTWARE, EXC_UNIX_ABORT, 0).sig, SIGABRT);
    assert_eq!(to_signal(EXC_SOFTWARE, EXC_UNIX_BAD_PIPE, 0).sig, SIGPIPE);
    assert_eq!(to_signal(EXC_SOFTWARE, EXC_UNIX_BAD_SYSCALL, 0).sig, SIGSYS);
    assert_eq!(to_signal(EXC_SOFTWARE, EXC_SOFT_SIGNAL, 30).sig, SIGUSR1);
    assert_eq!(to_signal(EXC_SOFTWARE, 7, 0).sig, 0);
    assert_eq!(to_signal(EXC_GUARD, 1, 0).sig, 0);
}

#[test]
fn crash_line() {
    let mut r = Regs::default();
    r.pc = 0x4000_0200;
    r.sp = 0x7000;
    r.x[30] = 0x4000_0100;
    let f = to_signal(EXC_BAD_ACCESS, KERN_INVALID_ADDRESS.into(), 0x40);
    let mut buf = [0u8; LINE];
    let line = CrashReport::new(100, 0, SIGSEGV, Some(f), &r).format(&mut buf);
    assert_eq!(line, "CRASH pid=100 thread=0 sig=11 exc=1 code=0x1 subcode=0x40 pc=0x40000200 sp=0x7000 lr=0x40000100");
    let line = CrashReport::new(100, 1, SIGABRT, Some(f), &r).format(&mut buf);
    assert!(
        line.contains("sig=6 exc=0 code=0x0"),
        "a fault for another signal is not reported: {line}"
    );
}
