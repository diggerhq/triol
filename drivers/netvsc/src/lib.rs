//! Tirol netvsc (ticket AZ07): the Hyper-V synthetic network client over VMBus, and the
//! smallest IPv4 stack that proves it works: DHCP from the Azure fabric and one outbound TCP
//! handshake.
//!
//! Layers: `nvsp` (NetVSP messages: version, NDIS config, receive and send buffers),
//! `rndis` (RNDIS control and data messages, with the checked parser for host messages),
//! `netvsc` (the driver over a `Transport`), `wire` (Ethernet, ARP, IPv4, UDP, TCP, DHCP
//! encode and checked parse), `stack` (DHCP client, ARP resolve, TCP handshake probe over a
//! `Link`), `vmbus` (the `Transport` over AZ05's `tirol-vmbus`).
//! Host tests drive the driver against an independent host model in `tests/model`.
#![cfg_attr(not(test), no_std)]

pub mod netvsc;
pub mod nvsp;
pub mod rndis;
pub mod stack;
pub mod vmbus;
pub mod wire;

pub use netvsc::{Config, Netvsc, Stats};
pub use tirol_vmbus::Region;

/// Bound on every poll loop. No loop in the driver or the stack is unbounded.
pub const POLL_LIMIT: u32 = 1_000_000;

/// Hyper-V page size: GPADL and buffer sizes are in 4 KiB units whatever the guest page size.
pub const HV_PAGE: usize = 4096;

/// VMBus packet types the driver sends or accepts (VMBus ring descriptor `type`).
pub const PKT_DATA_INBAND: u16 = 6;
pub const PKT_DATA_XFER_PAGES: u16 = 7;
pub const PKT_COMP: u16 = 11;

/// Largest Ethernet frame the driver passes either way: 1500-byte MTU, 14-byte header and one
/// 802.1Q tag. No FCS.
pub const MAX_FRAME: usize = 1518;
/// Smallest: an Ethernet header.
pub const MIN_FRAME: usize = 14;

/// One packet taken from the channel's inbound ring.
///
/// `buf[..head_len]` holds the bytes between the 16-byte VMBus descriptor and the in-band
/// data (for a transfer-page packet: page-set id, range count and ranges);
/// `buf[head_len..head_len + len]` holds the in-band data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    pub kind: u16,
    pub trans_id: u64,
    pub head_len: usize,
    pub len: usize,
}

/// What netvsc needs from an open VMBus network channel.
///
/// `vmbus::VmbusTransport` implements it over AZ05's `tirol-vmbus`; host tests use the
/// netvsp model in `tests/model`.
pub trait Transport {
    /// `pages` zeroed, contiguous 4 KiB pages the host may access.
    fn alloc(&mut self, pages: usize) -> Option<Region>;
    /// Describe `region` to the host; returns the GPADL handle.
    fn create_gpadl(&mut self, region: &Region) -> Result<u32, Error>;
    /// One in-band packet (type 6).
    fn send_inband(
        &mut self,
        trans_id: u64,
        payload: &[u8],
        want_completion: bool,
    ) -> Result<(), Error>;
    /// One completion packet (type 11) answering the host's packet `trans_id`.
    fn send_completion(&mut self, trans_id: u64, payload: &[u8]) -> Result<(), Error>;
    /// Next packet, if any. A packet larger than `buf` is an error and stays in the ring.
    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error>;
    /// Called once per iteration of every bounded poll loop.
    fn relax(&mut self) {
        core::hint::spin_loop();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The transport failed (ring full, channel broken, GPADL refused, ...).
    Transport(&'static str),
    NoMemory,
    Timeout(&'static str),
    /// The host accepted none of the NetVSP versions offered.
    VersionRejected,
    /// A NetVSP completion with a failure status.
    NvspStatus {
        msg: u32,
        status: u32,
    },
    /// An RNDIS completion with a failure status.
    RndisStatus {
        msg: u32,
        status: u32,
    },
    /// A host message whose shape is wrong for its type; the message is dropped.
    BadMessage(&'static str),
    /// A caller argument refused before anything is sent.
    BadArgument(&'static str),
    /// The link is down (RNDIS media disconnect).
    LinkDown,
    /// The peer answered our SYN with RST.
    Refused,
    /// A protocol entry point this ticket does not implement; the harness reports it as
    /// `T0 UNSUPPORTED netvsc <what>`.
    Unsupported(&'static str),
}

impl Error {
    /// Short name for `T0` lines, `[0-9a-z_]{1,32}`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Transport(_) => "transport",
            Error::NoMemory => "no_memory",
            Error::Timeout(_) => "timeout",
            Error::VersionRejected => "version_rejected",
            Error::NvspStatus { .. } => "nvsp_status",
            Error::RndisStatus { .. } => "rndis_status",
            Error::BadMessage(_) => "bad_message",
            Error::BadArgument(_) => "bad_argument",
            Error::LinkDown => "link_down",
            Error::Refused => "tcp_refused",
            Error::Unsupported(w) => w,
        }
    }
}

/// Little-endian helpers over byte buffers. Callers check lengths first; these panic on a
/// short buffer, which the checked parsers never produce.
pub fn get_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
pub fn get_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
pub fn put_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
