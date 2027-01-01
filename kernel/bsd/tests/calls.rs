//! B02 evidence: PID, exact bytes, EBADF, EFAULT, zero bytes, no overflow, carry vs errno,
//! unsupported requests, exit.
mod common;
use common::*;
use tirol_bsd::decode::{Request, Trap};
use tirol_bsd::errno::*;
use tirol_bsd::frame::{SPSR_C, SPSR_EL1};
use tirol_bsd::*;

fn ok(f: &TrapFrame, v: u64) {
    assert!(!f.carry(), "carry must be clear on success");
    assert_eq!((f.x(0), f.x(1)), (v, 0));
}
fn err(o: Outcome, f: &TrapFrame, e: u64) {
    assert_eq!(o, Outcome::Resume);
    assert!(f.carry(), "carry must be set on failure");
    assert_eq!(f.x(0), e, "x0 holds the positive errno, not -1");
    assert_eq!(f.x(1), 0);
}

// ---- getpid ----

#[test]
fn getpid_is_positive_and_stable() {
    let mut e = Env::new();
    let (o1, f1) = e.svc(20, &[]);
    let (o2, f2) = e.svc_imm(0x80, 20, &[0xdead], true); // stale carry, junk x0
    assert_eq!((o1, o2), (Outcome::Resume, Outcome::Resume));
    ok(&f1, PID as u64);
    ok(&f2, PID as u64);
    assert!((f1.x(0) as i64) > 0);
    assert_only_results_changed(&e.last_in, &f2);
    assert!(Pid::new(0).is_none() && Pid::new(-1).is_none());
    assert_eq!(e.out.writes, vec![]);
}

// ---- write: exact bytes ----

#[test]
fn write_exact_binary_bytes_to_stdout() {
    let mut e = Env::new();
    let (o, f) = e.svc(4, &[1, RO, 16]);
    assert_eq!(o, Outcome::Resume);
    ok(&f, 16);
    assert_eq!(e.out.stdout(), CHALLENGE);
    assert_eq!(e.out.stderr(), b"");
    assert_only_results_changed(&e.last_in, &f);
}

#[test]
fn write_all_byte_values_across_a_page_boundary_and_chunks() {
    let mut e = Env::new();
    // 1000 bytes starting 300 before the page boundary inside BUF: several 256-byte chunks.
    let start = BUF + PAGE - 300;
    let (_, f) = e.svc(4, &[1, start, 1000]);
    ok(&f, 1000);
    let want: Vec<u8> = (PAGE - 300..PAGE + 700).map(|i| i as u8).collect();
    assert_eq!(e.out.stdout(), &want[..]);
    assert_eq!(e.out.writes, vec![(Stream::Stdout, 1000)]);
}

#[test]
fn stdout_and_stderr_are_separate() {
    let mut e = Env::new();
    ok(&e.svc(4, &[2, BUF + 1, 3]).1, 3);
    ok(&e.svc(4, &[1, BUF + 10, 2]).1, 2);
    ok(&e.svc(4, &[2, BUF + 4, 1]).1, 1);
    assert_eq!(e.out.stderr(), &[1, 2, 3, 4]);
    assert_eq!(e.out.stdout(), &[10, 11]);
}

#[test]
fn fd_is_the_low_32_bits_like_an_int_argument() {
    let mut e = Env::new();
    ok(&e.svc(4, &[0x1_0000_0001, RO, 16]).1, 16);
    assert_eq!(e.out.stdout(), CHALLENGE);
}

// ---- write: EBADF ----

#[test]
fn write_bad_descriptors_are_ebadf() {
    let mut e = Env::new();
    for fd in [0u64, 3, 99, 0xffff_ffff, 0x7fff_ffff, 0x8000_0000] {
        let (o, f) = e.svc(4, &[fd, RO, 16]);
        err(o, &f, EBADF);
        assert_only_results_changed(&e.last_in, &f);
    }
    // The descriptor is checked before the buffer: bad fd + bad buffer is still EBADF.
    let (o, f) = e.svc(4, &[99, UNMAPPED, 16]);
    err(o, &f, EBADF);
    assert!(e.out.writes.is_empty());
}

// ---- write: EFAULT ----

#[test]
fn write_unreadable_buffers_are_efault_with_no_output() {
    let mut e = Env::new();
    for (buf, len) in [
        (UNMAPPED, 16),
        (0, 1),                   // null page
        (GUARD, 16),              // guard page
        (NONE, 16),               // mapped without read
        (BUF + 2 * PAGE - 8, 16), // readable head, unmapped tail
        (RO + PAGE - 1, 2),       // read-only page then a hole
        (1 << 47, 1),             // at the top of the user window
        (u64::MAX, 1),
    ] {
        let (o, f) = e.svc(4, &[1, buf, len]);
        err(o, &f, EFAULT);
    }
    assert!(
        e.out.writes.is_empty(),
        "nothing may reach a sink on EFAULT"
    );
}

// ---- write: zero bytes ----

#[test]
fn write_zero_bytes_returns_zero_and_emits_nothing() {
    let mut e = Env::new();
    for buf in [RO, 0, UNMAPPED, u64::MAX] {
        let (o, f) = e.svc(4, &[1, buf, 0]);
        assert_eq!(o, Outcome::Resume);
        ok(&f, 0);
    }
    assert!(e.out.writes.is_empty());
    // but the descriptor is still checked
    let (o, f) = e.svc(4, &[7, RO, 0]);
    err(o, &f, EBADF);
}

// ---- write: no overflow ----

#[test]
fn write_lengths_and_addresses_never_wrap() {
    let mut e = Env::new();
    // buf + len wraps past 2^64
    let (o, f) = e.svc(4, &[1, u64::MAX - 3, 16]);
    err(o, &f, EFAULT);
    let (o, f) = e.svc(4, &[1, BUF, u64::MAX]);
    err(o, &f, EINVAL); // > INT_MAX, before anything else (XNU write_internal)
    let (o, f) = e.svc(4, &[99, BUF, 1 << 31]);
    err(o, &f, EINVAL);
    // INT_MAX exactly is in range, so it reaches the buffer check and fails cleanly.
    let (o, f) = e.svc(4, &[1, BUF, i32::MAX as u64]);
    err(o, &f, EFAULT);
    assert!(e.out.writes.is_empty());
}

#[test]
fn write_over_sink_budget_is_unsupported_not_truncated() {
    let mut e = Env::new();
    e.out.room = [15, 15];
    let (o, f) = e.svc(4, &[1, RO, 16]);
    assert_eq!(o, Outcome::Unsupported(Unsupported::OutputLimit));
    assert!(f.carry());
    assert_eq!(f.x(0), ENOSYS);
    assert!(e.out.writes.is_empty());
    ok(&e.svc(4, &[1, RO, 15]).1, 15);
}

// ---- carry and errno, separately from C errno ----

#[test]
fn carry_is_the_error_flag_and_other_flags_survive() {
    let mut e = Env::new();
    let (_, f) = e.svc(4, &[99, RO, 16]);
    assert_eq!(f.w[SPSR_EL1], 0xd000_0000 | SPSR_C);
    assert_ne!(f.x(0), u64::MAX, "the kernel never returns -1");
    let (_, f) = e.svc_imm(0x80, 20, &[], true);
    assert_eq!(f.w[SPSR_EL1], 0xd000_0000, "stale carry cleared, NZV kept");
    // a successful return that happens to equal an errno value is not an error
    let (_, f) = e.svc(4, &[1, BUF, 9]);
    ok(&f, 9);
}

// ---- unsupported requests ----

#[test]
fn unknown_requests_are_typed_unsupported_never_success() {
    let cases: [(u16, u64, Unsupported); 9] = [
        (0x80, 8, Unsupported::Bsd(8)),               // enosys slot
        (0x80, 63, Unsupported::Bsd(63)),             // nosys
        (0x80, 0, Unsupported::Bsd(0)),               // indirect
        (0x80, 0x1_0004, Unsupported::Bsd(0x1_0004)), // no 16-bit truncation
        (0x80, 0x1_0000_0014, Unsupported::Bsd(0x1_0000_0014)),
        (0x80, -30i64 as u64, Unsupported::Mach(30)),
        (0x80, 0x8000_0000, Unsupported::Machdep),
        (0x0, 20, Unsupported::SvcImm(0)),
        (0x81, 4, Unsupported::SvcImm(0x81)),
    ];
    for (imm, x16, want) in cases {
        let mut e = Env::new();
        let (o, f) = e.svc_imm(imm, x16, &[1, RO, 16], false);
        assert_eq!(o, Outcome::Unsupported(want), "x16={x16:#x} imm={imm:#x}");
        assert!(f.carry());
        assert_eq!((f.x(0), f.x(1)), (ENOSYS, 0));
        assert_only_results_changed(&e.last_in, &f);
        assert!(e.out.writes.is_empty());
        assert_eq!(e.task.state(), RunState::Running);
    }
}

#[test]
fn non_svc_exceptions_are_not_calls() {
    let mut e = Env::new();
    let mut f = sentinel_frame();
    f.set_x(16, 20);
    let diag = Diagnostics {
        esr: 0x24 << 26, // data abort from a lower EL
        far: UNMAPPED,
    };
    assert_eq!(decode::decode(diag.esr, &f), Trap::Other { ec: 0x24 });
    let o = handle_svc(&mut e.task, &e.space, &e.mem, &mut e.out, &mut f, diag);
    assert_eq!(o, Outcome::KernelPanic(Panic::NotSvc { ec: 0x24 }));
    assert_eq!(f, {
        let mut g = sentinel_frame();
        g.set_x(16, 20);
        g
    });
}

#[test]
fn decoder_is_independent_of_task_state() {
    let mut f = sentinel_frame();
    f.set_x(16, 4);
    f.set_x(0, 2);
    f.set_x(1, 0x1234);
    f.set_x(2, 7);
    assert_eq!(
        decode::decode(esr_svc(0x80), &f),
        Trap::Svc(Request::Write {
            fd: 2,
            buf: 0x1234,
            len: 7
        })
    );
    f.set_x(16, 1);
    f.set_x(0, 0xffff_ffff_0000_0025);
    assert_eq!(
        decode::decode(esr_svc(0x80), &f),
        Trap::Svc(Request::Exit { rval: 37 })
    );
}

// ---- exit ----

#[test]
fn exit_ends_the_task_and_closes_descriptors() {
    for (x0, rval, code) in [
        (37u64, 37, 37u8),
        (0, 0, 0),
        (256 + 37, 293, 37),
        (u64::MAX, -1, 255),
    ] {
        let mut e = Env::new();
        assert_eq!(e.task.live_descriptors(), 3);
        let (o, f) = e.svc(1, &[x0]);
        assert_eq!(o, Outcome::Exit { rval, code });
        let mut want = sentinel_frame();
        want.set_x(0, x0);
        want.set_x(16, 1);
        assert_eq!(f, want, "exit leaves the frame alone");
        assert_eq!(e.task.state(), RunState::Exited(rval));
        assert_eq!(e.task.exit_code(), Some(code));
        assert_eq!(e.task.live_descriptors(), 0);
        let (o, _) = e.svc(20, &[]);
        assert_eq!(o, Outcome::KernelPanic(Panic::TaskNotRunning));
    }
}

#[test]
fn only_exact_kevent_selectors_can_park() {
    let mut e = Env::new();
    for line in include_str!("../vectors/kevent-v0.txt").lines().skip(1) {
        let (nr, errno) = line.split_once(' ').unwrap();
        let nr = nr.parse().unwrap();
        // A v0 kernel without K04 must still report ENOSYS.
        let (legacy, result) = e.svc(nr, &[]);
        assert_eq!(legacy, Outcome::Unsupported(Unsupported::Bsd(nr)));
        assert_eq!((result.carry(), result.x(0)), (true, ENOSYS));

        let mut frame = e.last_in;
        let Trap::Svc(req) = decode(esr_svc(0x80), &frame) else {
            unreachable!()
        };
        let o = calls::dispatch_with(
            &mut e.task,
            &mut frame,
            req,
            |_, _, _, _, _| unreachable!(),
            |f| Some(Outcome::Block(f.x(16))),
        );
        if errno == "22" {
            assert_eq!(o, Outcome::Block(nr));
            assert_eq!(frame, e.last_in);
        } else {
            assert_eq!(o, Outcome::Unsupported(Unsupported::Bsd(nr)));
            assert_eq!(frame, result);
        }
    }
}
