//! The IOKit kernel-object server: takes one request message a task sent to one of its
//! IOKit names and builds the reply that task receives. It owns the IOKit objects
//! (host, main port, registry entries, iterators, connections) and the names each task
//! holds for them; it does not touch Mach IPC state. The caller (a kernel shim, or a
//! test) routes a message here when its destination `is_ours`, passes the task's own
//! view of the send buffer, and delivers the reply into the same task's receive buffer.
//!
//! Every path is total: malformed input gets a MIG or IOKit error, never a panic, and
//! every entry point Tirol does not implement reports a `T0 UNSUPPORTED` label.
use crate::matching;
use crate::osser::{self, ReadErr, Value};
use crate::registry::{self, NodeId, NODES, NONE};
use crate::userclient::{self, Call, Outcome};
use crate::what::What;
use crate::wire::*;

pub const MAX_OBJECTS: usize = 48;
pub const MAX_ITER: usize = 8;
/// Names this server hands out: `NAME_BASE | (slot + 1) << 8 | generation`. F04 names
/// stay below `0x1_0000`, so the two spaces never meet.
pub const NAME_BASE: u32 = 0x0100_0000;
const NAME_MASK: u32 = 0xff00_0000;
const GEN_FIRST: u8 = 3;
const GEN_STEP: u8 = 4;
/// Reply buffers must hold this much (largest reply plus trailer).
pub const REPLY_MAX: usize = 256;

const ITER_CLASSES: &[&str] = &["IOUserIterator", "OSIterator", "OSObject"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Free,
    Host,
    Main,
    Entry(NodeId),
    Iter {
        items: [NodeId; MAX_ITER],
        n: u8,
        pos: u8,
    },
    Connect {
        node: NodeId,
        client: u32,
        closed: bool,
    },
}

#[derive(Debug, Clone, Copy)]
struct Obj {
    kind: Kind,
    task: u8,
    gen: u8,
    urefs: u16,
}

const FREE: Obj = Obj {
    kind: Kind::Free,
    task: 0,
    gen: GEN_FIRST,
    urefs: 0,
};

/// What the server needs from the kernel around it.
pub trait Env {
    /// True when `name` is the calling task's own task port (`owningTask` check).
    fn is_own_task_port(&self, name: u32) -> bool;
    /// Copy `data` to the calling task at `addr`; false when the range is not writable.
    fn copyout(&mut self, addr: u64, data: &[u8]) -> bool;
}

/// Send-time refusals: the message is not consumed and no reply is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendErr {
    TooSmall,
    InvalidHeader,
    InvalidDest,
    InvalidReply,
    InvalidVoucher,
    NoBuffer,
}

impl SendErr {
    /// The `mach_msg` return code.
    pub fn code(self) -> u32 {
        match self {
            SendErr::TooSmall => MACH_SEND_MSG_TOO_SMALL,
            SendErr::InvalidHeader => MACH_SEND_INVALID_HEADER,
            SendErr::InvalidDest => MACH_SEND_INVALID_DEST,
            SendErr::InvalidReply => MACH_SEND_INVALID_REPLY,
            SendErr::InvalidVoucher => MACH_SEND_INVALID_VOUCHER,
            SendErr::NoBuffer => MACH_SEND_NO_BUFFER,
        }
    }
}

/// A consumed message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handled {
    /// Reply `msgh_size`; 0 when there is no reply. A format-0 trailer follows it in the
    /// output buffer, so the receiver needs `len + TRAILER_SIZE` bytes.
    pub len: usize,
    /// Set when the request reached an entry point Tirol does not implement: the caller
    /// emits `T0 UNSUPPORTED <launch> <what>`.
    pub what: Option<What>,
}

// ---------------------------------------------------------------- request reading

struct Req<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Req<'a> {
    fn body(msg: &'a [u8], at: usize) -> Self {
        Req { b: msg, pos: at }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.b.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        let s = self.take(2)?;
        Some(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        let s = self.take(4)?;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Option<u64> {
        let s = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Some(u64::from_le_bytes(a))
    }
    fn ndr(&mut self) -> Option<()> {
        self.take(NDR_SIZE).map(|_| ())
    }
    /// Bytes of a variable array, padded to four.
    fn array(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.take((n + 3) & !3)?;
        Some(s)
    }
    /// An `io_name_t` (`c_string[*:128]`): offset, count, bytes. Returns the text before
    /// the first NUL; a string without one is malformed.
    fn cstr(&mut self) -> Option<&'a [u8]> {
        let _offset = self.u32()?;
        let cnt = self.u32()? as usize;
        if cnt == 0 || cnt > NAME_MAX {
            return None;
        }
        let s = self.array(cnt)?;
        let nul = s.iter().position(|&c| c == 0)?;
        Some(&s[..nul])
    }
    fn done(&self) -> bool {
        self.pos == self.b.len()
    }
}

// ---------------------------------------------------------------- reply writing

struct Rep<'a> {
    b: &'a mut [u8],
    len: usize,
    ok: bool,
}

impl Rep<'_> {
    fn put(&mut self, s: &[u8]) {
        let n = (s.len() + 3) & !3;
        match self.b.get_mut(self.len..self.len + n) {
            Some(d) if self.ok => {
                d[..s.len()].copy_from_slice(s);
                d[s.len()..].fill(0);
                self.len += n;
            }
            _ => self.ok = false,
        }
    }
    fn u32(&mut self, v: u32) {
        self.put(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.put(&v.to_le_bytes());
    }
    fn port(&mut self, name: u32) {
        self.u32(name);
        self.u32(0);
        let mut t = [0u8; 4];
        t[2] = PORT_SEND;
        t[3] = DESC_PORT;
        self.put(&t);
    }
    fn cstr(&mut self, s: &str) {
        let cnt = s.len() + 1;
        self.u32(0);
        self.u32(cnt as u32);
        self.put(s.as_bytes());
        // `put` zero-pads to four; when it added nothing, the NUL needs its own word.
        if s.len() % 4 == 0 {
            self.u32(0);
        }
    }
}

/// How a routine finished.
enum Out {
    /// Plain reply: NDR, RetCode 0, then the body the closure wrote.
    Simple,
    /// Complex reply; the closure wrote body count, descriptors, NDR and inline data.
    Complex,
    /// `mig_reply_error_t` with this code.
    Error(i32),
}

struct Ctx<'a> {
    task: u8,
    id: i32,
    what: Option<What>,
    rep: Rep<'a>,
}

impl Ctx<'_> {
    fn error(&mut self, code: i32) -> Out {
        Out::Error(code)
    }
    fn unsupported(&mut self, w: What) -> Out {
        self.what = Some(w);
        Out::Error(KIO_RETURN_UNSUPPORTED)
    }
}

// ---------------------------------------------------------------- the server

pub struct Server {
    objs: [Obj; MAX_OBJECTS],
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub const fn new() -> Self {
        Server {
            objs: [FREE; MAX_OBJECTS],
        }
    }

    pub fn is_ours(name: u32) -> bool {
        name & NAME_MASK == NAME_BASE
    }

    fn name_of(&self, slot: usize) -> u32 {
        NAME_BASE | ((slot as u32 + 1) << 8) | self.objs[slot].gen as u32
    }

    fn slot(&self, task: u8, name: u32) -> Option<usize> {
        if !Self::is_ours(name) {
            return None;
        }
        let s = ((name >> 8) & 0xffff) as usize;
        let slot = s.checked_sub(1)?;
        let o = self.objs.get(slot)?;
        (o.kind != Kind::Free && o.task == task && o.gen as u32 == name & 0xff).then_some(slot)
    }

    /// Give `task` one more send right to an object of `kind`. Host, main port and
    /// registry entries merge into one name per task, as Mach does for send rights to
    /// the same port; iterators and connections are always new objects.
    fn insert(&mut self, task: u8, kind: Kind) -> Option<u32> {
        let merges = matches!(kind, Kind::Host | Kind::Main | Kind::Entry(_));
        if merges {
            if let Some(i) = self
                .objs
                .iter()
                .position(|o| o.kind == kind && o.task == task)
            {
                let o = &mut self.objs[i];
                o.urefs = o.urefs.checked_add(1)?;
                return Some(self.name_of(i));
            }
        }
        let i = self.objs.iter().position(|o| o.kind == Kind::Free)?;
        let o = &mut self.objs[i];
        o.kind = kind;
        o.task = task;
        o.urefs = 1;
        Some(self.name_of(i))
    }

    fn release(&mut self, slot: usize) {
        let o = &mut self.objs[slot];
        o.urefs -= 1;
        if o.urefs == 0 {
            o.kind = Kind::Free;
            o.gen = o.gen.wrapping_add(GEN_STEP);
        }
    }

    /// `host_self_trap`: a send right to the host for `task`; 0 when the table is full.
    pub fn host_self(&mut self, task: u8) -> u32 {
        self.insert(task, Kind::Host).unwrap_or(0)
    }

    /// `mach_port_deallocate` on an IOKit name: 0 or `KERN_INVALID_NAME`.
    pub fn deallocate(&mut self, task: u8, name: u32) -> i32 {
        match self.slot(task, name) {
            Some(s) => {
                self.release(s);
                0
            }
            None => KERN_INVALID_NAME,
        }
    }

    /// Drop everything `task` holds; returns how many objects were freed.
    pub fn destroy_task(&mut self, task: u8) -> usize {
        let mut n = 0;
        for o in self.objs.iter_mut() {
            if o.kind != Kind::Free && o.task == task {
                o.kind = Kind::Free;
                o.urefs = 0;
                o.gen = o.gen.wrapping_add(GEN_STEP);
                n += 1;
            }
        }
        n
    }

    pub fn live(&self, task: u8) -> usize {
        self.objs
            .iter()
            .filter(|o| o.kind != Kind::Free && o.task == task)
            .count()
    }

    pub fn live_total(&self) -> usize {
        self.objs.iter().filter(|o| o.kind != Kind::Free).count()
    }

    /// A reply that could not be delivered (receive buffer too small): release the
    /// rights it carried so nothing leaks.
    pub fn discard(&mut self, task: u8, reply: &[u8]) {
        let mut r = Req::body(reply, 0);
        let Some(bits) = r.u32() else { return };
        if bits & BITS_COMPLEX == 0 {
            return;
        }
        let mut r = Req::body(reply, HEADER_SIZE);
        let Some(count) = r.u32() else { return };
        for _ in 0..count {
            let Some(head) = r.take(8) else { return };
            let Some(tail) = r.take(4) else { return };
            match tail[3] {
                DESC_PORT => {
                    let name = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
                    if name != 0 {
                        self.deallocate(task, name);
                    }
                }
                DESC_OOL => {
                    if r.take(4).is_none() {
                        return;
                    }
                }
                _ => return,
            }
        }
    }

    /// Handle one message `task` sent to an IOKit name. `msg` is the task's send buffer
    /// (`msgh_size` bytes); the reply goes to `out`, which must hold `REPLY_MAX` bytes.
    pub fn handle(
        &mut self,
        task: u8,
        msg: &[u8],
        env: &mut impl Env,
        out: &mut [u8],
    ) -> Result<Handled, SendErr> {
        if out.len() < REPLY_MAX {
            return Err(SendErr::NoBuffer);
        }
        let mut h = Req::body(msg, 0);
        let (Some(bits), Some(size), Some(remote), Some(local), Some(voucher), Some(id)) =
            (h.u32(), h.u32(), h.u32(), h.u32(), h.u32(), h.u32())
        else {
            return Err(SendErr::TooSmall);
        };
        let id = id as i32;
        if size as usize != msg.len() || size % 4 != 0 {
            return Err(SendErr::InvalidHeader);
        }
        if voucher != 0 || bits & 0x001f_0000 != 0 {
            return Err(SendErr::InvalidVoucher);
        }
        if bits & !(BITS_COMPLEX | 0x1f1f) != 0 {
            return Err(SendErr::InvalidHeader);
        }
        let rdisp = (bits & 0x1f) as u8;
        let ldisp = ((bits >> 8) & 0x1f) as u8;
        if rdisp != COPY_SEND && rdisp != MOVE_SEND {
            return Err(SendErr::InvalidHeader);
        }
        let dest = self.slot(task, remote).ok_or(SendErr::InvalidDest)?;
        if local == 0 && ldisp == 0 {
            // No reply port: a routine without its reply. Consume and report.
            if rdisp == MOVE_SEND {
                self.release(dest);
            }
            return Ok(Handled {
                len: 0,
                what: Some(What::new("iokit_no_reply")),
            });
        }
        if local == 0 || ldisp != MAKE_SEND_ONCE {
            return Err(SendErr::InvalidReply);
        }

        let (body, _) = out.split_at_mut(out.len() - TRAILER_SIZE);
        let mut cx = Ctx {
            task,
            id,
            what: None,
            rep: Rep {
                b: body,
                len: HEADER_SIZE,
                ok: true,
            },
        };
        let complex = bits & BITS_COMPLEX != 0;
        let result = self.dispatch(&mut cx, dest, msg, complex, env);
        if rdisp == MOVE_SEND {
            self.release(dest);
        }
        let Ctx { what, mut rep, .. } = cx;

        let mut rbits = (PORT_SEND_ONCE as u32) << 8;
        let result = if rep.ok {
            result
        } else {
            Out::Error(KIO_RETURN_NO_MEMORY)
        };
        match result {
            Out::Simple => {}
            Out::Complex => rbits |= BITS_COMPLEX,
            Out::Error(code) => {
                rep.ok = true;
                rep.len = HEADER_SIZE;
                rep.put(&NDR);
                rep.u32(code as u32);
            }
        }
        let len = rep.len;
        let hdr = [rbits, len as u32, 0, local, 0, (id + REPLY_ID_DELTA) as u32];
        for (i, v) in hdr.iter().enumerate() {
            rep.b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        // Format-0 trailer right after the message.
        let mut t = [0u8; TRAILER_SIZE];
        t[4..8].copy_from_slice(&(TRAILER_SIZE as u32).to_le_bytes());
        out[len..len + TRAILER_SIZE].copy_from_slice(&t);
        Ok(Handled { len, what })
    }

    fn dispatch(
        &mut self,
        cx: &mut Ctx,
        dest: usize,
        msg: &[u8],
        complex: bool,
        env: &mut impl Env,
    ) -> Out {
        let kind = self.objs[dest].kind;
        let id = cx.id;
        if let Kind::Host = kind {
            if id != HOST_GET_IO_MAIN {
                cx.what = Some(What::num("host_", id as u64 & 0xffff_ffff));
                return Out::Error(MIG_BAD_ID);
            }
            if complex || msg.len() != HEADER_SIZE {
                return Out::Error(MIG_BAD_ARGUMENTS);
            }
            return self.reply_object(cx, Kind::Main);
        }
        if !(IOKIT_FIRST..=IOKIT_LAST).contains(&id) {
            return Out::Error(MIG_BAD_ID);
        }
        if complex != (id == IO_SERVICE_OPEN_EXTENDED) {
            return if implemented(id) {
                Out::Error(MIG_BAD_ARGUMENTS)
            } else {
                cx.unsupported(What::num("iokit_", id as u64))
            };
        }
        let body = HEADER_SIZE;
        let mut r = Req::body(msg, body);
        match id {
            IO_REGISTRY_GET_ROOT_ENTRY
            | IO_SERVICE_GET_MATCHING_SERVICE_BIN
            | IO_SERVICE_GET_MATCHING_SERVICES_BIN => {
                if kind != Kind::Main {
                    return cx.error(KIO_RETURN_NOT_PRIVILEGED);
                }
                self.main_routine(cx, &mut r)
            }
            IO_OBJECT_GET_CLASS | IO_OBJECT_CONFORMS_TO => {
                let classes = match kind {
                    Kind::Entry(n) => NODES[n as usize].classes,
                    Kind::Iter { .. } => ITER_CLASSES,
                    Kind::Connect { .. } => userclient::CLASSES,
                    _ => return cx.error(KIO_RETURN_BAD_ARGUMENT),
                };
                if id == IO_OBJECT_GET_CLASS {
                    if !r.done() {
                        return Out::Error(MIG_BAD_ARGUMENTS);
                    }
                    cx.rep.put(&NDR);
                    cx.rep.u32(0);
                    cx.rep.cstr(classes[0]);
                    return Out::Simple;
                }
                let (Some(()), Some(name)) = (r.ndr(), r.cstr()) else {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                let yes = classes.iter().any(|c| c.as_bytes() == name);
                cx.rep.put(&NDR);
                cx.rep.u32(0);
                cx.rep.u32(yes as u32);
                Out::Simple
            }
            IO_ITERATOR_NEXT | IO_ITERATOR_RESET | IO_ITERATOR_IS_VALID => {
                let Kind::Iter { items, n, pos } = kind else {
                    return cx.error(KIO_RETURN_BAD_ARGUMENT);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                match id {
                    IO_ITERATOR_NEXT => {
                        if pos >= n {
                            return cx.error(KIO_RETURN_NO_DEVICE);
                        }
                        let out = self.reply_object(cx, Kind::Entry(items[pos as usize]));
                        if let Out::Complex = out {
                            self.set_pos(dest, pos + 1);
                        }
                        out
                    }
                    IO_ITERATOR_RESET => {
                        self.set_pos(dest, 0);
                        cx.rep.put(&NDR);
                        cx.rep.u32(0);
                        Out::Simple
                    }
                    _ => {
                        cx.rep.put(&NDR);
                        cx.rep.u32(0);
                        cx.rep.u32(1);
                        Out::Simple
                    }
                }
            }
            IO_REGISTRY_ENTRY_GET_NAME
            | IO_REGISTRY_ENTRY_GET_PROPERTY_BYTES
            | IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR
            | IO_REGISTRY_ENTRY_GET_PARENT_ITERATOR
            | IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID
            | IO_REGISTRY_ENTRY_GET_PROPERTY_BIN_BUF => match kind {
                Kind::Entry(n) => self.entry_routine(cx, n, &mut r, env),
                Kind::Connect { .. } => cx.unsupported(What::new("iokit_uc_registry")),
                _ => cx.error(KIO_RETURN_BAD_ARGUMENT),
            },
            IO_SERVICE_OPEN_EXTENDED => {
                let Kind::Entry(n) = kind else {
                    return cx.error(KIO_RETURN_BAD_ARGUMENT);
                };
                self.open_extended(cx, n, msg, env)
            }
            IO_SERVICE_CLOSE => {
                let Kind::Connect {
                    node,
                    client,
                    closed,
                } = kind
                else {
                    return cx.error(KIO_RETURN_BAD_ARGUMENT);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                if closed {
                    return cx.error(KIO_RETURN_NOT_OPEN);
                }
                self.objs[dest].kind = Kind::Connect {
                    node,
                    client,
                    closed: true,
                };
                cx.rep.put(&NDR);
                cx.rep.u32(0);
                Out::Simple
            }
            IO_CONNECT_METHOD => {
                let Kind::Connect { client, closed, .. } = kind else {
                    return cx.error(KIO_RETURN_BAD_ARGUMENT);
                };
                connect_method(cx, client, closed, &mut r)
            }
            _ => cx.unsupported(What::num("iokit_", id as u64)),
        }
    }

    fn set_pos(&mut self, slot: usize, p: u8) {
        if let Kind::Iter { pos, .. } = &mut self.objs[slot].kind {
            *pos = p;
        }
    }

    /// A complex reply carrying one new send right (`host_get_io_main`, iterators,
    /// entries). Table full: `kIOReturnNoResources`.
    fn reply_object(&mut self, cx: &mut Ctx, kind: Kind) -> Out {
        let Some(name) = self.insert(cx.task, kind) else {
            return cx.error(KIO_RETURN_NO_RESOURCES);
        };
        cx.rep.u32(1);
        cx.rep.port(name);
        Out::Complex
    }

    fn iterator(&mut self, cx: &mut Ctx, list: &[NodeId]) -> Out {
        let mut items = [NONE; MAX_ITER];
        let n = list.len().min(MAX_ITER);
        items[..n].copy_from_slice(&list[..n]);
        self.reply_object(
            cx,
            Kind::Iter {
                items,
                n: n as u8,
                pos: 0,
            },
        )
    }

    fn main_routine(&mut self, cx: &mut Ctx, r: &mut Req) -> Out {
        if cx.id == IO_REGISTRY_GET_ROOT_ENTRY {
            if !r.done() {
                return Out::Error(MIG_BAD_ARGUMENTS);
            }
            return self.reply_object(cx, Kind::Entry(registry::ROOT));
        }
        let Some(()) = r.ndr() else {
            return Out::Error(MIG_BAD_ARGUMENTS);
        };
        let Some(cnt) = r.u32() else {
            return Out::Error(MIG_BAD_ARGUMENTS);
        };
        if cnt as usize > INBAND_MAX {
            return Out::Error(MIG_BAD_ARGUMENTS);
        }
        let Some(bytes) = r.array(cnt as usize) else {
            return Out::Error(MIG_BAD_ARGUMENTS);
        };
        if !r.done() {
            return Out::Error(MIG_BAD_ARGUMENTS);
        }
        let m = match matching::parse(bytes) {
            Ok(m) => m,
            Err(ReadErr::Malformed) => return cx.error(KIO_RETURN_BAD_ARGUMENT),
            Err(ReadErr::Unsupported(w)) => return cx.unsupported(What::new(w)),
        };
        let mut found = [NONE; MAX_ITER];
        let n = m.collect(&mut found);
        if cx.id == IO_SERVICE_GET_MATCHING_SERVICE_BIN {
            if n == 0 {
                return cx.error(KIO_RETURN_NOT_FOUND);
            }
            return self.reply_object(cx, Kind::Entry(found[0]));
        }
        self.iterator(cx, &found[..n])
    }

    fn entry_routine(&mut self, cx: &mut Ctx, n: NodeId, r: &mut Req, env: &mut impl Env) -> Out {
        let node = &NODES[n as usize];
        match cx.id {
            IO_REGISTRY_ENTRY_GET_NAME | IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID => {
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                cx.rep.put(&NDR);
                cx.rep.u32(0);
                if cx.id == IO_REGISTRY_ENTRY_GET_NAME {
                    cx.rep.cstr(node.name);
                } else {
                    cx.rep.u64(node.entry_id);
                }
                Out::Simple
            }
            IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR | IO_REGISTRY_ENTRY_GET_PARENT_ITERATOR => {
                let (Some(()), Some(plane)) = (r.ndr(), r.cstr()) else {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                if plane != PLANE_SERVICE {
                    return cx.unsupported(What::new("iokit_plane"));
                }
                let mut list = [NONE; MAX_ITER];
                let mut k = 0;
                if cx.id == IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR {
                    for c in registry::children(n) {
                        if k < MAX_ITER {
                            list[k] = c;
                            k += 1;
                        }
                    }
                } else if node.parent != NONE {
                    list[0] = node.parent;
                    k = 1;
                }
                self.iterator(cx, &list[..k])
            }
            IO_REGISTRY_ENTRY_GET_PROPERTY_BYTES => {
                let (Some(()), Some(key), Some(cap)) = (r.ndr(), r.cstr(), r.u32()) else {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                let cap = (cap as usize).min(INBAND_MAX);
                let Some(v) = node.prop(key) else {
                    return cx.error(KIO_RETURN_NO_RESOURCES);
                };
                let tmp;
                let bytes: &[u8] = match *v {
                    Value::Data(d) => d,
                    Value::Str(s) => s.as_bytes(),
                    Value::Bool(true) => b"Yes\0",
                    Value::Bool(false) => b"No\0",
                    Value::Num { bits, v } => {
                        tmp = v.to_le_bytes();
                        &tmp[..(bits as usize / 8).clamp(1, 8)]
                    }
                };
                let nul = matches!(v, Value::Str(_)) as usize;
                let total = bytes.len() + nul;
                if total > cap {
                    return cx.error(KIO_RETURN_IPC_ERROR);
                }
                cx.rep.put(&NDR);
                cx.rep.u32(0);
                cx.rep.u32(total as u32);
                let mut buf = [0u8; 128];
                let Some(dst) = buf.get_mut(..total) else {
                    return cx.error(KIO_RETURN_NO_MEMORY);
                };
                dst[..bytes.len()].copy_from_slice(bytes);
                cx.rep.put(dst);
                Out::Simple
            }
            _ => {
                // IO_REGISTRY_ENTRY_GET_PROPERTY_BIN_BUF
                let (Some(()), Some(plane), Some(key), Some(options), Some(buf), Some(bufsize)) =
                    (r.ndr(), r.cstr(), r.cstr(), r.u32(), r.u64(), r.u64())
                else {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                };
                if !r.done() {
                    return Out::Error(MIG_BAD_ARGUMENTS);
                }
                if options & ITERATE_RECURSIVELY != 0 && !plane.is_empty() {
                    return cx.unsupported(What::new("iokit_recursive"));
                }
                if key == KEY_PROPERTY_KEYS {
                    return cx.unsupported(What::new("iokit_prop_keys"));
                }
                let Some(v) = node.prop(key) else {
                    return cx.error(KIO_RETURN_NOT_FOUND);
                };
                let mut tmp = [0u8; 160];
                let Some(len) = osser::serialize_value(v, &mut tmp) else {
                    return cx.error(KIO_RETURN_NO_MEMORY);
                };
                if buf == 0 || len as u64 > bufsize {
                    return cx.unsupported(What::new("iokit_ool"));
                }
                if !env.copyout(buf, &tmp[..len]) {
                    return cx.error(KIO_RETURN_VM_ERROR);
                }
                cx.rep.u32(1);
                cx.rep.u64(0);
                cx.rep.put(&[0, 0, 0, DESC_OOL]);
                cx.rep.u32(0);
                cx.rep.put(&NDR);
                cx.rep.u64(len as u64);
                cx.rep.u32(0);
                Out::Complex
            }
        }
    }

    fn open_extended(&mut self, cx: &mut Ctx, n: NodeId, msg: &[u8], env: &mut impl Env) -> Out {
        let mut r = Req::body(msg, HEADER_SIZE);
        let parsed = (|| {
            if r.u32()? != 2 {
                return None;
            }
            let task_name = r.u32()?;
            r.take(4)?;
            r.u16()?;
            let tdisp = r.u8()?;
            let ttype = r.u8()?;
            let _addr = r.u64()?;
            r.take(3)?;
            let otype = r.u8()?;
            let osize = r.u32()?;
            r.ndr()?;
            let connect_type = r.u32()?;
            r.ndr()?;
            let cnt = r.u32()?;
            let ok = r.done()
                && ttype == DESC_PORT
                && (tdisp == COPY_SEND || tdisp == MOVE_SEND)
                && otype == DESC_OOL
                && cnt == osize;
            ok.then_some((task_name, connect_type, osize))
        })();
        let Some((task_name, connect_type, props)) = parsed else {
            return Out::Error(MIG_BAD_ARGUMENTS);
        };
        let node = &NODES[n as usize];
        if !node.is_service() {
            return cx.error(KIO_RETURN_BAD_ARGUMENT);
        }
        let result = if !env.is_own_task_port(task_name) {
            Err(KIO_RETURN_BAD_ARGUMENT)
        } else if props != 0 {
            cx.what = Some(What::new("iokit_open_props"));
            Err(KIO_RETURN_UNSUPPORTED)
        } else {
            match userclient::open(node, connect_type) {
                Ok(client) => Ok(client),
                Err((code, w)) => {
                    cx.what = Some(w);
                    Err(code)
                }
            }
        };
        let (name, code) = match result {
            Ok(client) => {
                let kind = Kind::Connect {
                    node: n,
                    client,
                    closed: false,
                };
                match self.insert(cx.task, kind) {
                    Some(name) => (name, KIO_RETURN_SUCCESS),
                    None => (0, KIO_RETURN_NO_RESOURCES),
                }
            }
            Err(code) => (0, code),
        };
        cx.rep.u32(1);
        cx.rep.port(name);
        cx.rep.put(&NDR);
        cx.rep.u32(code as u32);
        Out::Complex
    }
}

fn implemented(id: i32) -> bool {
    matches!(
        id,
        IO_OBJECT_GET_CLASS
            | IO_OBJECT_CONFORMS_TO
            | IO_ITERATOR_NEXT
            | IO_ITERATOR_RESET
            | IO_REGISTRY_ENTRY_GET_NAME
            | IO_REGISTRY_ENTRY_GET_PROPERTY_BYTES
            | IO_REGISTRY_ENTRY_GET_CHILD_ITERATOR
            | IO_REGISTRY_ENTRY_GET_PARENT_ITERATOR
            | IO_SERVICE_CLOSE
            | IO_REGISTRY_GET_ROOT_ENTRY
            | IO_ITERATOR_IS_VALID
            | IO_SERVICE_OPEN_EXTENDED
            | IO_CONNECT_METHOD
            | IO_REGISTRY_ENTRY_GET_REGISTRY_ENTRY_ID
            | IO_SERVICE_GET_MATCHING_SERVICE_BIN
            | IO_SERVICE_GET_MATCHING_SERVICES_BIN
            | IO_REGISTRY_ENTRY_GET_PROPERTY_BIN_BUF
    )
}

fn connect_method(cx: &mut Ctx, client: u32, closed: bool, r: &mut Req) -> Out {
    let parsed = (|| {
        r.ndr()?;
        let selector = r.u32()?;
        let ns = r.u32()? as usize;
        if ns > SCALAR_MAX {
            return None;
        }
        let scalar_in = r.take(ns * 8)?;
        let ni = r.u32()? as usize;
        if ni > INBAND_MAX {
            return None;
        }
        let inband_in = r.array(ni)?;
        let ool_in = r.u64()?;
        let ool_in_size = r.u64()?;
        let _inband_out_cnt = r.u32()?;
        let scalar_out_cnt = r.u32()? as usize;
        let ool_out = r.u64()?;
        let ool_out_size = r.u64()?;
        let ool = ool_in != 0 || ool_in_size != 0 || ool_out != 0 || ool_out_size != 0;
        r.done().then_some((
            Call {
                selector,
                scalar_in,
                inband_in,
                scalar_out_max: scalar_out_cnt.min(SCALAR_MAX),
            },
            ool,
        ))
    })();
    let Some((call, ool)) = parsed else {
        return Out::Error(MIG_BAD_ARGUMENTS);
    };
    if closed {
        return cx.error(KIO_RETURN_NOT_OPEN);
    }
    if ool {
        return cx.unsupported(What::new("iokit_method_ool"));
    }
    match userclient::call(client, &call) {
        Outcome::Done { scalars, n } => {
            cx.rep.put(&NDR);
            cx.rep.u32(0);
            cx.rep.u32(0); // inband_outputCnt, no bytes
            cx.rep.u32(n as u32);
            for s in &scalars[..n] {
                cx.rep.u64(*s);
            }
            cx.rep.u64(0); // ool_output_size
            Out::Simple
        }
        Outcome::Failed(code) => cx.error(code),
        Outcome::Unsupported(w) => cx.unsupported(w),
    }
}
