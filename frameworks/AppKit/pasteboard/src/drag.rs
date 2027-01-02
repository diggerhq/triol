//! Drag and drop across processes: `NSDraggingSource`, `NSDraggingDestination`,
//! `NSDraggingInfo`, and the routing a window server does between them.
//!
//! The dragged data goes on the drag pasteboard (`Apple CFPasteboard drag`)
//! through the pboard service like any other pasteboard. Only small control
//! messages travel between processes, as encoded [`Msg`] bytes through an
//! [`Endpoint`]: the router never holds a pointer into an app.
//!
//! Wire format (Tirol v0, original), little-endian:
//! `v:u8 = 0, kind:u8, 0:u16, session:u32`, then per kind the fields listed on
//! [`Msg`]. Strings are `len:u16` + bytes (at most [`MAX_NAME`]). Replies are
//! `v:u8 = 0, kind:u8 = REPLY, 0:u16, a:u32, b:u32`.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::pasteboard::{Item, Pasteboard};
use crate::service::Pboard;
use crate::{unsupported, Error, Host};

/// `NSDragOperation`. A mask of these; a destination answers one.
pub type Operation = u32;
pub const NONE: Operation = 0;
pub const COPY: Operation = 1;
pub const LINK: Operation = 2;
pub const GENERIC: Operation = 4;
pub const PRIVATE: Operation = 8;
pub const MOVE: Operation = 16;
pub const DELETE: Operation = 32;
pub const EVERY: Operation = u32::MAX;

/// `NSEventModifierFlags` bits the drag looks at.
pub const MOD_CONTROL: u64 = 1 << 18;
pub const MOD_OPTION: u64 = 1 << 19;
pub const MOD_COMMAND: u64 = 1 << 20;

/// `NSDraggingContext`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    OutsideApplication = 0,
    WithinApplication = 1,
}

/// `draggingSourceOperationMask`: the source's mask narrowed by the modifier
/// keys held. Control, or Option with Command, asks for a link; Option alone
/// for a copy; Command alone for a generic (move) operation. The mapping is
/// from AppKit's documentation, not yet checked against a Mac capture.
pub fn restrict(mask: Operation, modifiers: u64) -> Operation {
    let ctrl = modifiers & MOD_CONTROL != 0;
    let opt = modifiers & MOD_OPTION != 0;
    let cmd = modifiers & MOD_COMMAND != 0;
    if ctrl || (opt && cmd) {
        mask & LINK
    } else if opt {
        mask & COPY
    } else if cmd {
        mask & GENERIC
    } else {
        mask
    }
}

/// A destination's answer counts only if it is exactly one operation the mask
/// allows; anything else is `NONE`.
pub fn accept(answer: Operation, mask: Operation) -> Operation {
    if answer.count_ones() == 1 && answer & mask == answer {
        answer
    } else {
        NONE
    }
}

/// `NSDraggingInfo` as a destination sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragInfo {
    pub session: u32,
    /// `draggingSequenceNumber`.
    pub sequence: u32,
    pub window: u32,
    /// `draggingLocation`, window coordinates in whole points.
    pub x: i32,
    pub y: i32,
    /// `draggingSourceOperationMask` (already narrowed by modifiers).
    pub mask: Operation,
    /// `draggingPasteboard` name; read it with a `Pasteboard` of this process.
    pub board: String,
}

/// `NSDraggingDestination`.
pub trait DraggingDestination {
    fn entered(&mut self, info: &DragInfo) -> Operation;
    /// Default: keep answering as `entered` did.
    fn updated(&mut self, info: &DragInfo) -> Operation {
        self.entered(info)
    }
    fn exited(&mut self, _info: &DragInfo) {}
    fn prepare(&mut self, _info: &DragInfo) -> bool {
        true
    }
    fn perform(&mut self, info: &DragInfo) -> bool;
    fn conclude(&mut self, _info: &DragInfo) {}
}

/// `NSDraggingSource`.
pub trait DraggingSource {
    /// `draggingSession:sourceOperationMaskForDraggingContext:`.
    fn operation_mask(&mut self, context: Context) -> Operation;
    /// `draggingSession:endedAtPoint:operation:` (screen coordinates).
    fn ended(&mut self, x: i32, y: i32, op: Operation);
}

pub const MAX_NAME: usize = 128;

const K_ENTERED: u8 = 1;
const K_UPDATED: u8 = 2;
const K_EXITED: u8 = 3;
const K_PERFORM: u8 = 4;
const K_SOURCE_MASK: u8 = 5;
const K_ENDED: u8 = 6;
const K_REPLY: u8 = 0x80;

/// Control messages between the router and a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// `seq:u32 window:u32 x:i32 y:i32 mask:u32 board` → reply `a` = operation.
    Entered(DragInfo),
    /// As `Entered`.
    Updated(DragInfo),
    /// As `Entered`, no reply value.
    Exited(DragInfo),
    /// As `Entered` → reply `a` = prepare accepted, `b` = perform succeeded.
    Perform(DragInfo),
    /// `context:u32` → reply `a` = mask.
    SourceMask { session: u32, context: Context },
    /// `x:i32 y:i32 op:u32`.
    Ended {
        session: u32,
        x: i32,
        y: i32,
        op: Operation,
    },
}

struct Rd<'a>(&'a [u8]);
impl Rd<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(self.u32()? as i32)
    }
    fn str(&mut self) -> Option<String> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize;
        if n > MAX_NAME {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

fn head(out: &mut Vec<u8>, kind: u8, session: u32) {
    out.extend_from_slice(&[0, kind, 0, 0]);
    out.extend_from_slice(&session.to_le_bytes());
}

fn put_info(out: &mut Vec<u8>, i: &DragInfo) {
    for v in [i.sequence, i.window, i.x as u32, i.y as u32, i.mask] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let b = i.board.as_bytes();
    let n = b.len().min(MAX_NAME);
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.extend_from_slice(&b[..n]);
}

impl Msg {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        match self {
            Msg::Entered(i) | Msg::Updated(i) | Msg::Exited(i) | Msg::Perform(i) => {
                let k = match self {
                    Msg::Entered(_) => K_ENTERED,
                    Msg::Updated(_) => K_UPDATED,
                    Msg::Exited(_) => K_EXITED,
                    _ => K_PERFORM,
                };
                head(&mut o, k, i.session);
                put_info(&mut o, i);
            }
            Msg::SourceMask { session, context } => {
                head(&mut o, K_SOURCE_MASK, *session);
                o.extend_from_slice(&(*context as u32).to_le_bytes());
            }
            Msg::Ended { session, x, y, op } => {
                head(&mut o, K_ENDED, *session);
                for v in [*x as u32, *y as u32, *op] {
                    o.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        o
    }

    /// `Err(kind)` for an unknown kind, `Err(0xff)` for a malformed message.
    pub fn decode(b: &[u8]) -> Result<Msg, u8> {
        let mut r = Rd(b);
        let h = r.take(4).ok_or(0xffu8)?;
        if h[0] != 0 || h[2] != 0 || h[3] != 0 {
            return Err(0xff);
        }
        let kind = h[1];
        let session = r.u32().ok_or(0xffu8)?;
        let m = match kind {
            K_ENTERED | K_UPDATED | K_EXITED | K_PERFORM => {
                let info = (|| {
                    Some(DragInfo {
                        session,
                        sequence: r.u32()?,
                        window: r.u32()?,
                        x: r.i32()?,
                        y: r.i32()?,
                        mask: r.u32()?,
                        board: r.str()?,
                    })
                })()
                .ok_or(0xffu8)?;
                match kind {
                    K_ENTERED => Msg::Entered(info),
                    K_UPDATED => Msg::Updated(info),
                    K_EXITED => Msg::Exited(info),
                    _ => Msg::Perform(info),
                }
            }
            K_SOURCE_MASK => Msg::SourceMask {
                session,
                context: match r.u32().ok_or(0xffu8)? {
                    0 => Context::OutsideApplication,
                    1 => Context::WithinApplication,
                    _ => return Err(0xff),
                },
            },
            K_ENDED => Msg::Ended {
                session,
                x: r.i32().ok_or(0xffu8)?,
                y: r.i32().ok_or(0xffu8)?,
                op: r.u32().ok_or(0xffu8)?,
            },
            k => return Err(k),
        };
        if !r.0.is_empty() {
            return Err(0xff);
        }
        Ok(m)
    }
}

pub fn reply(a: u32, b: u32) -> Vec<u8> {
    let mut o = Vec::new();
    head(&mut o, K_REPLY, a);
    o.extend_from_slice(&b.to_le_bytes());
    o
}

/// `(a, b)` of a reply, `None` if malformed.
pub fn parse_reply(r: &[u8]) -> Option<(u32, u32)> {
    if r.len() != 12 || r[..4] != [0, K_REPLY, 0, 0] {
        return None;
    }
    Some((
        u32::from_le_bytes(r[4..8].try_into().ok()?),
        u32::from_le_bytes(r[8..12].try_into().ok()?),
    ))
}

/// The drag half of one process: its destination windows and live sources.
#[derive(Default)]
pub struct DragClient {
    destinations: Vec<(u32, Box<dyn DraggingDestination>)>,
    sources: Vec<(u32, Box<dyn DraggingSource>)>,
}

impl DragClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// `registerForDraggedTypes:` on a window (the type filter is the
    /// destination's own business in this slice).
    pub fn register_destination(&mut self, window: u32, d: Box<dyn DraggingDestination>) {
        self.destinations.retain(|(w, _)| *w != window);
        self.destinations.push((window, d));
    }

    /// `beginDraggingSessionWithItems:event:source:`, the process side: put the
    /// items on the drag pasteboard and keep the source for `session` (which the
    /// router handed out).
    pub fn begin<S: Pboard, H: Host>(
        &mut self,
        drag_board: &mut Pasteboard<S, H>,
        session: u32,
        items: Vec<Item>,
        source: Box<dyn DraggingSource>,
    ) -> Result<(), Error> {
        drag_board.clear_contents()?;
        drag_board.write_objects(items)?;
        self.sources.retain(|(s, _)| *s != session);
        self.sources.push((session, source));
        Ok(())
    }

    /// Handle one message from the router; the reply bytes, if the message has
    /// one. Unknown kinds trap as `drag_msg_<kind>`.
    pub fn handle<H: Host>(&mut self, host: &mut H, msg: &[u8]) -> Option<Vec<u8>> {
        let m = match Msg::decode(msg) {
            Ok(m) => m,
            Err(0xff) => return None,
            Err(k) => {
                let mut w = String::from("drag_msg_");
                w.push_str(&k.to_string());
                host.unsupported(&w);
                return None;
            }
        };
        match m {
            Msg::Entered(i) | Msg::Updated(i) | Msg::Exited(i) | Msg::Perform(i)
                if !self.destinations.iter().any(|(w, _)| *w == i.window) =>
            {
                Some(reply(NONE, 0))
            }
            Msg::Entered(i) => Some(reply(self.dest(i.window).entered(&i), 0)),
            Msg::Updated(i) => Some(reply(self.dest(i.window).updated(&i), 0)),
            Msg::Exited(i) => {
                self.dest(i.window).exited(&i);
                None
            }
            Msg::Perform(i) => {
                let d = self.dest(i.window);
                if !d.prepare(&i) {
                    return Some(reply(0, 0));
                }
                let ok = d.perform(&i);
                if ok {
                    d.conclude(&i);
                }
                Some(reply(1, ok as u32))
            }
            Msg::SourceMask { session, context } => {
                let m = self
                    .sources
                    .iter_mut()
                    .find(|(s, _)| *s == session)
                    .map(|(_, s)| s.operation_mask(context))
                    .unwrap_or(NONE);
                Some(reply(m, 0))
            }
            Msg::Ended { session, x, y, op } => {
                if let Some(pos) = self.sources.iter().position(|(s, _)| *s == session) {
                    let (_, mut s) = self.sources.remove(pos);
                    s.ended(x, y, op);
                }
                None
            }
        }
    }

    fn dest(&mut self, window: u32) -> &mut Box<dyn DraggingDestination> {
        // Callers check presence first.
        &mut self
            .destinations
            .iter_mut()
            .find(|(w, _)| *w == window)
            .expect("destination checked")
            .1
    }
}

/// Delivers a message to a process and returns its reply. `None` when the
/// process is gone or sent no reply.
pub trait Endpoint {
    fn call(&mut self, pid: u32, msg: &[u8]) -> Option<Vec<u8>>;
}

/// Window hit testing (U01 / X02): the process and window under a screen point.
pub trait Windows {
    fn hit(&self, x: i32, y: i32) -> Option<(u32, u32)>;
}

struct Session {
    id: u32,
    source_pid: u32,
    board: String,
    sequence: u32,
    target: Option<(u32, u32)>,
    last: Operation,
    mask: Operation,
    masks: [Option<Operation>; 2],
}

/// The window-server side of a drag: tracks the one live session, asks the
/// source for its mask, and drives the destinations under the cursor.
#[derive(Default)]
pub struct Router {
    next: u32,
    live: Option<Session>,
}

impl Router {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a session for `source_pid` over `board`. One drag at a time: a new
    /// one replaces (and does not end) an abandoned one.
    pub fn begin(&mut self, source_pid: u32, board: &str) -> Result<u32, Error> {
        if board.is_empty() || board.len() > MAX_NAME {
            return Err(Error::Invalid("board"));
        }
        self.next = self.next.wrapping_add(1).max(1);
        self.live = Some(Session {
            id: self.next,
            source_pid,
            board: board.to_string(),
            sequence: self.next,
            target: None,
            last: NONE,
            mask: NONE,
            masks: [None, None],
        });
        Ok(self.next)
    }

    fn mask<E: Endpoint>(s: &mut Session, ep: &mut E, pid: u32) -> Operation {
        let ctx = if pid == s.source_pid {
            Context::WithinApplication
        } else {
            Context::OutsideApplication
        };
        if let Some(m) = s.masks[ctx as usize] {
            return m;
        }
        let m = ep
            .call(
                s.source_pid,
                &Msg::SourceMask {
                    session: s.id,
                    context: ctx,
                }
                .encode(),
            )
            .and_then(|r| parse_reply(&r))
            .map(|(a, _)| a)
            .unwrap_or(NONE);
        s.masks[ctx as usize] = Some(m);
        m
    }

    fn info(s: &Session, window: u32, x: i32, y: i32, mask: Operation) -> DragInfo {
        DragInfo {
            session: s.id,
            sequence: s.sequence,
            window,
            x,
            y,
            mask,
            board: s.board.clone(),
        }
    }

    /// The cursor moved to `(x, y)` with `modifiers` held. Returns the operation
    /// the cursor shows.
    pub fn moved<E: Endpoint, W: Windows>(
        &mut self,
        ep: &mut E,
        win: &W,
        x: i32,
        y: i32,
        modifiers: u64,
    ) -> Operation {
        let Some(s) = self.live.as_mut() else {
            return NONE;
        };
        let now = win.hit(x, y);
        if let Some((pid, w)) = s.target.filter(|t| Some(*t) != now) {
            let i = Self::info(s, w, x, y, NONE);
            ep.call(pid, &Msg::Exited(i).encode());
            s.target = None;
            s.last = NONE;
        }
        let Some((pid, w)) = now else {
            return NONE;
        };
        let mask = restrict(Self::mask(s, ep, pid), modifiers);
        let i = Self::info(s, w, x, y, mask);
        let m = if s.target.is_none() {
            Msg::Entered(i)
        } else {
            Msg::Updated(i)
        };
        s.target = Some((pid, w));
        s.mask = mask;
        let answer = ep
            .call(pid, &m.encode())
            .and_then(|r| parse_reply(&r))
            .map(|(a, _)| a)
            .unwrap_or(NONE);
        s.last = accept(answer, mask);
        s.last
    }

    /// The button went up at `(x, y)`. Runs prepare/perform/conclude on the
    /// destination if it last accepted an operation, tells the source how it
    /// ended, and returns the final operation (`NONE` means slide back).
    pub fn dropped<E: Endpoint, W: Windows>(
        &mut self,
        ep: &mut E,
        win: &W,
        x: i32,
        y: i32,
        modifiers: u64,
    ) -> Operation {
        let op = self.moved(ep, win, x, y, modifiers);
        let Some(s) = self.live.take() else {
            return NONE;
        };
        let mut fin = NONE;
        if let Some((pid, w)) = s.target {
            let i = Self::info(&s, w, x, y, s.mask);
            if op == NONE {
                ep.call(pid, &Msg::Exited(i).encode());
            } else if let Some((1, 1)) = ep
                .call(pid, &Msg::Perform(i).encode())
                .and_then(|r| parse_reply(&r))
            {
                fin = op;
            }
        }
        let end = Msg::Ended {
            session: s.id,
            x,
            y,
            op: fin,
        };
        ep.call(s.source_pid, &end.encode());
        fin
    }

    /// Escape: the drag ends with `NONE` without a drop.
    pub fn cancel<E: Endpoint>(&mut self, ep: &mut E, x: i32, y: i32) {
        let Some(s) = self.live.take() else {
            return;
        };
        if let Some((pid, w)) = s.target {
            ep.call(pid, &Msg::Exited(Self::info(&s, w, x, y, NONE)).encode());
        }
        let end = Msg::Ended {
            session: s.id,
            x,
            y,
            op: NONE,
        };
        ep.call(s.source_pid, &end.encode());
    }

    /// Spring-loaded destinations (`NSSpringLoadingDestination`): not
    /// implemented, traps.
    pub fn spring_load<H: Host>(&mut self, host: &mut H) -> Result<(), Error> {
        Err(unsupported(host, "drag_spring_loading"))
    }

    /// `NSDraggingFormation` changes and drop animation: not implemented, traps.
    pub fn set_formation<H: Host>(&mut self, host: &mut H) -> Result<(), Error> {
        Err(unsupported(host, "drag_formation"))
    }

    /// `draggingSession:movedToPoint:` to the source: not implemented, traps.
    pub fn source_moved<H: Host>(&mut self, host: &mut H) -> Result<(), Error> {
        Err(unsupported(host, "drag_moved_to_point"))
    }

    /// `draggingSource` (always nil across processes on the Mac; no in-process
    /// object hand-off yet): traps.
    pub fn dragging_source<H: Host>(&mut self, host: &mut H) -> Result<(), Error> {
        Err(unsupported(host, "drag_source"))
    }

    /// `enumerateDraggingItemsWithOptions:...` (per-item drag images): traps.
    pub fn enumerate_items<H: Host>(&mut self, host: &mut H) -> Result<(), Error> {
        Err(unsupported(host, "drag_enumerate_items"))
    }

    pub fn live(&self) -> Option<u32> {
        self.live.as_ref().map(|s| s.id)
    }
}
