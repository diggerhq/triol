//! Running a service over Mach. `Mach` is the narrow set of traps the runtime needs
//! (F04's `mach_msg`, `mach_reply_port`, `mach_port_deallocate`, `mach_port_mod_refs`);
//! in the guest it is `svc #0x80` with a negative x16, in host tests F04's trap layer.
use crate::bootstrap::Server;
use crate::codec::*;
use crate::wire::*;

pub trait Mach {
    /// `mach_msg` on `buf` (send from its start, receive into it). Returns the
    /// `mach_msg_return_t`.
    fn msg(
        &mut self,
        buf: &mut [u8],
        option: u32,
        send_size: u32,
        rcv_size: u32,
        rcv_name: u32,
        timeout: u32,
    ) -> u32;
    /// `mach_reply_port`: a new receive right, or PORT_NULL.
    fn reply_port(&mut self) -> u32;
    fn deallocate(&mut self, name: u32) -> u32;
    fn mod_refs(&mut self, name: u32, right: u32, delta: i32) -> u32;
}

/// Give up rights this task received: receive rights by mod_refs, the rest by deallocate.
pub fn release<M: Mach>(m: &mut M, rights: &[Carried]) {
    for c in rights.iter().filter(|c| c.held()) {
        if c.ty == PORT_RECEIVE {
            m.mod_refs(c.name, RIGHT_RECEIVE, -1);
        } else {
            m.deallocate(c.name);
        }
    }
}

/// What one `serve_one` call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Served {
    /// Nothing queued.
    Idle,
    /// A reply went out with this RetCode (0 for a successful port reply).
    Replied { id: i32, code: i32 },
    /// No usable reply right; every received right was released.
    Dropped { id: i32 },
    /// The reply could not be delivered (`mach_msg_return_t`); its right was released.
    Undelivered { id: i32, kr: u32 },
    /// The receive itself failed.
    Failed(u32),
}

fn send<M: Mach>(m: &mut M, out: &mut [u8; MAX_MSG], len: usize) -> u32 {
    // Never block the server on a client's full queue.
    m.msg(out, SEND_MSG | SEND_TIMEOUT, len as u32, 0, PORT_NULL, 0)
}

fn code_of(out: &[u8]) -> i32 {
    if u32_at(out, 0).unwrap_or(0) & BITS_COMPLEX != 0 {
        0
    } else {
        u32_at(out, HEADER_SIZE + 8).unwrap_or(0) as i32
    }
}

/// Receive at most one request on the server's bootstrap port without blocking, answer
/// it, and release every right it carried that the reply did not consume.
pub fn serve_one<M: Mach>(m: &mut M, s: &mut Server) -> Served {
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let kr = m.msg(
        &mut buf,
        RCV_MSG | RCV_TIMEOUT,
        0,
        (MAX_MSG + TRAILER_SIZE) as u32,
        s.bootstrap(),
        0,
    );
    if kr == RCV_TIMED_OUT {
        return Served::Idle;
    }
    if kr != MSG_SUCCESS {
        return Served::Failed(kr);
    }
    let req = Request::parse(&buf);
    let id = req.id;
    let mut out = [0u8; MAX_MSG];
    let o = s.handle(&buf, &mut out);
    if o.reply == 0 {
        release(m, o.release.as_slice());
        return Served::Dropped { id };
    }
    let mut len = o.reply;
    if let Commit::LookUp(n) = o.commit {
        // No dead-name notifications yet (F04b): ask whether our send right is now a
        // dead name (mod_refs with delta 0 only checks the right type).
        if m.mod_refs(s.port(n), RIGHT_DEAD_NAME, 0) == KERN_SUCCESS as u32 {
            m.deallocate(s.port(n));
            s.forget(n);
            len = error_reply(&mut out, &req, BOOTSTRAP_UNKNOWN_SERVICE);
        }
    }
    let kr = send(m, &mut out, len);
    release(m, o.release.as_slice());
    if kr != MSG_SUCCESS {
        // The kernel rolled the send back: we still hold the reply right.
        release(m, &[req.reply]);
        return Served::Undelivered { id, kr };
    }
    s.commit(o.commit);
    Served::Replied {
        id,
        code: code_of(&out[..len]),
    }
}

/// Serve until the queue is empty. Returns how many messages were taken.
pub fn serve_all<M: Mach>(m: &mut M, s: &mut Server) -> usize {
    let mut n = 0;
    while !matches!(serve_one(m, s), Served::Idle | Served::Failed(_)) {
        n += 1;
    }
    n
}

/// Create a port for `name` and declare it: the server keeps its receive right and a
/// send right under one name. The send right is made by sending the port to itself
/// (`mach_port_insert_right` is a task-port MIG routine this model does not have yet).
pub fn add_service<M: Mach>(m: &mut M, s: &mut Server, name: &[u8]) -> Result<u8, i32> {
    let port = m.reply_port();
    if port == PORT_NULL {
        return Err(BOOTSTRAP_NO_MEMORY);
    }
    let mut b = [0u8; MAX_MSG + TRAILER_SIZE];
    let size = HEADER_SIZE + 4 + DESC_SIZE;
    let words = [
        u32::from(MAKE_SEND) | BITS_COMPLEX,
        size as u32,
        port,
        PORT_NULL,
        PORT_NULL,
        0,
        1,
        port,
        0,
        u32::from(MAKE_SEND) << 16,
    ];
    for (i, w) in words.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let kr = m.msg(
        &mut b,
        SEND_MSG | RCV_MSG | SEND_TIMEOUT | RCV_TIMEOUT,
        size as u32,
        (MAX_MSG + TRAILER_SIZE) as u32,
        port,
        0,
    );
    let got = Request::parse(&b);
    let ok = kr == MSG_SUCCESS
        && got.ndesc == 1
        && got.desc[0]
            == (Carried {
                name: port,
                ty: PORT_SEND,
            });
    let declared = if ok {
        s.declare(name, port)
    } else {
        Err(MIG_TYPE_ERROR)
    };
    if declared.is_err() {
        if kr == MSG_SUCCESS {
            release(m, got.desc_rights().as_slice());
        }
        m.mod_refs(port, RIGHT_RECEIVE, -1);
    }
    declared
}

/// Drop every right the server holds: each service's send right and, if nobody checked
/// in, its receive right; then the bootstrap port itself.
pub fn shutdown<M: Mach>(m: &mut M, s: &mut Server) {
    for n in 0..crate::bootstrap::MAX_SERVICES as u8 {
        if s.port(n) == PORT_NULL {
            continue;
        }
        if !s.active(n) {
            m.mod_refs(s.port(n), RIGHT_RECEIVE, -1);
        }
        m.deallocate(s.port(n));
        s.forget(n);
    }
    m.mod_refs(s.bootstrap(), RIGHT_RECEIVE, -1);
}
