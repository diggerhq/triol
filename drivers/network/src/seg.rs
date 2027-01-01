//! UDP on one isolated segment, over any [`Nic`].
//!
//! The policy is checked before anything is transmitted: a denied destination costs no ARP
//! request and no frame. Received frames are accepted only from allowed hosts, addressed to
//! this station, and only for bound ports; everything else is dropped and counted. ARP is
//! answered only for allowed requesters. There is no gateway: nothing off the segment is
//! routable. TCP and ICMP on the segment belong to K06.
use crate::policy::{Route, Segment};
use crate::wire::{self, Arp, Body, ARP_REPLY, ARP_REQUEST, BROADCAST_MAC, MAX_FRAME, MAX_UDP};
use crate::{Env, Ipv4, NetError, Nic, Policy, SockAddr};

pub const UDP_SOCKETS: usize = 4;
pub const RX_QUEUE: usize = 2;
pub const ARP_ENTRIES: usize = 8;
/// ARP requests sent per resolution before `TimedOut`.
pub const ARP_TRIES: u64 = 3;
const EPHEMERAL_FIRST: u16 = 49152;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub tx_frames: u64,
    pub rx_frames: u64,
    pub denied: u64,
    pub dropped: u64,
    pub arp_requests: u64,
}

#[derive(Clone, Copy)]
struct Dgram {
    from: SockAddr,
    len: usize,
    data: [u8; MAX_UDP],
}

#[derive(Clone, Copy)]
struct UdpSock {
    port: Option<u16>,
    q: [Option<Dgram>; RX_QUEUE],
}

impl UdpSock {
    const FREE: UdpSock = UdpSock {
        port: None,
        q: [None; RX_QUEUE],
    };
}

/// A UDP socket handle on the segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usock(usize);

pub struct Endpoint<N: Nic> {
    nic: N,
    policy: Policy,
    seg: Segment,
    mac: [u8; 6],
    arp: [Option<(Ipv4, [u8; 6])>; ARP_ENTRIES],
    socks: [UdpSock; UDP_SOCKETS],
    pub stats: Stats,
    ip_id: u16,
    next_port: u16,
    frame: [u8; MAX_FRAME],
}

impl<N: Nic> Endpoint<N> {
    /// Fails with `NetDown` when the policy is disabled and `Invalid` when it has no segment:
    /// without both, no endpoint exists and the NIC is never used.
    pub fn new(nic: N, policy: Policy) -> Result<Self, NetError> {
        policy.check_enabled()?;
        let seg = *policy.segment().ok_or(NetError::Invalid)?;
        let mac = nic.mac();
        Ok(Self {
            nic,
            policy,
            seg,
            mac,
            arp: [None; ARP_ENTRIES],
            socks: [UdpSock::FREE; UDP_SOCKETS],
            stats: Stats::default(),
            ip_id: 1,
            next_port: EPHEMERAL_FIRST,
            frame: [0; MAX_FRAME],
        })
    }

    pub fn local_ip(&self) -> Ipv4 {
        self.seg.local
    }

    pub fn nic(&mut self) -> &mut N {
        &mut self.nic
    }

    /// Bind a UDP socket. Port 0 picks an ephemeral port.
    pub fn bind(&mut self, port: u16) -> Result<Usock, NetError> {
        let port = if port == 0 {
            let mut p = None;
            for _ in 0..(u16::MAX - EPHEMERAL_FIRST) {
                let c = self.next_port;
                self.next_port = if c == u16::MAX {
                    EPHEMERAL_FIRST
                } else {
                    c + 1
                };
                if !self.socks.iter().any(|s| s.port == Some(c)) {
                    p = Some(c);
                    break;
                }
            }
            p.ok_or(NetError::AddrInUse)?
        } else if self.socks.iter().any(|s| s.port == Some(port)) {
            return Err(NetError::AddrInUse);
        } else {
            port
        };
        let i = self
            .socks
            .iter()
            .position(|s| s.port.is_none())
            .ok_or(NetError::TooMany)?;
        self.socks[i] = UdpSock {
            port: Some(port),
            ..UdpSock::FREE
        };
        Ok(Usock(i))
    }

    pub fn close(&mut self, s: Usock) {
        if let Some(k) = self.socks.get_mut(s.0) {
            *k = UdpSock::FREE;
        }
    }

    pub fn local_port(&self, s: Usock) -> Result<u16, NetError> {
        self.socks
            .get(s.0)
            .and_then(|k| k.port)
            .ok_or(NetError::BadSocket)
    }

    fn allowed(&self, ip: Ipv4) -> bool {
        self.seg.allowed.contains(&Some(ip))
    }

    fn check_route(&mut self, dst: Ipv4) -> Result<(), NetError> {
        #[cfg(feature = "leak-policy")]
        {
            // NEGATIVE CONTROL ONLY: transmit to any destination.
            let _ = dst;
            return Ok(());
        }
        #[allow(unreachable_code)]
        match self.policy.route(dst) {
            Ok(Route::Segment) => Ok(()),
            Ok(Route::Loopback) => Err(NetError::Unsupported),
            Err(e) => {
                self.stats.denied += 1;
                Err(e)
            }
        }
    }

    fn arp_lookup(&self, ip: Ipv4) -> Option<[u8; 6]> {
        self.arp.iter().flatten().find(|e| e.0 == ip).map(|e| e.1)
    }

    fn arp_store(&mut self, ip: Ipv4, mac: [u8; 6]) {
        if let Some(e) = self.arp.iter_mut().flatten().find(|e| e.0 == ip) {
            e.1 = mac;
            return;
        }
        match self.arp.iter_mut().find(|e| e.is_none()) {
            Some(slot) => *slot = Some((ip, mac)),
            None => {
                self.arp.rotate_left(1);
                self.arp[ARP_ENTRIES - 1] = Some((ip, mac));
            }
        }
    }

    fn tx(&mut self, len: usize) -> Result<(), NetError> {
        self.nic.transmit(&self.frame[..len])?;
        self.stats.tx_frames += 1;
        Ok(())
    }

    fn send_arp(
        &mut self,
        oper: u16,
        eth_dst: [u8; 6],
        tha: [u8; 6],
        tpa: Ipv4,
    ) -> Result<(), NetError> {
        let a = Arp {
            oper,
            sha: self.mac,
            spa: self.seg.local,
            tha,
            tpa,
        };
        let n = wire::build_arp(&mut self.frame, eth_dst, &a)?;
        self.tx(n)
    }

    /// Receive and handle waiting frames (at most 32 per call).
    pub fn poll(&mut self) -> Result<(), NetError> {
        let mut buf = [0u8; MAX_FRAME];
        for _ in 0..32 {
            let Some(n) = self.nic.receive(&mut buf)? else {
                return Ok(());
            };
            self.stats.rx_frames += 1;
            self.handle(&buf[..n])?;
        }
        Ok(())
    }

    fn handle(&mut self, f: &[u8]) -> Result<(), NetError> {
        let Ok(fr) = wire::parse(f) else {
            self.stats.dropped += 1;
            return Ok(());
        };
        if fr.dst_mac != self.mac && fr.dst_mac != BROADCAST_MAC {
            self.stats.dropped += 1;
            return Ok(());
        }
        match fr.body {
            Body::Arp(a) if a.tpa == self.seg.local && self.allowed(a.spa) => {
                self.arp_store(a.spa, a.sha);
                if a.oper == ARP_REQUEST {
                    self.send_arp(ARP_REPLY, a.sha, a.sha, a.spa)?;
                }
            }
            Body::Udp(u) if u.dst.ip == self.seg.local && self.allowed(u.src.ip) => {
                let Some(k) = self.socks.iter_mut().find(|k| k.port == Some(u.dst.port)) else {
                    self.stats.dropped += 1;
                    return Ok(());
                };
                let Some(slot) = k.q.iter_mut().find(|q| q.is_none()) else {
                    self.stats.dropped += 1;
                    return Ok(());
                };
                let mut d = Dgram {
                    from: u.src,
                    len: u.payload.len(),
                    data: [0; MAX_UDP],
                };
                d.data[..d.len].copy_from_slice(u.payload);
                *slot = Some(d);
            }
            _ => self.stats.dropped += 1,
        }
        Ok(())
    }

    fn resolve_mac(
        &mut self,
        ip: Ipv4,
        env: &mut dyn Env,
        timeout: u64,
    ) -> Result<[u8; 6], NetError> {
        if let Some(m) = self.arp_lookup(ip) {
            return Ok(m);
        }
        let start = env.now();
        let step = (timeout / ARP_TRIES).max(1);
        let mut sent = 0u64;
        loop {
            let el = env.now().saturating_sub(start);
            if el >= timeout {
                return Err(NetError::TimedOut);
            }
            if sent < ARP_TRIES && el >= sent * step {
                self.stats.arp_requests += 1;
                self.send_arp(ARP_REQUEST, BROADCAST_MAC, [0; 6], ip)?;
                sent += 1;
            }
            self.poll()?;
            if let Some(m) = self.arp_lookup(ip) {
                return Ok(m);
            }
            env.idle();
        }
    }

    /// Send one datagram. `timeout` bounds the ARP resolution.
    pub fn send_to(
        &mut self,
        s: Usock,
        dst: SockAddr,
        data: &[u8],
        env: &mut dyn Env,
        timeout: u64,
    ) -> Result<usize, NetError> {
        let port = self.local_port(s)?;
        self.check_route(dst.ip)?;
        if dst.port == 0 {
            return Err(NetError::Invalid);
        }
        if data.len() > MAX_UDP {
            return Err(NetError::MsgSize);
        }
        let mac = self.resolve_mac(dst.ip, env, timeout)?;
        let id = self.ip_id;
        self.ip_id = self.ip_id.wrapping_add(1);
        let src = SockAddr::new(self.seg.local, port);
        let n = wire::build_udp(&mut self.frame, self.mac, mac, src, dst, id, data)?;
        self.tx(n)?;
        Ok(data.len())
    }

    /// Receive one datagram, waiting up to `timeout` ticks (0: poll once).
    pub fn recv_from(
        &mut self,
        s: Usock,
        buf: &mut [u8],
        env: &mut dyn Env,
        timeout: u64,
    ) -> Result<(usize, SockAddr), NetError> {
        self.local_port(s)?;
        let start = env.now();
        loop {
            self.poll()?;
            let k = &mut self.socks[s.0];
            if let Some(d) = k.q[0].take() {
                k.q.rotate_left(1);
                let n = d.len.min(buf.len());
                buf[..n].copy_from_slice(&d.data[..n]);
                return Ok((n, d.from));
            }
            if env.now().saturating_sub(start) >= timeout {
                return Err(if timeout == 0 {
                    NetError::WouldBlock
                } else {
                    NetError::TimedOut
                });
            }
            env.idle();
        }
    }
}
