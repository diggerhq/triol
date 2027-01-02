//! XPC over F04's trap layer, with F05's bootstrap server standing in for Y01 launchd
//! (host stand-in for the guest; not a guest run).
//!
//! Tasks: 0 = launchd stand-in, 1 = the app, 2 = the app's bundled XPC service,
//! 3 = a fileport stand-in (kernel-side file table; Tirol has no fileports yet).
mod common;
use common::*;
use tirol_mig::bootstrap::Server;
use tirol_mig::port::{self, Mach};
use tirol_xpc::conn::Pending;
use tirol_xpc::object::Dict;
use tirol_xpc::service::{self, BundleInfo, Fileports, MainErr, XpcMain};
use tirol_xpc::{Connection, Event, Listener, Object, XpcError};

const LAUNCHD: usize = 0;
const APP: usize = 1;
const SVC: usize = 2;
const FILES: usize = 3;
const ECHO: &[u8] = b"org.tirol.app.echo";

/// STUB (Y01): the XPC services the app bundle declares (Contents/XPCServices/*.xpc,
/// each Info.plist's CFBundleIdentifier). Y01 launchd reads these from the bundle; here
/// the list is fixed and only these names are registered.
const DECLARED: &[&[u8]] = &[ECHO];

struct World {
    g: Guest,
    srv: Option<Server>,
    /// Bootstrap send right per task.
    bp: Vec<u32>,
    /// MIG reply port per task (made on first use).
    mig: Vec<u32>,
    files: Files,
}

impl World {
    fn new() -> World {
        let mut g = Guest::new(4);
        let mut p = Port::new(&mut g, LAUNCHD);
        let bport = p.reply_port();
        let mut srv = Server::new(bport);
        for name in DECLARED {
            port::add_service(&mut p, &mut srv, name).unwrap();
        }
        let mut bp = vec![0];
        for t in [APP, SVC, FILES] {
            bp.push(g.ipc.insert_send(g.id(LAUNCHD), bport, g.id(t)).unwrap());
        }
        g.audit();
        World {
            g,
            srv: Some(srv),
            bp,
            mig: vec![0; 4],
            files: Files::default(),
        }
    }

    /// Run `f` as task `t` (launchd answers when `t` blocks in an RPC).
    fn as_task<R>(&mut self, t: usize, f: impl FnOnce(&mut Port, u32, u32, &mut Files) -> R) -> R {
        let mut srv = self.srv.take().unwrap();
        let bp = self.bp[t];
        let r = {
            let mut p = Port::new(&mut self.g, t);
            if self.mig[t] == 0 {
                self.mig[t] = p.reply_port();
            }
            p.on_block = Some((&mut srv, LAUNCHD));
            f(&mut p, bp, self.mig[t], &mut self.files)
        };
        self.srv = Some(srv);
        r
    }

    fn teardown(mut self) {
        let mut srv = self.srv.take().unwrap();
        port::shutdown(&mut Port::new(&mut self.g, LAUNCHD), &mut srv);
        self.g.audit();
        for t in 0..4 {
            let id = self.g.id(t);
            self.g.ipc.destroy_task(id);
            self.g.audit();
        }
        assert_eq!(self.g.ipc.live_ports(), 0, "ports leaked");
        assert_eq!(self.g.ipc.live_kmsgs(), 0, "messages leaked");
    }
}

/// STUB (kernel fileports): fds are indexes into a per-task table of file ids; a
/// fileport is a send right to a port the FILES task holds, one per open file. Making
/// an fd from a right moves a copy of it into FILES, where it lands on that file's name.
#[derive(Default)]
struct Files {
    /// (task, fd) -> file id
    fds: Vec<(usize, i32, u32)>,
    /// file id -> receive right in FILES
    ports: Vec<(u32, u32)>,
}

impl Files {
    fn open(&mut self, task: usize, file: u32) -> i32 {
        let fd = 3 + self.fds.iter().filter(|e| e.0 == task).count() as i32;
        self.fds.push((task, fd, file));
        fd
    }
    fn file(&self, task: usize, fd: i32) -> Option<u32> {
        self.fds
            .iter()
            .find(|e| e.0 == task && e.1 == fd)
            .map(|e| e.2)
    }
}

impl<'a> Fileports<Port<'a>> for Files {
    fn make_port(&mut self, m: &mut Port<'a>, fd: i32) -> Option<u32> {
        let file = self.file(m.p, fd)?;
        let fid = m.g.id(FILES);
        let name = match self.ports.iter().find(|e| e.0 == file) {
            Some(e) => e.1,
            None => {
                let n = m.g.ipc.alloc_receive(fid)?;
                self.ports.push((file, n));
                n
            }
        };
        let to = m.g.id(m.p);
        m.g.ipc.insert_send(fid, name, to)
    }
    fn make_fd(&mut self, m: &mut Port<'a>, port: u32) -> Option<i32> {
        let (from, fid) = (m.g.id(m.p), m.g.id(FILES));
        let n = m.g.ipc.insert_send(from, port, fid)?;
        m.g.ipc.deallocate(fid, n);
        let file = self.ports.iter().find(|e| e.1 == n)?.0;
        Some(self.open(m.p, file))
    }
}

fn info(id: &[u8]) -> BundleInfo<'_> {
    BundleInfo {
        package_type: b"XPC!",
        identifier: id,
    }
}

/// The service's handler: echo requests with `n + 1`, report fds by file id, and hand
/// out an anonymous endpoint on request.
fn echo_handler(
    files: &mut Files,
    anon: Option<u32>,
) -> impl FnMut(&mut Port, &mut Connection, Event) + '_ {
    move |m, c, ev| {
        let Event::Message(mut msg) = ev else { return };
        let mut out = Dict::new().with(b"seen", Object::Bool(true));
        if let Some(n) = msg.dict.int64(b"n") {
            out.set(b"n", Object::Int64(n + 1));
        }
        if let Some(s) = msg.dict.string(b"s") {
            out.set(b"s", Object::string(s));
        }
        if let Some(Object::Data(d)) = msg.dict.get(b"data") {
            out.set(b"data", Object::Data(d.clone()));
        }
        if let Some(fd) = service::dup_fd(m, files, &msg.dict, b"fd") {
            out.set(
                b"fd_file",
                Object::Int64(i64::from(files.file(m.p, fd).unwrap())),
            );
        }
        if msg.dict.string(b"op") == Some(b"endpoint") {
            out.set(b"ep", Object::Endpoint(anon.unwrap()));
        }
        service::release_dict(m, &msg.dict);
        if msg.reply != 0 {
            c.reply(m, &mut msg, &out).unwrap();
        } else {
            c.send(m, 0, 0, &out).unwrap();
        }
    }
}

#[test]
fn named_service_echo_and_fd() {
    let mut w = World::new();
    let before = (w.g.names(APP), w.g.names(SVC));
    let mut main = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &info(ECHO)))
        .unwrap();
    let mut c = Connection::mach_service(ECHO);
    w.as_task(APP, |m, bp, r, _| c.activate(m, bp, r));
    assert!(!c.is_invalid());

    // Request/reply with every inline type the handler echoes.
    let req = Dict::new()
        .with(b"n", Object::Int64(41))
        .with(b"s", Object::string(b"hello"))
        .with(b"data", Object::Data(vec![1, 2, 3, 4, 5]));
    let p = w
        .as_task(APP, |m, bp, r, _| c.send_with_reply(m, bp, r, &req))
        .unwrap();
    let served = w.as_task(SVC, |m, _, _, f| main.step(m, echo_handler(f, None)));
    assert_eq!(served, 1);
    assert_eq!(main.peers.len(), 1);
    let rep = w
        .as_task(APP, |m, _, _, _| wait_pending(&mut c, m, &p))
        .unwrap();
    assert_eq!(rep.int64(b"n"), Some(42));
    assert_eq!(rep.string(b"s"), Some(&b"hello"[..]));
    assert_eq!(rep.get(b"data"), Some(&Object::Data(vec![1, 2, 3, 4, 5])));

    // An fd: the service opens the same file (id 77) under its own descriptor.
    let fd = w.files.open(APP, 77);
    let obj = w
        .as_task(APP, |m, _, _, f| service::fd_create(m, f, fd))
        .unwrap();
    let req = Dict::new().with(b"fd", obj.clone());
    let p = w
        .as_task(APP, |m, bp, r, _| c.send_with_reply(m, bp, r, &req))
        .unwrap();
    // The message copied the fileport; the app drops its own (xpc_release of the fd object).
    w.as_task(APP, |m, _, _, _| service::release_dict(m, &req));
    w.as_task(SVC, |m, _, _, f| main.step(m, echo_handler(f, None)));
    let rep = w
        .as_task(APP, |m, _, _, _| wait_pending(&mut c, m, &p))
        .unwrap();
    assert_eq!(rep.int64(b"fd_file"), Some(77));
    let svc_fd = w.files.fds.iter().find(|e| e.0 == SVC).unwrap();
    assert_eq!(svc_fd.2, 77);

    // A one-way message, answered with a message on the connection.
    let msg = Dict::new().with(b"n", Object::Int64(1));
    w.as_task(APP, |m, bp, r, _| c.send(m, bp, r, &msg))
        .unwrap();
    w.as_task(SVC, |m, _, _, f| main.step(m, echo_handler(f, None)));
    match w.as_task(APP, |m, _, _, _| c.poll(m)) {
        Some(Event::Message(m)) => assert_eq!(m.dict.int64(b"n"), Some(2)),
        other => panic!("{other:?}"),
    }

    // Client cancels: the service peer sees INVALID and is dropped.
    w.as_task(APP, |m, _, _, _| c.cancel(m));
    let mut errs = vec![];
    w.as_task(SVC, |m, _, _, _| {
        main.step(m, |_, _, ev| {
            if let Event::Error(e) = ev {
                errs.push(e)
            }
        })
    });
    assert_eq!(errs, vec![XpcError::ConnectionInvalid]);
    assert!(main.peers.is_empty());
    assert!(matches!(
        w.as_task(APP, |m, _, _, _| c.poll(m)),
        Some(Event::Error(XpcError::ConnectionInvalid))
    ));
    w.g.audit();
    // The app is back to its bootstrap right + MIG reply port; the service holds its
    // listener on top of that.
    assert_eq!(w.g.names(APP), before.0 + 1, "app leaked a right");
    assert_eq!(w.g.names(SVC), before.1 + 2, "service leaked a right");
    w.teardown();
}

#[test]
fn undeclared_service_is_connection_invalid() {
    let mut w = World::new();
    let before = w.g.names(APP);
    let mut c = Connection::mach_service(b"org.tirol.app.undeclared");
    w.as_task(APP, |m, bp, r, _| c.activate(m, bp, r));
    assert!(c.is_invalid());
    match w.as_task(APP, |m, _, _, _| c.poll(m)) {
        Some(Event::Error(XpcError::ConnectionInvalid)) => {}
        other => panic!("{other:?}"),
    }
    let d = Dict::new().with(b"n", Object::Int64(1));
    assert_eq!(
        w.as_task(APP, |m, bp, r, _| c.send(m, bp, r, &d)),
        Err(XpcError::ConnectionInvalid)
    );
    // Nothing but the MIG reply port was added.
    assert_eq!(w.g.names(APP), before + 1);
    // A service may not check in under a name the bundle does not declare either.
    let e = w
        .as_task(SVC, |m, bp, r, _| {
            XpcMain::start(m, bp, r, &info(b"org.tirol.app.undeclared"))
        })
        .unwrap_err();
    assert_eq!(
        e,
        MainErr::CheckIn(tirol_mig::wire::BOOTSTRAP_UNKNOWN_SERVICE)
    );
    w.teardown();
}

#[test]
fn xpc_main_refuses_non_service_bundle() {
    let mut w = World::new();
    let bad = BundleInfo {
        package_type: b"APPL",
        identifier: ECHO,
    };
    let e = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &bad))
        .unwrap_err();
    assert_eq!(e, MainErr::NotXpcService);
    let e = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &info(b"")))
        .unwrap_err();
    assert_eq!(e, MainErr::NoIdentifier);
    w.teardown();
}

#[test]
fn anonymous_listener_via_endpoint() {
    let mut w = World::new();
    let mut main = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &info(ECHO)))
        .unwrap();
    let mut anon = w.as_task(SVC, |m, _, _, _| Listener::anonymous(m)).unwrap();
    let Object::Endpoint(anon_port) = anon.endpoint().unwrap() else {
        unreachable!()
    };
    let mut c = Connection::mach_service(ECHO);
    w.as_task(APP, |m, bp, r, _| c.activate(m, bp, r));
    let req = Dict::new().with(b"op", Object::string(b"endpoint"));
    let p = w
        .as_task(APP, |m, bp, r, _| c.send_with_reply(m, bp, r, &req))
        .unwrap();
    w.as_task(SVC, |m, _, _, f| {
        main.step(m, echo_handler(f, Some(anon_port)))
    });
    let mut rep = w
        .as_task(APP, |m, _, _, _| wait_pending(&mut c, m, &p))
        .unwrap();
    let Some(Object::Endpoint(ep)) = rep.remove(b"ep") else {
        panic!("no endpoint")
    };
    // Ask again: the second copy lands on the same name (two user references).
    let p = w
        .as_task(APP, |m, bp, r, _| c.send_with_reply(m, bp, r, &req))
        .unwrap();
    w.as_task(SVC, |m, _, _, f| {
        main.step(m, echo_handler(f, Some(anon_port)))
    });
    let mut rep = w
        .as_task(APP, |m, _, _, _| wait_pending(&mut c, m, &p))
        .unwrap();
    assert_eq!(rep.remove(b"ep"), Some(Object::Endpoint(ep)));

    // Connect to the anonymous listener and talk to the peer it accepts.
    let mut ac = Connection::from_endpoint(ep);
    w.as_task(APP, |m, bp, r, _| ac.activate(m, bp, r));
    let d = Dict::new().with(b"n", Object::Int64(9));
    let p = w
        .as_task(APP, |m, bp, r, _| ac.send_with_reply(m, bp, r, &d))
        .unwrap();
    let mut peer = w
        .as_task(SVC, |m, _, _, _| anon.accept(m))
        .expect("check-in");
    w.as_task(SVC, |m, _, _, f| {
        let mut h = echo_handler(f, None);
        while let Some(ev) = peer.poll(m) {
            h(m, &mut peer, ev);
        }
    });
    let rep = w
        .as_task(APP, |m, _, _, _| wait_pending(&mut ac, m, &p))
        .unwrap();
    assert_eq!(rep.int64(b"n"), Some(10));

    // The service's peer goes away: the app's endpoint connection is INVALID (not
    // interrupted: nothing can be looked up again).
    w.as_task(SVC, |m, _, _, _| peer.cancel(m));
    let d = Dict::new();
    assert_eq!(
        w.as_task(APP, |m, bp, r, _| ac.send(m, bp, r, &d)),
        Err(XpcError::ConnectionInvalid)
    );
    // Cancelling the listener kills its endpoint: a new client is INVALID at activation.
    w.as_task(SVC, |m, _, _, _| anon.cancel(m));
    let mut late = Connection::from_endpoint(ep);
    w.as_task(APP, |m, bp, r, _| late.activate(m, bp, r));
    assert!(late.is_invalid());

    for x in [&mut c, &mut ac, &mut late] {
        w.as_task(APP, |m, _, _, _| x.cancel(m));
    }
    w.teardown();
}

/// The reply is already queued when this is called (the service ran in between).
fn wait_pending(c: &mut Connection, m: &mut Port, p: &Pending) -> Result<Dict, XpcError> {
    c.poll_reply(m, p).expect("reply queued")
}

#[test]
fn service_death_interrupts_named_connection() {
    let mut w = World::new();
    let mut main = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &info(ECHO)))
        .unwrap();
    let mut c = Connection::mach_service(ECHO);
    w.as_task(APP, |m, bp, r, _| c.activate(m, bp, r));
    let d = Dict::new().with(b"n", Object::Int64(1));
    w.as_task(APP, |m, bp, r, _| c.send(m, bp, r, &d)).unwrap();
    w.as_task(SVC, |m, _, _, f| main.step(m, echo_handler(f, None)));
    assert!(matches!(
        w.as_task(APP, |m, _, _, _| c.poll(m)),
        Some(Event::Message(_))
    ));
    // The service drops the peer.
    let mut peer = main.peers.pop().unwrap();
    w.as_task(SVC, |m, _, _, _| peer.cancel(m));
    match w.as_task(APP, |m, _, _, _| c.poll(m)) {
        Some(Event::Error(XpcError::ConnectionInterrupted)) => {}
        other => panic!("{other:?}"),
    }
    // The next message reconnects (Darling re-looks-up the service).
    w.as_task(APP, |m, bp, r, _| c.send(m, bp, r, &d)).unwrap();
    w.as_task(SVC, |m, _, _, f| main.step(m, echo_handler(f, None)));
    assert!(matches!(
        w.as_task(APP, |m, _, _, _| c.poll(m)),
        Some(Event::Message(_))
    ));
    w.as_task(APP, |m, _, _, _| c.cancel(m));
    w.teardown();
}

#[test]
fn rights_no_object_claims_are_released() {
    use tirol_xpc::codec::{encode, OutPort};
    use tirol_xpc::msg;
    let mut w = World::new();
    let mut main = w
        .as_task(SVC, |m, bp, r, _| XpcMain::start(m, bp, r, &info(ECHO)))
        .unwrap();
    let mut c = Connection::mach_service(ECHO);
    w.as_task(APP, |m, bp, r, _| c.activate(m, bp, r));
    w.as_task(SVC, |m, _, _, _| main.step(m, |_, _, _| {}));
    let base = w.g.names(SVC);
    // A message carrying a send right to a fresh port, which no object names.
    let (payload, _) = encode(&Dict::new().with(b"n", Object::Int64(5))).unwrap();
    let send = c.ports().0;
    let fresh = w.as_task(APP, |m, _, _, _| m.reply_port());
    w.as_task(APP, |m, _, _, _| {
        let ports = [OutPort {
            name: fresh,
            disp: tirol_mig::wire::MAKE_SEND,
        }];
        let kr = msg::send(
            m,
            send,
            tirol_mig::wire::COPY_SEND,
            0,
            0,
            tirol_xpc::wire::ID_MESSAGE,
            &payload,
            &ports,
        );
        assert_eq!(kr, 0);
    });
    let mut got = vec![];
    w.as_task(SVC, |m, _, _, _| {
        main.step(m, |_, _, ev| {
            if let Event::Message(msg) = ev {
                got.push((msg.dict.int64(b"n"), msg.dropped_rights))
            }
        })
    });
    assert_eq!(got, vec![(Some(5), 1)]);
    assert_eq!(w.g.names(SVC), base, "extra right kept");
    w.as_task(APP, |m, _, _, _| {
        m.mod_refs(fresh, tirol_mig::wire::RIGHT_RECEIVE, -1)
    });
    w.as_task(APP, |m, _, _, _| c.cancel(m));
    w.teardown();
}
