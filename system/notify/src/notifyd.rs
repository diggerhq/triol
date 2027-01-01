//! notifyd: the server behind libnotify's `notify_*` API, on the `notify_ipc` MIG
//! subsystem (1000).
//!
//! State: names (each with a name id, a 64-bit state value and its registrations) and
//! clients, keyed by (pid, token) as notifyd keys them by audit pid and client token.
//! A post marks every registration of the name changed; a mach-port registration gets an
//! empty message whose `msgh_id` is its token (libnotify `_internal_send`), unless it is
//! suspended, in which case posts coalesce into one delivery on resume. A post of a name
//! with no registrations delivers nothing and answers `NOTIFY_STATUS_NO_NID`.
//!
//! Behaviour follows libnotify 348.100.7 as read from its sources (facts only, see
//! `wire.rs`); the code is original.
use crate::host::{receive, release_all, Got, Host};
use crate::mig::*;
use crate::wire::*;
use alloc::format;
use alloc::vec::Vec;
use tirol_mig::codec::{Reader, Request};
use tirol_mig::wire::{
    COPY_SEND, HEADER_SIZE, MIG_BAD_ARGUMENTS, MIG_BAD_ID, PORT_NULL, PORT_SEND, SEND_INVALID_DEST,
};

pub const MAX_NAMES: usize = 64;
pub const MAX_CLIENTS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Check,
    /// A send right in notifyd's space.
    Port(u32),
}

#[derive(Debug, Clone)]
pub struct Client {
    pub pid: u32,
    pub token: i32,
    pub nid: u64,
    pub kind: Kind,
    pub suspend: u32,
    pub pending: bool,
    pub changed: bool,
}

#[derive(Debug, Clone)]
pub struct Name {
    pub name: Vec<u8>,
    pub nid: u64,
    pub state: u64,
    pub posts: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Registered {
        pid: u32,
        token: i32,
        nid: u64,
    },
    Rejected {
        pid: u32,
        token: i32,
        status: u32,
    },
    Posted {
        pid: u32,
        nid: u64,
        status: u32,
    },
    /// A port registration got its message.
    Delivered {
        pid: u32,
        token: i32,
    },
    /// The delivery failed (`mach_msg_return_t`); a dead port drops the registration.
    Undelivered {
        pid: u32,
        token: i32,
        kr: u32,
    },
    Cancelled {
        pid: u32,
        token: i32,
    },
    Unsupported(alloc::string::String),
}

pub struct Notifyd {
    /// The service port (receive right), checked in with launchd.
    pub port: u32,
    pub pid: u32,
    pub names: Vec<Name>,
    pub clients: Vec<Client>,
    next_nid: u64,
    pub events: Vec<Event>,
}

/// What a handler produced: the reply length (routines), and whether the request's
/// port descriptor is now owned by the server.
struct Resp {
    reply: usize,
    kept: bool,
}

const NONE: Resp = Resp {
    reply: 0,
    kept: false,
};

impl Notifyd {
    pub fn new(port: u32, pid: u32) -> Self {
        Notifyd {
            port,
            pid,
            names: Vec::new(),
            clients: Vec::new(),
            next_nid: 1,
            events: Vec::new(),
        }
    }

    fn name_of(&self, name: &[u8]) -> Option<usize> {
        self.names.iter().position(|n| n.name == name)
    }
    fn nid_idx(&self, nid: u64) -> Option<usize> {
        self.names.iter().position(|n| n.nid == nid)
    }
    fn client(&self, pid: u32, token: i32) -> Option<usize> {
        self.clients
            .iter()
            .position(|c| c.pid == pid && c.token == token)
    }

    /// Serve at most one request. Returns false when nothing was queued.
    pub fn serve_one<H: Host>(&mut self, h: &mut H) -> bool {
        let mut buf = [0u8; RCV_BUF];
        let pid = match receive(h, self.port, &mut buf) {
            Got::Idle => return false,
            Got::Failed(0) => return true,
            Got::Failed(_) => return false,
            Got::Msg(p) => p,
        };
        let r = Request::parse(&buf);
        if !r.ok {
            release_all(h, &r);
            return true;
        }
        let mut out = [0u8; MAX_SEND];
        let resp = self.dispatch(h, &r, pid, &mut out);
        let mut reply_used = false;
        if resp.reply > 0 && r.can_reply() {
            reply_used = send_now(h, &mut out, resp.reply) == 0;
        }
        if !reply_used {
            release_one(h, r.reply);
        }
        if !resp.kept {
            for d in r.desc_rights().as_slice() {
                release_one(h, *d);
            }
        }
        true
    }

    /// Serve until the queue is empty. Returns how many messages were taken.
    pub fn serve_all<H: Host>(&mut self, h: &mut H) -> usize {
        let mut n = 0;
        while self.serve_one(h) {
            n += 1;
        }
        n
    }

    fn dispatch<H: Host>(&mut self, h: &mut H, r: &Request, pid: u32, out: &mut [u8]) -> Resp {
        let slot = r.id.wrapping_sub(NOTIFY_SUBSYSTEM);
        let known = usize::try_from(slot)
            .ok()
            .and_then(|i| NOTIFY_ROUTINES.get(i))
            .and_then(|(n, _)| *n);
        let Some(routine) = known else {
            return self.refuse(h, r, out, &format!("notify_msgid_{}", r.id));
        };
        let mut rd = Reader::new(r.body);
        let parsed = if r.id == N_REGISTER_MACH_PORT_2 {
            r.complex && r.ndesc == 1 && rd.ndr()
        } else {
            !r.complex && rd.ndr()
        };
        if !parsed {
            return self.bad(r, out);
        }
        match r.id {
            N_CHECK => self.check(r, &mut rd, pid, out),
            N_GET_STATE => self.get_state(r, &mut rd, pid, out, false),
            N_GET_STATE_3 => self.get_state(r, &mut rd, pid, out, true),
            N_SUSPEND | N_RESUME => self.suspend(h, r, &mut rd, pid, out),
            N_SUSPEND_PID | N_RESUME_PID => self.suspend_pid(h, r, &mut rd, pid),
            N_POST_2 | N_POST_4 => self.post_name(h, r, &mut rd, pid, out),
            N_POST_3 => self.post_nid(h, &mut rd, pid),
            N_REGISTER_PLAIN_2 | N_REGISTER_CHECK_2 | N_REGISTER_MACH_PORT_2 => {
                self.register(r, &mut rd, pid, out)
            }
            N_CANCEL_2 => self.cancel(h, &mut rd, pid),
            N_GET_STATE_2 => self.get_state_nid(r, &mut rd, out),
            N_SET_STATE_2 => self.set_state_nid(&mut rd),
            N_SET_STATE_3 => self.set_state_token(r, &mut rd, pid, out),
            N_CHECKIN => self.checkin(r, &rd, out),
            _ => self.refuse(h, r, out, &format!("notify_{routine}")),
        }
    }

    /// Not implemented: `T0 UNSUPPORTED`, and `MIG_BAD_ID` if a reply is possible.
    fn refuse<H: Host>(&mut self, h: &mut H, r: &Request, out: &mut [u8], what: &str) -> Resp {
        h.unsupported(what);
        self.events.push(Event::Unsupported(what.into()));
        Resp {
            reply: error(out, r, MIG_BAD_ID),
            kept: false,
        }
    }

    fn bad(&mut self, r: &Request, out: &mut [u8]) -> Resp {
        Resp {
            reply: error(out, r, MIG_BAD_ARGUMENTS),
            kept: false,
        }
    }

    fn check(&mut self, r: &Request, rd: &mut Reader, pid: u32, out: &mut [u8]) -> Resp {
        let Some(token) = rd.u32().filter(|_| rd.done()) else {
            return self.bad(r, out);
        };
        let (check, status) = match self.client(pid, token as i32) {
            Some(i) => {
                let c = &mut self.clients[i];
                let was = c.changed;
                c.changed = false;
                (u32::from(was), NOTIFY_STATUS_OK)
            }
            None => (0, NOTIFY_STATUS_INVALID_TOKEN),
        };
        let mut w = reply(out, r);
        w.u32(check);
        w.u32(status);
        ok(finish(w))
    }

    fn get_state(
        &mut self,
        r: &Request,
        rd: &mut Reader,
        pid: u32,
        out: &mut [u8],
        with_nid: bool,
    ) -> Resp {
        let Some(token) = rd.u32().filter(|_| rd.done()) else {
            return self.bad(r, out);
        };
        let found = self
            .client(pid, token as i32)
            .and_then(|i| self.nid_idx(self.clients[i].nid));
        let (state, nid, status) = match found {
            Some(n) => (self.names[n].state, self.names[n].nid, NOTIFY_STATUS_OK),
            None => (0, NAME_ID_NONE, NOTIFY_STATUS_INVALID_TOKEN),
        };
        let mut w = reply(out, r);
        w.u64(state);
        if with_nid {
            w.u64(nid);
        }
        w.u32(status);
        ok(finish(w))
    }

    fn get_state_nid(&mut self, r: &Request, rd: &mut Reader, out: &mut [u8]) -> Resp {
        let Some(nid) = rd.u64().filter(|_| rd.done()) else {
            return self.bad(r, out);
        };
        let (state, status) = match self.nid_idx(nid) {
            Some(n) => (self.names[n].state, NOTIFY_STATUS_OK),
            None => (0, NOTIFY_STATUS_INVALID_NAME),
        };
        let mut w = reply(out, r);
        w.u64(state);
        w.u32(status);
        ok(finish(w))
    }

    fn set_state_nid(&mut self, rd: &mut Reader) -> Resp {
        if let (Some(nid), Some(state), Some(_root)) = (rd.u64(), rd.u64(), rd.u32()) {
            if rd.done() {
                if let Some(n) = self.nid_idx(nid) {
                    self.names[n].state = state;
                }
            }
        }
        NONE
    }

    fn set_state_token(&mut self, r: &Request, rd: &mut Reader, pid: u32, out: &mut [u8]) -> Resp {
        let (Some(token), Some(state), Some(_root)) = (rd.u32(), rd.u64(), rd.u32()) else {
            return self.bad(r, out);
        };
        if !rd.done() {
            return self.bad(r, out);
        }
        let found = self
            .client(pid, token as i32)
            .and_then(|i| self.nid_idx(self.clients[i].nid));
        let (nid, status) = match found {
            Some(n) => {
                self.names[n].state = state;
                (self.names[n].nid, NOTIFY_STATUS_OK)
            }
            None => (NAME_ID_NONE, NOTIFY_STATUS_INVALID_TOKEN),
        };
        let mut w = reply(out, r);
        w.u64(nid);
        w.u32(status);
        ok(finish(w))
    }

    fn checkin(&mut self, r: &Request, rd: &Reader, out: &mut [u8]) -> Resp {
        if !rd.done() {
            return self.bad(r, out);
        }
        let mut w = reply(out, r);
        w.u32(NOTIFY_IPC_VERSION);
        w.u32(self.pid);
        w.u32(NOTIFY_STATUS_OK);
        ok(finish(w))
    }

    fn register(&mut self, r: &Request, rd: &mut Reader, pid: u32, out: &mut [u8]) -> Resp {
        let (Some(name), Some(token)) = (read_cstr(rd, NOTIFY_NAME_MAX), rd.u32()) else {
            return self.bad(r, out);
        };
        let token = token as i32;
        if !rd.done() {
            return self.bad(r, out);
        }
        let kind = match r.id {
            N_REGISTER_PLAIN_2 => Kind::Plain,
            N_REGISTER_CHECK_2 => Kind::Check,
            _ => {
                let d = r.desc[0];
                if d.ty != PORT_SEND || !d.held() {
                    self.events.push(Event::Rejected {
                        pid,
                        token,
                        status: NOTIFY_STATUS_INVALID_PORT,
                    });
                    return NONE;
                }
                Kind::Port(d.name)
            }
        };
        let status = if name.is_empty() {
            NOTIFY_STATUS_INVALID_NAME
        } else if token == NOTIFY_TOKEN_INVALID || self.client(pid, token).is_some() {
            NOTIFY_STATUS_INVALID_TOKEN
        } else if self.clients.len() >= MAX_CLIENTS
            || (self.name_of(name).is_none() && self.names.len() >= MAX_NAMES)
        {
            NOTIFY_STATUS_FAILED
        } else {
            NOTIFY_STATUS_OK
        };
        let mut nid = NAME_ID_NONE;
        if status == NOTIFY_STATUS_OK {
            let n = match self.name_of(name) {
                Some(n) => n,
                None => {
                    self.names.push(Name {
                        name: name.to_vec(),
                        nid: self.next_nid,
                        state: 0,
                        posts: 0,
                    });
                    self.next_nid += 1;
                    self.names.len() - 1
                }
            };
            nid = self.names[n].nid;
            // notify.h: the first notify_check of a new token reports a change.
            self.clients.push(Client {
                pid,
                token,
                nid,
                kind,
                suspend: 0,
                pending: false,
                changed: true,
            });
            self.events.push(Event::Registered { pid, token, nid });
        } else {
            self.events.push(Event::Rejected { pid, token, status });
        }
        let kept = status == NOTIFY_STATUS_OK && matches!(kind, Kind::Port(_));
        if r.id == N_REGISTER_CHECK_2 {
            // No shared-memory slots (README): size 0, slot -1.
            let mut w = reply(out, r);
            w.u32(0);
            w.u32(u32::MAX);
            w.u64(nid);
            w.u32(status);
            return Resp {
                reply: finish(w).unwrap_or(0),
                kept,
            };
        }
        Resp { reply: 0, kept }
    }

    fn post_name<H: Host>(
        &mut self,
        h: &mut H,
        r: &Request,
        rd: &mut Reader,
        pid: u32,
        out: &mut [u8],
    ) -> Resp {
        let (Some(name), Some(_root)) = (read_cstr(rd, NOTIFY_NAME_MAX), rd.u32()) else {
            return self.bad(r, out);
        };
        if !rd.done() {
            return self.bad(r, out);
        }
        let (nid, status) = match self.name_of(name) {
            Some(n) => {
                let nid = self.names[n].nid;
                self.post(h, n);
                (nid, NOTIFY_STATUS_OK)
            }
            None => (NAME_ID_NONE, NOTIFY_STATUS_NO_NID),
        };
        self.events.push(Event::Posted { pid, nid, status });
        if r.id != N_POST_2 {
            return NONE;
        }
        let mut w = reply(out, r);
        w.u64(nid);
        w.u32(status);
        ok(finish(w))
    }

    fn post_nid<H: Host>(&mut self, h: &mut H, rd: &mut Reader, pid: u32) -> Resp {
        if let (Some(nid), Some(_root)) = (rd.u64(), rd.u32()) {
            if rd.done() {
                let status = match self.nid_idx(nid) {
                    Some(n) => {
                        self.post(h, n);
                        NOTIFY_STATUS_OK
                    }
                    None => NOTIFY_STATUS_NO_NID,
                };
                self.events.push(Event::Posted { pid, nid, status });
            }
        }
        NONE
    }

    /// Mark every registration of name `n` changed and deliver to port registrations.
    fn post<H: Host>(&mut self, h: &mut H, n: usize) {
        let nid = self.names[n].nid;
        self.names[n].posts += 1;
        let mut i = 0;
        while i < self.clients.len() {
            let c = &mut self.clients[i];
            if c.nid == nid {
                c.changed = true;
                if matches!(c.kind, Kind::Port(_)) {
                    if c.suspend > 0 {
                        c.pending = true;
                    } else if !self.deliver(h, i) {
                        continue; // registration removed; `i` now names the next one
                    }
                }
            }
            i += 1;
        }
    }

    /// Send client `i` its empty message. Returns false if the registration was dropped
    /// because its port is dead.
    fn deliver<H: Host>(&mut self, h: &mut H, i: usize) -> bool {
        let c = &self.clients[i];
        let Kind::Port(port) = c.kind else {
            return true;
        };
        let (pid, token) = (c.pid, c.token);
        let mut b = [0u8; HEADER_SIZE];
        let words = [
            u32::from(COPY_SEND),
            HEADER_SIZE as u32,
            port,
            PORT_NULL,
            PORT_NULL,
            token as u32,
        ];
        for (k, w) in words.iter().enumerate() {
            b[k * 4..k * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        let kr = send_now(h, &mut b, HEADER_SIZE);
        if kr == 0 {
            self.events.push(Event::Delivered { pid, token });
            return true;
        }
        self.events.push(Event::Undelivered { pid, token, kr });
        if kr == SEND_INVALID_DEST || is_dead(h, port) {
            self.remove(h, i);
            return false;
        }
        true
    }

    fn remove<H: Host>(&mut self, h: &mut H, i: usize) {
        let c = self.clients.remove(i);
        if let Kind::Port(p) = c.kind {
            h.deallocate(p);
        }
        // A name lives while it has registrations (libnotify frees it with its last
        // client), so its state goes with it.
        if !self.clients.iter().any(|o| o.nid == c.nid) {
            if let Some(n) = self.nid_idx(c.nid) {
                self.names.remove(n);
            }
        }
    }

    fn cancel<H: Host>(&mut self, h: &mut H, rd: &mut Reader, pid: u32) -> Resp {
        if let Some(token) = rd.u32().filter(|_| rd.done()) {
            if let Some(i) = self.client(pid, token as i32) {
                self.remove(h, i);
                self.events.push(Event::Cancelled {
                    pid,
                    token: token as i32,
                });
            }
        }
        NONE
    }

    fn suspend<H: Host>(
        &mut self,
        h: &mut H,
        r: &Request,
        rd: &mut Reader,
        pid: u32,
        out: &mut [u8],
    ) -> Resp {
        let Some(token) = rd.u32().filter(|_| rd.done()) else {
            return self.bad(r, out);
        };
        let status = match self.client(pid, token as i32) {
            Some(i) => {
                self.step_suspend(h, i, r.id == N_SUSPEND);
                NOTIFY_STATUS_OK
            }
            None => NOTIFY_STATUS_INVALID_TOKEN,
        };
        let mut w = reply(out, r);
        w.u32(status);
        ok(finish(w))
    }

    fn step_suspend<H: Host>(&mut self, h: &mut H, i: usize, suspend: bool) -> bool {
        let c = &mut self.clients[i];
        if suspend {
            c.suspend = c.suspend.saturating_add(1);
            return true;
        }
        c.suspend = c.suspend.saturating_sub(1);
        if c.suspend == 0 && c.pending {
            c.pending = false;
            return self.deliver(h, i);
        }
        true
    }

    fn suspend_pid<H: Host>(&mut self, h: &mut H, r: &Request, rd: &mut Reader, pid: u32) -> Resp {
        let Some(target) = rd.u32().filter(|_| rd.done()) else {
            return NONE;
        };
        // Only a process's own registrations (root-only for others on macOS; no uids yet).
        if target != pid {
            self.events.push(Event::Rejected {
                pid,
                token: NOTIFY_TOKEN_INVALID,
                status: NOTIFY_STATUS_NOT_AUTHORIZED,
            });
            return NONE;
        }
        let mut i = 0;
        while i < self.clients.len() {
            if self.clients[i].pid == target && !self.step_suspend(h, i, r.id == N_SUSPEND_PID) {
                continue;
            }
            i += 1;
        }
        NONE
    }
}

fn ok(n: Option<usize>) -> Resp {
    Resp {
        reply: n.unwrap_or(0),
        kept: false,
    }
}

/// `mig_reply_error_t` when a reply is possible, else 0.
fn error(out: &mut [u8], r: &Request, code: i32) -> usize {
    if r.can_reply() {
        tirol_mig::codec::error_reply(out, r, code)
    } else {
        0
    }
}
