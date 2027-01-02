//! `Transport` over AZ05's `tirol-vmbus`: one open network channel on a connected `Vmbus`.
//!
//! Two things netvsc needs are not in tirol-vmbus's channel API at AZ05 `b0c6908`:
//!
//! 1. `Vmbus::recv` returns the bytes from `offset8 * 8` on, so for a transfer-page packet
//!    (type 7) the page-set id and range list between the descriptor and the in-band data
//!    are lost. `peek_head` reads them from the inbound ring (AZ05's public `Ring` region)
//!    before `Vmbus::recv` validates and consumes the packet. The peek is bounded by the
//!    ring's own size and alignment rules; anything it cannot read safely yields an empty
//!    header, which netvsc drops as a malformed packet (and still completes).
//! 2. There is no call to send a completion packet (type 11). `send_completion` uses AZ05's
//!    public `Ring::send` and `hv::signal_event` the same way `Vmbus::send` does.
//!
//! Both are requested from the coordinator as an AZ05 follow-up (README, "Stubs"); when
//! tirol-vmbus grows them this file shrinks to plain calls.

use crate::{Error, Received, Region, Transport, PKT_COMP, PKT_DATA_XFER_PAGES};
use tirol_vmbus::abi::{PAGE, PKT_DESC_LEN, RING_READ_INDEX, RING_WRITE_INDEX};
use tirol_vmbus::ring::{Ring, SendError};
use tirol_vmbus::{hv, Channel, Platform, Vmbus};

/// The network channel (class `Class::Network` offer, opened by the kernel) and its bus.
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
        V::GpadlFailed(_) => Error::Transport("vmbus gpadl"),
        V::NoMemory => Error::NoMemory,
        V::Timeout(_) => Error::Timeout("vmbus"),
        _ => Error::Transport("vmbus"),
    }
}

/// Copy the bytes between the descriptor and the in-band data of the next packet in `ring`
/// into `out`, if that packet is a transfer-page packet. Returns how many bytes were copied
/// (0 for any other packet, an empty ring, or anything out of bounds). Reads only; never
/// moves an index.
pub fn peek_head(ring: &Ring, out: &mut [u8]) -> usize {
    let reg = ring.region();
    let size = ring.data_size() as usize;
    let r = reg.read_u32(RING_READ_INDEX) as usize;
    let w = reg.read_u32(RING_WRITE_INDEX) as usize;
    if r % 8 != 0 || w % 8 != 0 || r >= size || w >= size || r == w {
        return 0;
    }
    let avail = if w > r { w - r } else { size - r + w };
    let at = |i: usize| reg.read_u8(PAGE + (r + i) % size);
    if avail < PKT_DESC_LEN {
        return 0;
    }
    let kind = u16::from_le_bytes([at(0), at(1)]);
    let off = usize::from(u16::from_le_bytes([at(2), at(3)])) * 8;
    if kind != PKT_DATA_XFER_PAGES || off < PKT_DESC_LEN || off > avail {
        return 0;
    }
    let n = off - PKT_DESC_LEN;
    if n > out.len() {
        return 0;
    }
    for (i, b) in out[..n].iter_mut().enumerate() {
        *b = at(PKT_DESC_LEN + i);
    }
    n
}

impl<P: Platform> Transport for VmbusTransport<'_, P> {
    fn alloc(&mut self, pages: usize) -> Option<Region> {
        self.bus.p.alloc(pages)
    }

    fn create_gpadl(&mut self, region: &Region) -> Result<u32, Error> {
        self.bus.create_gpadl(self.ch.relid, region).map_err(map)
    }

    fn send_inband(&mut self, trans_id: u64, payload: &[u8], want: bool) -> Result<(), Error> {
        self.bus.send(self.ch, trans_id, payload, want).map_err(map)
    }

    fn send_completion(&mut self, trans_id: u64, payload: &[u8]) -> Result<(), Error> {
        if self.ch.broken.is_some() {
            return Err(Error::Transport("vmbus channel broken"));
        }
        match self.ch.out.send(PKT_COMP, 0, trans_id, payload) {
            Ok(()) => {}
            Err(SendError::Ring(e)) => {
                self.ch.broken = Some(e);
                return Err(Error::Transport("vmbus channel broken"));
            }
            Err(SendError::Full) => return Err(Error::Transport("vmbus ring full")),
            Err(SendError::TooLarge) => return Err(Error::Transport("vmbus packet too large")),
        }
        if !self.ch.out.interrupt_masked() {
            hv::signal_event(&mut self.bus.p, self.ch.connection_id).map_err(map)?;
        }
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error> {
        let half = buf.len() / 2;
        let head_len = if self.ch.broken.is_none() {
            peek_head(&self.ch.inb, &mut buf[..half])
        } else {
            0
        };
        let Some(p) = self.bus.recv(self.ch, &mut buf[head_len..]).map_err(map)? else {
            return Ok(None);
        };
        // The head only belongs to this packet if it is the transfer-page packet peeked.
        let head_len = if p.kind == PKT_DATA_XFER_PAGES {
            head_len
        } else {
            if head_len != 0 {
                buf.copy_within(head_len..head_len + p.len, 0);
            }
            0
        };
        Ok(Some(Received {
            kind: p.kind,
            trans_id: p.trans_id,
            head_len,
            len: p.len,
        }))
    }
}
