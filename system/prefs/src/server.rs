//! Serving the protocol over Mach: receive one request on the service port, answer it,
//! then deliver owed change notices. Rights: the request's reply right is consumed by
//! the reply (or released); an OBSERVE port right is kept by the daemon until the
//! observer dies or the daemon shuts down; every other right is released.
use crate::fs::Fs;
use crate::plist;
use crate::proto::*;
use crate::store::{Notice, Prefs};
use alloc::vec::Vec;
use tirol_mig::codec::Request;
use tirol_mig::port::{release, Mach};
use tirol_mig::wire::*;

/// What one `serve_one` call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Served {
    Idle,
    Replied {
        id: i32,
        code: i32,
    },
    /// No usable reply right; every carried right was released.
    Dropped {
        id: i32,
    },
    /// The reply could not be queued; its right was released.
    Undelivered {
        id: i32,
        kr: u32,
    },
    Failed(u32),
}

fn header(out: &mut Vec<u8>, bits: u32, remote: u32, local: u32, id: i32) {
    for w in [bits, 0, remote, local, 0, id as u32] {
        out.extend_from_slice(&w.to_le_bytes());
    }
}

/// Pad to 4 (Mach sizes are 4-aligned) and fill in msgh_size.
fn set_size(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let n = out.len() as u32;
    out[4..8].copy_from_slice(&n.to_le_bytes());
}

/// Handle a parsed request. Returns (RetCode, out arguments, whether the descriptor
/// right was kept by the daemon).
fn handle<F: Fs>(req: &Request, p: &mut Prefs<F>) -> (Status, Vec<u8>, bool) {
    let mut out = W::default();
    let mut r = R::new(req.body);
    let bad = (Status::BadArguments, Vec::new(), false);
    if !r.ndr() {
        return bad;
    }
    if req.id == OBSERVE {
        if !req.complex || req.ndesc != 1 || req.desc[0].ty != PORT_SEND {
            return bad;
        }
    } else if req.complex {
        return bad;
    }
    let Some(d) = r.domain() else {
        return bad;
    };
    let st = match req.id {
        READ => {
            let Some(off) = r.u32() else { return bad };
            if !r.done() {
                return bad;
            }
            match p.snapshot(&d) {
                Ok((gen, bytes)) => {
                    let off = off as usize;
                    if off > bytes.len() {
                        return bad;
                    }
                    let chunk = &bytes[off..bytes.len().min(off + CHUNK)];
                    out.u64(gen)
                        .u32(bytes.len() as u32)
                        .u32(chunk.len() as u32)
                        .bytes(chunk);
                    Status::Ok
                }
                Err(s) => s,
            }
        }
        SET => {
            let (Some(key), Some(op), Some(n)) = (r.key(), r.u8(), r.u16()) else {
                return bad;
            };
            let Some(raw) = r.take(n as usize) else {
                return bad;
            };
            if !r.done() {
                return bad;
            }
            let v = match (op, n) {
                (0, 0) => None,
                (1, _) => match plist::decode(raw) {
                    Ok(v) => Some(v),
                    Err(_) => return bad,
                },
                _ => return bad,
            };
            match p.set(&d, key, v) {
                Ok(gen) => {
                    out.u64(gen);
                    Status::Ok
                }
                Err(s) => s,
            }
        }
        SYNC => {
            if !r.done() {
                return bad;
            }
            match p.sync(&d) {
                Ok(gen) => {
                    out.u64(gen);
                    Status::Ok
                }
                Err(s) => s,
            }
        }
        OBSERVE => {
            if !r.done() {
                return bad;
            }
            return match p.observe(&d, req.desc[0].name) {
                // Kept as the registration's reference.
                Ok(true) => (Status::Ok, Vec::new(), true),
                // Same port already registered: not kept (the caller drops the extra ref).
                Ok(false) => (Status::Ok, Vec::new(), false),
                Err(s) => (s, Vec::new(), false),
            };
        }
        _ => Status::BadId,
    };
    (st, out.0, false)
}

/// Guest adapter must record T0 UNSUPPORTED with its launch number even if the
/// caller handles MIG_BAD_ID. The host harness captures this obligation.
pub trait Runtime: Mach {
    fn unsupported(&mut self, what: &'static str);
}

/// Receive at most one request on `svc` without blocking and answer it, then deliver
/// owed notices.
pub fn serve_one<M: Runtime, F: Fs>(m: &mut M, svc: u32, p: &mut Prefs<F>) -> Served {
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let kr = m.msg(
        &mut buf,
        RCV_MSG | RCV_TIMEOUT,
        0,
        (MAX_MSG + TRAILER_SIZE) as u32,
        svc,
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
    if !req.can_reply() {
        release(m, req.rights().as_slice());
        notify(m, p);
        return Served::Dropped { id };
    }
    let (st, args, kept) = if req.ok {
        // Unknown ids are refused before their body is looked at.
        if !matches!(id, READ | SET | SYNC | OBSERVE) {
            m.unsupported("prefs_rpc");
            (Status::BadId, Vec::new(), false)
        } else {
            handle(&req, p)
        }
    } else {
        (Status::BadArguments, Vec::new(), false)
    };
    if !kept {
        release(m, req.desc_rights().as_slice());
    }
    let mut out = Vec::with_capacity(MAX_MSG);
    header(
        &mut out,
        u32::from(req.reply.ty),
        req.reply.name,
        PORT_NULL,
        id.wrapping_add(REPLY_ID_DELTA),
    );
    out.extend_from_slice(&NDR);
    out.extend_from_slice(&(st.code() as u32).to_le_bytes());
    if st == Status::Ok {
        out.extend_from_slice(&args);
    }
    set_size(&mut out);
    let len = out.len() as u32;
    let kr = m.msg(&mut out, SEND_MSG | SEND_TIMEOUT, len, 0, PORT_NULL, 0);
    let served = if kr != MSG_SUCCESS {
        release(m, &[req.reply]);
        Served::Undelivered { id, kr }
    } else {
        Served::Replied {
            id,
            code: st.code(),
        }
    };
    notify(m, p);
    served
}

/// Encode a NOTICE to `n.port`.
pub fn notice(n: &Notice) -> Vec<u8> {
    let mut out = Vec::with_capacity(MAX_MSG);
    header(&mut out, u32::from(COPY_SEND), n.port, PORT_NULL, NOTICE);
    let mut w = W::ndr();
    w.u64(n.gen).domain(&n.domain);
    out.extend_from_slice(&w.finish(0).expect("domain fits"));
    set_size(&mut out);
    out
}

/// Send every owed notice without blocking. A dead observer is forgotten and its
/// name released; a full queue leaves the notice owed for the next round.
pub fn notify<M: Mach, F: Fs>(m: &mut M, p: &mut Prefs<F>) {
    for n in p.pending() {
        let mut out = notice(&n);
        let len = out.len() as u32;
        let kr = m.msg(&mut out, SEND_MSG | SEND_TIMEOUT, len, 0, PORT_NULL, 0);
        if kr == MSG_SUCCESS {
            p.delivered(&n);
        } else if kr == SEND_INVALID_DEST {
            for _ in 0..p.dead(n.port) {
                m.deallocate(n.port);
            }
        }
    }
}

/// Serve until the queue is empty. Returns how many messages were taken.
pub fn serve_all<M: Runtime, F: Fs>(m: &mut M, svc: u32, p: &mut Prefs<F>) -> usize {
    let mut n = 0;
    while !matches!(serve_one(m, svc, p), Served::Idle | Served::Failed(_)) {
        n += 1;
    }
    n
}

/// Release every observer right and the service's receive right.
pub fn shutdown<M: Mach, F: Fs>(m: &mut M, svc: u32, p: &mut Prefs<F>) {
    for port in p.observer_ports() {
        p.dead(port);
        m.deallocate(port);
    }
    m.mod_refs(svc, RIGHT_RECEIVE, -1);
}
