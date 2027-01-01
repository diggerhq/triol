//! One bounded TCP control block. The caller owns routing, demux and the clock.
#![no_std]
#![forbid(unsafe_code)]
mod rto;
mod wire;
use rto::Timer;
use tirol_net::abi::{errno::*, MSG_NOSIGNAL, SIGPIPE};
pub use tirol_net::sys::Ret;
use tirol_network::{policy::Route, wire::MAX_FRAME, NetError, Nic, Policy};
pub use wire::Path;
use wire::*;
use State::*;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum State {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    Closing,
    CloseWait,
    LastAck,
    TimeWait,
}

/// Nonblocking adapter for one tuple. Pass monotonic milliseconds to both
/// input and flush. Keep flushing during idle periods for timeout processing.
pub trait SocketProtocol {
    fn connect(&mut self) -> Ret;
    fn write(&mut self, data: &[u8], flags: i32) -> Ret;
    fn read(&mut self, out: &mut [u8]) -> Ret;
    fn close(&mut self) -> Ret;
    fn input(&mut self, mac: [u8; 6], frame: &[u8], now: u64);
    fn flush(&mut self, nic: &mut impl Nic, now: u64) -> Result<(), NetError>;
}
const TWO_MSL: u64 = 240_000;
const CAP: usize = 4096;
pub struct Tcp {
    path: Path,
    state: State,
    error: Option<i32>,
    pub nosigpipe: bool,
    // [una, next) covers queued data or one SYN/FIN. Until the first
    // successful transmit, the peer can acknowledge at most una.
    una: u32,
    next: u32,
    rcv: u32,
    peer_win: usize,
    mss: usize,
    rx: [u8; CAP],
    used: usize,
    tx: [u8; MSS],
    len: usize,
    control: u8,
    ack_pending: bool,
    reset: Option<(u32, u32, u8)>,
    timer: Timer,
    deadline: u64,
    probe: Option<u64>,
}
impl Tcp {
    /// The caller supplies a fresh initial sequence number and resolved neighbor.
    pub fn new(policy: Policy, path: Path, iss: u32) -> Result<Self, NetError> {
        if policy.route(path.remote.ip)? != Route::Segment
            || policy.segment().map(|s| s.local) != Some(path.local.ip)
            || path.local.port == 0
            || path.remote.port == 0
        {
            return Err(NetError::Invalid);
        }
        Ok(Self {
            path,
            state: Closed,
            error: None,
            nosigpipe: false,
            una: iss,
            next: iss,
            rcv: 0,
            peer_win: 0,
            mss: 536,
            rx: [0; CAP],
            used: 0,
            tx: [0; MSS],
            len: 0,
            control: 0,
            ack_pending: false,
            reset: None,
            timer: Timer::new(),
            deadline: 0,
            probe: None,
        })
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn error(&self) -> Option<i32> {
        self.error
    }
    pub fn listen(&mut self) -> Result<(), i32> {
        if self.state != Closed || self.error.is_some() {
            return Err(EINVAL);
        }
        self.state = Listen;
        Ok(())
    }
    fn queue(&mut self, control: u8, data: &[u8]) {
        self.tx[..data.len()].copy_from_slice(data);
        self.len = data.len();
        self.control = control;
        self.next = self
            .una
            .wrapping_add((self.len + usize::from(control != 0)) as u32);
    }
    fn stop(&mut self, error: Option<i32>) {
        self.state = Closed;
        self.error = error;
        self.timer = Timer::new();
        self.una = self.next;
        self.control = 0;
        self.len = 0;
        self.ack_pending = false;
        self.probe = None;
    }
    pub fn abort(&mut self) {
        self.reset = Some((self.next, self.rcv, RST | ACK));
        self.stop(Some(ECONNRESET));
    }
    fn time_wait(&mut self, now: u64) {
        self.state = TimeWait;
        self.deadline = now.saturating_add(TWO_MSL)
    }
    fn consume_ack(&mut self, s: &Seg, now: u64) -> bool {
        // Modular distances are unambiguous because at most one MSS is in flight.
        let n = s.ack.wrapping_sub(self.una);
        if (n as i32) < 0 {
            // Old ACKs do not update the window, but can accompany new data.
            return true;
        }
        if n > self.next.wrapping_sub(self.una) || (n != 0 && self.timer.sent.is_none()) {
            return false;
        }
        self.peer_win = s.win as usize;
        if self.peer_win > 0 {
            self.probe = None
        }
        if n == 0 {
            return true;
        }
        self.una = s.ack;
        if self.una != self.next {
            self.tx.copy_within(n as usize..self.len, 0);
            self.len -= n as usize;
            self.timer.sent = Some(now);
            self.timer.retries = 1; // ambiguous RTT for the remaining suffix
            return true;
        }
        self.timer.ack(now, self.control == SYN);
        self.control = 0;
        self.len = 0;
        match self.state {
            SynReceived | SynSent => self.state = Established,
            FinWait1 => {
                self.state = FinWait2;
                self.deadline = now.saturating_add(TWO_MSL)
            }
            Closing => self.time_wait(now),
            LastAck => self.stop(None),
            _ => {}
        }
        true
    }
    fn reject(&mut self, s: &Seg) {
        if s.flags & RST == 0 {
            self.reset = Some(if s.flags & ACK != 0 {
                (s.ack, 0, RST)
            } else {
                let n = s.data.len() as u32
                    + u32::from(s.flags & SYN != 0)
                    + u32::from(s.flags & FIN != 0);
                (0, s.seq.wrapping_add(n), RST | ACK)
            })
        }
    }
    fn segment(&mut self, s: Seg, now: u64) {
        let syn = s.flags & SYN != 0;
        let ack = s.flags & ACK != 0;
        let fin = s.flags & FIN != 0;
        if self.state == Closed {
            self.reject(&s);
            return;
        }
        if self.state == Listen {
            if ack {
                self.reject(&s);
                return;
            }
            if !syn || s.flags & RST != 0 {
                return;
            }
        }
        if self.state == SynSent {
            if ack && (s.ack != self.next || self.timer.sent.is_none()) {
                self.reject(&s);
                return;
            }
            if s.flags & RST != 0 {
                if ack {
                    self.stop(Some(ECONNREFUSED))
                }
                return;
            }
            if !syn {
                return;
            }
        }
        if matches!(self.state, Listen | SynSent) {
            if fin {
                return;
            }
            self.rcv = s.seq.wrapping_add(1);
            self.mss = MSS.min(s.mss.unwrap_or(536) as usize);
            self.peer_win = s.win as usize;
            if ack {
                self.consume_ack(&s, now);
                self.ack_pending = true
            } else {
                self.state = SynReceived;
                self.queue(SYN, &[]);
                self.timer.sent = None;
            }
            return;
        }
        if self.state == TimeWait {
            if fin && s.seq.wrapping_add(s.data.len() as u32 + 1) == self.rcv {
                self.time_wait(now);
                self.ack_pending = true
            }
            return;
        }
        // Crossed SYNs: the SYN consumes the same sequence number as
        // the earlier bare SYN. Only an ACK of our transmitted SYN counts.
        if self.state == SynReceived
            && syn
            && ack
            && !fin
            && s.flags & RST == 0
            && s.seq.wrapping_add(1) == self.rcv
            && s.ack == self.next
            && self.consume_ack(&s, now)
        {
            self.ack_pending = true;
            return;
        }
        // No reassembly queue. ACK gaps and stale retransmissions at RCV.NXT.
        if s.seq != self.rcv || s.data.len() + usize::from(fin) > CAP - self.used {
            if s.flags & RST == 0 {
                self.ack_pending = true
            }
            return;
        }
        if s.flags & RST != 0 {
            self.stop(Some(ECONNRESET));
            return;
        }
        if syn {
            self.ack_pending = true;
            return;
        }
        if !ack {
            return;
        }
        if self.state == SynReceived && s.ack != self.next {
            self.reject(&s);
            return;
        }
        if !self.consume_ack(&s, now) {
            self.ack_pending = true;
            return;
        }
        if !matches!(self.state, Established | FinWait1 | FinWait2) {
            return;
        }
        if !s.data.is_empty() {
            self.rx[self.used..self.used + s.data.len()].copy_from_slice(s.data);
            self.used += s.data.len();
            self.rcv = self.rcv.wrapping_add(s.data.len() as u32);
            self.ack_pending = true;
        }
        if fin {
            self.rcv = self.rcv.wrapping_add(1);
            self.ack_pending = true;
            match self.state {
                Established => self.state = CloseWait,
                FinWait1 => self.state = Closing,
                FinWait2 => self.time_wait(now),
                _ => {}
            }
        }
    }
}
impl SocketProtocol for Tcp {
    fn connect(&mut self) -> Ret {
        if let Some(e) = self.error {
            return Ret::Err(e);
        }
        match self.state {
            Closed => {
                self.state = SynSent;
                self.queue(SYN, &[]);
                Ret::Err(EINPROGRESS)
            }
            Established => Ret::Ok(0),
            _ => Ret::Err(EALREADY),
        }
    }
    fn write(&mut self, data: &[u8], flags: i32) -> Ret {
        if !matches!(self.state, Established | CloseWait) {
            if self.error == Some(ECONNRESET)
                || matches!(
                    self.state,
                    FinWait1 | FinWait2 | LastAck | Closing | TimeWait
                )
            {
                return if self.nosigpipe || flags & MSG_NOSIGNAL != 0 {
                    Ret::Err(EPIPE)
                } else {
                    Ret::Signal {
                        errno: EPIPE,
                        signal: SIGPIPE,
                    }
                };
            }
            return Ret::Err(self.error.unwrap_or(ENOTCONN));
        }
        if data.is_empty() {
            return Ret::Ok(0);
        }
        if self.next != self.una || self.peer_win == 0 {
            return Ret::Err(EAGAIN);
        }
        let n = data.len().min(self.mss).min(self.peer_win);
        self.queue(0, &data[..n]);
        Ret::Ok(n as u64)
    }
    fn read(&mut self, out: &mut [u8]) -> Ret {
        if self.used == 0 {
            if let Some(e) = self.error {
                return Ret::Err(e);
            }
            if !matches!(
                self.state,
                Closed | CloseWait | LastAck | Closing | TimeWait
            ) && !out.is_empty()
            {
                return Ret::Err(EAGAIN);
            }
        }
        let n = out.len().min(self.used);
        out[..n].copy_from_slice(&self.rx[..n]);
        if n > 0 {
            if self.used == CAP {
                self.ack_pending = true
            }
            self.rx.copy_within(n..self.used, 0);
            self.used -= n
        }
        Ret::Ok(n as u64)
    }
    fn close(&mut self) -> Ret {
        if self.una != self.next {
            return Ret::Err(EAGAIN);
        }
        self.state = match self.state {
            Established => FinWait1,
            CloseWait => LastAck,
            _ => return Ret::Err(ENOTCONN),
        };
        self.queue(FIN, &[]);
        Ret::Ok(0)
    }
    fn input(&mut self, mac: [u8; 6], frame: &[u8], now: u64) {
        if let Some(s) = self.path.decode(mac, frame) {
            self.segment(s, now)
        }
    }
    fn flush(&mut self, nic: &mut impl Nic, now: u64) -> Result<(), NetError> {
        if now >= self.deadline {
            match self.state {
                TimeWait => self.stop(None),
                FinWait2 => self.stop(Some(ETIMEDOUT)),
                _ => {}
            }
        }
        let due = self.timer.expired(now);
        if due && self.timer.retries >= 10 {
            self.stop(Some(ETIMEDOUT));
            return Ok(());
        }
        let send = self.next != self.una && (self.timer.sent.is_none() || due);
        let probe = self.peer_win == 0
            && matches!(self.state, Established | CloseWait)
            && self.next == self.una
            && now >= *self.probe.get_or_insert(now.saturating_add(1000));
        let mut s = Seg {
            seq: if self.timer.sent.is_none() {
                self.una
            } else {
                self.next
            },
            ack: self.rcv,
            flags: ACK,
            win: (CAP - self.used) as u16,
            ..Seg::default()
        };
        if let Some((seq, ack, flags)) = self.reset {
            s.seq = seq;
            s.ack = ack;
            s.flags = flags;
        } else if send {
            s.seq = self.una;
            s.flags = if self.state == SynSent {
                SYN
            } else {
                ACK | self.control
            };
            s.data = &self.tx[..self.len];
        } else if probe {
            s.seq = self.next.wrapping_sub(1);
        } else if !self.ack_pending {
            return Ok(());
        }
        let mut buf = [0; MAX_FRAME];
        let n = self.path.encode(nic.mac(), s, &mut buf);
        nic.transmit(&buf[..n])?;
        if self.reset.take().is_some() {
            return Ok(());
        }
        if send {
            if due {
                self.timer.backoff()
            }
            self.timer.sent = Some(now)
        }
        if probe {
            self.probe = Some(now.saturating_add(1000))
        }
        self.ack_pending = false;
        Ok(())
    }
}
