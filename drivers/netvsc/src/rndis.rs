//! RNDIS messages (public Microsoft Remote NDIS specification).
//!
//! Host messages arrive in receive-buffer ranges the host chose. `parse` checks every length
//! and offset against the range before anything is used: a message that fails is dropped with
//! a named reason (`Drop`) and never yields data. All offsets are checked with `checked_add`.
//!
//! Negative control: with the `no-rndis-check` feature the data-packet bounds checks are
//! skipped (the offset and length the host wrote are trusted).

use crate::{get_u32, put_u32, MAX_FRAME, MIN_FRAME};
use tirol_vmbus::Region;

pub const PACKET_MSG: u32 = 0x0000_0001;
pub const INITIALIZE_MSG: u32 = 0x0000_0002;
pub const HALT_MSG: u32 = 0x0000_0003;
pub const QUERY_MSG: u32 = 0x0000_0004;
pub const SET_MSG: u32 = 0x0000_0005;
pub const RESET_MSG: u32 = 0x0000_0006;
pub const INDICATE_STATUS_MSG: u32 = 0x0000_0007;
pub const KEEPALIVE_MSG: u32 = 0x0000_0008;
pub const INITIALIZE_CMPLT: u32 = 0x8000_0002;
pub const QUERY_CMPLT: u32 = 0x8000_0004;
pub const SET_CMPLT: u32 = 0x8000_0005;
pub const RESET_CMPLT: u32 = 0x8000_0006;
pub const KEEPALIVE_CMPLT: u32 = 0x8000_0008;

pub const STATUS_SUCCESS: u32 = 0;
pub const STATUS_MEDIA_CONNECT: u32 = 0x4001_000b;
pub const STATUS_MEDIA_DISCONNECT: u32 = 0x4001_000c;

pub const OID_GEN_CURRENT_PACKET_FILTER: u32 = 0x0001_010e;
pub const OID_802_3_PERMANENT_ADDRESS: u32 = 0x0101_0101;

pub const FILTER_DIRECTED: u32 = 0x1;
pub const FILTER_MULTICAST: u32 = 0x2;
pub const FILTER_BROADCAST: u32 = 0x8;

/// `msg_type, msg_len`.
pub const HEADER_LEN: usize = 8;
/// PACKET_MSG header: type, len, data offset and length, OOB offset, length and count,
/// per-packet-info offset and length, VC handle, reserved. Offsets count from byte 8.
pub const PACKET_HEADER_LEN: usize = 44;
pub const INIT_LEN: usize = 24;
pub const QUERY_LEN: usize = 28;
pub const INIT_CMPLT_LEN: usize = 52;
pub const QUERY_CMPLT_LEN: usize = 24;
pub const SET_CMPLT_LEN: usize = 16;
pub const INDICATE_LEN: usize = 20;
/// Largest control completion the driver keeps (a QUERY_CMPLT with a small info buffer).
pub const MAX_CONTROL: usize = 256;

pub fn initialize(req: u32, max_transfer: u32, out: &mut [u8]) -> usize {
    out[..INIT_LEN].fill(0);
    put_u32(out, 0, INITIALIZE_MSG);
    put_u32(out, 4, INIT_LEN as u32);
    put_u32(out, 8, req);
    put_u32(out, 12, 1); // major
    put_u32(out, 16, 0); // minor
    put_u32(out, 20, max_transfer);
    INIT_LEN
}

pub fn query(req: u32, oid: u32, out: &mut [u8]) -> usize {
    out[..QUERY_LEN].fill(0);
    put_u32(out, 0, QUERY_MSG);
    put_u32(out, 4, QUERY_LEN as u32);
    put_u32(out, 8, req);
    put_u32(out, 12, oid);
    // No input buffer: length 0, offset 0.
    QUERY_LEN
}

pub fn set_u32(req: u32, oid: u32, value: u32, out: &mut [u8]) -> usize {
    let len = QUERY_LEN + 4;
    out[..len].fill(0);
    put_u32(out, 0, SET_MSG);
    put_u32(out, 4, len as u32);
    put_u32(out, 8, req);
    put_u32(out, 12, oid);
    put_u32(out, 16, 4);
    put_u32(out, 20, (QUERY_LEN - HEADER_LEN) as u32);
    put_u32(out, QUERY_LEN, value);
    len
}

/// Write a PACKET_MSG header for `frame_len` bytes of frame that follow it.
pub fn packet_header(frame_len: usize, out: &mut [u8]) -> usize {
    out[..PACKET_HEADER_LEN].fill(0);
    put_u32(out, 0, PACKET_MSG);
    put_u32(out, 4, (PACKET_HEADER_LEN + frame_len) as u32);
    put_u32(out, 8, (PACKET_HEADER_LEN - HEADER_LEN) as u32);
    put_u32(out, 12, frame_len as u32);
    PACKET_HEADER_LEN
}

/// Why a host message was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    /// The range is shorter than an RNDIS header.
    Truncated,
    /// `msg_len` is below the header for its type or past the end of the range.
    BadLength,
    /// The data region starts inside the header, ends past the message, or overflows.
    BadDataBounds,
    /// The data length is outside `MIN_FRAME..=MAX_FRAME`.
    BadFrameLength,
    /// OOB or per-packet-info region outside the message.
    BadInfoBounds,
    /// The range lies outside the receive buffer section the host announced.
    OutsideBuffer,
    /// A message type the host does not send (or this ticket does not take).
    UnknownType(u32),
}

impl Drop {
    pub fn code(self) -> &'static str {
        match self {
            Drop::Truncated => "truncated",
            Drop::BadLength => "bad_length",
            Drop::BadDataBounds => "bad_data_bounds",
            Drop::BadFrameLength => "bad_frame_length",
            Drop::BadInfoBounds => "bad_info_bounds",
            Drop::OutsideBuffer => "outside_buffer",
            Drop::UnknownType(_) => "unknown_type",
        }
    }
}

/// A checked host message. Offsets are absolute within the receive buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// An Ethernet frame at `off..off + len`.
    Packet {
        off: usize,
        len: usize,
    },
    /// A control completion (INITIALIZE, QUERY, SET, RESET, KEEPALIVE) at `off..off + len`.
    Completion {
        msg_type: u32,
        off: usize,
        len: usize,
    },
    Status {
        status: u32,
    },
    /// KEEPALIVE_MSG from the host: answered by the driver with KEEPALIVE_CMPLT.
    Keepalive {
        req: u32,
    },
}

fn end(a: usize, b: usize, limit: usize) -> Option<usize> {
    a.checked_add(b).filter(|&e| e <= limit)
}

/// Parse one RNDIS message that the host placed at `off..off + count` in `buf`.
/// `off + count` has already been checked against `buf.len()` by the caller.
pub fn parse(buf: &Region, off: usize, count: usize) -> Result<Host, Drop> {
    if count < HEADER_LEN {
        return Err(Drop::Truncated);
    }
    let msg_type = buf.read_u32(off);
    let msg_len = buf.read_u32(off + 4) as usize;
    let min = match msg_type {
        PACKET_MSG => PACKET_HEADER_LEN,
        INITIALIZE_CMPLT => INIT_CMPLT_LEN,
        QUERY_CMPLT => QUERY_CMPLT_LEN,
        SET_CMPLT | RESET_CMPLT | KEEPALIVE_CMPLT => SET_CMPLT_LEN,
        INDICATE_STATUS_MSG => INDICATE_LEN,
        KEEPALIVE_MSG => 12,
        t => return Err(Drop::UnknownType(t)),
    };
    let check = cfg!(not(feature = "no-rndis-check")) || msg_type != PACKET_MSG;
    if check && (msg_len < min || msg_len > count) {
        return Err(Drop::BadLength);
    }
    if !check && count < PACKET_HEADER_LEN {
        return Err(Drop::Truncated);
    }
    let rd = |o: usize| buf.read_u32(off + o) as usize;
    match msg_type {
        PACKET_MSG => {
            let data_off = rd(8);
            let data_len = rd(12);
            let start = data_off.checked_add(HEADER_LEN);
            if check {
                let start = start.ok_or(Drop::BadDataBounds)?;
                if start < PACKET_HEADER_LEN || end(start, data_len, msg_len).is_none() {
                    return Err(Drop::BadDataBounds);
                }
                if !(MIN_FRAME..=MAX_FRAME).contains(&data_len) {
                    return Err(Drop::BadFrameLength);
                }
                for (o, l) in [(16, 20), (28, 32)] {
                    let (io, il) = (rd(o), rd(l));
                    if il != 0
                        && io
                            .checked_add(HEADER_LEN)
                            .and_then(|s| end(s, il, msg_len))
                            .is_none()
                    {
                        return Err(Drop::BadInfoBounds);
                    }
                }
            }
            Ok(Host::Packet {
                off: off + start.unwrap_or(0),
                len: data_len,
            })
        }
        INDICATE_STATUS_MSG => Ok(Host::Status {
            status: rd(8) as u32,
        }),
        KEEPALIVE_MSG => Ok(Host::Keepalive { req: rd(8) as u32 }),
        t => Ok(Host::Completion {
            msg_type: t,
            off,
            len: msg_len,
        }),
    }
}

/// Checked view of a QUERY_CMPLT's info buffer inside `c` (the whole completion message).
pub fn query_info(c: &[u8]) -> Option<&[u8]> {
    if c.len() < QUERY_CMPLT_LEN {
        return None;
    }
    let len = get_u32(c, 16) as usize;
    let start = (get_u32(c, 20) as usize).checked_add(HEADER_LEN)?;
    if start < QUERY_CMPLT_LEN {
        return None;
    }
    c.get(start..end(start, len, c.len())?)
}
