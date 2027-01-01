//! What a server needs besides the four Mach traps, and the shared receive step.
use crate::mig::release_one;
use crate::wire::RCV_BUF;
use tirol_mig::codec::Request;
use tirol_mig::port::Mach;
use tirol_mig::wire::{MSG_SUCCESS, PORT_NULL, RCV_MSG, RCV_TIMED_OUT, RCV_TIMEOUT};

pub trait Host: Mach {
    /// The sender's pid from the audit trailer of the message just received on `port`.
    /// F04 has no audit trailer: in host tests this is a stub that stamps each message
    /// as the kernel would (README, Stubs). `None` when unknown.
    fn sender(&mut self, port: u32) -> Option<u32>;
    /// An entry point this server does not implement was used: `T0 UNSUPPORTED <what>`.
    fn unsupported(&mut self, what: &str);
}

/// One received request.
pub enum Got {
    /// Nothing queued.
    Idle,
    /// The receive failed with this `mach_msg_return_t`.
    Failed(u32),
    /// A message from `pid`, in the buffer.
    Msg(u32),
}

/// Receive at most one message on `port` without blocking. A message without a known
/// sender is released and reported as `Failed(0)`.
pub fn receive<H: Host>(h: &mut H, port: u32, buf: &mut [u8; RCV_BUF]) -> Got {
    let kr = h.msg(buf, RCV_MSG | RCV_TIMEOUT, 0, RCV_BUF as u32, port, 0);
    if kr == RCV_TIMED_OUT {
        return Got::Idle;
    }
    if kr != MSG_SUCCESS {
        return Got::Failed(kr);
    }
    match h.sender(port) {
        Some(pid) => Got::Msg(pid),
        None => {
            let r = Request::parse(buf);
            release_all(h, &r);
            Got::Failed(0)
        }
    }
}

/// Release every right a request carried.
pub fn release_all<M: Mach>(m: &mut M, r: &Request) {
    for c in r.rights().as_slice() {
        release_one(m, *c);
    }
}

/// `true` when `id` names a `routine` that was sent with a usable reply right.
pub fn wants_reply(r: &Request) -> bool {
    r.can_reply() && r.reply.name != PORT_NULL
}
