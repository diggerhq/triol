//! en0 stream boundary. The transport owns control blocks, including
//! detached connections that still need retransmission or TIME_WAIT.
use crate::stack::{SockId, R};
use tirol_network::{wire::MAX_FRAME, Ipv4, NetError, Nic, Policy, SockAddr};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tuple {
    pub local: SockAddr,
    pub remote: SockAddr,
}
pub enum Status {
    Pending,
    Open { writable: bool },
    Closed(Option<i32>),
}
pub trait StreamProtocol {
    fn open(&mut self, id: SockId, policy: Policy, path: Tuple, passive: bool) -> R<()>;
    fn lookup(&self, path: Tuple) -> Option<SockId>;
    /// False only if a tentative passive open rejected its first SYN
    /// and discarded the control block.
    fn input(&mut self, id: SockId, mac: [u8; 6], frame: &[u8], now_ms: u64) -> bool;
    fn tick(&mut self, nic: &mut dyn Nic, now_ms: u64) -> Result<(), NetError>;
    fn status(&self, id: SockId) -> Status;
    fn read(&mut self, id: SockId, out: &mut [u8]) -> R<usize>;
    fn write(&mut self, id: SockId, data: &[u8]) -> R<usize>;
    fn shutdown(&mut self, id: SockId);
    fn close(&mut self, id: SockId, abort: bool);
    fn idle(&self) -> bool;
}

// F10 polls internally even during UDP sends (ARP). Queue TCP separately
// so ARP replies and UDP can still pass. Excess TCP relies on retransmission.
const DEPTH: usize = 8;
pub struct Link<N> {
    pub inner: N,
    pub(crate) enabled: bool,
    queue: [([u8; MAX_FRAME], usize); DEPTH],
    pub(crate) count: usize,
}
impl<N> Link<N> {
    pub(crate) fn new(inner: N) -> Self {
        Self {
            inner,
            enabled: false,
            queue: [([0; MAX_FRAME], 0); DEPTH],
            count: 0,
        }
    }
    pub(crate) fn take(&mut self, i: usize) -> ([u8; MAX_FRAME], usize) {
        self.queue[i]
    }
}
impl<N: Nic> Nic for Link<N> {
    fn mac(&self) -> [u8; 6] {
        self.inner.mac()
    }
    fn transmit(&mut self, b: &[u8]) -> Result<(), NetError> {
        self.inner.transmit(b)
    }
    fn receive(&mut self, b: &mut [u8]) -> Result<Option<usize>, NetError> {
        for _ in 0..32 {
            let Some(n) = self.inner.receive(b)? else {
                return Ok(None);
            };
            if !self.enabled || n < 54 || b[12..15] != [8, 0, 0x45] || b[23] != 6 {
                return Ok(Some(n));
            }
            if let Some((frame, len)) = self.queue.get_mut(self.count) {
                frame[..n].copy_from_slice(&b[..n]);
                *len = n;
                self.count += 1;
            }
            if self.count == DEPTH {
                return Ok(None);
            }
        }
        Ok(None)
    }
}
impl Tuple {
    // K06-1 validates lengths, checksums, MACs and fragmentation before
    // changing state. This lookup only selects a candidate control block.
    pub(crate) fn incoming(f: &[u8]) -> Self {
        let addr = |ip: usize, p: usize| {
            SockAddr::new(
                Ipv4(f[ip..ip + 4].try_into().unwrap()),
                u16::from_be_bytes([f[p], f[p + 1]]),
            )
        };
        Self {
            local: addr(30, 36),
            remote: addr(26, 34),
        }
    }
}
