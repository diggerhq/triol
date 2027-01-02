//! B02-1. Real K04 engine, one user-memory slot for changes and one for events.
#[path = "../../tests/common/mod.rs"]
mod common;
use common::{esr_svc, Env};
use tirol_bsd::{calls, Panic, Task, TrapFrame, Unsupported};
use tirol_bsd_kevent::{handle_svc, resume, Ctx, Outcome};
use tirol_kevent_ext::abi::*;
use tirol_kevent_ext::calls::UserMem;
use tirol_kevent_ext::engine::{Engine, Files, Ports, Probe, Rcv, Wake};

#[derive(Default)]
struct Io {
    change: Option<Kev>,
    event: Option<Kev>,
}
impl UserMem for Io {
    fn read(&self, addr: u64, bytes: &mut [u8]) -> bool {
        assert_eq!(addr, 0x1000);
        bytes.copy_from_slice(&self.change.expect("changelist replayed").encode64());
        true
    }
    fn write(&mut self, addr: u64, bytes: &[u8]) -> bool {
        assert_eq!(addr, 0x2000);
        self.event = Some(Kev::decode64(bytes.try_into().unwrap()));
        true
    }
}

struct Empty;
impl Files for Empty {
    fn probe(&self, _: i32) -> Option<Probe> {
        None
    }
}
impl Ports for Empty {
    fn queued(&self, _: u32) -> Option<usize> {
        None
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        unreachable!()
    }
}

#[test]
fn routed_and_legacy_results() {
    let mut env = Env::new();
    let mut eng = Engine::<4, 16, 4>::new(125, 3);
    let mut trap = |nr, imm, args: &[u64]| {
        let mut f = TrapFrame::default();
        f.w[16] = nr;
        f.w[..args.len()].copy_from_slice(args);
        let cx = Ctx {
            eng: &mut eng,
            files: &Empty,
            ports: &mut Empty,
            mem: &mut Io::default(),
            now: 0,
            wake: &mut |_| unreachable!(),
        };
        let o = handle_svc(
            &mut env.task,
            esr_svc(imm),
            &mut f,
            cx,
            |t, f, fd, buf, len| {
                calls::write(t, &env.space, &env.mem, &mut env.out, f, fd, buf, len)
            },
        );
        (o, f)
    };
    for line in include_str!("../../vectors/kevent-v0.txt").lines().skip(1) {
        let (nr, errno) = line.split_once(' ').unwrap();
        let nr = nr.parse().unwrap();
        let (o, f) = trap(nr, 0x80, &[0, 123, 0, 0, u64::MAX]);
        assert_eq!(
            (f.carry(), f.x(0), f.x(1)),
            (true, errno.parse().unwrap(), 0)
        );
        assert_eq!(
            o,
            if errno == "78" {
                Outcome::Unsupported(Unsupported::Bsd(nr))
            } else {
                Outcome::Resume
            }
        );
    }
    assert_eq!(
        trap(374, 0, &[]).0,
        Outcome::Unsupported(Unsupported::SvcImm(0))
    );
    assert_eq!(trap(20, 0x80, &[]).1.x(0), common::PID as u64);
    assert_eq!(trap(4, 0x80, &[1, common::RO, 16]).1.x(0), 16);
    assert_eq!(
        trap(1, 0x80, &[293]).0,
        Outcome::Exit {
            rval: 293,
            code: 37
        }
    );
    assert_eq!(
        trap(369, 0x80, &[]).0,
        Outcome::KernelPanic(Panic::TaskNotRunning)
    );
    assert_eq!(env.out.stdout(), common::CHALLENGE);
}

#[test]
fn spurious_then_real_wake_recollects_without_replaying_changes() {
    let mut task = Task::new(tirol_bsd::Pid::new(1).unwrap());
    let mut eng = Engine::<4, 16, 4>::new(125, 3);
    eng.kqueue(5).unwrap();
    let mut io = Io::default();
    let mut wakes = vec![];
    macro_rules! context {
        () => {
            Ctx {
                eng: &mut eng,
                files: &Empty,
                ports: &mut Empty,
                mem: &mut io,
                now: 1,
                wake: &mut |w| wakes.push(w),
            }
        };
    }
    let mut f = TrapFrame::default();
    f.w[16] = 369;
    f.w[..5].copy_from_slice(&[5, 0x1000, 1, 0x2000, 1]);
    let saved = f;
    io.change = Some(Kev {
        ident: 42,
        filter: EVFILT_USER,
        flags: EV_ADD | EV_CLEAR,
        udata: 77,
        ..Kev::default()
    });
    let Outcome::Block(p) = handle_svc(
        &mut task,
        esr_svc(128),
        &mut f,
        context!(),
        |_, _, _, _, _| unreachable!(),
    ) else {
        panic!("expected a wait")
    };
    assert_eq!(f, saved);
    io.change = None;
    assert_eq!(resume(&task, &mut f, p, context!()), Outcome::Block(p));
    assert_eq!(f, saved);
    let mut trigger = saved;
    trigger.w[4] = 0;
    io.change = Some(Kev {
        ident: 42,
        filter: EVFILT_USER,
        fflags: NOTE_TRIGGER,
        ..Kev::default()
    });
    assert_eq!(
        handle_svc(
            &mut task,
            esr_svc(128),
            &mut trigger,
            context!(),
            |_, _, _, _, _| unreachable!()
        ),
        Outcome::Resume
    );
    assert_eq!(wakes, [Wake::Wait(p.id())]);
    io.change = None;
    io.event = None;
    assert_eq!(resume(&task, &mut f, p, context!()), Outcome::Resume);
    assert_eq!((f.carry(), f.x(0), f.x(1)), (false, 1, 0));
    let event = io.event.unwrap();
    assert_eq!(
        (event.ident, event.filter, event.udata),
        (42, EVFILT_USER, 77)
    );
}
