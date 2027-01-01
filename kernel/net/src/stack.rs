//! The socket table: Unix-domain stream and datagram sockets, TCP and UDP over loopback for
//! AF_INET and AF_INET6, UDP over F10's isolated segment (virtio-net), and routing sockets.
//!
//! Calls never block. A call that would wait returns [`E::Again`]; the syscall layer
//! ([`crate::sys`]) turns that into EAGAIN (non-blocking socket, `MSG_DONTWAIT`, expired
//! `SO_RCVTIMEO`/`SO_SNDTIMEO`) or into a block-and-retry.
//!
//! Lifetimes: a socket is referenced by descriptors and by rights in flight (SCM_RIGHTS)
//! and pending-connection queues. [`Net::retain`] and [`Net::release`] count them; the last
//! release tears the socket down, telling its peer (EOF, reset, or `ECONNRESET` on a
//! connected datagram sender). In-flight file rights that are discarded are queued for the
//! descriptor owner to release ([`Net::take_dead_file`]).

use tirol_network::seg::{Endpoint, Usock};
use tirol_network::{Env, Ipv4, NetError, Nic, Policy, SockAddr};

use crate::abi::errno::*;
use crate::abi::*;
use crate::addr::{Addr, UnixName, IN6_ANY, IN6_LOOPBACK};
use crate::protocol::{Link, StreamProtocol};
use crate::route;
mod en0;

/// Sockets alive at once (including pending connections and sockets in flight).
pub const NSOCK: usize = 32;
/// Receive buffer per socket, in bytes (stream bytes or datagram payloads).
pub const RXCAP: usize = 16384;
/// Queued datagrams (or routing messages) per socket.
pub const DQ: usize = 16;
/// Largest datagram: Darwin's `net.local.dgram.maxdgram` (2048) for Unix sockets and
/// `net.inet.udp.maxdgram` (9216) for UDP.
pub const UNIX_DGRAM_MAX: usize = 2048;
pub const UDP_DGRAM_MAX: usize = 9216;
/// Descriptors one SCM_RIGHTS message can carry here.
pub const MAX_RIGHTS: usize = 8;
/// Rights-carrying records queued per socket.
pub const NMARK: usize = 8;
/// Pending connections per listener.
pub const BACKLOG_MAX: usize = 8;
/// Unix names (bound or stale) at once.
pub const NNAMES: usize = 16;
/// Milliseconds a segment send may spend on ARP resolution.
pub const ARP_TIMEOUT_MS: u64 = 1000;

/// A generation-checked socket handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SockId {
    idx: u16,
    gen: u32,
}

/// What a descriptor (or a right in flight) refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obj {
    Sock(SockId),
    /// A handle owned by the descriptor layer (an F01 open file description).
    File(u32),
}

/// A call's failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum E {
    /// Positive Darwin errno.
    Errno(i32),
    /// Nothing can be done now; retry after a state change (or EAGAIN when non-blocking).
    Again,
    /// Not implemented in this slice: the caller emits `T0 UNSUPPORTED <launch> <what>`.
    Unsupported(&'static str),
}

impl From<i32> for E {
    fn from(e: i32) -> E {
        E::Errno(e)
    }
}

pub type R<T> = Result<T, E>;

/// Rights delivered with received data.
#[derive(Clone, Copy, Debug)]
pub struct Rights {
    pub n: usize,
    pub objs: [Obj; MAX_RIGHTS],
}

impl Rights {
    pub const fn none() -> Rights {
        Rights {
            n: 0,
            objs: [Obj::File(0); MAX_RIGHTS],
        }
    }
    pub fn as_slice(&self) -> &[Obj] {
        &self.objs[..self.n]
    }
}

#[derive(Clone, Copy)]
struct Mark {
    /// Stream: position (in bytes ever received) of the first byte the rights came with.
    /// Datagram: unused (the record points at the mark).
    at: u64,
    rights: Rights,
}

#[derive(Clone, Copy)]
struct Rec {
    len: usize,
    from: Addr,
    mark: Option<u8>,
}

const REC0: Rec = Rec {
    len: 0,
    from: Addr::None,
    mark: None,
};

/// Byte ring.
struct Ring {
    buf: [u8; RXCAP],
    head: usize,
    len: usize,
    /// Bytes ever pushed (stream position of the next byte pushed).
    total_in: u64,
}

impl Ring {
    const fn new() -> Ring {
        Ring {
            buf: [0; RXCAP],
            head: 0,
            len: 0,
            total_in: 0,
        }
    }
    fn space(&self) -> usize {
        RXCAP - self.len
    }
    fn push(&mut self, d: &[u8]) -> usize {
        let n = d.len().min(self.space());
        for (i, b) in d[..n].iter().enumerate() {
            self.buf[(self.head + self.len + i) % RXCAP] = *b;
        }
        self.len += n;
        self.total_in += n as u64;
        n
    }
    /// Copy up to `out.len()` bytes from the front; consume them unless `peek`.
    fn pull(&mut self, out: &mut [u8], peek: bool) -> usize {
        let n = out.len().min(self.len);
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = self.buf[(self.head + i) % RXCAP];
        }
        if !peek {
            self.drop_front(n);
        }
        n
    }
    fn drop_front(&mut self, n: usize) {
        let n = n.min(self.len);
        self.head = (self.head + n) % RXCAP;
        self.len -= n;
    }
    /// Stream position of the first unread byte.
    fn read_pos(&self) -> u64 {
        self.total_in - self.len as u64
    }
    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

#[derive(Clone, Copy, Default)]
struct Opts {
    nosigpipe: bool,
    reuseaddr: bool,
    reuseport: bool,
    keepalive: bool,
    broadcast: bool,
    dontroute: bool,
    oobinline: bool,
    nodelay: bool,
    v6only: bool,
    linger: Option<i32>,
    sndbuf: i32,
    rcvbuf: i32,
    /// Microseconds; 0 is "no timeout".
    rcvtimeo_us: u64,
    sndtimeo_us: u64,
    rcvlowat: i32,
}

struct Sock {
    external: bool,
    parent: Option<SockId>,
    reported: bool,
    gen: u32,
    live: bool,
    refs: u16,
    dom: i32,
    ty: i32,
    proto: i32,
    local: Addr,
    peer: Addr,
    /// Connected peer socket (stream), or connected target (Unix datagram).
    peer_sock: Option<SockId>,
    connected: bool,
    /// A stream socket that has been connected once (ENOTCONN versus EOF).
    was_connected: bool,
    listening: bool,
    backlog: usize,
    acceptq: [Option<SockId>; BACKLOG_MAX],
    rx: Ring,
    recs: [Rec; DQ],
    rhead: usize,
    rn: usize,
    marks: [Option<Mark>; NMARK],
    /// This side shut down (or lost) sending.
    cant_send: bool,
    /// This side shut down receiving.
    cant_recv: bool,
    /// No more data will arrive (peer shut down writing, or closed).
    eof: bool,
    /// TCP: the peer closed; the next write is answered by a reset.
    peer_closed: bool,
    so_error: i32,
    nonblock: bool,
    o: Opts,
    seg: Option<Usock>,
}

impl Sock {
    const fn new() -> Sock {
        Sock {
            gen: 0,
            external: false,
            parent: None,
            reported: false,
            live: false,
            refs: 0,
            dom: 0,
            ty: 0,
            proto: 0,
            local: Addr::None,
            peer: Addr::None,
            peer_sock: None,
            connected: false,
            was_connected: false,
            listening: false,
            backlog: 0,
            acceptq: [None; BACKLOG_MAX],
            rx: Ring::new(),
            recs: [REC0; DQ],
            rhead: 0,
            rn: 0,
            marks: [None; NMARK],
            cant_send: false,
            cant_recv: false,
            eof: false,
            peer_closed: false,
            so_error: 0,
            nonblock: false,
            o: Opts {
                nosigpipe: false,
                reuseaddr: false,
                reuseport: false,
                keepalive: false,
                broadcast: false,
                dontroute: false,
                oobinline: false,
                nodelay: false,
                v6only: false,
                linger: None,
                sndbuf: 0,
                rcvbuf: 0,
                rcvtimeo_us: 0,
                sndtimeo_us: 0,
                rcvlowat: 1,
            },
            seg: None,
        }
    }
    fn reset_state(&mut self) {
        let gen = self.gen;
        let (head, rx) = (0, &mut self.rx);
        rx.clear();
        rx.total_in = 0;
        rx.head = head;
        self.gen = gen;
        self.live = false;
        self.external = false;
        self.parent = None;
        self.reported = false;
        self.refs = 0;
        self.local = Addr::None;
        self.peer = Addr::None;
        self.peer_sock = None;
        self.connected = false;
        self.was_connected = false;
        self.listening = false;
        self.backlog = 0;
        self.acceptq = [None; BACKLOG_MAX];
        self.recs = [REC0; DQ];
        self.rhead = 0;
        self.rn = 0;
        self.marks = [None; NMARK];
        self.cant_send = false;
        self.cant_recv = false;
        self.eof = false;
        self.peer_closed = false;
        self.so_error = 0;
        self.nonblock = false;
        self.o = Sock::new().o;
        self.seg = None;
    }
    fn is_stream(&self) -> bool {
        self.ty == SOCK_STREAM
    }
    fn is_inet(&self) -> bool {
        self.dom == AF_INET || self.dom == AF_INET6
    }
    fn is_tcp(&self) -> bool {
        self.is_inet() && self.is_stream()
    }
    fn take_error(&mut self) -> i32 {
        core::mem::take(&mut self.so_error)
    }
}

#[derive(Clone, Copy)]
struct NameEnt {
    name: UnixName,
    /// `None`: the socket is gone but the name stays until unlinked (as a socket file
    /// stays on Darwin): bind gives EADDRINUSE, connect ECONNREFUSED.
    sock: Option<SockId>,
}

/// Configuration fixed at creation.
pub struct Config {
    pub policy: Policy,
}

/// The network stack. `N` is the NIC (F10's `VirtioNet` in the guest, an in-memory wire in
/// tests); `V` is the caller's clock and idle hook (used while ARP resolves).
pub struct Net<N: Nic, V: Env> {
    socks: [Sock; NSOCK],
    names: [Option<NameEnt>; NNAMES],
    seg: Option<Endpoint<Link<N>>>,
    protocol: Option<&'static mut dyn StreamProtocol>,
    pub env: V,
    policy: Policy,
    next_port: u16,
    dead_files: [u32; 2 * MAX_RIGHTS * NMARK],
    n_dead: usize,
    /// Pid of the process making the current call (routing messages carry it).
    pub caller_pid: i32,
    pub ifs: route::Ifaces,
    scratch: [u8; UDP_DGRAM_MAX],
}

fn net_err(e: NetError) -> E {
    match e {
        NetError::Unsupported => E::Unsupported("net_unsupported"),
        NetError::WouldBlock => E::Again,
        e => E::Errno(e.darwin_errno().unwrap_or(EIO)),
    }
}
const EIO: i32 = 5;

fn to_v4(a: &Addr) -> Option<SockAddr> {
    match *a {
        Addr::In4 { ip, port } => Some(SockAddr::new(Ipv4(ip), port)),
        _ => None,
    }
}

fn same_ip(a: &Addr, b: &Addr) -> bool {
    match (a, b) {
        (Addr::In4 { ip: x, .. }, Addr::In4 { ip: y, .. }) => x == y,
        (Addr::In6 { ip: x, .. }, Addr::In6 { ip: y, .. }) => x == y,
        _ => false,
    }
}

impl<N: Nic, V: Env> Net<N, V> {
    /// A stack with `policy`. `nic` is used only when the policy has a segment.
    pub fn new(policy: Policy, nic: Option<N>, env: V) -> Result<Self, NetError> {
        let mut seg = match (policy.segment(), nic) {
            (Some(_), Some(n)) => Some(Endpoint::new(Link::new(n), policy)?),
            _ => None,
        };
        let mac = seg.as_mut().map(|s| s.nic().mac());
        let ifs = route::Ifaces::new(policy.segment().map(|s| (s.local.0, s.prefix)), mac);
        Ok(Net {
            socks: [const { Sock::new() }; NSOCK],
            names: [None; NNAMES],
            seg,
            protocol: None,
            env,
            policy,
            next_port: PORT_FIRST,
            dead_files: [0; 2 * MAX_RIGHTS * NMARK],
            n_dead: 0,
            caller_pid: 0,
            ifs,
            scratch: [0; UDP_DGRAM_MAX],
        })
    }

    pub fn segment(&mut self) -> Option<&mut Endpoint<Link<N>>> {
        self.seg.as_mut()
    }

    fn get(&self, s: SockId) -> R<&Sock> {
        match self.socks.get(s.idx as usize) {
            Some(k) if k.live && k.gen == s.gen => Ok(k),
            _ => Err(E::Errno(EBADF)),
        }
    }
    fn get_mut(&mut self, s: SockId) -> R<&mut Sock> {
        match self.socks.get_mut(s.idx as usize) {
            Some(k) if k.live && k.gen == s.gen => Ok(k),
            _ => Err(E::Errno(EBADF)),
        }
    }
    fn id(&self, i: usize) -> SockId {
        SockId {
            idx: i as u16,
            gen: self.socks[i].gen,
        }
    }

    /// Live sockets (for leak checks).
    pub fn live(&self) -> usize {
        self.socks.iter().filter(|s| s.live).count()
    }
    /// Live Unix names, stale ones included.
    pub fn names(&self) -> usize {
        self.names.iter().filter(|n| n.is_some()).count()
    }

    /// A file right the stack dropped (undelivered in flight); the descriptor layer must
    /// release it.
    pub fn take_dead_file(&mut self) -> Option<u32> {
        if self.n_dead == 0 {
            return None;
        }
        self.n_dead -= 1;
        Some(self.dead_files[self.n_dead])
    }

    fn alloc(&mut self, dom: i32, ty: i32, proto: i32) -> R<SockId> {
        let i = self
            .socks
            .iter()
            .position(|s| !s.live)
            .ok_or(E::Errno(ENOBUFS))?;
        let k = &mut self.socks[i];
        k.reset_state();
        k.gen = k.gen.wrapping_add(1);
        k.live = true;
        k.refs = 1;
        k.dom = dom;
        k.ty = ty;
        k.proto = proto;
        let (snd, rcv) = match (dom, ty) {
            (AF_UNIX, SOCK_STREAM) => (UNIX_STREAM_BUF, UNIX_STREAM_BUF),
            (AF_UNIX, _) => (UNIX_DGRAM_SNDBUF, UNIX_DGRAM_RCVBUF),
            (_, SOCK_STREAM) => (TCP_SNDBUF, TCP_RCVBUF),
            (_, SOCK_DGRAM) => (UDP_SNDBUF, UDP_RCVBUF),
            _ => (8192, 8192),
        };
        k.o.sndbuf = snd;
        k.o.rcvbuf = rcv;
        if dom == AF_UNIX {
            k.local = Addr::UnixUnnamed;
        }
        Ok(self.id(i))
    }

    // ---- creation ----------------------------------------------------------------------

    /// `socket(domain, type, protocol)`.
    pub fn socket(&mut self, dom: i32, ty: i32, proto: i32) -> R<SockId> {
        match dom {
            AF_UNIX => match ty {
                SOCK_STREAM | SOCK_DGRAM if proto == 0 => {}
                _ => return Err(EPROTONOSUPPORT.into()),
            },
            AF_INET | AF_INET6 => match (ty, proto) {
                (SOCK_STREAM, 0 | IPPROTO_TCP) | (SOCK_DGRAM, 0 | IPPROTO_UDP) => {}
                (SOCK_STREAM, IPPROTO_UDP) | (SOCK_DGRAM, IPPROTO_TCP) => {
                    return Err(EPROTOTYPE.into())
                }
                (SOCK_RAW, _) => return Err(E::Unsupported("socket_raw_inet")),
                _ => return Err(EPROTONOSUPPORT.into()),
            },
            AF_ROUTE => match (ty, proto) {
                (SOCK_RAW, AF_UNSPEC | AF_INET | AF_INET6) => {}
                (SOCK_RAW, _) => return Err(EPROTONOSUPPORT.into()),
                _ => return Err(EPROTONOSUPPORT.into()),
            },
            // Domains Darwin has and this slice does not: NDRV, KEY, SYSTEM.
            27 => return Err(E::Unsupported("socket_af_ndrv")),
            29 => return Err(E::Unsupported("socket_pf_key")),
            32 => return Err(E::Unsupported("socket_af_system")),
            _ => return Err(EAFNOSUPPORT.into()),
        }
        let proto = if proto == 0 && dom != AF_ROUTE && dom != AF_UNIX {
            if ty == SOCK_STREAM {
                IPPROTO_TCP
            } else {
                IPPROTO_UDP
            }
        } else {
            proto
        };
        self.alloc(dom, ty, proto)
    }

    /// `socketpair(domain, type, protocol)`: Unix only.
    pub fn socketpair(&mut self, dom: i32, ty: i32, proto: i32) -> R<(SockId, SockId)> {
        if dom != AF_UNIX {
            // Darwin: inet protocols have no connect2.
            return match dom {
                AF_INET | AF_INET6 => {
                    self.socket(dom, ty, proto).map(|s| self.release(s))?;
                    Err(EOPNOTSUPP.into())
                }
                _ => Err(EAFNOSUPPORT.into()),
            };
        }
        let a = self.socket(dom, ty, proto)?;
        let b = match self.socket(dom, ty, proto) {
            Ok(b) => b,
            Err(e) => {
                self.release(a);
                return Err(e);
            }
        };
        for (x, y) in [(a, b), (b, a)] {
            let k = self.get_mut(x)?;
            k.peer_sock = Some(y);
            k.peer = Addr::UnixUnnamed;
            k.connected = true;
            k.was_connected = true;
        }
        Ok((a, b))
    }

    // ---- references --------------------------------------------------------------------

    pub fn retain(&mut self, s: SockId) -> R<()> {
        let k = self.get_mut(s)?;
        k.refs += 1;
        Ok(())
    }

    /// Drop one reference; the last one closes the socket.
    pub fn release(&mut self, s: SockId) {
        let Ok(k) = self.get_mut(s) else { return };
        k.refs -= 1;
        if k.refs == 0 {
            self.teardown(s);
        }
    }

    fn drop_rights(&mut self, r: Rights) {
        for o in r.as_slice() {
            match *o {
                Obj::Sock(x) => self.release(x),
                Obj::File(h) => {
                    if self.n_dead < self.dead_files.len() {
                        self.dead_files[self.n_dead] = h;
                        self.n_dead += 1;
                    }
                }
            }
        }
    }

    fn flush_rx(&mut self, s: SockId) {
        let i = s.idx as usize;
        let marks = core::mem::replace(&mut self.socks[i].marks, [None; NMARK]);
        let k = &mut self.socks[i];
        k.rx.clear();
        k.recs = [REC0; DQ];
        k.rhead = 0;
        k.rn = 0;
        for m in marks.into_iter().flatten() {
            self.drop_rights(m.rights);
        }
    }

    fn teardown(&mut self, s: SockId) {
        let i = s.idx as usize;
        if self.socks[i].external {
            let abort = self.socks[i].rx.len != 0 || self.socks[i].o.linger == Some(0);
            self.protocol.as_mut().unwrap().close(s, abort);
            let _ = self.flush_transport();
        }
        if self.socks[i].listening {
            for j in 0..NSOCK {
                if self.socks[j].parent == Some(s) {
                    self.release(self.id(j));
                }
            }
        }
        // Pending connections die with the listener; their clients see a reset.
        let q = core::mem::replace(&mut self.socks[i].acceptq, [None; BACKLOG_MAX]);
        for p in q.into_iter().flatten() {
            self.release(p);
        }
        let (tcp, unread, linger0) = {
            let k = &self.socks[i];
            (k.is_tcp(), k.rx.len > 0, k.o.linger == Some(0))
        };
        if let Some(p) = self.socks[i].peer_sock {
            let stream = self.socks[i].is_stream();
            if let Ok(pk) = self.get_mut(p) {
                if stream {
                    pk.peer_sock = None;
                    pk.eof = true;
                    if tcp && (unread || linger0) {
                        // Closing with unread data (or SO_LINGER 0) resets the connection.
                        pk.so_error = ECONNRESET;
                        pk.cant_send = true;
                    } else if tcp {
                        pk.peer_closed = true;
                    } else {
                        // Unix: the peer can no longer send.
                        pk.cant_send = true;
                    }
                }
            }
        }
        // Unix datagram senders connected to this socket lose their target.
        for j in 0..NSOCK {
            if j == i || !self.socks[j].live {
                continue;
            }
            let k = &mut self.socks[j];
            if !k.is_stream() && k.peer_sock == Some(s) {
                k.peer_sock = None;
                k.connected = false;
                k.so_error = ECONNRESET;
            }
        }
        for n in self.names.iter_mut().flatten() {
            if n.sock == Some(s) {
                n.sock = None;
            }
        }
        if let (Some(u), Some(seg)) = (self.socks[i].seg, self.seg.as_mut()) {
            seg.close(u);
        }
        self.flush_rx(s);
        let k = &mut self.socks[i];
        let gen = k.gen;
        k.reset_state();
        k.gen = gen.wrapping_add(1);
    }

    /// Forget a Unix name (the BSD `unlink` of a socket path calls this). Returns whether a
    /// name was removed.
    pub fn unlink_name(&mut self, path: &[u8]) -> bool {
        for n in self.names.iter_mut() {
            if matches!(n, Some(e) if e.name.path() == path) {
                *n = None;
                return true;
            }
        }
        false
    }

    // ---- addressing --------------------------------------------------------------------

    fn is_local_ip(&self, a: &Addr) -> bool {
        match a {
            Addr::In4 { ip, .. } => *ip == [127, 0, 0, 1] || self.ifs.en0_ip() == Some(*ip),
            Addr::In6 { ip, .. } => *ip == IN6_LOOPBACK,
            _ => false,
        }
    }

    fn check_family(&self, k: &Sock, a: &Addr) -> R<()> {
        if a.family() != k.dom {
            return Err(EAFNOSUPPORT.into());
        }
        Ok(())
    }

    fn port_conflict(&self, me: usize, a: &Addr) -> bool {
        let k = &self.socks[me];
        let port = a.port().unwrap_or(0);
        self.socks.iter().enumerate().any(|(j, o)| {
            if j == me || !o.live || o.dom != k.dom || o.ty != k.ty {
                return false;
            }
            if o.local.port() != Some(port) || matches!(o.local, Addr::None) {
                return false;
            }
            // Accepted connections share the listener's port without binding it.
            if o.was_connected && o.is_stream() && !o.listening && o.peer_sock.is_some() {
                let bound_by_accept = self.socks.iter().any(|l| {
                    l.live && l.listening && l.local.port() == Some(port) && l.dom == o.dom
                });
                if bound_by_accept {
                    return false;
                }
            }
            if k.o.reuseport && o.o.reuseport {
                return false;
            }
            if same_ip(&o.local, a) {
                return true;
            }
            // Wildcard against a specific address: allowed with SO_REUSEADDR (BSD rule).
            if o.local.is_wildcard() || a.is_wildcard() {
                return !k.o.reuseaddr;
            }
            false
        })
    }

    fn pick_port(&mut self, me: usize, a: &Addr) -> R<u16> {
        let span = (PORT_LAST - PORT_FIRST) as u32 + 1;
        for _ in 0..span {
            let p = self.next_port;
            self.next_port = if p == PORT_LAST { PORT_FIRST } else { p + 1 };
            if !self.port_conflict(me, &a.with_port(p)) {
                return Ok(p);
            }
        }
        Err(EADDRNOTAVAIL.into())
    }

    fn wildcard(dom: i32) -> Addr {
        if dom == AF_INET6 {
            Addr::v6(IN6_ANY, 0)
        } else {
            Addr::v4(0, 0, 0, 0, 0)
        }
    }

    /// Bind an inet socket to `a` (port 0 picks one); also opens the segment port for UDP.
    fn bind_inet(&mut self, s: SockId, a: Addr) -> R<()> {
        let i = s.idx as usize;
        if !a.is_wildcard() && !self.is_local_ip(&a) {
            return Err(EADDRNOTAVAIL.into());
        }
        let port = match a.port() {
            Some(0) => self.pick_port(i, &a)?,
            Some(p) => {
                if self.port_conflict(i, &a) {
                    return Err(EADDRINUSE.into());
                }
                p
            }
            None => return Err(EINVAL.into()),
        };
        let a = a.with_port(port);
        let k = &self.socks[i];
        if k.ty == SOCK_DGRAM && k.dom == AF_INET && self.seg.is_some() {
            let on_seg =
                a.is_wildcard() || matches!(a, Addr::In4{ip, ..} if Some(ip) == self.ifs.en0_ip());
            if on_seg {
                let seg = self.seg.as_mut().expect("checked");
                let u = seg.bind(port).map_err(net_err)?;
                self.socks[i].seg = Some(u);
            }
        }
        self.socks[i].local = a;
        Ok(())
    }

    /// `bind(s, addr)`.
    pub fn bind(&mut self, s: SockId, a: &Addr) -> R<()> {
        let k = self.get(s)?;
        if k.dom == AF_ROUTE {
            return Err(EOPNOTSUPP.into());
        }
        self.check_family(k, a)?;
        let bound = match k.local {
            Addr::None | Addr::UnixUnnamed => false,
            ref l => l.port() != Some(0),
        };
        if bound {
            return Err(EINVAL.into());
        }
        if k.dom == AF_UNIX {
            let Addr::Unix(name) = *a else {
                return Err(EINVAL.into());
            };
            if self
                .names
                .iter()
                .flatten()
                .any(|n| n.name.path() == name.path())
            {
                return Err(EADDRINUSE.into());
            }
            let slot = self
                .names
                .iter_mut()
                .find(|n| n.is_none())
                .ok_or(E::Errno(ENOSPC))?;
            *slot = Some(NameEnt {
                name,
                sock: Some(s),
            });
            self.get_mut(s)?.local = *a;
            return Ok(());
        }
        self.policy.check_enabled().map_err(net_err)?;
        self.bind_inet(s, *a)
    }

    fn autobind(&mut self, s: SockId, toward: Option<&Addr>) -> R<()> {
        let k = self.get(s)?;
        let needs = matches!(k.local, Addr::None) || k.local.port() == Some(0);
        if !needs {
            // Bound to a wildcard: a connection fixes the local address.
            if let (Some(t), true) = (toward, k.local.is_wildcard() && k.is_stream()) {
                let p = k.local.port().unwrap_or(0);
                let ip = self.source_for(t);
                self.get_mut(s)?.local = ip.with_port(p);
            }
            return Ok(());
        }
        let a = match toward {
            Some(t) if k.is_stream() => self.source_for(t),
            _ => Self::wildcard(k.dom),
        };
        self.bind_inet(s, a.with_port(0))
    }

    /// The source address used toward `dst`: the destination itself when it is one of
    /// ours (delivered through lo0), else en0's address.
    fn source_for(&self, dst: &Addr) -> Addr {
        match dst {
            Addr::In4 { ip, .. } if self.is_local_ip(dst) => {
                Addr::v4(ip[0], ip[1], ip[2], ip[3], 0)
            }
            Addr::In4 { .. } => {
                let ip = self.ifs.en0_ip().unwrap_or([127, 0, 0, 1]);
                Addr::v4(ip[0], ip[1], ip[2], ip[3], 0)
            }
            Addr::In6 { .. } => Addr::v6(IN6_LOOPBACK, 0),
            a => *a,
        }
    }

    /// INADDR_ANY / `::` as a destination means this host (BSD in_pcbconnect).
    fn dst_fix(a: Addr) -> Addr {
        match a {
            Addr::In4 {
                ip: [0, 0, 0, 0],
                port,
            } => Addr::v4(127, 0, 0, 1, port),
            Addr::In6 { ip, port, .. } if ip == IN6_ANY => Addr::v6(IN6_LOOPBACK, port),
            a => a,
        }
    }

    fn lookup_name(&self, a: &Addr, ty: i32) -> R<SockId> {
        let Addr::Unix(name) = a else {
            return Err(EINVAL.into());
        };
        let ent = self
            .names
            .iter()
            .flatten()
            .find(|n| n.name.path() == name.path())
            .ok_or(E::Errno(ENOENT))?;
        let t = ent.sock.ok_or(E::Errno(ECONNREFUSED))?;
        if self.get(t)?.ty != ty {
            return Err(EPROTOTYPE.into());
        }
        Ok(t)
    }

    fn find_listener(&self, dom: i32, dst: &Addr) -> Option<usize> {
        let port = dst.port()?;
        let mut wild = None;
        for (j, o) in self.socks.iter().enumerate() {
            if !o.live || !o.listening || o.dom != dom || o.local.port() != Some(port) {
                continue;
            }
            if same_ip(&o.local, dst) {
                return Some(j);
            }
            if o.local.is_wildcard() && wild.is_none() {
                wild = Some(j);
            }
        }
        wild
    }

    fn find_udp(&self, dom: i32, dst: &Addr) -> Option<usize> {
        let port = dst.port()?;
        let mut wild = None;
        for (j, o) in self.socks.iter().enumerate() {
            if !o.live || o.ty != SOCK_DGRAM || o.dom != dom || o.local.port() != Some(port) {
                continue;
            }
            if same_ip(&o.local, dst) {
                return Some(j);
            }
            if o.local.is_wildcard() && wild.is_none() {
                wild = Some(j);
            }
        }
        wild
    }

    // ---- connections -------------------------------------------------------------------

    /// `connect(s, addr)`. `nb`: the socket is non-blocking (a TCP connect then reports
    /// EINPROGRESS, as on Darwin, even though loopback completes at once).
    pub fn connect(&mut self, s: SockId, a: &Addr) -> R<()> {
        let k = self.get(s)?;
        let nb = k.nonblock;
        if k.dom == AF_ROUTE {
            return Err(EOPNOTSUPP.into());
        }
        if k.listening {
            return Err(EOPNOTSUPP.into());
        }
        // Datagram sockets: AF_UNSPEC disconnects.
        if !k.is_stream() && matches!(a, Addr::None) {
            let k = self.get_mut(s)?;
            k.connected = false;
            k.peer_sock = None;
            k.peer = Addr::None;
            return Ok(());
        }
        self.check_family(k, a)?;
        if k.is_stream() && (k.connected || k.was_connected) {
            return Err(EISCONN.into());
        }
        if k.external {
            return self.dial(s, *a);
        }
        match (k.dom, k.ty) {
            (AF_UNIX, SOCK_STREAM) => {
                let l = self.lookup_name(a, SOCK_STREAM)?;
                if !self.get(l)?.listening {
                    return Err(ECONNREFUSED.into());
                }
                self.establish(s, l, *a, self.get(s)?.local)
            }
            (AF_UNIX, _) => {
                let t = self.lookup_name(a, SOCK_DGRAM)?;
                let k = self.get_mut(s)?;
                k.peer_sock = Some(t);
                k.peer = *a;
                k.connected = true;
                Ok(())
            }
            (_, SOCK_STREAM) => {
                self.policy.check_enabled().map_err(net_err)?;
                let dst = Self::dst_fix(*a);
                if dst.port() == Some(0) {
                    return Err(EADDRNOTAVAIL.into());
                }
                if !self.is_local_ip(&dst) {
                    self.route_check(&dst)?;
                    return self.dial(s, dst);
                }
                let l = self
                    .find_listener(k.dom, &dst)
                    .ok_or(E::Errno(ECONNREFUSED))?;
                self.autobind(s, Some(&dst))?;
                let me = self.get(s)?.local;
                let l = self.id(l);
                self.establish(s, l, dst, me)?;
                if nb {
                    return Err(EINPROGRESS.into());
                }
                Ok(())
            }
            _ => {
                self.policy.check_enabled().map_err(net_err)?;
                let dst = Self::dst_fix(*a);
                if !self.is_local_ip(&dst) {
                    self.route_check(&dst)?;
                }
                self.autobind(s, Some(&dst))?;
                let k = self.get_mut(s)?;
                k.peer = dst;
                k.connected = true;
                Ok(())
            }
        }
    }

    fn route_check(&self, dst: &Addr) -> R<()> {
        match dst {
            Addr::In4 { ip, .. } => {
                self.policy.route(Ipv4(*ip)).map_err(net_err)?;
                if self.seg.is_none() {
                    return Err(ENETUNREACH.into());
                }
                Ok(())
            }
            _ => Err(ENETUNREACH.into()),
        }
    }

    /// Queue a new server-side socket on listener `l`, connected to client `c`.
    fn establish(&mut self, c: SockId, l: SockId, server_addr: Addr, client_addr: Addr) -> R<()> {
        let lk = self.get(l)?;
        let (dom, ty, proto) = (lk.dom, lk.ty, lk.proto);
        let opts = lk.o;
        let limit = lk.backlog.clamp(1, BACKLOG_MAX);
        let qn = lk.acceptq.iter().flatten().count();
        if qn >= limit {
            return Err(ECONNREFUSED.into());
        }
        let local = if dom == AF_UNIX {
            lk.local
        } else {
            server_addr
        };
        let a = self.alloc(dom, ty, proto)?;
        {
            let ak = self.get_mut(a)?;
            ak.o = opts;
            ak.local = local;
            ak.peer = client_addr;
            ak.peer_sock = Some(c);
            ak.connected = true;
            ak.was_connected = true;
        }
        {
            let ck = self.get_mut(c)?;
            ck.peer = if dom == AF_UNIX { server_addr } else { local };
            ck.peer_sock = Some(a);
            ck.connected = true;
            ck.was_connected = true;
        }
        let lk = self.get_mut(l)?;
        let slot = lk
            .acceptq
            .iter_mut()
            .find(|x| x.is_none())
            .expect("counted");
        *slot = Some(a);
        Ok(())
    }

    /// `listen(s, backlog)`.
    pub fn listen(&mut self, s: SockId, backlog: i32) -> R<()> {
        let k = self.get(s)?;
        if !k.is_stream() {
            return Err(EOPNOTSUPP.into());
        }
        if k.connected || k.was_connected {
            return Err(EINVAL.into());
        }
        if k.dom == AF_UNIX && !matches!(k.local, Addr::Unix(_)) {
            return Err(EINVAL.into());
        }
        if k.is_inet() {
            self.policy.check_enabled().map_err(net_err)?;
            self.autobind(s, None)?;
        }
        let k = self.get_mut(s)?;
        k.listening = true;
        k.backlog = backlog.clamp(0, BACKLOG_MAX as i32) as usize;
        Ok(())
    }

    /// `accept(s)`: the new socket (its reference passes to the caller) and its peer.
    pub fn accept(&mut self, s: SockId) -> R<(SockId, Addr)> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        let k = self.get_mut(s)?;
        if !k.listening {
            return Err(EINVAL.into());
        }
        let Some(a) = k.acceptq[0] else {
            return Err(E::Again);
        };
        k.acceptq.rotate_left(1);
        k.acceptq[BACKLOG_MAX - 1] = None;
        let peer = self.get(a)?.peer;
        Ok((a, peer))
    }

    /// `shutdown(s, how)`.
    pub fn shutdown(&mut self, s: SockId, how: i32) -> R<()> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        if !(SHUT_RD..=SHUT_RDWR).contains(&how) {
            return Err(EINVAL.into());
        }
        let k = self.get(s)?;
        if !k.connected && k.dom != AF_ROUTE {
            return Err(ENOTCONN.into());
        }
        if how != SHUT_WR {
            self.get_mut(s)?.cant_recv = true;
            self.flush_rx(s);
        }
        if how != SHUT_RD {
            let k = self.get_mut(s)?;
            k.cant_send = true;
            if k.external {
                self.protocol.as_mut().unwrap().shutdown(s);
                return self.flush_transport();
            }
            if let (true, Some(p)) = (k.is_stream(), k.peer_sock) {
                if let Ok(pk) = self.get_mut(p) {
                    pk.eof = true;
                }
            }
        }
        Ok(())
    }

    // ---- data --------------------------------------------------------------------------

    /// Send `data`. `to`: destination for unconnected datagram sockets. `rights`: objects
    /// to pass (Unix only); on success the stack owns one reference to each, which the
    /// caller must have taken. On failure the caller keeps them.
    pub fn send(&mut self, s: SockId, data: &[u8], to: Option<&Addr>, rights: &[Obj]) -> R<usize> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        let k = self.get_mut(s)?;
        if k.cant_send {
            return Err(EPIPE.into());
        }
        let err = k.take_error();
        if err != 0 {
            return Err(err.into());
        }
        if !rights.is_empty() && k.dom != AF_UNIX {
            return Err(EINVAL.into());
        }
        if rights.len() > MAX_RIGHTS {
            return Err(ETOOMANYREFS.into());
        }
        let (dom, ty) = (k.dom, k.ty);
        match ty {
            SOCK_STREAM => self.send_stream(s, data, to, rights),
            SOCK_RAW if dom == AF_ROUTE => self.send_route(s, data),
            _ => self.send_dgram(s, data, to, rights),
        }
    }

    fn send_stream(
        &mut self,
        s: SockId,
        data: &[u8],
        to: Option<&Addr>,
        rights: &[Obj],
    ) -> R<usize> {
        let k = self.get_mut(s)?;
        if !k.connected {
            return Err(ENOTCONN.into());
        }
        if to.is_some() && k.dom == AF_UNIX {
            return Err(EISCONN.into());
        }
        if k.external {
            let n = self.protocol.as_mut().unwrap().write(s, data)?;
            self.flush_transport()?;
            return Ok(n);
        }
        let Some(p) = k.peer_sock else {
            if k.peer_closed {
                // TCP: the peer closed. This write is answered by a reset: it "succeeds",
                // and the connection is dropped (next write EPIPE, next read ECONNRESET).
                k.peer_closed = false;
                k.cant_send = true;
                k.so_error = ECONNRESET;
                return Ok(data.len());
            }
            return Err(ENOTCONN.into());
        };
        if data.is_empty() && rights.is_empty() {
            return Ok(0);
        }
        if data.is_empty() {
            // Choice: rights need at least one byte on a stream here.
            return Err(EINVAL.into());
        }
        let pk = self.get_mut(p)?;
        if pk.cant_recv {
            // Receiver shut down reading: bytes are discarded (BSD).
            return Ok(data.len());
        }
        let space = pk.rx.space();
        // A write up to the buffer size is all-or-nothing (the caller blocks until it
        // fits); a larger one is cut to what fits (see README: short writes).
        let n = if data.len() <= RXCAP {
            if space < data.len() {
                return Err(E::Again);
            }
            data.len()
        } else {
            if space == 0 {
                return Err(E::Again);
            }
            space
        };
        if !rights.is_empty() {
            let at = pk.rx.total_in;
            let slot = pk
                .marks
                .iter_mut()
                .find(|m| m.is_none())
                .ok_or(E::Errno(ENOBUFS))?;
            let mut r = Rights::none();
            r.n = rights.len();
            r.objs[..rights.len()].copy_from_slice(rights);
            *slot = Some(Mark { at, rights: r });
        }
        pk.rx.push(&data[..n]);
        Ok(n)
    }

    fn enqueue(&mut self, t: usize, data: &[u8], from: Addr, rights: &[Obj]) -> R<()> {
        let k = &mut self.socks[t];
        if k.rn >= DQ || k.rx.space() < data.len() {
            return Err(ENOBUFS.into());
        }
        let mark = if rights.is_empty() {
            None
        } else {
            let m = k
                .marks
                .iter()
                .position(|m| m.is_none())
                .ok_or(E::Errno(ENOBUFS))?;
            let mut r = Rights::none();
            r.n = rights.len();
            r.objs[..rights.len()].copy_from_slice(rights);
            k.marks[m] = Some(Mark { at: 0, rights: r });
            Some(m as u8)
        };
        k.rx.push(data);
        let slot = (k.rhead + k.rn) % DQ;
        k.recs[slot] = Rec {
            len: data.len(),
            from,
            mark,
        };
        k.rn += 1;
        Ok(())
    }

    fn send_dgram(
        &mut self,
        s: SockId,
        data: &[u8],
        to: Option<&Addr>,
        rights: &[Obj],
    ) -> R<usize> {
        let k = self.get(s)?;
        let (dom, connected) = (k.dom, k.connected);
        if connected && to.is_some() {
            return Err(EISCONN.into());
        }
        let max = if dom == AF_UNIX {
            UNIX_DGRAM_MAX
        } else {
            UDP_DGRAM_MAX
        };
        if data.len() > max {
            return Err(EMSGSIZE.into());
        }
        if dom == AF_UNIX {
            let t = match (to, k.peer_sock) {
                (Some(a), _) => {
                    self.check_family(k, a)?;
                    self.lookup_name(a, SOCK_DGRAM)?
                }
                (None, Some(p)) => p,
                (None, None) => return Err(if connected { ENOTCONN } else { EDESTADDRREQ }.into()),
            };
            let from = k.local;
            let tk = self.get(t)?;
            if tk.cant_recv {
                return Ok(data.len());
            }
            self.enqueue(t.idx as usize, data, from, rights)?;
            return Ok(data.len());
        }
        // UDP.
        self.policy.check_enabled().map_err(net_err)?;
        let dst = match to {
            Some(a) => {
                self.check_family(k, a)?;
                Self::dst_fix(*a)
            }
            None if connected => k.peer,
            None => return Err(EDESTADDRREQ.into()),
        };
        if dst.port() == Some(0) {
            return Err(EADDRNOTAVAIL.into());
        }
        let local = self.is_local_ip(&dst);
        if !local {
            self.route_check(&dst)?;
        }
        self.autobind(s, None)?;
        let me = self.get(s)?.local;
        if local {
            let src = self.source_for(&dst).with_port(me.port().unwrap_or(0));
            match self.find_udp(dom, &dst) {
                Some(t) => {
                    // A full receiver drops the datagram silently (UDP).
                    let _ = self.enqueue(t, data, src, &[]);
                }
                None if connected => {
                    // ICMP port unreachable reaches a connected socket as ECONNREFUSED.
                    self.get_mut(s)?.so_error = ECONNREFUSED;
                }
                None => {}
            }
            return Ok(data.len());
        }
        let u = match self.get(s)?.seg {
            Some(u) => u,
            None => return Err(EADDRNOTAVAIL.into()),
        };
        let dst4 = to_v4(&dst).ok_or(E::Errno(ENETUNREACH))?;
        let seg = self.seg.as_mut().ok_or(E::Errno(ENETUNREACH))?;
        seg.send_to(u, dst4, data, &mut self.env, ARP_TIMEOUT_MS)
            .map_err(|e| match e {
                // An unanswered ARP: the host is down.
                NetError::TimedOut => E::Errno(EHOSTUNREACH),
                e => net_err(e),
            })
    }

    fn send_route(&mut self, s: SockId, data: &[u8]) -> R<usize> {
        let mut reply = [0u8; route::MAX_MSG];
        let pid = self.caller_pid;
        let (res, n) = self.ifs.output(data, pid, &mut reply);
        let _ = s;
        if n > 0 {
            self.broadcast_route(&reply[..n]);
        }
        res.map(|_| data.len())
    }

    /// Deliver a routing message to every routing socket whose protocol filter matches.
    fn broadcast_route(&mut self, msg: &[u8]) {
        for j in 0..NSOCK {
            let k = &self.socks[j];
            if k.live && k.dom == AF_ROUTE && !k.cant_recv {
                let _ = self.enqueue(j, msg, Addr::Route, &[]);
            }
        }
    }

    /// Move datagrams waiting at the segment endpoint into the socket's queue.
    fn pump(&mut self, s: SockId) {
        let Ok(k) = self.get(s) else { return };
        let Some(u) = k.seg else { return };
        let i = s.idx as usize;
        loop {
            if self.socks[i].rn >= DQ {
                return;
            }
            let Some(seg) = self.seg.as_mut() else { return };
            match seg.recv_from(u, &mut self.scratch, &mut self.env, 0) {
                Ok((n, from)) => {
                    let data = self.scratch;
                    let from = Addr::In4 {
                        ip: from.ip.0,
                        port: from.port,
                    };
                    let k = &self.socks[i];
                    // A connected UDP socket only takes datagrams from its peer.
                    if k.connected && k.peer != from {
                        continue;
                    }
                    let _ = self.enqueue(i, &data[..n], from, &[]);
                }
                Err(_) => return,
            }
        }
    }

    /// Receive into `buf`. Returns (bytes, msg_flags). `from` gets the source (datagram
    /// sockets; `Addr::None` for streams). `rights` gets passed objects (ownership moves to
    /// the caller) unless `MSG_PEEK`. `nb`: the call will not wait (MSG_WAITALL then
    /// returns what is there).
    pub fn recv(
        &mut self,
        s: SockId,
        buf: &mut [u8],
        flags: i32,
        nb: bool,
        from: &mut Addr,
        rights: &mut Rights,
    ) -> R<(usize, i32)> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        *from = Addr::None;
        *rights = Rights::none();
        let peek = flags & MSG_PEEK != 0;
        if flags & MSG_OOB != 0 {
            let k = self.get(s)?;
            return Err(if k.dom == AF_UNIX {
                E::Errno(EOPNOTSUPP)
            } else {
                E::Unsupported("msg_oob")
            });
        }
        let k = self.get(s)?;
        if k.is_stream() {
            return self.recv_stream(s, buf, flags, nb, peek, rights);
        }
        self.pump(s);
        let k = self.get_mut(s)?;
        if k.rn == 0 {
            let e = k.take_error();
            if e != 0 {
                return Err(e.into());
            }
            if k.cant_recv {
                return Ok((0, 0));
            }
            return Err(E::Again);
        }
        let rec = k.recs[k.rhead];
        let mut tmp = [0u8; 0];
        let _ = &mut tmp;
        let n = rec.len.min(buf.len());
        k.rx.pull(&mut buf[..n], peek);
        let mut mflags = 0;
        if rec.len > buf.len() {
            mflags |= MSG_TRUNC;
        }
        *from = rec.from;
        if !peek {
            k.rx.drop_front(rec.len - n);
            k.recs[k.rhead] = REC0;
            k.rhead = (k.rhead + 1) % DQ;
            k.rn -= 1;
            if let Some(m) = rec.mark {
                if let Some(mk) = k.marks[m as usize].take() {
                    *rights = mk.rights;
                }
            }
        }
        Ok((n, mflags))
    }

    fn recv_stream(
        &mut self,
        s: SockId,
        buf: &mut [u8],
        flags: i32,
        nb: bool,
        peek: bool,
        rights: &mut Rights,
    ) -> R<(usize, i32)> {
        let k = self.get_mut(s)?;
        if k.listening || !k.was_connected {
            return Err(ENOTCONN.into());
        }
        if buf.is_empty() {
            return Ok((0, 0));
        }
        if k.rx.len == 0 {
            let e = k.take_error();
            if e != 0 {
                return Err(e.into());
            }
            if k.eof || k.cant_recv {
                return Ok((0, 0));
            }
            return Err(E::Again);
        }
        let pos = k.rx.read_pos();
        // Rights ride with the byte they were sent with; a read stops before the next
        // byte that carries rights, so each set arrives with its own data.
        let mut limit = k.rx.len;
        let mut here = None;
        for (j, m) in k.marks.iter().enumerate() {
            if let Some(m) = m {
                if m.at == pos {
                    here = Some(j);
                } else if m.at > pos {
                    limit = limit.min((m.at - pos) as usize);
                }
            }
        }
        if flags & MSG_WAITALL != 0 && !nb && !peek {
            let want = buf.len().min(RXCAP);
            if limit < want && !k.eof && k.so_error == 0 && here.is_none() && limit == k.rx.len {
                return Err(E::Again);
            }
        }
        let n = buf.len().min(limit);
        k.rx.pull(&mut buf[..n], peek);
        if !peek {
            if let Some(j) = here {
                if let Some(m) = k.marks[j].take() {
                    *rights = m.rights;
                }
            }
        }
        Ok((n, 0))
    }

    // ---- state queries -----------------------------------------------------------------

    pub fn local_addr(&self, s: SockId) -> R<Addr> {
        let k = self.get(s)?;
        Ok(match k.local {
            Addr::None if k.is_inet() => Self::wildcard(k.dom),
            a => a,
        })
    }

    pub fn peer_addr(&self, s: SockId) -> R<Addr> {
        let k = self.get(s)?;
        if !k.connected {
            return Err(ENOTCONN.into());
        }
        Ok(k.peer)
    }

    /// `SO_NREAD`: stream bytes waiting, or the size of the first datagram.
    pub fn nread(&mut self, s: SockId) -> R<usize> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        self.pump(s);
        let k = self.get(s)?;
        Ok(if k.is_stream() {
            k.rx.len
        } else if k.rn > 0 {
            k.recs[k.rhead].len
        } else {
            0
        })
    }

    /// `FIONREAD`: all data bytes waiting.
    pub fn fionread(&mut self, s: SockId) -> R<usize> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        self.pump(s);
        Ok(self.get(s)?.rx.len)
    }

    pub fn nonblock(&self, s: SockId) -> R<bool> {
        Ok(self.get(s)?.nonblock)
    }
    pub fn set_nonblock(&mut self, s: SockId, on: bool) -> R<()> {
        self.get_mut(s)?.nonblock = on;
        Ok(())
    }
    pub fn nosigpipe(&self, s: SockId) -> R<bool> {
        Ok(self.get(s)?.o.nosigpipe)
    }
    pub fn timeouts_us(&self, s: SockId) -> R<(u64, u64)> {
        let k = self.get(s)?;
        Ok((k.o.rcvtimeo_us, k.o.sndtimeo_us))
    }
    pub fn is_listening(&self, s: SockId) -> R<bool> {
        Ok(self.get(s)?.listening)
    }
    pub fn refs(&self, s: SockId) -> R<u16> {
        Ok(self.get(s)?.refs)
    }

    // ---- options -----------------------------------------------------------------------

    /// `setsockopt`. `v`: the caller's bytes (`optlen` of them).
    pub fn setsockopt(&mut self, s: SockId, level: i32, name: i32, v: &[u8]) -> R<()> {
        let int = |v: &[u8]| -> R<i32> {
            if v.len() < 4 {
                return Err(EINVAL.into());
            }
            Ok(i32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        };
        let tv = |v: &[u8]| -> R<u64> {
            if v.len() < TIMEVAL_LEN {
                return Err(EINVAL.into());
            }
            let sec = i64::from_le_bytes(v[0..8].try_into().expect("8"));
            let usec = i32::from_le_bytes(v[8..12].try_into().expect("4"));
            if sec < 0 || !(0..1_000_000).contains(&usec) {
                return Err(EDOM.into());
            }
            Ok((sec as u64).saturating_mul(1_000_000) + usec as u64)
        };
        let k = self.get_mut(s)?;
        match (level, name) {
            (SOL_SOCKET, SO_NOSIGPIPE) => k.o.nosigpipe = int(v)? != 0,
            (SOL_SOCKET, SO_REUSEADDR) => k.o.reuseaddr = int(v)? != 0,
            (SOL_SOCKET, SO_REUSEPORT) => k.o.reuseport = int(v)? != 0,
            (SOL_SOCKET, SO_KEEPALIVE) => k.o.keepalive = int(v)? != 0,
            (SOL_SOCKET, SO_BROADCAST) => k.o.broadcast = int(v)? != 0,
            (SOL_SOCKET, SO_DONTROUTE) => k.o.dontroute = int(v)? != 0,
            (SOL_SOCKET, SO_OOBINLINE) => k.o.oobinline = int(v)? != 0,
            (SOL_SOCKET, SO_SNDBUF) | (SOL_SOCKET, SO_RCVBUF) => {
                let n = int(v)?;
                if n <= 0 {
                    return Err(EINVAL.into());
                }
                if name == SO_SNDBUF {
                    k.o.sndbuf = n;
                } else {
                    k.o.rcvbuf = n;
                }
            }
            (SOL_SOCKET, SO_RCVLOWAT) => k.o.rcvlowat = int(v)?.max(1),
            (SOL_SOCKET, SO_RCVTIMEO) => k.o.rcvtimeo_us = tv(v)?,
            (SOL_SOCKET, SO_SNDTIMEO) => k.o.sndtimeo_us = tv(v)?,
            (SOL_SOCKET, SO_LINGER) | (SOL_SOCKET, SO_LINGER_SEC) => {
                if v.len() < LINGER_LEN {
                    return Err(EINVAL.into());
                }
                let on = int(&v[0..4])?;
                let secs = int(&v[4..8])?;
                k.o.linger = if on != 0 { Some(secs) } else { None };
            }
            (IPPROTO_TCP, TCP_NODELAY) if k.is_tcp() => k.o.nodelay = int(v)? != 0,
            (IPPROTO_TCP, TCP_KEEPALIVE) if k.is_tcp() => {
                int(v)?;
            }
            (IPPROTO_IPV6, IPV6_V6ONLY) if k.dom == AF_INET6 => k.o.v6only = int(v)? != 0,
            (SOL_SOCKET, _) | (IPPROTO_TCP, _) | (IPPROTO_IPV6, _) | (IPPROTO_IP, _) => {
                return Err(ENOPROTOOPT.into())
            }
            _ => return Err(ENOPROTOOPT.into()),
        }
        Ok(())
    }

    /// `getsockopt`: writes the value into `out`, returns its length.
    pub fn getsockopt(&mut self, s: SockId, level: i32, name: i32, out: &mut [u8; 16]) -> R<usize> {
        if self.get(s)?.external || self.get(s)?.listening {
            self.tick()?;
        }
        *out = [0; 16];
        let b = |x: bool| i32::from(x);
        if level == SOL_SOCKET && name == SO_NREAD {
            let n = self.nread(s)?;
            out[..4].copy_from_slice(&(n as i32).to_le_bytes());
            return Ok(4);
        }
        let k = self.get_mut(s)?;
        let v: i32 = match (level, name) {
            (SOL_SOCKET, SO_TYPE) => k.ty,
            (SOL_SOCKET, SO_ERROR) => k.take_error(),
            (SOL_SOCKET, SO_NOSIGPIPE) => b(k.o.nosigpipe),
            (SOL_SOCKET, SO_REUSEADDR) => b(k.o.reuseaddr) * SO_REUSEADDR,
            (SOL_SOCKET, SO_REUSEPORT) => b(k.o.reuseport) * SO_REUSEPORT,
            (SOL_SOCKET, SO_KEEPALIVE) => b(k.o.keepalive) * SO_KEEPALIVE,
            (SOL_SOCKET, SO_BROADCAST) => b(k.o.broadcast) * SO_BROADCAST,
            (SOL_SOCKET, SO_DONTROUTE) => b(k.o.dontroute) * SO_DONTROUTE,
            (SOL_SOCKET, SO_OOBINLINE) => b(k.o.oobinline) * SO_OOBINLINE,
            (SOL_SOCKET, SO_ACCEPTCONN) => b(k.listening) * SO_ACCEPTCONN,
            (SOL_SOCKET, SO_SNDBUF) => k.o.sndbuf,
            (SOL_SOCKET, SO_RCVBUF) => k.o.rcvbuf,
            (SOL_SOCKET, SO_RCVLOWAT) => k.o.rcvlowat,
            (SOL_SOCKET, SO_SNDLOWAT) => 2048,
            (SOL_SOCKET, SO_NWRITE) => 0,
            (SOL_SOCKET, SO_RCVTIMEO) | (SOL_SOCKET, SO_SNDTIMEO) => {
                let us = if name == SO_RCVTIMEO {
                    k.o.rcvtimeo_us
                } else {
                    k.o.sndtimeo_us
                };
                out[0..8].copy_from_slice(&((us / 1_000_000) as i64).to_le_bytes());
                out[8..12].copy_from_slice(&((us % 1_000_000) as i32).to_le_bytes());
                return Ok(TIMEVAL_LEN);
            }
            (SOL_SOCKET, SO_LINGER) | (SOL_SOCKET, SO_LINGER_SEC) => {
                let (on, secs) = match k.o.linger {
                    Some(t) => (1, t),
                    None => (0, 0),
                };
                out[0..4].copy_from_slice(&i32::to_le_bytes(on));
                out[4..8].copy_from_slice(&secs.to_le_bytes());
                return Ok(LINGER_LEN);
            }
            (IPPROTO_TCP, TCP_NODELAY) if k.is_tcp() => b(k.o.nodelay) * TCP_NODELAY,
            (IPPROTO_IPV6, IPV6_V6ONLY) if k.dom == AF_INET6 => b(k.o.v6only),
            _ => return Err(ENOPROTOOPT.into()),
        };
        out[..4].copy_from_slice(&v.to_le_bytes());
        Ok(4)
    }
}

const ENOSPC: i32 = 28;
const EDOM: i32 = 33;
