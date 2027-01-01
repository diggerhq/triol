//! The trap layer: argument decoding, copy faults, layouts and resume.
#![cfg(feature = "std")]

mod common;
use common::*;
use tirol_kevent_ext::abi::{errno::*, *};
use tirol_kevent_ext::calls::{self, Form, Sys};

#[test]
fn numbers() {
    assert!(calls::is_kevent_ext(369));
    assert!(calls::is_kevent_ext(374));
    assert!(calls::is_kevent_ext(375));
    assert!(!calls::is_kevent_ext(363)); // F07's kevent
}

#[test]
fn faults_and_bad_counts() {
    let mut w = World::new();
    let kq = w.kqueue();
    let k = kq as u64;
    // changelist outside user memory
    assert_eq!(
        w.trap(SYS_KEVENT64, [k, 0x10, 1, EVENTS, 1, 0, 0, 0]),
        Sys::Ret(Err(EFAULT))
    );
    // timespec outside user memory
    assert_eq!(
        w.trap(SYS_KEVENT64, [k, CHANGES, 0, EVENTS, 1, 0, 0x10, 0]),
        Sys::Ret(Err(EFAULT))
    );
    // negative and oversized counts (C ints)
    assert_eq!(
        w.trap(
            SYS_KEVENT64,
            [k, CHANGES, u32::MAX as u64, EVENTS, 1, 0, 0, 0]
        ),
        Sys::Ret(Err(EINVAL))
    );
    assert_eq!(
        w.trap(SYS_KEVENT_QOS, [k, CHANGES, 0, EVENTS, 65, 0, 0, 0]),
        Sys::Ret(Err(EINVAL))
    );
    // bad timespec
    let mut ts = [0u8; 16];
    ts[8..].copy_from_slice(&1_000_000_000i64.to_le_bytes());
    w.mem.put(TIMESPEC, &ts);
    assert_eq!(
        w.trap(SYS_KEVENT64, [k, CHANGES, 0, EVENTS, 1, 0, TIMESPEC, 0]),
        Sys::Ret(Err(EINVAL))
    );
    // an event list that faults on copy-out
    let u = kev(EVFILT_USER, 1, EV_ADD, NOTE_TRIGGER, 0, 0);
    w.mem.put(CHANGES, &u.encode64());
    assert_eq!(
        w.trap(SYS_KEVENT64, [k, CHANGES, 1, 0x10, 1, 1, 0, 0]),
        Sys::Ret(Err(EFAULT))
    );
    // not ours
    assert!(calls::syscall(
        &mut w.eng,
        &w.files,
        &mut w.ports,
        &mut w.mem,
        363,
        [0; 8],
        0,
        &mut |_| {}
    )
    .is_none());
}

#[test]
fn layouts_per_call() {
    let mut w = World::new();
    let kq = w.kqueue();
    let mut u = kev(
        EVFILT_USER,
        9,
        EV_ADD,
        NOTE_TRIGGER | NOTE_FFCOPY | 0x77,
        0,
        0xfeed,
    );
    u.qos = 0x21;
    // kevent_qos: qos travels; udata at 16, fflags at 24, data at 32.
    assert_eq!(done(w.kevent_qos(kq, &[u], 2, KEVENT_FLAG_IMMEDIATE)), 1);
    let raw = w.mem.get(EVENTS, 72);
    assert_eq!(u64::from_le_bytes(raw[16..24].try_into().unwrap()), 0xfeed);
    assert_eq!(i32::from_le_bytes(raw[12..16].try_into().unwrap()), 0x21);
    assert_eq!(u32::from_le_bytes(raw[24..28].try_into().unwrap()), 0x77);
    // kevent64 on the same knote: udata at 24, fflags at 12.
    assert_eq!(done(w.kevent64(kq, &[], 2, 0, Some(0))), 1);
    let raw = w.mem.get(EVENTS, 48);
    assert_eq!(u64::from_le_bytes(raw[24..32].try_into().unwrap()), 0xfeed);
    assert_eq!(u32::from_le_bytes(raw[12..16].try_into().unwrap()), 0x77);
    assert_eq!(
        u16::from_le_bytes(raw[8..10].try_into().unwrap()) as i16,
        EVFILT_USER
    );
}

#[test]
fn block_resume_writes_the_list() {
    let mut w = World::new();
    let kq = w.kqueue();
    let u = kev(EVFILT_USER, 3, EV_ADD | EV_CLEAR, 0, 0, 0xab);
    let p = match w.kevent64(kq, &[u], 4, 0, None) {
        Sys::Block(p) => p,
        o => panic!("{o:?}"),
    };
    assert_eq!(p.form, Form::K64);
    // A spurious resume rewaits.
    assert_eq!(w.resume(p), Sys::Block(p));
    let t = kev(EVFILT_USER, 3, 0, NOTE_TRIGGER, 0, 0);
    assert_eq!(done(w.kevent_qos(kq, &[t], 0, 0)), 0);
    assert_eq!(w.woken.len(), 1);
    assert_eq!(done(w.resume(p)), 1);
    assert_eq!(w.events(Form::K64, 1)[0].udata, 0xab);
    // Timeout path.
    let p = match w.kevent64(kq, &[], 1, 0, Some(5)) {
        Sys::Block(p) => p,
        o => panic!("{o:?}"),
    };
    w.clock(5);
    assert_eq!(w.woken.len(), 2);
    assert_eq!(done(w.resume(p)), 0);
}

#[test]
fn error_entries_and_receipts() {
    let mut w = World::new();
    let kq = w.kqueue();
    let bad = kev(EVFILT_READ, 12, EV_ADD, 0, 0, 0x1);
    let ok = kev(EVFILT_USER, 1, EV_ADD | EV_RECEIPT, 0, 0, 0x2);
    assert_eq!(done(w.kevent_qos(kq, &[bad, ok], 4, 0)), 2);
    let ev = w.events(Form::Qos, 2);
    assert_eq!(
        (ev[0].flags, ev[0].data, ev[0].udata),
        (EV_ERROR, EBADF as i64, 0x1)
    );
    assert_eq!((ev[1].flags, ev[1].data, ev[1].udata), (EV_ERROR, 0, 0x2));
    // No room: the call fails with the errno.
    assert_eq!(w.kevent_qos(kq, &[bad], 0, 0), Sys::Ret(Err(EBADF)));
}
