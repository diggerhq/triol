//! Regular files through F01 (`kernel/vfs`): readiness follows F01's size and
//! the descriptor's offset, writes wake blocked waits, and a descriptor
//! number F01 reuses after close never carries an old knote.

use tirol_events::abi::{self, KEvent, PollFd};
use tirol_events::events::{Buf, Hub, Outcome, WaitId};
use tirol_events::fdlayer::FdLayer;
use tirol_vfs::consts::{O_CREAT, O_RDWR, SEEK_SET};
use tirol_vfs::Vfs;

type H = Hub<4, 16, 4, 8>;
type L = FdLayer<Box<Vfs>>;

fn setup() -> (H, L) {
    (H::default(), FdLayer::new(Box::new(Vfs::new()), 15))
}

fn read_knote(fd: i32) -> KEvent {
    KEvent {
        ident: fd as u64,
        filter: abi::EVFILT_READ,
        flags: abi::EV_ADD,
        ..KEvent::default()
    }
}

fn kq(h: &mut H, l: &mut L) -> i32 {
    let fd = l.kqueue().unwrap();
    h.kqueue(fd).unwrap();
    fd
}

/// One non-blocking kevent; returns the events.
fn collect(h: &mut H, l: &L, kq: i32, changes: &[KEvent]) -> Vec<KEvent> {
    let mut out = [KEvent::default(); 4];
    match h.kevent(l, kq, changes, &mut out, Some(0), 0, &mut |_| {}) {
        Ok(Outcome::Done(n)) => out[..n].to_vec(),
        r => panic!("unexpected {r:?}"),
    }
}

/// Writes through the layer and passes F01's readiness changes to the hub.
fn write(h: &mut H, l: &mut L, fd: i32, data: &[u8]) -> Vec<WaitId> {
    let (n, changed) = l.write(fd, data).unwrap();
    assert_eq!(n, data.len());
    let mut woke = Vec::new();
    for f in changed.iter() {
        h.fd_changed(l, f, &mut |id| woke.push(id));
    }
    woke
}

fn close(h: &mut H, l: &mut L, fd: i32, hook: bool) {
    let changed = l.close(fd).unwrap();
    if hook {
        h.fd_closed(fd, &mut |_| {});
    }
    for f in changed.iter() {
        h.fd_changed(l, f, &mut |_| {});
    }
}

#[test]
fn read_level_is_size_minus_offset() {
    let (mut h, mut l) = setup();
    let a = l.open(b"/f", O_CREAT | O_RDWR, 0o644).unwrap();
    assert_eq!(a, 3, "F01 hands out the lowest free descriptor");
    write(&mut h, &mut l, a, b"0123456789");
    let b = l.open(b"/f", O_RDWR, 0).unwrap();
    let q = kq(&mut h, &mut l);

    let ev = collect(&mut h, &l, q, &[read_knote(b)]);
    assert_eq!(ev.len(), 1);
    assert_eq!((ev[0].ident, ev[0].data), (b as u64, 10));

    // Offset 4: 6 bytes left.
    l.lseek(b, 4, SEEK_SET).unwrap();
    let ev = collect(&mut h, &l, q, &[]);
    assert_eq!(ev[0].data, 6);

    // At end of file: not ready (the writer's offset does not count).
    let mut buf = [0u8; 16];
    assert_eq!(l.read(b, &mut buf).unwrap().0, 6);
    assert!(collect(&mut h, &l, q, &[]).is_empty());

    // poll agrees.
    let mut p = [PollFd {
        fd: b,
        events: abi::POLLIN,
        revents: 0,
    }];
    assert_eq!(h.poll(&l, &mut p, Some(0), 0), Ok(Outcome::Done(0)));
    h.check().unwrap();
}

#[test]
fn write_through_other_descriptor_wakes_blocked_kevent() {
    let (mut h, mut l) = setup();
    let a = l.open(b"/f", O_CREAT | O_RDWR, 0o644).unwrap();
    let b = l.open(b"/f", O_RDWR, 0).unwrap();
    let q = kq(&mut h, &mut l);
    let mut out = [KEvent::default(); 2];
    let id = match h.kevent(&l, q, &[read_knote(b)], &mut out, None, 0, &mut |_| {}) {
        Ok(Outcome::Block(id)) => id,
        r => panic!("empty file must block: {r:?}"),
    };

    let woke = write(&mut h, &mut l, a, b"abc");
    assert_eq!(woke, vec![id], "the write wakes the wait exactly once");
    match h.resume(&l, id, Buf::Kevent(&mut out), 0) {
        Ok(Outcome::Done(1)) => assert_eq!((out[0].ident, out[0].data), (b as u64, 3)),
        r => panic!("{r:?}"),
    }
    h.check().unwrap();
}

#[test]
fn write_to_unrelated_file_does_not_wake() {
    let (mut h, mut l) = setup();
    let a = l.open(b"/f", O_CREAT | O_RDWR, 0o644).unwrap();
    let g = l.open(b"/g", O_CREAT | O_RDWR, 0o644).unwrap();
    let q = kq(&mut h, &mut l);
    let mut out = [KEvent::default(); 2];
    let r = h.kevent(&l, q, &[read_knote(a)], &mut out, None, 0, &mut |_| {});
    assert!(matches!(r, Ok(Outcome::Block(_))));
    assert!(write(&mut h, &mut l, g, b"xyz").is_empty());
}

/// F01 reuses the number; with the close hook the new file starts clean.
#[test]
fn reused_descriptor_starts_without_knotes() {
    let (mut h, mut l) = setup();
    let a = l.open(b"/f", O_CREAT | O_RDWR, 0o644).unwrap();
    write(&mut h, &mut l, a, b"old");
    l.lseek(a, 0, SEEK_SET).unwrap();
    let q = kq(&mut h, &mut l);
    assert_eq!(collect(&mut h, &l, q, &[read_knote(a)]).len(), 1);
    let before = h.live_knotes();

    close(&mut h, &mut l, a, true);
    assert_eq!(h.live_knotes(), before - 1);
    let g = l.open(b"/g", O_CREAT | O_RDWR, 0o644).unwrap();
    assert_eq!(g, a, "F01 gives the freed number back");
    write(&mut h, &mut l, g, b"new data");
    l.lseek(g, 0, SEEK_SET).unwrap();
    assert!(collect(&mut h, &l, q, &[]).is_empty());
    assert_eq!(h.stats.stale, 0);
    h.check().unwrap();
}

/// Negative control: a file layer that skips the close hook. The hub must
/// still not report the old knote for the new file; it finds the knote
/// stale by open-file identity (F01's description is reused here, so only
/// the layer's generation tells them apart) and counts it.
#[test]
fn missed_close_hook_is_caught_by_identity() {
    let (mut h, mut l) = setup();
    let a = l.open(b"/f", O_CREAT | O_RDWR, 0o644).unwrap();
    write(&mut h, &mut l, a, b"old");
    l.lseek(a, 0, SEEK_SET).unwrap();
    let q = kq(&mut h, &mut l);
    assert_eq!(collect(&mut h, &l, q, &[read_knote(a)]).len(), 1);

    close(&mut h, &mut l, a, false);
    let g = l.open(b"/g", O_CREAT | O_RDWR, 0o644).unwrap();
    assert_eq!(g, a);
    write(&mut h, &mut l, g, b"new data");
    l.lseek(g, 0, SEEK_SET).unwrap();
    assert!(
        collect(&mut h, &l, q, &[]).is_empty(),
        "an event for the new file came from the old knote"
    );
    assert_eq!(h.stats.stale, 1);
}

#[test]
fn descriptor_cap_and_f01_errors() {
    let (_, mut l) = setup();
    assert_eq!(l.open(b"/missing", O_RDWR, 0), Err(2), "F01's ENOENT");
    for fd in 3..=15 {
        assert_eq!(l.kqueue(), Ok(fd));
    }
    assert_eq!(l.kqueue(), Err(abi::errno::EMFILE));
    assert_eq!(l.pipe(), Err(abi::errno::EMFILE));
    // The failed calls left nothing open behind them in F01.
    assert_eq!(l.vfs().live_open_files(), 13);
}
