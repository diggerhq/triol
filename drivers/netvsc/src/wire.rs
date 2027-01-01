//! Ethernet II, ARP, IPv4, UDP, TCP and DHCP: encoders and checked parsers.
//!
//! From the public RFCs (826 ARP, 791 IPv4, 768 UDP, 793/9293 TCP, 1071 checksum,
//! 2131/2132 DHCP). Parsers never index past the frame: every length and header field is
//! checked first, and a frame that fails any check yields `None` (the caller counts it).
//! Multi-byte network fields are big-endian.

pub type Mac = [u8; 6];
pub type Ip = [u8; 4];

pub const BROADCAST: Mac = [0xff; 6];
pub const ETH_LEN: usize = 14;
pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const IPV4_LEN: usize = 20;
pub const UDP_LEN: usize = 8;
pub const TCP_LEN: usize = 20;
pub const PROTO_TCP: u8 = 6;
pub const PROTO_UDP: u8 = 17;

pub const TCP_FIN: u8 = 0x01;
pub const TCP_SYN: u8 = 0x02;
pub const TCP_RST: u8 = 0x04;
pub const TCP_ACK: u8 = 0x10;

fn be16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_be_bytes());
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_be_bytes());
}
fn ip_at(b: &[u8], o: usize) -> Ip {
    [b[o], b[o + 1], b[o + 2], b[o + 3]]
}
fn mac_at(b: &[u8], o: usize) -> Mac {
    let mut m = [0; 6];
    m.copy_from_slice(&b[o..o + 6]);
    m
}

/// RFC 1071 one's-complement sum, folded and complemented. `init` is a partial sum.
pub fn checksum(data: &[u8], init: u32) -> u16 {
    let mut s = init;
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        s += u32::from(u16::from_be_bytes([c[0], c[1]]));
        s = (s & 0xffff) + (s >> 16);
    }
    if let [last] = chunks.remainder() {
        s += u32::from(*last) << 8;
    }
    while s >> 16 != 0 {
        s = (s & 0xffff) + (s >> 16);
    }
    !(s as u16)
}

fn pseudo(src: Ip, dst: Ip, proto: u8, len: usize) -> u32 {
    let mut s = 0u32;
    for p in [src, dst] {
        s += u32::from(u16::from_be_bytes([p[0], p[1]]));
        s += u32::from(u16::from_be_bytes([p[2], p[3]]));
    }
    s + u32::from(proto) + len as u32
}

pub fn eth(out: &mut [u8], dst: Mac, src: Mac, ethertype: u16) {
    out[0..6].copy_from_slice(&dst);
    out[6..12].copy_from_slice(&src);
    put16(out, 12, ethertype);
}

/// `(dst, src, ethertype)`; `None` when shorter than a header.
pub fn parse_eth(f: &[u8]) -> Option<(Mac, Mac, u16)> {
    (f.len() >= ETH_LEN).then(|| (mac_at(f, 0), mac_at(f, 6), be16(f, 12)))
}

pub const ARP_FRAME_LEN: usize = ETH_LEN + 28;
pub const ARP_REQUEST: u16 = 1;
pub const ARP_REPLY: u16 = 2;

pub fn arp(out: &mut [u8], op: u16, sha: Mac, spa: Ip, tha: Mac, tpa: Ip) -> usize {
    let dst = if op == ARP_REQUEST { BROADCAST } else { tha };
    eth(out, dst, sha, ETHERTYPE_ARP);
    let a = &mut out[ETH_LEN..ARP_FRAME_LEN];
    put16(a, 0, 1); // Ethernet
    put16(a, 2, ETHERTYPE_IPV4);
    a[4] = 6;
    a[5] = 4;
    put16(a, 6, op);
    a[8..14].copy_from_slice(&sha);
    a[14..18].copy_from_slice(&spa);
    a[18..24].copy_from_slice(&tha);
    a[24..28].copy_from_slice(&tpa);
    ARP_FRAME_LEN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arp {
    pub op: u16,
    pub sha: Mac,
    pub spa: Ip,
    pub tpa: Ip,
}

pub fn parse_arp(f: &[u8]) -> Option<Arp> {
    let (_, _, t) = parse_eth(f)?;
    if t != ETHERTYPE_ARP || f.len() < ARP_FRAME_LEN {
        return None;
    }
    let a = &f[ETH_LEN..];
    if be16(a, 0) != 1 || be16(a, 2) != ETHERTYPE_IPV4 || a[4] != 6 || a[5] != 4 {
        return None;
    }
    Some(Arp {
        op: be16(a, 6),
        sha: mac_at(a, 8),
        spa: ip_at(a, 14),
        tpa: ip_at(a, 24),
    })
}

/// IPv4 header at `out[ETH_LEN..]` for `payload` bytes; DF set, TTL 64.
pub fn ipv4(out: &mut [u8], src: Ip, dst: Ip, proto: u8, payload: usize, id: u16) {
    let h = &mut out[ETH_LEN..ETH_LEN + IPV4_LEN];
    h.fill(0);
    h[0] = 0x45;
    put16(h, 2, (IPV4_LEN + payload) as u16);
    put16(h, 4, id);
    put16(h, 6, 0x4000);
    h[8] = 64;
    h[9] = proto;
    h[12..16].copy_from_slice(&src);
    h[16..20].copy_from_slice(&dst);
    let c = checksum(h, 0);
    put16(h, 10, c);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4 {
    pub src: Ip,
    pub dst: Ip,
    pub proto: u8,
    /// Payload as a range of the frame.
    pub start: usize,
    pub end: usize,
}

/// Checked IPv4: version 4, header length, total length within the frame, header checksum,
/// not a fragment. Options are skipped.
pub fn parse_ipv4(f: &[u8]) -> Option<Ipv4> {
    let (_, _, t) = parse_eth(f)?;
    if t != ETHERTYPE_IPV4 || f.len() < ETH_LEN + IPV4_LEN {
        return None;
    }
    let h = &f[ETH_LEN..];
    let ihl = usize::from(h[0] & 0xf) * 4;
    let total = usize::from(be16(h, 2));
    if h[0] >> 4 != 4 || ihl < IPV4_LEN || total < ihl || total > h.len() {
        return None;
    }
    if checksum(&h[..ihl], 0) != 0 {
        return None;
    }
    if be16(h, 6) & 0x3fff != 0 {
        return None; // MF set or non-zero offset
    }
    Some(Ipv4 {
        src: ip_at(h, 12),
        dst: ip_at(h, 16),
        proto: h[9],
        start: ETH_LEN + ihl,
        end: ETH_LEN + total,
    })
}

/// A whole UDP/IPv4/Ethernet frame around `payload`. Returns the frame length.
#[allow(clippy::too_many_arguments)]
pub fn udp(
    out: &mut [u8],
    src_mac: Mac,
    dst_mac: Mac,
    src: Ip,
    dst: Ip,
    sport: u16,
    dport: u16,
    payload: &[u8],
) -> usize {
    let ulen = UDP_LEN + payload.len();
    eth(out, dst_mac, src_mac, ETHERTYPE_IPV4);
    ipv4(out, src, dst, PROTO_UDP, ulen, 0);
    let u = &mut out[ETH_LEN + IPV4_LEN..ETH_LEN + IPV4_LEN + ulen];
    put16(u, 0, sport);
    put16(u, 2, dport);
    put16(u, 4, ulen as u16);
    put16(u, 6, 0);
    u[UDP_LEN..].copy_from_slice(payload);
    let c = checksum(u, pseudo(src, dst, PROTO_UDP, ulen));
    put16(u, 6, if c == 0 { 0xffff } else { c });
    ETH_LEN + IPV4_LEN + ulen
}

/// `(ip, sport, dport, payload range)` of a checked UDP datagram; a non-zero checksum must
/// verify.
pub fn parse_udp(f: &[u8]) -> Option<(Ipv4, u16, u16, usize, usize)> {
    let ip = parse_ipv4(f)?;
    if ip.proto != PROTO_UDP || ip.end - ip.start < UDP_LEN {
        return None;
    }
    let u = &f[ip.start..ip.end];
    let ulen = usize::from(be16(u, 4));
    if ulen < UDP_LEN || ulen > u.len() {
        return None;
    }
    if be16(u, 6) != 0 && checksum(&u[..ulen], pseudo(ip.src, ip.dst, PROTO_UDP, ulen)) != 0 {
        return None;
    }
    Some((
        ip,
        be16(u, 0),
        be16(u, 2),
        ip.start + UDP_LEN,
        ip.start + ulen,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpSeg {
    pub sport: u16,
    pub dport: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
}

/// A TCP segment with no payload (and an MSS option when SYN is set).
pub fn tcp(out: &mut [u8], src_mac: Mac, dst_mac: Mac, src: Ip, dst: Ip, s: &TcpSeg) -> usize {
    let opts = if s.flags & TCP_SYN != 0 { 4 } else { 0 };
    let tlen = TCP_LEN + opts;
    eth(out, dst_mac, src_mac, ETHERTYPE_IPV4);
    ipv4(out, src, dst, PROTO_TCP, tlen, 0);
    let t = &mut out[ETH_LEN + IPV4_LEN..ETH_LEN + IPV4_LEN + tlen];
    t.fill(0);
    put16(t, 0, s.sport);
    put16(t, 2, s.dport);
    put32(t, 4, s.seq);
    put32(t, 8, s.ack);
    t[12] = ((tlen / 4) as u8) << 4;
    t[13] = s.flags;
    put16(t, 14, s.window);
    if opts != 0 {
        t[20] = 2; // MSS
        t[21] = 4;
        put16(t, 22, 1460);
    }
    let c = checksum(t, pseudo(src, dst, PROTO_TCP, tlen));
    put16(t, 16, c);
    ETH_LEN + IPV4_LEN + tlen
}

/// A checked TCP segment: data offset within the segment, checksum verified.
pub fn parse_tcp(f: &[u8]) -> Option<(Ipv4, TcpSeg)> {
    let ip = parse_ipv4(f)?;
    if ip.proto != PROTO_TCP || ip.end - ip.start < TCP_LEN {
        return None;
    }
    let t = &f[ip.start..ip.end];
    let doff = usize::from(t[12] >> 4) * 4;
    if doff < TCP_LEN || doff > t.len() {
        return None;
    }
    if checksum(t, pseudo(ip.src, ip.dst, PROTO_TCP, t.len())) != 0 {
        return None;
    }
    Some((
        ip,
        TcpSeg {
            sport: be16(t, 0),
            dport: be16(t, 2),
            seq: be32(t, 4),
            ack: be32(t, 8),
            flags: t[13],
            window: be16(t, 14),
        },
    ))
}

// ---- DHCP (RFC 2131/2132) -------------------------------------------------------------

pub const DHCP_SERVER_PORT: u16 = 67;
pub const DHCP_CLIENT_PORT: u16 = 68;
pub const DHCP_FIXED: usize = 236;
pub const DHCP_COOKIE: u32 = 0x6382_5363;
pub const DHCPDISCOVER: u8 = 1;
pub const DHCPOFFER: u8 = 2;
pub const DHCPREQUEST: u8 = 3;
pub const DHCPACK: u8 = 5;
pub const DHCPNAK: u8 = 6;
/// BOOTP payload plus options the client sends; well under one frame.
pub const DHCP_MAX: usize = 300;

/// A client message: DISCOVER when `req` is `None`, else REQUEST for `(ip, server)`.
/// Broadcast flag set (no address yet). Returns the payload length.
pub fn dhcp_client(out: &mut [u8], xid: u32, mac: Mac, req: Option<(Ip, Ip)>) -> usize {
    out[..DHCP_MAX].fill(0);
    out[0] = 1; // BOOTREQUEST
    out[1] = 1; // Ethernet
    out[2] = 6;
    put32(out, 4, xid);
    put16(out, 10, 0x8000);
    out[28..34].copy_from_slice(&mac);
    put32(out, DHCP_FIXED, DHCP_COOKIE);
    let mut o = DHCP_FIXED + 4;
    let mut opt = |code: u8, val: &[u8]| {
        out[o] = code;
        out[o + 1] = val.len() as u8;
        out[o + 2..o + 2 + val.len()].copy_from_slice(val);
        o += 2 + val.len();
    };
    match req {
        None => opt(53, &[DHCPDISCOVER]),
        Some((ip, server)) => {
            opt(53, &[DHCPREQUEST]);
            opt(50, &ip);
            opt(54, &server);
        }
    }
    let mut cid = [1u8; 7];
    cid[1..].copy_from_slice(&mac);
    opt(61, &cid);
    opt(55, &[1, 3, 6, 51, 54]);
    out[o] = 255;
    o + 1
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DhcpReply {
    pub msg_type: u8,
    pub xid: u32,
    pub chaddr: Mac,
    pub yiaddr: Ip,
    pub server: Option<Ip>,
    pub mask: Option<Ip>,
    pub router: Option<Ip>,
    pub lease_secs: Option<u32>,
    pub dns: Option<Ip>,
}

/// A checked BOOTREPLY: fixed part present, cookie, options bounded by the payload
/// (pad and end handled; an option running past the end rejects the message).
pub fn parse_dhcp(p: &[u8]) -> Option<DhcpReply> {
    if p.len() < DHCP_FIXED + 4 || p[0] != 2 || p[1] != 1 || p[2] != 6 {
        return None;
    }
    if be32(p, DHCP_FIXED) != DHCP_COOKIE {
        return None;
    }
    let mut r = DhcpReply {
        xid: be32(p, 4),
        yiaddr: ip_at(p, 16),
        chaddr: mac_at(p, 28),
        ..Default::default()
    };
    let mut o = DHCP_FIXED + 4;
    while o < p.len() {
        let code = p[o];
        if code == 0 {
            o += 1;
            continue;
        }
        if code == 255 {
            break;
        }
        let len = usize::from(*p.get(o + 1)?);
        let v = p.get(o + 2..o + 2 + len)?;
        let ip = (len == 4).then(|| ip_at(v, 0));
        match code {
            53 if len == 1 => r.msg_type = v[0],
            54 => r.server = ip,
            1 => r.mask = ip,
            3 if len >= 4 => r.router = Some(ip_at(v, 0)),
            6 if len >= 4 => r.dns = Some(ip_at(v, 0)),
            51 if len == 4 => r.lease_secs = Some(be32(v, 0)),
            _ => {}
        }
        o += 2 + len;
    }
    (r.msg_type != 0).then_some(r)
}
