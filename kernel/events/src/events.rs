//! The event hub: kqueues, knotes, timers, poll and kevent waiters.
//!
//! Architecture-free and allocation-free. The hub never blocks and never
//! touches a scheduler: a call that must wait returns [`Outcome::Block`] with
//! a [`WaitId`]; whenever that wait may be able to finish the hub calls the
//! caller's `wake` callback with the id, and the caller re-runs
//! [`Hub::resume`] when the thread runs again. Re-running is what makes
//! spurious or duplicate wakes harmless: a resume that finds nothing and is
//! not past its deadline blocks again (counted in [`Stats::rewaits`]).
//!
//! Descriptor objects belong to the file layer (F01). The hub only asks it,
//! through [`Files`], what a descriptor's open-file identity and readiness
//! are right now, and it is told of changes by [`Hub::fd_changed`] and of
//! closes by [`Hub::fd_closed`].
//!
//! Invariants ([`Hub::check`]):
//! - A queued knote is enabled and belongs to a live kqueue.
//! - A knote's (kq, ident, filter) is unique.
//! - A knote on a descriptor records the open file it was attached to. A
//!   descriptor number reused by another open file never matches an old knote
//!   (the close hook removes them; a stale one found later is dropped and
//!   counted in [`Stats::stale`], which must stay zero).
//! - Every waiter waits on a live kqueue or has its terminal error set.
//! - Timer deadlines and wait deadlines are absolute nanoseconds on the
//!   caller's monotonic clock; nothing loops per elapsed period.

use crate::abi::{self, errno::*, KEvent, PollFd};

/// What the file layer knows about a descriptor now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Identity of the open file behind the descriptor. Never reused while
    /// the hub can hold it (the file layer hands out increasing ids).
    pub file: u64,
    /// Read side: None if the object has no read readiness (EVFILT_READ is
    /// then EINVAL).
    pub read: Option<Level>,
    pub write: Option<Level>,
}

/// Readiness of one direction: `data` bytes (available to read, or space to
/// write) and end of file (writer gone for read, reader gone for write).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub data: i64,
    pub eof: bool,
}

impl Level {
    pub const fn ready(self) -> bool {
        self.data > 0 || self.eof
    }
}

pub trait Files {
    /// `None`: not an open descriptor.
    fn probe(&self, fd: i32) -> Option<Probe>;
}

/// A wait handle: slot plus generation. `raw()` is never zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WaitId {
    pub slot: u16,
    pub gen: u32,
}

impl WaitId {
    pub const fn raw(self) -> u64 {
        (self.gen as u64) << 16 | self.slot as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Finished: the call returns this count (events, or poll entries with
    /// revents). 0 after a timeout.
    Done(usize),
    /// The caller blocks the current thread until `wake(id)`, then calls
    /// [`Hub::resume`].
    Block(WaitId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Resumes that found nothing and blocked again.
    pub rewaits: u64,
    /// `wake` callbacks issued.
    pub wakes: u64,
    /// Waits that ended by deadline.
    pub timeouts: u64,
    /// Knotes found attached to a different open file than the descriptor
    /// now holds (a missed close hook). Must stay 0.
    pub stale: u64,
}

#[derive(Clone, Copy, Debug)]
struct Knote {
    kq: u8,
    ident: u64,
    filter: i16,
    /// Persistent flags (abi::EV_PERSIST bits).
    flags: u16,
    udata: u64,
    enabled: bool,
    /// Queue position: Some(seq) when active. Lower seq is delivered first.
    queued: Option<u64>,
    /// Descriptor filters: the open file at attach time.
    file: u64,
    /// EVFILT_TIMER: period and next deadline (ns), expirations not yet
    /// delivered.
    period: u64,
    deadline: u64,
    fired: i64,
    /// EVFILT_USER: saved fflags (low 24 bits) and trigger state.
    ufflags: u32,
    triggered: bool,
    /// Creation order: breaks ties between timers due at the same deadline.
    born: u64,
}

#[derive(Clone, Copy, Debug)]
struct Kq {
    fd: i32,
}

#[derive(Clone, Copy, Debug)]
enum WaitKind<const P: usize> {
    Kevent { kq: u8, fd: i32, nevents: usize },
    Poll { fds: [i32; P], n: usize },
}

#[derive(Clone, Copy, Debug)]
struct Waiter<const P: usize> {
    gen: u32,
    kind: WaitKind<P>,
    deadline: Option<u64>,
    /// Order of blocking, for FIFO wakes.
    seq: u64,
    /// Terminal error set while blocked (kqueue closed).
    gone: Option<i32>,
    live: bool,
}

/// `Q` kqueues, `K` knotes in total, `W` concurrent waits, `P` poll entries
/// per wait.
pub struct Hub<const Q: usize, const K: usize, const W: usize, const P: usize> {
    kqs: [Option<Kq>; Q],
    knotes: [Option<Knote>; K],
    waiters: [Waiter<P>; W],
    seq: u64,
    pub stats: Stats,
}

fn supported_filter(f: i16) -> Result<(), i32> {
    match f {
        abi::EVFILT_READ | abi::EVFILT_WRITE | abi::EVFILT_TIMER | abi::EVFILT_USER => Ok(()),
        abi::EVFILT_AIO
        | abi::EVFILT_VNODE
        | abi::EVFILT_PROC
        | abi::EVFILT_SIGNAL
        | abi::EVFILT_MACHPORT
        | abi::EVFILT_FS
        | abi::EVFILT_VM
        | abi::EVFILT_EXCEPT => Err(ENOTSUP),
        _ => Err(EINVAL),
    }
}

/// Timer period in ns from `data` and unit bits of `fflags`.
fn timer_period(data: i64, fflags: u32) -> Result<u64, i32> {
    if data < 0 {
        return Err(EINVAL);
    }
    let unit = fflags & (abi::NOTE_SECONDS | abi::NOTE_USECONDS | abi::NOTE_NSECONDS);
    if fflags & !unit != 0 {
        // NOTE_ABSOLUTE, leeway and QoS bits: not needed yet.
        return Err(ENOTSUP);
    }
    let mul = match unit {
        0 => 1_000_000,
        abi::NOTE_SECONDS => abi::NSEC_PER_SEC,
        abi::NOTE_USECONDS => 1_000,
        abi::NOTE_NSECONDS => 1,
        _ => return Err(EINVAL),
    };
    // A zero period fires at once; as a period it is one nanosecond so the
    // expiration count stays finite.
    Ok((data as u64).saturating_mul(mul).max(1))
}

fn level_of(p: &Probe, filter: i16) -> Option<Level> {
    if filter == abi::EVFILT_READ {
        p.read
    } else {
        p.write
    }
}

impl<const Q: usize, const K: usize, const W: usize, const P: usize> Default for Hub<Q, K, W, P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const Q: usize, const K: usize, const W: usize, const P: usize> Hub<Q, K, W, P> {
    pub const fn new() -> Self {
        assert!(Q > 0 && Q <= 255 && W > 0 && W <= 65535 && P > 0);
        Self {
            kqs: [None; Q],
            knotes: [None; K],
            waiters: [Waiter {
                gen: 0,
                kind: WaitKind::Kevent {
                    kq: 0,
                    fd: -1,
                    nevents: 0,
                },
                deadline: None,
                seq: 0,
                gone: None,
                live: false,
            }; W],
            seq: 0,
            stats: Stats {
                rewaits: 0,
                wakes: 0,
                timeouts: 0,
                stale: 0,
            },
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    // ---- queries ----------------------------------------------------------

    pub fn live_kqueues(&self) -> usize {
        self.kqs.iter().flatten().count()
    }
    pub fn live_knotes(&self) -> usize {
        self.knotes.iter().flatten().count()
    }
    pub fn live_waiters(&self) -> usize {
        self.waiters.iter().filter(|w| w.live).count()
    }
    pub fn is_kqueue(&self, fd: i32) -> bool {
        self.kq_of(fd).is_some()
    }
    /// Earliest timer or wait deadline after `now` (the time of the last
    /// [`advance`](Self::advance)): when the caller must advance next. None:
    /// nothing is time-bound. Deadlines at or before `now` are excluded:
    /// `advance(now)` already fired those timers and woke those waits, which
    /// only have to be resumed.
    pub fn next_deadline(&self, now: u64) -> Option<u64> {
        let t = self
            .knotes
            .iter()
            .flatten()
            .filter(|k| k.filter == abi::EVFILT_TIMER && k.enabled)
            .map(|k| k.deadline);
        let w = self
            .waiters
            .iter()
            .filter(|w| w.live && w.gone.is_none())
            .filter_map(|w| w.deadline);
        t.chain(w).filter(|&d| d > now).min()
    }

    fn kq_of(&self, fd: i32) -> Option<u8> {
        self.kqs
            .iter()
            .position(|k| matches!(k, Some(k) if k.fd == fd))
            .map(|i| i as u8)
    }

    fn find(&self, kq: u8, ident: u64, filter: i16) -> Option<usize> {
        self.knotes.iter().position(
            |k| matches!(k, Some(k) if k.kq == kq && k.ident == ident && k.filter == filter),
        )
    }

    // ---- kqueue lifetime ----------------------------------------------------

    /// `kqueue()`: the file layer allocated descriptor `fd` for it.
    pub fn kqueue(&mut self, fd: i32) -> Result<(), i32> {
        if fd < 0 || self.kq_of(fd).is_some() {
            return Err(EBADF);
        }
        let slot = self.kqs.iter().position(|k| k.is_none()).ok_or(EMFILE)?;
        self.kqs[slot] = Some(Kq { fd });
        Ok(())
    }

    /// The descriptor `fd` was closed (after the file layer released it).
    /// Drops every descriptor knote on `fd`, destroys the kqueue if `fd` was
    /// one (its waiters finish with EBADF), and wakes poll waits on `fd`.
    pub fn fd_closed(&mut self, fd: i32, wake: &mut dyn FnMut(WaitId)) {
        for k in self.knotes.iter_mut() {
            if matches!(k, Some(n) if n.ident == fd as u64
                && (n.filter == abi::EVFILT_READ || n.filter == abi::EVFILT_WRITE))
            {
                *k = None;
            }
        }
        if let Some(q) = self.kq_of(fd) {
            self.kqs[q as usize] = None;
            for k in self.knotes.iter_mut() {
                if matches!(k, Some(n) if n.kq == q) {
                    *k = None;
                }
            }
            for i in 0..W {
                let w = &mut self.waiters[i];
                if w.live && matches!(w.kind, WaitKind::Kevent { kq, .. } if kq == q) {
                    w.gone = Some(EBADF);
                }
            }
            self.wake_where(
                wake,
                |k| matches!(k, WaitKind::Kevent { kq, .. } if *kq == q),
            );
        }
        self.wake_where(
            wake,
            |k| matches!(k, WaitKind::Poll { fds, n } if fds[..*n].contains(&fd)),
        );
    }

    /// The readiness of `fd` may have changed (data written or read, peer
    /// closed). Activates descriptor knotes and wakes waits.
    pub fn fd_changed(&mut self, files: &dyn Files, fd: i32, wake: &mut dyn FnMut(WaitId)) {
        let probe = files.probe(fd);
        for i in 0..K {
            let Some(k) = self.knotes[i] else { continue };
            if k.ident != fd as u64
                || (k.filter != abi::EVFILT_READ && k.filter != abi::EVFILT_WRITE)
            {
                continue;
            }
            let Some(p) = probe.filter(|p| p.file == k.file) else {
                self.stats.stale += 1;
                self.knotes[i] = None;
                continue;
            };
            if k.enabled && level_of(&p, k.filter).is_some_and(Level::ready) {
                self.activate(i, wake);
            }
        }
        self.wake_where(
            wake,
            |k| matches!(k, WaitKind::Poll { fds, n } if fds[..*n].contains(&fd)),
        );
    }

    /// Queue knote `i` if it is not queued and wake its kqueue's waiters.
    fn activate(&mut self, i: usize, wake: &mut dyn FnMut(WaitId)) {
        let Some(k) = self.knotes[i] else { return };
        if k.queued.is_none() {
            let s = self.next_seq();
            if let Some(k) = self.knotes[i].as_mut() {
                k.queued = Some(s);
            }
        }
        let q = k.kq;
        self.wake_where(
            wake,
            |w| matches!(w, WaitKind::Kevent { kq, .. } if *kq == q),
        );
    }

    /// Wake every live, matching waiter in the order they blocked.
    fn wake_where(&mut self, wake: &mut dyn FnMut(WaitId), f: impl Fn(&WaitKind<P>) -> bool) {
        self.wake_if(wake, |w| f(&w.kind));
    }

    fn wake_if(&mut self, wake: &mut dyn FnMut(WaitId), f: impl Fn(&Waiter<P>) -> bool) {
        let mut last = 0u64;
        loop {
            let next = (0..W)
                .filter(|&i| {
                    let w = &self.waiters[i];
                    w.live && w.seq > last && f(w)
                })
                .min_by_key(|&i| self.waiters[i].seq);
            let Some(i) = next else { break };
            last = self.waiters[i].seq;
            self.stats.wakes += 1;
            wake(WaitId {
                slot: i as u16,
                gen: self.waiters[i].gen,
            });
        }
    }

    // ---- time ---------------------------------------------------------------

    /// The clock reached `now`: fire due timers and end due waits.
    pub fn advance(&mut self, now: u64, wake: &mut dyn FnMut(WaitId)) {
        // Due timers fire in deadline order, ties by creation, so their
        // queue order does not depend on table slots.
        let mut last: Option<(u64, u64)> = None;
        loop {
            let next = (0..K)
                .filter_map(|i| {
                    let k = self.knotes[i]?;
                    let key = (k.deadline, k.born);
                    (k.filter == abi::EVFILT_TIMER
                        && k.enabled
                        && k.deadline <= now
                        && last.is_none_or(|l| key > l))
                    .then_some((key, i))
                })
                .min();
            let Some((key, i)) = next else { break };
            last = Some(key);
            self.advance_one(i, now);
            self.activate(i, wake);
        }
        self.wake_if(wake, |w| {
            w.gone.is_none() && w.deadline.is_some_and(|d| d <= now)
        });
    }

    // ---- kevent -------------------------------------------------------------

    /// `kevent(kq, changes, nchanges, out, nevents, timeout)`.
    ///
    /// Changes apply in order. A failed change, or any change with
    /// EV_RECEIPT, produces an EV_ERROR entry (data = errno or 0) while `out`
    /// has room; a failed change with no room fails the call with its errno
    /// (earlier changes stay applied). If any EV_ERROR entry was produced the
    /// call returns that count without collecting or waiting. Otherwise it
    /// collects up to `out.len()` events, or with none ready and a timeout
    /// other than zero, blocks. `timeout` None: forever.
    // Mirrors the syscall's arguments plus the caller's clock and wake sink.
    #[allow(clippy::too_many_arguments)]
    pub fn kevent(
        &mut self,
        files: &dyn Files,
        kq_fd: i32,
        changes: &[KEvent],
        out: &mut [KEvent],
        timeout: Option<u64>,
        now: u64,
        wake: &mut dyn FnMut(WaitId),
    ) -> Result<Outcome, i32> {
        let kq = self.kq_of(kq_fd).ok_or(EBADF)?;
        let mut nout = 0;
        for c in changes {
            let r = self.apply(files, kq, c, now, wake);
            if r.is_err() || c.flags & abi::EV_RECEIPT != 0 {
                let Some(slot) = out.get_mut(nout) else {
                    r?;
                    continue;
                };
                *slot = KEvent {
                    ident: c.ident,
                    filter: c.filter,
                    flags: abi::EV_ERROR,
                    fflags: 0,
                    data: r.err().unwrap_or(0) as i64,
                    udata: c.udata,
                };
                nout += 1;
            }
        }
        if nout > 0 || out.is_empty() {
            return Ok(Outcome::Done(nout));
        }
        let n = self.collect(files, kq, out);
        if n > 0 || timeout == Some(0) {
            return Ok(Outcome::Done(n));
        }
        self.block(
            WaitKind::Kevent {
                kq,
                fd: kq_fd,
                nevents: out.len(),
            },
            timeout.map(|t| now.saturating_add(t)),
        )
    }

    fn apply(
        &mut self,
        files: &dyn Files,
        kq: u8,
        c: &KEvent,
        now: u64,
        wake: &mut dyn FnMut(WaitId),
    ) -> Result<(), i32> {
        supported_filter(c.filter)?;
        if c.flags & !abi::EV_SUPPORTED != 0 {
            return Err(ENOTSUP);
        }
        let desc = c.filter == abi::EVFILT_READ || c.filter == abi::EVFILT_WRITE;
        let found = self.find(kq, c.ident, c.filter);
        if c.flags & abi::EV_DELETE != 0 {
            let i = found.ok_or(ENOENT)?;
            self.knotes[i] = None;
            return Ok(());
        }
        let probe = if desc {
            if c.fflags != 0 {
                return Err(ENOTSUP); // NOTE_LOWAT and friends
            }
            let fd = i32::try_from(c.ident).map_err(|_| EBADF)?;
            let p = files.probe(fd).ok_or(EBADF)?;
            level_of(&p, c.filter).ok_or(EINVAL)?;
            Some(p)
        } else {
            None
        };
        let i = match found {
            Some(i) => {
                if c.flags & (abi::EV_ADD | abi::EV_ENABLE | abi::EV_DISABLE) == 0
                    && c.filter != abi::EVFILT_USER
                {
                    // Without ADD, ENABLE or DISABLE only a USER change (an
                    // fflags operation or a trigger) acts on a knote.
                    return Ok(());
                }
                i
            }
            None => {
                if c.flags & abi::EV_ADD == 0 {
                    return Err(ENOENT);
                }
                if c.filter == abi::EVFILT_TIMER {
                    timer_period(c.data, c.fflags)?;
                }
                let slot = self.knotes.iter().position(|k| k.is_none()).ok_or(ENOMEM)?;
                let born = self.next_seq();
                self.knotes[slot] = Some(Knote {
                    kq,
                    ident: c.ident,
                    filter: c.filter,
                    flags: 0,
                    udata: 0,
                    enabled: true,
                    queued: None,
                    file: probe.map_or(0, |p| p.file),
                    period: 1,
                    deadline: 0,
                    fired: 0,
                    ufflags: 0,
                    triggered: false,
                    born,
                });
                slot
            }
        };
        if c.flags & abi::EV_ADD != 0 {
            let period = if c.filter == abi::EVFILT_TIMER {
                timer_period(c.data, c.fflags)?
            } else {
                1
            };
            let k = self.knotes[i].as_mut().ok_or(ENOENT)?;
            k.flags = c.flags & abi::EV_PERSIST;
            k.udata = c.udata;
            if let Some(p) = probe {
                if p.file != k.file {
                    // Same number, different open file: the old knote should
                    // have gone with the close. Rebind and count it.
                    self.stats.stale += 1;
                    k.file = p.file;
                    k.queued = None;
                }
            }
            if c.filter == abi::EVFILT_TIMER {
                k.period = period;
                k.deadline = now.saturating_add(if c.data == 0 { 0 } else { period });
                k.fired = 0;
                k.queued = None;
            }
            if c.filter == abi::EVFILT_USER {
                let v = c.fflags & abi::NOTE_FFLAGSMASK;
                k.ufflags = match c.fflags & abi::NOTE_FFCTRLMASK {
                    abi::NOTE_FFAND => k.ufflags & v,
                    abi::NOTE_FFOR => k.ufflags | v,
                    abi::NOTE_FFCOPY => v,
                    _ => k.ufflags,
                };
            }
        } else if c.filter == abi::EVFILT_USER {
            // Modify without EV_ADD (enable/disable) may still carry an
            // fflags operation and a trigger.
            let k = self.knotes[i].as_mut().ok_or(ENOENT)?;
            let v = c.fflags & abi::NOTE_FFLAGSMASK;
            k.ufflags = match c.fflags & abi::NOTE_FFCTRLMASK {
                abi::NOTE_FFAND => k.ufflags & v,
                abi::NOTE_FFOR => k.ufflags | v,
                abi::NOTE_FFCOPY => v,
                _ => k.ufflags,
            };
        }
        let k = self.knotes[i].as_mut().ok_or(ENOENT)?;
        if c.filter == abi::EVFILT_USER && c.fflags & abi::NOTE_TRIGGER != 0 {
            k.triggered = true;
        }
        if c.flags & abi::EV_DISABLE != 0 {
            k.enabled = false;
            k.queued = None;
        } else if c.flags & abi::EV_ENABLE != 0 {
            k.enabled = true;
        }
        let k = *k;
        if !k.enabled {
            return Ok(());
        }
        // Initial or renewed activation check.
        let active = match c.filter {
            abi::EVFILT_USER => k.triggered,
            abi::EVFILT_TIMER => {
                if k.deadline <= now {
                    self.advance_one(i, now);
                }
                self.knotes[i].is_some_and(|k| k.fired > 0)
            }
            _ => probe
                .and_then(|p| level_of(&p, c.filter))
                .is_some_and(Level::ready),
        };
        if active {
            self.activate(i, wake);
        }
        Ok(())
    }

    fn advance_one(&mut self, i: usize, now: u64) {
        if let Some(k) = self.knotes[i].as_mut() {
            if k.deadline <= now {
                let n = (now - k.deadline) / k.period + 1;
                k.fired = k.fired.saturating_add(n.min(i64::MAX as u64) as i64);
                k.deadline = k.deadline.saturating_add(n.saturating_mul(k.period));
            }
        }
    }

    /// Deliver queued knotes of `kq` in queue order into `out`.
    fn collect(&mut self, files: &dyn Files, kq: u8, out: &mut [KEvent]) -> usize {
        let mut n = 0;
        let mut floor = 0u64;
        // Knotes that stay queued after delivery move behind this pass.
        let pass_end = self.seq;
        while n < out.len() {
            let next = (0..K)
                .filter(|&i| {
                    matches!(self.knotes[i], Some(k) if k.kq == kq
                        && k.queued.is_some_and(|s| s > floor && s <= pass_end))
                })
                .min_by_key(|&i| self.knotes[i].and_then(|k| k.queued));
            let Some(i) = next else { break };
            let Some(k) = self.knotes[i] else { break };
            floor = k.queued.unwrap_or(0);
            let mut ev = KEvent {
                ident: k.ident,
                filter: k.filter,
                flags: k.flags,
                fflags: 0,
                data: 0,
                udata: k.udata,
            };
            let mut stays = false;
            match k.filter {
                abi::EVFILT_READ | abi::EVFILT_WRITE => {
                    let p = files.probe(k.ident as i32).filter(|p| p.file == k.file);
                    let Some(p) = p else {
                        self.stats.stale += 1;
                        self.knotes[i] = None;
                        continue;
                    };
                    let lvl = level_of(&p, k.filter).unwrap_or(Level {
                        data: 0,
                        eof: false,
                    });
                    if !lvl.ready() {
                        // Level-triggered condition went away before
                        // delivery: drop it from the queue, report nothing.
                        if let Some(m) = self.knotes[i].as_mut() {
                            m.queued = None;
                        }
                        continue;
                    }
                    ev.data = lvl.data;
                    if lvl.eof {
                        ev.flags |= abi::EV_EOF;
                    }
                    stays = k.flags & abi::EV_CLEAR == 0;
                }
                abi::EVFILT_TIMER => {
                    ev.data = k.fired;
                    if let Some(m) = self.knotes[i].as_mut() {
                        m.fired = 0;
                    }
                }
                _ => {
                    ev.fflags = k.ufflags;
                    if k.flags & abi::EV_CLEAR != 0 {
                        if let Some(m) = self.knotes[i].as_mut() {
                            m.triggered = false;
                            m.ufflags = 0;
                        }
                    } else {
                        stays = true;
                    }
                }
            }
            out[n] = ev;
            n += 1;
            if k.flags & abi::EV_ONESHOT != 0 {
                self.knotes[i] = None;
                continue;
            }
            let s = self.next_seq();
            if let Some(m) = self.knotes[i].as_mut() {
                if k.flags & abi::EV_DISPATCH != 0 {
                    m.enabled = false;
                    m.queued = None;
                } else {
                    m.queued = if stays { Some(s) } else { None };
                }
            }
        }
        n
    }

    // ---- poll ---------------------------------------------------------------

    /// `poll(fds, nfds, timeout)`; fills `revents`. More than `P` entries is
    /// EINVAL.
    pub fn poll(
        &mut self,
        files: &dyn Files,
        fds: &mut [PollFd],
        timeout: Option<u64>,
        now: u64,
    ) -> Result<Outcome, i32> {
        if fds.len() > P {
            return Err(EINVAL);
        }
        let n = Self::scan(files, fds);
        if n > 0 || timeout == Some(0) {
            return Ok(Outcome::Done(n));
        }
        let mut list = [-1i32; P];
        for (d, s) in list.iter_mut().zip(fds.iter()) {
            *d = s.fd;
        }
        self.block(
            WaitKind::Poll {
                fds: list,
                n: fds.len(),
            },
            timeout.map(|t| now.saturating_add(t)),
        )
    }

    /// Readiness per entry, following the event-filter mapping: readable
    /// data gives POLLIN|POLLRDNORM, writable space without EOF gives
    /// POLLOUT|POLLWRNORM (both masked by `events`); EOF on either side gives
    /// POLLHUP; an invalid descriptor POLLNVAL; negative fds are skipped.
    fn scan(files: &dyn Files, fds: &mut [PollFd]) -> usize {
        let mut n = 0;
        for e in fds.iter_mut() {
            e.revents = 0;
            if e.fd < 0 {
                continue;
            }
            let Some(p) = files.probe(e.fd) else {
                e.revents = abi::POLLNVAL;
                n += 1;
                continue;
            };
            let mut r = 0;
            if let Some(l) = p.read {
                if l.data > 0 {
                    r |= e.events & (abi::POLLIN | abi::POLLRDNORM);
                }
                if l.eof {
                    r |= abi::POLLHUP;
                }
            }
            if let Some(l) = p.write {
                if l.eof {
                    r |= abi::POLLHUP;
                } else if l.data > 0 {
                    r |= e.events & (abi::POLLOUT | abi::POLLWRNORM);
                }
            }
            e.revents = r;
            if r != 0 {
                n += 1;
            }
        }
        n
    }

    // ---- waits --------------------------------------------------------------

    fn block(&mut self, kind: WaitKind<P>, deadline: Option<u64>) -> Result<Outcome, i32> {
        let slot = self.waiters.iter().position(|w| !w.live).ok_or(ENOMEM)?;
        let seq = self.next_seq();
        let w = &mut self.waiters[slot];
        w.gen = w.gen.wrapping_add(1).max(1);
        w.kind = kind;
        w.deadline = deadline;
        w.seq = seq;
        w.gone = None;
        w.live = true;
        Ok(Outcome::Block(WaitId {
            slot: slot as u16,
            gen: w.gen,
        }))
    }

    /// Block order of a live wait (FIFO sequence), for tracing.
    pub fn block_seq(&self, id: WaitId) -> Option<u64> {
        self.waiter(id).map(|i| self.waiters[i].seq)
    }

    fn waiter(&self, id: WaitId) -> Option<usize> {
        let i = id.slot as usize;
        let w = self.waiters.get(i)?;
        (w.live && w.gen == id.gen).then_some(i)
    }

    /// Continue a blocked kevent or poll after a wake (or a spurious
    /// resume). `out` is the caller's event buffer for kevent (same length as
    /// at the call) or its pollfd array for poll. Returns Done when events
    /// are ready, the deadline has passed or the kqueue is gone (Err EBADF);
    /// otherwise the same wait stays registered and the caller blocks again.
    pub fn resume(
        &mut self,
        files: &dyn Files,
        id: WaitId,
        out: Buf<'_>,
        now: u64,
    ) -> Result<Outcome, i32> {
        let i = self.waiter(id).ok_or(EINVAL)?;
        let w = self.waiters[i];
        if let Some(e) = w.gone {
            self.waiters[i].live = false;
            return Err(e);
        }
        let n = match (w.kind, out) {
            (WaitKind::Kevent { kq, nevents, .. }, Buf::Kevent(ev)) => {
                let m = nevents.min(ev.len());
                self.collect(files, kq, &mut ev[..m])
            }
            (WaitKind::Poll { .. }, Buf::Poll(fds)) => Self::scan(files, fds),
            _ => {
                self.waiters[i].live = false;
                return Err(EINVAL);
            }
        };
        if n > 0 {
            self.waiters[i].live = false;
            return Ok(Outcome::Done(n));
        }
        if w.deadline.is_some_and(|d| d <= now) {
            self.waiters[i].live = false;
            self.stats.timeouts += 1;
            return Ok(Outcome::Done(0));
        }
        self.stats.rewaits += 1;
        Ok(Outcome::Block(id))
    }

    /// The waiting thread was canceled or torn down: forget the wait.
    /// Returns whether it was live.
    pub fn cancel(&mut self, id: WaitId) -> bool {
        match self.waiter(id) {
            Some(i) => {
                self.waiters[i].live = false;
                true
            }
            None => false,
        }
    }

    /// Process teardown: every kqueue, knote and wait goes.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn check(&self) -> Result<(), &'static str> {
        for (i, k) in self.knotes.iter().enumerate() {
            let Some(k) = k else { continue };
            if self.kqs.get(k.kq as usize).is_none_or(|q| q.is_none()) {
                return Err("knote on a dead kqueue");
            }
            if k.queued.is_some() && !k.enabled {
                return Err("disabled knote queued");
            }
            if self.find(k.kq, k.ident, k.filter) != Some(i) {
                return Err("duplicate knote");
            }
        }
        for w in self.waiters.iter().filter(|w| w.live) {
            if let WaitKind::Kevent { kq, fd, .. } = w.kind {
                let alive = matches!(self.kqs[kq as usize], Some(q) if q.fd == fd);
                if !alive && w.gone.is_none() {
                    return Err("kevent waiter on a dead kqueue without an error");
                }
            }
        }
        if self.stats.stale != 0 {
            return Err("stale knote: close hook missed");
        }
        Ok(())
    }
}

/// The caller's output buffer for [`Hub::resume`].
pub enum Buf<'a> {
    Kevent(&'a mut [KEvent]),
    Poll(&'a mut [PollFd]),
}
