//! Ethernet II, ARP (IPv4 over Ethernet), IPv4 and UDP: build and strictly parse.
//!
//! Parsing never casts bytes to structs; every length is checked before use. Accepted IPv4:
//! version 4, IHL 5 (no options), no fragments, header checksum correct, total length inside
//! the frame. Accepted UDP: length inside the IP payload, checksum correct when not zero.
use crate::{Ipv4, NetError, SockAddr};

pub const ETH_HDR: usize = 14;
pub const MTU: usize = 1500;
pub const MAX_FRAME: usize = ETH_HDR + MTU;
pub const IP_HDR: usize = 20;
pub const UDP_HDR: usize = 8;
/// Largest UDP payload in one unfragmented frame.
pub const MAX_UDP: usize = MTU - IP_HDR - UDP_HDR;

pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const PROTO_UDP: u8 = 17;
pub const BROADCAST_MAC: [u8; 6] = [0xff; 6];

pub const ARP_REQUEST: u16 = 1;
pub const ARP_REPLY: u16 = 2;
const ARP_LEN: usize = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arp {
    pub oper: u16,
    pub sha: [u8; 6],
    pub spa: Ipv4,
    pub tha: [u8; 6],
    pub tpa: Ipv4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Udp<'a> {
    pub src: SockAddr,
    pub dst: SockAddr,
    pub payload: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    Arp(Arp),
    Udp(Udp<'a>),
    /// Valid IPv4 carrying another protocol (TCP, ICMP, ...).
    Ipv4 {
        src: Ipv4,
        dst: Ipv4,
        proto: u8,
    },
    /// Another ethertype.
    Other(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub dst_mac: [u8; 6],
    pub src_mac: [u8; 6],
    pub body: Body<'a>,
}

/// Why a frame was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    Short,
    BadArp,
    BadIpHeader,
    IpChecksum,
    Fragment,
    BadUdpLength,
    UdpChecksum,
}

fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

fn ip_at(b: &[u8], at: usize) -> Ipv4 {
    Ipv4([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn mac_at(b: &[u8], at: usize) -> [u8; 6] {
    let mut m = [0; 6];
    m.copy_from_slice(&b[at..at + 6]);
    m
}

/// RFC 1071 ones' complement sum, folded, not inverted.
fn sum(mut acc: u32, data: &[u8]) -> u32 {
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        acc += u32::from(u16::from_be_bytes([c[0], c[1]]));
    }
    if let [last] = chunks.remainder() {
        acc += u32::from(*last) << 8;
    }
    acc
}

fn fold(mut acc: u32) -> u16 {
    while acc > 0xffff {
        acc = (acc & 0xffff) + (acc >> 16);
    }
    acc as u16
}

fn udp_checksum(src: Ipv4, dst: Ipv4, udp: &[u8]) -> u16 {
    let mut acc = sum(0, &src.0);
    acc = sum(acc, &dst.0);
    acc += u32::from(PROTO_UDP);
    acc += udp.len() as u32;
    let c = !fold(sum(acc, udp));
    if c == 0 {
        0xffff
    } else {
        c
    }
}

fn eth(buf: &mut [u8], dst: [u8; 6], src: [u8; 6], ethertype: u16) {
    buf[0..6].copy_from_slice(&dst);
    buf[6..12].copy_from_slice(&src);
    buf[12..14].copy_from_slice(&ethertype.to_be_bytes());
}

/// Build an ARP frame. Returns its length (42 bytes).
pub fn build_arp(buf: &mut [u8], eth_dst: [u8; 6], a: &Arp) -> Result<usize, NetError> {
    let n = ETH_HDR + ARP_LEN;
    let buf = buf.get_mut(..n).ok_or(NetError::MsgSize)?;
    eth(buf, eth_dst, a.sha, ETHERTYPE_ARP);
    let p = &mut buf[ETH_HDR..];
    p[0..2].copy_from_slice(&1u16.to_be_bytes());
    p[2..4].copy_from_slice(&ETHERTYPE_IPV4.to_be_bytes());
    p[4] = 6;
    p[5] = 4;
    p[6..8].copy_from_slice(&a.oper.to_be_bytes());
    p[8..14].copy_from_slice(&a.sha);
    p[14..18].copy_from_slice(&a.spa.0);
    p[18..24].copy_from_slice(&a.tha);
    p[24..28].copy_from_slice(&a.tpa.0);
    Ok(n)
}

/// Build an Ethernet/IPv4/UDP frame with both checksums. Returns its length.
pub fn build_udp(
    buf: &mut [u8],
    src_mac: [u8; 6],
    dst_mac: [u8; 6],
    src: SockAddr,
    dst: SockAddr,
    ip_id: u16,
    payload: &[u8],
) -> Result<usize, NetError> {
    if payload.len() > MAX_UDP {
        return Err(NetError::MsgSize);
    }
    let udp_len = UDP_HDR + payload.len();
    let ip_len = IP_HDR + udp_len;
    let n = ETH_HDR + ip_len;
    let buf = buf.get_mut(..n).ok_or(NetError::MsgSize)?;
    eth(buf, dst_mac, src_mac, ETHERTYPE_IPV4);
    let ip = &mut buf[ETH_HDR..];
    ip[0] = 0x45;
    ip[1] = 0;
    ip[2..4].copy_from_slice(&(ip_len as u16).to_be_bytes());
    ip[4..6].copy_from_slice(&ip_id.to_be_bytes());
    ip[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // DF, offset 0
    ip[8] = 64;
    ip[9] = PROTO_UDP;
    ip[10..12].fill(0);
    ip[12..16].copy_from_slice(&src.ip.0);
    ip[16..20].copy_from_slice(&dst.ip.0);
    let c = !fold(sum(0, &ip[..IP_HDR]));
    ip[10..12].copy_from_slice(&c.to_be_bytes());
    let u = &mut ip[IP_HDR..];
    u[0..2].copy_from_slice(&src.port.to_be_bytes());
    u[2..4].copy_from_slice(&dst.port.to_be_bytes());
    u[4..6].copy_from_slice(&(udp_len as u16).to_be_bytes());
    u[6..8].fill(0);
    u[8..udp_len].copy_from_slice(payload);
    let c = udp_checksum(src.ip, dst.ip, &u[..udp_len]);
    u[6..8].copy_from_slice(&c.to_be_bytes());
    Ok(n)
}

pub fn parse(f: &[u8]) -> Result<Frame<'_>, WireError> {
    if f.len() < ETH_HDR {
        return Err(WireError::Short);
    }
    let dst_mac = mac_at(f, 0);
    let src_mac = mac_at(f, 6);
    let ethertype = be16(f, 12);
    let p = &f[ETH_HDR..];
    let body = match ethertype {
        ETHERTYPE_ARP => Body::Arp(parse_arp(p)?),
        ETHERTYPE_IPV4 => parse_ipv4(p)?,
        t => Body::Other(t),
    };
    Ok(Frame {
        dst_mac,
        src_mac,
        body,
    })
}

fn parse_arp(p: &[u8]) -> Result<Arp, WireError> {
    if p.len() < ARP_LEN {
        return Err(WireError::Short);
    }
    if be16(p, 0) != 1 || be16(p, 2) != ETHERTYPE_IPV4 || p[4] != 6 || p[5] != 4 {
        return Err(WireError::BadArp);
    }
    let oper = be16(p, 6);
    if oper != ARP_REQUEST && oper != ARP_REPLY {
        return Err(WireError::BadArp);
    }
    Ok(Arp {
        oper,
        sha: mac_at(p, 8),
        spa: ip_at(p, 14),
        tha: mac_at(p, 18),
        tpa: ip_at(p, 24),
    })
}

fn parse_ipv4(p: &[u8]) -> Result<Body<'_>, WireError> {
    if p.len() < IP_HDR {
        return Err(WireError::Short);
    }
    if p[0] != 0x45 {
        return Err(WireError::BadIpHeader);
    }
    let total = usize::from(be16(p, 2));
    if total < IP_HDR || total > p.len() {
        return Err(WireError::BadIpHeader);
    }
    if fold(sum(0, &p[..IP_HDR])) != 0xffff {
        return Err(WireError::IpChecksum);
    }
    if be16(p, 6) & 0x3fff != 0 {
        return Err(WireError::Fragment);
    }
    let src = ip_at(p, 12);
    let dst = ip_at(p, 16);
    let proto = p[9];
    if proto != PROTO_UDP {
        return Ok(Body::Ipv4 { src, dst, proto });
    }
    let u = &p[IP_HDR..total];
    if u.len() < UDP_HDR {
        return Err(WireError::BadUdpLength);
    }
    let ulen = usize::from(be16(u, 4));
    if ulen < UDP_HDR || ulen > u.len() {
        return Err(WireError::BadUdpLength);
    }
    let u = &u[..ulen];
    if be16(u, 6) != 0 && fold(udp_sum_for_check(src, dst, u)) != 0xffff {
        return Err(WireError::UdpChecksum);
    }
    Ok(Body::Udp(Udp {
        src: SockAddr::new(src, be16(u, 0)),
        dst: SockAddr::new(dst, be16(u, 2)),
        payload: &u[UDP_HDR..],
    }))
}

fn udp_sum_for_check(src: Ipv4, dst: Ipv4, u: &[u8]) -> u32 {
    let mut acc = sum(0, &src.0);
    acc = sum(acc, &dst.0);
    acc += u32::from(PROTO_UDP);
    acc += u.len() as u32;
    sum(acc, u)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [u8; 6] = [0x52, 0x54, 0, 0x88, 0, 2];
    const B: [u8; 6] = [0x52, 0x54, 0, 0x88, 0, 1];

    fn udp_frame(payload: &[u8]) -> Vec<u8> {
        let mut buf = vec![0; MAX_FRAME];
        let n = build_udp(
            &mut buf,
            A,
            B,
            SockAddr::new(Ipv4::new(10, 0, 88, 2), 40000),
            SockAddr::new(Ipv4::new(10, 0, 88, 1), 53),
            7,
            payload,
        )
        .unwrap();
        buf.truncate(n);
        buf
    }

    #[test]
    fn udp_round_trip() {
        let f = udp_frame(b"hello");
        let p = parse(&f).unwrap();
        assert_eq!(p.dst_mac, B);
        let Body::Udp(u) = p.body else { panic!() };
        assert_eq!(u.payload, b"hello");
        assert_eq!(u.dst.port, 53);
        // Odd and empty payloads checksum too.
        for pl in [&b""[..], b"abc", &[0xffu8; 1472]] {
            assert!(matches!(parse(&udp_frame(pl)).unwrap().body, Body::Udp(_)));
        }
        let mut big = vec![0; 2000];
        assert_eq!(
            build_udp(
                &mut big,
                A,
                B,
                SockAddr::default(),
                SockAddr::default(),
                0,
                &[0; 1473]
            ),
            Err(NetError::MsgSize)
        );
    }

    /// Known-answer test: the IPv4 header checksum example from RFC 1071-style hand
    /// computation for this exact header.
    #[test]
    fn ip_checksum_known_answer() {
        let f = udp_frame(b"");
        // 45 00 0028? -> total 28; recompute independently.
        let ip = &f[ETH_HDR..ETH_HDR + IP_HDR];
        let mut acc: u32 = 0;
        for i in (0..20).step_by(2) {
            if i != 10 {
                acc += u32::from(u16::from_be_bytes([ip[i], ip[i + 1]]));
            }
        }
        while acc > 0xffff {
            acc = (acc & 0xffff) + (acc >> 16);
        }
        assert_eq!(!(acc as u16), u16::from_be_bytes([ip[10], ip[11]]));
    }

    #[test]
    fn rejects_corruption() {
        let good = udp_frame(b"payload");
        let mut f = good.clone();
        f[ETH_HDR + 15] ^= 1; // source address byte
        assert_eq!(parse(&f), Err(WireError::IpChecksum));
        let mut f = good.clone();
        let last = f.len() - 1;
        f[last] ^= 1;
        assert_eq!(parse(&f), Err(WireError::UdpChecksum));
        let mut f = good.clone();
        f[ETH_HDR] = 0x46;
        assert_eq!(parse(&f), Err(WireError::BadIpHeader));
        let f = &good[..good.len() - 1];
        assert_eq!(parse(f), Err(WireError::BadIpHeader), "truncated");
        assert_eq!(parse(&good[..10]), Err(WireError::Short));
        // A fragment (MF set), with the checksum fixed up, is still refused.
        let mut f = good.clone();
        f[ETH_HDR + 6] = 0x20;
        f[ETH_HDR + 10] = 0;
        f[ETH_HDR + 11] = 0;
        let c = !fold(sum(0, &f[ETH_HDR..ETH_HDR + IP_HDR]));
        f[ETH_HDR + 10..ETH_HDR + 12].copy_from_slice(&c.to_be_bytes());
        assert_eq!(parse(&f), Err(WireError::Fragment));
        // UDP length larger than the IP payload.
        let mut f = good.clone();
        f[ETH_HDR + IP_HDR + 4] = 0x05;
        assert_eq!(parse(&f), Err(WireError::BadUdpLength));
    }

    #[test]
    fn arp_round_trip_and_rejects() {
        let a = Arp {
            oper: ARP_REQUEST,
            sha: A,
            spa: Ipv4::new(10, 0, 88, 2),
            tha: [0; 6],
            tpa: Ipv4::new(10, 0, 88, 1),
        };
        let mut buf = [0u8; 64];
        let n = build_arp(&mut buf, BROADCAST_MAC, &a).unwrap();
        assert_eq!(n, 42);
        assert_eq!(parse(&buf[..n]).unwrap().body, Body::Arp(a));
        let mut bad = buf;
        bad[ETH_HDR + 7] = 9;
        assert_eq!(parse(&bad[..n]), Err(WireError::BadArp));
        assert_eq!(parse(&buf[..n - 1]), Err(WireError::Short));
    }
}
