//! NetVSP: the Hyper-V network VSP protocol carried in VMBus in-band packets.
//!
//! Facts from public Hyper-V network documentation and the BSD-2 FreeBSD `hn` headers, read as
//! facts only. `CONFIRM` marks values to check first on Azure.
//!
//! Every message starts with a little-endian `u32` type. The guest always sends `MSG_LEN`
//! bytes (the host's minimum request size is 32; CONFIRM).

use crate::{get_u16, get_u32, put_u16, put_u32, put_u64, Error};

pub const MSG_LEN: usize = 40;

pub const INIT: u32 = 1;
pub const INIT_COMPLETE: u32 = 2;
pub const SEND_NDIS_VERSION: u32 = 100;
pub const SEND_RECV_BUF: u32 = 101;
pub const SEND_RECV_BUF_COMPLETE: u32 = 102;
pub const REVOKE_RECV_BUF: u32 = 103;
pub const SEND_SEND_BUF: u32 = 104;
pub const SEND_SEND_BUF_COMPLETE: u32 = 105;
pub const REVOKE_SEND_BUF: u32 = 106;
pub const SEND_RNDIS_PKT: u32 = 107;
pub const SEND_RNDIS_PKT_COMPLETE: u32 = 108;
pub const SEND_NDIS_CONFIG: u32 = 125;
/// NetVSP 5 messages (indirection table, VF association, subchannels): not implemented.
pub const V5_FIRST: u32 = 133;
pub const V5_LAST: u32 = 140;

pub const STATUS_SUCCESS: u32 = 1;
pub const STATUS_FAILED: u32 = 2;

/// NetVSP versions, newest first. 2 is NetVSP 1. CONFIRM the one Azure picks.
pub const VERSIONS: [u32; 6] = [
    0x0006_0001,
    0x0006_0000,
    0x0005_0000,
    0x0004_0000,
    0x0003_0002,
    0x0000_0002,
];
pub const VERSION_1: u32 = 0x0000_0002;
pub const VERSION_5: u32 = 0x0005_0000;

/// Receive buffer id the guest chooses; the host echoes it as the transfer page-set id.
pub const RECV_BUF_ID: u16 = 0xcafe;
pub const SEND_BUF_ID: u16 = 0;
/// `send_section_index` when the RNDIS message is not in the send buffer.
pub const NO_SECTION: u32 = 0xffff_ffff;

pub const CHANNEL_DATA: u32 = 0;
pub const CHANNEL_CONTROL: u32 = 1;

/// NDIS config capability bit: 802.1Q tagging.
pub const CAP_IEEE8021Q: u64 = 1 << 3;

fn msg(t: u32) -> [u8; MSG_LEN] {
    let mut m = [0u8; MSG_LEN];
    put_u32(&mut m, 0, t);
    m
}

pub fn init(version: u32) -> [u8; MSG_LEN] {
    let mut m = msg(INIT);
    put_u32(&mut m, 4, version); // min
    put_u32(&mut m, 8, version); // max
    m
}

pub fn ndis_config(mtu: u32, caps: u64) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_NDIS_CONFIG);
    put_u32(&mut m, 4, mtu);
    put_u64(&mut m, 12, caps);
    m
}

pub fn ndis_version(major: u32, minor: u32) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_NDIS_VERSION);
    put_u32(&mut m, 4, major);
    put_u32(&mut m, 8, minor);
    m
}

pub fn send_recv_buf(gpadl: u32) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_RECV_BUF);
    put_u32(&mut m, 4, gpadl);
    put_u16(&mut m, 8, RECV_BUF_ID);
    m
}

pub fn send_send_buf(gpadl: u32) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_SEND_BUF);
    put_u32(&mut m, 4, gpadl);
    put_u16(&mut m, 8, SEND_BUF_ID);
    m
}

pub fn rndis_pkt(channel: u32, section: u32, size: u32) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_RNDIS_PKT);
    put_u32(&mut m, 4, channel);
    put_u32(&mut m, 8, section);
    put_u32(&mut m, 12, size);
    m
}

pub fn rndis_pkt_complete(status: u32) -> [u8; MSG_LEN] {
    let mut m = msg(SEND_RNDIS_PKT_COMPLETE);
    put_u32(&mut m, 4, status);
    m
}

/// One receive-buffer section as the host describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecvSection {
    pub offset: u32,
    pub sub_alloc_size: u32,
    pub num_sub_allocs: u32,
    pub end_offset: u32,
}

/// A host-to-guest NetVSP message, checked for length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    InitComplete {
        version: u32,
        status: u32,
    },
    RecvBufComplete {
        status: u32,
        section: Option<RecvSection>,
    },
    SendBufComplete {
        status: u32,
        section_size: u32,
    },
    RndisPkt {
        channel: u32,
        section: u32,
    },
    RndisPktComplete {
        status: u32,
    },
    /// A message type the host may send that this ticket does not handle.
    Unsupported(u32),
}

pub fn parse(b: &[u8]) -> Result<Msg, Error> {
    if b.len() < 4 {
        return Err(Error::BadMessage("nvsp short"));
    }
    let need = |n: usize| {
        if b.len() < n {
            Err(Error::BadMessage("nvsp short"))
        } else {
            Ok(())
        }
    };
    match get_u32(b, 0) {
        INIT_COMPLETE => {
            need(16)?;
            Ok(Msg::InitComplete {
                version: get_u32(b, 4),
                status: get_u32(b, 12),
            })
        }
        SEND_RECV_BUF_COMPLETE => {
            need(12)?;
            let status = get_u32(b, 4);
            let n = get_u32(b, 8);
            let section = if n >= 1 {
                need(12 + 16)?;
                Some(RecvSection {
                    offset: get_u32(b, 12),
                    sub_alloc_size: get_u32(b, 16),
                    num_sub_allocs: get_u32(b, 20),
                    end_offset: get_u32(b, 24),
                })
            } else {
                None
            };
            if n > 1 {
                // Only one section is defined for the guest's receive buffer.
                return Err(Error::BadMessage("nvsp recv sections"));
            }
            Ok(Msg::RecvBufComplete { status, section })
        }
        SEND_SEND_BUF_COMPLETE => {
            need(12)?;
            Ok(Msg::SendBufComplete {
                status: get_u32(b, 4),
                section_size: get_u32(b, 8),
            })
        }
        SEND_RNDIS_PKT => {
            need(12)?;
            Ok(Msg::RndisPkt {
                channel: get_u32(b, 4),
                section: get_u32(b, 8),
            })
        }
        SEND_RNDIS_PKT_COMPLETE => {
            need(8)?;
            Ok(Msg::RndisPktComplete {
                status: get_u32(b, 4),
            })
        }
        t @ (REVOKE_RECV_BUF | REVOKE_SEND_BUF) => Ok(Msg::Unsupported(t)),
        t @ V5_FIRST..=V5_LAST => Ok(Msg::Unsupported(t)),
        _ => Err(Error::BadMessage("nvsp type")),
    }
}

/// `pageset id (u16), sender_owns (u8), reserved (u8), range_count (u32)`, then ranges of
/// `byte_count (u32), byte_offset (u32)`.
pub const XFER_HEAD_LEN: usize = 8;
pub const XFER_RANGE_LEN: usize = 8;

/// Transfer-page header of a type 7 packet, checked against its own length.
pub struct Xfer<'a> {
    pub pageset: u16,
    pub count: usize,
    ranges: &'a [u8],
}

impl<'a> Xfer<'a> {
    pub fn parse(head: &'a [u8]) -> Result<Xfer<'a>, Error> {
        if head.len() < XFER_HEAD_LEN {
            return Err(Error::BadMessage("xfer head short"));
        }
        let count = get_u32(head, 4) as usize;
        let need = count
            .checked_mul(XFER_RANGE_LEN)
            .and_then(|n| n.checked_add(XFER_HEAD_LEN))
            .ok_or(Error::BadMessage("xfer range count"))?;
        if count == 0 || need > head.len() {
            return Err(Error::BadMessage("xfer range count"));
        }
        Ok(Xfer {
            pageset: get_u16(head, 0),
            count,
            ranges: &head[XFER_HEAD_LEN..need],
        })
    }
    /// `(byte_offset, byte_count)` of range `i < count`.
    pub fn range(&self, i: usize) -> (u32, u32) {
        let o = i * XFER_RANGE_LEN;
        (get_u32(self.ranges, o + 4), get_u32(self.ranges, o))
    }
}
