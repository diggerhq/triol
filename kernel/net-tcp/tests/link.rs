#[path = "../build/kernel/net/tests/common/hub.rs"]
mod hub;
use tirol_net::{
    abi::{errno::*, *},
    addr::Addr,
    stack::{Net, E},
};
use tirol_network::{policy::Segment, Env, Ipv4, Nic, Policy, SockAddr};
use tirol_tcp::{Path, Ret, SocketProtocol, State::*, Tcp};
const MAC: [[u8; 6]; 2] = [[2, 0, 0, 0, 0, 1], [2, 0, 0, 0, 0, 2]];
fn path(i: usize) -> (Policy, Path) {
    let addr = |j: usize| SockAddr::new(Ipv4([10, 0, 88, 1 + j as u8]), 49000 + j as u16);
    let local = addr(i);
    let remote = addr(1 - i);
    (
        Policy::with_segment(
            Segment::new(local.ip, 24)
                .unwrap()
                .allow(remote.ip)
                .unwrap(),
        ),
        Path {
            local,
            remote,
            peer_mac: MAC[1 - i],
        },
    )
}
fn pair() -> ([Tcp; 2], Vec<hub::Port>) {
    let (_, ports) = hub::new(&MAC);
    let mut socks = [0, 1].map(|i| {
        let (policy, p) = path(i);
        Tcp::new(policy, p, u32::MAX - 3000 - i as u32).unwrap()
    });
    assert_eq!(socks[0].connect(), Ret::Err(EINPROGRESS));
    (socks, ports)
}
fn pump(s: &mut [Tcp; 2], ports: &mut [hub::Port], now: u64) {
    for i in 0..2 {
        let mut buf = [0; 1514];
        while let Some(n) = ports[i].receive(&mut buf).unwrap() {
            s[i].input(MAC[i], &buf[..n], now)
        }
        s[i].flush(&mut ports[i], now).unwrap();
    }
}
#[test]
fn pinned_k06_gap() {
    struct Clock;
    impl Env for Clock {
        fn now(&mut self) -> u64 {
            0
        }
        fn idle(&mut self) {}
    }
    let (policy, p) = path(0);
    let mut net = Net::new(policy, Some(hub::new(&MAC).1.remove(0)), Clock).unwrap();
    let id = net.socket(AF_INET, SOCK_STREAM, 0).unwrap();
    assert_eq!(
        net.connect(
            id,
            &Addr::In4 {
                ip: p.remote.ip.0,
                port: p.remote.port
            }
        ),
        Err(E::Unsupported("tcp_segment"))
    );
}
#[test]
fn refusal_reset_and_timeout() {
    let (mut s, mut p) = pair();
    pump(&mut s, &mut p, 0);
    pump(&mut s, &mut p, 1);
    assert_eq!(s[0].connect(), Ret::Err(61));
    let (mut s, mut p) = pair();
    s[1].listen().unwrap();
    for n in 0..3 {
        pump(&mut s, &mut p, n)
    }
    s[1].abort();
    pump(&mut s, &mut p, 4);
    pump(&mut s, &mut p, 5);
    assert_eq!(s[0].read(&mut [0]), Ret::Err(54));
    assert_eq!(
        s[0].write(b"x", 0),
        Ret::Signal {
            errno: 32,
            signal: 13
        }
    );
    assert_eq!(s[0].write(b"x", MSG_NOSIGNAL), Ret::Err(32));
    s[0].nosigpipe = true;
    assert_eq!(s[0].write(b"x", 0), Ret::Err(32));
    let (mut s, mut p) = pair();
    for i in 0..12 {
        s[0].flush(&mut p[0], i * 60000).unwrap()
    }
    assert_eq!(s[0].connect(), Ret::Err(60));
}
#[test]
fn stale_stream() {
    let (mut s, mut p) = pair();
    s[1].listen().unwrap();
    for n in 0..3 {
        pump(&mut s, &mut p, n)
    }
    assert_eq!(s[0].write(b"first", 0), Ret::Ok(5));
    pump(&mut s, &mut p, 4);
    let old = p[0]
        .hub
        .borrow()
        .log
        .iter()
        .find(|(_, f)| f.ends_with(b"first"))
        .unwrap()
        .1
        .clone();
    pump(&mut s, &mut p, 5);
    let mut bad = old.clone();
    bad[54] ^= 1;
    s[1].input(MAC[1], &bad, 6);
    s[1].input(MAC[1], &old, 7);
    assert_eq!(s[0].write(b"second", 0), Ret::Ok(6));
    pump(&mut s, &mut p, 8);
    let mut bytes = [0; 32];
    let Ret::Ok(n) = s[1].read(&mut bytes) else {
        panic!()
    };
    assert_eq!(
        &bytes[..n as usize],
        b"firstsecond",
        "stale stream corruption"
    );
}
fn rand(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}
const SIZE: usize = 1 << 20;
#[test]
fn lossy_stream() {
    let mut drops = 0;
    let mut swaps = 0;
    let mut total = 0;
    for seed in 1..=100 {
        let mut rng = seed;
        let data = [0, 1].map(|_| (0..SIZE).map(|_| rand(&mut rng) as u8).collect::<Vec<_>>());
        let (mut s, mut p) = pair();
        s[1].listen().unwrap();
        let hub = p[0].hub.clone();
        let mut sent = [0; 2];
        let mut got = [0; 2];
        let mut done = false;
        for tick in 0..30000u64 {
            let now = tick * 100;
            for i in 0..2 {
                let mut buf = [0; 4096];
                while let Some(n) = p[i].receive(&mut buf).unwrap() {
                    s[i].input(MAC[i], &buf[..n], now)
                }
                assert_eq!(s[i].error(), None, "seed {seed} tick {tick} side {i}");
                if let Ret::Ok(n) = s[i].read(&mut buf) {
                    let end = got[i] + n as usize;
                    assert_eq!(
                        &buf[..n as usize],
                        &data[1 - i][got[i]..end],
                        "stream seed {seed}"
                    );
                    got[i] = end;
                }
                s[i].flush(&mut p[i], now).unwrap();
                if s[i].state() == Established && sent[i] < SIZE {
                    match s[i].write(&data[i][sent[i]..], 0) {
                        Ret::Ok(n) => sent[i] += n as usize,
                        Ret::Err(EAGAIN) => {}
                        r => panic!("{r:?}"),
                    }
                }
                if got == [SIZE; 2]
                    && ((i == 0 && s[i].state() == Established) || s[i].state() == CloseWait)
                {
                    let _ = s[i].close();
                }
                s[i].flush(&mut p[i], now).unwrap();
                let mut h = hub.borrow_mut();
                h.log.clear();
                let q = &mut h.queues[1 - i];
                total += q.len();
                q.retain(|_| {
                    if rand(&mut rng) % 100 < 5 {
                        drops += 1;
                        false
                    } else {
                        true
                    }
                });
                if q.len() > 1 && rand(&mut rng).is_multiple_of(2) {
                    q.swap(0, 1);
                    swaps += 1
                }
            }
            if s[0].state() == Closed && s[1].state() == Closed {
                assert_eq!(got, [SIZE; 2]);
                assert_eq!(sent, [SIZE; 2]);
                done = true;
                break;
            }
        }
        assert!(done, "lossy deadline seed {seed} received {got:?}");
    }
    assert!(swaps > 0 && drops > 0);
    println!(
        "100 seeds x {SIZE} bytes each way, {drops}/{total} dropped, {swaps} swaps, both CLOSED"
    );
}

#[test]
fn reopen_after_lost_window_update() {
    let (mut s, mut p) = pair();
    s[1].listen().unwrap();
    for n in 0..3 {
        pump(&mut s, &mut p, n)
    }
    for (i, n) in [1460, 1460, 1176].into_iter().enumerate() {
        assert_eq!(s[0].write(&[7; 2000], 0), Ret::Ok(n));
        pump(&mut s, &mut p, 4 + i as u64 * 2);
        pump(&mut s, &mut p, 5 + i as u64 * 2);
    }
    assert_eq!(s[0].write(b"x", 0), Ret::Err(EAGAIN));
    assert_eq!(s[1].read(&mut [0; 12]), Ret::Ok(12));
    s[1].flush(&mut p[1], 10).unwrap();
    assert!(p[0].hub.borrow_mut().queues[0].pop_front().is_some());
    pump(&mut s, &mut p, 1010);
    pump(&mut s, &mut p, 1011);
    assert_eq!(s[0].write(&[1; 13], 0), Ret::Ok(12));
}

#[test]
fn simultaneous_close_and_time_wait() {
    let (mut s, mut p) = pair();
    s[1].listen().unwrap();
    for n in 0..3 {
        pump(&mut s, &mut p, n)
    }
    for i in 0..2 {
        assert_eq!(s[i].close(), Ret::Ok(0));
        s[i].flush(&mut p[i], 4).unwrap();
    }
    let fin = p[0].hub.borrow().queues[0][0].clone();
    pump(&mut s, &mut p, 5);
    pump(&mut s, &mut p, 6);
    assert!(s.iter().all(|t| t.state() == TimeWait));
    s[0].input(MAC[0], &fin, 100);
    s[0].flush(&mut p[0], 240006).unwrap();
    assert_eq!(s[0].state(), TimeWait);
    s[0].flush(&mut p[0], 240100).unwrap();
    assert_eq!(s[0].state(), Closed);
}

#[test]
fn crossed_syns() {
    let (mut s, mut p) = pair();
    assert_eq!(s[1].connect(), Ret::Err(EINPROGRESS));
    for i in 0..2 {
        s[i].flush(&mut p[i], 0).unwrap()
    }
    for n in 1..4 {
        pump(&mut s, &mut p, n)
    }
    assert!(s.iter().all(|t| t.state() == Established));
}

#[test]
fn route_policy() {
    let (_, p) = path(0);
    assert!(Tcp::new(Policy::disabled(), p, 1).is_err());
    assert!(Tcp::new(
        Policy::with_segment(Segment::new(p.local.ip, 24).unwrap()),
        p,
        1
    )
    .is_err());
}
