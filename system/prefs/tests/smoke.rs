mod common;
use common::*;
use tirol_prefs::Value;

#[test]
fn boots_and_tears_down() {
    let mut w = World::new(2);
    w.client(0, |c, p| {
        cf::set_app_value(c, p, "k", Some(Value::Int(1)), "com.example.a");
        assert!(cf::app_synchronize(c, p, "com.example.a"));
    });
    let v = w.client(1, |c, p| cf::copy_app_value(c, p, "k", "com.example.a"));
    assert_eq!(v, Some(Value::Int(1)));
    w.teardown();
}

use tirol_prefs::{plist, proto::Status, Domain, Host, User};
const APP: &str = "com.example.a";
fn app() -> Domain {
    Domain::new(APP, User::Current, Host::Any).unwrap()
}

#[test]
fn notices_refresh_cache_and_release_dead_rights() {
    let mut w = World::new(2);
    let d = app();
    w.client(1, |c, p| {
        assert_eq!(c.copy_value(p, "k", &d), Ok(None));
        c.observe(p, &d).unwrap();
        c.observe(p, &d).unwrap();
    });
    assert_eq!(w.prefs().observers(), 1);
    w.client(0, |c, p| {
        c.set_value(p, "k", Some(&Value::Int(3)), &d).unwrap()
    });
    w.client(1, |c, p| {
        assert_eq!(c.poll(p).unwrap(), vec![d.clone()]);
        assert_eq!(c.copy_value(p, "k", &d), Ok(Some(Value::Int(3))));
        assert!(c.poll(p).unwrap().is_empty());
    });
    w.kill(1);
    w.client(0, |c, p| c.set_value(p, "k", None, &d).unwrap());
    assert_eq!(w.prefs().observers(), 0);
    w.teardown();
}

#[test]
fn precedence_and_paths() {
    use Host::{Any as AllHosts, Current as H};
    use User::{Any as AllUsers, Current as U};
    let mut w = World::with(1, MemFs::default(), true);
    let g = cf::ANY_APP;
    let order = [
        (APP, U, H),
        (APP, U, AllHosts),
        (g, U, H),
        (g, U, AllHosts),
        (APP, AllUsers, H),
        (APP, AllUsers, AllHosts),
        (g, AllUsers, H),
        (g, AllUsers, AllHosts),
    ];
    w.client(0, |c, p| {
        for (i, &(a, u, h)) in order.iter().enumerate() {
            assert!(cf::set_value(
                c,
                p,
                "k",
                Some(Value::Int(i as i64)),
                a,
                u,
                h
            ));
            assert!(cf::synchronize(c, p, a, u, h));
        }
        for (i, &(a, u, h)) in order.iter().enumerate() {
            assert_eq!(
                cf::copy_app_value(c, p, "k", APP),
                Some(Value::Int(i as i64))
            );
            assert!(cf::set_value(c, p, "k", None, a, u, h));
        }
        assert_eq!(cf::copy_app_value(c, p, "k", APP), None);
        assert!(!cf::app_value_is_forced("k", APP));
    });
    for path in [
        format!("{HOME}/Library/Preferences/ByHost/{APP}.{HOST}.plist"),
        format!("{HOME}/Library/Preferences/.GlobalPreferences.plist"),
        format!("/Library/Preferences/{APP}.plist"),
    ] {
        assert!(w.fs.get(&path).is_some(), "{path}");
    }
    w.teardown();
}

#[test]
fn retry_merges_external_edits_and_tombstones() {
    let mut w = World::new(1);
    let d = app();
    let path = d.path(HOME, HOST);
    let external = plist::encode(&Value::Dict(
        [
            ("old".into(), Value::Int(1)),
            ("extra".into(), Value::Bool(true)),
        ]
        .into(),
    ));
    w.client(0, |c, p| {
        c.set_value(p, "old", None, &d).unwrap();
        c.set_value(p, "new", Some(&Value::Int(2)), &d).unwrap();
    });
    w.fs.put(&path, &external);
    w.fs.0.borrow_mut().fail_replace = 1;
    assert_eq!(w.client(0, |c, p| c.synchronize(p, &d)), Err(Status::Io));
    assert_eq!(w.fs.get(&path), Some(external));
    assert_eq!(w.prefs().dirty(&d), 2);
    w.client(0, |c, p| c.synchronize(p, &d).unwrap());
    assert_eq!(w.prefs().dirty(&d), 0);
    let fs = w.fs.clone();
    w.teardown();
    let mut restarted = World::with(1, fs, false);
    restarted.client(0, |c, p| {
        assert_eq!(c.copy_value(p, "old", &d), Ok(None));
        assert_eq!(c.copy_value(p, "extra", &d), Ok(Some(Value::Bool(true))));
        assert_eq!(c.copy_value(p, "new", &d), Ok(Some(Value::Int(2))));
    });
    restarted.teardown();
}

#[test]
fn refused_changes_leave_files_untouched() {
    let mut w = World::new(1);
    let d = app();
    let path = d.path(HOME, HOST);
    w.client(0, |c, p| {
        assert_eq!(
            c.set_value(
                p,
                "k",
                None,
                &Domain::new(APP, User::Any, Host::Any).unwrap()
            ),
            Err(Status::NotPrivileged)
        );
        assert_eq!(
            c.set_app_value(p, "k", None, "../x"),
            Err(Status::BadArguments)
        );
        assert_eq!(
            c.set_value(p, "k", Some(&Value::Data(vec![0; 5000])), &d),
            Err(Status::TooLarge)
        );
        c.set_value(p, "k", Some(&Value::Int(42)), &d).unwrap();
    });
    for (bytes, status) in [
        (b"<plist/>".as_slice(), Status::Unsupported),
        (b"bplist00", Status::Corrupt),
    ] {
        w.fs.put(&path, bytes);
        assert_eq!(w.client(0, |c, p| c.synchronize(p, &d)), Err(status));
        assert_eq!(w.fs.get(&path).unwrap(), bytes);
    }
    w.teardown();
}

#[test]
fn unknown_rpc_is_observable() {
    use tirol_mig::{codec, port::Mach, wire::*};
    let mut w = World::new(1);
    let (svc, reply) = w.endpoints[0];
    let mut buf = [0; MAX_MSG + TRAILER_SIZE];
    let n = codec::request(&mut buf, svc, reply, 7299, &NDR);
    assert_eq!(
        w.port(C0).msg(
            &mut buf,
            SEND_MSG | RCV_MSG,
            n as u32,
            (MAX_MSG + TRAILER_SIZE) as u32,
            reply,
            0
        ),
        MSG_SUCCESS
    );
    let r = codec::Request::parse(&buf);
    assert!(r.ok);
    assert_eq!(&r.body[8..12], &MIG_BAD_ID.to_le_bytes());
    assert_eq!(w.g.unsupported, ["T0 UNSUPPORTED 1 prefs_rpc"]);
    w.teardown();
}

#[test]
fn multi_chunk_domain() {
    let mut w = World::new(2);
    let d = app();
    for i in 0..16 {
        w.client(0, |c, p| {
            c.set_value(p, &i.to_string(), Some(&Value::Data(vec![i; 64])), &d)
                .unwrap()
        });
    }
    w.client(1, |c, p| {
        c.synchronize(p, &d).unwrap();
        for i in 0..16 {
            assert_eq!(
                c.copy_value(p, &i.to_string(), &d).unwrap(),
                Some(Value::Data(vec![i; 64]))
            );
        }
    });
    w.teardown();
}
