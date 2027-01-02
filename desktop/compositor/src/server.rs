//! Wayland protocol server over the compositor core.
//!
//! Transport-agnostic: the caller feeds each client's bytes and received file
//! descriptors in, and takes the bytes to send back out. Shared memory is
//! reached through [`Memory`] (mmap on the host; the guest adapter comes with
//! the Tirol runtime). Interfaces and opcodes follow the public `wayland.xml`
//! core protocol and the stable `xdg-shell.xml`.
//!
//! Globals: wl_compositor v4, wl_shm v1, wl_output v3 (HiDPI scale event) and
//! xdg_wm_base v1. Any request outside the implemented set is logged as
//! `T0 UNSUPPORTED <interface>.<request>` and ends the client with a
//! wl_display `implementation` error; nothing is silently accepted.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::fb::FrameBuffer;
use crate::region::{Rect, Region};
use crate::scene::{Attach, Commit, CommitError, Compositor, Format, PixelSource, SurfaceId};
use crate::wire::{next_message, Args, Event, WireError};

/// A client's shared-memory pool (wl_shm_pool).
pub trait PoolMem {
    fn size(&self) -> usize;
    /// Copies `out.len()` bytes at `offset`; false if out of range or faulted.
    fn read(&self, offset: usize, out: &mut [u8]) -> bool;
    /// wl_shm_pool.resize (grow only); false on failure.
    fn resize(&mut self, size: usize) -> bool;
}

/// Turns received file descriptors into pools.
pub trait Memory {
    /// Maps `size` bytes of `fd`. Takes ownership of `fd` in every case.
    fn map(&mut self, fd: i32, size: usize) -> Option<Box<dyn PoolMem>>;
    /// Releases a descriptor the protocol never claimed.
    fn close(&mut self, fd: i32);
}

pub type ClientId = u32;

const DISPLAY: u32 = 1;
const GLOBALS: [(u32, &str, u32); 4] = [
    (1, "wl_compositor", 4),
    (2, "wl_shm", 1),
    (3, "wl_output", 3),
    (4, "xdg_wm_base", 1),
];

// wl_display error codes.
const ERR_INVALID_OBJECT: u32 = 0;
const ERR_INVALID_METHOD: u32 = 1;
const ERR_IMPLEMENTATION: u32 = 3;

type Pool = Rc<RefCell<Box<dyn PoolMem>>>;

#[derive(Default)]
struct Pending {
    attach: Option<Option<u32>>,
    buffer_damage: Vec<Rect>,
    surface_damage: Vec<Rect>,
    scale: Option<i32>,
    frames: Vec<u32>,
}

struct SurfaceObj {
    sid: SurfaceId,
    pending: Pending,
    scale: i32,
    /// The xdg_surface object that gave this surface its role.
    role: Option<u32>,
    entered: bool,
}

struct BufferObj {
    pool: Pool,
    offset: usize,
    w: i32,
    h: i32,
    stride: usize,
    format: Format,
}

struct XdgSurfaceObj {
    surface: u32,
    toplevel: Option<u32>,
    /// Serial of the last configure sent, and whether it was acked.
    sent: Option<u32>,
    acked: bool,
}

enum Obj {
    Display,
    Registry,
    Compositor,
    Surface(SurfaceObj),
    Region(Region),
    Shm,
    Pool(Pool),
    Buffer(BufferObj),
    Output,
    WmBase,
    XdgSurface(XdgSurfaceObj),
    Toplevel { xdg: u32 },
    Callback,
}

impl Obj {
    fn interface(&self) -> &'static str {
        match self {
            Obj::Display => "wl_display",
            Obj::Registry => "wl_registry",
            Obj::Compositor => "wl_compositor",
            Obj::Surface(_) => "wl_surface",
            Obj::Region(_) => "wl_region",
            Obj::Shm => "wl_shm",
            Obj::Pool(_) => "wl_shm_pool",
            Obj::Buffer(_) => "wl_buffer",
            Obj::Output => "wl_output",
            Obj::WmBase => "xdg_wm_base",
            Obj::XdgSurface(_) => "xdg_surface",
            Obj::Toplevel { .. } => "xdg_toplevel",
            Obj::Callback => "wl_callback",
        }
    }
}

struct Client {
    objects: BTreeMap<u32, Obj>,
    out: Vec<u8>,
    fds: VecDeque<i32>,
    waiting_frames: Vec<u32>,
    dead: bool,
}

/// Reads a wl_shm buffer through its pool.
struct ShmSource<'a> {
    b: &'a BufferObj,
    pool: core::cell::Ref<'a, Box<dyn PoolMem>>,
}

impl PixelSource for ShmSource<'_> {
    fn width(&self) -> i32 {
        self.b.w
    }
    fn height(&self) -> i32 {
        self.b.h
    }
    fn format(&self) -> Format {
        self.b.format
    }
    fn read(&self, x: i32, y: i32, out: &mut [u32]) -> bool {
        let off = self.b.offset + y as usize * self.b.stride + x as usize * 4;
        let mut bytes = alloc::vec![0u8; out.len() * 4];
        if !self.pool.read(off, &mut bytes) {
            return false;
        }
        for (o, c) in out.iter_mut().zip(bytes.chunks_exact(4)) {
            // wl_shm formats are little-endian 32-bit words.
            *o = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
        true
    }
}

pub struct Server<M: Memory> {
    pub compositor: Compositor,
    memory: M,
    clients: BTreeMap<ClientId, Client>,
    next_client: ClientId,
    serial: u32,
    log: Vec<String>,
}

enum Fail {
    /// Protocol error: (object, code, message). Ends the client.
    Protocol(u32, u32, String),
}

fn perr(obj: u32, code: u32, msg: impl Into<String>) -> Fail {
    Fail::Protocol(obj, code, msg.into())
}

impl From<WireError> for Fail {
    fn from(e: WireError) -> Self {
        perr(
            DISPLAY,
            ERR_INVALID_METHOD,
            format!("malformed request: {e:?}"),
        )
    }
}

impl<M: Memory> Server<M> {
    pub fn new(compositor: Compositor, memory: M) -> Self {
        Server {
            compositor,
            memory,
            clients: BTreeMap::new(),
            next_client: 1,
            serial: 0,
            log: Vec::new(),
        }
    }

    pub fn memory(&mut self) -> &mut M {
        &mut self.memory
    }

    pub fn add_client(&mut self) -> ClientId {
        let id = self.next_client;
        self.next_client += 1;
        let mut objects = BTreeMap::new();
        objects.insert(DISPLAY, Obj::Display);
        self.clients.insert(
            id,
            Client {
                objects,
                out: Vec::new(),
                fds: VecDeque::new(),
                waiting_frames: Vec::new(),
                dead: false,
            },
        );
        self.log.push(format!("CLIENT {id} CONNECTED"));
        id
    }

    /// Drops a client and everything it showed.
    pub fn remove_client(&mut self, cid: ClientId) {
        if let Some(c) = self.clients.remove(&cid) {
            for o in c.objects.values() {
                if let Obj::Surface(s) = o {
                    self.compositor.destroy_surface(s.sid);
                }
            }
            for fd in c.fds {
                self.memory.close(fd);
            }
            self.log.push(format!("CLIENT {cid} GONE"));
        }
    }

    pub fn is_dead(&self, cid: ClientId) -> bool {
        self.clients.get(&cid).is_none_or(|c| c.dead)
    }

    /// Request that the client close its currently mapped xdg toplevels.
    /// The client owns their lifetime. This only queues xdg_toplevel.close
    /// and returns the number of events sent, without unmapping any surface.
    pub fn request_close_mapped(&mut self, cid: ClientId) -> usize {
        let Some(c) = self.clients.get_mut(&cid).filter(|c| !c.dead) else {
            return 0;
        };
        let mut count = 0;
        for (&id, obj) in &c.objects {
            let Obj::Toplevel { xdg } = obj else {
                continue;
            };
            let Some(Obj::XdgSurface(role)) = c.objects.get(xdg) else {
                continue;
            };
            let Some(Obj::Surface(surface)) = c.objects.get(&role.surface) else {
                continue;
            };
            if role.toplevel == Some(id) && self.compositor.is_mapped(surface.sid) {
                Event::new(id, 1).write(&mut c.out);
                count += 1;
            }
        }
        count
    }

    pub fn take_output(&mut self, cid: ClientId) -> Vec<u8> {
        self.clients
            .get_mut(&cid)
            .map(|c| core::mem::take(&mut c.out))
            .unwrap_or_default()
    }

    pub fn take_log(&mut self) -> Vec<String> {
        core::mem::take(&mut self.log)
    }

    pub fn push_fd(&mut self, cid: ClientId, fd: i32) {
        match self.clients.get_mut(&cid) {
            Some(c) => c.fds.push_back(fd),
            None => self.memory.close(fd),
        }
    }

    /// Handles every complete request in `input` and drains those bytes.
    pub fn dispatch(&mut self, cid: ClientId, input: &mut Vec<u8>) {
        let mut used = 0;
        loop {
            if self.is_dead(cid) {
                input.clear();
                return;
            }
            let (sender, opcode, body, len) = match next_message(&input[used..]) {
                Ok((m, n)) => (m.sender, m.opcode, Vec::from(m.body), n),
                Err(WireError::Incomplete) => break,
                Err(e) => {
                    self.fail(cid, Fail::from(e));
                    break;
                }
            };
            used += len;
            if let Err(f) = self.request(cid, sender, opcode, &body) {
                self.fail(cid, f);
            }
        }
        input.drain(..used);
    }

    fn fail(&mut self, cid: ClientId, f: Fail) {
        let Fail::Protocol(obj, code, msg) = f;
        self.log.push(format!(
            "CLIENT {cid} ERROR object {obj} code {code}: {msg}"
        ));
        if let Some(c) = self.clients.get_mut(&cid) {
            Event::new(DISPLAY, 0)
                .uint(obj)
                .uint(code)
                .string(&msg)
                .write(&mut c.out);
            c.dead = true;
        }
    }

    fn client(&mut self, cid: ClientId) -> &mut Client {
        self.clients.get_mut(&cid).expect("live client")
    }

    fn send(&mut self, cid: ClientId, e: Event) {
        let c = self.client(cid);
        e.write(&mut c.out);
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    /// Registers a client-created object; the id must be free and in the client range.
    fn insert(&mut self, cid: ClientId, id: u32, o: Obj) -> Result<(), Fail> {
        let c = self.client(cid);
        if id == 0 || id >= 0xff00_0000 || c.objects.contains_key(&id) {
            return Err(perr(
                DISPLAY,
                ERR_INVALID_OBJECT,
                format!("bad new id {id}"),
            ));
        }
        c.objects.insert(id, o);
        Ok(())
    }

    /// Destroys a client object and tells libwayland the id is free.
    fn remove(&mut self, cid: ClientId, id: u32) -> Option<Obj> {
        let c = self.client(cid);
        let o = c.objects.remove(&id);
        Event::new(DISPLAY, 1).uint(id).write(&mut c.out);
        o
    }

    fn unsupported(&mut self, iface: &str, req: &str, obj: u32) -> Fail {
        let msg = format!("T0 UNSUPPORTED {iface}.{req}");
        self.log.push(msg.clone());
        perr(obj, ERR_IMPLEMENTATION, msg)
    }

    fn take_fd(&mut self, cid: ClientId, obj: u32) -> Result<i32, Fail> {
        self.client(cid)
            .fds
            .pop_front()
            .ok_or_else(|| perr(obj, ERR_INVALID_METHOD, "missing file descriptor"))
    }

    fn request(&mut self, cid: ClientId, obj: u32, op: u16, body: &[u8]) -> Result<(), Fail> {
        let kind = match self.client(cid).objects.get(&obj) {
            Some(o) => o.interface(),
            None => {
                // Requests to objects destroyed by the server race with delete_id; libwayland
                // treats them as errors only for ids never created. Be strict: X01 never
                // destroys client objects on its own.
                return Err(perr(
                    DISPLAY,
                    ERR_INVALID_OBJECT,
                    format!("unknown object {obj}"),
                ));
            }
        };
        let mut a = Args::new(body);
        match (kind, op) {
            // wl_display
            ("wl_display", 0) => {
                let cb = a.object()?;
                self.insert_callback_done(cid, cb)?;
            }
            ("wl_display", 1) => {
                let id = a.object()?;
                self.insert(cid, id, Obj::Registry)?;
                for (name, iface, ver) in GLOBALS {
                    self.send(cid, Event::new(id, 0).uint(name).string(iface).uint(ver));
                }
            }
            // wl_registry.bind(name, interface, version, id)
            ("wl_registry", 0) => {
                let name = a.uint()?;
                let iface = a.string()?.unwrap_or_default();
                let ver = a.uint()?;
                let id = a.object()?;
                let Some(&(_, giface, gver)) = GLOBALS.iter().find(|g| g.0 == name) else {
                    return Err(perr(obj, ERR_INVALID_OBJECT, format!("no global {name}")));
                };
                if iface != giface || ver == 0 || ver > gver {
                    return Err(perr(
                        obj,
                        ERR_INVALID_OBJECT,
                        format!("bad bind {iface} v{ver}"),
                    ));
                }
                self.bind(cid, giface, id)?;
            }
            // wl_compositor
            ("wl_compositor", 0) => {
                let id = a.object()?;
                let sid = self.compositor.create_surface();
                self.insert(
                    cid,
                    id,
                    Obj::Surface(SurfaceObj {
                        sid,
                        pending: Pending::default(),
                        scale: 1,
                        role: None,
                        entered: false,
                    }),
                )?;
            }
            ("wl_compositor", 1) => {
                let id = a.object()?;
                self.insert(cid, id, Obj::Region(Region::new()))?;
            }
            // wl_region
            ("wl_region", 0) => {
                self.remove(cid, obj);
            }
            ("wl_region", 1) | ("wl_region", 2) => {
                let r = Rect::new(a.int()?, a.int()?, a.int()?, a.int()?);
                if let Some(Obj::Region(g)) = self.client(cid).objects.get_mut(&obj) {
                    if op == 1 {
                        g.add(r)
                    } else {
                        g.subtract(r)
                    }
                }
            }
            // wl_surface
            ("wl_surface", _) => self.surface_request(cid, obj, op, &mut a)?,
            // wl_shm.create_pool(id, fd, size)
            ("wl_shm", 0) => {
                let id = a.object()?;
                let fd = self.take_fd(cid, obj)?;
                let size = a.int()?;
                if size <= 0 {
                    self.memory.close(fd);
                    return Err(perr(obj, 2, "invalid pool size"));
                }
                let pool = self
                    .memory
                    .map(fd, size as usize)
                    .ok_or_else(|| perr(obj, 2, "cannot map pool"))?;
                self.insert(cid, id, Obj::Pool(Rc::new(RefCell::new(pool))))?;
            }
            // wl_shm_pool.create_buffer(id, offset, width, height, stride, format)
            ("wl_shm_pool", 0) => {
                let id = a.object()?;
                let (offset, w, h, stride, fmt) =
                    (a.int()?, a.int()?, a.int()?, a.int()?, a.uint()?);
                let Some(Obj::Pool(pool)) = self.client(cid).objects.get(&obj) else {
                    unreachable!()
                };
                let pool = pool.clone();
                let format =
                    Format::from_wl(fmt).ok_or_else(|| perr(obj, 0, format!("format {fmt}")))?;
                let end = (offset as i64) + (stride as i64) * (h as i64 - 1) + (w as i64) * 4;
                if offset < 0
                    || w <= 0
                    || h <= 0
                    || stride < w.saturating_mul(4)
                    || end > pool.borrow().size() as i64
                {
                    return Err(perr(obj, 1, "invalid buffer geometry"));
                }
                self.insert(
                    cid,
                    id,
                    Obj::Buffer(BufferObj {
                        pool,
                        offset: offset as usize,
                        w,
                        h,
                        stride: stride as usize,
                        format,
                    }),
                )?;
            }
            ("wl_shm_pool", 1) => {
                self.remove(cid, obj);
            }
            ("wl_shm_pool", 2) => {
                let size = a.int()?;
                if let Some(Obj::Pool(p)) = self.client(cid).objects.get(&obj) {
                    let p = p.clone();
                    let ok = size > 0
                        && size as usize >= p.borrow().size()
                        && p.borrow_mut().resize(size as usize);
                    if !ok {
                        return Err(perr(obj, 2, "invalid pool resize"));
                    }
                }
            }
            ("wl_buffer", 0) => {
                self.remove(cid, obj);
            }
            ("wl_output", 0) => {
                self.remove(cid, obj);
            }
            // xdg_wm_base
            ("xdg_wm_base", 0) => {
                self.remove(cid, obj);
            }
            ("xdg_wm_base", 1) => {
                return Err(self.unsupported("xdg_wm_base", "create_positioner", obj))
            }
            ("xdg_wm_base", 2) => {
                let id = a.object()?;
                let surface = a.object()?;
                match self.client(cid).objects.get_mut(&surface) {
                    Some(Obj::Surface(s)) => {
                        if s.role.is_some() {
                            return Err(perr(obj, 0, "surface already has a role"));
                        }
                        s.role = Some(id);
                    }
                    _ => return Err(perr(obj, ERR_INVALID_OBJECT, "not a wl_surface")),
                }
                self.insert(
                    cid,
                    id,
                    Obj::XdgSurface(XdgSurfaceObj {
                        surface,
                        toplevel: None,
                        sent: None,
                        acked: false,
                    }),
                )?;
            }
            ("xdg_wm_base", 3) => {
                a.uint()?; // pong
            }
            // xdg_surface
            ("xdg_surface", 0) => {
                if let Some(Obj::XdgSurface(x)) = self.remove(cid, obj) {
                    if let Some(Obj::Surface(s)) = self.client(cid).objects.get_mut(&x.surface) {
                        s.role = None;
                        let sid = s.sid;
                        self.compositor.clear_toplevel(sid);
                    }
                }
            }
            ("xdg_surface", 1) => {
                let id = a.object()?;
                let surface = match self.client(cid).objects.get_mut(&obj) {
                    Some(Obj::XdgSurface(x)) => {
                        if x.toplevel.is_some() {
                            return Err(perr(obj, 2, "already constructed"));
                        }
                        x.toplevel = Some(id);
                        x.surface
                    }
                    _ => unreachable!(),
                };
                if let Some(Obj::Surface(s)) = self.client(cid).objects.get(&surface) {
                    let sid = s.sid;
                    self.compositor.set_toplevel(sid);
                }
                self.insert(cid, id, Obj::Toplevel { xdg: obj })?;
            }
            ("xdg_surface", 2) => return Err(self.unsupported("xdg_surface", "get_popup", obj)),
            ("xdg_surface", 3) => {
                // set_window_geometry: recorded by nobody yet; X01 draws no decorations
                // and places by the buffer, so the geometry has no visible effect.
                for _ in 0..4 {
                    a.int()?;
                }
            }
            ("xdg_surface", 4) => {
                let serial = a.uint()?;
                if let Some(Obj::XdgSurface(x)) = self.client(cid).objects.get_mut(&obj) {
                    if x.sent != Some(serial) {
                        return Err(perr(obj, 4, format!("ack of unknown serial {serial}")));
                    }
                    x.acked = true;
                }
            }
            // xdg_toplevel
            ("xdg_toplevel", 0) => {
                if let Some(Obj::Toplevel { xdg }) = self.remove(cid, obj) {
                    let surface = match self.client(cid).objects.get_mut(&xdg) {
                        Some(Obj::XdgSurface(x)) => {
                            x.toplevel = None;
                            Some(x.surface)
                        }
                        _ => None,
                    };
                    if let Some(Obj::Surface(s)) =
                        surface.and_then(|s| self.client(cid).objects.get(&s))
                    {
                        let sid = s.sid;
                        self.compositor.clear_toplevel(sid);
                    }
                }
            }
            ("xdg_toplevel", 1) => {
                if a.object()? != 0 {
                    return Err(self.unsupported("xdg_toplevel", "set_parent", obj));
                }
            }
            ("xdg_toplevel", 2) | ("xdg_toplevel", 3) => {
                let s = a.string()?.unwrap_or_default();
                let what = if op == 2 { "title" } else { "app_id" };
                self.log
                    .push(format!("CLIENT {cid} TOPLEVEL {obj} {what} {s:?}"));
            }
            ("xdg_toplevel", 7) | ("xdg_toplevel", 8) => {
                a.int()?; // size hints: no interactive resize in X01
                a.int()?;
            }
            ("xdg_toplevel", n) => {
                const NAMES: [&str; 14] = [
                    "destroy",
                    "set_parent",
                    "set_title",
                    "set_app_id",
                    "show_window_menu",
                    "move",
                    "resize",
                    "set_max_size",
                    "set_min_size",
                    "set_maximized",
                    "unset_maximized",
                    "set_fullscreen",
                    "unset_fullscreen",
                    "set_minimized",
                ];
                let name = NAMES.get(n as usize).copied().unwrap_or("?");
                return Err(self.unsupported("xdg_toplevel", name, obj));
            }
            (iface, n) => {
                return Err(perr(
                    obj,
                    ERR_INVALID_METHOD,
                    format!("{iface} has no request {n}"),
                ));
            }
        }
        if !a.done() {
            return Err(perr(obj, ERR_INVALID_METHOD, "trailing bytes in request"));
        }
        Ok(())
    }

    fn insert_callback_done(&mut self, cid: ClientId, cb: u32) -> Result<(), Fail> {
        // The callback lives only until `done`: create, fire, free.
        self.insert(cid, cb, Obj::Callback)?;
        let serial = self.next_serial();
        self.send(cid, Event::new(cb, 0).uint(serial));
        self.client(cid).objects.remove(&cb);
        self.send(cid, Event::new(DISPLAY, 1).uint(cb));
        Ok(())
    }

    fn bind(&mut self, cid: ClientId, iface: &str, id: u32) -> Result<(), Fail> {
        match iface {
            "wl_compositor" => self.insert(cid, id, Obj::Compositor)?,
            "wl_shm" => {
                self.insert(cid, id, Obj::Shm)?;
                self.send(cid, Event::new(id, 0).uint(0)); // argb8888
                self.send(cid, Event::new(id, 0).uint(1)); // xrgb8888
            }
            "wl_output" => {
                self.insert(cid, id, Obj::Output)?;
                let (w, h, s) = (
                    self.compositor.width(),
                    self.compositor.height(),
                    self.compositor.scale(),
                );
                // geometry: x, y, physical mm (about 220 dpi at scale 2), subpixel unknown, make, model, transform normal
                let mm = |px: i32| px * 254 / (1100 * s);
                self.send(
                    cid,
                    Event::new(id, 0)
                        .int(0)
                        .int(0)
                        .int(mm(w))
                        .int(mm(h))
                        .int(0)
                        .string("Tirol")
                        .string("guest framebuffer")
                        .int(0),
                );
                self.send(cid, Event::new(id, 1).uint(3).int(w).int(h).int(60_000)); // current|preferred
                self.send(cid, Event::new(id, 3).int(s));
                self.send(cid, Event::new(id, 2));
            }
            "xdg_wm_base" => self.insert(cid, id, Obj::WmBase)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn surface_request(
        &mut self,
        cid: ClientId,
        obj: u32,
        op: u16,
        a: &mut Args<'_>,
    ) -> Result<(), Fail> {
        fn pending<M: Memory>(s: &mut Server<M>, cid: ClientId, obj: u32) -> &mut SurfaceObj {
            match s.client(cid).objects.get_mut(&obj) {
                Some(Obj::Surface(x)) => x,
                _ => unreachable!(),
            }
        }
        match op {
            0 => {
                if let Some(Obj::Surface(s)) = self.remove(cid, obj) {
                    if s.role.is_some() {
                        return Err(perr(
                            DISPLAY,
                            ERR_INVALID_OBJECT,
                            "surface destroyed before its role",
                        ));
                    }
                    self.compositor.destroy_surface(s.sid);
                }
            }
            1 => {
                let buf = a.object()?;
                let (dx, dy) = (a.int()?, a.int()?);
                if dx != 0 || dy != 0 {
                    return Err(self.unsupported("wl_surface", "attach(offset)", obj));
                }
                if buf != 0 && !matches!(self.client(cid).objects.get(&buf), Some(Obj::Buffer(_))) {
                    return Err(perr(obj, ERR_INVALID_OBJECT, "not a wl_buffer"));
                }
                pending(self, cid, obj).pending.attach = Some((buf != 0).then_some(buf));
            }
            2 | 9 => {
                let r = Rect::new(a.int()?, a.int()?, a.int()?, a.int()?);
                let p = &mut pending(self, cid, obj).pending;
                if op == 2 {
                    p.surface_damage.push(r)
                } else {
                    p.buffer_damage.push(r)
                }
            }
            3 => {
                let cb = a.object()?;
                self.insert(cid, cb, Obj::Callback)?;
                pending(self, cid, obj).pending.frames.push(cb);
            }
            // Opaque and input regions are hints: no input exists before X04 and the
            // CPU path does not skip occluded pixels yet, so both are inert.
            4 | 5 => {
                a.object()?;
            }
            6 => self.commit(cid, obj)?,
            7 => {
                if a.int()? != 0 {
                    return Err(self.unsupported("wl_surface", "set_buffer_transform", obj));
                }
            }
            8 => {
                let s = a.int()?;
                if s < 1 {
                    return Err(perr(obj, 0, "invalid scale"));
                }
                pending(self, cid, obj).pending.scale = Some(s);
            }
            n => {
                return Err(perr(
                    obj,
                    ERR_INVALID_METHOD,
                    format!("wl_surface has no request {n}"),
                ))
            }
        }
        Ok(())
    }

    fn commit(&mut self, cid: ClientId, obj: u32) -> Result<(), Fail> {
        let c = self.clients.get_mut(&cid).expect("live client");
        let Some(Obj::Surface(s)) = c.objects.get_mut(&obj) else {
            unreachable!()
        };
        let p = core::mem::take(&mut s.pending);
        if let Some(sc) = p.scale {
            s.scale = sc;
        }
        let (sid, scale, role) = (s.sid, s.scale, s.role);
        c.waiting_frames.extend(p.frames);

        // xdg rules: no buffer before the first configure is acked; the first
        // commit of a toplevel gets the initial configure.
        let mut configure = None;
        if let Some(x) = role {
            let Some(Obj::XdgSurface(xs)) = c.objects.get_mut(&x) else {
                unreachable!()
            };
            if xs.toplevel.is_none() {
                return Err(perr(x, 1, "commit before the role object"));
            }
            if matches!(p.attach, Some(Some(_))) && !xs.acked {
                return Err(perr(x, 3, "buffer attached before ack_configure"));
            }
            if xs.sent.is_none() {
                configure = Some((x, xs.toplevel.unwrap()));
            }
        }
        if let Some((x, tl)) = configure {
            let serial = self.next_serial();
            let c = self.client(cid);
            Event::new(tl, 0).int(0).int(0).array(&[]).write(&mut c.out);
            Event::new(x, 0).uint(serial).write(&mut c.out);
            if let Some(Obj::XdgSurface(xs)) = c.objects.get_mut(&x) {
                xs.sent = Some(serial);
            }
            self.log.push(format!(
                "CLIENT {cid} CONFIGURE surface {obj} serial {serial}"
            ));
        }

        let c = self.clients.get(&cid).expect("live client");
        let buf = match p.attach {
            Some(Some(b)) => match c.objects.get(&b) {
                Some(Obj::Buffer(bo)) => Some((b, bo)),
                _ => {
                    return Err(perr(
                        obj,
                        ERR_INVALID_OBJECT,
                        "buffer destroyed before commit",
                    ))
                }
            },
            _ => None,
        };
        let was_mapped = self.compositor.is_mapped(sid);
        let result = {
            let src = buf.map(|(_, b)| ShmSource {
                b,
                pool: b.pool.borrow(),
            });
            let attach = match (&p.attach, &src) {
                (None, _) => Attach::Keep,
                (Some(None), _) => Attach::Null,
                (Some(Some(_)), Some(s)) => Attach::Buffer(s as &dyn PixelSource),
                (Some(Some(_)), None) => unreachable!(),
            };
            self.compositor.commit(
                sid,
                Commit {
                    attach,
                    buffer_damage: p.buffer_damage,
                    surface_damage: p.surface_damage,
                    buffer_scale: scale,
                },
            )
        };
        match result {
            Ok(()) => {}
            Err(CommitError::BadSize) => {
                return Err(perr(obj, 2, "buffer size not a multiple of the scale"))
            }
            Err(CommitError::BadScale) => return Err(perr(obj, 0, "invalid scale")),
            Err(CommitError::Fault) => {
                return Err(perr(obj, ERR_IMPLEMENTATION, "client memory unreadable"))
            }
            Err(CommitError::UnknownSurface) => unreachable!(),
        }
        // The pixels were copied into the compositor's texture: release at once.
        if let Some((b, _)) = buf {
            self.send(cid, Event::new(b, 0));
        }
        if !was_mapped && self.compositor.is_mapped(sid) {
            let r = self.compositor.view_rect(sid);
            self.log.push(format!(
                "CLIENT {cid} MAP surface {obj} at {},{} size {}x{} (output px)",
                r.x, r.y, r.w, r.h
            ));
            let outputs: Vec<u32> = self
                .client(cid)
                .objects
                .iter()
                .filter(|(_, o)| matches!(o, Obj::Output))
                .map(|(id, _)| *id)
                .collect();
            let entered = match self.client(cid).objects.get_mut(&obj) {
                Some(Obj::Surface(s)) => core::mem::replace(&mut s.entered, true),
                _ => true,
            };
            if !entered {
                for o in outputs {
                    self.send(cid, Event::new(obj, 0).uint(o));
                }
            }
        }
        Ok(())
    }

    /// Composites the damage into `fb`, then fires pending frame callbacks.
    pub fn render(&mut self, fb: &mut FrameBuffer<'_>, time_ms: u32) -> Region {
        let painted = self.compositor.render(fb);
        for c in self.clients.values_mut() {
            if c.dead {
                continue;
            }
            for cb in core::mem::take(&mut c.waiting_frames) {
                Event::new(cb, 0).uint(time_ms).write(&mut c.out);
                c.objects.remove(&cb);
                Event::new(DISPLAY, 1).uint(cb).write(&mut c.out);
            }
        }
        painted
    }

    /// True if a render would paint something or fire a callback.
    pub fn wants_render(&self) -> bool {
        !self.compositor.damage().is_empty()
            || self.clients.values().any(|c| !c.waiting_frames.is_empty())
    }
}
