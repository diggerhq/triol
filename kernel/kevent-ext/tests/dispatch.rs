//! libdispatch-shaped scenarios on the host: the kevent patterns behind
//! `dispatch_after`, timer, read and mach-receive sources, driven through the
//! trap layer (`calls::syscall`) with real F01 pipes and real F04 ports.
//!
//! These are original scenarios written from the public kevent interface;
//! they stand in for (and do not claim) the upstream libdispatch tests the
//! brief names, which need a guest userland this repository does not have.
#![cfg(feature = "std")]

mod common;
use common::*;
use tirol_kevent_ext::abi::*;
use tirol_kevent_ext::calls::{Form, Sys};
use tirol_kevent_ext::engine::Target;

const WQ: u32 = KEVENT_FLAG_WORKQ;
const WL: u32 = KEVENT_FLAG_WORKLOOP;
const SRC: u16 = EV_ADD | EV_ENABLE | EV_DISPATCH | EV_UDATA_SPECIFIC | EV_VANISHED;

/// ms of the monotonic clock as Mach ticks at timebase 125/3.
fn ticks(ms: u64) -> i64 {
    (ms * 1_000_000 * 3 / 125) as i64
}

#[test]
fn dispatch_after_on_the_workq() {
    let mut w = World::new();
    // dispatch_after(30 ms, leeway 5 ms): absolute Mach-time deadline, one shot.
    let mut t = kev(
        EVFILT_TIMER,
        0xa,
        EV_ADD | EV_ONESHOT | EV_UDATA_SPECIFIC,
        NOTE_ABSOLUTE | NOTE_MACHTIME | NOTE_LEEWAY,
        ticks(30),
        0xb10c,
    );
    t.ext[1] = ticks(5) as u64;
    t.qos = 0x15;
    assert_eq!(done(w.kevent_qos(-1, &[t], 0, WQ)), 0);
    assert!(w.requests.is_empty());
    w.clock(29);
    assert!(w.run_thread().is_none(), "fired before its deadline");
    w.clock(30);
    let (q, ev) = w.run_thread().expect("a workqueue thread at the deadline");
    assert_eq!(q, Target::Workq);
    assert_eq!(ev.len(), 1);
    assert_eq!(
        (ev[0].filter, ev[0].udata, ev[0].data, ev[0].qos),
        (EVFILT_TIMER, 0xb10c, 1, 0x15)
    );
    assert_eq!(ev[0].flags, EV_ONESHOT | EV_UDATA_SPECIFIC);
    // One shot: gone, never fires again.
    w.clock(1000);
    assert!(w.run_thread().is_none());
    assert_eq!(w.eng.live_knotes(), 0);
    w.eng.check().unwrap();
}

#[test]
fn timer_source_on_a_workloop() {
    let mut w = World::new();
    let wl = 0x7700;
    // dispatch_source timer, 10 ms interval: EV_DISPATCH, re-enabled by the
    // handler each time (as a source re-arms).
    let t = kev(EVFILT_TIMER, 1, SRC, NOTE_NSECONDS, 10_000_000, 0x5);
    assert_eq!(
        done(w.kevent_id(wl, &[t], 0, WL | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    let mut fired = Vec::new();
    for now in [10, 20, 35] {
        w.clock(now);
        let (q, ev) = w.run_thread().expect("thread request");
        assert_eq!(q, Target::Workloop(wl));
        assert_eq!(ev.len(), 1);
        fired.push(ev[0].data);
        assert!(w.run_thread().is_none(), "dispatch: no second request");
        // Handler done: re-enable.
        let en = kev(EVFILT_TIMER, 1, EV_ENABLE | EV_UDATA_SPECIFIC, 0, 0, 0x5);
        assert_eq!(
            done(w.kevent_id(wl, &[en], 0, WL | KEVENT_FLAG_ERROR_EVENTS)),
            0
        );
    }
    // 35 ms: one expiry at 30 (deadline 30 -> 40).
    assert_eq!(fired, vec![1, 1, 1]);
    // Cancel: delete, and the empty workloop goes away.
    let del = kev(EVFILT_TIMER, 1, EV_DELETE | EV_UDATA_SPECIFIC, 0, 0, 0x5);
    assert_eq!(
        done(w.kevent_id(wl, &[del], 0, WL | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    assert!(!w.eng.exists(Target::Workloop(wl)));
    w.eng.check().unwrap();
}

#[test]
fn read_source_on_the_workq() {
    let mut w = World::new();
    let (r, wfd) = w.files.pipe().unwrap();
    let s = kev(EVFILT_READ, r as u64, SRC, 0, 0, 0x7ead);
    assert_eq!(done(w.kevent_qos(-1, &[s], 0, WQ)), 0);
    assert!(w.requests.is_empty(), "empty pipe: nothing to do");
    let (n, changed) = w.files.write(wfd, &[1; 12]).unwrap();
    assert_eq!(n, 12);
    let (woken, req) = (&mut w.woken, &mut w.requests);
    for fd in changed.iter() {
        w.eng.fd_changed(&w.files, fd, &mut |x| match x {
            tirol_kevent_ext::engine::Wake::Thread(t) => req.push(t),
            tirol_kevent_ext::engine::Wake::Wait(id) => woken.push(id),
        });
    }
    let (_, ev) = w.run_thread().expect("request after the write");
    assert_eq!(
        (ev[0].ident, ev[0].data, ev[0].udata),
        (r as u64, 12, 0x7ead)
    );
    // Writer closes: after re-enable the source sees EOF.
    w.files.close(wfd).unwrap();
    w.eng.fd_closed(wfd, &mut |_| {});
    let en = kev(
        EVFILT_READ,
        r as u64,
        EV_ENABLE | EV_UDATA_SPECIFIC,
        0,
        0,
        0x7ead,
    );
    assert_eq!(
        done(w.kevent_qos(-1, &[en], 0, WQ | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    let (_, ev) = w.run_thread().expect("request after enable");
    assert!(ev[0].flags & EV_EOF != 0);
    w.eng.check().unwrap();
}

#[test]
fn mach_recv_source_direct_receive() {
    let mut w = World::new();
    let port = w.port();
    // A mach channel: the kernel receives into the source's buffer.
    let mut s = kev(EVFILT_MACHPORT, port as u64, SRC, MACH_RCV_MSG, 0, 0xc4a1);
    s.ext = [RCVBUF, 512, 0, 0];
    let wl = 0x42;
    assert_eq!(
        done(w.kevent_id(wl, &[s], 0, WL | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    w.send(port, 0x1234, b"hello, dispatch!");
    let (q, ev) = w.run_thread().expect("request after the send");
    assert_eq!(q, Target::Workloop(wl));
    assert_eq!(ev.len(), 1);
    let e = ev[0];
    assert_eq!(
        (e.fflags, e.ext[0], e.udata),
        (MACH_MSG_SUCCESS, RCVBUF, 0xc4a1)
    );
    // The message is in user memory: header id @20, body after 24 bytes,
    // format-0 trailer of 8 bytes at the end.
    let size = e.ext[1] as usize;
    assert_eq!(size, 24 + 16 + 8);
    let m = w.mem.get(RCVBUF, size);
    assert_eq!(i32::from_le_bytes(m[20..24].try_into().unwrap()), 0x1234);
    assert_eq!(&m[24..40], b"hello, dispatch!");
    assert_eq!(w.ports.ipc.queued(w.ports.task, port), Some(0));
    // The receive right dies: the vanished event, then the knote is gone.
    let en = kev(
        EVFILT_MACHPORT,
        port as u64,
        EV_ENABLE | EV_UDATA_SPECIFIC,
        MACH_RCV_MSG,
        0,
        0xc4a1,
    );
    let mut en = en;
    en.ext = [RCVBUF, 512, 0, 0];
    assert_eq!(
        done(w.kevent_id(wl, &[en], 0, WL | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    w.destroy(port);
    let (_, ev) = w.run_thread().expect("vanished");
    assert_eq!(ev[0].flags & (EV_VANISHED | EV_EOF), EV_VANISHED | EV_EOF);
    assert_eq!(w.eng.live_knotes(), 0);
    w.eng.check().unwrap();
}

/// The brief's negative control: with one EVFILT_MACHPORT wakeup dropped
/// (feature `drop-machport-wake`), the blocked mach-source wait is never
/// woken and the call times out. check.sh runs this test with the feature
/// and requires this failure.
#[test]
fn mach_source_wakes_a_blocked_kevent64() {
    let mut w = World::new();
    let kq = w.kqueue();
    let port = w.port();
    // dispatch_source MACH_RECV: notification only; the handler receives.
    let s = kev(
        EVFILT_MACHPORT,
        port as u64,
        EV_ADD | EV_DISPATCH,
        0,
        0,
        0x5,
    );
    let p = match w.kevent64(kq, &[s], 4, 0, Some(1000)) {
        Sys::Block(p) => p,
        other => panic!("expected to block, got {other:?}"),
    };
    w.clock(1);
    w.send(port, 7, b"ping");
    if w.woken.is_empty() {
        // The wait runs out its timeout: the source never fires.
        w.clock(1000);
        let r = w.resume(p);
        assert_eq!(r, Sys::Ret(Ok(0)));
        panic!("mach source timed out: the EVFILT_MACHPORT wakeup was lost");
    }
    assert_eq!(w.woken.len(), 1);
    assert_eq!(done(w.resume(p)), 1);
    let ev = w.events(Form::K64, 1);
    assert_eq!(
        (ev[0].filter, ev[0].data, ev[0].udata),
        (EVFILT_MACHPORT, 1, 0x5)
    );
    let got = w.recv(port);
    assert_eq!(&got[24..28], b"ping");
    w.eng.check().unwrap();
}

#[test]
fn one_request_per_queue_and_repost() {
    let mut w = World::new();
    let a = kev(EVFILT_USER, 1, EV_ADD | EV_CLEAR, 0, 0, 1);
    let b = kev(EVFILT_USER, 2, EV_ADD | EV_CLEAR, 0, 0, 2);
    assert_eq!(done(w.kevent_qos(-1, &[a, b], 0, WQ)), 0);
    let ta = kev(EVFILT_USER, 1, 0, NOTE_TRIGGER, 0, 1);
    let tb = kev(EVFILT_USER, 2, 0, NOTE_TRIGGER, 0, 2);
    assert_eq!(
        done(w.kevent_qos(-1, &[ta, tb], 0, WQ | KEVENT_FLAG_ERROR_EVENTS)),
        0
    );
    assert_eq!(w.requests, vec![Target::Workq]);
    // A thread that takes one event leaves the other: a new request.
    let t = w.requests.remove(0);
    let mut out = [Kev::default(); 1];
    let n = w
        .eng
        .service(&w.files, &mut w.ports, t, &mut out, &mut |x| {
            if let tirol_kevent_ext::engine::Wake::Thread(t) = x {
                w.requests.push(t)
            }
        })
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(w.requests, vec![Target::Workq]);
    let (_, ev) = w.run_thread().unwrap();
    assert_eq!(ev.len(), 1);
    assert!(w.requests.is_empty());
    w.eng.check().unwrap();
}
