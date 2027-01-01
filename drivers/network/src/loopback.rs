//! Loopback stream sockets on 127.0.0.0/8.
//!
//! Bounds: [`MAX_SOCKETS`] sockets (listeners, connected and not-yet-accepted sockets all
//! count), [`BUF`] bytes buffered per receiving side, [`MAX_BACKLOG`] pending connections per
//! listener. Handles carry a generation, so a closed handle never reaches a reused slot.
//!
//! Calls never block. A call that cannot finish returns [`NetError::WouldBlock`] or, once the
//! socket's timeout has passed since `Wait::start`, [`NetError::TimedOut`]. On `WouldBlock`
//! the calling thread sleeps with F03's ulock wait on [`Loopback::wait_key`], comparing
//! [`Loopback::wait_seq`]; every operation reports the keys it may have unblocked through
//! [`Loopback::take_wake`], which the caller passes to F03's ulock wake. The `f03` tests run
//! this against F03's `Scheduler`.
//!
//! Semantics, modelled on BSD stream sockets:
//! - connect with no listener: `ConnRefused`; listener backlog full: wait, then `TimedOut`.
//! - `shutdown(Write)` is a half-close: the peer drains its buffer, then reads 0 (EOF), and
//!   can still send back. Writing after it is `Pipe`.
//! - `shutdown(Read)` discards buffered and later incoming bytes; reads return 0.
//! - close with unread data resets the peer (`ConnReset`); a clean close gives the peer EOF,
//!   and the peer's later writes are `Pipe`. Closing a listener resets pending connections.
use crate::policy::Route;
use crate::{Ipv4, NetError, Policy, SockAddr};

pub const MAX_SOCKETS: usize = 16;
// The wake set is a u16 bitmask.
const _: () = assert!(MAX_SOCKETS <= 16);
pub const BUF: usize = 2048;
pub const MAX_BACKLOG: usize = 4;
pub const EPHEMERAL_FIRST: u16 = 49152;

/// A socket handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sid {
    idx: u16,
    gen: u16,
}

/// The time of a call: when the blocking call first started, and now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    pub start: u64,
    pub now: u64,
}

impl Wait {
    pub const fn at(t: u64) -> Self {
        Self { start: t, now: t }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shutdown {
    Read,
    Write,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum St {
    Free,
    Open,
    Listening,
    /// Created by connect, waiting in its listener's queue for accept.
    Pending,
    Connected,
}

#[derive(Clone, Copy)]
struct Ring {
    data: [u8; BUF],
    head: usize,
    len: usize,
}

impl Ring {
    const EMPTY: Ring = Ring {
        data: [0; BUF],
        head: 0,
        len: 0,
    };
    fn free(&self) -> usize {
        BUF - self.len
    }
    fn push(&mut self, src: &[u8]) -> usize {
        let n = src.len().min(self.free());
        for (i, &b) in src[..n].iter().enumerate() {
            self.data[(self.head + self.len + i) % BUF] = b;
        }
        self.len += n;
        n
    }
    fn pop(&mut self, dst: &mut [u8]) -> usize {
        let n = dst.len().min(self.len);
        for (i, d) in dst[..n].iter_mut().enumerate() {
            *d = self.data[(self.head + i) % BUF];
        }
        self.head = (self.head + n) % BUF;
        self.len -= n;
        n
    }
    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

#[derive(Clone, Copy)]
struct Sock {
    gen: u16,
    st: St,
    local: Option<SockAddr>,
    remote: SockAddr,
    /// Slot of the connected peer while it is open.
    peer: Option<usize>,
    rx: Ring,
    rd_shut: bool,
    wr_shut: bool,
    /// The peer will send no more (it shut down writing or closed cleanly).
    eof: bool,
    /// The peer is gone: writes fail with `Pipe`.
    peer_gone: bool,
    reset: bool,
    backlog: usize,
    queue: [Option<usize>; MAX_BACKLOG],
    nonblock: bool,
    rcv_timeout: Option<u64>,
    snd_timeout: Option<u64>,
    /// Bumped whenever a call that would block on this socket may now succeed; the value a
    /// sleeper compares before it blocks (see [`Loopback::wait_seq`]).
    seq: u32,
}

impl Sock {
    const FREE: Sock = Sock {
        gen: 0,
        st: St::Free,
        local: None,
        remote: SockAddr::new(Ipv4::UNSPECIFIED, 0),
        peer: None,
        rx: Ring::EMPTY,
        rd_shut: false,
        wr_shut: false,
        eof: false,
        peer_gone: false,
        reset: false,
        backlog: 0,
        queue: [None; MAX_BACKLOG],
        nonblock: false,
        rcv_timeout: None,
        snd_timeout: None,
        seq: 0,
    };
    fn fresh(gen: u16) -> Sock {
        Sock {
            gen,
            st: St::Open,
            ..Sock::FREE
        }
    }
}

pub struct Loopback {
    policy: Policy,
    socks: [Sock; MAX_SOCKETS],
    next_port: u16,
    /// Sockets whose waiters must retry: bit `i` is slot `i`. Drained by [`Loopback::take_wake`].
    wake: u16,
}

impl Loopback {
    pub const fn new(policy: Policy) -> Self {
        Self {
            policy,
            socks: [Sock::FREE; MAX_SOCKETS],
            next_port: EPHEMERAL_FIRST,
            wake: 0,
        }
    }

    /// Live sockets, including pending ones not yet accepted. Zero after everything closed.
    pub fn live(&self) -> usize {
        self.socks.iter().filter(|s| s.st != St::Free).count()
    }

    /// A stable key to sleep on while a call on `s` would block: F03's
    /// `Scheduler::ulock_wait(key, ..)`. It stays valid after `s` is closed, so a sleeper on a
    /// socket another thread closes is woken and sees `BadSocket`.
    pub fn wait_key(&self, s: Sid) -> u64 {
        0x4e45_5400_0000_0000 | (u64::from(s.idx) << 16) | u64::from(s.gen)
    }

    /// The value to compare before sleeping: read it before the call that returned
    /// `WouldBlock`, then `ulock_wait(wait_key(s), wait_seq(s) == before)`. A change in
    /// between means the state moved and the call must be retried instead of sleeping.
    pub fn wait_seq(&self, s: Sid) -> u32 {
        match self.socks.get(usize::from(s.idx)) {
            Some(k) if k.gen == s.gen => k.seq,
            _ => u32::MAX,
        }
    }

    /// Next key whose sleepers must be woken (`ulock_wake(key, true)`), or `None`. Call after
    /// every socket operation until it returns `None`. It may over-report (a woken caller
    /// retries and can block again) but never misses a change that unblocks a call.
    pub fn take_wake(&mut self) -> Option<u64> {
        if self.wake == 0 {
            return None;
        }
        let i = self.wake.trailing_zeros() as usize;
        self.wake &= !(1 << i);
        Some(self.wait_key(self.sid(i)))
    }

    fn touch(&mut self, i: usize) {
        self.socks[i].seq = self.socks[i].seq.wrapping_add(1);
        self.wake |= 1 << i;
    }

    fn alloc(&mut self) -> Result<usize, NetError> {
        let i = self
            .socks
            .iter()
            .position(|s| s.st == St::Free)
            .ok_or(NetError::TooMany)?;
        let gen = self.socks[i].gen.wrapping_add(1);
        self.socks[i] = Sock::fresh(gen);
        Ok(i)
    }

    fn sid(&self, i: usize) -> Sid {
        Sid {
            idx: i as u16,
            gen: self.socks[i].gen,
        }
    }

    fn get(&self, s: Sid) -> Result<usize, NetError> {
        let i = usize::from(s.idx);
        match self.socks.get(i) {
            Some(k) if k.gen == s.gen && !matches!(k.st, St::Free | St::Pending) => Ok(i),
            _ => Err(NetError::BadSocket),
        }
    }

    fn blocked(&self, i: usize, timeout: Option<u64>, w: Wait) -> NetError {
        if self.socks[i].nonblock {
            return NetError::WouldBlock;
        }
        match timeout {
            Some(t) if w.now.saturating_sub(w.start) >= t => NetError::TimedOut,
            _ => NetError::WouldBlock,
        }
    }

    /// `socket(AF_INET, SOCK_STREAM)`.
    pub fn socket(&mut self) -> Result<Sid, NetError> {
        self.policy.check_enabled()?;
        let i = self.alloc()?;
        Ok(self.sid(i))
    }

    pub fn set_nonblocking(&mut self, s: Sid, on: bool) -> Result<(), NetError> {
        let i = self.get(s)?;
        self.socks[i].nonblock = on;
        self.touch(i);
        Ok(())
    }

    /// `SO_RCVTIMEO` (recv, accept) and `SO_SNDTIMEO` (send, connect), in ticks.
    pub fn set_timeouts(
        &mut self,
        s: Sid,
        rcv: Option<u64>,
        snd: Option<u64>,
    ) -> Result<(), NetError> {
        let i = self.get(s)?;
        self.socks[i].rcv_timeout = rcv;
        self.socks[i].snd_timeout = snd;
        self.touch(i);
        Ok(())
    }

    fn port_taken(&self, ip: Ipv4, port: u16) -> bool {
        self.socks.iter().any(|k| {
            k.st != St::Free
                && k.st != St::Pending
                && k.local.is_some_and(|l| {
                    l.port == port && (l.ip == ip || l.ip.is_unspecified() || ip.is_unspecified())
                })
        })
    }

    fn ephemeral(&mut self, ip: Ipv4) -> Result<u16, NetError> {
        for _ in 0..(u16::MAX - EPHEMERAL_FIRST) {
            let p = self.next_port;
            self.next_port = if p == u16::MAX {
                EPHEMERAL_FIRST
            } else {
                p + 1
            };
            if !self.port_taken(ip, p) {
                return Ok(p);
            }
        }
        Err(NetError::AddrInUse)
    }

    pub fn bind(&mut self, s: Sid, addr: SockAddr) -> Result<(), NetError> {
        let i = self.get(s)?;
        if self.socks[i].st != St::Open || self.socks[i].local.is_some() {
            return Err(NetError::Invalid);
        }
        if !addr.ip.is_loopback() && !addr.ip.is_unspecified() {
            return Err(NetError::AddrNotAvail);
        }
        let port = if addr.port == 0 {
            self.ephemeral(addr.ip)?
        } else if self.port_taken(addr.ip, addr.port) {
            return Err(NetError::AddrInUse);
        } else {
            addr.port
        };
        self.socks[i].local = Some(SockAddr::new(addr.ip, port));
        Ok(())
    }

    pub fn local_addr(&self, s: Sid) -> Result<SockAddr, NetError> {
        let i = self.get(s)?;
        self.socks[i].local.ok_or(NetError::Invalid)
    }

    pub fn listen(&mut self, s: Sid, backlog: usize) -> Result<(), NetError> {
        let i = self.get(s)?;
        match self.socks[i].st {
            St::Open => {}
            St::Listening => {
                self.socks[i].backlog = backlog.clamp(1, MAX_BACKLOG);
                return Ok(());
            }
            _ => return Err(NetError::Invalid),
        }
        if self.socks[i].local.is_none() {
            self.bind(s, SockAddr::new(Ipv4::UNSPECIFIED, 0))?;
        }
        let k = &mut self.socks[i];
        k.st = St::Listening;
        k.backlog = backlog.clamp(1, MAX_BACKLOG);
        Ok(())
    }

    fn listener_for(&self, dst: SockAddr) -> Option<usize> {
        let exact = self
            .socks
            .iter()
            .position(|k| k.st == St::Listening && k.local == Some(dst));
        exact.or_else(|| {
            self.socks.iter().position(|k| {
                k.st == St::Listening
                    && k.local
                        .is_some_and(|l| l.port == dst.port && l.ip.is_unspecified())
            })
        })
    }

    pub fn connect(&mut self, s: Sid, dst: SockAddr, w: Wait) -> Result<(), NetError> {
        let i = self.get(s)?;
        match self.socks[i].st {
            St::Open => {}
            St::Connected => return Err(NetError::IsConn),
            _ => return Err(NetError::Invalid),
        }
        match self.policy.route(dst.ip)? {
            Route::Loopback => {}
            Route::Segment => return Err(NetError::Unsupported),
        }
        if dst.port == 0 {
            return Err(NetError::Invalid);
        }
        let l = self.listener_for(dst).ok_or(NetError::ConnRefused)?;
        let slot = self.socks[l].queue[..self.socks[l].backlog]
            .iter()
            .position(|q| q.is_none());
        let Some(slot) = slot else {
            return Err(self.blocked(i, self.socks[i].snd_timeout, w));
        };
        if self.socks[i].local.is_none() {
            let port = self.ephemeral(dst.ip)?;
            self.socks[i].local = Some(SockAddr::new(dst.ip, port));
        } else if let Some(l) = self.socks[i].local.as_mut() {
            if l.ip.is_unspecified() {
                l.ip = dst.ip;
            }
        }
        let a = self.alloc()?;
        let client_addr = self.socks[i].local.unwrap();
        self.socks[a].st = St::Pending;
        self.socks[a].local = Some(dst);
        self.socks[a].remote = client_addr;
        self.socks[a].peer = Some(i);
        self.socks[l].queue[slot] = Some(a);
        let c = &mut self.socks[i];
        c.st = St::Connected;
        c.remote = dst;
        c.peer = Some(a);
        self.touch(l);
        Ok(())
    }

    pub fn accept(&mut self, s: Sid, w: Wait) -> Result<(Sid, SockAddr), NetError> {
        let l = self.get(s)?;
        if self.socks[l].st != St::Listening {
            return Err(NetError::Invalid);
        }
        let Some(a) = self.socks[l].queue[0] else {
            return Err(self.blocked(l, self.socks[l].rcv_timeout, w));
        };
        let q = &mut self.socks[l].queue;
        q.copy_within(1.., 0);
        q[MAX_BACKLOG - 1] = None;
        self.socks[a].st = St::Connected;
        // A backlog slot is free: wake every unconnected socket (one may be waiting in connect).
        for j in 0..MAX_SOCKETS {
            if self.socks[j].st == St::Open {
                self.touch(j);
            }
        }
        Ok((self.sid(a), self.socks[a].remote))
    }

    pub fn send(&mut self, s: Sid, data: &[u8], w: Wait) -> Result<usize, NetError> {
        let i = self.get(s)?;
        let k = &self.socks[i];
        if k.st != St::Connected {
            return Err(NetError::NotConn);
        }
        if k.reset {
            return Err(NetError::ConnReset);
        }
        if k.wr_shut || k.peer_gone {
            return Err(NetError::Pipe);
        }
        let p = k.peer.ok_or(NetError::Pipe)?;
        if data.is_empty() {
            return Ok(0);
        }
        if self.socks[p].rd_shut {
            // The peer stopped reading: BSD drops the bytes and reports them sent.
            return Ok(data.len());
        }
        if self.socks[p].rx.free() == 0 {
            return Err(self.blocked(i, k.snd_timeout, w));
        }
        let n = self.socks[p].rx.push(data);
        self.touch(p);
        Ok(n)
    }

    /// Returns 0 at end of stream.
    pub fn recv(&mut self, s: Sid, buf: &mut [u8], w: Wait) -> Result<usize, NetError> {
        let i = self.get(s)?;
        let k = &mut self.socks[i];
        if k.st != St::Connected {
            return Err(NetError::NotConn);
        }
        if k.reset {
            return Err(NetError::ConnReset);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if k.rx.len > 0 {
            let n = k.rx.pop(buf);
            // Space freed: the peer may be waiting in send.
            if let Some(p) = k.peer {
                self.touch(p);
            }
            return Ok(n);
        }
        if k.rd_shut || k.eof {
            return Ok(0);
        }
        let t = k.rcv_timeout;
        Err(self.blocked(i, t, w))
    }

    pub fn shutdown(&mut self, s: Sid, how: Shutdown) -> Result<(), NetError> {
        let i = self.get(s)?;
        if self.socks[i].st != St::Connected {
            return Err(NetError::NotConn);
        }
        if matches!(how, Shutdown::Read | Shutdown::Both) {
            self.socks[i].rd_shut = true;
            self.socks[i].rx.clear();
            if let Some(p) = self.socks[i].peer {
                self.touch(p);
            }
        }
        if matches!(how, Shutdown::Write | Shutdown::Both) {
            self.socks[i].wr_shut = true;
            if let Some(p) = self.socks[i].peer {
                self.socks[p].eof = true;
                self.touch(p);
            }
        }
        Ok(())
    }

    pub fn close(&mut self, s: Sid) -> Result<(), NetError> {
        let i = self.get(s)?;
        self.release(i);
        Ok(())
    }

    fn release(&mut self, i: usize) {
        let k = self.socks[i];
        if k.st == St::Listening {
            for a in k.queue.into_iter().flatten() {
                if let Some(c) = self.socks[a].peer {
                    self.socks[c].reset = true;
                    self.touch(c);
                }
                self.release(a);
            }
        }
        if let Some(p) = k.peer {
            let abort = k.rx.len > 0;
            let peer = &mut self.socks[p];
            peer.peer = None;
            peer.peer_gone = true;
            if abort {
                peer.reset = true;
            } else {
                peer.eof = true;
            }
            self.touch(p);
        }
        self.socks[i] = Sock {
            gen: k.gen,
            seq: k.seq,
            ..Sock::FREE
        };
        // Sleepers on the closed socket itself retry and see `BadSocket`.
        self.touch(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LO: Ipv4 = Ipv4::LOOPBACK;
    const W: Wait = Wait::at(0);

    fn stack() -> Loopback {
        Loopback::new(Policy::loopback())
    }

    fn listener(n: &mut Loopback, port: u16) -> Sid {
        let l = n.socket().unwrap();
        n.bind(l, SockAddr::new(LO, port)).unwrap();
        n.listen(l, 2).unwrap();
        l
    }

    fn pair(n: &mut Loopback) -> (Sid, Sid, Sid) {
        let l = listener(n, 8080);
        let c = n.socket().unwrap();
        n.connect(c, SockAddr::new(LO, 8080), W).unwrap();
        let (a, from) = n.accept(l, W).unwrap();
        assert_eq!(from, n.local_addr(c).unwrap());
        (l, c, a)
    }

    #[test]
    fn disabled_by_default() {
        let mut n = Loopback::new(Policy::default());
        assert_eq!(n.socket(), Err(NetError::NetDown));
        assert_eq!(n.live(), 0);
    }

    #[test]
    fn request_response_then_clean_close() {
        let mut n = stack();
        let (l, c, a) = pair(&mut n);
        let req = b"GET /hello HTTP/1.0\r\n\r\n";
        assert_eq!(n.send(c, req, W), Ok(req.len()));
        let mut buf = [0; 64];
        let k = n.recv(a, &mut buf, W).unwrap();
        assert_eq!(&buf[..k], req);
        n.send(a, b"HTTP/1.0 200 OK\r\n\r\nhi", W).unwrap();
        n.close(a).unwrap();
        let k = n.recv(c, &mut buf, W).unwrap();
        assert!(buf[..k].starts_with(b"HTTP/1.0 200 OK"));
        assert_eq!(n.recv(c, &mut buf, W), Ok(0), "EOF after clean close");
        assert_eq!(n.send(c, b"x", W), Err(NetError::Pipe));
        n.close(c).unwrap();
        n.close(l).unwrap();
        assert_eq!(n.live(), 0);
    }

    #[test]
    fn refused_without_listener() {
        let mut n = stack();
        let c = n.socket().unwrap();
        assert_eq!(
            n.connect(c, SockAddr::new(LO, 9), W),
            Err(NetError::ConnRefused)
        );
        let l = listener(&mut n, 9);
        n.close(l).unwrap();
        assert_eq!(
            n.connect(c, SockAddr::new(LO, 9), W),
            Err(NetError::ConnRefused)
        );
    }

    #[test]
    fn bind_errors() {
        let mut n = stack();
        let _l = listener(&mut n, 80);
        let s = n.socket().unwrap();
        assert_eq!(n.bind(s, SockAddr::new(LO, 80)), Err(NetError::AddrInUse));
        assert_eq!(
            n.bind(s, SockAddr::new(Ipv4::UNSPECIFIED, 80)),
            Err(NetError::AddrInUse)
        );
        assert_eq!(
            n.bind(s, SockAddr::new(Ipv4::new(10, 0, 88, 2), 81)),
            Err(NetError::AddrNotAvail)
        );
        n.bind(s, SockAddr::new(LO, 0)).unwrap();
        assert!(n.local_addr(s).unwrap().port >= EPHEMERAL_FIRST);
        assert_eq!(n.bind(s, SockAddr::new(LO, 82)), Err(NetError::Invalid));
    }

    #[test]
    fn state_errors() {
        let mut n = stack();
        let s = n.socket().unwrap();
        let mut b = [0; 4];
        assert_eq!(n.send(s, b"x", W), Err(NetError::NotConn));
        assert_eq!(n.recv(s, &mut b, W), Err(NetError::NotConn));
        assert_eq!(n.shutdown(s, Shutdown::Write), Err(NetError::NotConn));
        assert_eq!(n.accept(s, W), Err(NetError::Invalid));
        let (_l, c, _a) = pair(&mut n);
        assert_eq!(
            n.connect(c, SockAddr::new(LO, 8080), W),
            Err(NetError::IsConn)
        );
        assert_eq!(n.listen(c, 1), Err(NetError::Invalid));
        n.close(s).unwrap();
        assert_eq!(n.close(s), Err(NetError::BadSocket), "stale handle");
        let reused = n.socket().unwrap();
        assert_eq!(n.send(s, b"x", W), Err(NetError::BadSocket));
        assert_ne!(reused, s);
    }

    #[test]
    fn half_close() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        n.send(c, b"request", W).unwrap();
        n.shutdown(c, Shutdown::Write).unwrap();
        assert_eq!(n.send(c, b"more", W), Err(NetError::Pipe));
        let mut buf = [0; 16];
        assert_eq!(n.recv(a, &mut buf, W), Ok(7), "buffered bytes first");
        assert_eq!(n.recv(a, &mut buf, W), Ok(0), "then EOF");
        // The other direction still works.
        assert_eq!(n.send(a, b"reply", W), Ok(5));
        assert_eq!(n.recv(c, &mut buf, W), Ok(5));
        assert_eq!(&buf[..5], b"reply");
        n.close(a).unwrap();
        assert_eq!(n.recv(c, &mut buf, W), Ok(0));
    }

    #[test]
    fn shutdown_read_discards() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        n.send(c, b"old", W).unwrap();
        n.shutdown(a, Shutdown::Read).unwrap();
        assert_eq!(n.send(c, b"new", W), Ok(3));
        let mut buf = [0; 8];
        assert_eq!(n.recv(a, &mut buf, W), Ok(0));
    }

    #[test]
    fn close_with_unread_data_resets_peer() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        n.send(c, b"unread", W).unwrap();
        n.close(a).unwrap();
        let mut buf = [0; 8];
        assert_eq!(n.recv(c, &mut buf, W), Err(NetError::ConnReset));
        assert_eq!(n.send(c, b"x", W), Err(NetError::ConnReset));
    }

    #[test]
    fn closing_listener_resets_pending() {
        let mut n = stack();
        let l = listener(&mut n, 7);
        let c = n.socket().unwrap();
        n.connect(c, SockAddr::new(LO, 7), W).unwrap();
        assert_eq!(n.live(), 3);
        n.close(l).unwrap();
        assert_eq!(n.live(), 1);
        let mut buf = [0; 8];
        assert_eq!(n.recv(c, &mut buf, W), Err(NetError::ConnReset));
    }

    #[test]
    fn recv_timeout() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        let mut buf = [0; 8];
        assert_eq!(
            n.recv(a, &mut buf, W),
            Err(NetError::WouldBlock),
            "no timeout set"
        );
        n.set_timeouts(a, Some(100), None).unwrap();
        let w = |now| Wait { start: 1000, now };
        assert_eq!(n.recv(a, &mut buf, w(1000)), Err(NetError::WouldBlock));
        assert_eq!(n.recv(a, &mut buf, w(1099)), Err(NetError::WouldBlock));
        assert_eq!(n.recv(a, &mut buf, w(1100)), Err(NetError::TimedOut));
        // Data that arrives before the deadline wins.
        n.send(c, b"x", W).unwrap();
        assert_eq!(n.recv(a, &mut buf, w(1099)), Ok(1));
        n.set_nonblocking(a, true).unwrap();
        assert_eq!(n.recv(a, &mut buf, w(5000)), Err(NetError::WouldBlock));
    }

    #[test]
    fn accept_timeout() {
        let mut n = stack();
        let l = listener(&mut n, 5);
        n.set_timeouts(l, Some(10), None).unwrap();
        assert_eq!(
            n.accept(l, Wait { start: 0, now: 9 }),
            Err(NetError::WouldBlock)
        );
        assert_eq!(
            n.accept(l, Wait { start: 0, now: 10 }),
            Err(NetError::TimedOut)
        );
    }

    #[test]
    fn connect_timeout_when_backlog_full() {
        let mut n = stack();
        let _l = listener(&mut n, 5); // backlog 2
        for _ in 0..2 {
            let c = n.socket().unwrap();
            n.connect(c, SockAddr::new(LO, 5), W).unwrap();
        }
        let c = n.socket().unwrap();
        n.set_timeouts(c, None, Some(50)).unwrap();
        let dst = SockAddr::new(LO, 5);
        assert_eq!(
            n.connect(c, dst, Wait { start: 0, now: 49 }),
            Err(NetError::WouldBlock)
        );
        assert_eq!(
            n.connect(c, dst, Wait { start: 0, now: 50 }),
            Err(NetError::TimedOut)
        );
    }

    #[test]
    fn send_blocks_then_times_out_when_peer_full() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        let big = [7u8; BUF + 100];
        assert_eq!(n.send(c, &big, W), Ok(BUF), "partial write");
        n.set_timeouts(c, None, Some(5)).unwrap();
        assert_eq!(
            n.send(c, b"x", Wait { start: 0, now: 5 }),
            Err(NetError::TimedOut)
        );
        let mut buf = [0; 100];
        assert_eq!(n.recv(a, &mut buf, W), Ok(100));
        assert_eq!(n.send(c, &big, W), Ok(100));
    }

    #[test]
    fn non_loopback_destinations() {
        let mut n = stack();
        let c = n.socket().unwrap();
        let ext = SockAddr::new(Ipv4::new(93, 184, 216, 34), 80);
        assert_eq!(n.connect(c, ext, W), Err(NetError::Denied));
        assert_eq!(NetError::Denied.darwin_errno(), Some(51));
        assert_eq!(
            n.connect(c, SockAddr::new(Ipv4::UNSPECIFIED, 80), W),
            Err(NetError::Invalid)
        );
        let seg = crate::policy::Segment::new(Ipv4::new(10, 0, 88, 2), 24)
            .unwrap()
            .allow(Ipv4::new(10, 0, 88, 1))
            .unwrap();
        let mut n = Loopback::new(Policy::with_segment(seg));
        let c = n.socket().unwrap();
        let fx = SockAddr::new(Ipv4::new(10, 0, 88, 1), 80);
        assert_eq!(
            n.connect(c, fx, W),
            Err(NetError::Unsupported),
            "TCP on the NIC is K06"
        );
    }

    #[test]
    fn socket_table_is_bounded() {
        let mut n = stack();
        let all: Vec<_> = (0..MAX_SOCKETS).map(|_| n.socket().unwrap()).collect();
        assert_eq!(n.socket(), Err(NetError::TooMany));
        for s in all {
            n.close(s).unwrap();
        }
        assert_eq!(n.live(), 0);
    }

    #[test]
    fn ring_wraps() {
        let mut n = stack();
        let (_l, c, a) = pair(&mut n);
        let mut buf = [0u8; BUF];
        for round in 0..5u8 {
            let chunk = [round; BUF - 300];
            assert_eq!(n.send(c, &chunk, W), Ok(chunk.len()));
            assert_eq!(n.recv(a, &mut buf, W), Ok(chunk.len()));
            assert!(buf[..chunk.len()].iter().all(|&b| b == round));
        }
    }
}
