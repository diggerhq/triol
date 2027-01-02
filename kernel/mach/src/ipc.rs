//! Ports, per-task name spaces, queued kernel messages and right transfer.
//!
//! Every mutation that can fail is all-or-nothing: the sender's name table and the port
//! table are copied before a transfer and restored on any error, so a failed send leaves
//! the sender exactly as it was. [`Ipc::audit`] recounts every right from scratch.

use crate::abi::*;
use crate::msg::{SendMsg, MAX_DESC, MAX_INLINE, MAX_RECV};

pub const MAX_TASKS: usize = 8;
pub const MAX_PORTS: usize = 64;
pub const MAX_NAMES: usize = 32;
pub const MAX_KMSGS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskId(pub u8);

/// One kernel-held right inside a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    Send,
    Once,
    Receive,
}

/// What a message slot carries: nothing, a dead name, or a right to a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carried {
    Null,
    Dead,
    Port(u16, Right),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recv {
    Task(u8),
    /// Kernel object (task port). Never transferable in v0.
    Kernel,
    /// Inside queued message `kmsg`.
    Transit(u16),
    Dead,
}

#[derive(Debug, Clone, Copy)]
struct Port {
    live: bool,
    recv: Recv,
    srights: u32,
    sorights: u32,
    kobject: Option<u8>,
    // One port can hold at most the entire shared message pool.
    queue: [u16; MAX_KMSGS],
    qlimit: u16,
    seqno: u32,
    qhead: u8,
    qlen: u8,
}
const PORT0: Port = Port {
    live: false,
    recv: Recv::Dead,
    srights: 0,
    sorights: 0,
    kobject: None,
    queue: [0; MAX_KMSGS],
    qlimit: QLIMIT_DEFAULT as u16,
    seqno: 0,
    qhead: 0,
    qlen: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    used: bool,
    gen: u8,
    port: u16,
    recv: bool,
    set: bool,
    sets: u32, // set slots in this task, only meaningful on a receive right
    send: u32,
    once: bool,
    dead: u32,
}
const ENTRY0: Entry = Entry {
    used: false,
    gen: 3,
    port: 0,
    recv: false,
    set: false,
    sets: 0,
    send: 0,
    once: false,
    dead: 0,
};

#[derive(Debug, Clone, Copy)]
struct Space {
    live: bool,
    task_port: u16,
    entries: [Entry; MAX_NAMES],
}
const SPACE0: Space = Space {
    live: false,
    task_port: 0,
    entries: [ENTRY0; MAX_NAMES],
};

#[derive(Debug, Clone, Copy)]
struct Kmsg {
    audit: Option<[u32; 8]>,
    used: bool,
    dest: u16,
    dest_right: Right,
    reply: Carried,
    reply_type: u8,
    voucher: u32,
    id: i32,
    complex: bool,
    ndesc: u8,
    desc: [(Carried, u8); MAX_DESC],
    len: u16,
    data: [u8; MAX_INLINE],
}
const KMSG0: Kmsg = Kmsg {
    audit: None,
    used: false,
    dest: 0,
    dest_right: Right::Send,
    reply: Carried::Null,
    reply_type: 0,
    voucher: 0,
    id: 0,
    complex: false,
    ndesc: 0,
    desc: [(Carried::Null, 0); MAX_DESC],
    len: 0,
    data: [0; MAX_INLINE],
};

/// Why a message operation did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgErr {
    /// Completed with this mach_msg_return_t; state rolled back where the send failed.
    Ret(u32),
    /// Queue full (send) or empty (receive) and the caller may block on `port`.
    Wait(u16),
    /// Outside the v0 model. Nothing changed.
    Unsupported(crate::Unsup),
}

/// A receive that could not complete yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Waiter {
    pub port: u16,
    pub deadline: Option<u64>,
    pub died: bool,
    pub send: bool,
    pub args: [u64; 8],
}

pub struct Ipc {
    spaces: [Space; MAX_TASKS],
    ports: [Port; MAX_PORTS],
    kmsgs: [Kmsg; MAX_KMSGS],
    pub(crate) waiters: [Option<Waiter>; MAX_TASKS],
}

impl Default for Ipc {
    fn default() -> Self {
        Self::new()
    }
}

fn name_of(idx: usize, gen: u8) -> u32 {
    ((idx as u32 + 1) << 8) | u32::from(gen)
}

fn right_type(r: Right) -> u8 {
    match r {
        Right::Send => PORT_SEND,
        Right::Once => PORT_SEND_ONCE,
        Right::Receive => PORT_RECEIVE,
    }
}

/// Which error a failed copyin reports, by where the name appeared.
#[derive(Clone, Copy)]
enum Slot {
    Dest,
    Reply,
    Body,
}

impl Ipc {
    pub const fn new() -> Ipc {
        Ipc {
            spaces: [SPACE0; MAX_TASKS],
            ports: [PORT0; MAX_PORTS],
            kmsgs: [KMSG0; MAX_KMSGS],
            waiters: [None; MAX_TASKS],
        }
    }

    // ---------- tasks ----------

    /// New empty name space and its task port (receive right held by the kernel).
    pub fn create_task(&mut self) -> Option<TaskId> {
        let t = self.spaces.iter().position(|s| !s.live)?;
        let p = self.alloc_port(Recv::Kernel)?;
        self.ports[p as usize].kobject = Some(t as u8);
        self.spaces[t] = Space {
            live: true,
            task_port: p,
            entries: [ENTRY0; MAX_NAMES],
        };
        Some(TaskId(t as u8))
    }

    fn space(&self, t: TaskId) -> Option<&Space> {
        self.spaces.get(t.0 as usize).filter(|s| s.live)
    }

    /// Tear down a task: every right it holds is released, its receive rights die
    /// (queued messages destroyed), and its task port dies.
    pub fn destroy_task(&mut self, t: TaskId) {
        let ti = t.0 as usize;
        if self.space(t).is_none() {
            return;
        }
        self.waiters[ti] = None;
        for i in 0..MAX_NAMES {
            let e = self.spaces[ti].entries[i];
            if !e.used {
                continue;
            }
            if e.recv {
                self.destroy_port(e.port);
            }
            let e = self.spaces[ti].entries[i];
            if e.send > 0 {
                self.ports[e.port as usize].srights -= 1;
            }
            if e.once {
                self.ports[e.port as usize].sorights -= 1;
            }
            if e.send > 0 || e.once {
                self.maybe_free(e.port);
            }
            self.spaces[ti].entries[i] = ENTRY0;
        }
        let tp = self.spaces[ti].task_port;
        self.destroy_port(tp);
        self.spaces[ti] = SPACE0;
    }

    // ---------- names ----------

    fn lookup(&self, t: TaskId, name: u32) -> Option<usize> {
        let idx = (name >> 8).checked_sub(1)? as usize;
        let e = self.space(t)?.entries.get(idx)?;
        (e.used && u32::from(e.gen) == name & 0xff).then_some(idx)
    }

    fn free_names(&self, t: TaskId) -> usize {
        self.space(t)
            .map_or(0, |s| s.entries.iter().filter(|e| !e.used).count())
    }

    fn new_entry(&mut self, t: TaskId, port: u16) -> Option<usize> {
        let s = &mut self.spaces[t.0 as usize];
        let i = s.entries.iter().position(|e| !e.used)?;
        let gen = s.entries[i].gen;
        s.entries[i] = Entry {
            used: true,
            gen,
            port,
            ..ENTRY0
        };
        Some(i)
    }

    fn free_entry(&mut self, t: TaskId, i: usize) {
        let e = &mut self.spaces[t.0 as usize].entries[i];
        let gen = e.gen.wrapping_add(4);
        *e = Entry { gen, ..ENTRY0 };
    }

    fn entry(&mut self, t: TaskId, i: usize) -> &mut Entry {
        &mut self.spaces[t.0 as usize].entries[i]
    }

    fn name(&self, t: TaskId, i: usize) -> u32 {
        name_of(i, self.spaces[t.0 as usize].entries[i].gen)
    }

    /// Entry in `t` already naming `port` for send/receive (send-once always gets its own).
    fn find_port_entry(&self, t: TaskId, port: u16) -> Option<usize> {
        self.spaces[t.0 as usize]
            .entries
            .iter()
            .position(|e| e.used && !e.set && !e.once && e.dead == 0 && e.port == port)
    }

    // ---------- ports ----------

    fn alloc_port(&mut self, recv: Recv) -> Option<u16> {
        let p = self.ports.iter().position(|p| !p.live)?;
        self.ports[p] = Port {
            live: true,
            recv,
            ..PORT0
        };
        Some(p as u16)
    }

    fn active(&self, p: u16) -> bool {
        self.ports[p as usize].recv != Recv::Dead
    }

    fn maybe_free(&mut self, p: u16) {
        let port = &mut self.ports[p as usize];
        if port.live && port.recv == Recv::Dead && port.srights == 0 && port.sorights == 0 {
            *port = PORT0;
        }
    }

    /// `mach_reply_port`: a new port whose receive right is named in `t`.
    pub fn alloc_receive(&mut self, t: TaskId) -> Option<u32> {
        self.space(t)?;
        if self.free_names(t) == 0 {
            return None;
        }
        let p = self.alloc_port(Recv::Task(t.0))?;
        let i = self.new_entry(t, p)?;
        self.entry(t, i).recv = true;
        Some(self.name(t, i))
    }

    /// A set occupies a name slot, without a sendable port or message queue.
    pub fn alloc_set(&mut self, t: TaskId) -> Option<u32> {
        const {
            assert!(MAX_NAMES <= u32::BITS as usize);
        }
        self.space(t)?;
        let i = self.new_entry(t, 0)?;
        self.entry(t, i).set = true;
        Some(self.name(t, i))
    }

    /// Lowering the limit preserves queued messages. A subsequent send
    /// waits until the queue drops below the new limit.
    pub fn set_queue_limit(&mut self, t: TaskId, name: u32, limit: u32) -> u32 {
        if limit > QLIMIT_MAX {
            return KERN_INVALID_VALUE;
        }
        if matches!(name, PORT_NULL | PORT_DEAD) {
            return KERN_INVALID_RIGHT;
        }
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        let e = self.spaces[t.0 as usize].entries[i];
        if !e.recv {
            return KERN_INVALID_RIGHT;
        }
        self.ports[e.port as usize].qlimit = limit as u16;
        KERN_SUCCESS
    }

    /// LP64 ipc_info_name_t rows indexed by the high bits of a local name.
    /// Slot zero is reserved. No object addresses or internal links leave IPC.
    pub fn space_table(
        &self,
        t: TaskId,
        words: &mut [u32; (MAX_NAMES + 1) * 7],
    ) -> Result<(), u32> {
        let space = self.space(t).ok_or(KERN_INVALID_NAME)?;
        words.fill(0);
        for (i, e) in space.entries.iter().enumerate() {
            if !e.used {
                continue;
            }
            let row = &mut words[(i + 1) * 7..];
            row[0] = self.name(t, i);
            let rights = u32::from(e.send != 0)
                | (u32::from(e.recv) << 1)
                | (u32::from(e.once) << 2)
                | (u32::from(e.set) << 3)
                | (u32::from(e.dead != 0) << 4);
            row[2] = rights << 16;
            row[3] = e.send + e.dead + u32::from(e.once);
        }
        Ok(())
    }

    /// Replace a stopped task while keeping its IPC names and queues.
    /// Reserve the new task port and thread send right before moving any
    /// entries. The old task port must die even for senders in other spaces.
    pub fn exec_task(&mut self, old: TaskId, owner: TaskId, thread: u32) -> Option<(TaskId, u32)> {
        self.space(old)?;
        if old == owner || self.waiters[old.0 as usize].is_some() {
            return None;
        }
        self.queued(owner, thread)?;
        let next = self.create_task()?;
        let Some(send) = self.insert_send(owner, thread, old) else {
            self.destroy_task(next);
            return None;
        };
        let entries = core::mem::replace(
            &mut self.spaces[old.0 as usize].entries,
            [ENTRY0; MAX_NAMES],
        );
        for e in entries.iter().filter(|e| e.recv) {
            self.ports[e.port as usize].recv = Recv::Task(next.0);
        }
        self.spaces[next.0 as usize].entries = entries;
        self.destroy_task(old);
        Some((next, send))
    }

    /// Snapshot the current local receive names, including their generations.
    pub fn set_members(
        &self,
        t: TaskId,
        set: u32,
        out: &mut [u32; MAX_NAMES],
    ) -> Result<usize, u32> {
        if matches!(set, PORT_NULL | PORT_DEAD) {
            return Err(KERN_INVALID_RIGHT);
        }
        let j = self.lookup(t, set).ok_or(KERN_INVALID_NAME)?;
        let entries = &self.spaces[t.0 as usize].entries;
        if !entries[j].set {
            return Err(KERN_INVALID_RIGHT);
        }
        let mut count = 0;
        for (i, e) in entries.iter().enumerate() {
            if e.used && e.recv && e.sets & (1 << j) != 0 {
                out[count] = self.name(t, i);
                count += 1;
            }
        }
        Ok(count)
    }

    /// Links belong to the receive right and never travel with a message.
    pub fn change_member(&mut self, t: TaskId, name: u32, set: u32, insert: bool) -> u32 {
        if matches!(name, PORT_NULL | PORT_DEAD) || matches!(set, PORT_NULL | PORT_DEAD) {
            return KERN_INVALID_RIGHT;
        }
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        if !self.entry(t, i).recv {
            return KERN_INVALID_RIGHT;
        }
        let Some(j) = self.lookup(t, set) else {
            return KERN_INVALID_NAME;
        };
        if !self.entry(t, j).set {
            return KERN_INVALID_RIGHT;
        }
        let bit = 1u32 << j;
        let links = &mut self.entry(t, i).sets;
        if insert {
            if *links & bit != 0 {
                return KERN_ALREADY_IN_SET;
            }
            *links |= bit;
        } else {
            if *links & bit == 0 {
                return KERN_NOT_IN_SET;
            }
            *links &= !bit;
        }
        KERN_SUCCESS
    }

    /// `task_self_trap`: a send right to `t`'s own task port, merged into one name.
    pub fn task_self(&mut self, t: TaskId) -> Option<u32> {
        let p = self.space(t)?.task_port;
        // A new send right made from the kernel's reference (XNU: copy-send of the
        // task's self port), merged into an existing name when there is one.
        self.ports[p as usize].srights += 1;
        let r = self.copyout(t, p, Right::Send);
        if r.is_err() {
            self.ports[p as usize].srights -= 1;
        }
        r.ok()
    }

    /// MAKE_SEND into the local name already holding the receive right.
    /// No new name slot is needed, even when the task's table is full.
    pub fn make_send_local(&mut self, t: TaskId, name: u32) -> u32 {
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        let e = self.spaces[t.0 as usize].entries[i];
        if !e.recv {
            return KERN_INVALID_RIGHT;
        }
        if e.send == UREFS_MAX {
            return KERN_UREFS_OVERFLOW;
        }
        if e.send == 0 {
            self.ports[e.port as usize].srights += 1;
        }
        self.entry(t, i).send += 1;
        KERN_SUCCESS
    }

    /// Kernel-side seeding of a send right to the port `name` names in `from` into
    /// `to`, as a launcher installs a bootstrap port. Not reachable from user space.
    pub fn insert_send(&mut self, from: TaskId, name: u32, to: TaskId) -> Option<u32> {
        let i = self.lookup(from, name)?;
        let e = self.spaces[from.0 as usize].entries[i];
        if !(e.recv || e.send > 0) || self.space(to).is_none() || self.free_names(to) == 0 {
            return None;
        }
        self.ports[e.port as usize].srights += 1;
        self.copyout(to, e.port, Right::Send).ok()
    }

    /// Create a send-once right from a receiver or transfer an existing
    /// send-once right between two spaces. Reserve copyout before copyin.
    pub fn transfer_once(
        &mut self,
        from: TaskId,
        name: u32,
        to: TaskId,
        make: bool,
    ) -> Option<u32> {
        let kind = self.port_type(from, name).ok()?;
        let disp = if make && kind & (1 << 17) != 0 {
            MAKE_SEND_ONCE
        } else if !make && kind == 1 << 18 {
            MOVE_SEND_ONCE
        } else {
            return None;
        };
        if self.free_names(to) == 0 {
            return None;
        }
        let right = self.copyin(from, name, disp, Slot::Reply).ok()?;
        Some(self.copyout_carried(to, right))
    }

    /// Task whose task port `name` names with a send right in `t` (kernelrpc target).
    pub fn task_of_name(&self, t: TaskId, name: u32) -> Option<TaskId> {
        let e = self.space(t)?.entries[self.lookup(t, name)?];
        if e.send == 0 {
            return None;
        }
        self.ports[e.port as usize].kobject.map(TaskId)
    }

    /// Destroy a port's receive right and everything queued on it. Receive rights
    /// found inside destroyed messages are destroyed in turn (bounded worklist).
    fn destroy_port(&mut self, first: u16) {
        let mut work = [0u16; MAX_PORTS];
        let mut n = 1;
        work[0] = first;
        while n > 0 {
            n -= 1;
            let p = work[n];
            if !self.active(p) {
                continue;
            }
            self.ports[p as usize].recv = Recv::Dead;
            // Names that referred to the port become dead names.
            for t in 0..MAX_TASKS {
                if !self.spaces[t].live {
                    continue;
                }
                for i in 0..MAX_NAMES {
                    let e = self.spaces[t].entries[i];
                    if !e.used || e.set || e.port != p || e.dead > 0 {
                        continue;
                    }
                    let dead = if e.once { 1 } else { e.send };
                    if e.send > 0 {
                        self.ports[p as usize].srights -= 1;
                    }
                    if e.once {
                        self.ports[p as usize].sorights -= 1;
                    }
                    if dead == 0 {
                        self.free_entry(TaskId(t as u8), i);
                    } else {
                        let gen = e.gen;
                        self.spaces[t].entries[i] = Entry {
                            used: true,
                            gen,
                            dead,
                            ..ENTRY0
                        };
                    }
                }
            }
            for w in self.waiters.iter_mut().flatten() {
                if w.port == p && !w.send {
                    w.died = true;
                }
            }
            while let Some(k) = self.dequeue(p) {
                self.destroy_kmsg(k, &mut work, &mut n);
            }
            self.maybe_free(p);
        }
    }

    fn release(&mut self, c: Carried, work: &mut [u16; MAX_PORTS], n: &mut usize) {
        match c {
            Carried::Port(p, Right::Send) => {
                self.ports[p as usize].srights -= 1;
                self.maybe_free(p);
            }
            Carried::Port(p, Right::Once) => {
                self.ports[p as usize].sorights -= 1;
                self.maybe_free(p);
            }
            Carried::Port(p, Right::Receive) => {
                // Its message is gone; destroy the port from the worklist.
                work[*n] = p;
                *n += 1;
            }
            Carried::Null | Carried::Dead => {}
        }
    }

    fn destroy_kmsg(&mut self, k: u16, work: &mut [u16; MAX_PORTS], n: &mut usize) {
        let m = self.kmsgs[k as usize];
        self.kmsgs[k as usize] = KMSG0;
        self.release(Carried::Port(m.dest, m.dest_right), work, n);
        self.release(m.reply, work, n);
        for &(c, _) in &m.desc[..m.ndesc as usize] {
            self.release(c, work, n);
        }
    }

    fn dequeue(&mut self, p: u16) -> Option<u16> {
        let port = &mut self.ports[p as usize];
        if port.qlen == 0 {
            return None;
        }
        let k = port.queue[port.qhead as usize];
        port.qhead = (port.qhead + 1) % MAX_KMSGS as u8;
        port.qlen -= 1;
        port.seqno = port.seqno.wrapping_add(1);
        Some(k)
    }

    fn head(&self, p: u16) -> Option<u16> {
        let port = &self.ports[p as usize];
        (port.qlen > 0).then(|| port.queue[port.qhead as usize])
    }

    pub fn queued(&self, t: TaskId, name: u32) -> Option<usize> {
        let e = self.space(t)?.entries[self.lookup(t, name)?];
        e.recv.then(|| self.ports[e.port as usize].qlen as usize)
    }

    // ---------- kernelrpc ----------

    /// Remove all rights under one name. Unlike a receive-right decrement,
    /// this does not leave a dead name for the caller's own send references.
    pub fn destroy_name(&mut self, t: TaskId, name: u32) -> u32 {
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        let e = self.spaces[t.0 as usize].entries[i];
        self.free_entry(t, i);
        if e.set {
            for entry in &mut self.spaces[t.0 as usize].entries {
                entry.sets &= !(1u32 << i);
            }
            return KERN_SUCCESS;
        }
        if e.dead != 0 {
            return KERN_SUCCESS;
        }
        // The port counts send entries, not user references.
        if e.send != 0 {
            self.ports[e.port as usize].srights -= 1;
        }
        if e.once {
            self.ports[e.port as usize].sorights -= 1;
        }
        if e.recv {
            self.destroy_port(e.port);
        } else {
            self.maybe_free(e.port);
        }
        KERN_SUCCESS
    }

    /// `mach_port_deallocate`: drop one user reference of a send, send-once or dead name.
    pub fn deallocate(&mut self, t: TaskId, name: u32) -> u32 {
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        let e = self.spaces[t.0 as usize].entries[i];
        if e.dead > 0 {
            self.entry(t, i).dead -= 1;
            if e.dead == 1 {
                self.free_entry(t, i);
            }
        } else if e.once {
            self.free_entry(t, i);
            self.ports[e.port as usize].sorights -= 1;
            self.maybe_free(e.port);
        } else if e.send > 0 {
            self.drop_send_uref(t, i);
        } else {
            return KERN_INVALID_RIGHT;
        }
        KERN_SUCCESS
    }

    fn drop_send_uref(&mut self, t: TaskId, i: usize) {
        let e = self.entry(t, i);
        e.send -= 1;
        if e.send == 0 {
            let (p, recv) = (e.port, e.recv);
            if !recv {
                self.free_entry(t, i);
            }
            self.ports[p as usize].srights -= 1;
            self.maybe_free(p);
        }
    }

    /// Darwin MACH_PORT_TYPE(right) bits for a live name in this space.
    pub fn port_type(&self, t: TaskId, name: u32) -> Result<u32, u32> {
        let i = self.lookup(t, name).ok_or(KERN_INVALID_NAME)?;
        let e = self.spaces[t.0 as usize].entries[i];
        let mut bits = 0;
        for (right, present) in [
            (RIGHT_SEND, e.send != 0),
            (RIGHT_RECEIVE, e.recv),
            (RIGHT_SEND_ONCE, e.once),
            (RIGHT_PORT_SET, e.set),
            (RIGHT_DEAD_NAME, e.dead != 0),
        ] {
            if present {
                bits |= 1 << (16 + right);
            }
        }
        Ok(bits)
    }

    /// `mach_port_mod_refs`.
    pub fn mod_refs(&mut self, t: TaskId, name: u32, right: u32, delta: i32) -> u32 {
        if right > RIGHT_DEAD_NAME {
            return KERN_INVALID_VALUE;
        }
        let Some(i) = self.lookup(t, name) else {
            return KERN_INVALID_NAME;
        };
        let e = self.spaces[t.0 as usize].entries[i];
        let d = i64::from(delta);
        match right {
            RIGHT_PORT_SET if e.set => {
                return match delta {
                    0 => KERN_SUCCESS,
                    -1 => self.destroy_name(t, name),
                    _ => KERN_INVALID_VALUE,
                }
            }
            RIGHT_RECEIVE => {
                if !e.recv {
                    return KERN_INVALID_RIGHT;
                }
                match delta {
                    0 => {}
                    -1 => self.destroy_port(e.port),
                    _ => return KERN_INVALID_VALUE,
                }
            }
            RIGHT_SEND_ONCE => {
                if !e.once {
                    return KERN_INVALID_RIGHT;
                }
                match delta {
                    0 => {}
                    -1 => {
                        self.free_entry(t, i);
                        self.ports[e.port as usize].sorights -= 1;
                        self.maybe_free(e.port);
                    }
                    _ => return KERN_INVALID_VALUE,
                }
            }
            RIGHT_SEND | RIGHT_DEAD_NAME if e.dead > 0 => {
                let v = i64::from(e.dead) + d;
                if v < 0 {
                    return KERN_INVALID_VALUE;
                }
                if v > i64::from(UREFS_MAX) {
                    return KERN_UREFS_OVERFLOW;
                }
                self.entry(t, i).dead = v as u32;
                if v == 0 {
                    self.free_entry(t, i);
                }
            }
            RIGHT_SEND if e.send > 0 => {
                let v = i64::from(e.send) + d;
                if v < 0 {
                    return KERN_INVALID_VALUE;
                }
                if v > i64::from(UREFS_MAX) {
                    return KERN_UREFS_OVERFLOW;
                }
                if v == 0 {
                    self.entry(t, i).send = 1;
                    self.drop_send_uref(t, i);
                } else {
                    self.entry(t, i).send = v as u32;
                }
            }
            _ => return KERN_INVALID_RIGHT,
        }
        KERN_SUCCESS
    }

    // ---------- send ----------

    /// Take one right out of `t`'s name `name` per `disp` (copyin). Mutates `t` and the
    /// port table; the caller restores its snapshot on any later failure.
    fn copyin(&mut self, t: TaskId, name: u32, disp: u8, slot: Slot) -> Result<Carried, u32> {
        let bad = match slot {
            Slot::Dest => SEND_INVALID_DEST,
            Slot::Reply => SEND_INVALID_REPLY,
            Slot::Body => SEND_INVALID_RIGHT,
        };
        if name == PORT_NULL {
            return match slot {
                Slot::Dest => Err(bad),
                _ => Ok(Carried::Null),
            };
        }
        if name == PORT_DEAD {
            return match slot {
                Slot::Dest => Err(bad),
                _ => Ok(Carried::Dead),
            };
        }
        let i = self.lookup(t, name).ok_or(bad)?;
        let e = self.spaces[t.0 as usize].entries[i];
        if e.dead > 0 {
            // A dead name can stand in for a send or send-once right outside the header dest.
            return match (slot, disp) {
                (Slot::Dest, _) => Err(bad),
                (_, MOVE_SEND | MOVE_SEND_ONCE) => {
                    self.entry(t, i).dead -= 1;
                    if e.dead == 1 {
                        self.free_entry(t, i);
                    }
                    Ok(Carried::Dead)
                }
                (_, COPY_SEND) => Ok(Carried::Dead),
                _ => Err(bad),
            };
        }
        let p = e.port;
        let port = &mut self.ports[p as usize];
        let c = match disp {
            MOVE_RECEIVE if e.recv && !matches!(slot, Slot::Dest) => {
                let ent = self.entry(t, i);
                ent.recv = false;
                ent.sets = 0;
                if ent.send == 0 {
                    self.free_entry(t, i);
                }
                Carried::Port(p, Right::Receive)
            }
            COPY_SEND if e.send > 0 => {
                port.srights += 1;
                Carried::Port(p, Right::Send)
            }
            MAKE_SEND if e.recv => {
                port.srights += 1;
                Carried::Port(p, Right::Send)
            }
            MAKE_SEND_ONCE if e.recv => {
                port.sorights += 1;
                Carried::Port(p, Right::Once)
            }
            MOVE_SEND if e.send > 0 => {
                if e.send > 1 {
                    port.srights += 1;
                }
                let ent = self.entry(t, i);
                ent.send -= 1;
                if ent.send == 0 && !ent.recv {
                    self.free_entry(t, i);
                }
                Carried::Port(p, Right::Send)
            }
            MOVE_SEND_ONCE if e.once => {
                self.free_entry(t, i);
                Carried::Port(p, Right::Once)
            }
            _ => return Err(bad),
        };
        Ok(c)
    }

    /// Would delivering a message to `dest` put `x`'s receive right inside its own queue?
    fn circular(&self, dest: u16, x: u16) -> bool {
        let mut d = dest;
        for _ in 0..=MAX_PORTS {
            if d == x {
                return true;
            }
            match self.ports[d as usize].recv {
                Recv::Transit(k) => d = self.kmsgs[k as usize].dest,
                _ => return false,
            }
        }
        true
    }

    /// Copy a parsed user message in from `t` and queue it. All-or-nothing.
    pub fn send(&mut self, t: TaskId, m: &SendMsg) -> Result<(), MsgErr> {
        self.enqueue(t, m, None)
    }

    /// EL1 supplies the sending task's audit snapshot separately from user bytes.
    /// Never recover it from a TaskId after enqueue: the slot may be reused.
    pub fn send_audited(&mut self, t: TaskId, m: &SendMsg, audit: [u32; 8]) -> Result<(), MsgErr> {
        self.enqueue(t, m, Some(audit))
    }

    fn enqueue(&mut self, t: TaskId, m: &SendMsg, audit: Option<[u32; 8]>) -> Result<(), MsgErr> {
        let ti = t.0 as usize;
        if self.space(t).is_none() {
            return Err(MsgErr::Ret(SEND_INVALID_DEST));
        }
        let Some(k) = self.kmsgs.iter().position(|k| !k.used) else {
            return Err(MsgErr::Ret(SEND_NO_BUFFER));
        };
        let saved_space = self.spaces[ti];
        let saved_ports = self.ports;
        let r = self.send_inner(t, m, k as u16);
        if r.is_err() {
            self.spaces[ti] = saved_space;
            self.ports = saved_ports;
            self.kmsgs[k] = KMSG0;
        } else {
            self.kmsgs[k].audit = audit;
        }
        r
    }

    fn send_inner(&mut self, t: TaskId, m: &SendMsg, k: u16) -> Result<(), MsgErr> {
        let ret = MsgErr::Ret;
        let dest = self.copyin(t, m.remote, m.remote_disp, Slot::Dest);
        let (dest, dest_right) = match dest {
            Ok(Carried::Port(p, r)) => (p, r),
            Ok(_) => return Err(ret(SEND_INVALID_DEST)),
            Err(e) => return Err(ret(e)),
        };
        let reply = if m.local_disp == 0 {
            if m.local != PORT_NULL {
                return Err(ret(SEND_INVALID_HEADER));
            }
            Carried::Null
        } else {
            self.copyin(t, m.local, m.local_disp, Slot::Reply)
                .map_err(ret)?
        };
        let mut km = Kmsg {
            used: true,
            dest,
            dest_right,
            reply,
            reply_type: if m.local_disp == 0 {
                0
            } else {
                disp_type(m.local_disp)
            },
            voucher: m.voucher,
            id: m.id,
            complex: m.complex,
            ndesc: m.ndesc,
            len: m.len,
            ..KMSG0
        };
        km.data[..m.len as usize].copy_from_slice(&m.data[..m.len as usize]);
        // Reserve the slot now so the circularity walk can see this message.
        self.kmsgs[k as usize] = km;
        for (j, d) in m.desc[..m.ndesc as usize].iter().enumerate() {
            let c = self.copyin(t, d.name, d.disp, Slot::Body).map_err(ret)?;
            self.kmsgs[k as usize].desc[j] = (c, disp_type(d.disp));
            if let Carried::Port(p, Right::Receive) = c {
                self.ports[p as usize].recv = Recv::Transit(k);
            }
        }
        if let Carried::Port(p, Right::Receive) = reply {
            self.ports[p as usize].recv = Recv::Transit(k);
        }
        let carried = self.kmsgs[k as usize];
        for c in core::iter::once(carried.reply).chain(carried.desc.iter().map(|d| d.0)) {
            if let Carried::Port(p, Right::Receive) = c {
                if self.circular(dest, p) {
                    return Err(ret(SEND_INVALID_RIGHT));
                }
            }
        }
        if self.ports[dest as usize].kobject.is_some() {
            return Err(MsgErr::Unsupported(crate::Unsup::KobjectMsg));
        }
        let port = &mut self.ports[dest as usize];
        if u16::from(port.qlen) >= port.qlimit {
            return Err(MsgErr::Wait(dest));
        }
        let slot = (port.qhead as usize + port.qlen as usize) % MAX_KMSGS;
        port.queue[slot] = k;
        port.qlen += 1;
        Ok(())
    }

    pub(crate) fn queue_has_room(&self, p: u16) -> bool {
        let port = &self.ports[p as usize];
        !port.live || !self.active(p) || u16::from(port.qlen) < port.qlimit
    }

    pub(crate) fn queue_nonempty(&self, p: u16) -> bool {
        self.ports[p as usize].qlen > 0
    }

    /// Check a live send right against a specific receiver without exporting
    /// an object index or confusing equal names in distinct namespaces.
    pub fn sends_to(&self, from: TaskId, name: u32, owner: TaskId, receive: u32) -> bool {
        let Some(i) = self.lookup(from, name) else {
            return false;
        };
        let e = self.spaces[from.0 as usize].entries[i];
        e.send != 0 && self.recv_port(owner, receive) == Ok(e.port)
    }

    // ---------- receive ----------

    /// Port behind a receive right name, or the error a receive on it reports.
    pub(crate) fn recv_port(&self, t: TaskId, name: u32) -> Result<u16, u32> {
        let i = self.lookup(t, name).ok_or(RCV_INVALID_NAME)?;
        let e = self.spaces[t.0 as usize].entries[i];
        if e.recv {
            Ok(e.port)
        } else {
            Err(RCV_INVALID_NAME)
        }
    }

    /// Insert one carried right into `t` (copyout). Returns the name and never fails
    /// when the caller checked that a free entry exists.
    fn copyout(&mut self, t: TaskId, p: u16, r: Right) -> Result<u32, ()> {
        if !self.active(p) {
            // A right to a dead port arrives as MACH_PORT_DEAD; the right itself is dropped.
            match r {
                Right::Send => self.ports[p as usize].srights -= 1,
                Right::Once => self.ports[p as usize].sorights -= 1,
                Right::Receive => return Err(()),
            }
            self.maybe_free(p);
            return Ok(PORT_DEAD);
        }
        let i = match (r, self.find_port_entry(t, p)) {
            (Right::Send, Some(i)) => {
                let e = self.entry(t, i);
                if e.send == 0 {
                    e.send = 1;
                } else {
                    // Merge: one entry holds one kernel send right.
                    e.send = (e.send + 1).min(UREFS_MAX);
                    self.ports[p as usize].srights -= 1;
                }
                i
            }
            (Right::Receive, Some(i)) => {
                self.entry(t, i).recv = true;
                i
            }
            (_, _) => {
                let i = self.new_entry(t, p).ok_or(())?;
                let e = self.entry(t, i);
                match r {
                    Right::Send => e.send = 1,
                    Right::Once => e.once = true,
                    Right::Receive => e.recv = true,
                }
                i
            }
        };
        if r == Right::Receive {
            self.ports[p as usize].recv = Recv::Task(t.0);
        }
        Ok(self.name(t, i))
    }

    /// Dequeue the next message on `name` into `t`, encode it, and hand the bytes to
    /// `write` (which copies them to user memory). If `write` fails nothing changes.
    pub fn receive(
        &mut self,
        t: TaskId,
        name: u32,
        rcv_size: u32,
        write: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), MsgErr> {
        self.deliver(t, name, rcv_size, false, None, write)
    }

    /// Request a format-0 audit trailer. An unstamped message stays queued
    /// rather than presenting a kernel identity for an unknown sender.
    pub fn receive_audited(
        &mut self,
        t: TaskId,
        name: u32,
        rcv_size: u32,
        write: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), MsgErr> {
        self.deliver(t, name, rcv_size, true, None, write)
    }

    /// A LARGE receive without the optional audit trailer.
    pub fn receive_large(
        &mut self,
        t: TaskId,
        name: u32,
        rcv_size: u32,
        required: &mut u32,
        write: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), MsgErr> {
        self.deliver(t, name, rcv_size, false, Some(required), write)
    }

    /// MACH_RCV_LARGE with a format-0 audit trailer. On RCV_TOO_LARGE
    /// report the message size excluding the trailer and leave it queued.
    pub fn receive_audited_large(
        &mut self,
        t: TaskId,
        name: u32,
        rcv_size: u32,
        required: &mut u32,
        write: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), MsgErr> {
        self.deliver(t, name, rcv_size, true, Some(required), write)
    }

    fn deliver(
        &mut self,
        t: TaskId,
        name: u32,
        rcv_size: u32,
        audit: bool,
        required: Option<&mut u32>,
        write: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), MsgErr> {
        const AUDIT_SIZE: usize = 52;
        let ti = t.0 as usize;
        let p = self.recv_port(t, name).map_err(MsgErr::Ret)?;
        let k = self.head(p).ok_or(MsgErr::Wait(p))?;
        let m = self.kmsgs[k as usize];
        let token = if audit {
            Some(m.audit.ok_or(MsgErr::Ret(RCV_INVALID_DATA))?)
        } else {
            None
        };
        let trailer = if audit { AUDIT_SIZE } else { TRAILER_SIZE };
        let body = recv_size(&m) - TRAILER_SIZE;
        let out = body + trailer;
        if rcv_size < out as u32 {
            if let Some(size) = required {
                *size = body as u32;
                return Err(MsgErr::Ret(RCV_TOO_LARGE));
            }
            // Without MACH_RCV_LARGE the message is dequeued and destroyed.
            let mut work = [0u16; MAX_PORTS];
            let mut n = 0;
            self.dequeue(p);
            self.destroy_kmsg(k, &mut work, &mut n);
            while n > 0 {
                n -= 1;
                self.destroy_port(work[n]);
            }
            return Err(MsgErr::Ret(RCV_TOO_LARGE));
        }
        let carried = core::iter::once(m.reply)
            .chain(m.desc[..m.ndesc as usize].iter().map(|d| d.0))
            .filter(|c| matches!(c, Carried::Port(..)))
            .count();
        if self.free_names(t) < carried {
            return Err(MsgErr::Ret(RCV_HEADER_ERROR | MSG_IPC_SPACE));
        }
        let saved_space = self.spaces[ti];
        let saved_ports = self.ports;
        // Destination right: consumed; the receiver sees its own receive right's name.
        match m.dest_right {
            Right::Send => self.ports[p as usize].srights -= 1,
            _ => self.ports[p as usize].sorights -= 1,
        }
        let mut buf = [0u8; MAX_RECV - TRAILER_SIZE + AUDIT_SIZE];
        let mut put = |off: usize, v: u32| buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        let reply_name = self.copyout_carried(t, m.reply);
        let dest_type = right_type(m.dest_right);
        let bits = u32::from(m.reply_type)
            | (u32::from(dest_type) << 8)
            | if m.complex { BITS_COMPLEX } else { 0 };
        put(0, bits);
        put(4, body as u32);
        put(8, reply_name);
        put(12, name);
        put(16, m.voucher);
        put(20, m.id as u32);
        let mut off = HEADER_SIZE;
        if m.complex {
            put(off, u32::from(m.ndesc));
            off += 4;
            for &(c, ty) in &m.desc[..m.ndesc as usize] {
                let n = self.copyout_carried(t, c);
                let mut put = |o: usize, v: u32| buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
                put(off, n);
                put(off + 4, 0);
                put(
                    off + 8,
                    (u32::from(ty) << 16) | (u32::from(DESC_PORT) << 24),
                );
                off += DESC_SIZE;
            }
        }
        buf[off..off + m.len as usize].copy_from_slice(&m.data[..m.len as usize]);
        off += m.len as usize;
        buf[off..off + 4].copy_from_slice(&0u32.to_le_bytes());
        buf[off + 4..off + 8].copy_from_slice(&(trailer as u32).to_le_bytes());
        if let Some(words) = token {
            // The kernel audit token has a distinct security token {0, 1}.
            let gid = if words == [0; 8] { 1 } else { words[2] };
            let sender = [self.ports[p as usize].seqno, words[1], gid];
            for (dest, word) in buf[off + 8..out]
                .chunks_exact_mut(4)
                .zip(sender.into_iter().chain(words))
            {
                dest.copy_from_slice(&word.to_le_bytes());
            }
        }
        off += trailer;
        debug_assert_eq!(off, out);
        if !write(&buf[..off]) {
            self.spaces[ti] = saved_space;
            self.ports = saved_ports;
            return Err(MsgErr::Ret(RCV_INVALID_DATA));
        }
        self.dequeue(p);
        self.kmsgs[k as usize] = KMSG0;
        Ok(())
    }

    fn copyout_carried(&mut self, t: TaskId, c: Carried) -> u32 {
        match c {
            Carried::Null => PORT_NULL,
            Carried::Dead => PORT_DEAD,
            // Free entries were checked, so this cannot fail.
            Carried::Port(p, r) => self.copyout(t, p, r).unwrap_or(PORT_DEAD),
        }
    }

    // ---------- accounting ----------

    pub fn live_ports(&self) -> usize {
        self.ports.iter().filter(|p| p.live).count()
    }
    pub fn live_kmsgs(&self) -> usize {
        self.kmsgs.iter().filter(|k| k.used).count()
    }
    pub fn live_names(&self, t: TaskId) -> usize {
        self.space(t)
            .map_or(0, |s| s.entries.iter().filter(|e| e.used).count())
    }

    /// Recount every right from the name tables and queued messages and compare with
    /// the per-port counters. Returns the first violated invariant.
    pub fn audit(&self) -> Result<(), &'static str> {
        let mut s = [0u32; MAX_PORTS];
        let mut so = [0u32; MAX_PORTS];
        let mut rc = [0u32; MAX_PORTS];
        let mut queued = [0u32; MAX_KMSGS];
        for (ti, sp) in self.spaces.iter().enumerate() {
            if !sp.live {
                if sp.entries.iter().any(|e| e.used) {
                    return Err("entry in a dead space");
                }
                continue;
            }
            for (i, e) in sp.entries.iter().enumerate() {
                if !e.used {
                    continue;
                }
                if e.sets != 0
                    && (!e.recv
                        || sp
                            .entries
                            .iter()
                            .enumerate()
                            .any(|(j, f)| e.sets & (1 << j) != 0 && !(f.used && f.set)))
                {
                    return Err("invalid port-set membership");
                }
                let kinds = u32::from(e.set)
                    + u32::from(e.recv || e.send > 0)
                    + u32::from(e.once)
                    + u32::from(e.dead > 0);
                if kinds != 1 {
                    return Err("entry mixes right kinds or is empty");
                }
                if e.send > UREFS_MAX || e.dead > UREFS_MAX {
                    return Err("urefs above UREFS_MAX");
                }
                if e.dead > 0 || e.set {
                    continue;
                }
                let p = e.port as usize;
                if !self.ports[p].live || self.ports[p].recv == Recv::Dead {
                    return Err("name refers to a dead or free port");
                }
                if !e.once
                    && sp.entries.iter().enumerate().any(|(j, f)| {
                        j != i && f.used && !f.set && !f.once && f.dead == 0 && f.port == e.port
                    })
                {
                    return Err("two send/receive names for one port in one space");
                }
                s[p] += u32::from(e.send > 0);
                so[p] += u32::from(e.once);
                if e.recv {
                    rc[p] += 1;
                    if self.ports[p].recv != Recv::Task(ti as u8) {
                        return Err("receive holder mismatch");
                    }
                }
            }
        }
        for (pi, port) in self.ports.iter().enumerate() {
            if !port.live {
                continue;
            }
            let mut h = port.qhead as usize;
            for _ in 0..port.qlen {
                let k = port.queue[h] as usize;
                if !self.kmsgs[k].used || self.kmsgs[k].dest as usize != pi {
                    return Err("queue holds a free or misrouted message");
                }
                queued[k] += 1;
                h = (h + 1) % MAX_KMSGS;
            }
        }
        for (ki, m) in self.kmsgs.iter().enumerate() {
            if !m.used {
                continue;
            }
            if queued[ki] != 1 {
                return Err("message not queued exactly once");
            }
            let all = core::iter::once(Carried::Port(m.dest, m.dest_right))
                .chain(core::iter::once(m.reply))
                .chain(m.desc[..m.ndesc as usize].iter().map(|d| d.0));
            for c in all {
                if let Carried::Port(p, r) = c {
                    let pu = p as usize;
                    if !self.ports[pu].live {
                        return Err("message carries a right to a free port");
                    }
                    match r {
                        Right::Send => s[pu] += 1,
                        Right::Once => so[pu] += 1,
                        Right::Receive => {
                            rc[pu] += 1;
                            if self.ports[pu].recv != Recv::Transit(ki as u16) {
                                return Err("in-transit receive right mismatch");
                            }
                        }
                    }
                }
            }
        }
        for (pi, port) in self.ports.iter().enumerate() {
            if !port.live {
                continue;
            }
            if s[pi] != port.srights || so[pi] != port.sorights {
                return Err("send or send-once count not conserved");
            }
            let want = match port.recv {
                Recv::Dead | Recv::Kernel => 0,
                _ => 1,
            };
            if rc[pi] != want {
                return Err("receive right not held exactly once");
            }
            if port.recv == Recv::Dead && (port.srights | port.sorights) == 0 {
                return Err("dead port with no rights not reclaimed");
            }
            if port.recv == Recv::Dead && port.qlen > 0 {
                return Err("dead port still has queued messages");
            }
            if port.kobject.is_some() != (port.recv == Recv::Kernel) && port.recv != Recv::Dead {
                return Err("kernel object flag mismatch");
            }
        }
        Ok(())
    }
}

/// Received type for a send-side disposition.
fn disp_type(d: u8) -> u8 {
    match d {
        MOVE_RECEIVE => PORT_RECEIVE,
        MOVE_SEND_ONCE | MAKE_SEND_ONCE => PORT_SEND_ONCE,
        _ => PORT_SEND,
    }
}

fn recv_size(m: &Kmsg) -> usize {
    HEADER_SIZE
        + if m.complex {
            4 + DESC_SIZE * m.ndesc as usize
        } else {
            0
        }
        + m.len as usize
        + TRAILER_SIZE
}
