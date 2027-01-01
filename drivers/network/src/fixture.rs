//! TEST CONFIGURATION: fixture hosts for the isolated segment (feature `fixtures`).
//!
//! One station plays every fixture: a DNS server with a fixed zone and a small request
//! service (HTTP/1.0 request and response over UDP port 80). It never forwards anything.
//! It also watches every frame on the segment (QEMU's hub and virtio-net without CTRL_RX
//! deliver all of them) and counts a leak for any frame aimed at an address that is not a
//! fixture: that is the independent check that denied destinations never reach the wire.
use crate::dns::{self, Name, RCODE_NXDOMAIN, RCODE_OK, RCODE_SERVFAIL};
use crate::policy::Segment;
use crate::wire::{self, Arp, Body, ARP_REPLY, ARP_REQUEST, MAX_FRAME};
use crate::{Ipv4, NetError, Nic, Policy, SockAddr};

pub const CLIENT_IP: Ipv4 = Ipv4::new(10, 0, 88, 2);
pub const FIXTURE_IP: Ipv4 = Ipv4::new(10, 0, 88, 1);
/// Allowed by the client's policy but absent: ARP to it times out.
pub const ABSENT_IP: Ipv4 = Ipv4::new(10, 0, 88, 9);
pub const PREFIX: u8 = 24;
pub const DNS: SockAddr = SockAddr::new(FIXTURE_IP, 53);
pub const HTTP: SockAddr = SockAddr::new(FIXTURE_IP, 80);
pub const CLIENT_MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x88, 0x00, 0x02];
pub const FIXTURE_MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x88, 0x00, 0x01];
pub const HELLO_BODY: &[u8] = b"hello from the tirol fixture\n";

/// The client policy for the fixture segment.
pub fn client_policy() -> Policy {
    let seg = Segment::new(CLIENT_IP, PREFIX)
        .and_then(|s| s.allow(FIXTURE_IP))
        .and_then(|s| s.allow(ABSENT_IP))
        .expect("fixture segment");
    Policy::with_segment(seg)
}

/// The zone. Everything not listed is NXDOMAIN.
pub enum Answer {
    A(Ipv4),
    ServFail,
    /// Drop the query: the client must time out.
    Silent,
    /// Answer a different question: the client must reject it.
    Garbled,
    NxDomain,
}

pub fn zone(name: &str) -> Answer {
    match name {
        "fixture.tirol.test" => Answer::A(FIXTURE_IP),
        "absent.tirol.test" => Answer::A(ABSENT_IP),
        "broken.tirol.test" => Answer::ServFail,
        "slow.tirol.test" => Answer::Silent,
        "garbled.tirol.test" => Answer::Garbled,
        _ => Answer::NxDomain,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FixtureStats {
    pub frames: u64,
    pub malformed: u64,
    pub arp_replies: u64,
    pub dns_answers: u64,
    pub requests: u64,
    pub leaks: u64,
    pub last_leak: Option<Ipv4>,
}

pub struct FixtureHost<N: Nic> {
    nic: N,
    pub stats: FixtureStats,
    frame: [u8; MAX_FRAME],
}

fn is_fixture(ip: Ipv4) -> bool {
    ip == FIXTURE_IP || ip == ABSENT_IP
}

impl<N: Nic> FixtureHost<N> {
    pub fn new(nic: N) -> Self {
        Self {
            nic,
            stats: FixtureStats::default(),
            frame: [0; MAX_FRAME],
        }
    }

    pub fn nic(&mut self) -> &mut N {
        &mut self.nic
    }

    fn leak(&mut self, ip: Option<Ipv4>) {
        self.stats.leaks += 1;
        self.stats.last_leak = ip;
    }

    /// Handle every waiting frame.
    pub fn service(&mut self) -> Result<(), NetError> {
        let mut buf = [0u8; MAX_FRAME];
        for _ in 0..32 {
            let Some(n) = self.nic.receive(&mut buf)? else {
                return Ok(());
            };
            self.stats.frames += 1;
            self.handle(&buf[..n])?;
        }
        Ok(())
    }

    fn handle(&mut self, f: &[u8]) -> Result<(), NetError> {
        let Ok(fr) = wire::parse(f) else {
            self.stats.malformed += 1;
            return Ok(());
        };
        match fr.body {
            Body::Arp(a) => {
                if !is_fixture(a.tpa) {
                    self.leak(Some(a.tpa));
                } else if a.tpa == FIXTURE_IP && a.oper == ARP_REQUEST {
                    let r = Arp {
                        oper: ARP_REPLY,
                        sha: self.nic.mac(),
                        spa: FIXTURE_IP,
                        tha: a.sha,
                        tpa: a.spa,
                    };
                    let n = wire::build_arp(&mut self.frame, a.sha, &r)?;
                    self.nic.transmit(&self.frame[..n])?;
                    self.stats.arp_replies += 1;
                }
            }
            Body::Udp(u) => {
                if !is_fixture(u.dst.ip) {
                    self.leak(Some(u.dst.ip));
                } else if u.dst.ip == FIXTURE_IP {
                    let mut out = [0u8; 600];
                    let n = match u.dst.port {
                        53 => self.dns(u.payload, &mut out)?,
                        80 => self.request(u.payload, &mut out),
                        _ => None,
                    };
                    if let Some(n) = n {
                        let len = wire::build_udp(
                            &mut self.frame,
                            self.nic.mac(),
                            fr.src_mac,
                            u.dst,
                            u.src,
                            0x4600,
                            &out[..n],
                        )?;
                        self.nic.transmit(&self.frame[..len])?;
                    }
                }
            }
            Body::Ipv4 { dst, .. } => {
                if !is_fixture(dst) {
                    self.leak(Some(dst));
                }
            }
            Body::Other(_) => self.leak(None),
        }
        Ok(())
    }

    fn dns(&mut self, q: &[u8], out: &mut [u8]) -> Result<Option<usize>, NetError> {
        let Ok((id, name)) = dns::parse_query(q) else {
            return Ok(None);
        };
        let r = match zone(name.as_str()) {
            Answer::A(ip) => dns::encode_response(id, &name, RCODE_OK, Some(ip), out)?,
            Answer::ServFail => dns::encode_response(id, &name, RCODE_SERVFAIL, None, out)?,
            Answer::NxDomain => dns::encode_response(id, &name, RCODE_NXDOMAIN, None, out)?,
            Answer::Silent => return Ok(None),
            Answer::Garbled => {
                let other = Name::parse("elsewhere.tirol.test")?;
                dns::encode_response(id, &other, RCODE_OK, Some(FIXTURE_IP), out)?
            }
        };
        self.stats.dns_answers += 1;
        Ok(Some(r))
    }

    fn request(&mut self, req: &[u8], out: &mut [u8]) -> Option<usize> {
        let line = req.split(|&b| b == b'\r').next()?;
        let (status, body): (&[u8], &[u8]) = if line == b"GET /hello HTTP/1.0" {
            (b"200 OK", HELLO_BODY)
        } else {
            (b"404 Not Found", b"")
        };
        self.stats.requests += 1;
        let mut at = 0;
        for part in [b"HTTP/1.0 ".as_slice(), status, b"\r\nContent-Length: "] {
            out[at..at + part.len()].copy_from_slice(part);
            at += part.len();
        }
        at += write_dec(&mut out[at..], body.len());
        for part in [b"\r\n\r\n".as_slice(), body] {
            out[at..at + part.len()].copy_from_slice(part);
            at += part.len();
        }
        Some(at)
    }
}

fn write_dec(out: &mut [u8], mut v: usize) -> usize {
    let mut tmp = [0u8; 20];
    let mut n = 0;
    loop {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..n {
        out[i] = tmp[n - 1 - i];
    }
    n
}

/// Host-test wiring: an in-memory hub that delivers each frame to every other port,
/// like QEMU's `-netdev hubport`, and keeps a copy of everything sent.
#[cfg(test)]
pub mod hub {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    #[derive(Default)]
    pub struct Hub {
        pub queues: Vec<VecDeque<Vec<u8>>>,
        pub log: Vec<(usize, Vec<u8>)>,
    }

    #[derive(Clone)]
    pub struct Port {
        pub hub: Rc<RefCell<Hub>>,
        pub id: usize,
        pub mac: [u8; 6],
    }

    pub fn new(macs: &[[u8; 6]]) -> (Rc<RefCell<Hub>>, Vec<Port>) {
        let hub = Rc::new(RefCell::new(Hub::default()));
        let ports = macs
            .iter()
            .enumerate()
            .map(|(id, &mac)| {
                hub.borrow_mut().queues.push(VecDeque::new());
                Port {
                    hub: hub.clone(),
                    id,
                    mac,
                }
            })
            .collect();
        (hub, ports)
    }

    impl Nic for Port {
        fn mac(&self) -> [u8; 6] {
            self.mac
        }
        fn transmit(&mut self, frame: &[u8]) -> Result<(), NetError> {
            let mut h = self.hub.borrow_mut();
            h.log.push((self.id, frame.to_vec()));
            for (i, q) in h.queues.iter_mut().enumerate() {
                if i != self.id {
                    q.push_back(frame.to_vec());
                }
            }
            Ok(())
        }
        fn receive(&mut self, buf: &mut [u8]) -> Result<Option<usize>, NetError> {
            let Some(f) = self.hub.borrow_mut().queues[self.id].pop_front() else {
                return Ok(None);
            };
            buf[..f.len()].copy_from_slice(&f);
            Ok(Some(f.len()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::hub::{self, Port};
    use super::*;
    use crate::seg::Endpoint;
    use crate::Env;

    /// Time advances one tick per wait iteration; the fixture runs on each.
    struct TestEnv {
        t: u64,
        fx: FixtureHost<Port>,
    }
    impl Env for TestEnv {
        fn now(&mut self) -> u64 {
            self.t
        }
        fn idle(&mut self) {
            self.t += 1;
            self.fx.service().unwrap();
        }
    }

    fn setup() -> (
        std::rc::Rc<std::cell::RefCell<hub::Hub>>,
        Endpoint<Port>,
        TestEnv,
    ) {
        let (h, mut p) = hub::new(&[CLIENT_MAC, FIXTURE_MAC]);
        let fx = FixtureHost::new(p.pop().unwrap());
        let ep = Endpoint::new(p.pop().unwrap(), client_policy()).unwrap();
        (h, ep, TestEnv { t: 0, fx })
    }

    #[test]
    fn disabled_policy_builds_no_endpoint() {
        let (h, mut p) = hub::new(&[CLIENT_MAC]);
        assert_eq!(
            Endpoint::new(p.pop().unwrap(), Policy::default()).err(),
            Some(NetError::NetDown)
        );
        assert_eq!(
            Endpoint::new(
                Port {
                    hub: h.clone(),
                    id: 0,
                    mac: CLIENT_MAC
                },
                Policy::loopback()
            )
            .err(),
            Some(NetError::Invalid)
        );
        assert!(h.borrow().log.is_empty());
    }

    #[test]
    fn resolve_then_request() {
        let (h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        let ip = dns::resolve(&mut ep, s, DNS, "Fixture.tirol.test", 1, &mut env, 100).unwrap();
        assert_eq!(ip, FIXTURE_IP);
        let req = b"GET /hello HTTP/1.0\r\nHost: fixture.tirol.test\r\n\r\n";
        ep.send_to(s, SockAddr::new(ip, 80), req, &mut env, 100)
            .unwrap();
        let mut buf = [0u8; 600];
        let (n, from) = ep.recv_from(s, &mut buf, &mut env, 100).unwrap();
        assert_eq!(from, HTTP);
        assert!(buf[..n].starts_with(b"HTTP/1.0 200 OK\r\nContent-Length: 29\r\n\r\n"));
        assert!(buf[..n].ends_with(HELLO_BODY));
        assert_eq!(env.fx.stats.leaks, 0);
        assert_eq!(ep.stats.arp_requests, 1, "second send used the ARP cache");
        // Every frame the client sent went to a fixture address.
        for (port, f) in &h.borrow().log {
            if *port == 0 {
                match wire::parse(f).unwrap().body {
                    Body::Arp(a) => assert!(is_fixture(a.tpa)),
                    Body::Udp(u) => assert!(is_fixture(u.dst.ip)),
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    #[test]
    fn dns_failures() {
        let (_h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        let mut r = |name: &str, id| dns::resolve(&mut ep, s, DNS, name, id, &mut env, 50);
        assert_eq!(r("nowhere.tirol.test", 2), Err(NetError::NameNotFound));
        assert_eq!(
            r("example.com", 3),
            Err(NetError::NameNotFound),
            "no forwarding"
        );
        assert_eq!(r("broken.tirol.test", 4), Err(NetError::ServerFailure));
        assert_eq!(r("garbled.tirol.test", 5), Err(NetError::BadResponse));
        assert_eq!(r("slow.tirol.test", 6), Err(NetError::TimedOut));
        assert_eq!(r("bad_name.test", 7), Err(NetError::Invalid));
        assert_eq!(r("localhost", 8), Ok(Ipv4::LOOPBACK));
        let _ = r;
        assert!(env.t >= 50, "the timeout really waited: t={}", env.t);
        assert_eq!(env.fx.stats.leaks, 0);
    }

    #[test]
    fn dns_server_must_be_allowed() {
        let (h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        let public = SockAddr::new(Ipv4::new(8, 8, 8, 8), 53);
        assert_eq!(
            dns::resolve(&mut ep, s, public, "fixture.tirol.test", 1, &mut env, 50),
            Err(NetError::Denied)
        );
        assert!(h.borrow().log.is_empty());
    }

    #[test]
    fn denied_destinations_send_nothing() {
        let (h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        for ip in [
            Ipv4::new(93, 184, 216, 34),
            Ipv4::new(10, 0, 88, 99),
            Ipv4::new(10, 0, 88, 255),
            Ipv4::BROADCAST,
            Ipv4::new(224, 0, 0, 251),
        ] {
            assert_eq!(
                ep.send_to(s, SockAddr::new(ip, 80), b"x", &mut env, 10),
                Err(NetError::Denied),
                "{ip}"
            );
        }
        assert_eq!(
            ep.send_to(s, SockAddr::new(Ipv4::LOOPBACK, 80), b"x", &mut env, 10),
            Err(NetError::Unsupported)
        );
        assert_eq!(ep.stats.denied, 5);
        assert_eq!(ep.stats.tx_frames, 0);
        assert!(h.borrow().log.is_empty());
        env.fx.service().unwrap();
        assert_eq!(env.fx.stats.frames, 0);
    }

    #[test]
    fn absent_host_times_out_after_three_arps() {
        let (_h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        let dst = SockAddr::new(ABSENT_IP, 80);
        assert_eq!(
            ep.send_to(s, dst, b"x", &mut env, 30),
            Err(NetError::TimedOut)
        );
        assert_eq!(ep.stats.arp_requests, ARP_TRIES_FOR_TEST);
        assert_eq!(env.fx.stats.leaks, 0);
    }
    const ARP_TRIES_FOR_TEST: u64 = crate::seg::ARP_TRIES;

    #[test]
    fn recv_timeout_and_unbound_port() {
        let (_h, mut ep, mut env) = setup();
        let s = ep.bind(0).unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(
            ep.recv_from(s, &mut buf, &mut env, 0),
            Err(NetError::WouldBlock)
        );
        assert_eq!(
            ep.recv_from(s, &mut buf, &mut env, 20),
            Err(NetError::TimedOut)
        );
        // A request to a port the fixture does not serve gets no answer.
        ep.send_to(s, SockAddr::new(FIXTURE_IP, 9), b"x", &mut env, 20)
            .unwrap();
        assert_eq!(
            ep.recv_from(s, &mut buf, &mut env, 20),
            Err(NetError::TimedOut)
        );
        assert_eq!(ep.bind(ep.local_port(s).unwrap()), Err(NetError::AddrInUse));
    }

    /// Frames from hosts the policy does not allow, or for other stations, are dropped.
    #[test]
    fn inbound_filtering() {
        let (h, mut ep, mut env) = setup();
        let s = ep.bind(5000).unwrap();
        let mut f = [0u8; MAX_FRAME];
        let evil = SockAddr::new(Ipv4::new(10, 0, 88, 66), 53);
        let mine = SockAddr::new(CLIENT_IP, 5000);
        let mut inject = |src, dst, mac| {
            let n = wire::build_udp(&mut f, FIXTURE_MAC, mac, src, dst, 1, b"spoof").unwrap();
            h.borrow_mut().queues[0].push_back(f[..n].to_vec());
        };
        inject(evil, mine, CLIENT_MAC);
        inject(
            DNS,
            SockAddr::new(Ipv4::new(10, 0, 88, 3), 5000),
            CLIENT_MAC,
        );
        inject(DNS, mine, [2, 0, 0, 0, 0, 9]);
        inject(DNS, mine, CLIENT_MAC); // the one good frame
        let mut buf = [0u8; 8];
        let (n, from) = ep.recv_from(s, &mut buf, &mut env, 5).unwrap();
        assert_eq!((&buf[..n], from), (&b"spoof"[..], DNS));
        assert_eq!(ep.stats.dropped, 3);
        // A garbage frame is dropped, not a crash.
        h.borrow_mut().queues[0].push_back(vec![0xff; 20]);
        assert_eq!(
            ep.recv_from(s, &mut buf, &mut env, 0),
            Err(NetError::WouldBlock)
        );
        assert_eq!(ep.stats.dropped, 4);
    }
}
