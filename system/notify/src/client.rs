//! Client side of the three services: what libnotify, `NSDistributedNotificationCenter`
//! and `NSPasteboard` would send. Used by the host tests and by guest programs.
//!
//! A routine is a blocking `mach_msg` send-and-receive on the caller's reply port
//! (`Conn::reply`); a simpleroutine is sent without a reply right.
use crate::mig::*;
use crate::wire::*;
use alloc::vec::Vec;
use tirol_mig::codec::{Reader, Request};
use tirol_mig::port::Mach;
use tirol_mig::wire::{
    MIG_BAD_ARGUMENTS, MIG_REPLY_MISMATCH, MIG_TYPE_ERROR, PORT_NULL, RCV_MSG, RCV_TIMED_OUT,
    RCV_TIMEOUT, SEND_MSG,
};

/// A failed call: a `mach_msg_return_t` (as u32) or a MIG RetCode (negative).
pub type Fail = i64;

/// A send right to a service and the caller's reply port.
#[derive(Debug, Clone, Copy)]
pub struct Conn {
    pub server: u32,
    pub reply: u32,
}

/// A reply's out arguments (after NDR and a zero RetCode), copied out.
pub struct Out {
    buf: [u8; RCV_BUF],
    start: usize,
    end: usize,
}

impl Out {
    pub fn reader(&self) -> Reader<'_> {
        Reader::new(&self.buf[self.start..self.end])
    }
}

fn bad() -> Fail {
    Fail::from(MIG_BAD_ARGUMENTS)
}

impl Conn {
    /// Routine `id`: build the body with `f`, send, wait for and check the reply.
    pub fn rpc<M: Mach>(
        &self,
        m: &mut M,
        id: i32,
        ports: &[u32],
        f: impl FnOnce(&mut Writer),
    ) -> Result<Out, Fail> {
        let mut buf = [0u8; RCV_BUF];
        let mut w = request(&mut buf, self.server, self.reply, id, ports);
        f(&mut w);
        let len = finish(w).ok_or_else(bad)?;
        let kr = m.msg(
            &mut buf,
            SEND_MSG | RCV_MSG,
            len as u32,
            RCV_BUF as u32,
            self.reply,
            0,
        );
        if kr != 0 {
            return Err(Fail::from(kr));
        }
        let r = Request::parse(&buf);
        if !r.ok {
            return Err(MIG_TYPE_ERROR.into());
        }
        if r.id != id + 100 || r.complex {
            for c in r.rights().as_slice() {
                release_one(m, *c);
            }
            return Err(MIG_REPLY_MISMATCH.into());
        }
        let mut rd = Reader::new(r.body);
        match if rd.ndr() { rd.u32() } else { None } {
            Some(0) => {}
            Some(c) => return Err(Fail::from(c as i32)),
            None => return Err(MIG_TYPE_ERROR.into()),
        }
        let at = r.body.as_ptr() as usize - buf.as_ptr() as usize;
        let (start, end) = (at + 12, at + r.body.len());
        Ok(Out { buf, start, end })
    }

    /// Simpleroutine `id`: no reply right, no reply.
    pub fn fire<M: Mach>(
        &self,
        m: &mut M,
        id: i32,
        ports: &[u32],
        f: impl FnOnce(&mut Writer),
    ) -> Result<(), Fail> {
        let mut buf = [0u8; RCV_BUF];
        let mut w = request(&mut buf, self.server, PORT_NULL, id, ports);
        f(&mut w);
        let len = finish(w).ok_or_else(bad)?;
        match m.msg(&mut buf, SEND_MSG, len as u32, 0, PORT_NULL, 0) {
            0 => Ok(()),
            kr => Err(Fail::from(kr)),
        }
    }
}

fn u32_of(o: &Out, n: usize) -> Result<Vec<u32>, Fail> {
    let mut r = o.reader();
    (0..n)
        .map(|_| r.u32().ok_or(MIG_TYPE_ERROR.into()))
        .collect()
}

// ---------------------------------------------------------------- notify_* (libnotify)

/// libnotify's client calls, by routine. Tokens are chosen by the client (`_2` routines).
pub mod notify {
    use super::*;

    /// `_notify_server_checkin`: (version, server pid, status).
    pub fn checkin<M: Mach>(m: &mut M, c: &Conn) -> Result<(u32, u32, u32), Fail> {
        let o = c.rpc(m, N_CHECKIN, &[], |_| {})?;
        let v = u32_of(&o, 3)?;
        Ok((v[0], v[1], v[2]))
    }

    pub fn register_plain<M: Mach>(
        m: &mut M,
        c: &Conn,
        name: &[u8],
        token: i32,
    ) -> Result<(), Fail> {
        c.fire(m, N_REGISTER_PLAIN_2, &[], |w| {
            w.cstr(name);
            w.u32(token as u32);
        })
    }

    /// `_notify_server_register_check_2`: (size, slot, name id, status).
    pub fn register_check<M: Mach>(
        m: &mut M,
        c: &Conn,
        name: &[u8],
        token: i32,
    ) -> Result<(u32, u32, u64, u32), Fail> {
        let o = c.rpc(m, N_REGISTER_CHECK_2, &[], |w| {
            w.cstr(name);
            w.u32(token as u32);
        })?;
        let mut r = o.reader();
        match (r.u32(), r.u32(), r.u64(), r.u32()) {
            (Some(a), Some(b), Some(nid), Some(s)) if r.done() => Ok((a, b, nid, s)),
            _ => Err(MIG_TYPE_ERROR.into()),
        }
    }

    /// `_notify_server_register_mach_port_2`: deliveries to `port` (a receive right the
    /// caller holds) as empty messages with `msgh_id == token`.
    pub fn register_port<M: Mach>(
        m: &mut M,
        c: &Conn,
        name: &[u8],
        token: i32,
        port: u32,
    ) -> Result<(), Fail> {
        c.fire(m, N_REGISTER_MACH_PORT_2, &[port], |w| {
            w.cstr(name);
            w.u32(token as u32);
        })
    }

    /// `_notify_server_post_2`: (name id, status).
    pub fn post<M: Mach>(m: &mut M, c: &Conn, name: &[u8]) -> Result<(u64, u32), Fail> {
        let o = c.rpc(m, N_POST_2, &[], |w| {
            w.cstr(name);
            w.u32(0);
        })?;
        let mut r = o.reader();
        match (r.u64(), r.u32()) {
            (Some(nid), Some(s)) if r.done() => Ok((nid, s)),
            _ => Err(MIG_TYPE_ERROR.into()),
        }
    }

    /// `_notify_server_post_4` (simpleroutine by name).
    pub fn post_async<M: Mach>(m: &mut M, c: &Conn, name: &[u8]) -> Result<(), Fail> {
        c.fire(m, N_POST_4, &[], |w| {
            w.cstr(name);
            w.u32(0);
        })
    }

    /// `_notify_server_post_3` (simpleroutine by name id).
    pub fn post_nid<M: Mach>(m: &mut M, c: &Conn, nid: u64) -> Result<(), Fail> {
        c.fire(m, N_POST_3, &[], |w| {
            w.u64(nid);
            w.u32(0);
        })
    }

    /// `_notify_server_check`: (changed, status).
    pub fn check<M: Mach>(m: &mut M, c: &Conn, token: i32) -> Result<(bool, u32), Fail> {
        let o = c.rpc(m, N_CHECK, &[], |w| w.u32(token as u32))?;
        let v = u32_of(&o, 2)?;
        Ok((v[0] != 0, v[1]))
    }

    /// `_notify_server_get_state_3`: (state, name id, status).
    pub fn get_state<M: Mach>(m: &mut M, c: &Conn, token: i32) -> Result<(u64, u64, u32), Fail> {
        let o = c.rpc(m, N_GET_STATE_3, &[], |w| w.u32(token as u32))?;
        let mut r = o.reader();
        match (r.u64(), r.u64(), r.u32()) {
            (Some(st), Some(nid), Some(s)) if r.done() => Ok((st, nid, s)),
            _ => Err(MIG_TYPE_ERROR.into()),
        }
    }

    /// `_notify_server_set_state_3`: (name id, status).
    pub fn set_state<M: Mach>(
        m: &mut M,
        c: &Conn,
        token: i32,
        state: u64,
    ) -> Result<(u64, u32), Fail> {
        let o = c.rpc(m, N_SET_STATE_3, &[], |w| {
            w.u32(token as u32);
            w.u64(state);
            w.u32(0);
        })?;
        let mut r = o.reader();
        match (r.u64(), r.u32()) {
            (Some(nid), Some(s)) if r.done() => Ok((nid, s)),
            _ => Err(MIG_TYPE_ERROR.into()),
        }
    }

    /// `_notify_server_suspend` / `_resume`: status.
    pub fn suspend<M: Mach>(m: &mut M, c: &Conn, token: i32, on: bool) -> Result<u32, Fail> {
        let id = if on { N_SUSPEND } else { N_RESUME };
        let o = c.rpc(m, id, &[], |w| w.u32(token as u32))?;
        Ok(u32_of(&o, 1)?[0])
    }

    pub fn cancel<M: Mach>(m: &mut M, c: &Conn, token: i32) -> Result<(), Fail> {
        c.fire(m, N_CANCEL_2, &[], |w| w.u32(token as u32))
    }

    /// Take one delivery from `port` without blocking: the token it carries.
    pub fn take<M: Mach>(m: &mut M, port: u32) -> Option<i32> {
        let mut b = [0u8; RCV_BUF];
        let kr = m.msg(&mut b, RCV_MSG | RCV_TIMEOUT, 0, RCV_BUF as u32, port, 0);
        if kr == RCV_TIMED_OUT || kr != 0 {
            return None;
        }
        let r = Request::parse(&b);
        for c in r.rights().as_slice() {
            release_one(m, *c);
        }
        (r.ok && r.body.is_empty()).then_some(r.id)
    }
}

// ---------------------------------------------------------------- distnoted (Tirol v0)

pub mod dn {
    use super::*;

    /// One delivered notification.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Note {
        pub id: u32,
        pub name: Vec<u8>,
        pub object: Vec<u8>,
        pub info: Vec<u8>,
    }

    fn status(o: Out) -> Result<u32, Fail> {
        Ok(u32_of(&o, 1)?[0])
    }

    /// `addObserver`: deliveries for observer `id` go to `port` (a receive right).
    /// Empty name or object matches any.
    pub fn add<M: Mach>(
        m: &mut M,
        c: &Conn,
        port: u32,
        id: u32,
        behavior: u32,
        name: &[u8],
        object: &[u8],
    ) -> Result<u32, Fail> {
        status(c.rpc(m, DN_ADD_OBSERVER, &[port], |w| {
            w.u32(id);
            w.u32(behavior);
            w.data(name);
            w.data(object);
        })?)
    }

    pub fn remove<M: Mach>(m: &mut M, c: &Conn, id: u32) -> Result<u32, Fail> {
        status(c.rpc(m, DN_REMOVE_OBSERVER, &[], |w| w.u32(id))?)
    }

    pub fn post<M: Mach>(
        m: &mut M,
        c: &Conn,
        flags: u32,
        name: &[u8],
        object: &[u8],
        info: &[u8],
    ) -> Result<(), Fail> {
        c.fire(m, DN_POST, &[], |w| {
            w.u32(flags);
            w.data(name);
            w.data(object);
            w.data(info);
        })
    }

    pub fn set_suspended<M: Mach>(m: &mut M, c: &Conn, on: bool) -> Result<u32, Fail> {
        status(c.rpc(m, DN_SET_SUSPENDED, &[], |w| w.u32(u32::from(on)))?)
    }

    /// Take one delivery from `port` without blocking.
    pub fn take<M: Mach>(m: &mut M, port: u32) -> Option<Note> {
        let mut b = [0u8; RCV_BUF];
        let kr = m.msg(&mut b, RCV_MSG | RCV_TIMEOUT, 0, RCV_BUF as u32, port, 0);
        if kr != 0 {
            return None;
        }
        let r = Request::parse(&b);
        for c in r.rights().as_slice() {
            release_one(m, *c);
        }
        if !r.ok || r.id != DN_DELIVER {
            return None;
        }
        let mut rd = Reader::new(r.body);
        if !rd.ndr() {
            return None;
        }
        let id = rd.u32()?;
        let name = read_data(&mut rd, MAX_SEND)?.to_vec();
        let object = read_data(&mut rd, MAX_SEND)?.to_vec();
        let info = read_data(&mut rd, MAX_SEND)?.to_vec();
        rd.done().then_some(Note {
            id,
            name,
            object,
            info,
        })
    }
}

// ---------------------------------------------------------------- pboard (Tirol v0)

pub mod pb {
    use super::*;

    /// A promise the owner is asked to keep.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Provide {
        pub change: u64,
        pub board: Vec<u8>,
        pub ty: Vec<u8>,
    }

    fn status_change(o: Out) -> Result<(u32, u64), Fail> {
        let mut r = o.reader();
        match (r.u32(), r.u64()) {
            (Some(s), Some(c)) => Ok((s, c)),
            _ => Err(MIG_TYPE_ERROR.into()),
        }
    }

    /// `clearContents` / `declareTypes:owner:`: (status, new change count). `promises`
    /// is the receive right promise requests go to, if the caller will promise types.
    pub fn clear<M: Mach>(
        m: &mut M,
        c: &Conn,
        board: &[u8],
        promises: Option<u32>,
    ) -> Result<(u32, u64), Fail> {
        let ports: &[u32] = match &promises {
            Some(p) => core::slice::from_ref(p),
            None => &[],
        };
        status_change(c.rpc(m, PB_CLEAR, ports, |w| w.data(board))?)
    }

    #[allow(clippy::too_many_arguments)]
    fn put<M: Mach>(
        m: &mut M,
        c: &Conn,
        id: i32,
        board: &[u8],
        change: u64,
        flags: u32,
        ty: &[u8],
        data: &[u8],
    ) -> Result<u32, Fail> {
        Ok(status_change(c.rpc(m, id, &[], |w| {
            w.u64(change);
            w.u32(flags);
            w.data(board);
            w.data(ty);
            w.data(data);
        })?)?
        .0)
    }

    /// `setData:forType:` (eager): the data in `PB_CHUNK` pieces. Status of the first
    /// failing piece, or `PB_OK`.
    pub fn write<M: Mach>(
        m: &mut M,
        c: &Conn,
        board: &[u8],
        change: u64,
        ty: &[u8],
        data: &[u8],
    ) -> Result<u32, Fail> {
        let mut pieces: Vec<&[u8]> = data.chunks(PB_CHUNK).collect();
        if pieces.is_empty() {
            pieces.push(&[]);
        }
        for p in pieces {
            let s = put(m, c, PB_ADD, board, change, 0, ty, p)?;
            if s != PB_OK {
                return Ok(s);
            }
        }
        Ok(PB_OK)
    }

    /// `declareTypes:` without data: a promise kept on first read.
    pub fn promise<M: Mach>(
        m: &mut M,
        c: &Conn,
        board: &[u8],
        change: u64,
        ty: &[u8],
    ) -> Result<u32, Fail> {
        put(m, c, PB_ADD, board, change, PB_PROMISE, ty, &[])
    }

    /// Keep a promise (`pasteboard:provideDataForType:`).
    pub fn fulfill<M: Mach>(m: &mut M, c: &Conn, p: &Provide, data: &[u8]) -> Result<u32, Fail> {
        let pieces: Vec<&[u8]> = data.chunks(PB_CHUNK).collect();
        let n = pieces.len().max(1);
        for i in 0..n {
            let piece = pieces.get(i).copied().unwrap_or(&[]);
            let flags = if i + 1 == n { PB_LAST } else { 0 };
            let s = put(m, c, PB_FULFILL, &p.board, p.change, flags, &p.ty, piece)?;
            if s != PB_OK {
                return Ok(s);
            }
        }
        Ok(PB_OK)
    }

    /// `types`: (change count, types).
    pub fn types<M: Mach>(m: &mut M, c: &Conn, board: &[u8]) -> Result<(u64, Vec<Vec<u8>>), Fail> {
        let o = c.rpc(m, PB_TYPES, &[], |w| w.data(board))?;
        let mut r = o.reader();
        let (Some(_s), Some(change), Some(n)) = (r.u32(), r.u64(), r.u32()) else {
            return Err(MIG_TYPE_ERROR.into());
        };
        let list = read_data(&mut r, MAX_SEND).ok_or(Fail::from(MIG_TYPE_ERROR))?;
        let mut v: Vec<Vec<u8>> = list.split(|&b| b == 0).map(<[u8]>::to_vec).collect();
        if n == 0 {
            v.clear();
        }
        Ok((change, v))
    }

    /// `dataForType:`: `Ok(Ok(data))`, or `Ok(Err(status))` for nil.
    pub fn read<M: Mach>(
        m: &mut M,
        c: &Conn,
        board: &[u8],
        ty: &[u8],
    ) -> Result<Result<Vec<u8>, u32>, Fail> {
        let mut data = Vec::new();
        loop {
            let off = data.len() as u32;
            let o = c.rpc(m, PB_READ, &[], |w| {
                w.u32(off);
                w.data(board);
                w.data(ty);
            })?;
            let mut r = o.reader();
            let (Some(s), Some(_change), Some(total)) = (r.u32(), r.u64(), r.u32()) else {
                return Err(MIG_TYPE_ERROR.into());
            };
            if s != PB_OK {
                return Ok(Err(s));
            }
            let chunk = read_data(&mut r, PB_CHUNK).ok_or(Fail::from(MIG_TYPE_ERROR))?;
            data.extend_from_slice(chunk);
            if data.len() >= total as usize || chunk.is_empty() {
                return Ok(Ok(data));
            }
        }
    }

    pub fn change_count<M: Mach>(m: &mut M, c: &Conn, board: &[u8]) -> Result<u64, Fail> {
        Ok(status_change(c.rpc(m, PB_CHANGE_COUNT, &[], |w| w.data(board))?)?.1)
    }

    /// Take one promise request from `port` without blocking.
    pub fn take<M: Mach>(m: &mut M, port: u32) -> Option<Provide> {
        let mut b = [0u8; RCV_BUF];
        let kr = m.msg(&mut b, RCV_MSG | RCV_TIMEOUT, 0, RCV_BUF as u32, port, 0);
        if kr != 0 {
            return None;
        }
        let r = Request::parse(&b);
        for c in r.rights().as_slice() {
            release_one(m, *c);
        }
        if !r.ok || r.id != PB_PROVIDE {
            return None;
        }
        let mut rd = Reader::new(r.body);
        if !rd.ndr() {
            return None;
        }
        let change = rd.u64()?;
        let board = read_data(&mut rd, MAX_SEND)?.to_vec();
        let ty = read_data(&mut rd, MAX_SEND)?.to_vec();
        rd.done().then_some(Provide { change, board, ty })
    }
}
