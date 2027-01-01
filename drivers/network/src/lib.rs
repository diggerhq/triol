//! F10: isolated networking for Tirol, off by default.
//!
//! - [`policy`]: what may be reached. [`Policy::default`] is disabled: every socket call
//!   fails with [`NetError::NetDown`] and nothing is transmitted.
//! - [`loopback`]: stream sockets on 127.0.0.0/8 (bind, listen, connect, accept, send,
//!   recv, shutdown, close) with bounded buffers and tick-based timeouts.
//! - [`wire`], [`seg`]: Ethernet, ARP, IPv4 and UDP for one isolated segment, with the policy
//!   checked before any frame leaves.
//! - [`dns`]: DNS wire format (RFC 1035) and a resolver that asks only fixture servers.
//! - [`virtio_net`]: a bounded, polled virtio-net driver over virtio-mmio version 2.
//! - [`fixture`] (feature `fixtures`, test configuration): fixture hosts for the segment.
//!
//! The library is `no_std` and host-tested. `src/main.rs` is a private QEMU harness.
#![cfg_attr(not(test), no_std)]

pub mod addr;
pub mod dns;
pub mod error;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixture;
pub mod loopback;
pub mod mmio;
pub mod policy;
pub mod seg;
pub mod virtio_net;
pub mod wire;

#[cfg(test)]
mod f03;

pub use addr::{Ipv4, SockAddr};
pub use error::NetError;
pub use policy::Policy;

/// A link that moves whole Ethernet frames. `virtio_net::VirtioNet` implements it; host
/// tests use in-memory wires.
pub trait Nic {
    /// The station address.
    fn mac(&self) -> [u8; 6];
    /// Send one frame (without the FCS). Blocks until the device has taken it.
    fn transmit(&mut self, frame: &[u8]) -> Result<(), NetError>;
    /// Copy one received frame into `buf`, if one is waiting. Returns its length.
    fn receive(&mut self, buf: &mut [u8]) -> Result<Option<usize>, NetError>;
}

/// The caller's view of time and of what else must run while a call waits.
///
/// Blocking segment calls loop: poll the link, check the deadline, call [`Env::idle`]. The
/// NIC is polled (no interrupts yet), so there is nothing to sleep on; the QEMU harness and
/// tests service the fixture hosts there. Loopback calls sleep with F03 (see `loopback`).
pub trait Env {
    /// Monotonic ticks (the harness uses milliseconds).
    fn now(&mut self) -> u64;
    /// Called once per wait iteration.
    fn idle(&mut self);
}

/// Lend a link to an endpoint without giving it up (the harness shows that a disabled
/// policy builds nothing and sends nothing, then keeps using the same device).
impl<N: Nic + ?Sized> Nic for &mut N {
    fn mac(&self) -> [u8; 6] {
        (**self).mac()
    }
    fn transmit(&mut self, frame: &[u8]) -> Result<(), NetError> {
        (**self).transmit(frame)
    }
    fn receive(&mut self, buf: &mut [u8]) -> Result<Option<usize>, NetError> {
        (**self).receive(buf)
    }
}
