//! Mach framing for XPC messages. Header (24 bytes), then, when ports travel, the
//! descriptor count and one 12-byte port descriptor per right, then the payload, as
//! Darling's `finalizeWithRemotePort:` lays it out. Sends never block (a full peer
//! queue is an error, not a hang); receives poll.
use crate::codec::{InPorts, OutPort};
use alloc::vec;
use alloc::vec::Vec;
use tirol_mig::codec::{Carried, Request};
use tirol_mig::port::Mach;
use tirol_mig::wire::*;

/// Receive buffer: F04 messages are at most 340 bytes with the trailer; this leaves room.
pub const RCV_BUF: usize = 2048;

/// Build and send one message. `local`/`local_disp` is the reply right (0 for none).
#[allow(clippy::too_many_arguments)]
pub fn send<M: Mach>(
    m: &mut M,
    remote: u32,
    remote_disp: u8,
    local: u32,
    local_disp: u8,
    id: i32,
    payload: &[u8],
    ports: &[OutPort],
) -> u32 {
    let mut b = frame(remote, remote_disp, local, local_disp, id, payload, ports);
    let n = b.len() as u32;
    m.msg(&mut b, SEND_MSG | SEND_TIMEOUT, n, 0, PORT_NULL, 0)
}

/// The message bytes (exposed for the wire vectors).
pub fn frame(
    remote: u32,
    remote_disp: u8,
    local: u32,
    local_disp: u8,
    id: i32,
    payload: &[u8],
    ports: &[OutPort],
) -> Vec<u8> {
    let complex = !ports.is_empty();
    let size = HEADER_SIZE
        + if complex {
            4 + DESC_SIZE * ports.len()
        } else {
            0
        }
        + payload.len();
    let mut b = vec![0u8; size];
    let bits = u32::from(remote_disp)
        | (u32::from(local_disp) << 8)
        | if complex { BITS_COMPLEX } else { 0 };
    let head = [bits, size as u32, remote, local, 0, id as u32];
    for (i, w) in head.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let mut off = HEADER_SIZE;
    if complex {
        b[off..off + 4].copy_from_slice(&(ports.len() as u32).to_le_bytes());
        off += 4;
        for p in ports {
            b[off..off + 4].copy_from_slice(&p.name.to_le_bytes());
            // +8: pad:16, disposition:8, type:8 (MACH_MSG_PORT_DESCRIPTOR = 0)
            b[off + 8..off + 12].copy_from_slice(&(u32::from(p.disp) << 16).to_le_bytes());
            off += DESC_SIZE;
        }
    }
    b[off..].copy_from_slice(payload);
    b
}

/// A received message with the rights it put in this task's space.
#[derive(Debug, Clone)]
pub struct Received {
    pub id: i32,
    /// Reply right from the header (send-once for a request expecting a reply).
    pub reply: Carried,
    pub ports: InPorts,
    pub payload: Vec<u8>,
    /// Framing was usable (size, descriptor count and types).
    pub ok: bool,
}

impl Received {
    /// Every right this message gave us.
    pub fn rights(&self) -> Vec<(u32, u8)> {
        let mut v = self.ports.all();
        if self.reply.held() {
            v.push((self.reply.name, self.reply.ty));
        }
        v
    }
}

/// Poll `port` once. `Err(kr)` carries the receive error (`RCV_TIMED_OUT` when empty).
pub fn recv<M: Mach>(m: &mut M, port: u32) -> Result<Received, u32> {
    let mut b = vec![0u8; RCV_BUF];
    let kr = m.msg(&mut b, RCV_MSG | RCV_TIMEOUT, 0, RCV_BUF as u32, port, 0);
    if kr != MSG_SUCCESS {
        return Err(kr);
    }
    let r = Request::parse(&b);
    let mut ports = InPorts::default();
    let mut ok = r.ok;
    for d in &r.desc[..r.ndesc as usize] {
        // A descriptor of another kind (type byte != port) parses as ty 0: not usable.
        if d.name != PORT_NULL && !ports.push(d.name, d.ty) {
            ok = false;
        }
    }
    Ok(Received {
        id: r.id,
        reply: r.reply,
        ports,
        payload: r.body.to_vec(),
        ok,
    })
}

/// Give back rights: receive rights by mod_refs, the rest by deallocate.
pub fn release<M: Mach>(m: &mut M, rights: &[(u32, u8)]) {
    for &(name, ty) in rights {
        if name == PORT_NULL || name == PORT_DEAD {
            continue;
        }
        if ty == PORT_RECEIVE {
            m.mod_refs(name, RIGHT_RECEIVE, -1);
        } else {
            m.deallocate(name);
        }
    }
}

/// True when `name` is a dead name (its receive right is gone). F04 has no dead-name
/// notifications, so death is found by asking (as F05's bootstrap server does).
pub fn is_dead<M: Mach>(m: &mut M, name: u32) -> bool {
    m.mod_refs(name, RIGHT_DEAD_NAME, 0) == KERN_SUCCESS as u32
}

/// A new port with its receive right and one send right under one name. The send right
/// is made by sending the port to itself (no `mach_port_insert_right` yet), as F05's
/// `add_service` does.
pub fn port_with_send<M: Mach>(m: &mut M) -> Option<u32> {
    let port = m.reply_port();
    if port == PORT_NULL {
        return None;
    }
    let ports = [OutPort {
        name: port,
        disp: MAKE_SEND,
    }];
    let kr = send(m, port, MAKE_SEND, PORT_NULL, 0, 0, &[], &ports);
    let got = if kr == MSG_SUCCESS {
        recv(m, port).ok()
    } else {
        None
    };
    match got {
        Some(r) if r.ok && r.ports.all() == [(port, PORT_SEND)] => Some(port),
        other => {
            if let Some(r) = other {
                release(m, &r.rights());
            }
            m.mod_refs(port, RIGHT_RECEIVE, -1);
            None
        }
    }
}
