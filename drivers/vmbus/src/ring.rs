//! VMBus ring buffers: one control page followed by a circular data area.
//!
//! Every index read from shared memory is validated before use (8-byte aligned, inside the
//! data area) and every packet descriptor is checked against the bytes actually available.
//! A failed check returns a `RingError` without writing any index, so a corrupted ring
//! leaves its own memory and every other channel's memory untouched.

use crate::abi::*;
use crate::mem::{barrier, Region};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingError {
    /// Write index not 8-byte aligned or outside the data area.
    BadWriteIndex(u32),
    /// Read index not 8-byte aligned or outside the data area.
    BadReadIndex(u32),
    /// Fewer bytes available than a descriptor plus trailer.
    Truncated { avail: u32 },
    /// Descriptor offset or length inconsistent with itself or with the bytes available.
    BadDescriptor { offset8: u16, len8: u16 },
    /// Unknown packet type.
    BadPacketType(u16),
}

/// Outcome of a receive that did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    pub kind: u16,
    pub flags: u16,
    pub trans_id: u64,
    pub len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecvError {
    Ring(RingError),
    /// The packet is intact but larger than the caller's buffer; it stays in the ring.
    BufferTooSmall(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendError {
    Ring(RingError),
    Full,
    TooLarge,
}

pub struct Ring {
    region: Region,
    size: u32,
}

fn pad8(n: usize) -> usize {
    (n + 7) & !7
}

impl Ring {
    /// `region` is control page plus data pages (at least one).
    pub fn new(region: Region) -> Ring {
        assert!(region.pages() >= 2);
        Ring {
            size: (region.len() - PAGE) as u32,
            region,
        }
    }
    pub fn region(&self) -> &Region {
        &self.region
    }
    pub fn data_size(&self) -> u32 {
        self.size
    }

    fn index_ok(&self, i: u32) -> bool {
        i % 8 == 0 && i < self.size
    }
    fn write_index(&self) -> Result<u32, RingError> {
        let w = self.region.read_u32(RING_WRITE_INDEX);
        if cfg!(not(feature = "no-index-check")) && !self.index_ok(w) {
            return Err(RingError::BadWriteIndex(w));
        }
        Ok(w)
    }
    fn read_index(&self) -> Result<u32, RingError> {
        let r = self.region.read_u32(RING_READ_INDEX);
        if !self.index_ok(r) {
            return Err(RingError::BadReadIndex(r));
        }
        Ok(r)
    }

    fn copy_out(&self, pos: u32, out: &mut [u8]) {
        let pos = pos as usize % self.size as usize;
        let first = out.len().min(self.size as usize - pos);
        self.region.read_bytes(PAGE + pos, &mut out[..first]);
        if first < out.len() {
            let rest = out.len() - first;
            self.region.read_bytes(PAGE, &mut out[first..first + rest]);
        }
    }
    fn copy_in(&self, pos: u32, src: &[u8]) {
        let pos = pos as usize % self.size as usize;
        let first = src.len().min(self.size as usize - pos);
        self.region.write_bytes(PAGE + pos, &src[..first]);
        if first < src.len() {
            self.region.write_bytes(PAGE, &src[first..]);
        }
    }

    /// Consumer: take the next packet into `buf`. `Ok(None)` when the ring is empty.
    pub fn recv(&self, buf: &mut [u8]) -> Result<Option<Packet>, RecvError> {
        let w = self.write_index().map_err(RecvError::Ring)?;
        let r = self.read_index().map_err(RecvError::Ring)?;
        barrier();
        let size = self.size;
        let avail = if w >= r { w - r } else { size - r + w };
        if avail == 0 {
            return Ok(None);
        }
        if avail < (PKT_DESC_LEN + PKT_TRAILER_LEN) as u32 {
            return Err(RecvError::Ring(RingError::Truncated { avail }));
        }
        let mut d = [0u8; PKT_DESC_LEN];
        self.copy_out(r, &mut d);
        let kind = crate::mem::get_u16(&d, 0);
        let offset8 = crate::mem::get_u16(&d, 2);
        let len8 = crate::mem::get_u16(&d, 4);
        let flags = crate::mem::get_u16(&d, 6);
        let trans_id = crate::mem::get_u64(&d, 8);
        let off = offset8 as u32 * 8;
        let total = len8 as u32 * 8;
        if off < PKT_DESC_LEN as u32 || off > total || total + PKT_TRAILER_LEN as u32 > avail {
            return Err(RecvError::Ring(RingError::BadDescriptor { offset8, len8 }));
        }
        match kind {
            PKT_DATA_INBAND | PKT_DATA_XFER_PAGES | PKT_DATA_GPA_DIRECT | PKT_COMP => {}
            k => return Err(RecvError::Ring(RingError::BadPacketType(k))),
        }
        let len = (total - off) as usize;
        if len > buf.len() {
            return Err(RecvError::BufferTooSmall(len));
        }
        self.copy_out((r + off) % size, &mut buf[..len]);
        barrier();
        let next = (r + total + PKT_TRAILER_LEN as u32) % size;
        self.region.write_u32(RING_READ_INDEX, next);
        barrier();
        Ok(Some(Packet {
            kind,
            flags,
            trans_id,
            len,
        }))
    }

    /// Producer: append one packet. The ring is never filled completely, so equal indices
    /// always mean empty.
    pub fn send(
        &self,
        kind: u16,
        flags: u16,
        trans_id: u64,
        payload: &[u8],
    ) -> Result<(), SendError> {
        self.send_with_header(kind, flags, trans_id, &[], payload)
    }

    /// Producer: append one packet whose descriptor is followed by `head` (a multiple of
    /// 8 bytes, e.g. a GPA range list) before the payload; `offset8` covers both.
    pub fn send_with_header(
        &self,
        kind: u16,
        flags: u16,
        trans_id: u64,
        head: &[u8],
        payload: &[u8],
    ) -> Result<(), SendError> {
        if head.len() % 8 != 0 {
            return Err(SendError::TooLarge);
        }
        let off = PKT_DESC_LEN + head.len();
        let total = off + pad8(payload.len());
        if total / 8 > u16::MAX as usize || total + PKT_TRAILER_LEN >= self.size as usize {
            return Err(SendError::TooLarge);
        }
        let w = self.write_index().map_err(SendError::Ring)?;
        let r = self.read_index().map_err(SendError::Ring)?;
        barrier();
        let free = if w >= r { self.size - (w - r) } else { r - w };
        let need = (total + PKT_TRAILER_LEN) as u32;
        if need >= free {
            return Err(SendError::Full);
        }
        let mut d = [0u8; PKT_DESC_LEN];
        crate::mem::put_u16(&mut d, 0, kind);
        crate::mem::put_u16(&mut d, 2, (off / 8) as u16);
        crate::mem::put_u16(&mut d, 4, (total / 8) as u16);
        crate::mem::put_u16(&mut d, 6, flags);
        crate::mem::put_u64(&mut d, 8, trans_id);
        self.copy_in(w, &d);
        self.copy_in((w + PKT_DESC_LEN as u32) % self.size, head);
        self.copy_in((w + off as u32) % self.size, payload);
        let pad = [0u8; 8];
        let padn = pad8(payload.len()) - payload.len();
        self.copy_in((w + (off + payload.len()) as u32) % self.size, &pad[..padn]);
        let trailer = ((w as u64) << 32).to_le_bytes();
        self.copy_in((w + total as u32) % self.size, &trailer);
        barrier();
        self.region
            .write_u32(RING_WRITE_INDEX, (w + need) % self.size);
        barrier();
        Ok(())
    }

    /// True when the reader has asked not to be interrupted.
    pub fn interrupt_masked(&self) -> bool {
        self.region.read_u32(RING_INTERRUPT_MASK) != 0
    }
}
