//! Two outstanding SYNCs on the real service queue before either can complete.
mod common;
use common::*;
use std::collections::BTreeMap;
use tirol_mig::{codec, port::Mach, wire::*};
use tirol_prefs::{
    plist,
    proto::{R, SYNC, W},
    Domain, Host, User, Value,
};

#[test]
fn overlapping_sync() {
    let mut w = World::new(2);
    let d = Domain::new("org.tirol.test", User::Current, Host::Any).unwrap();
    let mut expected = BTreeMap::new();
    let mut body = W::ndr();
    body.domain(&d);
    let body = body.finish(0).unwrap();
    for round in 0..64 {
        let order = [round % 2, 1 - round % 2];
        for i in order {
            let key = format!("client{i}");
            let v = Value::Int((round * 2 + i) as i64);
            w.client(i, |c, p| {
                c.set_value(p, &key, Some(&v), &d).unwrap();
                c.set_value(p, "shared", Some(&v), &d).unwrap();
            });
            expected.insert(key, v.clone());
            expected.insert("shared".into(), v);
        }
        let mut buf = [0; MAX_MSG + TRAILER_SIZE];
        for i in [1, 0] {
            let (svc, reply) = w.endpoints[i];
            let n = codec::request(&mut buf, svc, reply, SYNC, &body);
            assert_eq!(
                w.port(C0 + i)
                    .msg(&mut buf, SEND_MSG | SEND_TIMEOUT, n as u32, 0, 0, 0),
                MSG_SUCCESS
            );
        }
        w.idle();
        let disk = w.fs.get(&d.path(HOME, HOST)).unwrap();
        assert_eq!(
            plist::decode(&disk).unwrap(),
            Value::Dict(expected.clone()),
            "lost write in round {round}"
        );

        for i in order {
            let reply = w.endpoints[i].1;
            assert_eq!(
                w.port(C0 + i).msg(
                    &mut buf,
                    RCV_MSG | RCV_TIMEOUT,
                    0,
                    (MAX_MSG + TRAILER_SIZE) as u32,
                    reply,
                    0
                ),
                MSG_SUCCESS
            );
            let msg = codec::Request::parse(&buf);
            assert!(msg.ok && msg.id == SYNC + REPLY_ID_DELTA);
            let mut r = R::new(msg.body);
            assert!(r.ndr());
            assert_eq!(r.u32(), Some(0));
            assert_eq!(r.u64(), Some((round * 4 + 5) as u64));
        }
        for i in order {
            w.client(i, |c, p| {
                c.synchronize(p, &d).unwrap();
                for (k, v) in &expected {
                    assert_eq!(c.copy_value(p, k, &d).unwrap().as_ref(), Some(v));
                }
            });
        }
        w.audit();
    }
    w.teardown();
}
