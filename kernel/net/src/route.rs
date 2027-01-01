//! Interfaces and routes as Darwin reports them: `PF_ROUTE` socket messages (`RTM_GET`) and
//! the `sysctl {CTL_NET, PF_ROUTE, 0, af, NET_RT_*}` dumps that `getifaddrs(3)`,
//! `if_nameindex(3)` and `netstat -r` read.
//!
//! The table is fixed by the network policy: `lo0` (127.0.0.1/8, ::1, fe80::1%lo0) and,
//! when the policy has a segment, `en0` with the segment address and the NIC's MAC. There
//! is no default route: everything off the segment is unreachable by policy.
//!
//! Layouts are the LP64 Darwin ones (see `abi.rs`). Sockaddrs inside messages are padded
//! to 4 bytes, as xnu's `ROUNDUP32`.

use crate::abi::errno::*;
use crate::abi::*;
use crate::stack::E;

/// Largest single routing message this module builds.
pub const MAX_MSG: usize = 256;
/// Largest sysctl dump.
pub const MAX_DUMP: usize = 2048;

const LO0_MTU: u32 = 16384;
const EN0_MTU: u32 = 1500;
const LO0_FLAGS: i32 = IFF_UP | IFF_LOOPBACK | IFF_RUNNING | IFF_MULTICAST;
const EN0_FLAGS: i32 =
    IFF_UP | IFF_BROADCAST | IFF_SMART | IFF_RUNNING | IFF_SIMPLEX | IFF_MULTICAST;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ip {
    V4([u8; 4]),
    V6([u8; 16]),
}

impl Ip {
    fn af(&self) -> i32 {
        match self {
            Ip::V4(_) => AF_INET,
            Ip::V6(_) => AF_INET6,
        }
    }
    fn bits(&self) -> u32 {
        match self {
            Ip::V4(_) => 32,
            Ip::V6(_) => 128,
        }
    }
    fn bytes(&self) -> &[u8] {
        match self {
            Ip::V4(b) => b,
            Ip::V6(b) => b,
        }
    }
    fn mask(&self, prefix: u32) -> Ip {
        let mut out = *self;
        let b: &mut [u8] = match &mut out {
            Ip::V4(b) => b,
            Ip::V6(b) => b,
        };
        for (i, x) in b.iter_mut().enumerate() {
            let left = prefix.saturating_sub(8 * i as u32).min(8);
            *x = if left == 0 { 0 } else { 0xffu8 << (8 - left) };
        }
        out
    }
    /// The network part of the address under `prefix`.
    fn net(&self, prefix: u32) -> Ip {
        self.and(&self.mask(prefix))
    }
    fn and(&self, m: &Ip) -> Ip {
        let mut out = *self;
        let b: &mut [u8] = match &mut out {
            Ip::V4(b) => b,
            Ip::V6(b) => b,
        };
        for (x, y) in b.iter_mut().zip(m.bytes()) {
            *x &= *y;
        }
        out
    }
}

#[derive(Clone, Copy)]
pub struct IfAddr {
    pub ip: Ip,
    pub prefix: u32,
    pub brd: Option<[u8; 4]>,
}

#[derive(Clone, Copy)]
pub struct Iface {
    pub name: &'static str,
    pub index: u16,
    pub flags: i32,
    pub mtu: u32,
    pub ty: u8,
    pub mac: Option<[u8; 6]>,
    pub addrs: [Option<IfAddr>; 3],
}

#[derive(Clone, Copy)]
struct Rt {
    dst: Ip,
    prefix: u32,
    ifindex: u16,
    flags: i32,
}

/// The interface and route table.
pub struct Ifaces {
    pub ifs: [Option<Iface>; 2],
    routes: [Option<Rt>; 6],
}

/// KAME embeds the scope of a link-local address in bytes 2..4 inside the kernel; route
/// and interface dumps show it that way (user space moves it to `sin6_scope_id`).
const LO0_LL: [u8; 16] = [0xfe, 0x80, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

impl Ifaces {
    /// `seg`: en0's address and prefix; `mac`: the NIC's address.
    pub fn new(seg: Option<([u8; 4], u8)>, mac: Option<[u8; 6]>) -> Ifaces {
        let lo0 = Iface {
            name: "lo0",
            index: 1,
            flags: LO0_FLAGS,
            mtu: LO0_MTU,
            ty: IFT_LOOP,
            mac: None,
            addrs: [
                Some(IfAddr {
                    ip: Ip::V4([127, 0, 0, 1]),
                    prefix: 8,
                    brd: None,
                }),
                Some(IfAddr {
                    ip: Ip::V6(crate::addr::IN6_LOOPBACK),
                    prefix: 128,
                    brd: None,
                }),
                Some(IfAddr {
                    ip: Ip::V6(LO0_LL),
                    prefix: 64,
                    brd: None,
                }),
            ],
        };
        let up = RTF_UP;
        let mut routes = [
            Some(Rt {
                dst: Ip::V4([127, 0, 0, 0]),
                prefix: 8,
                ifindex: 1,
                flags: up | RTF_STATIC,
            }),
            Some(Rt {
                dst: Ip::V4([127, 0, 0, 1]),
                prefix: 32,
                ifindex: 1,
                flags: up | RTF_HOST,
            }),
            Some(Rt {
                dst: Ip::V6(crate::addr::IN6_LOOPBACK),
                prefix: 128,
                ifindex: 1,
                flags: up | RTF_HOST,
            }),
            Some(Rt {
                dst: Ip::V6(LO0_LL).net(64),
                prefix: 64,
                ifindex: 1,
                flags: up,
            }),
            None,
            None,
        ];
        let en0 = match (seg, mac) {
            (Some((ip, prefix)), Some(mac)) => {
                let p = prefix as u32;
                let host = u32::MAX.checked_shr(p).unwrap_or(0);
                let brd = (u32::from_be_bytes(ip) | host).to_be_bytes();
                routes[4] = Some(Rt {
                    dst: Ip::V4(ip).net(p),
                    prefix: p,
                    ifindex: 2,
                    flags: up | RTF_CLONING,
                });
                Some(Iface {
                    name: "en0",
                    index: 2,
                    flags: EN0_FLAGS,
                    mtu: EN0_MTU,
                    ty: IFT_ETHER,
                    mac: Some(mac),
                    addrs: [
                        Some(IfAddr {
                            ip: Ip::V4(ip),
                            prefix: p,
                            brd: Some(brd),
                        }),
                        None,
                        None,
                    ],
                })
            }
            _ => None,
        };
        Ifaces {
            ifs: [Some(lo0), en0],
            routes,
        }
    }

    pub fn en0_ip(&self) -> Option<[u8; 4]> {
        match self.ifs[1]?.addrs[0]?.ip {
            Ip::V4(b) => Some(b),
            Ip::V6(_) => None,
        }
    }

    fn iface(&self, index: u16) -> Option<&Iface> {
        self.ifs.iter().flatten().find(|i| i.index == index)
    }

    fn lookup(&self, dst: &Ip) -> Option<Rt> {
        let mut best: Option<Rt> = None;
        for r in self.routes.iter().flatten() {
            if r.dst.af() != dst.af() {
                continue;
            }
            let m = dst.mask(r.prefix);
            if dst.and(&m) == r.dst.and(&m) && best.is_none_or(|b| r.prefix > b.prefix) {
                best = Some(*r);
            }
        }
        best
    }

    /// Handle one message written to a routing socket. Returns the outcome of the write and
    /// the reply to broadcast to routing sockets (`n` bytes of `out`; Darwin echoes a failed
    /// request too, with `rtm_errno` set).
    pub fn output(&self, msg: &[u8], pid: i32, out: &mut [u8; MAX_MSG]) -> (Result<(), E>, usize) {
        if msg.len() < RT_MSGHDR_LEN {
            return (Err(E::Errno(EINVAL)), 0);
        }
        let len = u16::from_le_bytes([msg[0], msg[1]]) as usize;
        if len != msg.len() {
            return (Err(E::Errno(EINVAL)), 0);
        }
        if msg[2] != RTM_VERSION {
            return (Err(E::Errno(EPROTONOSUPPORT)), 0);
        }
        match msg[3] {
            RTM_GET => {}
            RTM_ADD | RTM_DELETE | RTM_CHANGE => return (Err(E::Unsupported("rtm_change")), 0),
            _ => return (Err(E::Errno(EOPNOTSUPP)), 0),
        }
        let addrs = rd_i32(msg, 12);
        let seq = rd_i32(msg, 20);
        let dst = if addrs & RTA_DST != 0 {
            parse_sa(&msg[RT_MSGHDR_LEN..])
        } else {
            None
        };
        let Some(dst) = dst else {
            return (Err(E::Errno(EINVAL)), 0);
        };
        let mut w = W::new(&mut out[..]);
        let found = self.lookup(&dst);
        let Some(rt) = found else {
            // Echo the request with the error.
            let n = msg.len().min(MAX_MSG);
            w.buf[..n].copy_from_slice(&msg[..n]);
            w.buf[16..20].copy_from_slice(&pid.to_le_bytes());
            w.buf[24..28].copy_from_slice(&ESRCH.to_le_bytes());
            return (Err(E::Errno(ESRCH)), n);
        };
        let ifc = *self.iface(rt.ifindex).expect("route on a known interface");
        let mut a = RTA_DST | RTA_GATEWAY;
        let host = rt.prefix == rt.dst.bits();
        if !host {
            a |= RTA_NETMASK;
        }
        if addrs & RTA_IFP != 0 {
            a |= RTA_IFP | RTA_IFA;
        }
        let _ = w.rt_msghdr(
            RTM_GET,
            rt.ifindex,
            rt.flags | RTF_DONE,
            a,
            pid,
            seq,
            ifc.mtu,
        );
        let _ = w.sa_ip(&rt.dst);
        let _ = w.sa_dl(&ifc, false);
        if !host {
            let _ = w.sa_ip(&rt.dst.mask(rt.prefix));
        }
        if addrs & RTA_IFP != 0 {
            let _ = w.sa_dl(&ifc, true);
            let ifa = ifc
                .addrs
                .iter()
                .flatten()
                .find(|x| x.ip.af() == rt.dst.af())
                .map(|x| x.ip)
                .unwrap_or(rt.dst);
            let _ = w.sa_ip(&ifa);
        }
        let n = w.finish_msg(0);
        (Ok(()), n)
    }

    /// `sysctl {CTL_NET, PF_ROUTE, 0, af, op, arg}`: `mib` is the part after PF_ROUTE.
    /// Writes the dump into `out` and returns its length, ENOMEM when `out` is too small.
    /// `out == None` asks for the size.
    pub fn sysctl(&self, mib: &[i32], out: Option<&mut [u8]>) -> Result<usize, E> {
        if mib.len() < 3 || mib[0] != 0 {
            return Err(E::Errno(EINVAL));
        }
        let af = mib[1];
        let arg = mib.get(3).copied().unwrap_or(0);
        let mut buf = [0u8; MAX_DUMP];
        let mut w = W::new(&mut buf);
        match mib[2] {
            NET_RT_IFLIST | NET_RT_IFLIST2 => {
                let v2 = mib[2] == NET_RT_IFLIST2;
                for ifc in self.ifs.iter().flatten() {
                    if arg != 0 && arg != ifc.index as i32 {
                        continue;
                    }
                    w.if_msghdr(ifc, v2).map_err(E::Errno)?;
                    for a in ifc.addrs.iter().flatten() {
                        if af != 0 && af != a.ip.af() {
                            continue;
                        }
                        w.ifa_msghdr(ifc, a).map_err(E::Errno)?;
                    }
                }
            }
            NET_RT_DUMP | NET_RT_DUMP2 if mib[2] == NET_RT_DUMP => {
                for r in self.routes.iter().flatten() {
                    if af != 0 && af != r.dst.af() {
                        continue;
                    }
                    let ifc = *self.iface(r.ifindex).expect("known interface");
                    let host = r.prefix == r.dst.bits();
                    let a = RTA_DST | RTA_GATEWAY | if host { 0 } else { RTA_NETMASK };
                    let start = w.n;
                    w.rt_msghdr(RTM_GET, r.ifindex, r.flags, a, 0, 0, ifc.mtu)
                        .map_err(E::Errno)?;
                    w.sa_ip(&r.dst).map_err(E::Errno)?;
                    w.sa_dl(&ifc, false).map_err(E::Errno)?;
                    if !host {
                        w.sa_ip(&r.dst.mask(r.prefix)).map_err(E::Errno)?;
                    }
                    w.finish_msg(start);
                }
            }
            NET_RT_DUMP2 => return Err(E::Unsupported("net_rt_dump2")),
            NET_RT_FLAGS => return Err(E::Unsupported("net_rt_flags")),
            _ => return Err(E::Errno(EINVAL)),
        }
        let n = w.n;
        match out {
            None => Ok(n),
            Some(o) if o.len() < n => Err(E::Errno(ENOMEM)),
            Some(o) => {
                o[..n].copy_from_slice(&buf[..n]);
                Ok(n)
            }
        }
    }

    /// `if_nametoindex`-style lookup for the BSD layer.
    pub fn index_of(&self, name: &[u8]) -> Option<u16> {
        self.ifs
            .iter()
            .flatten()
            .find(|i| i.name.as_bytes() == name)
            .map(|i| i.index)
    }
}

fn rd_i32(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn parse_sa(b: &[u8]) -> Option<Ip> {
    if b.len() < 2 {
        return None;
    }
    let len = b[0] as usize;
    if len > b.len() {
        return None;
    }
    match b[1] as i32 {
        AF_INET if len >= 8 => Some(Ip::V4([b[4], b[5], b[6], b[7]])),
        AF_INET6 if len >= 24 => {
            let mut a = [0u8; 16];
            a.copy_from_slice(&b[8..24]);
            Some(Ip::V6(a))
        }
        _ => None,
    }
}

fn roundup32(n: usize) -> usize {
    if n == 0 {
        4
    } else {
        (n + 3) & !3
    }
}

/// Message writer.
struct W<'a> {
    buf: &'a mut [u8],
    n: usize,
}

impl<'a> W<'a> {
    fn new(buf: &'a mut [u8]) -> W<'a> {
        W { buf, n: 0 }
    }
    fn room(&self, k: usize) -> Result<(), i32> {
        if self.n + k > self.buf.len() {
            Err(ENOMEM)
        } else {
            Ok(())
        }
    }
    fn put(&mut self, at: usize, b: &[u8]) {
        self.buf[at..at + b.len()].copy_from_slice(b);
    }
    #[allow(clippy::too_many_arguments)]
    fn rt_msghdr(
        &mut self,
        ty: u8,
        index: u16,
        flags: i32,
        addrs: i32,
        pid: i32,
        seq: i32,
        mtu: u32,
    ) -> Result<(), i32> {
        self.room(RT_MSGHDR_LEN)?;
        let s = self.n;
        self.buf[s..s + RT_MSGHDR_LEN].fill(0);
        self.buf[s + 2] = RTM_VERSION;
        self.buf[s + 3] = ty;
        self.put(s + 4, &index.to_le_bytes());
        self.put(s + 8, &flags.to_le_bytes());
        self.put(s + 12, &addrs.to_le_bytes());
        self.put(s + 16, &pid.to_le_bytes());
        self.put(s + 20, &seq.to_le_bytes());
        // rt_metrics at 36: rmx_locks, rmx_mtu, ...
        self.put(s + 40, &mtu.to_le_bytes());
        self.n += RT_MSGHDR_LEN;
        Ok(())
    }
    /// Set `msglen` of the message that starts at `start` to end here.
    fn finish_msg(&mut self, start: usize) -> usize {
        let len = (self.n - start) as u16;
        self.put(start, &len.to_le_bytes());
        self.n
    }
    fn sa_ip(&mut self, ip: &Ip) -> Result<(), i32> {
        let (len, body): (usize, [u8; 28]) = match ip {
            Ip::V4(b) => {
                let mut s = [0u8; 28];
                s[0] = SOCKADDR_IN_LEN as u8;
                s[1] = AF_INET as u8;
                s[4..8].copy_from_slice(b);
                (SOCKADDR_IN_LEN, s)
            }
            Ip::V6(b) => {
                let mut s = [0u8; 28];
                s[0] = SOCKADDR_IN6_LEN as u8;
                s[1] = AF_INET6 as u8;
                s[8..24].copy_from_slice(b);
                (SOCKADDR_IN6_LEN, s)
            }
        };
        let r = roundup32(len);
        self.room(r)?;
        let s = self.n;
        self.buf[s..s + r].fill(0);
        self.put(s, &body[..len]);
        self.n += r;
        Ok(())
    }
    /// `sockaddr_dl` for `ifc`: named (with the MAC) for RTA_IFP and interface dumps, bare
    /// (`link#N`) as a gateway.
    fn sa_dl(&mut self, ifc: &Iface, named: bool) -> Result<(), i32> {
        let mut s = [0u8; SOCKADDR_DL_LEN];
        s[0] = SOCKADDR_DL_LEN as u8;
        s[1] = AF_LINK as u8;
        s[2..4].copy_from_slice(&ifc.index.to_le_bytes());
        s[4] = ifc.ty;
        if named {
            let nm = ifc.name.as_bytes();
            s[5] = nm.len() as u8;
            s[8..8 + nm.len()].copy_from_slice(nm);
            if let Some(m) = ifc.mac {
                s[6] = 6;
                s[8 + nm.len()..8 + nm.len() + 6].copy_from_slice(&m);
            }
        }
        self.room(SOCKADDR_DL_LEN)?;
        let at = self.n;
        self.put(at, &s);
        self.n += SOCKADDR_DL_LEN;
        Ok(())
    }
    fn if_msghdr(&mut self, ifc: &Iface, v2: bool) -> Result<(), i32> {
        let hl = if v2 { IF_MSGHDR2_LEN } else { IF_MSGHDR_LEN };
        self.room(hl)?;
        let s = self.n;
        self.buf[s..s + hl].fill(0);
        self.buf[s + 2] = RTM_VERSION;
        self.buf[s + 3] = if v2 { RTM_IFINFO2 } else { RTM_IFINFO };
        self.put(s + 4, &RTA_IFP.to_le_bytes());
        self.put(s + 8, &ifc.flags.to_le_bytes());
        self.put(s + 12, &ifc.index.to_le_bytes());
        // if_data (at 16) or if_data64 (at 32, after four send-queue ints).
        let d = if v2 { s + 32 } else { s + 16 };
        self.buf[d] = ifc.ty;
        self.buf[d + 3] = if ifc.mac.is_some() { 6 } else { 0 };
        self.buf[d + 4] = if ifc.ty == IFT_ETHER { 14 } else { 0 };
        self.put(d + 8, &ifc.mtu.to_le_bytes());
        if v2 {
            // ifm_snd_maxlen (at 20): a nominal send queue.
            self.put(s + 20, &128i32.to_le_bytes());
        }
        self.n += hl;
        self.sa_dl(ifc, true)?;
        self.finish_msg(s);
        Ok(())
    }
    fn ifa_msghdr(&mut self, ifc: &Iface, a: &IfAddr) -> Result<(), i32> {
        self.room(IFA_MSGHDR_LEN)?;
        let s = self.n;
        self.buf[s..s + IFA_MSGHDR_LEN].fill(0);
        let addrs = RTA_NETMASK | RTA_IFA | if a.brd.is_some() { RTA_BRD } else { 0 };
        self.buf[s + 2] = RTM_VERSION;
        self.buf[s + 3] = RTM_NEWADDR;
        self.put(s + 4, &addrs.to_le_bytes());
        self.put(s + 8, &0i32.to_le_bytes());
        self.put(s + 12, &ifc.index.to_le_bytes());
        self.n += IFA_MSGHDR_LEN;
        self.sa_ip(&a.ip.mask(a.prefix))?;
        self.sa_ip(&a.ip)?;
        if let Some(b) = a.brd {
            self.sa_ip(&Ip::V4(b))?;
        }
        self.finish_msg(s);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Ifaces {
        Ifaces::new(Some(([10, 0, 88, 2], 24)), Some([2, 0, 0, 0, 0x88, 2]))
    }

    fn get(dst: [u8; 4], addrs: i32) -> [u8; RT_MSGHDR_LEN + 16] {
        let mut m = [0u8; RT_MSGHDR_LEN + 16];
        m[0..2].copy_from_slice(&((RT_MSGHDR_LEN + 16) as u16).to_le_bytes());
        m[2] = RTM_VERSION;
        m[3] = RTM_GET;
        m[12..16].copy_from_slice(&addrs.to_le_bytes());
        m[20..24].copy_from_slice(&7i32.to_le_bytes());
        m[RT_MSGHDR_LEN] = 16;
        m[RT_MSGHDR_LEN + 1] = AF_INET as u8;
        m[RT_MSGHDR_LEN + 4..RT_MSGHDR_LEN + 8].copy_from_slice(&dst);
        m
    }

    #[test]
    fn rtm_get_segment_host() {
        let mut out = [0u8; MAX_MSG];
        let (r, n) = t().output(&get([10, 0, 88, 1], RTA_DST), 42, &mut out);
        assert_eq!(r, Ok(()));
        assert_eq!(u16::from_le_bytes([out[0], out[1]]) as usize, n);
        assert_eq!(out[3], RTM_GET);
        assert_eq!(u16::from_le_bytes([out[4], out[5]]), 2, "via en0");
        assert_eq!(rd_i32(&out, 16), 42, "rtm_pid is the caller");
        assert_eq!(rd_i32(&out, 20), 7, "rtm_seq echoed");
        assert_eq!(rd_i32(&out, 12), RTA_DST | RTA_GATEWAY | RTA_NETMASK);
        assert_ne!(rd_i32(&out, 8) & RTF_DONE, 0);
        // DST = 10.0.88.0, then the link gateway, then the /24 mask.
        assert_eq!(&out[RT_MSGHDR_LEN + 4..RT_MSGHDR_LEN + 8], &[10, 0, 88, 0]);
        assert_eq!(out[RT_MSGHDR_LEN + 17] as i32, AF_LINK);
        assert_eq!(
            &out[RT_MSGHDR_LEN + 40..RT_MSGHDR_LEN + 44],
            &[255, 255, 255, 0]
        );
        assert_eq!(n, RT_MSGHDR_LEN + 16 + 20 + 16);
    }

    #[test]
    fn rtm_get_loopback_longest_prefix() {
        let mut out = [0u8; MAX_MSG];
        let (r, _) = t().output(&get([127, 0, 0, 1], RTA_DST | RTA_IFP), 1, &mut out);
        assert_eq!(r, Ok(()));
        assert_eq!(u16::from_le_bytes([out[4], out[5]]), 1, "via lo0");
        assert_ne!(rd_i32(&out, 8) & RTF_HOST, 0, "the /32 wins over 127/8");
        let a = rd_i32(&out, 12);
        assert_eq!(a, RTA_DST | RTA_GATEWAY | RTA_IFP | RTA_IFA);
        // IFP names the interface.
        let ifp = RT_MSGHDR_LEN + 16 + 20;
        assert_eq!(out[ifp + 5], 3);
        assert_eq!(&out[ifp + 8..ifp + 11], b"lo0");
    }

    #[test]
    fn rtm_get_no_route_is_esrch_and_echoed() {
        let mut out = [0u8; MAX_MSG];
        let (r, n) = t().output(&get([8, 8, 8, 8], RTA_DST), 9, &mut out);
        assert_eq!(r, Err(E::Errno(ESRCH)));
        assert_eq!(n, RT_MSGHDR_LEN + 16);
        assert_eq!(rd_i32(&out, 24), ESRCH);
        assert_eq!(rd_i32(&out, 16), 9);
    }

    #[test]
    fn rtm_bad_requests() {
        let mut out = [0u8; MAX_MSG];
        let mut m = get([127, 0, 0, 1], RTA_DST);
        m[0] = 1;
        assert_eq!(t().output(&m, 0, &mut out).0, Err(E::Errno(EINVAL)));
        let mut m = get([127, 0, 0, 1], RTA_DST);
        m[2] = 4;
        assert_eq!(
            t().output(&m, 0, &mut out).0,
            Err(E::Errno(EPROTONOSUPPORT))
        );
        let mut m = get([127, 0, 0, 1], RTA_DST);
        m[3] = RTM_ADD;
        assert_eq!(
            t().output(&m, 0, &mut out).0,
            Err(E::Unsupported("rtm_change"))
        );
        assert_eq!(t().output(&m[..50], 0, &mut out).0, Err(E::Errno(EINVAL)));
    }

    /// Walk an IFLIST dump like `getifaddrs(3)`: (type, index, family-of-IFA).
    fn walk(b: &[u8]) -> Vec<(u8, u16, i32)> {
        let mut v = Vec::new();
        let mut at = 0;
        while at < b.len() {
            let len = u16::from_le_bytes([b[at], b[at + 1]]) as usize;
            assert!(len > 0 && at + len <= b.len());
            let ty = b[at + 3];
            let (idx, fam) = match ty {
                RTM_IFINFO | RTM_IFINFO2 => {
                    let hl = if ty == RTM_IFINFO {
                        IF_MSGHDR_LEN
                    } else {
                        IF_MSGHDR2_LEN
                    };
                    (
                        u16::from_le_bytes([b[at + 12], b[at + 13]]),
                        b[at + hl + 1] as i32,
                    )
                }
                RTM_NEWADDR => {
                    // NETMASK first, then IFA.
                    let m = at + IFA_MSGHDR_LEN;
                    let ml = roundup32(b[m] as usize);
                    (
                        u16::from_le_bytes([b[at + 12], b[at + 13]]),
                        b[m + ml + 1] as i32,
                    )
                }
                _ => panic!("type {ty}"),
            };
            v.push((ty, idx, fam));
            at += len;
        }
        v
    }

    #[test]
    fn iflist_is_what_getifaddrs_walks() {
        let n = t().sysctl(&[0, 0, NET_RT_IFLIST, 0], None).unwrap();
        let mut b = vec![0u8; n];
        assert_eq!(t().sysctl(&[0, 0, NET_RT_IFLIST, 0], Some(&mut b)), Ok(n));
        let w = walk(&b);
        assert_eq!(
            w,
            vec![
                (RTM_IFINFO, 1, AF_LINK),
                (RTM_NEWADDR, 1, AF_INET),
                (RTM_NEWADDR, 1, AF_INET6),
                (RTM_NEWADDR, 1, AF_INET6),
                (RTM_IFINFO, 2, AF_LINK),
                (RTM_NEWADDR, 2, AF_INET),
            ]
        );
        // en0's flags and the MAC in its link address.
        let en0 = b.len() - (IF_MSGHDR_LEN + 20) - (IFA_MSGHDR_LEN + 48);
        assert_eq!(rd_i32(&b, en0 + 8), 0x8863);
        assert_eq!(
            &b[en0 + IF_MSGHDR_LEN + 11..en0 + IF_MSGHDR_LEN + 17],
            &[2, 0, 0, 0, 0x88, 2]
        );
        assert_eq!(rd_i32(&b, IF_MSGHDR_LEN - 112 + 8), 0x8049, "lo0 flags");
        // Too small: ENOMEM; family filter; one interface.
        assert_eq!(
            t().sysctl(&[0, 0, NET_RT_IFLIST, 0], Some(&mut b[..n - 1])),
            Err(E::Errno(ENOMEM))
        );
        let n4 = t().sysctl(&[0, AF_INET, NET_RT_IFLIST, 0], None).unwrap();
        assert_eq!(n4, n - 2 * (IFA_MSGHDR_LEN + 4 * 7 + 4 * 7));
        let n2 = t().sysctl(&[0, 0, NET_RT_IFLIST, 2], None).unwrap();
        assert_eq!(n2, IF_MSGHDR_LEN + 20 + IFA_MSGHDR_LEN + 48);
    }

    #[test]
    fn iflist2_headers() {
        let n = t().sysctl(&[0, 0, NET_RT_IFLIST2, 0], None).unwrap();
        let mut b = vec![0u8; n];
        t().sysctl(&[0, 0, NET_RT_IFLIST2, 0], Some(&mut b))
            .unwrap();
        let w = walk(&b);
        assert_eq!(w[0], (RTM_IFINFO2, 1, AF_LINK));
        assert_eq!(
            u16::from_le_bytes([b[0], b[1]]) as usize,
            IF_MSGHDR2_LEN + 20
        );
    }

    #[test]
    fn loopback_only_has_no_en0_and_dump() {
        let lo = Ifaces::new(None, None);
        assert_eq!(lo.en0_ip(), None);
        let n = lo.sysctl(&[0, 0, NET_RT_IFLIST, 0], None).unwrap();
        assert_eq!(
            n,
            IF_MSGHDR_LEN + 20 + IFA_MSGHDR_LEN + 32 + 2 * (IFA_MSGHDR_LEN + 56)
        );
        let d = t().sysctl(&[0, AF_INET, NET_RT_DUMP, 0], None).unwrap();
        // 127/8 (with mask), 127.0.0.1 host, 10.0.88/24 (with mask).
        assert_eq!(d, 3 * (RT_MSGHDR_LEN + 16 + 20) + 2 * 16);
        assert_eq!(t().sysctl(&[0, 0, 99, 0], None), Err(E::Errno(EINVAL)));
        assert_eq!(lo.index_of(b"lo0"), Some(1));
        assert_eq!(t().index_of(b"en0"), Some(2));
    }
}
