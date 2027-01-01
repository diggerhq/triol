//! pboard: the pasteboard server behind `NSPasteboard` / `PasteboardRef`.
//!
//! Named pasteboards (general, find, drag, ...). `clear` makes the caller the owner,
//! bumps the change count and empties the board; only the owner may then add types, and
//! only with the current change count. A type is added either eagerly (the data is
//! copied into the server, so it outlives the process that wrote it) or as a promise
//! (the owner supplies it on first read through its promise port). A read of a promised
//! type is answered when the owner fulfils it; if the owner has quit, or the type was
//! never provided, the read finds no data (`nil` in AppKit).
//!
//! The wire protocol is Tirol v0 (`wire.rs`); the ownership and promise behaviour follows
//! Apple's public AppKit documentation. Original code.
use crate::host::{receive, release_all, Got, Host};
use crate::mig::*;
use crate::wire::*;
use alloc::format;
use alloc::vec::Vec;
use tirol_mig::codec::{Carried, Reader, Request};
use tirol_mig::wire::{MIG_BAD_ID, PORT_SEND};

pub const MAX_BOARDS: usize = 8;
pub const MAX_TYPES: usize = 16;
pub const MAX_PENDING: usize = 8;
pub const BOARD_NAME_MAX: usize = 64;
pub const TYPE_MAX: usize = 64;
/// Largest item, in bytes.
pub const ITEM_MAX: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct Item {
    pub ty: Vec<u8>,
    pub data: Vec<u8>,
    pub promised: bool,
    /// All data is present (always for eager items).
    pub complete: bool,
    /// The owner was asked for it.
    pub asked: bool,
}

#[derive(Debug, Clone)]
pub struct Board {
    pub name: Vec<u8>,
    pub change: u64,
    pub owner: u32,
    /// The owner's promise port (a send right in pboard's space).
    pub provider: Option<u32>,
    pub items: Vec<Item>,
}

/// A read waiting for a promise: its kept reply right and what it asked for.
#[derive(Debug, Clone)]
pub struct Pending {
    pub reply: Carried,
    pub id: i32,
    pub board: Vec<u8>,
    pub ty: Vec<u8>,
    pub change: u64,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Cleared {
        pid: u32,
        change: u64,
    },
    Added {
        pid: u32,
        promise: bool,
        status: u32,
    },
    Asked {
        pid: u32,
    },
    Fulfilled {
        pid: u32,
        status: u32,
    },
    Read {
        pid: u32,
        status: u32,
    },
    Deferred {
        pid: u32,
    },
    Answered {
        status: u32,
    },
    Unsupported(alloc::string::String),
}

pub struct Pboard {
    pub port: u32,
    pub boards: Vec<Board>,
    pub pending: Vec<Pending>,
    pub events: Vec<Event>,
}

struct Resp {
    len: usize,
    kept_desc: bool,
    kept_reply: bool,
}

fn resp(len: usize) -> Resp {
    Resp {
        len,
        kept_desc: false,
        kept_reply: false,
    }
}

impl Pboard {
    pub fn new(port: u32) -> Self {
        Pboard {
            port,
            boards: Vec::new(),
            pending: Vec::new(),
            events: Vec::new(),
        }
    }

    fn board(&self, name: &[u8]) -> Option<usize> {
        self.boards.iter().position(|b| b.name == name)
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
        let x = self.dispatch(h, &r, pid, &mut out);
        let mut used = x.kept_reply;
        if !used && x.len > 0 && r.can_reply() {
            used = send_now(h, &mut out, x.len) == 0;
        }
        if !used {
            release_one(h, r.reply);
        }
        if !x.kept_desc {
            for d in r.desc_rights().as_slice() {
                release_one(h, *d);
            }
        }
        true
    }

    /// Serve until the queue is empty, then answer reads whose promising owner quit
    /// (F04 has no dead-name notifications, so this polls the promise ports).
    pub fn serve_all<H: Host>(&mut self, h: &mut H) -> usize {
        let mut n = 0;
        while self.serve_one(h) {
            n += 1;
        }
        self.reap(h);
        n
    }

    /// Answer every pending read whose board's promise port is dead with `PB_NO_TYPE`.
    pub fn reap<H: Host>(&mut self, h: &mut H) {
        let mut i = 0;
        while i < self.pending.len() {
            let p = &self.pending[i];
            let alive = self
                .board(&p.board)
                .and_then(|b| self.boards[b].provider)
                .is_some_and(|port| !is_dead(h, port));
            if alive {
                i += 1;
            } else {
                let p = self.pending.remove(i);
                self.answer(h, &p, PB_NO_TYPE, 0, &[], 0);
            }
        }
    }

    fn dispatch<H: Host>(&mut self, h: &mut H, r: &Request, pid: u32, out: &mut [u8]) -> Resp {
        let mut rd = Reader::new(r.body);
        let framed = rd.ndr() && (r.id == PB_CLEAR || !r.complex);
        if !framed && (PB_CLEAR..=PB_CHANGE_COUNT).contains(&r.id) {
            return resp(status_only(out, r, PB_BAD_REQUEST));
        }
        match r.id {
            PB_CLEAR => self.clear(h, r, &mut rd, pid, out),
            PB_ADD | PB_FULFILL => {
                let status = self.add(h, r.id == PB_FULFILL, &mut rd, pid);
                resp(status_only(out, r, status))
            }
            PB_TYPES => resp(self.types(r, &mut rd, out)),
            PB_READ => self.read(h, r, &mut rd, pid, out),
            PB_CHANGE_COUNT => {
                let b = read_data(&mut rd, BOARD_NAME_MAX)
                    .filter(|_| rd.done())
                    .map(|n| self.board(n));
                let (status, change) = match b {
                    Some(Some(i)) => (PB_OK, self.boards[i].change),
                    Some(None) => (PB_OK, 0),
                    None => (PB_BAD_REQUEST, 0),
                };
                let mut w = reply(out, r);
                w.u32(status);
                w.u64(change);
                resp(finish(w).unwrap_or(0))
            }
            id => {
                let what = format!("pb_msgid_{id}");
                h.unsupported(&what);
                self.events.push(Event::Unsupported(what));
                let len = if r.can_reply() {
                    tirol_mig::codec::error_reply(out, r, MIG_BAD_ID)
                } else {
                    0
                };
                resp(len)
            }
        }
    }

    fn clear<H: Host>(
        &mut self,
        h: &mut H,
        r: &Request,
        rd: &mut Reader,
        pid: u32,
        out: &mut [u8],
    ) -> Resp {
        let name = read_data(rd, BOARD_NAME_MAX).filter(|n| rd.done() && !n.is_empty());
        let port = match r.ndesc {
            0 => None,
            1 if r.desc[0].ty == PORT_SEND && r.desc[0].held() => Some(r.desc[0].name),
            _ => return resp(status_only(out, r, PB_BAD_REQUEST)),
        };
        let Some(name) = name else {
            return resp(status_only(out, r, PB_BAD_REQUEST));
        };
        let i = match self.board(name) {
            Some(i) => i,
            None if self.boards.len() < MAX_BOARDS => {
                self.boards.push(Board {
                    name: name.to_vec(),
                    change: 0,
                    owner: 0,
                    provider: None,
                    items: Vec::new(),
                });
                self.boards.len() - 1
            }
            None => return resp(status_only(out, r, PB_LIMIT)),
        };
        let b = &mut self.boards[i];
        b.change += 1;
        b.owner = pid;
        b.items.clear();
        let old = core::mem::replace(&mut b.provider, port);
        let change = b.change;
        if let Some(p) = old {
            h.deallocate(p);
        }
        // Reads waiting on the previous contents find nothing.
        let (gone, keep): (Vec<_>, Vec<_>) = self.pending.drain(..).partition(|p| p.board == name);
        self.pending = keep;
        for p in gone {
            self.answer(h, &p, PB_NO_TYPE, 0, &[], 0);
        }
        self.events.push(Event::Cleared { pid, change });
        let mut w = reply(out, r);
        w.u32(PB_OK);
        w.u64(change);
        Resp {
            len: finish(w).unwrap_or(0),
            kept_desc: port.is_some(),
            kept_reply: false,
        }
    }

    fn add<H: Host>(&mut self, h: &mut H, fulfil: bool, rd: &mut Reader, pid: u32) -> u32 {
        let (Some(change), Some(flags), Some(board), Some(ty), Some(data)) = (
            rd.u64(),
            rd.u32(),
            read_data(rd, BOARD_NAME_MAX),
            read_data(rd, TYPE_MAX),
            read_data(rd, PB_CHUNK),
        ) else {
            return PB_BAD_REQUEST;
        };
        if !rd.done() || ty.is_empty() {
            return PB_BAD_REQUEST;
        }
        let status = self.add_checked(fulfil, change, flags, board, ty, data, pid);
        if fulfil {
            self.events.push(Event::Fulfilled { pid, status });
        } else {
            self.events.push(Event::Added {
                pid,
                promise: flags & PB_PROMISE != 0,
                status,
            });
        }
        if status == PB_OK && fulfil && flags & PB_LAST != 0 {
            self.resolve(h, board, ty, change);
        }
        status
    }

    #[allow(clippy::too_many_arguments)]
    fn add_checked(
        &mut self,
        fulfil: bool,
        change: u64,
        flags: u32,
        board: &[u8],
        ty: &[u8],
        data: &[u8],
        pid: u32,
    ) -> u32 {
        let Some(bi) = self.board(board) else {
            return PB_NOT_OWNER;
        };
        let b = &mut self.boards[bi];
        if b.owner != pid {
            return PB_NOT_OWNER;
        }
        if b.change != change {
            return PB_STALE;
        }
        let item = b.items.iter().position(|it| it.ty == ty);
        if fulfil {
            let Some(it) = item.map(|i| &mut b.items[i]) else {
                return PB_NO_TYPE;
            };
            if !it.promised || it.complete {
                return PB_BAD_REQUEST;
            }
            if it.data.len() + data.len() > ITEM_MAX {
                return PB_TOO_BIG;
            }
            it.data.extend_from_slice(data);
            it.complete = flags & PB_LAST != 0;
            return PB_OK;
        }
        let promise = flags & PB_PROMISE != 0;
        match item {
            Some(i) => {
                let it = &mut b.items[i];
                if promise || it.promised {
                    return PB_BAD_REQUEST;
                }
                if it.data.len() + data.len() > ITEM_MAX {
                    return PB_TOO_BIG;
                }
                it.data.extend_from_slice(data);
            }
            None => {
                if b.items.len() >= MAX_TYPES {
                    return PB_LIMIT;
                }
                if promise && (!data.is_empty() || b.provider.is_none()) {
                    return PB_BAD_REQUEST;
                }
                b.items.push(Item {
                    ty: ty.to_vec(),
                    data: data.to_vec(),
                    promised: promise,
                    complete: !promise,
                    asked: false,
                });
            }
        }
        PB_OK
    }

    fn types(&mut self, r: &Request, rd: &mut Reader, out: &mut [u8]) -> usize {
        let Some(name) = read_data(rd, BOARD_NAME_MAX).filter(|_| rd.done()) else {
            return status_only(out, r, PB_BAD_REQUEST);
        };
        let mut list = Vec::new();
        let mut count = 0u32;
        let mut change = 0;
        if let Some(i) = self.board(name) {
            change = self.boards[i].change;
            for it in &self.boards[i].items {
                if count > 0 {
                    list.push(0);
                }
                list.extend_from_slice(&it.ty);
                count += 1;
            }
        }
        let mut w = reply(out, r);
        w.u32(PB_OK);
        w.u64(change);
        w.u32(count);
        w.data(&list);
        finish(w).unwrap_or_else(|| status_only(out, r, PB_LIMIT))
    }

    fn read<H: Host>(
        &mut self,
        h: &mut H,
        r: &Request,
        rd: &mut Reader,
        pid: u32,
        out: &mut [u8],
    ) -> Resp {
        let (Some(offset), Some(board), Some(ty)) = (
            rd.u32(),
            read_data(rd, BOARD_NAME_MAX),
            read_data(rd, TYPE_MAX),
        ) else {
            return resp(status_only(out, r, PB_BAD_REQUEST));
        };
        if !rd.done() {
            return resp(status_only(out, r, PB_BAD_REQUEST));
        }
        let offset = offset as usize;
        let found = self.board(board).and_then(|b| {
            self.boards[b]
                .items
                .iter()
                .position(|it| it.ty == ty)
                .map(|i| (b, i))
        });
        let Some((bi, ii)) = found else {
            self.events.push(Event::Read {
                pid,
                status: PB_NO_TYPE,
            });
            return resp(read_reply(out, r.reply, r.id, PB_NO_TYPE, 0, &[], 0));
        };
        let change = self.boards[bi].change;
        let it = &self.boards[bi].items[ii];
        if it.complete {
            let (status, chunk, total) = chunk_of(&it.data, offset);
            self.events.push(Event::Read { pid, status });
            return resp(read_reply(out, r.reply, r.id, status, change, chunk, total));
        }
        // A promise not yet kept: ask the owner (once) and answer when it delivers.
        let provider = self.boards[bi].provider.filter(|&p| !is_dead(h, p));
        let Some(port) = provider else {
            self.events.push(Event::Read {
                pid,
                status: PB_NO_TYPE,
            });
            return resp(read_reply(out, r.reply, r.id, PB_NO_TYPE, change, &[], 0));
        };
        if !r.can_reply() || self.pending.len() >= MAX_PENDING {
            return resp(read_reply(out, r.reply, r.id, PB_LIMIT, change, &[], 0));
        }
        if !self.boards[bi].items[ii].asked {
            let mut msg = [0u8; MAX_SEND];
            let mut w = oneway(&mut msg, port, PB_PROVIDE);
            w.u64(change);
            w.data(board);
            w.data(ty);
            let kr = finish(w).map_or(1, |len| send_now(h, &mut msg, len));
            if kr != 0 {
                self.events.push(Event::Read {
                    pid,
                    status: PB_NO_TYPE,
                });
                return resp(read_reply(out, r.reply, r.id, PB_NO_TYPE, change, &[], 0));
            }
            self.boards[bi].items[ii].asked = true;
            self.events.push(Event::Asked {
                pid: self.boards[bi].owner,
            });
        }
        self.pending.push(Pending {
            reply: r.reply,
            id: r.id,
            board: board.to_vec(),
            ty: ty.to_vec(),
            change,
            offset,
        });
        self.events.push(Event::Deferred { pid });
        Resp {
            len: 0,
            kept_desc: false,
            kept_reply: true,
        }
    }

    /// A promise was kept: answer every read waiting for it.
    fn resolve<H: Host>(&mut self, h: &mut H, board: &[u8], ty: &[u8], change: u64) {
        let Some(bi) = self.board(board) else {
            return;
        };
        let data = match self.boards[bi].items.iter().find(|it| it.ty == ty) {
            Some(it) => it.data.clone(),
            None => return,
        };
        let (ready, keep): (Vec<_>, Vec<_>) = self
            .pending
            .drain(..)
            .partition(|p| p.board == board && p.ty == ty && p.change == change);
        self.pending = keep;
        for p in ready {
            let (status, chunk, total) = chunk_of(&data, p.offset);
            self.answer(h, &p, status, change, chunk, total);
        }
    }

    fn answer<H: Host>(
        &mut self,
        h: &mut H,
        p: &Pending,
        status: u32,
        change: u64,
        chunk: &[u8],
        total: u32,
    ) {
        let mut out = [0u8; MAX_SEND];
        let len = read_reply(&mut out, p.reply, p.id, status, change, chunk, total);
        if len == 0 || send_now(h, &mut out, len) != 0 {
            release_one(h, p.reply);
        }
        self.events.push(Event::Answered { status });
    }
}

fn chunk_of(data: &[u8], offset: usize) -> (u32, &[u8], u32) {
    if offset > data.len() {
        return (PB_BAD_REQUEST, &[], data.len() as u32);
    }
    let end = data.len().min(offset + PB_CHUNK);
    (PB_OK, &data[offset..end], data.len() as u32)
}

fn read_reply(
    out: &mut [u8],
    right: Carried,
    id: i32,
    status: u32,
    change: u64,
    chunk: &[u8],
    total: u32,
) -> usize {
    if !right.held() {
        return 0;
    }
    let mut w = reply_to(out, right, id);
    w.u32(status);
    w.u64(change);
    w.u32(total);
    w.data(chunk);
    finish(w).unwrap_or(0)
}

fn status_only(out: &mut [u8], r: &Request, status: u32) -> usize {
    if !r.can_reply() {
        return 0;
    }
    let mut w = reply(out, r);
    w.u32(status);
    w.u64(0);
    finish(w).unwrap_or(0)
}
