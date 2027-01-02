//! distnoted: the distributed notification center server behind
//! `NSDistributedNotificationCenter` / `CFNotificationCenterGetDistributedCenter`.
//!
//! Observers register a delivery port, an observer id, a suspension behaviour and
//! optional name and object filters (empty matches any). A post goes to every matching
//! observer, including ones in the posting process. While a process is suspended
//! (`NSDistributedNotificationCenter.suspended`), each observer's behaviour applies:
//! Drop discards, Coalesce keeps only the latest per (observer, name, object), Hold
//! queues in order, DeliverImmediately delivers anyway; a post with
//! `NSNotificationDeliverImmediately` is delivered to everyone. Resuming delivers what
//! was kept, in post order.
//!
//! The wire protocol is Tirol v0 (`wire.rs`); the behaviour follows Apple's public
//! Foundation documentation. Original code.
use crate::host::{receive, release_all, Got, Host};
use crate::mig::*;
use crate::wire::*;
use alloc::format;
use alloc::vec::Vec;
use tirol_mig::codec::{Reader, Request};
use tirol_mig::wire::{MIG_BAD_ID, PORT_SEND, SEND_INVALID_DEST};

pub const MAX_OBSERVERS: usize = 64;
pub const MAX_HELD: usize = 256;
pub const NAME_MAX: usize = 64;
pub const OBJECT_MAX: usize = 64;
pub const INFO_MAX: usize = 96;

#[derive(Debug, Clone)]
pub struct Observer {
    pub pid: u32,
    pub id: u32,
    pub port: u32,
    pub behavior: u32,
    pub name: Vec<u8>,
    pub object: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub name: Vec<u8>,
    pub object: Vec<u8>,
    pub info: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Added { pid: u32, id: u32 },
    Posted { pid: u32, matched: usize },
    Delivered { pid: u32, id: u32 },
    Held { pid: u32, id: u32 },
    Coalesced { pid: u32, id: u32 },
    Dropped { pid: u32, id: u32 },
    Undelivered { pid: u32, id: u32, kr: u32 },
    Removed { pid: u32, id: u32 },
    Unsupported(alloc::string::String),
}

pub struct Distnoted {
    pub port: u32,
    pub observers: Vec<Observer>,
    /// Kept for suspended processes: (pid, observer id, note), in post order.
    pub held: Vec<(u32, u32, Note)>,
    pub suspended: Vec<u32>,
    pub events: Vec<Event>,
}

impl Distnoted {
    pub fn new(port: u32) -> Self {
        Distnoted {
            port,
            observers: Vec::new(),
            held: Vec::new(),
            suspended: Vec::new(),
            events: Vec::new(),
        }
    }

    fn observer(&self, pid: u32, id: u32) -> Option<usize> {
        self.observers
            .iter()
            .position(|o| o.pid == pid && o.id == id)
    }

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
        let (len, kept) = self.dispatch(h, &r, pid, &mut out);
        let mut used = false;
        if len > 0 && r.can_reply() {
            used = send_now(h, &mut out, len) == 0;
        }
        if !used {
            release_one(h, r.reply);
        }
        if !kept {
            for d in r.desc_rights().as_slice() {
                release_one(h, *d);
            }
        }
        true
    }

    pub fn serve_all<H: Host>(&mut self, h: &mut H) -> usize {
        let mut n = 0;
        while self.serve_one(h) {
            n += 1;
        }
        n
    }

    fn dispatch<H: Host>(
        &mut self,
        h: &mut H,
        r: &Request,
        pid: u32,
        out: &mut [u8],
    ) -> (usize, bool) {
        let mut rd = Reader::new(r.body);
        let framed = rd.ndr() && (r.complex == (r.id == DN_ADD_OBSERVER));
        match r.id {
            DN_ADD_OBSERVER => {
                let status = if framed && r.ndesc == 1 {
                    self.add(r, &mut rd, pid)
                } else {
                    DN_BAD_REQUEST
                };
                (status_reply(out, r, status), status == DN_OK)
            }
            DN_REMOVE_OBSERVER => {
                let status = match rd.u32().filter(|_| framed && rd.done()) {
                    Some(id) => match self.observer(pid, id) {
                        Some(i) => {
                            let o = self.observers.remove(i);
                            h.deallocate(o.port);
                            self.held.retain(|(p, oid, _)| !(*p == pid && *oid == id));
                            self.events.push(Event::Removed { pid, id });
                            DN_OK
                        }
                        None => DN_NOT_FOUND,
                    },
                    None => DN_BAD_REQUEST,
                };
                (status_reply(out, r, status), false)
            }
            DN_POST => {
                if framed {
                    self.post(h, &mut rd, pid);
                }
                (0, false)
            }
            DN_SET_SUSPENDED => {
                let status = match rd.u32().filter(|v| framed && rd.done() && *v <= 1) {
                    Some(1) => {
                        if !self.suspended.contains(&pid) {
                            self.suspended.push(pid);
                        }
                        DN_OK
                    }
                    Some(_) => {
                        self.suspended.retain(|&p| p != pid);
                        self.flush(h, pid);
                        DN_OK
                    }
                    None => DN_BAD_REQUEST,
                };
                (status_reply(out, r, status), false)
            }
            id => {
                let what = format!("dn_msgid_{id}");
                h.unsupported(&what);
                self.events.push(Event::Unsupported(what));
                let len = if r.can_reply() {
                    tirol_mig::codec::error_reply(out, r, MIG_BAD_ID)
                } else {
                    0
                };
                (len, false)
            }
        }
    }

    fn add(&mut self, r: &Request, rd: &mut Reader, pid: u32) -> u32 {
        let d = r.desc[0];
        let (Some(id), Some(behavior), Some(name), Some(object)) = (
            rd.u32(),
            rd.u32(),
            read_data(rd, NAME_MAX),
            read_data(rd, OBJECT_MAX),
        ) else {
            return DN_BAD_REQUEST;
        };
        if !rd.done()
            || d.ty != PORT_SEND
            || !d.held()
            || !(DN_DROP..=DN_DELIVER_IMMEDIATELY).contains(&behavior)
        {
            return DN_BAD_REQUEST;
        }
        if self.observer(pid, id).is_some() {
            return DN_EXISTS;
        }
        if self.observers.len() >= MAX_OBSERVERS {
            return DN_LIMIT;
        }
        self.observers.push(Observer {
            pid,
            id,
            port: d.name,
            behavior,
            name: name.to_vec(),
            object: object.to_vec(),
        });
        self.events.push(Event::Added { pid, id });
        DN_OK
    }

    fn post<H: Host>(&mut self, h: &mut H, rd: &mut Reader, pid: u32) {
        let (Some(flags), Some(name), Some(object), Some(info)) = (
            rd.u32(),
            read_data(rd, NAME_MAX),
            read_data(rd, OBJECT_MAX),
            read_data(rd, INFO_MAX),
        ) else {
            return;
        };
        if !rd.done() || name.is_empty() {
            return;
        }
        let note = Note {
            name: name.to_vec(),
            object: object.to_vec(),
            info: info.to_vec(),
        };
        let now = flags & DN_POST_IMMEDIATE != 0;
        let targets: Vec<(u32, u32, u32)> = self
            .observers
            .iter()
            .filter(|o| {
                (o.name.is_empty() || o.name == note.name)
                    && (o.object.is_empty() || o.object == note.object)
            })
            .map(|o| (o.pid, o.id, o.behavior))
            .collect();
        self.events.push(Event::Posted {
            pid,
            matched: targets.len(),
        });
        for (opid, id, behavior) in targets {
            let suspended = self.suspended.contains(&opid);
            if !suspended || now || behavior == DN_DELIVER_IMMEDIATELY {
                self.deliver(h, opid, id, &note);
                continue;
            }
            match behavior {
                DN_DROP => self.events.push(Event::Dropped { pid: opid, id }),
                DN_COALESCE => {
                    let same = self.held.iter_mut().find(|(p, oid, n)| {
                        *p == opid && *oid == id && n.name == note.name && n.object == note.object
                    });
                    match same {
                        Some(e) => {
                            e.2 = note.clone();
                            self.events.push(Event::Coalesced { pid: opid, id });
                        }
                        None => self.hold(opid, id, &note),
                    }
                }
                _ => self.hold(opid, id, &note),
            }
        }
    }

    fn hold(&mut self, pid: u32, id: u32, note: &Note) {
        if self.held.len() >= MAX_HELD {
            self.events.push(Event::Dropped { pid, id });
            return;
        }
        self.held.push((pid, id, note.clone()));
        self.events.push(Event::Held { pid, id });
    }

    fn flush<H: Host>(&mut self, h: &mut H, pid: u32) {
        let (mine, rest): (Vec<_>, Vec<_>) = self.held.drain(..).partition(|(p, _, _)| *p == pid);
        self.held = rest;
        for (p, id, note) in mine {
            self.deliver(h, p, id, &note);
        }
    }

    fn deliver<H: Host>(&mut self, h: &mut H, pid: u32, id: u32, note: &Note) {
        let Some(i) = self.observer(pid, id) else {
            return;
        };
        let port = self.observers[i].port;
        let mut out = [0u8; MAX_SEND];
        let mut w = oneway(&mut out, port, DN_DELIVER);
        w.u32(id);
        w.data(&note.name);
        w.data(&note.object);
        w.data(&note.info);
        let Some(len) = finish(w) else {
            return;
        };
        let kr = send_now(h, &mut out, len);
        if kr == 0 {
            self.events.push(Event::Delivered { pid, id });
            return;
        }
        self.events.push(Event::Undelivered { pid, id, kr });
        if kr == SEND_INVALID_DEST || is_dead(h, port) {
            let o = self.observers.remove(i);
            h.deallocate(o.port);
        }
    }
}

/// A routine reply carrying one status word, when a reply is possible.
fn status_reply(out: &mut [u8], r: &Request, status: u32) -> usize {
    if !r.can_reply() {
        return 0;
    }
    let mut w = reply(out, r);
    w.u32(status);
    finish(w).unwrap_or(0)
}
