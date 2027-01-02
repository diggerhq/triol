//! The smallest IPv4 client that proves the link: DHCP lease, ARP for the router, one TCP
//! handshake (SYN, SYN-ACK, ACK, then RST to release the peer). Everything is polled with
//! bounded loops; there is no timer, so waits are counted in polls (`wait_polls`).
//!
//! While waiting, ARP requests for the leased address are answered and everything else is
//! counted and ignored. Replies are matched strictly: DHCP by transaction id and client
//! hardware address, TCP by addresses, ports and acknowledgement number.
//!
//! Negative controls: `no-xid-check` accepts any DHCP reply; `no-ack-check` accepts a
//! SYN-ACK whatever it acknowledges.

use crate::wire::{self, Ip, Mac, TcpSeg};
use crate::{Error, MAX_FRAME};
use core::fmt::Write;

/// A network interface that moves whole Ethernet frames (no FCS).
pub trait Link {
    fn mac(&self) -> [u8; 6];
    fn send_frame(&mut self, f: &[u8]) -> Result<(), Error>;
    /// One frame into `buf` (at least `MAX_FRAME`), or `None` when nothing is waiting.
    fn recv_frame(&mut self, buf: &mut [u8]) -> Result<Option<usize>, Error>;
    fn relax(&mut self);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StackStats {
    /// Frames that were not for the step in progress.
    pub ignored: u32,
    /// DHCP replies for another transaction or client.
    pub foreign_dhcp: u32,
    /// SYN-ACKs that acknowledge the wrong sequence number.
    pub bad_synack: u32,
    pub arp_replies_sent: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub ip: Ip,
    pub mask: Ip,
    pub router: Ip,
    pub server: Ip,
    pub lease_secs: u32,
    pub dns: Option<Ip>,
}

impl Lease {
    pub fn prefix(&self) -> u32 {
        u32::from_be_bytes(self.mask).leading_ones()
    }
}

pub struct Stack<'a, L: Link> {
    pub link: &'a mut L,
    pub mac: Mac,
    pub ip: Option<Ip>,
    pub stats: StackStats,
    /// Polls per wait before a retry.
    pub wait_polls: u32,
    /// Attempts per step (DHCP discover, ARP, SYN).
    pub attempts: u32,
    buf: [u8; MAX_FRAME],
}

enum Step<T> {
    Done(T),
    Fail(Error),
    Ignore,
}

impl<'a, L: Link> Stack<'a, L> {
    pub fn new(link: &'a mut L) -> Self {
        let mac = link.mac();
        Stack {
            link,
            mac,
            ip: None,
            stats: StackStats::default(),
            wait_polls: 100_000,
            attempts: 4,
            buf: [0; MAX_FRAME],
        }
    }

    /// Poll frames until `f` decides, or `wait_polls` empty polls pass (`Ok(None)`).
    fn wait<T>(
        &mut self,
        mut f: impl FnMut(&mut StackStats, &[u8]) -> Step<T>,
    ) -> Result<Option<T>, Error> {
        let mut idle = 0;
        while idle < self.wait_polls {
            let Some(n) = self.link.recv_frame(&mut self.buf)? else {
                idle += 1;
                self.link.relax();
                continue;
            };
            let frame = &self.buf[..n];
            if let Some(reply) = self.arp_answer(frame) {
                self.link.send_frame(&reply.0[..reply.1])?;
                self.stats.arp_replies_sent += 1;
                continue;
            }
            match f(&mut self.stats, frame) {
                Step::Done(t) => return Ok(Some(t)),
                Step::Fail(e) => return Err(e),
                Step::Ignore => self.stats.ignored += 1,
            }
        }
        Ok(None)
    }

    fn arp_answer(&self, frame: &[u8]) -> Option<([u8; wire::ARP_FRAME_LEN], usize)> {
        let ip = self.ip?;
        let a = wire::parse_arp(frame)?;
        if a.op != wire::ARP_REQUEST || a.tpa != ip {
            return None;
        }
        let mut out = [0u8; wire::ARP_FRAME_LEN];
        let n = wire::arp(&mut out, wire::ARP_REPLY, self.mac, ip, a.sha, a.spa);
        Some((out, n))
    }

    fn dhcp_send(&mut self, xid: u32, req: Option<(Ip, Ip)>) -> Result<(), Error> {
        let mut p = [0u8; wire::DHCP_MAX];
        let n = wire::dhcp_client(&mut p, xid, self.mac, req);
        let mut f = [0u8; MAX_FRAME];
        let len = wire::udp(
            &mut f,
            self.mac,
            wire::BROADCAST,
            [0; 4],
            [255; 4],
            wire::DHCP_CLIENT_PORT,
            wire::DHCP_SERVER_PORT,
            &p[..n],
        );
        self.link.send_frame(&f[..len])
    }

    fn dhcp_wait(&mut self, xid: u32, want: u8) -> Result<Option<wire::DhcpReply>, Error> {
        let mac = self.mac;
        self.wait(|st, f| {
            let Some((_, sport, dport, s, e)) = wire::parse_udp(f) else {
                return Step::Ignore;
            };
            if sport != wire::DHCP_SERVER_PORT || dport != wire::DHCP_CLIENT_PORT {
                return Step::Ignore;
            }
            let Some(r) = wire::parse_dhcp(&f[s..e]) else {
                return Step::Ignore;
            };
            let ours = r.xid == xid && r.chaddr == mac;
            if cfg!(not(feature = "no-xid-check")) && !ours {
                st.foreign_dhcp += 1;
                return Step::Ignore;
            }
            if r.msg_type == want || r.msg_type == wire::DHCPNAK {
                Step::Done(r)
            } else {
                Step::Ignore
            }
        })
    }

    /// DISCOVER, OFFER, REQUEST, ACK. A NAK or a lost reply restarts from DISCOVER, up to
    /// `attempts` times.
    pub fn dhcp(&mut self, xid0: u32) -> Result<Lease, Error> {
        for a in 0..self.attempts {
            let xid = xid0.wrapping_add(a);
            self.dhcp_send(xid, None)?;
            let Some(offer) = self.dhcp_wait(xid, wire::DHCPOFFER)? else {
                continue;
            };
            let (Some(server), true) = (offer.server, offer.msg_type == wire::DHCPOFFER) else {
                continue;
            };
            self.dhcp_send(xid, Some((offer.yiaddr, server)))?;
            let Some(ack) = self.dhcp_wait(xid, wire::DHCPACK)? else {
                continue;
            };
            if ack.msg_type != wire::DHCPACK || ack.yiaddr != offer.yiaddr {
                continue;
            }
            let (Some(mask), Some(router)) = (ack.mask, ack.router) else {
                return Err(Error::BadMessage("dhcp ack without mask or router"));
            };
            self.ip = Some(ack.yiaddr);
            return Ok(Lease {
                ip: ack.yiaddr,
                mask,
                router,
                server: ack.server.unwrap_or(server),
                lease_secs: ack.lease_secs.unwrap_or(0),
                dns: ack.dns,
            });
        }
        Err(Error::Timeout("dhcp"))
    }

    /// ARP for `target` (the router); returns its MAC.
    pub fn arp_resolve(&mut self, target: Ip) -> Result<Mac, Error> {
        let ip = self.ip.ok_or(Error::BadArgument("no address"))?;
        for _ in 0..self.attempts {
            let mut f = [0u8; wire::ARP_FRAME_LEN];
            let n = wire::arp(&mut f, wire::ARP_REQUEST, self.mac, ip, [0; 6], target);
            self.link.send_frame(&f[..n])?;
            let got = self.wait(|_, f| match wire::parse_arp(f) {
                Some(a) if a.op == wire::ARP_REPLY && a.spa == target && a.tpa == ip => {
                    Step::Done(a.sha)
                }
                _ => Step::Ignore,
            })?;
            if let Some(m) = got {
                return Ok(m);
            }
        }
        Err(Error::Timeout("arp"))
    }

    fn send_tcp(&mut self, via: Mac, dst: Ip, s: &TcpSeg) -> Result<(), Error> {
        let ip = self.ip.ok_or(Error::BadArgument("no address"))?;
        let mut f = [0u8; 80];
        let n = wire::tcp(&mut f, self.mac, via, ip, dst, s);
        self.link.send_frame(&f[..n])
    }

    /// Active open to `dst:dport` through the next hop `via`: SYN, wait for the matching
    /// SYN-ACK, ACK, then RST so the peer holds no state. Returns the peer's initial sequence
    /// number. A RST that acknowledges our SYN is `Refused`.
    pub fn tcp_handshake(
        &mut self,
        via: Mac,
        dst: Ip,
        dport: u16,
        sport: u16,
        iss: u32,
    ) -> Result<u32, Error> {
        let me = self.ip.ok_or(Error::BadArgument("no address"))?;
        let syn = TcpSeg {
            sport,
            dport,
            seq: iss,
            ack: 0,
            flags: wire::TCP_SYN,
            window: 64240,
        };
        for _ in 0..self.attempts {
            self.send_tcp(via, dst, &syn)?;
            let got = self.wait(|st, f| {
                let Some((ip, t)) = wire::parse_tcp(f) else {
                    return Step::Ignore;
                };
                if ip.src != dst || ip.dst != me || t.sport != dport || t.dport != sport {
                    return Step::Ignore;
                }
                let acks_syn = t.flags & wire::TCP_ACK != 0 && t.ack == iss.wrapping_add(1);
                if t.flags & wire::TCP_RST != 0 {
                    return if acks_syn {
                        Step::Fail(Error::Refused)
                    } else {
                        Step::Ignore
                    };
                }
                if t.flags & (wire::TCP_SYN | wire::TCP_ACK) != wire::TCP_SYN | wire::TCP_ACK {
                    return Step::Ignore;
                }
                if cfg!(not(feature = "no-ack-check")) && !acks_syn {
                    st.bad_synack += 1;
                    return Step::Ignore;
                }
                Step::Done(t.seq)
            })?;
            let Some(peer_iss) = got else { continue };
            let mut ack = TcpSeg {
                sport,
                dport,
                seq: iss.wrapping_add(1),
                ack: peer_iss.wrapping_add(1),
                flags: wire::TCP_ACK,
                window: 64240,
            };
            self.send_tcp(via, dst, &ack)?;
            ack.flags = wire::TCP_RST | wire::TCP_ACK;
            self.send_tcp(via, dst, &ack)?;
            return Ok(peer_iss);
        }
        Err(Error::Timeout("tcp handshake"))
    }
}

/// What to connect to once the lease is up.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub ip: Ip,
    pub port: u16,
    pub sport: u16,
    pub iss: u32,
    pub xid: u32,
}

pub struct Ip4(pub Ip);
impl core::fmt::Display for Ip4 {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}
pub struct MacFmt(pub Mac);
impl core::fmt::Display for MacFmt {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        let m = self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    }
}

/// The serial evidence sequence for one link: lease, router, handshake. The same function
/// runs against the host model and (once AZ02 boots there) on an Azure VM. Lines start with
/// `NETVSC `; a failure prints `T0 UNSUPPORTED netvsc <code>` and returns the error.
pub fn probe<L: Link>(link: &mut L, t: Target, out: &mut dyn Write) -> Result<Lease, Error> {
    let mut s = Stack::new(link);
    let r = (|| -> Result<Lease, Error> {
        let lease = s.dhcp(t.xid)?;
        let _ = writeln!(
            out,
            "NETVSC dhcp lease ip={}/{} router={} server={} lease={}",
            Ip4(lease.ip),
            lease.prefix(),
            Ip4(lease.router),
            Ip4(lease.server),
            lease.lease_secs
        );
        let via = s.arp_resolve(lease.router)?;
        let _ = writeln!(out, "NETVSC arp {} is {}", Ip4(lease.router), MacFmt(via));
        let peer = s.tcp_handshake(via, t.ip, t.port, t.sport, t.iss)?;
        let _ = writeln!(
            out,
            "NETVSC tcp handshake {}:{} -> {}:{} ok peer_iss={peer:#010x}",
            Ip4(lease.ip),
            t.sport,
            Ip4(t.ip),
            t.port
        );
        Ok(lease)
    })();
    if let Err(e) = r {
        let _ = writeln!(out, "T0 UNSUPPORTED netvsc {}", e.code());
    }
    r
}
