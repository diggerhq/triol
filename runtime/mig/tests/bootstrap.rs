//! Bootstrap check-in / look-up through F04's trap layer (host stand-in for the guest).
mod common;
use common::*;
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::codec::Request;
use tirol_mig::port::{self, Mach, Served};
use tirol_mig::wire::*;

const SRV: usize = 0;
const OWNER: usize = 1;
const CLIENT: usize = 2;
const ECHO: &[u8] = b"org.tirol.echo";
const IDLE: &[u8] = b"org.tirol.idle";

pub struct World {
    pub g: Guest,
    pub srv: Option<Server>,
    /// Each task's send right to the bootstrap port (index by task).
    pub bp: Vec<u32>,
}

impl World {
    fn new() -> World {
        let mut g = Guest::new(3);
        let mut p = Port::new(&mut g, SRV);
        let bport = p.reply_port();
        let mut srv = Server::new(bport);
        port::add_service(&mut p, &mut srv, ECHO).unwrap();
        port::add_service(&mut p, &mut srv, IDLE).unwrap();
        // Launcher stand-in (B05): hand each task a send right to the bootstrap port.
        let mut bp = vec![0];
        for t in [OWNER, CLIENT] {
            bp.push(g.ipc.insert_send(g.id(SRV), bport, g.id(t)).unwrap());
        }
        g.audit();
        World {
            g,
            srv: Some(srv),
            bp,
        }
    }

    /// Run `f` as task `t`, with the server answering whenever `t` blocks.
    pub fn as_task<R>(&mut self, t: usize, f: impl FnOnce(&mut Port, u32) -> R) -> R {
        let mut srv = self.srv.take().unwrap();
        let bp = self.bp[t];
        let r = {
            let mut p = Port::new(&mut self.g, t);
            p.on_block = Some((&mut srv, SRV));
            f(&mut p, bp)
        };
        self.srv = Some(srv);
        r
    }

    pub fn serve(&mut self) -> Served {
        let mut srv = self.srv.take().unwrap();
        let r = port::serve_one(&mut Port::new(&mut self.g, SRV), &mut srv);
        self.srv = Some(srv);
        r
    }

    pub fn srv(&self) -> &Server {
        self.srv.as_ref().unwrap()
    }

    /// Server teardown, then every task exits: nothing may remain.
    pub fn teardown(mut self) {
        let mut srv = self.srv.take().unwrap();
        port::shutdown(&mut Port::new(&mut self.g, SRV), &mut srv);
        assert_eq!(srv.live(), 0);
        self.g.audit();
        // The server now holds only its own task-self name.
        assert_eq!(self.g.names(SRV), 1, "server leaked a right");
        for t in 0..3 {
            let id = self.g.id(t);
            self.g.ipc.destroy_task(id);
            self.g.audit();
        }
        assert_eq!(self.g.ipc.live_ports(), 0, "ports leaked");
        assert_eq!(self.g.ipc.live_kmsgs(), 0, "messages leaked");
    }
}

fn plain_send(p: &mut Port, dest: u32, data: &[u8]) -> u32 {
    let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
    let size = HEADER_SIZE + data.len();
    b[0..4].copy_from_slice(&u32::from(COPY_SEND).to_le_bytes());
    b[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    b[8..12].copy_from_slice(&dest.to_le_bytes());
    b[20..24].copy_from_slice(&7u32.to_le_bytes());
    b[HEADER_SIZE..size].copy_from_slice(data);
    p.msg(&mut b, SEND_MSG | SEND_TIMEOUT, size as u32, 0, 0, 0)
}

fn plain_recv(p: &mut Port, name: u32) -> (u32, Vec<u8>) {
    let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
    let kr = p.msg(
        &mut b,
        RCV_MSG | RCV_TIMEOUT,
        0,
        (MAX_MSG + TRAILER_SIZE) as u32,
        name,
        0,
    );
    let size = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    (kr, b[HEADER_SIZE..size.max(HEADER_SIZE)].to_vec())
}

#[test]
fn check_in_look_up_and_talk() {
    let mut w = World::new();
    let base_srv = w.g.names(SRV);
    // Owner checks in: it receives the service's receive right.
    let (svc_a, ra) = w.as_task(OWNER, |p, bp| {
        let ra = p.reply_port();
        (bootstrap::check_in(p, bp, ra, ECHO).unwrap(), ra)
    });
    assert!(w.srv().active(0));
    // Client looks it up: a send right to the same port.
    let (svc_b, rb) = w.as_task(CLIENT, |p, bp| {
        let rb = p.reply_port();
        (bootstrap::look_up(p, bp, rb, ECHO).unwrap(), rb)
    });
    w.g.audit();
    // Actual transfer: a message on the looked-up right arrives at the checked-in right.
    assert_eq!(w.as_task(CLIENT, |p, _| plain_send(p, svc_b, b"ping")), 0);
    let (kr, data) = w.as_task(OWNER, |p, _| plain_recv(p, svc_a));
    assert_eq!((kr, &data[..]), (0, &b"ping"[..]));
    // Server still holds the same names: receive moved out, send right kept.
    assert_eq!(w.g.names(SRV), base_srv);
    // Missing and duplicate services are explicit errors.
    let e = w.as_task(CLIENT, |p, bp| {
        bootstrap::look_up(p, bp, rb, b"org.tirol.none")
    });
    assert_eq!(e, Err(BOOTSTRAP_UNKNOWN_SERVICE));
    let e = w.as_task(OWNER, |p, bp| bootstrap::check_in(p, bp, ra, ECHO));
    assert_eq!(e, Err(BOOTSTRAP_SERVICE_ACTIVE));
    let e = w.as_task(OWNER, |p, bp| {
        bootstrap::check_in(p, bp, ra, b"org.tirol.none")
    });
    assert_eq!(e, Err(BOOTSTRAP_UNKNOWN_SERVICE));
    // A declared service nobody checked in can still be looked up (launchd on-demand).
    let idle = w
        .as_task(CLIENT, |p, bp| bootstrap::look_up(p, bp, rb, IDLE))
        .unwrap();
    // Look-up twice gives the same name with one more uref.
    let again = w
        .as_task(CLIENT, |p, bp| bootstrap::look_up(p, bp, rb, ECHO))
        .unwrap();
    assert_eq!(again, svc_b);
    w.g.audit();
    // Tasks give back everything they were handed.
    let base_client = 2; // task self + bootstrap send right
    w.as_task(CLIENT, |p, _| {
        assert_eq!(p.deallocate(svc_b), 0);
        assert_eq!(p.deallocate(svc_b), 0);
        assert_eq!(p.deallocate(idle), 0);
        assert_eq!(p.mod_refs(rb, RIGHT_RECEIVE, -1), 0);
    });
    assert_eq!(w.g.names(CLIENT), base_client);
    w.as_task(OWNER, |p, _| {
        assert_eq!(p.mod_refs(svc_a, RIGHT_RECEIVE, -1), 0);
        assert_eq!(p.mod_refs(ra, RIGHT_RECEIVE, -1), 0);
    });
    assert_eq!(w.g.names(OWNER), 2);
    w.teardown();
}

#[test]
fn look_up_after_owner_exits_is_unknown() {
    let mut w = World::new();
    w.as_task(OWNER, |p, bp| {
        let ra = p.reply_port();
        bootstrap::check_in(p, bp, ra, ECHO).unwrap();
    });
    let id = w.g.id(OWNER);
    w.g.ipc.destroy_task(id);
    w.g.audit();
    let base_srv = w.g.names(SRV);
    let rb = w.as_task(CLIENT, |p, _| p.reply_port());
    let e = w.as_task(CLIENT, |p, bp| bootstrap::look_up(p, bp, rb, ECHO));
    assert_eq!(e, Err(BOOTSTRAP_UNKNOWN_SERVICE));
    // The server dropped its dead name and forgot the service.
    assert_eq!(w.g.names(SRV), base_srv - 1);
    assert_eq!(w.srv().live(), 1);
    w.as_task(CLIENT, |p, _| p.mod_refs(rb, RIGHT_RECEIVE, -1));
    w.teardown();
}

#[test]
fn undelivered_check_in_commits_nothing() {
    let mut w = World::new();
    let base_srv = w.g.names(SRV);
    // The owner's reply port dies before the server answers: the reply right arrives
    // dead, so the request is dropped and nothing changes.
    w.as_task(OWNER, |p, bp| {
        let ra = p.reply_port();
        let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
        let n = bootstrap::encode_check_in(&mut b, bp, ra, ECHO).unwrap();
        assert_eq!(p.msg(&mut b, SEND_MSG, n as u32, 0, 0, 0), 0);
        assert_eq!(p.mod_refs(ra, RIGHT_RECEIVE, -1), 0);
    });
    let s = w.serve();
    assert_eq!(s, Served::Dropped { id: CHECK_IN2 });
    assert!(!w.srv().active(0));
    assert_eq!(w.g.names(SRV), base_srv);

    // The owner's reply port is full: the server's send times out and is rolled back,
    // so the server still holds the reply right, must drop it, and must not commit.
    let ra = w.as_task(OWNER, |p, bp| {
        let ra = p.reply_port();
        for _ in 0..tirol_mach::abi::QLIMIT_DEFAULT {
            let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
            b[0..4].copy_from_slice(&u32::from(MAKE_SEND).to_le_bytes());
            b[4..8].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
            b[8..12].copy_from_slice(&ra.to_le_bytes());
            assert_eq!(p.msg(&mut b, SEND_MSG, HEADER_SIZE as u32, 0, 0, 0), 0);
        }
        let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
        let n = bootstrap::encode_check_in(&mut b, bp, ra, ECHO).unwrap();
        assert_eq!(p.msg(&mut b, SEND_MSG, n as u32, 0, 0, 0), 0);
        ra
    });
    let s = w.serve();
    assert!(
        matches!(s, Served::Undelivered { id: CHECK_IN2, .. }),
        "{s:?}"
    );
    assert!(!w.srv().active(0));
    assert_eq!(w.g.names(SRV), base_srv);
    w.g.audit();
    w.as_task(OWNER, |p, _| {
        assert_eq!(p.mod_refs(ra, RIGHT_RECEIVE, -1), 0)
    });

    // The service is still free.
    let ra = w.as_task(OWNER, |p, _| p.reply_port());
    let svc = w
        .as_task(OWNER, |p, bp| bootstrap::check_in(p, bp, ra, ECHO))
        .unwrap();
    w.as_task(OWNER, |p, _| {
        p.mod_refs(svc, RIGHT_RECEIVE, -1);
        p.mod_refs(ra, RIGHT_RECEIVE, -1);
    });
    w.teardown();
}

/// Send raw request bytes from the client, serve once, and read the reply (if any).
pub fn raw(w: &mut World, bytes: &[u8], opt_extra: u32) -> (u32, Served, Option<Vec<u8>>, u32) {
    let rb = w.as_task(CLIENT, |p, _| p.reply_port());
    let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
    b[..bytes.len()].copy_from_slice(bytes);
    // Fill the header's remote/local with the client's names unless the test set them.
    if b[8..12] == [0xee; 4] {
        b[8..12].copy_from_slice(&w.bp[CLIENT].to_le_bytes());
    }
    if b[12..16] == [0xee; 4] {
        b[12..16].copy_from_slice(&rb.to_le_bytes());
    }
    let kr = w.as_task(CLIENT, |p, _| {
        p.msg(
            &mut b,
            SEND_MSG | SEND_TIMEOUT | opt_extra,
            bytes.len() as u32,
            0,
            0,
            0,
        )
    });
    let served = w.serve();
    let reply = w.as_task(CLIENT, |p, _| {
        let mut r = [0u8; MAX_MSG + TRAILER_SIZE];
        let k = p.msg(
            &mut r,
            RCV_MSG | RCV_TIMEOUT,
            0,
            (MAX_MSG + TRAILER_SIZE) as u32,
            rb,
            0,
        );
        (k == 0).then(|| r.to_vec())
    });
    w.as_task(CLIENT, |p, _| p.mod_refs(rb, RIGHT_RECEIVE, -1));
    (kr, served, reply, rb)
}

pub fn code(reply: &[u8]) -> (i32, i32) {
    let r = Request::parse(reply);
    let c = i32::from_le_bytes(reply[32..36].try_into().unwrap());
    (r.id, if r.complex { 0 } else { c })
}

/// A valid look_up2 request template with 0xee placeholders for the ports.
pub fn look_up_bytes(name: &[u8], pid: u32, inst: [u8; 16], flags: u64) -> Vec<u8> {
    let mut b = [0u8; MAX_MSG];
    let n = bootstrap::encode_look_up(&mut b, 0xeeee_eeee, 0xeeee_eeee, name, pid, inst, flags)
        .unwrap();
    b[..n].to_vec()
}

fn check(w: &mut World, bytes: Vec<u8>, want: (i32, i32)) {
    let base_srv = w.g.names(SRV);
    let base_cli = w.g.names(CLIENT);
    let (kr, served, reply, _) = raw(w, &bytes, 0);
    assert_eq!(kr, 0, "send");
    let reply = reply.unwrap_or_else(|| panic!("no reply, served {served:?}"));
    assert_eq!(code(&reply), want);
    w.g.audit();
    assert_eq!(w.g.names(SRV), base_srv, "server names changed");
    assert_eq!(w.g.names(CLIENT), base_cli, "client names changed");
}

#[test]
fn invalid_payloads_get_mig_errors_and_leak_nothing() {
    let mut w = World::new();
    let ok = look_up_bytes(IDLE, 0, [0; 16], 0);
    let set =
        |b: &mut Vec<u8>, off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    // Unknown routine id (subsystem 400 has no 499; reply id still +100).
    let mut b = ok.clone();
    set(&mut b, 20, 499);
    check(&mut w, b, (599, MIG_BAD_ID));
    // Truncated body (msgh_size 4 short).
    let mut b = ok.clone();
    b.truncate(b.len() - 4);
    let l = b.len() as u32;
    set(&mut b, 4, l);
    check(&mut w, b, (LOOK_UP2 + 100, MIG_BAD_ARGUMENTS));
    // Over-long body.
    let mut b = ok.clone();
    b.extend_from_slice(&[0; 4]);
    let l = b.len() as u32;
    set(&mut b, 4, l);
    check(&mut w, b, (LOOK_UP2 + 100, MIG_BAD_ARGUMENTS));
    // Big-endian NDR.
    let mut b = ok.clone();
    b[HEADER_SIZE + 4] = 0;
    check(&mut w, b, (LOOK_UP2 + 100, MIG_BAD_ARGUMENTS));
    // Unterminated name.
    let mut b = ok.clone();
    b[HEADER_SIZE + 8..HEADER_SIZE + 8 + NAME_LEN].fill(b'a');
    check(&mut w, b, (LOOK_UP2 + 100, MIG_BAD_ARGUMENTS));
    // Empty name: well-formed, not a service.
    let mut b = ok.clone();
    b[HEADER_SIZE + 8..HEADER_SIZE + 8 + NAME_LEN].fill(0);
    check(&mut w, b, (LOOK_UP2 + 100, BOOTSTRAP_UNKNOWN_SERVICE));
    // Arguments outside the model.
    check(
        &mut w,
        look_up_bytes(IDLE, 7, [0; 16], 0),
        (504, BOOTSTRAP_NOT_PRIVILEGED),
    );
    check(
        &mut w,
        look_up_bytes(IDLE, 0, [1; 16], 0),
        (504, BOOTSTRAP_UNKNOWN_SERVICE),
    );
    check(
        &mut w,
        look_up_bytes(IDLE, 0, [0; 16], 1 << 40),
        (504, MIG_BAD_ARGUMENTS),
    );
    // check_in2 with flags set.
    let mut c = [0u8; MAX_MSG];
    let n = bootstrap::encode_check_in(&mut c, 0xeeee_eeee, 0xeeee_eeee, IDLE).unwrap();
    let mut b = c[..n].to_vec();
    b[n - 8] = 1;
    check(&mut w, b, (502, MIG_BAD_ARGUMENTS));
    assert!(!w.srv().active(1));
    // Over a send right to a port that is not the server's: cannot happen through the
    // trap layer, so `handle` is checked directly in the codec tests.
    w.teardown();
}

#[test]
fn rights_carried_by_bad_requests_are_released() {
    let mut w = World::new();
    let base_srv = w.g.names(SRV);
    // A complex look_up carrying a MAKE_SEND and a MOVE_RECEIVE descriptor.
    let (x, y) = w.as_task(CLIENT, |p, _| (p.reply_port(), p.reply_port()));
    let ok = look_up_bytes(ECHO, 0, [0; 16], 0);
    let mut b = ok[..HEADER_SIZE].to_vec();
    let bits = u32::from_le_bytes(b[0..4].try_into().unwrap()) | BITS_COMPLEX;
    b[0..4].copy_from_slice(&bits.to_le_bytes());
    b.extend_from_slice(&2u32.to_le_bytes());
    for (n, d) in [(x, MAKE_SEND), (y, MOVE_RECEIVE)] {
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&(u32::from(d) << 16).to_le_bytes());
    }
    b.extend_from_slice(&ok[HEADER_SIZE..]);
    let len = b.len() as u32;
    b[4..8].copy_from_slice(&len.to_le_bytes());
    let (kr, _, reply, _) = raw(&mut w, &b, 0);
    assert_eq!(kr, 0);
    assert_eq!(code(&reply.unwrap()), (504, MIG_BAD_ARGUMENTS));
    w.g.audit();
    assert_eq!(w.g.names(SRV), base_srv, "server kept a carried right");
    // The moved receive right was destroyed by the server's release.
    let (k, _) = w.as_task(CLIENT, |p, _| plain_recv(p, x));
    assert_eq!(k, RCV_TIMED_OUT);
    w.as_task(CLIENT, |p, _| {
        assert_eq!(p.mod_refs(x, RIGHT_RECEIVE, -1), 0);
    });
    // No reply right at all: the request is dropped and its rights released.
    let mut b = look_up_bytes(ECHO, 0, [0; 16], 0);
    b[0..4].copy_from_slice(&u32::from(COPY_SEND).to_le_bytes());
    b[12..16].copy_from_slice(&0u32.to_le_bytes());
    let (kr, served, reply, _) = raw(&mut w, &b, 0);
    assert_eq!(
        (kr, served, reply),
        (0, Served::Dropped { id: LOOK_UP2 }, None)
    );
    assert_eq!(w.g.names(SRV), base_srv);
    // A plain send right as reply port works too (MIG accepts it); the reply moves it back.
    let mut b = look_up_bytes(IDLE, 0, [0; 16], 0);
    b[0..4].copy_from_slice(&(u32::from(COPY_SEND) | u32::from(MAKE_SEND) << 8).to_le_bytes());
    let (kr, served, reply, _) = raw(&mut w, &b, 0);
    assert_eq!(
        (kr, served),
        (
            0,
            Served::Replied {
                id: LOOK_UP2,
                code: 0
            }
        )
    );
    let r = reply.unwrap();
    let got = Request::parse(&r);
    assert_eq!(got.desc[0].ty, PORT_SEND);
    w.as_task(CLIENT, |p, _| p.deallocate(got.desc[0].name));
    assert_eq!(w.g.names(SRV), base_srv);
    assert_eq!(w.g.names(CLIENT), 2);
    w.teardown();
}
