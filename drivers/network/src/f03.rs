//! Loopback blocking calls on F03's scheduler: a thread that gets `WouldBlock` sleeps with
//! `ulock_wait(wait_key, wait_seq unchanged)`, and whoever changes the socket passes every
//! `take_wake` key to `ulock_wake`. Each case blocks thread A, lets thread B act, and checks
//! that A is woken and its retry gets the right result.

use crate::addr::{Ipv4, SockAddr};
use crate::error::NetError;
use crate::loopback::{Loopback, Shutdown, Sid, Wait, BUF, MAX_BACKLOG};
use crate::policy::Policy;
use tirol_threads::sched::{Call, Delivery, Error, Pick, Resources, Scheduler, State, Tid};

type S = Scheduler<u64, 4>;
const R: Resources = Resources { stack: 1, tls: 2 };
const W: Wait = Wait::at(0);

fn lo(p: u16) -> SockAddr {
    SockAddr::new(Ipv4::LOOPBACK, p)
}

/// Hand every pending key to F03. Returns how many threads woke.
fn wake(n: &mut Loopback, s: &mut S) -> usize {
    let mut woken = 0;
    while let Some(k) = n.take_wake() {
        woken += s.ulock_wake(k, true);
    }
    woken
}

/// Scheduler running A, with B runnable.
fn two() -> (S, Tid, Tid) {
    let mut s = S::new(0, 1);
    let a = s.spawn(1, R).unwrap();
    let b = s.spawn(2, R).unwrap();
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == a.slot));
    (s, a, b)
}

/// A sleeps in `op` on `sid`; B runs `act`; A must be woken and its retry is returned.
fn sleep_then<T: core::fmt::Debug>(
    n: &mut Loopback,
    sid: Sid,
    mut op: impl FnMut(&mut Loopback) -> Result<T, NetError>,
    act: impl FnOnce(&mut Loopback),
) -> Result<T, NetError> {
    let (mut s, a, b) = two();
    wake(n, &mut s); // setup noise: nobody sleeps yet
    let before = n.wait_seq(sid);
    assert_eq!(op(n).unwrap_err(), NetError::WouldBlock);
    let key = n.wait_key(sid);
    assert_eq!(
        s.ulock_wait(key, n.wait_seq(sid) == before),
        Ok(Call::Blocked)
    );
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == b.slot));
    act(n);
    assert!(wake(n, &mut s) >= 1, "B's change did not wake A");
    s.yield_now().unwrap();
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == a.slot));
    assert_eq!(s.take_delivery(a.slot), Some(Ok(Delivery::Woken)));
    op(n)
}

/// Listener on 127.0.0.1:80 and an accepted connection: (listener, client, server).
fn pair(n: &mut Loopback) -> (Sid, Sid, Sid) {
    let l = n.socket().unwrap();
    n.bind(l, lo(80)).unwrap();
    n.listen(l, 1).unwrap();
    let c = n.socket().unwrap();
    n.connect(c, lo(80), W).unwrap();
    let (srv, _) = n.accept(l, W).unwrap();
    (l, c, srv)
}

fn stack() -> Loopback {
    Loopback::new(Policy::loopback())
}

#[test]
fn recv_sleeps_until_peer_sends() {
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let mut buf = [0u8; 8];
    let got = sleep_then(
        &mut n,
        srv,
        |n| n.recv(srv, &mut buf, W),
        |n| assert_eq!(n.send(c, b"hi", W), Ok(2)),
    );
    assert_eq!(got, Ok(2));
    assert_eq!(&buf[..2], b"hi");
}

#[test]
fn recv_sleeper_sees_half_close_and_reset() {
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let mut buf = [0u8; 8];
    let eof = sleep_then(
        &mut n,
        srv,
        |n| n.recv(srv, &mut buf, W),
        |n| n.shutdown(c, Shutdown::Write).unwrap(),
    );
    assert_eq!(eof, Ok(0));

    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    n.send(srv, b"unread", W).unwrap();
    let mut buf = [0u8; 8];
    // The client closes with unread data: the server's sleeper wakes to a reset.
    let reset = sleep_then(
        &mut n,
        srv,
        |n| n.recv(srv, &mut buf, W),
        |n| n.close(c).unwrap(),
    );
    assert_eq!(reset, Err(NetError::ConnReset));
}

#[test]
fn send_sleeps_until_peer_reads() {
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let fill = [7u8; BUF];
    assert_eq!(n.send(c, &fill, W), Ok(BUF));
    let got = sleep_then(
        &mut n,
        c,
        |n| n.send(c, b"x", W),
        |n| {
            let mut b = [0u8; 16];
            assert_eq!(n.recv(srv, &mut b, W), Ok(16));
        },
    );
    assert_eq!(got, Ok(1));
}

#[test]
fn accept_sleeps_until_connect() {
    let mut n = stack();
    let l = n.socket().unwrap();
    n.bind(l, lo(80)).unwrap();
    n.listen(l, 1).unwrap();
    let got = sleep_then(
        &mut n,
        l,
        |n| n.accept(l, W).map(|_| ()),
        |n| {
            let c = n.socket().unwrap();
            n.connect(c, lo(80), W).unwrap();
        },
    );
    assert_eq!(got, Ok(()));
}

#[test]
fn connect_sleeps_until_backlog_drains() {
    let mut n = stack();
    let l = n.socket().unwrap();
    n.bind(l, lo(80)).unwrap();
    n.listen(l, MAX_BACKLOG).unwrap();
    for _ in 0..MAX_BACKLOG {
        let c = n.socket().unwrap();
        n.connect(c, lo(80), W).unwrap();
    }
    let late = n.socket().unwrap();
    let got = sleep_then(
        &mut n,
        late,
        |n| n.connect(late, lo(80), W),
        |n| {
            n.accept(l, W).unwrap();
        },
    );
    assert_eq!(got, Ok(()));
}

#[test]
fn closing_peer_wakes_reader_with_eof_or_reset() {
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let mut buf = [0u8; 8];
    let eof = sleep_then(
        &mut n,
        srv,
        |n| n.recv(srv, &mut buf, W),
        |n| n.close(c).unwrap(),
    );
    assert_eq!(eof, Ok(0), "clean close is EOF");

    let mut n = stack();
    let (l, c, _) = pair(&mut n);
    // A second connection left pending: closing the listener resets it.
    let c2 = n.socket().unwrap();
    n.connect(c2, lo(80), W).unwrap();
    let got = sleep_then(
        &mut n,
        c2,
        |n| n.recv(c2, &mut buf, W),
        |n| n.close(l).unwrap(),
    );
    assert_eq!(got, Err(NetError::ConnReset));
    let _ = c;
}

#[test]
fn closing_own_socket_wakes_its_sleeper() {
    let mut n = stack();
    let (_, _, srv) = pair(&mut n);
    let mut buf = [0u8; 8];
    let got = sleep_then(
        &mut n,
        srv,
        |n| n.recv(srv, &mut buf, W),
        |n| n.close(srv).unwrap(),
    );
    assert_eq!(got, Err(NetError::BadSocket));
}

#[test]
fn change_before_sleeping_is_not_lost() {
    // A sees WouldBlock, then (preempted) B sends before A reaches ulock_wait. The seq
    // compare makes A retry instead of sleeping through the only wake.
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let (mut s, _, _) = two();
    wake(&mut n, &mut s);
    let mut buf = [0u8; 8];
    let before = n.wait_seq(srv);
    assert_eq!(n.recv(srv, &mut buf, W), Err(NetError::WouldBlock));
    n.send(c, b"hi", W).unwrap();
    assert_eq!(wake(&mut n, &mut s), 0, "nobody asleep yet");
    let key = n.wait_key(srv);
    assert_eq!(
        s.ulock_wait(key, n.wait_seq(srv) == before),
        Err(Error::Again)
    );
    assert_eq!(n.recv(srv, &mut buf, W), Ok(2));
}

#[test]
fn negative_control_without_the_compare_or_the_wake_a_sleeps_forever() {
    // Same interleaving, but A blocks without comparing wait_seq: the wake already went by,
    // so A stays blocked and the scheduler has nothing to run once B stops.
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let (mut s, a, b) = two();
    wake(&mut n, &mut s);
    let mut buf = [0u8; 8];
    assert_eq!(n.recv(srv, &mut buf, W), Err(NetError::WouldBlock));
    n.send(c, b"hi", W).unwrap();
    wake(&mut n, &mut s);
    assert_eq!(s.ulock_wait(n.wait_key(srv), true), Ok(Call::Blocked));
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == b.slot));
    assert_eq!(s.ulock_wait(0xdead, true), Ok(Call::Blocked)); // B sleeps elsewhere
    assert!(!matches!(s.pick(), Pick::Switch { .. } | Pick::Same(_)));
    assert!(matches!(s.state(a.slot), State::Blocked(_)));

    // And a change nobody reports through take_wake leaves a compared sleeper asleep too.
    let mut n = stack();
    let (_, c, srv) = pair(&mut n);
    let (mut s, a, b) = two();
    wake(&mut n, &mut s);
    let before = n.wait_seq(srv);
    assert_eq!(n.recv(srv, &mut buf, W), Err(NetError::WouldBlock));
    assert_eq!(
        s.ulock_wait(n.wait_key(srv), n.wait_seq(srv) == before),
        Ok(Call::Blocked)
    );
    assert!(matches!(s.pick(), Pick::Switch { load, .. } if load == b.slot));
    n.send(c, b"hi", W).unwrap(); // wakes are dropped: never passed to ulock_wake
    while n.take_wake().is_some() {}
    assert_eq!(s.ulock_wait(0xdead, true), Ok(Call::Blocked));
    assert!(!matches!(s.pick(), Pick::Switch { .. } | Pick::Same(_)));
    assert!(matches!(s.state(a.slot), State::Blocked(_)));
}

#[test]
fn over_report_is_harmless() {
    // take_wake may name a key nobody sleeps on; ulock_wake then wakes nobody.
    let mut n = stack();
    let (mut s, _, _) = two();
    let _ = pair(&mut n);
    assert!(n.take_wake().is_some());
    assert_eq!(wake(&mut n, &mut s), 0);
    assert_eq!(n.take_wake(), None);
}
