//! First service: bootstrap name check-in and look-up (launchd `job` subsystem 400,
//! routines `check_in2` 402 and `look_up2` 404; see `wire`).
//!
//! The server holds, for each declared service, the receive right (until a task checks
//! in) and one send right, under the same name. `handle` is pure: it validates the
//! request and its rights, then says what to reply, what to release and what to commit.
//! Every received right is either consumed by the reply or returned for release.
use crate::codec::*;
use crate::port::{release, Mach};
use crate::wire::*;

pub const MAX_SERVICES: usize = 8;

#[derive(Debug, Clone, Copy)]
struct Svc {
    name: [u8; NAME_LEN],
    len: u8,
    port: u32,
    live: bool,
    active: bool,
}

const SVC0: Svc = Svc {
    name: [0; NAME_LEN],
    len: 0,
    port: PORT_NULL,
    live: false,
    active: false,
};

pub struct Server {
    bootstrap: u32,
    svcs: [Svc; MAX_SERVICES],
}

/// A valid service name: 1..=127 bytes, no NUL.
fn valid_name(name: &[u8]) -> bool {
    !name.is_empty() && name.len() < NAME_LEN && !name.contains(&0)
}

/// The bytes of a `c_string[128]` before its NUL; None if unterminated.
fn c_string(b: &[u8]) -> Option<&[u8]> {
    b.iter().position(|&c| c == 0).map(|n| &b[..n])
}

impl Server {
    /// A server receiving on `bootstrap` (a receive right in the server's space).
    pub const fn new(bootstrap: u32) -> Self {
        Server {
            bootstrap,
            svcs: [SVC0; MAX_SERVICES],
        }
    }

    pub fn bootstrap(&self) -> u32 {
        self.bootstrap
    }

    /// Declare a service whose receive and send rights the server holds as `port`.
    pub fn declare(&mut self, name: &[u8], port: u32) -> Result<u8, i32> {
        if !valid_name(name) {
            return Err(MIG_BAD_ARGUMENTS);
        }
        if self.find(name).is_some() {
            return Err(BOOTSTRAP_SERVICE_ACTIVE);
        }
        let i = self
            .svcs
            .iter()
            .position(|s| !s.live)
            .ok_or(BOOTSTRAP_NO_MEMORY)?;
        let s = &mut self.svcs[i];
        *s = SVC0;
        s.name[..name.len()].copy_from_slice(name);
        s.len = name.len() as u8;
        s.port = port;
        s.live = true;
        Ok(i as u8)
    }

    fn find(&self, name: &[u8]) -> Option<u8> {
        self.svcs
            .iter()
            .position(|s| s.live && &s.name[..s.len as usize] == name)
            .map(|i| i as u8)
    }

    pub fn port(&self, n: u8) -> u32 {
        self.svcs[n as usize].port
    }
    pub fn active(&self, n: u8) -> bool {
        self.svcs[n as usize].active
    }
    pub fn live(&self) -> usize {
        self.svcs.iter().filter(|s| s.live).count()
    }

    /// Apply a handler's commit once its reply was delivered.
    pub fn commit(&mut self, c: Commit) {
        if let Commit::CheckIn(n) = c {
            self.svcs[n as usize].active = true;
        }
    }

    /// The service's port died (its receiver went away): the name is gone.
    pub fn forget(&mut self, n: u8) {
        self.svcs[n as usize] = SVC0;
    }

    /// Decide the reply to one received message `b` (msgh_size bytes plus trailer).
    pub fn handle(&self, b: &[u8], out: &mut [u8; MAX_MSG]) -> Outcome {
        let req = Request::parse(b);
        // No reply right: nothing can be answered (MIG_NO_REPLY); release everything.
        if !req.ok || !req.can_reply() {
            return Outcome {
                reply: 0,
                release: req.rights(),
                commit: Commit::None,
            };
        }
        let (code, commit) = self.route(&req, out);
        let reply = match commit {
            Commit::None => error_reply(out, &req, code),
            _ => out_len(out),
        };
        Outcome {
            reply,
            release: req.desc_rights(),
            commit,
        }
    }

    /// Returns (error code, None) or (_, commit) with the success reply already in `out`.
    fn route(&self, req: &Request, out: &mut [u8; MAX_MSG]) -> (i32, Commit) {
        // Rights first: the message must arrive on our bootstrap port over a send right.
        if req.local != self.bootstrap || req.local_ty != PORT_SEND {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        }
        let want = match req.id {
            CHECK_IN2 => CHECK_IN2_REQ,
            LOOK_UP2 => LOOK_UP2_REQ,
            _ => return (MIG_BAD_ID, Commit::None),
        };
        // Both routines take no port arguments: a complex request is a type error.
        if req.complex || HEADER_SIZE + req.body.len() != want {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        }
        let mut rd = Reader::new(req.body);
        if !rd.ndr() {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        }
        let Some(name) = rd.take(NAME_LEN).and_then(c_string) else {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        };
        if req.id == CHECK_IN2 {
            let flags = rd.u64();
            if flags != Some(0) || !rd.done() {
                return (MIG_BAD_ARGUMENTS, Commit::None);
            }
            let Some(n) = self.find(name) else {
                return (BOOTSTRAP_UNKNOWN_SERVICE, Commit::None);
            };
            if self.svcs[n as usize].active {
                return (BOOTSTRAP_SERVICE_ACTIVE, Commit::None);
            }
            let mut tail = [0u8; 8 + UUID_LEN];
            tail[..8].copy_from_slice(&NDR);
            port_reply(out, req, self.port(n), MOVE_RECEIVE, &tail);
            return (0, Commit::CheckIn(n));
        }
        let (Some(pid), Some(instance), Some(flags)) = (rd.u32(), rd.take(UUID_LEN), rd.u64())
        else {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        };
        if !rd.done() || flags != 0 {
            return (MIG_BAD_ARGUMENTS, Commit::None);
        }
        // Per-pid look-up needs privileges this model has no way to check.
        if pid != 0 {
            return (BOOTSTRAP_NOT_PRIVILEGED, Commit::None);
        }
        // No per-instance services.
        if instance.iter().any(|&c| c != 0) {
            return (BOOTSTRAP_UNKNOWN_SERVICE, Commit::None);
        }
        let Some(n) = self.find(name) else {
            return (BOOTSTRAP_UNKNOWN_SERVICE, Commit::None);
        };
        port_reply(out, req, self.port(n), COPY_SEND, &[]);
        (0, Commit::LookUp(n))
    }
}

fn out_len(out: &[u8]) -> usize {
    u32_at(out, 4).unwrap_or(0) as usize
}

// ---------- client side (request encoding and reply checking) ----------

fn name_field(name: &[u8]) -> Option<[u8; NAME_LEN]> {
    if !valid_name(name) {
        return None;
    }
    let mut f = [0u8; NAME_LEN];
    f[..name.len()].copy_from_slice(name);
    Some(f)
}

/// Encode a check_in2 request. Returns its length, or None for an invalid name.
pub fn encode_check_in(out: &mut [u8], bootstrap: u32, reply: u32, name: &[u8]) -> Option<usize> {
    let mut body = [0u8; CHECK_IN2_REQ - HEADER_SIZE];
    body[..8].copy_from_slice(&NDR);
    body[8..8 + NAME_LEN].copy_from_slice(&name_field(name)?);
    Some(request(out, bootstrap, reply, CHECK_IN2, &body))
}

/// Encode a look_up2 request. Returns its length, or None for an invalid name.
pub fn encode_look_up(
    out: &mut [u8],
    bootstrap: u32,
    reply: u32,
    name: &[u8],
    pid: u32,
    instance: [u8; UUID_LEN],
    flags: u64,
) -> Option<usize> {
    let mut body = [0u8; LOOK_UP2_REQ - HEADER_SIZE];
    body[..8].copy_from_slice(&NDR);
    let mut o = 8;
    body[o..o + NAME_LEN].copy_from_slice(&name_field(name)?);
    o += NAME_LEN;
    body[o..o + 4].copy_from_slice(&pid.to_le_bytes());
    o += 4;
    body[o..o + UUID_LEN].copy_from_slice(&instance);
    o += UUID_LEN;
    body[o..o + 8].copy_from_slice(&flags.to_le_bytes());
    Some(request(out, bootstrap, reply, LOOK_UP2, &body))
}

fn rpc<M: Mach>(
    m: &mut M,
    buf: &mut [u8; MAX_MSG + TRAILER_SIZE],
    len: usize,
    reply: u32,
    id: i32,
    want: u8,
    tail: usize,
) -> Result<u32, i32> {
    let cap = buf.len() as u32;
    let kr = m.msg(buf, SEND_MSG | RCV_MSG, len as u32, cap, reply, 0);
    if kr != MSG_SUCCESS {
        return Err(kr as i32);
    }
    match parse_reply(&buf[..], id, want, tail) {
        (Ok(Reply::Port(c)), _) => Ok(c.name),
        (Ok(Reply::Error(code)), r) | (Err(code), r) => {
            release(m, r.as_slice());
            Err(code)
        }
    }
}

/// `bootstrap_check_in`: returns the service's receive right. `reply` is the caller's
/// reply port (a receive right, as `mig_get_reply_port` keeps).
pub fn check_in<M: Mach>(m: &mut M, bootstrap: u32, reply: u32, name: &[u8]) -> Result<u32, i32> {
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let len = encode_check_in(&mut buf, bootstrap, reply, name).ok_or(MIG_BAD_ARGUMENTS)?;
    rpc(
        m,
        &mut buf,
        len,
        reply,
        CHECK_IN2,
        PORT_RECEIVE,
        8 + UUID_LEN,
    )
}

/// `bootstrap_look_up`: returns a send right to the service.
pub fn look_up<M: Mach>(m: &mut M, bootstrap: u32, reply: u32, name: &[u8]) -> Result<u32, i32> {
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let len = encode_look_up(&mut buf, bootstrap, reply, name, 0, [0; UUID_LEN], 0)
        .ok_or(MIG_BAD_ARGUMENTS)?;
    rpc(m, &mut buf, len, reply, LOOK_UP2, PORT_SEND, 0)
}
