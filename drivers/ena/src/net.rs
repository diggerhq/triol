//! A minimal IPv4 client over any [`Nic`]: ARP, IPv4, UDP, a DHCP client and one outbound
//! TCP handshake. Enough to prove a network driver on a cloud VPC; not a TCP stack.
//!
//! Original code written from RFC 791 (IPv4), RFC 826 (ARP), RFC 768 (UDP), RFC 793/9293
//! (TCP), RFC 2131/2132 (DHCP) and RFC 1071 (checksum). Nothing here is ENA-specific; AZ07
//! (netvsc) needs the same, so the coordinator may move it to a shared path.

use core::fmt;

/// What the stack needs from a network driver.
pub trait Nic {
    fn mac(&self) -> [u8; 6];
    /// Queue one Ethernet frame; false if it could not be queued.
    fn send(&mut self, frame: &[u8]) -> bool;
    fn recv(&mut self, out: &mut [u8]) -> Option<usize>;
    /// Let about `us` microseconds pass and service the device.
    fn idle(&mut self, us: u32);
    fn log(&mut self, args: fmt::Arguments<'_>);
}

pub const ETH_IP: u16 = 0x0800;
pub const ETH_ARP: u16 = 0x0806;
pub const PROTO_TCP: u8 = 6;
pub const PROTO_UDP: u8 = 17;
pub const BROADCAST: [u8; 6] = [0xff; 6];
pub const DHCP_CLIENT: u16 = 68;
pub const DHCP_SERVER: u16 = 67;
pub const DHCP_COOKIE: [u8; 4] = [99, 130, 83, 99];
pub const TCP_FIN: u8 = 0x01;
pub const TCP_SYN: u8 = 0x02;
pub const TCP_RST: u8 = 0x04;
pub const TCP_ACK: u8 = 0x10;

const RETRY_MS: u32 = 1000;
const TRIES: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    TxFailed,
    DhcpTimeout,
    DhcpNak,
    ArpTimeout,
    TcpTimeout,
    TcpRefused,
    NoLease,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lease {
    pub ip: [u8; 4],
    pub mask: [u8; 4],
    pub router: [u8; 4],
    pub dns: [u8; 4],
    pub server: [u8; 4],
    pub seconds: u32,
}

/// Dropped-frame counters of the stack (the driver's own counters are separate).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NetStats {
    pub rx_frames: u64,
    pub bad_eth: u64,
    pub bad_ip: u64,
    pub bad_udp: u64,
    pub bad_tcp: u64,
    pub bad_arp: u64,
    pub bad_dhcp: u64,
    pub ignored: u64,
}

pub struct Ip(pub [u8; 4]);
impl fmt::Display for Ip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let a = self.0;
        write!(f, "{}.{}.{}.{}", a[0], a[1], a[2], a[3])
    }
}

/// RFC 1071 one's-complement sum, folded; `init` carries a pseudo-header sum.
pub fn csum(data: &[u8], init: u32) -> u16 {
    let mut s = init;
    let mut i = 0;
    while i + 1 < data.len() {
        s += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        s += (data[i] as u32) << 8;
    }
    while s >> 16 != 0 {
        s = (s & 0xffff) + (s >> 16);
    }
    !(s as u16)
}

pub fn pseudo(src: [u8; 4], dst: [u8; 4], proto: u8, len: usize) -> u32 {
    let w = |a: [u8; 4]| {
        u16::from_be_bytes([a[0], a[1]]) as u32 + u16::from_be_bytes([a[2], a[3]]) as u32
    };
    w(src) + w(dst) + proto as u32 + len as u32
}

fn be16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn ip4(b: &[u8], o: usize) -> [u8; 4] {
    [b[o], b[o + 1], b[o + 2], b[o + 3]]
}

/// Write Ethernet + IPv4 headers for a payload already at `f[34..34+plen]`; returns the
/// frame length.
#[allow(clippy::too_many_arguments)]
fn ip_frame(
    f: &mut [u8],
    dmac: [u8; 6],
    smac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    proto: u8,
    plen: usize,
    id: u16,
) -> usize {
    f[0..6].copy_from_slice(&dmac);
    f[6..12].copy_from_slice(&smac);
    f[12..14].copy_from_slice(&ETH_IP.to_be_bytes());
    let h = &mut f[14..34];
    h.fill(0);
    h[0] = 0x45;
    h[2..4].copy_from_slice(&((20 + plen) as u16).to_be_bytes());
    h[4..6].copy_from_slice(&id.to_be_bytes());
    h[6] = 0x40; // DF
    h[8] = 64;
    h[9] = proto;
    h[12..16].copy_from_slice(&src);
    h[16..20].copy_from_slice(&dst);
    let c = csum(h, 0);
    h[10..12].copy_from_slice(&c.to_be_bytes());
    34 + plen
}

/// A received IPv4 datagram, validated.
struct Dgram<'a> {
    src_mac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    proto: u8,
    payload: &'a [u8],
}

pub struct Net {
    ip: [u8; 4],
    lease: Option<Lease>,
    arp: [([u8; 4], [u8; 6]); 4],
    ip_id: u16,
    pub stats: NetStats,
}

impl Default for Net {
    fn default() -> Self {
        Self::new()
    }
}

impl Net {
    pub fn new() -> Self {
        Net {
            ip: [0; 4],
            lease: None,
            arp: [([0; 4], [0; 6]); 4],
            ip_id: 1,
            stats: NetStats::default(),
        }
    }

    pub fn lease(&self) -> Option<Lease> {
        self.lease
    }

    fn next_id(&mut self) -> u16 {
        self.ip_id = self.ip_id.wrapping_add(1);
        self.ip_id
    }

    /// Parse one frame; answers ARP requests for our address and learns ARP replies.
    fn input<'a, N: Nic>(&mut self, nic: &mut N, f: &'a [u8]) -> Option<Dgram<'a>> {
        self.stats.rx_frames += 1;
        if f.len() < 14 {
            self.stats.bad_eth += 1;
            return None;
        }
        let mac = nic.mac();
        if f[0..6] != mac && f[0..6] != BROADCAST {
            self.stats.ignored += 1;
            return None;
        }
        let mut src_mac = [0u8; 6];
        src_mac.copy_from_slice(&f[6..12]);
        match be16(f, 12) {
            ETH_ARP => {
                self.arp_input(nic, &f[14..]);
                None
            }
            ETH_IP => {
                let p = &f[14..];
                if p.len() < 20 || p[0] >> 4 != 4 {
                    self.stats.bad_ip += 1;
                    return None;
                }
                let ihl = (p[0] & 0xf) as usize * 4;
                let tot = be16(p, 2) as usize;
                if ihl < 20 || tot < ihl || tot > p.len() || csum(&p[..ihl], 0) != 0 {
                    self.stats.bad_ip += 1;
                    return None;
                }
                if be16(p, 6) & 0x3fff != 0 {
                    // Fragments are not reassembled.
                    self.stats.bad_ip += 1;
                    return None;
                }
                let dst = ip4(p, 16);
                if self.ip != [0; 4] && dst != self.ip && dst != [255; 4] {
                    self.stats.ignored += 1;
                    return None;
                }
                Some(Dgram {
                    src_mac,
                    src: ip4(p, 12),
                    dst,
                    proto: p[9],
                    payload: &p[ihl..tot],
                })
            }
            _ => {
                self.stats.ignored += 1;
                None
            }
        }
    }

    fn arp_input<N: Nic>(&mut self, nic: &mut N, a: &[u8]) {
        if a.len() < 28 || be16(a, 0) != 1 || be16(a, 2) != ETH_IP || a[4] != 6 || a[5] != 4 {
            self.stats.bad_arp += 1;
            return;
        }
        let op = be16(a, 6);
        let mut sha = [0u8; 6];
        sha.copy_from_slice(&a[8..14]);
        let spa = ip4(a, 14);
        let tpa = ip4(a, 24);
        if self.ip == [0; 4] || tpa != self.ip {
            self.stats.ignored += 1;
            return;
        }
        self.learn(spa, sha);
        if op == 1 {
            let mut f = [0u8; 42];
            self.arp_frame(&mut f, nic.mac(), 2, sha, spa);
            nic.send(&f);
        }
    }

    fn learn(&mut self, ip: [u8; 4], mac: [u8; 6]) {
        if let Some(e) = self.arp.iter_mut().find(|e| e.0 == ip) {
            e.1 = mac;
            return;
        }
        self.arp.rotate_right(1);
        self.arp[0] = (ip, mac);
    }

    fn arp_frame(&self, f: &mut [u8; 42], mac: [u8; 6], op: u16, tha: [u8; 6], tpa: [u8; 4]) {
        f[0..6].copy_from_slice(if op == 1 { &BROADCAST } else { &tha });
        f[6..12].copy_from_slice(&mac);
        f[12..14].copy_from_slice(&ETH_ARP.to_be_bytes());
        f[14..16].copy_from_slice(&1u16.to_be_bytes());
        f[16..18].copy_from_slice(&ETH_IP.to_be_bytes());
        f[18] = 6;
        f[19] = 4;
        f[20..22].copy_from_slice(&op.to_be_bytes());
        f[22..28].copy_from_slice(&mac);
        f[28..32].copy_from_slice(&self.ip);
        f[32..38].copy_from_slice(if op == 1 { &[0; 6] } else { &tha });
        f[38..42].copy_from_slice(&tpa);
    }

    /// Run DHCP (DISCOVER, OFFER, REQUEST, ACK) and configure the address.
    pub fn dhcp<N: Nic>(&mut self, nic: &mut N, xid: u32) -> Result<Lease, NetError> {
        let mac = nic.mac();
        let mut offer: Option<Lease> = None;
        for _ in 0..TRIES {
            let (ty, req) = match offer {
                None => (1u8, None),
                Some(o) => (3u8, Some(o)),
            };
            let mut f = [0u8; 400];
            let n = dhcp_msg(&mut f, mac, xid, ty, req, self.next_id());
            if !nic.send(&f[..n]) {
                return Err(NetError::TxFailed);
            }
            let mut buf = [0u8; 2048];
            for _ in 0..RETRY_MS {
                while let Some(len) = nic.recv(&mut buf) {
                    let Some(d) = self.input(nic, &buf[..len]) else {
                        continue;
                    };
                    let Some((sport, dport, data)) = self.udp(&d) else {
                        continue;
                    };
                    if sport != DHCP_SERVER || dport != DHCP_CLIENT {
                        self.stats.ignored += 1;
                        continue;
                    }
                    let Some((mty, l)) = parse_dhcp(data, xid, mac) else {
                        self.stats.bad_dhcp += 1;
                        continue;
                    };
                    match (mty, offer) {
                        (2, None) => {
                            offer = Some(l);
                            break;
                        }
                        (5, Some(o)) if l.ip == o.ip => {
                            self.ip = l.ip;
                            self.lease = Some(l);
                            self.learn(l.server, d.src_mac);
                            nic.log(format_args!(
                                "dhcp: lease {} mask {} router {} dns {} server {} for {}s",
                                Ip(l.ip),
                                Ip(l.mask),
                                Ip(l.router),
                                Ip(l.dns),
                                Ip(l.server),
                                l.seconds
                            ));
                            return Ok(l);
                        }
                        (6, Some(_)) => return Err(NetError::DhcpNak),
                        _ => self.stats.ignored += 1,
                    }
                }
                if offer.is_some() && ty == 1 {
                    break;
                }
                nic.idle(1000);
            }
            if let (Some(o), 1) = (offer, ty) {
                nic.log(format_args!(
                    "dhcp: offer {} from {}",
                    Ip(o.ip),
                    Ip(o.server)
                ));
            }
        }
        Err(NetError::DhcpTimeout)
    }

    fn udp<'a>(&mut self, d: &Dgram<'a>) -> Option<(u16, u16, &'a [u8])> {
        if d.proto != PROTO_UDP {
            self.stats.ignored += 1;
            return None;
        }
        let u = d.payload;
        if u.len() < 8 || (be16(u, 4) as usize) < 8 || be16(u, 4) as usize > u.len() {
            self.stats.bad_udp += 1;
            return None;
        }
        let ulen = be16(u, 4) as usize;
        if be16(u, 6) != 0 && csum(&u[..ulen], pseudo(d.src, d.dst, PROTO_UDP, ulen)) != 0 {
            self.stats.bad_udp += 1;
            return None;
        }
        Some((be16(u, 0), be16(u, 2), &u[8..ulen]))
    }

    fn resolve<N: Nic>(&mut self, nic: &mut N, ip: [u8; 4]) -> Result<[u8; 6], NetError> {
        for _ in 0..TRIES {
            if let Some(e) = self.arp.iter().find(|e| e.0 == ip && e.1 != [0; 6]) {
                return Ok(e.1);
            }
            let mut f = [0u8; 42];
            self.arp_frame(&mut f, nic.mac(), 1, [0; 6], ip);
            if !nic.send(&f) {
                return Err(NetError::TxFailed);
            }
            let mut buf = [0u8; 2048];
            for _ in 0..RETRY_MS {
                while let Some(len) = nic.recv(&mut buf) {
                    if self.input(nic, &buf[..len]).is_some() {
                        self.stats.ignored += 1;
                    }
                }
                if self.arp.iter().any(|e| e.0 == ip && e.1 != [0; 6]) {
                    break;
                }
                nic.idle(1000);
            }
        }
        self.arp
            .iter()
            .find(|e| e.0 == ip && e.1 != [0; 6])
            .map(|e| e.1)
            .ok_or(NetError::ArpTimeout)
    }

    #[allow(clippy::too_many_arguments)]
    fn tcp_send<N: Nic>(
        &mut self,
        nic: &mut N,
        dmac: [u8; 6],
        dst: [u8; 4],
        ports: (u16, u16),
        seq: u32,
        ack: u32,
        flags: u8,
    ) -> bool {
        let mut f = [0u8; 34 + 24];
        let syn = flags & TCP_SYN != 0;
        let hl = if syn { 24 } else { 20 };
        {
            let t = &mut f[34..34 + hl];
            t[0..2].copy_from_slice(&ports.0.to_be_bytes());
            t[2..4].copy_from_slice(&ports.1.to_be_bytes());
            t[4..8].copy_from_slice(&seq.to_be_bytes());
            t[8..12].copy_from_slice(&ack.to_be_bytes());
            t[12] = ((hl / 4) as u8) << 4;
            t[13] = flags;
            t[14..16].copy_from_slice(&64240u16.to_be_bytes());
            if syn {
                t[20..24].copy_from_slice(&[2, 4, 0x05, 0xb4]); // MSS 1460
            }
            let c = csum(t, pseudo(self.ip, dst, PROTO_TCP, hl));
            t[16..18].copy_from_slice(&c.to_be_bytes());
        }
        let id = self.next_id();
        let n = ip_frame(&mut f, dmac, nic.mac(), self.ip, dst, PROTO_TCP, hl, id);
        nic.send(&f[..n])
    }

    /// Open one TCP connection to `dst:port` (SYN, SYN-ACK, ACK), then close it with RST.
    /// Returns the peer's initial sequence number.
    pub fn tcp_handshake<N: Nic>(
        &mut self,
        nic: &mut N,
        dst: [u8; 4],
        port: u16,
        sport: u16,
        isn: u32,
    ) -> Result<u32, NetError> {
        let l = self.lease.ok_or(NetError::NoLease)?;
        let on_link = (0..4).all(|i| dst[i] & l.mask[i] == l.ip[i] & l.mask[i]);
        let hop = if on_link { dst } else { l.router };
        let dmac = self.resolve(nic, hop)?;
        let mut buf = [0u8; 2048];
        for _ in 0..TRIES {
            if !self.tcp_send(nic, dmac, dst, (sport, port), isn, 0, TCP_SYN) {
                return Err(NetError::TxFailed);
            }
            for _ in 0..RETRY_MS {
                while let Some(len) = nic.recv(&mut buf) {
                    let Some(d) = self.input(nic, &buf[..len]) else {
                        continue;
                    };
                    if d.proto != PROTO_TCP || d.src != dst {
                        self.stats.ignored += 1;
                        continue;
                    }
                    let t = d.payload;
                    if t.len() < 20
                        || ((t[12] >> 4) as usize) * 4 < 20
                        || ((t[12] >> 4) as usize) * 4 > t.len()
                        || csum(t, pseudo(d.src, d.dst, PROTO_TCP, t.len())) != 0
                    {
                        self.stats.bad_tcp += 1;
                        continue;
                    }
                    if be16(t, 0) != port || be16(t, 2) != sport {
                        self.stats.ignored += 1;
                        continue;
                    }
                    let (seq, ack, fl) = (be32(t, 4), be32(t, 8), t[13]);
                    if fl & TCP_ACK == 0 || ack != isn.wrapping_add(1) {
                        self.stats.bad_tcp += 1;
                        continue;
                    }
                    if fl & TCP_RST != 0 {
                        nic.log(format_args!("tcp: {}:{} refused", Ip(dst), port));
                        return Err(NetError::TcpRefused);
                    }
                    if fl & TCP_SYN == 0 {
                        self.stats.bad_tcp += 1;
                        continue;
                    }
                    let a = seq.wrapping_add(1);
                    if !self.tcp_send(
                        nic,
                        dmac,
                        dst,
                        (sport, port),
                        isn.wrapping_add(1),
                        a,
                        TCP_ACK,
                    ) {
                        return Err(NetError::TxFailed);
                    }
                    nic.log(format_args!(
                        "tcp: handshake with {}:{} complete (local {}:{}, isn {:#x}, peer isn {:#x})",
                        Ip(dst), port, Ip(self.ip), sport, isn, seq
                    ));
                    self.tcp_send(
                        nic,
                        dmac,
                        dst,
                        (sport, port),
                        isn.wrapping_add(1),
                        a,
                        TCP_RST | TCP_ACK,
                    );
                    return Ok(seq);
                }
                nic.idle(1000);
            }
        }
        Err(NetError::TcpTimeout)
    }
}

/// Build a DHCP DISCOVER (1) or REQUEST (3) as a full broadcast frame.
fn dhcp_msg(
    f: &mut [u8; 400],
    mac: [u8; 6],
    xid: u32,
    ty: u8,
    req: Option<Lease>,
    id: u16,
) -> usize {
    let b = &mut f[42..];
    b[0] = 1;
    b[1] = 1;
    b[2] = 6;
    b[4..8].copy_from_slice(&xid.to_be_bytes());
    b[10..12].copy_from_slice(&0x8000u16.to_be_bytes());
    b[28..34].copy_from_slice(&mac);
    b[236..240].copy_from_slice(&DHCP_COOKIE);
    let mut o = 240;
    let mut opt = |b: &mut [u8], code: u8, v: &[u8]| {
        b[o] = code;
        b[o + 1] = v.len() as u8;
        b[o + 2..o + 2 + v.len()].copy_from_slice(v);
        o += 2 + v.len();
    };
    opt(b, 53, &[ty]);
    opt(b, 61, &[1, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]]);
    if let Some(l) = req {
        opt(b, 50, &l.ip);
        opt(b, 54, &l.server);
    }
    opt(b, 55, &[1, 3, 6, 51, 54]);
    b[o] = 255;
    let blen = (o + 1).max(300);
    let ulen = 8 + blen;
    let u = &mut f[34..42];
    u[0..2].copy_from_slice(&DHCP_CLIENT.to_be_bytes());
    u[2..4].copy_from_slice(&DHCP_SERVER.to_be_bytes());
    u[4..6].copy_from_slice(&(ulen as u16).to_be_bytes());
    let c = csum(&f[34..34 + ulen], pseudo([0; 4], [255; 4], PROTO_UDP, ulen));
    f[40..42].copy_from_slice(&(if c == 0 { 0xffff } else { c }).to_be_bytes());
    ip_frame(
        &mut f[..],
        BROADCAST,
        mac,
        [0; 4],
        [255; 4],
        PROTO_UDP,
        ulen,
        id,
    )
}

/// Parse a BOOTREPLY for `xid`/`mac`; returns (message type, lease fields).
fn parse_dhcp(b: &[u8], xid: u32, mac: [u8; 6]) -> Option<(u8, Lease)> {
    if b.len() < 240
        || b[0] != 2
        || be32(b, 4) != xid
        || b[28..34] != mac
        || b[236..240] != DHCP_COOKIE
    {
        return None;
    }
    let mut l = Lease {
        ip: ip4(b, 16),
        ..Lease::default()
    };
    let mut ty = 0;
    let mut o = 240;
    loop {
        let code = *b.get(o)?;
        if code == 255 {
            break;
        }
        if code == 0 {
            o += 1;
            continue;
        }
        let len = *b.get(o + 1)? as usize;
        let v = b.get(o + 2..o + 2 + len)?;
        match (code, len) {
            (53, 1) => ty = v[0],
            (1, 4) => l.mask = ip4(v, 0),
            (3, n) if n >= 4 => l.router = ip4(v, 0),
            (6, n) if n >= 4 => l.dns = ip4(v, 0),
            (54, 4) => l.server = ip4(v, 0),
            (51, 4) => l.seconds = be32(v, 0),
            (53 | 1 | 54 | 51, _) => return None,
            _ => {}
        }
        o += 2 + len;
    }
    if ty == 0 || (ty != 6 && (l.ip == [0; 4] || l.server == [0; 4])) {
        return None;
    }
    Some((ty, l))
}
