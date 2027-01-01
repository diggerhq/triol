//! K06-1 transport provider for K06. No allocation and no independent clock.
#![no_std]
#![forbid(unsafe_code)]
use tirol_net::{
    abi::errno::*,
    protocol::{Status, StreamProtocol, Tuple},
    stack::{SockId, E, R},
};
use tirol_network::{Ipv4, NetError, Nic, Policy};
use tirol_tcp::{Path, Ret, SocketProtocol, State::*, Tcp};

struct Flow {
    id: SockId,
    path: Tuple,
    tcp: Tcp,
    detached: bool,
    fin: bool,
    // The pinned transport exposes no send-space query. A single bounded
    // staging buffer makes writable mean that write can accept at least a byte.
    data: [u8; 1460],
    used: usize,
}
pub struct Adapter<const N: usize> {
    flows: [Option<Flow>; N],
    neighbor: Ipv4,
    mac: [u8; 6],
    iss: u32,
}
fn result(r: Ret) -> R<usize> {
    match r {
        Ret::Ok(n) => Ok(n as usize),
        Ret::Err(EAGAIN) => Err(E::Again),
        Ret::Err(e) | Ret::Signal { errno: e, .. } => Err(e.into()),
        _ => Err(EINVAL.into()),
    }
}
impl<const N: usize> Adapter<N> {
    /// One pre-resolved neighbor per isolated segment.
    pub const fn new(neighbor: Ipv4, mac: [u8; 6], iss: u32) -> Self {
        Self {
            flows: [const { None }; N],
            neighbor,
            mac,
            iss,
        }
    }
    fn flow(&mut self, id: SockId) -> &mut Flow {
        self.flows
            .iter_mut()
            .flatten()
            .find(|f| f.id == id)
            .expect("registered connection")
    }
}
impl<const N: usize> StreamProtocol for Adapter<N> {
    fn open(&mut self, id: SockId, policy: Policy, path: Tuple, passive: bool) -> R<()> {
        if path.remote.ip != self.neighbor {
            return Err(EHOSTUNREACH.into());
        }
        if self.flows.iter().flatten().any(|f| f.path == path) {
            return Err(EADDRINUSE.into());
        }
        let slot = self
            .flows
            .iter_mut()
            .find(|x| x.is_none())
            .ok_or(E::Errno(ENOBUFS))?;
        self.iss = self.iss.wrapping_add(65537);
        let mut tcp = Tcp::new(
            policy,
            Path {
                local: path.local,
                remote: path.remote,
                peer_mac: self.mac,
            },
            self.iss,
        )
        .map_err(|_| E::Errno(EADDRNOTAVAIL))?;
        if passive {
            tcp.listen()?
        } else if tcp.connect() != Ret::Err(EINPROGRESS) {
            return Err(EINVAL.into());
        }
        *slot = Some(Flow {
            id,
            path,
            tcp,
            detached: false,
            fin: false,
            data: [0; 1460],
            used: 0,
        });
        Ok(())
    }
    fn lookup(&self, path: Tuple) -> Option<SockId> {
        self.flows
            .iter()
            .flatten()
            .find(|f| f.path == path)
            .map(|f| f.id)
    }
    fn input(&mut self, id: SockId, mac: [u8; 6], frame: &[u8], now: u64) -> bool {
        let f = self.flow(id);
        f.tcp.input(mac, frame, now);
        if f.tcp.state() == Listen {
            // The SYN failed K06-1 validation. It must not occupy backlog.
            let slot = self
                .flows
                .iter_mut()
                .find(|s| s.as_ref().is_some_and(|f| f.id == id))
                .unwrap();
            *slot = None;
            return false;
        }
        true
    }
    fn tick(&mut self, mut nic: &mut dyn Nic, now: u64) -> Result<(), NetError> {
        for slot in &mut self.flows {
            let Some(f) = slot else { continue };
            if f.used > 0 {
                if let Ret::Ok(n) = f.tcp.write(&f.data[..f.used], 0) {
                    f.data.copy_within(n as usize..f.used, 0);
                    f.used -= n as usize;
                }
            }
            if f.fin && f.used == 0 && f.tcp.close() == Ret::Ok(0) {
                f.fin = false
            }
            f.tcp.flush(&mut nic, now)?;
            if f.detached && f.tcp.state() == Closed {
                *slot = None
            }
        }
        Ok(())
    }
    fn status(&self, id: SockId) -> Status {
        let f = self.flows.iter().flatten().find(|f| f.id == id).unwrap();
        match f.tcp.state() {
            Listen | SynReceived | SynSent => Status::Pending,
            Closed => Status::Closed(f.tcp.error()),
            _ => Status::Open {
                writable: !f.fin && f.used == 0 && matches!(f.tcp.state(), Established | CloseWait),
            },
        }
    }
    fn read(&mut self, id: SockId, out: &mut [u8]) -> R<usize> {
        result(self.flow(id).tcp.read(out))
    }
    fn write(&mut self, id: SockId, data: &[u8]) -> R<usize> {
        let f = self.flow(id);
        if f.used != 0 {
            return Err(E::Again);
        }
        match f.tcp.write(data, 0) {
            Ret::Err(EAGAIN) => {
                f.used = data.len().min(f.data.len());
                f.data[..f.used].copy_from_slice(&data[..f.used]);
                Ok(f.used)
            }
            r => result(r),
        }
    }
    fn shutdown(&mut self, id: SockId) {
        self.flow(id).fin = true
    }
    fn close(&mut self, id: SockId, abort: bool) {
        let f = self.flow(id);
        f.detached = true;
        if abort || matches!(f.tcp.state(), SynReceived | SynSent | Listen) {
            f.tcp.abort()
        } else {
            f.fin = true
        }
    }
    fn idle(&self) -> bool {
        self.flows.iter().all(Option::is_none)
    }
}
