use super::*;
use crate::protocol::{Status, Tuple};

fn addr(a: SockAddr) -> Addr {
    Addr::In4 {
        ip: a.ip.0,
        port: a.port,
    }
}

impl<N: Nic, V: Env> Net<N, V> {
    pub fn register(&mut self, protocol: &'static mut dyn StreamProtocol) -> R<()> {
        if self.protocol.is_some() {
            return Err(EALREADY.into());
        }
        self.seg.as_mut().ok_or(E::Errno(ENETDOWN))?.nic().enabled = true;
        self.protocol = Some(protocol);
        Ok(())
    }

    pub fn unregister(&mut self) -> R<Option<&'static mut dyn StreamProtocol>> {
        if self.protocol.as_ref().is_some_and(|p| !p.idle()) {
            return Err(EALREADY.into());
        }
        if let Some(seg) = self.seg.as_mut() {
            seg.nic().count = 0;
            seg.nic().enabled = false
        }
        Ok(self.protocol.take())
    }

    pub(super) fn dial(&mut self, s: SockId, dst: Addr) -> R<()> {
        if self.protocol.is_none() {
            return Err(E::Unsupported("tcp_segment"));
        }
        let nb = self.get(s)?.nonblock;
        if self.get(s)?.external {
            if self.get(s)?.peer != dst {
                return Err(EALREADY.into());
            }
            self.tick()?;
            let k = self.get_mut(s)?;
            if k.connected {
                return Ok(());
            }
            if k.so_error != 0 {
                return Err(k.take_error().into());
            }
            if k.eof {
                return Err(ENOTCONN.into());
            }
            return Err(if nb { EALREADY.into() } else { E::Again });
        }
        self.autobind(s, Some(&dst))?;
        let path = Tuple {
            local: to_v4(&self.get(s)?.local).ok_or(E::Errno(EADDRNOTAVAIL))?,
            remote: to_v4(&dst).ok_or(E::Errno(EADDRNOTAVAIL))?,
        };
        self.protocol
            .as_mut()
            .unwrap()
            .open(s, self.policy, path, false)?;
        let k = self.get_mut(s)?;
        k.external = true;
        k.peer = dst;
        self.flush_transport()?;
        Err(if nb { EINPROGRESS.into() } else { E::Again })
    }

    fn incoming(&mut self, frame: &[u8], mac: [u8; 6], now: u64) {
        let path = Tuple::incoming(frame);
        let p = self.protocol.as_mut().unwrap();
        if let Some(id) = p.lookup(path) {
            p.input(id, mac, frame, now);
            return;
        }
        if frame[47] & 0x17 != 2
            || Some(path.local.ip.0) != self.ifs.en0_ip()
            || self.route_check(&addr(path.remote)).is_err()
        {
            return;
        }
        let Some(l) = self.find_listener(AF_INET, &addr(path.local)) else {
            return;
        };
        let listener = self.id(l);
        let k = &self.socks[l];
        let pending = self
            .socks
            .iter()
            .filter(|k| k.parent == Some(listener))
            .count();
        if pending + k.acceptq.iter().flatten().count() >= k.backlog.max(1) {
            return;
        }
        let opts = k.o;
        let Ok(id) = self.alloc(AF_INET, SOCK_STREAM, k.proto) else {
            return;
        };
        let p = self.protocol.as_mut().unwrap();
        if p.open(id, self.policy, path, true).is_err() || !p.input(id, mac, frame, now) {
            self.release(id);
            return;
        }
        let k = &mut self.socks[id.idx as usize];
        k.external = true;
        k.local = addr(path.local);
        k.peer = addr(path.remote);
        k.parent = Some(listener);
        k.o = opts;
    }

    pub(super) fn flush_transport(&mut self) -> R<()> {
        if let (Some(p), Some(seg)) = (&mut self.protocol, &mut self.seg) {
            p.tick(&mut seg.nic().inner, self.env.now())
                .map_err(net_err)?;
        }
        Ok(())
    }

    /// Drive from the scheduler even when no descriptor is active.
    pub fn tick(&mut self) -> R<()> {
        if self.protocol.is_none() {
            return Ok(());
        }
        let now = self.env.now();
        let seg = self.seg.as_mut().unwrap();
        seg.poll().map_err(net_err)?;
        let mac = seg.nic().mac();
        let count = core::mem::take(&mut seg.nic().count);
        for i in 0..count {
            let (packet, n) = self.seg.as_mut().unwrap().nic().take(i);
            self.incoming(&packet[..n], mac, now);
        }
        self.flush_transport()?;
        for i in 0..NSOCK {
            if !self.socks[i].external {
                continue;
            }
            let id = self.id(i);
            let p = self.protocol.as_mut().unwrap();
            let k = &mut self.socks[i];
            match p.status(id) {
                Status::Pending => continue,
                Status::Closed(e) => {
                    if k.parent.is_some() {
                        self.release(id);
                        continue;
                    }
                    if !k.reported {
                        k.so_error = e.unwrap_or(0);
                        k.reported = true;
                    }
                    k.eof = true;
                }
                Status::Open { .. } => {
                    k.connected = true;
                    k.was_connected = true;
                }
            }
            if let Some(parent) = k.parent.take() {
                let q = &mut self.socks[parent.idx as usize].acceptq;
                let Some(slot) = q.iter_mut().find(|s| s.is_none()) else {
                    self.release(id);
                    continue;
                };
                *slot = Some(id);
            }
            let k = &mut self.socks[i];
            let cap = if k.cant_recv {
                self.scratch.len()
            } else {
                k.rx.space().min(self.scratch.len())
            };
            if cap != 0 {
                match p.read(id, &mut self.scratch[..cap]) {
                    Ok(0) => k.eof = true,
                    Ok(n) if !k.cant_recv => {
                        k.rx.push(&self.scratch[..n]);
                    }
                    Ok(_) | Err(E::Again) | Err(E::Errno(_)) => (),
                    Err(e) => return Err(e),
                }
            }
        }
        self.flush_transport()
    }

    /// (readable, writable) for a segment stream or listening socket.
    pub fn poll_stream(&mut self, s: SockId) -> R<(bool, bool)> {
        self.tick()?;
        let k = self.get(s)?;
        if k.listening {
            return Ok((k.acceptq[0].is_some(), false));
        }
        if !k.external {
            return Err(EOPNOTSUPP.into());
        }
        let writable = matches!(
            self.protocol.as_ref().unwrap().status(s),
            Status::Open { writable: true } | Status::Closed(_)
        );
        Ok((
            k.eof || k.cant_recv || k.rx.len > 0 || k.so_error != 0,
            writable || k.cant_send,
        ))
    }
}
