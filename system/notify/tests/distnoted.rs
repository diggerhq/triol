//! distnoted over F04 (tests/common for the stubs).
mod common;
use common::*;
use tirol_mig::wire::MIG_BAD_ID;
use tirol_notify::client::dn;
use tirol_notify::distnoted::Event;
use tirol_notify::wire::*;

fn observe(w: &mut World, c: &Client, id: u32, behavior: u32, name: &[u8], object: &[u8]) -> u32 {
    let port = w.port(c.p);
    let s = w
        .as_proc(c.p, |m| dn::add(m, &c.dn, port, id, behavior, name, object))
        .unwrap();
    assert_eq!(s, DN_OK);
    port
}

fn drain(w: &mut World, c: &Client, port: u32) -> Vec<dn::Note> {
    w.as_proc(c.p, |m| {
        let mut v = vec![];
        while let Some(n) = dn::take(m, port) {
            v.push(n);
        }
        v
    })
}

fn post(w: &mut World, c: &Client, flags: u32, name: &[u8], object: &[u8], info: &[u8]) {
    w.as_proc(c.p, |m| dn::post(m, &c.dn, flags, name, object, info))
        .unwrap();
}

fn names(v: &[dn::Note]) -> Vec<(u32, &[u8], &[u8])> {
    v.iter()
        .map(|n| (n.id, n.name.as_slice(), n.info.as_slice()))
        .collect()
}

#[test]
fn post_reaches_matching_observers_in_other_processes() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let poster = w.client();
    let pa = observe(&mut w, &a, 1, DN_HOLD, b"AppleInterfaceThemeChanged", b"");
    let pa_any = observe(&mut w, &a, 2, DN_HOLD, b"", b"");
    let pb = observe(
        &mut w,
        &b,
        1,
        DN_HOLD,
        b"AppleInterfaceThemeChanged",
        b"com.example",
    );
    post(
        &mut w,
        &poster,
        0,
        b"AppleInterfaceThemeChanged",
        b"com.example",
        b"dark",
    );
    post(
        &mut w,
        &poster,
        0,
        b"AppleInterfaceThemeChanged",
        b"other",
        b"light",
    );
    post(&mut w, &poster, 0, b"SomethingElse", b"", b"");
    let got = drain(&mut w, &a, pa);
    assert_eq!(
        names(&got),
        vec![
            (1, &b"AppleInterfaceThemeChanged"[..], &b"dark"[..]),
            (1, b"AppleInterfaceThemeChanged", b"light")
        ]
    );
    assert_eq!(got[0].object, b"com.example");
    assert_eq!(drain(&mut w, &a, pa_any).len(), 3);
    // Object filter: only the post with object com.example.
    assert_eq!(
        names(&drain(&mut w, &b, pb)),
        vec![(1, &b"AppleInterfaceThemeChanged"[..], &b"dark"[..])]
    );
    w.audit();
}

/// Negative control: a post to a name no observer asked for reaches nobody and is
/// recorded as matching zero observers.
#[test]
fn post_to_unobserved_name_is_caught() {
    let mut w = World::new();
    let a = w.client();
    let poster = w.client();
    let pa = observe(&mut w, &a, 1, DN_HOLD, b"Observed", b"");
    post(&mut w, &poster, 0, b"NobodyListens", b"", b"");
    assert!(drain(&mut w, &a, pa).is_empty());
    assert!(w.sys.dn.1.events.contains(&Event::Posted {
        pid: poster.pid,
        matched: 0
    }));
}

#[test]
fn suspension_behaviours() {
    let mut w = World::new();
    let a = w.client();
    let poster = w.client();
    let drop = observe(&mut w, &a, 1, DN_DROP, b"N", b"");
    let coalesce = observe(&mut w, &a, 2, DN_COALESCE, b"N", b"");
    let hold = observe(&mut w, &a, 3, DN_HOLD, b"N", b"");
    let now = observe(&mut w, &a, 4, DN_DELIVER_IMMEDIATELY, b"N", b"");
    let s = w
        .as_proc(a.p, |m| dn::set_suspended(m, &a.dn, true))
        .unwrap();
    assert_eq!(s, DN_OK);
    post(&mut w, &poster, 0, b"N", b"", b"1");
    post(&mut w, &poster, 0, b"N", b"", b"2");
    // Delivered at once despite suspension.
    assert_eq!(drain(&mut w, &a, now).len(), 2);
    assert!(drain(&mut w, &a, hold).is_empty());
    // NSNotificationDeliverImmediately overrides suspension for every behaviour.
    post(&mut w, &poster, DN_POST_IMMEDIATE, b"N", b"", b"urgent");
    assert_eq!(
        names(&drain(&mut w, &a, drop)),
        vec![(1, &b"N"[..], &b"urgent"[..])]
    );
    assert_eq!(drain(&mut w, &a, coalesce).len(), 1);
    assert_eq!(drain(&mut w, &a, hold).len(), 1);
    assert_eq!(drain(&mut w, &a, now).len(), 1);

    w.as_proc(a.p, |m| dn::set_suspended(m, &a.dn, false))
        .unwrap();
    assert!(drain(&mut w, &a, drop).is_empty());
    assert_eq!(
        names(&drain(&mut w, &a, coalesce)),
        vec![(2, &b"N"[..], &b"2"[..])]
    );
    assert_eq!(
        names(&drain(&mut w, &a, hold)),
        vec![(3, &b"N"[..], &b"1"[..]), (3, b"N", b"2")]
    );
    assert!(drain(&mut w, &a, now).is_empty());
    assert!(w.sys.dn.1.held.is_empty());
}

#[test]
fn observer_ids_are_per_process_and_removal_works() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let pa = observe(&mut w, &a, 1, DN_HOLD, b"N", b"");
    let port = w.port(a.p);
    let s = w
        .as_proc(a.p, |m| dn::add(m, &a.dn, port, 1, DN_HOLD, b"N", b""))
        .unwrap();
    assert_eq!(s, DN_EXISTS);
    let pb = observe(&mut w, &b, 1, DN_HOLD, b"N", b"");
    assert_eq!(
        w.as_proc(b.p, |m| dn::remove(m, &b.dn, 2)).unwrap(),
        DN_NOT_FOUND
    );
    assert_eq!(w.as_proc(a.p, |m| dn::remove(m, &a.dn, 1)).unwrap(), DN_OK);
    post(&mut w, &b, 0, b"N", b"", b"");
    assert!(drain(&mut w, &a, pa).is_empty());
    assert_eq!(drain(&mut w, &b, pb).len(), 1);
    // Bad behaviour value is refused and its port right released.
    let names0 = w.g.names(w.sys.dn.0);
    let s = w
        .as_proc(a.p, |m| dn::add(m, &a.dn, port, 5, 9, b"N", b""))
        .unwrap();
    assert_eq!(s, DN_BAD_REQUEST);
    assert_eq!(w.g.names(w.sys.dn.0), names0);
    w.audit();
}

#[test]
fn dead_observer_is_dropped_and_unknown_ids_trap() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    observe(&mut w, &a, 1, DN_HOLD, b"N", b"");
    w.kill(&a);
    post(&mut w, &b, 0, b"N", b"", b"");
    assert!(w.sys.dn.1.observers.is_empty());
    let r = w.as_proc(b.p, |m| b.dn.rpc(m, 7199, &[], |_| {}).map(|_| ()));
    assert_eq!(r.err(), Some(i64::from(MIG_BAD_ID)));
    assert_eq!(w.g.unsupported, vec!["dn_msgid_7199".to_string()]);
    w.audit();
}
