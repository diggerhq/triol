//! User message wire format (little-endian, explicit offsets, never cast to a struct).
//!
//! ```text
//! header  0 bits u32 | 4 size u32 | 8 remote u32 | 12 local u32 | 16 voucher u32 | 20 id i32
//! complex 24 descriptor_count u32, then 12-byte port descriptors:
//!         +0 name u32 | +4 pad u32 | +8 pad:16, disposition:8, type:8 (low bits first)
//! rest    inline bytes up to the send size
//! receive appends a format-0 trailer: type u32 = 0, size u32 = 8
//! ```

use crate::abi::*;
use crate::ipc::MsgErr;
use crate::Unsup;

pub const MAX_DESC: usize = 4;
pub const MAX_INLINE: usize = 256;
/// Largest send size accepted (header, count, descriptors, inline bytes).
pub const MAX_SEND: usize = HEADER_SIZE + 4 + MAX_DESC * DESC_SIZE + MAX_INLINE;
pub const MAX_RECV: usize = MAX_SEND + TRAILER_SIZE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Desc {
    pub name: u32,
    pub disp: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct SendMsg {
    pub remote: u32,
    pub remote_disp: u8,
    pub local: u32,
    pub local_disp: u8,
    /// `msgh_voucher_port` when the voucher disposition is 0: XNU carries it to the
    /// receiver unchanged (pre-voucher clients expect it to round-trip).
    pub voucher: u32,
    pub id: i32,
    pub complex: bool,
    pub ndesc: u8,
    pub desc: [Desc; MAX_DESC],
    pub len: u16,
    pub data: [u8; MAX_INLINE],
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn send_disp(d: u8) -> bool {
    matches!(
        d,
        MOVE_SEND | COPY_SEND | MAKE_SEND | MOVE_SEND_ONCE | MAKE_SEND_ONCE
    )
}

/// Check the send size before any copy: at least a header, a multiple of 4, bounded.
pub fn check_send_size(size: u32) -> Result<usize, u32> {
    let size = size as usize;
    if size < HEADER_SIZE || size & 3 != 0 {
        return Err(SEND_MSG_TOO_SMALL);
    }
    if size > MAX_SEND {
        return Err(SEND_TOO_LARGE);
    }
    Ok(size)
}

/// Parse a send buffer of exactly the user's send size.
pub fn parse_send(b: &[u8]) -> Result<SendMsg, MsgErr> {
    let bad = |e| Err(MsgErr::Ret(e));
    check_send_size(b.len() as u32).map_err(MsgErr::Ret)?;
    let bits = u32_at(b, 0);
    if bits & !BITS_USER != 0 {
        return bad(SEND_INVALID_HEADER);
    }
    let remote_disp = (bits & BITS_REMOTE_MASK) as u8;
    let local_disp = ((bits & BITS_LOCAL_MASK) >> 8) as u8;
    let voucher_disp = ((bits & BITS_VOUCHER_MASK) >> 16) as u8;
    // XNU order: reply, then voucher, then destination.
    let local = u32_at(b, 12);
    if if local_disp == 0 {
        local != PORT_NULL
    } else {
        !send_disp(local_disp)
    } {
        return bad(SEND_INVALID_HEADER);
    }
    let mut voucher = u32_at(b, 16);
    match voucher_disp {
        0 => {}
        MOVE_SEND | COPY_SEND if voucher == PORT_NULL => {}
        // Voucher objects are kernel objects outside v0.
        MOVE_SEND | COPY_SEND if voucher != PORT_DEAD => {
            return Err(MsgErr::Unsupported(Unsup::Voucher))
        }
        _ => return bad(SEND_INVALID_VOUCHER),
    }
    if voucher_disp != 0 {
        voucher = PORT_NULL;
    }
    if !send_disp(remote_disp) {
        return bad(SEND_INVALID_HEADER);
    }
    let mut m = SendMsg {
        remote: u32_at(b, 8),
        remote_disp,
        local,
        local_disp,
        voucher,
        id: u32_at(b, 20) as i32,
        complex: bits & BITS_COMPLEX != 0,
        ndesc: 0,
        desc: [Desc::default(); MAX_DESC],
        len: 0,
        data: [0; MAX_INLINE],
    };
    let mut off = HEADER_SIZE;
    if m.complex {
        if b.len() < HEADER_SIZE + 4 {
            return bad(SEND_MSG_TOO_SMALL);
        }
        let n = u32_at(b, off) as usize;
        off += 4;
        if n > MAX_DESC {
            return bad(SEND_TOO_LARGE);
        }
        if b.len() < off + n * DESC_SIZE {
            return bad(SEND_MSG_TOO_SMALL);
        }
        for i in 0..n {
            let w = u32_at(b, off + 8);
            let disp = (w >> 16) as u8;
            let ty = (w >> 24) as u8;
            if ty != DESC_PORT {
                return bad(SEND_INVALID_TYPE);
            }
            if !(send_disp(disp) || disp == MOVE_RECEIVE) {
                return bad(SEND_INVALID_TYPE);
            }
            m.desc[i] = Desc {
                name: u32_at(b, off),
                disp,
            };
            off += DESC_SIZE;
        }
        m.ndesc = n as u8;
    }
    let rest = &b[off..];
    if rest.len() > MAX_INLINE {
        return bad(SEND_TOO_LARGE);
    }
    m.data[..rest.len()].copy_from_slice(rest);
    m.len = rest.len() as u16;
    Ok(m)
}

/// Build a user send buffer (test and guest-fixture helper). Returns the length.
#[allow(clippy::too_many_arguments)]
pub fn encode_send(
    out: &mut [u8],
    remote: (u32, u8),
    local: (u32, u8),
    id: i32,
    desc: Option<&[Desc]>,
    data: &[u8],
) -> usize {
    let mut bits = u32::from(remote.1) | (u32::from(local.1) << 8);
    if desc.is_some() {
        bits |= BITS_COMPLEX;
    }
    let mut put = |o: usize, v: u32| out[o..o + 4].copy_from_slice(&v.to_le_bytes());
    put(8, remote.0);
    put(12, local.0);
    put(16, 0);
    put(20, id as u32);
    put(0, bits);
    let mut off = HEADER_SIZE;
    if let Some(d) = desc {
        put(off, d.len() as u32);
        off += 4;
        for x in d {
            put(off, x.name);
            put(off + 4, 0);
            put(
                off + 8,
                (u32::from(x.disp) << 16) | (u32::from(DESC_PORT) << 24),
            );
            off += DESC_SIZE;
        }
    }
    out[off..off + data.len()].copy_from_slice(data);
    off += data.len();
    let total = (off + 3) & !3;
    out[off..total].fill(0);
    out[4..8].copy_from_slice(&(total as u32).to_le_bytes());
    total
}
