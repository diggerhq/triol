//! Tirol Hyper-V VMBus core for Arm64 (ticket AZ05).
//!
//! Layers: `hv` (hypercalls over SMCCC `hvc #0`, SynIC), `vmbus` (initiate-contact, channel
//! offers, GPADLs, open/close, channel I/O), `ring` (ring buffers). The kernel supplies a
//! `Platform` (hvc, page allocation) and a `Discovery` (what ACPI said about VMBus).
//! Host tests drive the same code against an independent host model in `tests/model`.
#![cfg_attr(not(test), no_std)]

pub mod abi;
pub mod hv;
pub mod mem;
pub mod ring;
pub mod vmbus;

pub use mem::{Platform, Region};
pub use ring::RingError;
pub use vmbus::{Channel, Class, Msg, Offer, Vmbus};

/// Bound on every poll loop (messages, post retries). No loop in the driver is unbounded.
pub const POLL_LIMIT: u32 = 1_000_000;

/// What the kernel learned about VMBus from firmware.
///
/// STUB (AZ03): until kernel/acpi lands, callers fill this by hand. On Azure Arm64 the
/// VMBus ACPI device (`VMBUS` / `ACPI0004` parent) gives the interrupt (a PPI) used for the
/// VMBus SINT and the MMIO ranges for synthetic devices.
#[derive(Clone, Copy, Debug)]
pub struct Discovery {
    /// GIC INTID to program as the VMBus SINT vector.
    pub vmbus_intid: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The SMCCC vendor UID is not Hyper-V's (or the query is not supported).
    NotHyperV,
    Hypercall {
        code: u16,
        status: u16,
    },
    NoMemory,
    Timeout(&'static str),
    /// The host accepted none of the protocol versions offered.
    VersionRejected,
    /// A SynIC message whose type is not VMBus.
    UnknownHvMessage(u32),
    /// A VMBus channel message type outside the protocol.
    UnknownChannelMessage(u32),
    BadMessage(&'static str),
    TooManyOffers,
    OfferNotFound,
    GpadlFailed(u32),
    OpenFailed(u32),
    Ring(RingError),
    ChannelBroken(RingError),
    RingFull,
    BufferTooSmall(usize),
    /// A caller argument the driver refuses before touching the ring.
    BadArgument(&'static str),
    /// A protocol entry point this ticket does not implement; the harness reports it as
    /// `T0 UNSUPPORTED vmbus <what>`.
    Unsupported(&'static str),
}

impl Error {
    /// Short name for `T0` lines, `[0-9a-z_]{1,32}`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotHyperV => "hyperv_absent",
            Error::Hypercall { .. } => "hypercall_failed",
            Error::NoMemory => "no_memory",
            Error::Timeout(_) => "timeout",
            Error::VersionRejected => "version_rejected",
            Error::UnknownHvMessage(_) => "unknown_hv_message",
            Error::UnknownChannelMessage(_) => "unknown_channel_message",
            Error::BadMessage(_) => "bad_message",
            Error::TooManyOffers => "too_many_offers",
            Error::OfferNotFound => "offer_not_found",
            Error::GpadlFailed(_) => "gpadl_failed",
            Error::OpenFailed(_) => "open_failed",
            Error::BadArgument(_) => "bad_argument",
            Error::Ring(_) => "ring_corrupt",
            Error::ChannelBroken(_) => "channel_broken",
            Error::RingFull => "ring_full",
            Error::BufferTooSmall(_) => "buffer_too_small",
            Error::Unsupported(w) => w,
        }
    }
}

/// Format a wire-order GUID as text (first three fields little-endian on the wire).
pub fn fmt_guid(g: &[u8; 16], f: &mut dyn core::fmt::Write) -> core::fmt::Result {
    write!(
        f,
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-",
        g[3], g[2], g[1], g[0], g[5], g[4], g[7], g[6], g[8], g[9]
    )?;
    for b in &g[10..] {
        write!(f, "{b:02x}")?;
    }
    Ok(())
}
