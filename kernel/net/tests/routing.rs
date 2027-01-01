//! PF_ROUTE messages, getifaddrs data (sysctl NET_RT_IFLIST) and the segment path with
//! the guest-local DNS, against F10's fixture host.
mod common;
use common::*;
use tirol_net::abi::errno::*;
use tirol_net::abi::nr::*;
use tirol_net::abi::*;
use tirol_net::sys::Ret;

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn i32at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn rtm_get(seq: i32, dst: [u8; 4]) -> Vec<u8> {
    let mut m = vec![0u8; RT_MSGHDR_LEN + 16];
    let n = m.len() as u16;
    m[0..2].copy_from_slice(&n.to_le_bytes());
    m[2] = RTM_VERSION;
    m[3] = RTM_GET;
    m[12..16].copy_from_slice(&(RTA_DST | RTA_IFP).to_le_bytes());
    m[20..24].copy_from_slice(&seq.to_le_bytes());
    m[RT_MSGHDR_LEN..].copy_from_slice(&sin(dst, 0));
    m
}

#[test]
fn route_socket_rtm_get() {
    let mut w = World::segment();
    let rs = w.socket(0, AF_ROUTE, SOCK_RAW);
    assert_eq!(w.write(0, rs, &rtm_get(7, [10, 0, 88, 1])), Ret::Ok(108));
    let r = w.read(0, rs, 2048).unwrap();
    assert_eq!(u16at(&r, 0) as usize, r.len());
    assert_eq!(r[3], RTM_GET);
    assert_eq!(i32at(&r, 16), 100, "rtm_pid is the caller");
    assert_eq!(i32at(&r, 20), 7, "rtm_seq echoed");
    assert_eq!(i32at(&r, 24), 0);
    let addrs = i32at(&r, 12);
    assert_eq!(
        addrs & (RTA_DST | RTA_GATEWAY | RTA_NETMASK),
        RTA_DST | RTA_GATEWAY | RTA_NETMASK
    );
    assert_eq!(u16at(&r, 4), 2, "en0");
    // DST is the network, 10.0.88.0.
    assert_eq!(&r[RT_MSGHDR_LEN + 4..RT_MSGHDR_LEN + 8], &[10, 0, 88, 0]);

    // Loopback host route.
    w.write(0, rs, &rtm_get(8, [127, 0, 0, 1]));
    let r = w.read(0, rs, 2048).unwrap();
    assert_eq!(u16at(&r, 4), 1, "lo0");

    // No default route: ESRCH, and the failed request comes back with rtm_errno.
    assert_eq!(w.write(0, rs, &rtm_get(9, [8, 8, 8, 8])), Ret::Err(ESRCH));
    let r = w.read(0, rs, 2048).unwrap();
    assert_eq!(i32at(&r, 24), ESRCH);
    assert_eq!(i32at(&r, 20), 9);

    // Changing the table is outside this slice.
    let mut add = rtm_get(10, [1, 2, 3, 4]);
    add[3] = RTM_ADD;
    assert!(matches!(w.write(0, rs, &add), Ret::Unsupported(_)));
    // Bad version.
    let mut bad = rtm_get(11, [1, 2, 3, 4]);
    bad[2] = 4;
    assert_eq!(w.write(0, rs, &bad), Ret::Err(EPROTONOSUPPORT));
}

fn sysctl_iflist(w: &mut World, af: i32) -> Vec<u8> {
    let mib = [CTL_NET, PF_ROUTE, 0, af, NET_RT_IFLIST, 0];
    let mb: Vec<u8> = mib.iter().flat_map(|x| x.to_le_bytes()).collect();
    let m = w.mem.put(&mb);
    let lenp = w.mem.put(&0u64.to_le_bytes());
    w.ok(0, SYSCTL, &[m, 6, 0, lenp, 0, 0]);
    let need = u64::from_le_bytes(w.mem.get(lenp, 8).try_into().unwrap()) as usize;
    assert!(need > 0);
    // Too small: ENOMEM.
    let out = w.mem.alloc(need);
    w.mem.set(lenp, &4u64.to_le_bytes());
    assert_eq!(
        w.call(0, SYSCTL, &[m, 6, out, lenp, 0, 0]),
        Ret::Err(ENOMEM)
    );
    w.mem.set(lenp, &(need as u64).to_le_bytes());
    w.ok(0, SYSCTL, &[m, 6, out, lenp, 0, 0]);
    let got = u64::from_le_bytes(w.mem.get(lenp, 8).try_into().unwrap()) as usize;
    w.mem.get(out, got)
}

/// What getifaddrs(3) builds its list from.
#[test]
fn iflist_has_lo0_and_en0() {
    let mut w = World::segment();
    let b = sysctl_iflist(&mut w, 0);
    let mut o = 0;
    let mut ifs = Vec::new();
    let mut v4 = Vec::new();
    while o < b.len() {
        let len = u16at(&b, o) as usize;
        assert!(len >= 4 && o + len <= b.len());
        match b[o + 3] {
            RTM_IFINFO => {
                assert!(len >= IF_MSGHDR_LEN);
                // The RTA_IFP sockaddr_dl carries the name.
                let dl = &b[o + IF_MSGHDR_LEN..o + len];
                let nlen = dl[5] as usize;
                ifs.push(String::from_utf8(dl[8..8 + nlen].to_vec()).unwrap());
            }
            RTM_NEWADDR => {
                // First sockaddr after the header in RTA order: NETMASK, IFA, BRD.
                let mut p = o + IFA_MSGHDR_LEN;
                let addrs = i32at(&b, o + 4);
                let mut bit = 1;
                while bit <= RTA_BRD {
                    if addrs & bit != 0 {
                        let sl = (b[p] as usize).max(1);
                        if bit == RTA_IFA && b[p + 1] as i32 == AF_INET {
                            v4.push([b[p + 4], b[p + 5], b[p + 6], b[p + 7]]);
                        }
                        p += (sl + 3) & !3;
                    }
                    bit <<= 1;
                }
            }
            t => panic!("type {t}"),
        }
        o += len;
    }
    assert_eq!(ifs, ["lo0", "en0"]);
    assert_eq!(v4, [[127, 0, 0, 1], [10, 0, 88, 2]]);
    // AF_INET filter drops the IPv6 addresses but keeps the interfaces.
    assert!(sysctl_iflist(&mut w, AF_INET).len() < b.len());
}

#[test]
fn sysctl_rejects_writes_and_other_trees() {
    let mut w = World::segment();
    let mb: Vec<u8> = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST, 0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let m = w.mem.put(&mb);
    let nv = w.mem.put(&[0; 8]);
    assert_eq!(w.call(0, SYSCTL, &[m, 6, 0, 0, nv, 8]), Ret::Err(EPERM));
    let kern: Vec<u8> = [1i32, 1].iter().flat_map(|x| x.to_le_bytes()).collect();
    let k = w.mem.put(&kern);
    assert!(matches!(
        w.call(0, SYSCTL, &[k, 2, 0, 0, 0, 0]),
        Ret::Unsupported(_)
    ));
}

/// The guest-local DNS path: the nameserver from /etc/resolv.conf, a query over a UDP
/// socket on en0, the answer from F10's fixture.
#[test]
fn dns_over_udp_to_the_fixture() {
    let mut w = World::segment();
    let r = w.open(0, "/etc/resolv.conf", 0);
    let conf = w.read(0, r, 256).unwrap();
    let ns = tirol_net::dns::parse_nameserver(&conf).expect("nameserver");
    assert_eq!(ns, [10, 0, 88, 1]);
    let name = tirol_network::dns::Name::parse("fixture.tirol.test").unwrap();
    let mut q = [0u8; 512];
    let n = tirol_network::dns::encode_query(0x4b06, &name, &mut q).unwrap();
    let s = w.socket(0, AF_INET, SOCK_DGRAM);
    assert_eq!(w.sendto(0, s, &q[..n], &sin(ns, 53)), Ret::Ok(n as u64));
    let (resp, from) = w.recvfrom(0, s, 512, 0).unwrap();
    assert_eq!(&from[4..8], &ns);
    assert_eq!(port_of(&from), 53);
    let ip = tirol_network::dns::parse_response(&resp, 0x4b06, &name).unwrap();
    assert_eq!(ip.0, [10, 0, 88, 1]);
    // It crossed the link: ARP and the query went out on en0.
    let hub = w.hub.clone().unwrap();
    let log = &hub.borrow().log;
    assert!(log
        .iter()
        .any(|(port, f)| *port == 0 && f[12..14] == [0x08, 0x06]));
    assert!(log
        .iter()
        .any(|(port, f)| *port == 0 && f[12..14] == [0x08, 0x00]));
    // The source is en0's address.
    let me = w.name(0, GETSOCKNAME, s);
    assert!(port_of(&me) >= 49152);
}

#[test]
fn segment_errors() {
    let mut w = World::segment();
    let s = w.socket(0, AF_INET, SOCK_DGRAM);
    // Off the segment: no route.
    assert_eq!(
        w.sendto(0, s, b"x", &sin([8, 8, 8, 8], 53)),
        Ret::Err(ENETUNREACH)
    );
    // On the segment but not allowed / not answering ARP.
    let r = w.sendto(0, s, b"x", &sin([10, 0, 88, 9], 53));
    assert!(matches!(r, Ret::Err(EHOSTUNREACH)), "{r:?}");
    // TCP off-host is outside this slice.
    let t = w.socket(0, AF_INET, SOCK_STREAM);
    assert!(matches!(
        w.connect(0, t, &sin([10, 0, 88, 1], 80)),
        Ret::Unsupported(_)
    ));
}

#[test]
fn network_disabled() {
    let mut w = World::disabled();
    let s = w.socket(0, AF_INET, SOCK_DGRAM);
    assert_eq!(
        w.sendto(0, s, b"x", &sin([10, 0, 88, 1], 53)),
        Ret::Err(ENETDOWN)
    );
    // Unix sockets do not need the network.
    let (a, b) = w.socketpair(0, SOCK_STREAM);
    assert_eq!(w.write(0, a, b"ok"), Ret::Ok(2));
    assert_eq!(w.read(0, b, 4).unwrap(), b"ok");
}
