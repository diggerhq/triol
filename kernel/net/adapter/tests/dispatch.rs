#[path = "../../tests/common/hub.rs"]
mod hub;
use tirol_net::{
    abi::{errno::*, *},
    addr::Addr,
    stack::{Net, Rights, SockId, E},
};
use tirol_net_adapter::Adapter;
use tirol_network::{policy::Segment, wire, Env, Ipv4, Policy, SockAddr};

const MAC: [[u8; 6]; 2] = [[2, 0, 0, 0, 0, 1], [2, 0, 0, 0, 0, 2]];
const IP: [Ipv4; 2] = [Ipv4([10, 0, 88, 1]), Ipv4([10, 0, 88, 2])];
struct Clock(u64);
impl Env for Clock {
    fn now(&mut self) -> u64 {
        self.0
    }
    fn idle(&mut self) {}
}
type Stack = Net<hub::Port, Clock>;
fn stack(port: hub::Port) -> Stack {
    let i = port.id;
    let policy = Policy::with_segment(Segment::new(IP[i], 24).unwrap().allow(IP[1 - i]).unwrap());
    let mut n = Net::new(policy, Some(port), Clock(0)).unwrap();
    n.register(Box::leak(Box::new(Adapter::<8>::new(
        IP[1 - i],
        MAC[1 - i],
        500,
    ))))
    .unwrap();
    n
}
fn address(port: u16) -> Addr {
    Addr::In4 { ip: IP[1].0, port }
}
fn stream(n: &mut Stack) -> SockId {
    n.socket(AF_INET, SOCK_STREAM, 0).unwrap()
}
fn read(n: &mut Stack, s: SockId) -> Result<Vec<u8>, E> {
    let mut b = [0; 128];
    let (len, _) = n.recv(s, &mut b, 0, true, &mut Addr::None, &mut Rights::none())?;
    Ok(b[..len].to_vec())
}
#[test]
fn pinned_k06_gap_and_timer() {
    let (h, mut ports) = hub::new(&MAC);
    let mut n = stack(ports.remove(0));
    let id = stream(&mut n);
    let p = n.unregister().unwrap().unwrap();
    let dst = address(49001);
    assert_eq!(n.connect(id, &dst), Err(E::Unsupported("tcp_segment")));
    assert!(h.borrow().log.is_empty());
    n.register(p).unwrap();
    assert_eq!(n.connect(id, &dst), Err(E::Again));
    assert_eq!(h.borrow().log[0].1[47], 2);
    assert_eq!(n.poll_stream(id), Ok((false, false)));
    n.env.0 = 2000;
    n.tick().unwrap();
    assert_eq!(h.borrow().log.len(), 2);
    assert!(n.unregister().is_err());
    n.release(id);
    assert!(n.unregister().is_ok());
}
#[test]
fn same_ips_different_ports() {
    let (h, mut ports) = hub::new(&MAC);
    let mut a = stack(ports.remove(0));
    let mut b = stack(ports.remove(0));
    let l = stream(&mut b);
    let dst = address(49001);
    b.bind(l, &dst).unwrap();
    b.listen(l, 2).unwrap();
    let udp = b.socket(AF_INET, SOCK_DGRAM, 0).unwrap();
    b.bind(udp, &dst).unwrap();
    let clients = [stream(&mut a), stream(&mut a)];
    for c in clients {
        a.set_nonblock(c, true).unwrap();
        assert_eq!(a.connect(c, &dst), Err(E::Errno(EINPROGRESS)));
    }
    assert_eq!(b.accept(l), Err(E::Again));
    for c in clients {
        assert_eq!(
            a.poll_stream(c),
            Ok((false, true)),
            "SYN-ACK must reach the matching client port"
        );
    }
    let servers = clients.map(|c| {
        let (s, peer) = b.accept(l).unwrap();
        assert_eq!(a.local_addr(c), Ok(peer));
        s
    });
    a.send(clients[1], b"second", None, &[]).unwrap();
    let mut frame = [0; 1514];
    let len = wire::build_udp(
        &mut frame,
        MAC[0],
        MAC[1],
        SockAddr::new(IP[0], 49153),
        SockAddr::new(IP[1], 49001),
        1,
        b"udp",
    )
    .unwrap();
    h.borrow_mut().queues[1].push_back(frame[..len].to_vec());
    assert_eq!(read(&mut b, udp).unwrap(), b"udp");
    assert_eq!(read(&mut b, servers[0]), Err(E::Again));
    assert_eq!(read(&mut b, servers[1]).unwrap(), b"second");
    b.shutdown(servers[1], SHUT_WR).unwrap();
    assert_eq!(read(&mut a, clients[1]).unwrap(), b"");
    a.release(clients[0]);
    assert_eq!(read(&mut b, servers[0]).unwrap(), b"");
    a.release(clients[1]);
    for s in [l, udp, servers[0], servers[1]] {
        b.release(s)
    }
    for ms in [10, 20, 300000, 600000] {
        a.env.0 = ms;
        b.env.0 = ms;
        a.tick().unwrap();
        b.tick().unwrap()
    }
    assert_eq!((a.live(), b.live()), (0, 0));
    a.unregister().unwrap();
    b.unregister().unwrap();
}

#[test]
fn lost_syn_and_data_recover_before_fin() {
    let (h, mut ports) = hub::new(&MAC);
    let mut a = stack(ports.remove(0));
    let mut b = stack(ports.remove(0));
    let l = stream(&mut b);
    let dst = address(49001);
    b.bind(l, &dst).unwrap();
    b.listen(l, 1).unwrap();
    let client = stream(&mut a);
    assert_eq!(a.connect(client, &dst), Err(E::Again));
    h.borrow_mut().queues[1][0][50] ^= 1; // invalid TCP checksum
    b.tick().unwrap();
    assert_eq!(b.live(), 1);
    a.env.0 = 2000;
    a.tick().unwrap();
    b.tick().unwrap();
    a.connect(client, &dst).unwrap();
    let (server, _) = b.accept(l).unwrap();
    let payload: Vec<_> = (0..65536).map(|i| (i * 7 + i / 251) as u8).collect();
    let mut sent = 0;
    let mut received = Vec::new();
    for t in 2001..15000 {
        a.env.0 = t;
        b.env.0 = t;
        a.tick().unwrap();
        if sent < payload.len() {
            match a.send(client, &payload[sent..], None, &[]) {
                Ok(n) => sent += n,
                Err(E::Again) => (),
                Err(e) => panic!("{e:?}"),
            }
            if t == 2001 {
                h.borrow_mut().queues[1].pop_front().unwrap();
            }
            if sent == payload.len() {
                a.shutdown(client, SHUT_WR).unwrap()
            }
        }
        match read(&mut b, server) {
            Ok(bytes) if bytes.is_empty() => {
                assert_eq!(received, payload);
                return;
            }
            Ok(bytes) => received.extend(bytes),
            Err(E::Again) => (),
            Err(e) => panic!("{e:?}"),
        }
    }
    panic!("missing EOF after {} bytes", received.len())
}
