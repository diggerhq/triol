//! In-memory Wayland client for guest runs.
//!
//! Until the Tirol runtime has sockets and threads for a real client (F03),
//! the guest drives the protocol server with this script. It encodes the
//! same wire requests as `client/tirol-wl-test.c` would send, in the same
//! order (registry, binds, two xdg toplevels, the damaged update, frame
//! callbacks), and decodes the events the server sends back. Shared-memory
//! pools are plain buffers; an "fd" is an index into [`ScriptMemory`]. The
//! scene is `vectors/scene.json`, which check.py renders independently.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::server::{ClientId, Memory, PoolMem, Server};
use crate::wire::{next_message, Args, Event};

type Buf = Rc<RefCell<Vec<u8>>>;

/// Pools backed by buffers the script keeps writing to, like a shared memfd.
#[derive(Default)]
pub struct ScriptMemory {
    slots: Vec<Option<Buf>>,
}

impl ScriptMemory {
    /// Registers a buffer and returns the descriptor that names it.
    fn add(&mut self, b: Buf) -> i32 {
        self.slots.push(Some(b));
        (self.slots.len() - 1) as i32
    }
}

struct View {
    buf: Buf,
    size: usize,
}

impl PoolMem for View {
    fn size(&self) -> usize {
        self.size
    }
    fn read(&self, offset: usize, out: &mut [u8]) -> bool {
        let b = self.buf.borrow();
        match offset.checked_add(out.len()) {
            Some(end) if end <= self.size && end <= b.len() => {
                out.copy_from_slice(&b[offset..end]);
                true
            }
            _ => false,
        }
    }
    fn resize(&mut self, size: usize) -> bool {
        if size < self.size || size > self.buf.borrow().len() {
            return false;
        }
        self.size = size;
        true
    }
}

impl Memory for ScriptMemory {
    fn map(&mut self, fd: i32, size: usize) -> Option<Box<dyn PoolMem>> {
        let buf = self.slots.get_mut(fd as usize)?.take()?;
        if size > buf.borrow().len() {
            return None;
        }
        Some(Box::new(View { buf, size }))
    }
    fn close(&mut self, fd: i32) {
        if let Some(s) = self.slots.get_mut(fd as usize) {
            *s = None;
        }
    }
}

// Opcodes from wayland.xml and xdg-shell.xml (requests, then events).
const DISPLAY: u32 = 1;
const DISPLAY_GET_REGISTRY: u16 = 1;
const REGISTRY_BIND: u16 = 0;
const COMPOSITOR_CREATE_SURFACE: u16 = 0;
const SHM_CREATE_POOL: u16 = 0;
const POOL_CREATE_BUFFER: u16 = 0;
const POOL_DESTROY: u16 = 1;
const SURFACE_ATTACH: u16 = 1;
const SURFACE_DAMAGE: u16 = 2;
const SURFACE_FRAME: u16 = 3;
const SURFACE_COMMIT: u16 = 6;
const SURFACE_SET_BUFFER_SCALE: u16 = 8;
const SURFACE_DAMAGE_BUFFER: u16 = 9;
const WM_GET_XDG_SURFACE: u16 = 2;
const WM_PONG: u16 = 3;
const XDG_SURFACE_GET_TOPLEVEL: u16 = 1;
const XDG_SURFACE_ACK_CONFIGURE: u16 = 4;
const TOPLEVEL_SET_TITLE: u16 = 2;
const EV_DISPLAY_ERROR: u16 = 0;
const EV_REGISTRY_GLOBAL: u16 = 0;
const EV_SHM_FORMAT: u16 = 0;
const EV_OUTPUT_SCALE: u16 = 3;
const EV_WM_PING: u16 = 0;
const EV_XDG_SURFACE_CONFIGURE: u16 = 0;
const EV_CALLBACK_DONE: u16 = 0;
const XRGB8888: u32 = 1;
const ARGB8888: u32 = 0;

struct Win {
    surface: u32,
    xdg: u32,
    buffer: u32,
    px: Buf,
    w: i32,
    h: i32,
}

impl Win {
    fn fill(&self, x: i32, y: i32, rw: i32, rh: i32, c: u32) {
        let mut p = self.px.borrow_mut();
        for j in y..y + rh {
            for i in x..x + rw {
                let o = ((j * self.w + i) * 4) as usize;
                p[o..o + 4].copy_from_slice(&c.to_le_bytes());
            }
        }
    }
}

struct Script<'a, R: FnMut(&mut Server<ScriptMemory>)> {
    s: &'a mut Server<ScriptMemory>,
    render: R,
    cid: ClientId,
    out: Vec<u8>,
    next: u32,
    wm: u32,
    log: Vec<String>,
    globals: Vec<(u32, String)>,
    formats: Vec<u32>,
    scale: i32,
    configured: Option<(u32, u32)>,
    done: Vec<u32>,
    xdgs: Vec<u32>,
}

impl<R: FnMut(&mut Server<ScriptMemory>)> Script<'_, R> {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn req(&mut self, e: Event) {
        e.write(&mut self.out);
    }

    /// Sends what is queued, lets the compositor render if it wants to (as
    /// the host loop does after each read), and handles the events.
    fn flush(&mut self) -> Result<(), String> {
        let mut input = core::mem::take(&mut self.out);
        self.s.dispatch(self.cid, &mut input);
        if self.s.wants_render() {
            (self.render)(self.s);
        }
        self.log.extend(self.s.take_log());
        let ev = self.s.take_output(self.cid);
        let mut at = 0;
        while at < ev.len() {
            let (m, n) = next_message(&ev[at..]).map_err(|e| format!("bad event: {e:?}"))?;
            at += n;
            let mut a = Args::new(m.body);
            let bad = |e| format!("bad event args: {e:?}");
            match (m.sender, m.opcode) {
                (DISPLAY, EV_DISPLAY_ERROR) => {
                    let (obj, code) = (a.object().map_err(bad)?, a.uint().map_err(bad)?);
                    let msg = a.string().map_err(bad)?.unwrap_or_default();
                    return Err(format!("protocol error object {obj} code {code}: {msg}"));
                }
                (2, EV_REGISTRY_GLOBAL) => {
                    let name = a.uint().map_err(bad)?;
                    let iface = a.string().map_err(bad)?.unwrap_or_default();
                    self.globals.push((name, iface));
                }
                (o, _) if o == self.wm && m.opcode == EV_WM_PING => {
                    let serial = a.uint().map_err(bad)?;
                    let wm = self.wm;
                    self.req(Event::new(wm, WM_PONG).uint(serial));
                }
                (o, op) => self.other(o, op, &mut a).map_err(bad)?,
            }
        }
        if !self.out.is_empty() {
            return self.flush();
        }
        Ok(())
    }

    fn other(&mut self, o: u32, op: u16, a: &mut Args<'_>) -> Result<(), crate::wire::WireError> {
        // Interpreted by which object sent it; ids are tracked by the caller.
        match op {
            EV_SHM_FORMAT if o == 4 => self.formats.push(a.uint()?),
            EV_OUTPUT_SCALE if o == 6 => self.scale = a.int()?,
            EV_XDG_SURFACE_CONFIGURE if self.is_xdg(o) => self.configured = Some((o, a.uint()?)),
            EV_CALLBACK_DONE => self.done.push(o),
            _ => {}
        }
        Ok(())
    }

    fn is_xdg(&self, o: u32) -> bool {
        self.xdgs.contains(&o)
    }

    fn bind(&mut self, iface: &str, version: u32) -> Result<u32, String> {
        let name = self
            .globals
            .iter()
            .find(|g| g.1 == iface)
            .map(|g| g.0)
            .ok_or_else(|| format!("missing global {iface}"))?;
        let id = self.id();
        self.req(
            Event::new(2, REGISTRY_BIND)
                .uint(name)
                .string(iface)
                .uint(version)
                .uint(id),
        );
        Ok(id)
    }

    fn open(&mut self, title: &str, w: i32, h: i32, format: u32) -> Result<Win, String> {
        let surface = self.id();
        self.req(Event::new(3, COMPOSITOR_CREATE_SURFACE).uint(surface));
        let xdg = self.id();
        self.xdgs.push(xdg);
        let wm = self.wm;
        self.req(Event::new(wm, WM_GET_XDG_SURFACE).uint(xdg).uint(surface));
        let top = self.id();
        self.req(Event::new(xdg, XDG_SURFACE_GET_TOPLEVEL).uint(top));
        self.req(Event::new(top, TOPLEVEL_SET_TITLE).string(title));
        self.req(Event::new(surface, SURFACE_COMMIT));
        self.configured = None;
        self.flush()?;
        let Some((x, serial)) = self.configured.filter(|c| c.0 == xdg) else {
            return Err(format!("{title}: no configure"));
        };
        self.req(Event::new(x, XDG_SURFACE_ACK_CONFIGURE).uint(serial));

        let (stride, size) = (w * 4, w * h * 4);
        let px: Buf = Rc::new(RefCell::new(vec![0u8; size as usize]));
        let fd = self.s.memory().add(px.clone());
        self.s.push_fd(self.cid, fd);
        let pool = self.id();
        self.req(Event::new(4, SHM_CREATE_POOL).uint(pool).int(size));
        let buffer = self.id();
        self.req(
            Event::new(pool, POOL_CREATE_BUFFER)
                .uint(buffer)
                .int(0)
                .int(w)
                .int(h)
                .int(stride)
                .uint(format),
        );
        self.req(Event::new(pool, POOL_DESTROY));
        Ok(Win {
            surface,
            xdg,
            buffer,
            px,
            w,
            h,
        })
    }

    fn commit_and_wait(&mut self, w: &Win) -> Result<(), String> {
        let cb = self.id();
        self.req(Event::new(w.surface, SURFACE_FRAME).uint(cb));
        self.req(Event::new(w.surface, SURFACE_COMMIT));
        self.done.clear();
        self.flush()?;
        if !self.done.contains(&cb) {
            return Err(format!("no frame callback for surface {}", w.surface));
        }
        Ok(())
    }
}

/// Runs the scene against `server` as client 1 and returns the client's
/// progress lines (the C client's stdout) followed by the server log.
/// `render` is called whenever the compositor has damage or callbacks.
pub fn run_scene<R: FnMut(&mut Server<ScriptMemory>)>(
    server: &mut Server<ScriptMemory>,
    render: R,
) -> Result<Vec<String>, (Vec<String>, String)> {
    let cid = server.add_client();
    let mut sc = Script {
        s: server,
        render,
        cid,
        out: Vec::new(),
        next: 1,
        wm: 0,
        log: Vec::new(),
        globals: Vec::new(),
        formats: Vec::new(),
        scale: 0,
        configured: None,
        done: Vec::new(),
        xdgs: Vec::new(),
    };
    match steps(&mut sc) {
        Ok(()) => Ok(sc.log),
        Err(e) => {
            sc.log.extend(sc.s.take_log());
            Err((sc.log, e))
        }
    }
}

fn steps<R: FnMut(&mut Server<ScriptMemory>)>(sc: &mut Script<'_, R>) -> Result<(), String> {
    let registry = sc.id();
    sc.req(Event::new(DISPLAY, DISPLAY_GET_REGISTRY).uint(registry));
    sc.flush()?;
    // Fixed ids so events can be told apart: 3 compositor, 4 shm, 5 wm, 6 output.
    let ids = [
        sc.bind("wl_compositor", 4)?,
        sc.bind("wl_shm", 1)?,
        sc.bind("xdg_wm_base", 1)?,
        sc.bind("wl_output", 2)?,
    ];
    if ids != [3, 4, 5, 6] {
        return Err(format!("unexpected ids {ids:?}"));
    }
    sc.wm = 5;
    sc.flush()?;
    if !sc.formats.contains(&ARGB8888) || !sc.formats.contains(&XRGB8888) {
        return Err("wl_shm lacks argb8888/xrgb8888".into());
    }
    if sc.scale < 1 {
        return Err("no wl_output scale".into());
    }
    let scale = sc.scale;
    sc.log.push(format!("OUTPUT SCALE {scale}"));

    // A: HiDPI-aware, buffer scale follows the output.
    let a = sc.open("tirol-wl-test A", 200 * scale, 150 * scale, XRGB8888)?;
    {
        let mut p = a.px.borrow_mut();
        for y in 0..a.h {
            for x in 0..a.w {
                let c: u32 = if (x / 20 + y / 20) % 2 == 1 {
                    0x00e0_e0e0
                } else {
                    0x0030_60a0
                };
                let o = ((y * a.w + x) * 4) as usize;
                p[o..o + 4].copy_from_slice(&c.to_le_bytes());
            }
        }
    }
    sc.req(Event::new(a.surface, SURFACE_SET_BUFFER_SCALE).int(scale));
    sc.req(
        Event::new(a.surface, SURFACE_ATTACH)
            .uint(a.buffer)
            .int(0)
            .int(0),
    );
    sc.req(
        Event::new(a.surface, SURFACE_DAMAGE_BUFFER)
            .int(0)
            .int(0)
            .int(a.w)
            .int(a.h),
    );
    sc.commit_and_wait(&a)?;
    sc.log.push("MAPPED A".into());

    // B: legacy scale 1, translucent premultiplied ARGB.
    let b = sc.open("tirol-wl-test B", 120, 80, ARGB8888)?;
    b.fill(0, 0, b.w, b.h, 0x8080_0040);
    b.fill(10, 10, 20, 20, 0xfff0_f0f0);
    sc.req(
        Event::new(b.surface, SURFACE_ATTACH)
            .uint(b.buffer)
            .int(0)
            .int(0),
    );
    sc.req(
        Event::new(b.surface, SURFACE_DAMAGE)
            .int(0)
            .int(0)
            .int(b.w)
            .int(b.h),
    );
    sc.commit_and_wait(&b)?;
    sc.log.push("MAPPED B".into());

    // Update A: the same buffer is re-attached after its release.
    a.fill(40, 40, 120, 80, 0x00d0_a000);
    a.fill(300, 200, 60, 60, 0x0000_a070);
    sc.req(
        Event::new(a.surface, SURFACE_ATTACH)
            .uint(a.buffer)
            .int(0)
            .int(0),
    );
    sc.req(
        Event::new(a.surface, SURFACE_DAMAGE_BUFFER)
            .int(40)
            .int(40)
            .int(120)
            .int(80),
    );
    sc.req(
        Event::new(a.surface, SURFACE_DAMAGE)
            .int(300 / scale)
            .int(200 / scale)
            .int(60 / scale)
            .int(60 / scale),
    );
    sc.commit_and_wait(&a)?;
    let _ = a.xdg;
    sc.log.push("TIROL CLIENT DONE".into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fb::FrameBuffer;
    use crate::scene::Compositor;

    fn run() -> (Vec<u8>, Vec<String>) {
        let mut fb = vec![0u8; 800 * 600 * 4];
        let mut server = Server::new(
            Compositor::new(800, 600, 2, 0x1d2b36),
            ScriptMemory::default(),
        );
        let log = run_scene(&mut server, |s| {
            s.render(&mut FrameBuffer::new(&mut fb, 800, 600, 3200), 0);
        })
        .unwrap_or_else(|(l, e)| panic!("{e}\n{}", l.join("\n")));
        (fb, log)
    }

    fn px(fb: &[u8], x: usize, y: usize) -> u32 {
        let o = (y * 800 + x) * 4;
        u32::from_le_bytes(fb[o..o + 4].try_into().unwrap()) & 0xff_ffff
    }

    #[test]
    fn scene_maps_both_windows_without_errors() {
        let (fb, log) = run();
        assert_eq!(
            log.iter().filter(|l| l.contains(" MAP surface ")).count(),
            2,
            "{log:?}"
        );
        assert!(!log
            .iter()
            .any(|l| l.contains("ERROR") || l.contains("UNSUPPORTED")));
        assert_eq!(log.last().map(String::as_str), Some("TIROL CLIENT DONE"));
        assert_eq!(px(&fb, 0, 0), 0x1d2b36);
        // A's buffer-damaged update at output 64+40, 48+40.
        let yellow = px(&fb, 104, 88);
        if cfg!(feature = "drop-damage") {
            assert_eq!(yellow, 0x3060a0, "stale checker expected");
        } else {
            assert_eq!(yellow, 0xd0a000);
        }
        // The surface-damaged update always lands (output 64+300.., 48+200.., clear of B).
        assert_eq!(px(&fb, 404, 298), 0x00a070);
    }

    #[test]
    fn pool_reads_are_bounded() {
        let mut m = ScriptMemory::default();
        let fd = m.add(Rc::new(RefCell::new(vec![7u8; 16])));
        assert!(m.map(fd, 32).is_none() || m.slots[fd as usize].is_none());
        let fd = m.add(Rc::new(RefCell::new(vec![7u8; 16])));
        let mut p = m.map(fd, 8).unwrap();
        let mut out = [0u8; 4];
        assert!(p.read(4, &mut out));
        assert!(!p.read(6, &mut out));
        assert!(p.resize(16));
        assert!(!p.resize(17));
        assert!(m.map(fd, 8).is_none(), "an fd maps once");
    }
}
