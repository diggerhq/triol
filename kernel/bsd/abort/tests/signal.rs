#[path = "../../tests/common/mod.rs"]
mod common;
use common::{Env, BUF, PID};
use tirol_bsd::{errno::ENOSYS, TrapFrame, Unsupported};
use tirol_bsd_abort::{handle_svc, Context, Outcome, Reason};

fn run(e: &mut Env, f: &mut TrapFrame, log: &mut String) -> Outcome {
    handle_svc(
        &mut e.task,
        0x56000080,
        f,
        Context {
            launch: 1,
            space: &e.space,
            mem: &e.mem,
        },
        |_| false,
        log,
        &mut e.out,
    )
}

#[test]
fn dyld_stub_terminates_with_sigabrt() {
    let mut e = Env::new();
    e.space.copy_out(&mut e.mem, BUF, b"_missing\0").unwrap();
    let mut f = TrapFrame::default();
    f.set_x(16, 521);
    f.w[..6].copy_from_slice(&[6, 127, BUF, 4, BUF, 0]);
    let original = f;
    let mut log = String::new();
    assert_eq!(
        run(&mut e, &mut f, &mut log),
        Outcome::Terminate {
            signal: 6,
            diagnostic: Some(Reason {
                namespace: 6,
                code: 127,
                flags: 0
            }),
        }
    );
    assert_eq!(f, original);
    assert_eq!(log, "T0 UNSUPPORTED 1 dyld_stub\nT0 REASON 1 6 127 flags=0 reason=\"_missing\"\nT0 SIGNAL 1 6\n");
}

#[test]
fn terminate_self_and_missing_pid() {
    let mut e = Env::new();
    let mut f = TrapFrame::default();
    f.set_x(16, 520);
    f.w[..7].copy_from_slice(&[99, 1, 2, 0, 0, 0, 3]);
    let mut log = String::new();
    assert_eq!(run(&mut e, &mut f, &mut log), Outcome::Resume);
    assert_eq!((f.carry(), f.x(0)), (true, 3));
    assert!(log.is_empty());
    f.w[..2].copy_from_slice(&[PID as u64, 1]);
    assert_eq!(
        run(&mut e, &mut f, &mut log),
        Outcome::Terminate {
            signal: 9,
            diagnostic: Some(Reason {
                namespace: 1,
                code: 2,
                flags: 3
            }),
        }
    );
    assert_eq!(
        log,
        "T0 REASON 1 1 2 flags=3 reason=absent\nT0 SIGNAL 1 9\n"
    );
}

#[test]
fn unsupported_without_context_or_outside_route() {
    let mut e = Env::new();
    for nr in [520, 521] {
        let (o, f) = e.svc(nr, &[]);
        assert_eq!(o, tirol_bsd::Outcome::Unsupported(Unsupported::Bsd(nr)));
        assert_eq!((f.carry(), f.x(0)), (true, ENOSYS));
    }
    let mut f = TrapFrame::default();
    f.set_x(16, 522);
    let mut log = String::new();
    assert_eq!(
        run(&mut e, &mut f, &mut log),
        Outcome::Unsupported(Unsupported::Bsd(522))
    );
    assert_eq!((f.carry(), f.x(0)), (true, ENOSYS));
    assert!(log.is_empty());
}
