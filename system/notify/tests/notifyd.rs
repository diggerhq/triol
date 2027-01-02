//! notifyd over F04, with the launchd stub and the sender stub (tests/common).
mod common;
use common::*;
use tirol_mig::wire::MIG_BAD_ID;
use tirol_notify::client::notify;
use tirol_notify::notifyd::Event;
use tirol_notify::wire::*;

const NAME: &[u8] = b"com.example.y03.changed";

/// Register `c` for `name` with port delivery on a new port; returns the port.
fn watch(w: &mut World, c: &Client, name: &[u8], token: i32) -> u32 {
    let port = w.port(c.p);
    w.as_proc(c.p, |m| notify::register_port(m, &c.nd, name, token, port))
        .unwrap();
    port
}

fn drain(w: &mut World, c: &Client, port: u32) -> Vec<i32> {
    w.as_proc(c.p, |m| {
        let mut v = vec![];
        while let Some(t) = notify::take(m, port) {
            v.push(t);
        }
        v
    })
}

fn delivered(w: &World) -> usize {
    let nd = &w.sys.nd.1;
    nd.events
        .iter()
        .filter(|e| matches!(e, Event::Delivered { .. }))
        .count()
}

#[test]
fn checkin_reports_version_and_server_pid() {
    let mut w = World::new();
    let a = w.client();
    let (v, pid, s) = w.as_proc(a.p, |m| notify::checkin(m, &a.nd)).unwrap();
    assert_eq!((v, s), (NOTIFY_IPC_VERSION, NOTIFY_STATUS_OK));
    assert_eq!(pid, pid_of(w.sys.nd.0));
}

/// Brief, positive: notify_post reaches registered tokens in two processes.
#[test]
fn post_reaches_registered_tokens_in_two_processes() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let poster = w.client();
    let pa = watch(&mut w, &a, NAME, 7);
    let pb = watch(&mut w, &b, NAME, 41);
    // A token for a different name in `a` must not fire.
    let other = watch(&mut w, &a, b"com.example.y03.other", 8);

    let (nid, status) = w
        .as_proc(poster.p, |m| notify::post(m, &poster.nd, NAME))
        .unwrap();
    assert_eq!(status, NOTIFY_STATUS_OK);
    assert_ne!(nid, NAME_ID_NONE);

    assert_eq!(drain(&mut w, &a, pa), vec![7]);
    assert_eq!(drain(&mut w, &b, pb), vec![41]);
    assert_eq!(drain(&mut w, &a, other), Vec::<i32>::new());
    // The registrations were made by the processes that sent them (sender stub).
    let regs: Vec<(u32, i32)> = w
        .sys
        .nd
        .1
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Registered { pid, token, .. } => Some((*pid, *token)),
            _ => None,
        })
        .collect();
    assert_eq!(regs, vec![(a.pid, 7), (b.pid, 41), (a.pid, 8)]);

    // Posting again by name id (post_3) and asynchronously by name (post_4).
    w.as_proc(poster.p, |m| notify::post_nid(m, &poster.nd, nid))
        .unwrap();
    w.as_proc(poster.p, |m| notify::post_async(m, &poster.nd, NAME))
        .unwrap();
    assert_eq!(drain(&mut w, &a, pa), vec![7, 7]);
    assert_eq!(drain(&mut w, &b, pb), vec![41, 41]);
    w.audit();
}

/// Brief, negative control: a post to a name nobody registered is caught (NO_NID, no
/// delivery anywhere), and does not create the name.
#[test]
fn post_to_unregistered_name_is_caught() {
    let mut w = World::new();
    let a = w.client();
    let poster = w.client();
    let pa = watch(&mut w, &a, NAME, 1);
    let before = delivered(&w);
    let (nid, status) = w
        .as_proc(poster.p, |m| {
            notify::post(m, &poster.nd, b"com.example.y03.nobody")
        })
        .unwrap();
    assert_eq!(status, NOTIFY_STATUS_NO_NID);
    assert_eq!(nid, NAME_ID_NONE);
    assert_eq!(delivered(&w), before);
    assert_eq!(drain(&mut w, &a, pa), Vec::<i32>::new());
    assert!(w.sys.nd.1.events.contains(&Event::Posted {
        pid: poster.pid,
        nid: NAME_ID_NONE,
        status: NOTIFY_STATUS_NO_NID
    }));
    assert!(!w
        .sys
        .nd
        .1
        .names
        .iter()
        .any(|n| n.name == b"com.example.y03.nobody"));
    // A post to the same prefix or a longer name is not a match either.
    let (_, s) = w
        .as_proc(poster.p, |m| {
            notify::post(m, &poster.nd, b"com.example.y03.changed.x")
        })
        .unwrap();
    assert_eq!(s, NOTIFY_STATUS_NO_NID);
    assert_eq!(drain(&mut w, &a, pa), Vec::<i32>::new());
}

#[test]
fn check_tokens_report_first_check_then_changes() {
    let mut w = World::new();
    let a = w.client();
    let (size, slot, nid, s) = w
        .as_proc(a.p, |m| notify::register_check(m, &a.nd, NAME, 3))
        .unwrap();
    assert_eq!((size, slot, s), (0, u32::MAX, NOTIFY_STATUS_OK));
    assert_ne!(nid, NAME_ID_NONE);
    let check = |w: &mut World| w.as_proc(a.p, |m| notify::check(m, &a.nd, 3)).unwrap();
    assert_eq!(check(&mut w), (true, NOTIFY_STATUS_OK));
    assert_eq!(check(&mut w), (false, NOTIFY_STATUS_OK));
    w.as_proc(a.p, |m| notify::post(m, &a.nd, NAME)).unwrap();
    assert_eq!(check(&mut w), (true, NOTIFY_STATUS_OK));
    assert_eq!(check(&mut w), (false, NOTIFY_STATUS_OK));
    // Negative: a token this process never registered.
    let r = w.as_proc(a.p, |m| notify::check(m, &a.nd, 99)).unwrap();
    assert_eq!(r, (false, NOTIFY_STATUS_INVALID_TOKEN));
}

#[test]
fn tokens_are_per_process() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    w.as_proc(a.p, |m| notify::register_check(m, &a.nd, NAME, 5))
        .unwrap();
    // `b` cannot check, read or cancel `a`'s token 5.
    let r = w.as_proc(b.p, |m| notify::check(m, &b.nd, 5)).unwrap();
    assert_eq!(r.1, NOTIFY_STATUS_INVALID_TOKEN);
    w.as_proc(b.p, |m| notify::cancel(m, &b.nd, 5)).unwrap();
    let r = w.as_proc(a.p, |m| notify::check(m, &a.nd, 5)).unwrap();
    assert_eq!(r, (true, NOTIFY_STATUS_OK));
    // The same token number in another process is a separate registration.
    w.as_proc(b.p, |m| notify::register_check(m, &b.nd, NAME, 5))
        .unwrap();
    assert_eq!(w.sys.nd.1.clients.len(), 2);
    // A duplicate token in one process is refused.
    let (.., s) = w
        .as_proc(a.p, |m| notify::register_check(m, &a.nd, b"x", 5))
        .unwrap();
    assert_eq!(s, NOTIFY_STATUS_INVALID_TOKEN);
}

#[test]
fn state_is_shared_per_name_and_freed_with_last_token() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    w.as_proc(a.p, |m| notify::register_plain(m, &a.nd, NAME, 1))
        .unwrap();
    w.as_proc(b.p, |m| notify::register_plain(m, &b.nd, NAME, 2))
        .unwrap();
    let (nid, s) = w
        .as_proc(a.p, |m| {
            notify::set_state(m, &a.nd, 1, 0xfeed_beef_0000_0001)
        })
        .unwrap();
    assert_eq!(s, NOTIFY_STATUS_OK);
    let (st, nid_b, s) = w.as_proc(b.p, |m| notify::get_state(m, &b.nd, 2)).unwrap();
    assert_eq!(
        (st, nid_b, s),
        (0xfeed_beef_0000_0001, nid, NOTIFY_STATUS_OK)
    );
    w.as_proc(a.p, |m| notify::cancel(m, &a.nd, 1)).unwrap();
    w.as_proc(b.p, |m| notify::cancel(m, &b.nd, 2)).unwrap();
    assert!(w.sys.nd.1.names.is_empty());
    w.as_proc(a.p, |m| notify::register_plain(m, &a.nd, NAME, 1))
        .unwrap();
    let (st, nid2, _) = w.as_proc(a.p, |m| notify::get_state(m, &a.nd, 1)).unwrap();
    assert_eq!(st, 0);
    assert_ne!(nid2, nid, "a recreated name gets a new id");
}

#[test]
fn suspend_coalesces_posts_into_one_delivery_on_resume() {
    let mut w = World::new();
    let a = w.client();
    let poster = w.client();
    let pa = watch(&mut w, &a, NAME, 9);
    let s = w
        .as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, true))
        .unwrap();
    assert_eq!(s, NOTIFY_STATUS_OK);
    // Suspension is counted.
    w.as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, true))
        .unwrap();
    for _ in 0..3 {
        w.as_proc(poster.p, |m| notify::post(m, &poster.nd, NAME))
            .unwrap();
    }
    assert_eq!(drain(&mut w, &a, pa), Vec::<i32>::new());
    w.as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, false))
        .unwrap();
    assert_eq!(
        drain(&mut w, &a, pa),
        Vec::<i32>::new(),
        "still suspended once"
    );
    w.as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, false))
        .unwrap();
    assert_eq!(drain(&mut w, &a, pa), vec![9]);
    // Resume with nothing pending delivers nothing.
    w.as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, true))
        .unwrap();
    w.as_proc(a.p, |m| notify::suspend(m, &a.nd, 9, false))
        .unwrap();
    assert_eq!(drain(&mut w, &a, pa), Vec::<i32>::new());
}

#[test]
fn cancelled_token_gets_nothing_and_its_port_right_is_released() {
    let mut w = World::new();
    let a = w.client();
    let poster = w.client();
    let names0 = w.g.names(w.sys.nd.0);
    let pa = watch(&mut w, &a, NAME, 4);
    assert_eq!(w.g.names(w.sys.nd.0), names0 + 1);
    w.as_proc(a.p, |m| notify::cancel(m, &a.nd, 4)).unwrap();
    assert_eq!(w.g.names(w.sys.nd.0), names0);
    let (_, s) = w
        .as_proc(poster.p, |m| notify::post(m, &poster.nd, NAME))
        .unwrap();
    assert_eq!(s, NOTIFY_STATUS_NO_NID);
    assert_eq!(drain(&mut w, &a, pa), Vec::<i32>::new());
    w.audit();
}

#[test]
fn registration_of_a_dead_process_is_dropped_on_delivery() {
    let mut w = World::new();
    let a = w.client();
    let b = w.client();
    let poster = w.client();
    watch(&mut w, &a, NAME, 1);
    let pb = watch(&mut w, &b, NAME, 2);
    let names0 = w.g.names(w.sys.nd.0);
    w.kill(&a);
    w.as_proc(poster.p, |m| notify::post(m, &poster.nd, NAME))
        .unwrap();
    assert_eq!(drain(&mut w, &b, pb), vec![2]);
    assert_eq!(w.sys.nd.1.clients.len(), 1);
    assert_eq!(w.g.names(w.sys.nd.0), names0 - 1);
    w.audit();
}

/// Unimplemented entry points trap as T0 UNSUPPORTED and answer MIG_BAD_ID.
#[test]
fn unimplemented_routines_are_t0_unsupported() {
    let mut w = World::new();
    let a = w.client();
    // _notify_server_register_signal_2 (1013) and dump (1024): known, not implemented.
    let r = w.as_proc(a.p, |m| a.nd.rpc(m, 1024, &[], |w| w.u32(0)).map(|_| ()));
    assert_eq!(r.err(), Some(i64::from(MIG_BAD_ID)));
    w.as_proc(a.p, |m| {
        a.nd.fire(m, 1013, &[], |w| {
            w.cstr(NAME);
            w.u32(1);
            w.u32(15);
        })
    })
    .unwrap();
    // An id outside the subsystem.
    let r = w.as_proc(a.p, |m| a.nd.rpc(m, 4242, &[], |_| {}).map(|_| ()));
    assert_eq!(r.err(), Some(i64::from(MIG_BAD_ID)));
    assert_eq!(
        w.g.unsupported,
        vec![
            "notify_dump".to_string(),
            "notify_register_signal_2".into(),
            "notify_msgid_4242".into()
        ]
    );
    // The server keeps working.
    let (v, ..) = w.as_proc(a.p, |m| notify::checkin(m, &a.nd)).unwrap();
    assert_eq!(v, NOTIFY_IPC_VERSION);
    w.audit();
}

#[test]
fn malformed_requests_are_refused_without_leaks() {
    let mut w = World::new();
    let a = w.client();
    let names0 = w.g.names(w.sys.nd.0);
    // post_2 with an unterminated name (count 4, no NUL).
    let r = w.as_proc(a.p, |m| {
        a.nd.rpc(m, N_POST_2, &[], |w| {
            w.u32(0);
            w.u32(4);
            w.bytes(b"abcd");
            w.u32(0);
        })
        .map(|_| ())
    });
    assert_eq!(r.err(), Some(i64::from(tirol_mig::wire::MIG_BAD_ARGUMENTS)));
    // register_mach_port_2 without its port descriptor.
    w.as_proc(a.p, |m| {
        a.nd.fire(m, N_REGISTER_MACH_PORT_2, &[], |w| {
            w.cstr(NAME);
            w.u32(1);
        })
    })
    .unwrap();
    assert!(w.sys.nd.1.clients.is_empty());
    // A name longer than 512 bytes.
    let long = vec![b'a'; 600];
    let r = w.as_proc(a.p, |m| notify::post(m, &a.nd, &long));
    assert!(r.is_err());
    assert_eq!(w.g.names(w.sys.nd.0), names0);
    w.audit();
}
