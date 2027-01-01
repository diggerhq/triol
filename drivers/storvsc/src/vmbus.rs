//! `Transport` over AZ05's `tirol-vmbus`: one open storage channel on a connected `Vmbus`.
//!
//! The adapter is thin on purpose: request ids, statuses and lengths are all checked by
//! `storvsc`, so here a VMBus error only becomes `Error::Transport`, and a packet larger
//! than the caller's buffer is refused (it stays in the ring and the request times out).

use crate::{Error, Received, Transport};
use tirol_vmbus::{Channel, Platform, Vmbus};

/// The storage channel (class `Class::Scsi` offer, opened by the kernel) and its bus.
pub struct VmbusTransport<'a, P: Platform> {
    bus: &'a mut Vmbus<P>,
    ch: &'a mut Channel,
}

impl<'a, P: Platform> VmbusTransport<'a, P> {
    pub fn new(bus: &'a mut Vmbus<P>, ch: &'a mut Channel) -> Self {
        VmbusTransport { bus, ch }
    }
}

fn map(e: tirol_vmbus::Error) -> Error {
    use tirol_vmbus::Error as V;
    match e {
        V::RingFull => Error::Transport("vmbus ring full"),
        V::BufferTooSmall(_) => Error::Transport("vmbus packet too large"),
        V::Ring(_) | V::ChannelBroken(_) => Error::Transport("vmbus channel broken"),
        V::BadArgument(_) => Error::Transport("vmbus bad argument"),
        V::Timeout(_) => Error::Timeout("vmbus"),
        _ => Error::Transport("vmbus"),
    }
}

impl<P: Platform> Transport for VmbusTransport<'_, P> {
    fn send_inband(&mut self, trans_id: u64, payload: &[u8]) -> Result<(), Error> {
        self.bus.send(self.ch, trans_id, payload, true).map_err(map)
    }

    fn send_gpa_direct(
        &mut self,
        trans_id: u64,
        byte_offset: u32,
        byte_count: u32,
        pfns: &[u64],
        payload: &[u8],
    ) -> Result<(), Error> {
        self.bus
            .send_gpa_direct(self.ch, trans_id, byte_offset, byte_count, pfns, payload)
            .map_err(map)
    }

    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error> {
        Ok(self.bus.recv(self.ch, buf).map_err(map)?.map(|p| Received {
            kind: p.kind,
            trans_id: p.trans_id,
            len: p.len,
        }))
    }
}
