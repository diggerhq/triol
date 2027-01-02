//! Test configuration only. Stubs, all listed in the README:
//!
//! * `Server`: an in-memory pboard service with Y03 v0 semantics (PR #245,
//!   `system/notify/src/pboard.rs` as described in its README and wire.rs):
//!   any process may clear and becomes owner; only the owner adds, under the
//!   current change count; a promise is asked for once through the promise port
//!   given at clear and then kept; a promise whose owner quit reads nil. Plus the
//!   two paste-location calls Y03 v0 lacks (switchable off).
//! * `Conn`: one process's connection, with its own promise port (one per
//!   `Pasteboard`, as Y03 takes one receive right per clear).
//! * "Blocking" while an owner keeps a promise is modelled by running the other
//!   processes' run loops (`World::pump`), bounded.
//! * Processes are `App`s in one host process. They share nothing but the
//!   `Server` and the drag `Endpoint`, which carries encoded bytes only.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use tirol_pasteboard::drag::{self, DragClient, Endpoint, Windows};
use tirol_pasteboard::pasteboard::{DRAG, GENERAL};
use tirol_pasteboard::service::*;
use tirol_pasteboard::{Host, Pasteboard};

/// Largest value one type may hold in the stub.
pub const MAX_VALUE: usize = 1 << 20;

#[derive(Clone)]
enum Value {
    Data(Vec<u8>),
    Promised { asked: bool },
    Filling(Vec<u8>),
}

struct Board {
    name: Vec<u8>,
    change: u64,
    owner: Option<u32>,
    port: Option<u32>,
    values: Vec<(Vec<u8>, Value)>,
    paste_location: Option<(u64, Vec<u8>)>,
}

#[derive(Default)]
pub struct Server {
    boards: Vec<Board>,
    dead: Vec<u32>,
    queues: Vec<(u32, VecDeque<Provide>)>,
    next_port: u32,
    /// Port → pid, to attribute senders (Y03's audit-trailer stand-in).
    ports: Vec<(u32, u32)>,
    pub paste_location: bool,
    /// Every provide request sent, for "asked once" checks.
    pub provides_sent: usize,
}

impl Server {
    fn board(&mut self, name: &[u8]) -> &mut Board {
        if let Some(i) = self.boards.iter().position(|b| b.name == name) {
            return &mut self.boards[i];
        }
        self.boards.push(Board {
            name: name.to_vec(),
            change: 0,
            owner: None,
            port: None,
            values: Vec::new(),
            paste_location: None,
        });
        self.boards.last_mut().unwrap()
    }
    fn alive(&self, pid: u32) -> bool {
        !self.dead.contains(&pid)
    }
    fn new_port(&mut self, pid: u32) -> u32 {
        self.next_port += 1;
        self.ports.push((self.next_port, pid));
        self.queues.push((self.next_port, VecDeque::new()));
        self.next_port
    }
    fn queue(&mut self, port: u32) -> &mut VecDeque<Provide> {
        &mut self.queues.iter_mut().find(|(p, _)| *p == port).unwrap().1
    }
}

pub struct Conn {
    pub pid: u32,
    port: u32,
    server: Rc<RefCell<Server>>,
    world: Weak<World>,
}

fn put(s: &mut Server, pid: u32, board: &[u8], change: u64, ty: &[u8], v: Option<&[u8]>) -> u32 {
    if ty.is_empty() || ty.contains(&0) || board.is_empty() {
        return PB_BAD_REQUEST;
    }
    let b = s.board(board);
    if b.owner != Some(pid) {
        return PB_NOT_OWNER;
    }
    if b.change != change {
        return PB_STALE;
    }
    if v.is_none() && b.port.is_none() {
        return PB_BAD_REQUEST;
    }
    let pos = b.values.iter().position(|(t, _)| t == ty);
    match (v, pos) {
        (Some(d), Some(i)) => match &mut b.values[i].1 {
            Value::Data(x) if x.len() + d.len() <= MAX_VALUE => x.extend_from_slice(d),
            Value::Data(_) => return PB_TOO_BIG,
            // Eager data replaces a promise for the same type.
            other => *other = Value::Data(d.to_vec()),
        },
        (Some(d), None) => {
            if d.len() > MAX_VALUE {
                return PB_TOO_BIG;
            }
            b.values.push((ty.to_vec(), Value::Data(d.to_vec())))
        }
        (None, Some(_)) => return PB_BAD_REQUEST,
        (None, None) => b
            .values
            .push((ty.to_vec(), Value::Promised { asked: false })),
    }
    PB_OK
}

impl Pboard for Conn {
    fn clear(&mut self, board: &[u8], promises: bool) -> Result<(u32, u64), i32> {
        let (pid, port) = (self.pid, self.port);
        let mut s = self.server.borrow_mut();
        if board.is_empty() {
            return Ok((PB_BAD_REQUEST, 0));
        }
        let b = s.board(board);
        b.change += 1;
        b.owner = Some(pid);
        b.port = promises.then_some(port);
        b.values.clear();
        b.paste_location = None;
        Ok((PB_OK, b.change))
    }
    fn write(&mut self, board: &[u8], change: u64, ty: &[u8], data: &[u8]) -> Result<u32, i32> {
        Ok(put(
            &mut self.server.borrow_mut(),
            self.pid,
            board,
            change,
            ty,
            Some(data),
        ))
    }
    fn promise(&mut self, board: &[u8], change: u64, ty: &[u8]) -> Result<u32, i32> {
        Ok(put(
            &mut self.server.borrow_mut(),
            self.pid,
            board,
            change,
            ty,
            None,
        ))
    }
    fn fulfill(&mut self, p: &Provide, data: &[u8]) -> Result<u32, i32> {
        let pid = self.pid;
        let mut s = self.server.borrow_mut();
        let b = s.board(&p.board);
        if b.owner != Some(pid) {
            return Ok(PB_NOT_OWNER);
        }
        if b.change != p.change {
            return Ok(PB_STALE);
        }
        let Some((_, v)) = b.values.iter_mut().find(|(t, _)| *t == p.ty) else {
            return Ok(PB_NO_TYPE);
        };
        match v {
            Value::Promised { .. } | Value::Filling(_) => {
                let mut acc = match v {
                    Value::Filling(a) => std::mem::take(a),
                    _ => Vec::new(),
                };
                acc.extend_from_slice(data);
                // The crate's fulfill is a single call; Y03 chunks below it.
                *v = Value::Data(acc);
                Ok(PB_OK)
            }
            Value::Data(_) => Ok(PB_BAD_REQUEST),
        }
    }
    fn types(&mut self, board: &[u8]) -> Result<(u64, Vec<Vec<u8>>), i32> {
        let mut s = self.server.borrow_mut();
        let b = s.board(board);
        Ok((b.change, b.values.iter().map(|(t, _)| t.clone()).collect()))
    }
    fn read(&mut self, board: &[u8], ty: &[u8]) -> Result<Result<Vec<u8>, u32>, i32> {
        for _round in 0..8 {
            {
                let mut s = self.server.borrow_mut();
                let b = s.board(board);
                let owner = b.owner;
                let change = b.change;
                let port = b.port;
                let Some(i) = b.values.iter().position(|(t, _)| t == ty) else {
                    return Ok(Err(PB_NO_TYPE));
                };
                let ask = match &mut b.values[i].1 {
                    Value::Data(d) => return Ok(Ok(d.clone())),
                    Value::Promised { asked } => {
                        let first = !*asked;
                        *asked = true;
                        first
                    }
                    Value::Filling(_) => false,
                };
                if !owner.is_some_and(|o| s.alive(o)) || port.is_none() {
                    return Ok(Err(PB_NO_TYPE));
                }
                if ask {
                    s.provides_sent += 1;
                    s.queue(port.unwrap()).push_back(Provide {
                        change,
                        board: board.to_vec(),
                        ty: ty.to_vec(),
                    });
                }
            }
            // "Block": let the other processes run their loops.
            if let Some(w) = self.world.upgrade() {
                w.pump();
            }
        }
        // The owner never answered: nil (Y03 reads a dead owner's promise as nil).
        Ok(Err(PB_NO_TYPE))
    }
    fn change_count(&mut self, board: &[u8]) -> Result<u64, i32> {
        Ok(self.server.borrow_mut().board(board).change)
    }
    fn take(&mut self) -> Option<Provide> {
        let port = self.port;
        self.server.borrow_mut().queue(port).pop_front()
    }
    fn set_paste_location(&mut self, board: &[u8], change: u64, url: &[u8]) -> Result<u32, i32> {
        let mut s = self.server.borrow_mut();
        if !s.paste_location {
            return Ok(PB_UNSUPPORTED);
        }
        let b = s.board(board);
        if b.change != change {
            return Ok(PB_STALE);
        }
        b.paste_location = Some((change, url.to_vec()));
        Ok(PB_OK)
    }
    fn paste_location(&mut self, board: &[u8]) -> Result<Result<Vec<u8>, u32>, i32> {
        let mut s = self.server.borrow_mut();
        if !s.paste_location {
            return Ok(Err(PB_UNSUPPORTED));
        }
        let b = s.board(board);
        Ok(match &b.paste_location {
            Some((c, u)) if *c == b.change => Ok(u.clone()),
            _ => Err(PB_NO_TYPE),
        })
    }
}

/// Collects `T0 UNSUPPORTED` lines; the launch number is the pid.
#[derive(Clone, Default)]
pub struct Log(pub Rc<RefCell<Vec<String>>>);
pub struct TestHost {
    pub pid: u32,
    pub log: Log,
}
impl Host for TestHost {
    fn unsupported(&mut self, what: &str) {
        assert!(tirol_pasteboard::valid_what(what), "bad what {what}");
        self.log
            .0
            .borrow_mut()
            .push(format!("T0 UNSUPPORTED {} {what}", self.pid));
    }
}
impl Log {
    pub fn lines(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

pub type Pb = Pasteboard<Conn, TestHost>;

pub struct App {
    pub pid: u32,
    pub general: Pb,
    pub drag_board: Pb,
    pub drag: DragClient,
    pub host: TestHost,
}

impl App {
    fn run_loop(&mut self) {
        self.general.service_promises().unwrap();
        self.drag_board.service_promises().unwrap();
    }
}

/// (pid, window, x0, y0, x1, y1).
pub type WinRect = (u32, u32, i32, i32, i32, i32);

pub struct World {
    pub server: Rc<RefCell<Server>>,
    pub apps: RefCell<Vec<Rc<RefCell<App>>>>,
    pub log: Log,
    me: Weak<World>,
    /// (pid, window, x0, y0, x1, y1), half-open, first hit wins.
    pub windows: RefCell<Vec<WinRect>>,
}

impl World {
    pub fn new() -> Rc<World> {
        Rc::new_cyclic(|me| World {
            server: Rc::new(RefCell::new(Server {
                paste_location: true,
                ..Server::default()
            })),
            apps: RefCell::new(Vec::new()),
            log: Log::default(),
            me: me.clone(),
            windows: RefCell::new(Vec::new()),
        })
    }

    /// A connection for `pid` with its own promise port.
    pub fn conn(&self, pid: u32) -> Conn {
        let port = self.server.borrow_mut().new_port(pid);
        Conn {
            pid,
            port,
            server: self.server.clone(),
            world: self.me.clone(),
        }
    }
    pub fn host(&self, pid: u32) -> TestHost {
        TestHost {
            pid,
            log: self.log.clone(),
        }
    }
    pub fn board(&self, pid: u32, name: &str) -> Pb {
        Pasteboard::with_name(name, self.conn(pid), self.host(pid))
    }

    pub fn spawn(&self, pid: u32) -> Rc<RefCell<App>> {
        let app = Rc::new(RefCell::new(App {
            pid,
            general: self.board(pid, GENERAL),
            drag_board: self.board(pid, DRAG),
            drag: DragClient::new(),
            host: self.host(pid),
        }));
        self.apps.borrow_mut().push(app.clone());
        app
    }

    /// The process quits: its connections die with it.
    pub fn kill(&self, pid: u32) {
        self.server.borrow_mut().dead.push(pid);
        self.apps.borrow_mut().retain(|a| a.borrow().pid != pid);
        self.windows.borrow_mut().retain(|w| w.0 != pid);
    }

    /// One turn of every idle process's run loop. Busy processes (already
    /// borrowed: the one waiting on a read) are skipped.
    pub fn pump(&self) {
        let apps: Vec<_> = self.apps.borrow().clone();
        for a in apps {
            if let Ok(mut a) = a.try_borrow_mut() {
                a.run_loop();
            }
        }
    }

    pub fn window(&self, pid: u32, window: u32, rect: (i32, i32, i32, i32)) {
        self.windows
            .borrow_mut()
            .push((pid, window, rect.0, rect.1, rect.2, rect.3));
    }

    pub fn endpoint(&self) -> Ep<'_> {
        Ep { w: self }
    }
}

pub struct Ep<'a> {
    w: &'a World,
}
impl Endpoint for Ep<'_> {
    fn call(&mut self, pid: u32, msg: &[u8]) -> Option<Vec<u8>> {
        let app = self
            .w
            .apps
            .borrow()
            .iter()
            .find(|a| a.borrow().pid == pid)
            .cloned()?;
        let mut app = app.borrow_mut();
        let App { drag, host, .. } = &mut *app;
        // Only bytes cross: the message was encoded by the router.
        drag.handle(host, msg)
    }
}
impl Windows for World {
    fn hit(&self, x: i32, y: i32) -> Option<(u32, u32)> {
        self.windows
            .borrow()
            .iter()
            .find(|w| x >= w.2 && x < w.4 && y >= w.3 && y < w.5)
            .map(|w| (w.0, w.1))
    }
}

/// A 1x1 opaque red PNG, built here from its chunks (original test data).
pub fn png_1x1() -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn adler(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let raw = [0u8, 0xff, 0, 0]; // filter 0, one RGB pixel
    let mut z = vec![0x78, 0x01, 1, 4, 0, 0xfb, 0xff];
    z.extend_from_slice(&raw);
    z.extend_from_slice(&adler(&raw).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A fresh scratch directory under the target dir (kept out of Git).
pub fn scratch(name: &str) -> String {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().to_string()
}

#[allow(unused_imports)]
pub use drag::{COPY, GENERIC, LINK, MOVE, NONE};
