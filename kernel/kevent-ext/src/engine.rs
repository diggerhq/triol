//! The K04 engine: kqueues for `kevent64`, `kevent_qos` and `kevent_id`,
//! with READ/WRITE (over F07's [`Files`]), TIMER (leeway, Mach time,
//! absolute), USER and MACHPORT (over [`Ports`]) knotes, udata-specific
//! keys, the workq kqueue, workloops and their thread requests.
//!
//! Same shape as F07's hub (SEMANTICS.md is the contract): architecture-free,
//! allocation-free, never blocks and never touches a scheduler. A call that
//! must wait returns [`Outcome::Block`]; the engine reports every wait that
//! may now finish, and every thread request, through the caller's `wake`
//! sink ([`Wake`]); the caller re-runs [`Engine::resume`] when the thread
//! runs again (spurious resumes are harmless rewaits).
//!
//! Invariants ([`Engine::check`]):
//! - A queued knote is enabled and belongs to a live kqueue.
//! - A knote key (kqueue, ident, filter, specific udata) is unique.
//! - A workq kqueue or workloop with an active knote has a thread request
//!   outstanding: no event is stranded without someone to collect it.
//! - Every live waiter waits on a live descriptor kqueue or has its terminal
//!   error set.
//! - `stats.stale` is 0: the close and port hooks removed every knote whose
//!   source went away.

use core::fmt;

use crate::abi::{self, errno::*, Kev};
pub use tirol_events::events::{Files, Level, Outcome, Probe, WaitId};

/// What the Mach layer (F04) knows about one receive right of this task.
pub trait Ports {
    /// Embeddings with per-call receive buffers can opt into additional
    /// options. The default contract still requires an explicit buffer.
    fn accepts_aux(&self, _change: &Kev) -> bool {
        false
    }

    /// Receive into a registration buffer, or use a per-call buffer in
    /// embeddings which accepted that form at registration time.
    fn receive_event(&mut self, ev: &mut Kev, buf: u64, size: u64, options: u32) {
        let r = self.receive(
            ev.ident as u32,
            buf,
            size,
            options & abi::MACH_RCV_LARGE != 0,
        );
        ev.fflags = r.kr;
        ev.ext[0] = buf;
        ev.ext[1] = r.size;
    }

    /// Data for a notification with no direct receive.
    fn notification_data(&self, _name: u32, queued: usize) -> i64 {
        queued as i64
    }

    /// Optional additional validation before installing a receive filter.
    fn validate_change(&self, _change: &Kev) -> Result<(), i32> {
        Ok(())
    }

    /// Messages queued on `name`, or None when `name` is not a receive right
    /// of the task.
    fn queued(&self, name: u32) -> Option<usize>;
    /// Dequeue the first message on `name` into the user buffer `buf` of
    /// `size` bytes, as `mach_msg` with MACH_RCV_MSG (and MACH_RCV_LARGE when
    /// `large`) would. Only called when `queued(name) > 0`.
    fn receive(&mut self, name: u32, buf: u64, size: u64, large: bool) -> Rcv;
}

/// Result of a direct receive: the `mach_msg` return code and the received
/// (or, when too large, the required) size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rcv {
    pub kr: u32,
    pub size: u64,
}

/// A kqueue as a call names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A kqueue descriptor.
    Fd(i32),
    /// The process's workq kqueue (`kevent_qos(-1, ..., KEVENT_FLAG_WORKQ)`).
    Workq,
    /// A workloop (`kevent_id(id, ..., KEVENT_FLAG_WORKLOOP)`).
    Workloop(u64),
}

/// What the engine asks of the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// The blocked call may be able to finish: make its thread runnable.
    Wait(WaitId),
    /// Thread request: run a workqueue thread that services this kqueue
    /// ([`Engine::service`]).
    Thread(Target),
}

/// Which call is being served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// `kevent64(kq, ..., flags, timeout)`; timeout None is forever.
    Kevent64 { kq: i32, timeout: Option<u64> },
    /// `kevent_qos(kq, ..., flags)`.
    KeventQos { kq: i32 },
    /// `kevent_id(id, ..., flags)`.
    KeventId { id: u64 },
}

/// An entry point the engine refuses, for the `T0 UNSUPPORTED` record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// A `KEVENT_FLAG_*` bit outside the accepted set.
    KeventFlag,
    /// A known filter that is not implemented (absolute value).
    Filter(u16),
    /// MACH_RCV_MSG into the stack data buffer (ext[0] == 0).
    RcvStack,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeventFlag => f.write_str("kevent_flag"),
            Self::Filter(n) => write!(f, "kevent_filter_{n}"),
            Self::RcvStack => f.write_str("kevent_rcv_stack"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Resumes that found nothing and blocked again.
    pub rewaits: u64,
    /// `Wake::Wait` callbacks issued.
    pub wakes: u64,
    /// Waits that ended by deadline.
    pub timeouts: u64,
    /// Knotes whose source went away without a hook. Must stay 0.
    pub stale: u64,
    /// Thread requests posted.
    pub requests: u64,
}

/// Most changes or events one call handles (limit).
pub const MAX_LIST: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Knote {
    kq: u8,
    ident: u64,
    filter: i16,
    /// abi::EV_KEEP bits.
    flags: u16,
    udata: u64,
    qos: i32,
    enabled: bool,
    queued: Option<u64>,
    born: u64,
    // READ/WRITE
    file: u64,
    // TIMER
    period: u64,
    deadline: u64,
    armed: bool,
    absolute: bool,
    fired: i64,
    // USER
    ufflags: u32,
    triggered: bool,
    // MACHPORT
    rcv: u32,
    buf: u64,
    size: u64,
    vanished: bool,
}

impl Knote {
    fn specific(&self) -> Option<u64> {
        (self.flags & abi::EV_UDATA_SPECIFIC != 0).then_some(self.udata)
    }
}

#[derive(Clone, Copy, Debug)]
struct Kq {
    target: Target,
    requested: bool,
}

#[derive(Clone, Copy, Debug)]
struct Waiter {
    gen: u32,
    kq: u8,
    nevents: usize,
    deadline: Option<u64>,
    seq: u64,
    gone: Option<i32>,
    live: bool,
}

const NO_WAITER: Waiter = Waiter {
    gen: 0,
    kq: 0,
    nevents: 0,
    deadline: None,
    seq: 0,
    gone: None,
    live: false,
};

const UNSUP_MAX: usize = 8;

/// `Q` kqueues (descriptor, workq and workloops together), `K` knotes, `W`
/// concurrent waits.
pub struct Engine<const Q: usize, const K: usize, const W: usize> {
    kqs: [Option<Kq>; Q],
    knotes: [Option<Knote>; K],
    waiters: [Waiter; W],
    seq: u64,
    /// Mach timebase: ns = ticks * numer / denom.
    pub numer: u32,
    pub denom: u32,
    pub stats: Stats,
    unsup: [Option<Unsupported>; UNSUP_MAX],
    nunsup: usize,
    filters: Option<&'static [i16]>,
    /// Negative control (feature `drop-machport-wake`): the next
    /// port_changed activates nothing.
    drop_port_wake: bool,
}

fn filter_class(f: i16) -> Result<(), (i32, Option<Unsupported>)> {
    match f {
        abi::EVFILT_READ
        | abi::EVFILT_WRITE
        | abi::EVFILT_TIMER
        | abi::EVFILT_MACHPORT
        | abi::EVFILT_USER => Ok(()),
        abi::EVFILT_AIO
        | abi::EVFILT_VNODE
        | abi::EVFILT_PROC
        | abi::EVFILT_SIGNAL
        | abi::EVFILT_FS
        | abi::EVFILT_VM
        | abi::EVFILT_EXCEPT
        | abi::EVFILT_WORKLOOP => Err((ENOTSUP, Some(Unsupported::Filter(f.unsigned_abs())))),
        _ => Err((EINVAL, None)),
    }
}

/// Timer spec: (value in ns, absolute). Validated only on ADD.
fn timer_spec(c: &Kev, numer: u32, denom: u32) -> Result<(u64, bool), i32> {
    if c.data < 0 {
        return Err(EINVAL);
    }
    let unit = c.fflags & abi::NOTE_TIMER_UNITS;
    if unit.count_ones() > 1 {
        return Err(EINVAL);
    }
    if c.fflags & !abi::NOTE_TIMER_ACCEPT != 0 {
        return Err(ENOTSUP);
    }
    let d = c.data as u64;
    let v = match unit {
        0 => d.saturating_mul(1_000_000),
        abi::NOTE_SECONDS => d.saturating_mul(abi::NSEC_PER_SEC),
        abi::NOTE_USECONDS => d.saturating_mul(1_000),
        abi::NOTE_NSECONDS => d,
        _ => abi::mach_to_ns(d, numer, denom),
    };
    Ok((v, c.fflags & abi::NOTE_ABSOLUTE != 0))
}

fn level_of(p: &Probe, filter: i16) -> Option<Level> {
    if filter == abi::EVFILT_READ {
        p.read
    } else {
        p.write
    }
}

fn error_entry(c: &Kev, e: i32) -> Kev {
    Kev {
        ident: c.ident,
        filter: c.filter,
        flags: abi::EV_ERROR,
        udata: c.udata,
        data: e as i64,
        ..Kev::default()
    }
}

impl<const Q: usize, const K: usize, const W: usize> Default for Engine<Q, K, W> {
    fn default() -> Self {
        Self::new(1, 1)
    }
}

impl<const Q: usize, const K: usize, const W: usize> Engine<Q, K, W> {
    /// `numer/denom`: the Mach timebase the commpage publishes.
    pub const fn new(numer: u32, denom: u32) -> Self {
        assert!(Q > 0 && Q <= 255 && W > 0 && W <= 65535);
        Self {
            kqs: [None; Q],
            knotes: [None; K],
            waiters: [NO_WAITER; W],
            seq: 0,
            numer,
            denom,
            stats: Stats {
                rewaits: 0,
                wakes: 0,
                timeouts: 0,
                stale: 0,
                requests: 0,
            },
            unsup: [None; UNSUP_MAX],
            nunsup: 0,
            filters: None,
            drop_port_wake: cfg!(feature = "drop-machport-wake"),
        }
    }

    /// Restrict a new engine to the filters its embedding kernel can serve.
    /// Rejections go through the ordinary per-change EV_ERROR path.
    pub const fn with_filters(numer: u32, denom: u32, filters: &'static [i16]) -> Self {
        let mut engine = Self::new(numer, denom);
        engine.filters = Some(filters);
        engine
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    // ---- queries ------------------------------------------------------------

    pub fn live_kqueues(&self) -> usize {
        self.kqs.iter().flatten().count()
    }
    pub fn live_knotes(&self) -> usize {
        self.knotes.iter().flatten().count()
    }
    pub fn live_waiters(&self) -> usize {
        self.waiters.iter().filter(|w| w.live).count()
    }
    pub fn exists(&self, t: Target) -> bool {
        self.kq_of(t).is_some()
    }
    /// Whether `t` has a thread request outstanding.
    pub fn requested(&self, t: Target) -> bool {
        self.kq_of(t)
            .and_then(|i| self.kqs[i as usize])
            .is_some_and(|q| q.requested)
    }

    /// Unsupported entry points hit since the last call, oldest first (at
    /// most 8 are kept per drain).
    pub fn take_unsupported(&mut self, f: &mut dyn FnMut(Unsupported)) {
        for u in self.unsup[..self.nunsup].iter().flatten() {
            f(*u);
        }
        self.unsup = [None; UNSUP_MAX];
        self.nunsup = 0;
    }

    fn note_unsupported(&mut self, u: Unsupported) {
        if self.nunsup < UNSUP_MAX {
            self.unsup[self.nunsup] = Some(u);
            self.nunsup += 1;
        }
    }

    /// Earliest timer or wait deadline after `now`.
    pub fn next_deadline(&self, now: u64) -> Option<u64> {
        let t = self
            .knotes
            .iter()
            .flatten()
            .filter(|k| k.filter == abi::EVFILT_TIMER && k.enabled && k.armed)
            .map(|k| k.deadline);
        let w = self
            .waiters
            .iter()
            .filter(|w| w.live && w.gone.is_none())
            .filter_map(|w| w.deadline);
        t.chain(w).filter(|&d| d > now).min()
    }

    fn kq_of(&self, t: Target) -> Option<u8> {
        self.kqs
            .iter()
            .position(|k| matches!(k, Some(k) if k.target == t))
            .map(|i| i as u8)
    }

    fn new_kq(&mut self, t: Target) -> Result<u8, i32> {
        let slot = self.kqs.iter().position(|k| k.is_none()).ok_or(ENOMEM)?;
        self.kqs[slot] = Some(Kq {
            target: t,
            requested: false,
        });
        Ok(slot as u8)
    }

    /// Knote slots in creation order (hooks activate in this order, so the
    /// delivery order does not depend on slot reuse).
    fn by_birth(&self) -> [usize; K] {
        let mut idx = [0usize; K];
        for (i, v) in idx.iter_mut().enumerate() {
            *v = i;
        }
        idx.sort_unstable_by_key(|&i| self.knotes[i].map_or(u64::MAX, |k| k.born));
        idx
    }

    fn find(&self, kq: u8, ident: u64, filter: i16, specific: Option<u64>) -> Option<usize> {
        self.knotes.iter().position(|k| {
            matches!(k, Some(k) if k.kq == kq && k.ident == ident && k.filter == filter
                && k.specific() == specific)
        })
    }

    // ---- kqueue lifetime ----------------------------------------------------

    /// `kqueue()` made descriptor `fd`: register it for K04's calls.
    pub fn kqueue(&mut self, fd: i32) -> Result<(), i32> {
        if fd < 0 || self.kq_of(Target::Fd(fd)).is_some() {
            return Err(EBADF);
        }
        self.new_kq(Target::Fd(fd)).map(|_| ()).map_err(|_| EMFILE)
    }

    fn destroy_kq(&mut self, kq: u8, wake: &mut dyn FnMut(Wake)) {
        self.kqs[kq as usize] = None;
        for k in self.knotes.iter_mut() {
            if matches!(k, Some(n) if n.kq == kq) {
                *k = None;
            }
        }
        for w in self.waiters.iter_mut() {
            if w.live && w.kq == kq && w.gone.is_none() {
                w.gone = Some(EBADF);
            }
        }
        self.wake_if(wake, |w| w.kq == kq && w.gone == Some(EBADF));
    }

    /// A workloop with no knotes and no request goes away.
    fn reap(&mut self, kq: u8) {
        let Some(q) = self.kqs[kq as usize] else {
            return;
        };
        if matches!(q.target, Target::Workloop(_))
            && !q.requested
            && !self.knotes.iter().flatten().any(|k| k.kq == kq)
        {
            self.kqs[kq as usize] = None;
        }
    }

    // ---- hooks --------------------------------------------------------------

    /// Descriptor `fd` was closed (after the file layer released it).
    pub fn fd_closed(&mut self, fd: i32, wake: &mut dyn FnMut(Wake)) {
        for k in self.knotes.iter_mut() {
            if matches!(k, Some(n) if n.ident == fd as u64
                && (n.filter == abi::EVFILT_READ || n.filter == abi::EVFILT_WRITE))
            {
                *k = None;
            }
        }
        if let Some(kq) = self.kq_of(Target::Fd(fd)) {
            self.destroy_kq(kq, wake);
        }
    }

    /// Readiness of descriptor `fd` changed.
    pub fn fd_changed(&mut self, files: &dyn Files, fd: i32, wake: &mut dyn FnMut(Wake)) {
        let Some(p) = files.probe(fd) else { return };
        for i in self.by_birth() {
            let Some(k) = self.knotes[i] else { continue };
            if k.ident == fd as u64
                && (k.filter == abi::EVFILT_READ || k.filter == abi::EVFILT_WRITE)
                && k.enabled
                && k.file == p.file
                && level_of(&p, k.filter).is_some_and(|l| l.ready())
            {
                self.activate(i, wake);
            }
        }
    }

    /// The number of messages queued on port `name` changed.
    pub fn port_changed(&mut self, ports: &dyn Ports, name: u32, wake: &mut dyn FnMut(Wake)) {
        if self.drop_port_wake {
            // Negative control: lose exactly one wakeup.
            self.drop_port_wake = false;
            return;
        }
        if ports.queued(name).is_none_or(|n| n == 0) {
            return;
        }
        for i in self.by_birth() {
            let Some(k) = self.knotes[i] else { continue };
            if k.filter == abi::EVFILT_MACHPORT && k.ident == name as u64 && k.enabled {
                self.activate(i, wake);
            }
        }
    }

    /// Only enabled, live interests can wake this particular queue.
    pub fn watches_port(&self, target: Target, name: u32) -> bool {
        let Some(q) = self.kq_of(target) else {
            return false;
        };
        self.knotes.iter().flatten().any(|k| {
            k.kq == q
                && k.filter == abi::EVFILT_MACHPORT
                && k.ident == u64::from(name)
                && k.enabled
                && !k.vanished
        })
    }

    /// Reconcile only one queue against its owner's receive namespace.
    /// Two guest tasks may both own a receive name with the same value.
    pub fn refresh_queue(&mut self, target: Target, ports: &dyn Ports, wake: &mut dyn FnMut(Wake)) {
        let Some(q) = self.kq_of(target) else { return };
        for i in self.by_birth() {
            let Some(k) = self.knotes[i] else { continue };
            if k.kq != q || k.filter != abi::EVFILT_MACHPORT || k.vanished {
                continue;
            }
            match ports.queued(k.ident as u32) {
                None if k.flags & abi::EV_VANISHED == 0 => self.knotes[i] = None,
                None => {
                    self.knotes[i].as_mut().unwrap().vanished = true;
                    if k.enabled {
                        self.activate(i, wake);
                    }
                }
                Some(0) => self.knotes[i].as_mut().unwrap().queued = None,
                Some(_) if k.enabled && k.queued.is_none() => self.activate(i, wake),
                Some(_) => {}
            }
        }
    }

    /// The receive right `name` died.
    pub fn port_gone(&mut self, name: u32, wake: &mut dyn FnMut(Wake)) {
        for i in self.by_birth() {
            let Some(k) = self.knotes[i] else { continue };
            if k.filter != abi::EVFILT_MACHPORT || k.ident != name as u64 {
                continue;
            }
            if k.flags & abi::EV_VANISHED != 0 {
                self.knotes[i].as_mut().unwrap().vanished = true;
                if k.enabled {
                    self.activate(i, wake);
                }
            } else {
                self.knotes[i] = None;
            }
        }
    }

    // ---- activation and wakes -------------------------------------------

    fn activate(&mut self, i: usize, wake: &mut dyn FnMut(Wake)) {
        let Some(k) = self.knotes[i] else { return };
        if k.queued.is_none() {
            let s = self.next_seq();
            self.knotes[i].as_mut().unwrap().queued = Some(s);
        }
        self.notify(k.kq, wake);
    }

    fn notify(&mut self, kq: u8, wake: &mut dyn FnMut(Wake)) {
        let Some(q) = self.kqs[kq as usize] else {
            return;
        };
        match q.target {
            Target::Fd(_) => self.wake_if(wake, |w| w.kq == kq && w.gone.is_none()),
            t => {
                if !q.requested {
                    self.kqs[kq as usize].as_mut().unwrap().requested = true;
                    self.stats.requests += 1;
                    wake(Wake::Thread(t));
                }
            }
        }
    }

    /// Wake every live waiter matching `pred`, in block order.
    fn wake_if(&mut self, wake: &mut dyn FnMut(Wake), pred: impl Fn(&Waiter) -> bool) {
        let mut last = 0u64;
        loop {
            let next = (0..W)
                .filter(|&i| {
                    let w = &self.waiters[i];
                    w.live && w.seq > last && pred(w)
                })
                .min_by_key(|&i| self.waiters[i].seq);
            let Some(i) = next else { break };
            last = self.waiters[i].seq;
            self.stats.wakes += 1;
            wake(Wake::Wait(WaitId {
                slot: i as u16,
                gen: self.waiters[i].gen,
            }));
        }
    }

    fn has_active(&self, kq: u8) -> bool {
        self.knotes
            .iter()
            .flatten()
            .any(|k| k.kq == kq && k.queued.is_some())
    }

    // ---- time -------------------------------------------------------------

    fn fire(&mut self, i: usize, now: u64) {
        let k = self.knotes[i].as_mut().unwrap();
        if k.absolute {
            k.fired = 1;
            k.armed = false;
        } else {
            let n = (now - k.deadline) / k.period + 1;
            k.fired = k.fired.saturating_add(n.min(i64::MAX as u64) as i64);
            k.deadline = k.deadline.saturating_add(n.saturating_mul(k.period));
        }
    }

    /// The clock reached `now`: fire due timers and end due waits.
    pub fn advance(&mut self, now: u64, wake: &mut dyn FnMut(Wake)) {
        let mut last: Option<(u64, u64)> = None;
        loop {
            let next = (0..K)
                .filter_map(|i| {
                    let k = self.knotes[i]?;
                    let key = (k.deadline, k.born);
                    (k.filter == abi::EVFILT_TIMER
                        && k.enabled
                        && k.armed
                        && k.deadline <= now
                        && last.is_none_or(|l| key > l))
                    .then_some((key, i))
                })
                .min();
            let Some((key, i)) = next else { break };
            last = Some(key);
            self.fire(i, now);
            self.activate(i, wake);
        }
        self.wake_if(wake, |w| {
            w.gone.is_none() && w.deadline.is_some_and(|d| d <= now)
        });
    }

    // ---- changes ------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn apply(
        &mut self,
        files: &dyn Files,
        ports: &dyn Ports,
        kq: u8,
        c: &Kev,
        now: u64,
        wake: &mut dyn FnMut(Wake),
    ) -> Result<(), i32> {
        if self.filters.is_some_and(|list| !list.contains(&c.filter)) {
            self.note_unsupported(Unsupported::Filter(c.filter.unsigned_abs()));
            return Err(ENOTSUP);
        }
        if let Err((e, u)) = filter_class(c.filter) {
            if let Some(u) = u {
                self.note_unsupported(u);
            }
            return Err(e);
        }
        if c.flags & !abi::EV_ACCEPT != 0 {
            return Err(ENOTSUP);
        }
        if c.flags & abi::EV_VANISHED != 0 && c.flags & abi::EV_UDATA_SPECIFIC == 0 {
            return Err(EINVAL);
        }
        let specific = (c.flags & abi::EV_UDATA_SPECIFIC != 0).then_some(c.udata);
        let existing = self.find(kq, c.ident, c.filter, specific);
        if c.flags & abi::EV_DELETE != 0 {
            let i = existing.ok_or(ENOENT)?;
            self.knotes[i] = None;
            return Ok(());
        }
        // Source check.
        let mut file = 0;
        match c.filter {
            abi::EVFILT_READ | abi::EVFILT_WRITE => {
                if c.fflags != 0 {
                    return Err(ENOTSUP);
                }
                let fd = i32::try_from(c.ident).map_err(|_| EBADF)?;
                let p = files.probe(fd).ok_or(EBADF)?;
                level_of(&p, c.filter).ok_or(EINVAL)?;
                file = p.file;
            }
            abi::EVFILT_MACHPORT => {
                ports.validate_change(c)?;
                let aux = ports.accepts_aux(c);
                if !aux && c.fflags & !abi::MACH_RCV_ACCEPT != 0 {
                    return Err(ENOTSUP);
                }
                if !aux && c.fflags & abi::MACH_RCV_MSG != 0 && c.ext[0] == 0 {
                    self.note_unsupported(Unsupported::RcvStack);
                    return Err(ENOTSUP);
                }
                let name = u32::try_from(c.ident).map_err(|_| EINVAL)?;
                ports.queued(name).ok_or(EINVAL)?;
            }
            _ => {}
        }
        let add = c.flags & abi::EV_ADD != 0;
        let spec = if add && c.filter == abi::EVFILT_TIMER {
            Some(timer_spec(c, self.numer, self.denom)?)
        } else {
            None
        };
        let i = match existing {
            Some(i) => {
                if c.flags & (abi::EV_ADD | abi::EV_ENABLE | abi::EV_DISABLE) == 0
                    && c.filter != abi::EVFILT_USER
                {
                    return Ok(());
                }
                i
            }
            None => {
                if !add {
                    return Err(ENOENT);
                }
                let slot = self.knotes.iter().position(|k| k.is_none()).ok_or(ENOMEM)?;
                let born = self.next_seq();
                self.knotes[slot] = Some(Knote {
                    kq,
                    ident: c.ident,
                    filter: c.filter,
                    flags: 0,
                    udata: 0,
                    qos: 0,
                    enabled: true,
                    queued: None,
                    born,
                    file,
                    period: 0,
                    deadline: 0,
                    armed: false,
                    absolute: false,
                    fired: 0,
                    ufflags: 0,
                    triggered: false,
                    rcv: 0,
                    buf: 0,
                    size: 0,
                    vanished: false,
                });
                slot
            }
        };
        let k = self.knotes[i].as_mut().unwrap();
        if add {
            k.flags = c.flags & abi::EV_KEEP;
            k.udata = c.udata;
            k.qos = c.qos;
            if let Some((v, absolute)) = spec {
                k.absolute = absolute;
                k.armed = true;
                k.fired = 0;
                k.queued = None;
                if absolute {
                    k.period = 0;
                    k.deadline = v;
                } else {
                    k.period = v.max(1);
                    k.deadline = now.saturating_add(v);
                }
            }
            if c.filter == abi::EVFILT_MACHPORT {
                k.rcv = c.fflags;
                k.buf = c.ext[0];
                k.size = c.ext[1];
            }
        }
        if c.filter == abi::EVFILT_USER {
            let v = c.fflags & abi::NOTE_FFLAGSMASK;
            k.ufflags = match c.fflags & abi::NOTE_FFCTRLMASK {
                abi::NOTE_FFAND => k.ufflags & v,
                abi::NOTE_FFOR => k.ufflags | v,
                abi::NOTE_FFCOPY => v,
                _ => k.ufflags,
            };
            if c.fflags & abi::NOTE_TRIGGER != 0 {
                k.triggered = true;
            }
        }
        if c.flags & abi::EV_DISABLE != 0 {
            k.enabled = false;
            k.queued = None;
        } else if c.flags & abi::EV_ENABLE != 0 {
            k.enabled = true;
        }
        if !k.enabled {
            return Ok(());
        }
        let k = *k;
        let active = match k.filter {
            abi::EVFILT_USER => k.triggered,
            abi::EVFILT_TIMER => {
                if k.armed && k.deadline <= now {
                    self.fire(i, now);
                }
                self.knotes[i].unwrap().fired > 0
            }
            abi::EVFILT_MACHPORT => {
                k.vanished || ports.queued(k.ident as u32).is_some_and(|n| n > 0)
            }
            _ => files
                .probe(k.ident as i32)
                .and_then(|p| level_of(&p, k.filter))
                .is_some_and(|l| l.ready()),
        };
        if active {
            self.activate(i, wake);
        }
        Ok(())
    }

    // ---- collect ------------------------------------------------------------

    fn collect(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        kq: u8,
        out: &mut [Kev],
    ) -> usize {
        let start = self.seq;
        let mut n = 0;
        let mut last = 0u64;
        while n < out.len() {
            let next = (0..K)
                .filter_map(|i| {
                    let k = self.knotes[i]?;
                    let s = k.queued?;
                    (k.kq == kq && s > last && s <= start).then_some((s, i))
                })
                .min();
            let Some((s, i)) = next else { break };
            last = s;
            if let Some(ev) = self.deliver(files, ports, i) {
                out[n] = ev;
                n += 1;
                // A vanished MACHPORT knote is already gone.
                let Some(k) = self.knotes[i] else { continue };
                if k.flags & abi::EV_ONESHOT != 0 {
                    self.knotes[i] = None;
                } else if k.flags & abi::EV_DISPATCH != 0 {
                    let k = self.knotes[i].as_mut().unwrap();
                    k.enabled = false;
                    k.queued = None;
                }
            }
        }
        n
    }

    /// One eligible knote: its event, or None (dropped or no longer ready).
    fn deliver(&mut self, files: &dyn Files, ports: &mut dyn Ports, i: usize) -> Option<Kev> {
        let k = self.knotes[i].unwrap();
        let mut ev = Kev {
            ident: k.ident,
            filter: k.filter,
            flags: k.flags & abi::EV_REPORT,
            qos: k.qos,
            udata: k.udata,
            ..Kev::default()
        };
        let clear = k.flags & abi::EV_CLEAR != 0;
        // Stay active (level) or go inactive (edge / CLEAR).
        let requeue = |s: &mut Self, keep: bool| {
            let q = if keep { Some(s.next_seq()) } else { None };
            if let Some(k) = s.knotes[i].as_mut() {
                k.queued = q;
            }
        };
        match k.filter {
            abi::EVFILT_READ | abi::EVFILT_WRITE => {
                let p = files.probe(k.ident as i32);
                if p.is_none_or(|p| p.file != k.file) {
                    self.stats.stale += 1;
                    self.knotes[i] = None;
                    return None;
                }
                let p = p.unwrap();
                let l = level_of(&p, k.filter).filter(|l| l.ready());
                let Some(l) = l else {
                    requeue(self, false);
                    return None;
                };
                ev.data = l.data;
                if l.eof {
                    ev.flags |= abi::EV_EOF;
                }
                requeue(self, !clear);
            }
            abi::EVFILT_TIMER => {
                ev.data = k.fired;
                self.knotes[i].as_mut().unwrap().fired = 0;
                requeue(self, false);
            }
            abi::EVFILT_USER => {
                ev.fflags = k.ufflags;
                if clear {
                    let m = self.knotes[i].as_mut().unwrap();
                    m.triggered = false;
                    m.ufflags = 0;
                }
                requeue(self, !clear);
            }
            _ => {
                // MACHPORT
                if k.vanished {
                    ev.flags |= abi::EV_VANISHED | abi::EV_EOF;
                    self.knotes[i] = None;
                    return Some(ev);
                }
                let name = k.ident as u32;
                let Some(q) = ports.queued(name) else {
                    self.stats.stale += 1;
                    self.knotes[i] = None;
                    return None;
                };
                if q == 0 {
                    requeue(self, false);
                    return None;
                }
                if k.rcv & abi::MACH_RCV_MSG != 0 {
                    ports.receive_event(&mut ev, k.buf, k.size, k.rcv);
                } else {
                    ev.data = ports.notification_data(name, q);
                }
                requeue(self, !clear);
            }
        }
        Some(ev)
    }

    // ---- the calls ----------------------------------------------------------

    /// Resolve the call's kqueue (creating the workq kqueue or a workloop
    /// when the rules allow), returning its slot and whether it never waits.
    fn target(&mut self, call: Call, kflags: u32) -> Result<(u8, bool), i32> {
        let wq = kflags & abi::KEVENT_FLAG_WORKQ != 0;
        let wl = kflags & abi::KEVENT_FLAG_WORKLOOP != 0;
        let dynamic = kflags & abi::KEVENT_FLAG_DYNAMIC;
        match call {
            Call::Kevent64 { kq, .. } => {
                if wq || wl || dynamic != 0 {
                    return Err(EINVAL);
                }
                Ok((self.kq_of(Target::Fd(kq)).ok_or(EBADF)?, false))
            }
            Call::KeventQos { kq } => {
                if wl || dynamic != 0 {
                    return Err(EINVAL);
                }
                if !wq {
                    return Ok((self.kq_of(Target::Fd(kq)).ok_or(EBADF)?, false));
                }
                if kq != -1 {
                    return Err(EINVAL);
                }
                match self.kq_of(Target::Workq) {
                    Some(s) => Ok((s, true)),
                    None => Ok((self.new_kq(Target::Workq)?, true)),
                }
            }
            Call::KeventId { id } => {
                if !wl || wq || id == 0 || dynamic == abi::KEVENT_FLAG_DYNAMIC {
                    return Err(EINVAL);
                }
                let t = Target::Workloop(id);
                match self.kq_of(t) {
                    Some(s) if dynamic == abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST => {
                        // The call still ends on this workloop: reap it if empty.
                        self.reap(s);
                        Err(abi::EEXIST)
                    }
                    Some(s) => Ok((s, true)),
                    None if dynamic == abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST => Err(ENOENT),
                    None => Ok((self.new_kq(t)?, true)),
                }
            }
        }
    }

    /// `kevent64`, `kevent_qos` or `kevent_id` with decoded lists. Returns
    /// Done(count written to `out`) or Block; Err is the call's errno.
    #[allow(clippy::too_many_arguments)]
    pub fn kevent(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        call: Call,
        kflags: u32,
        changes: &[Kev],
        out: &mut [Kev],
        now: u64,
        wake: &mut dyn FnMut(Wake),
    ) -> Result<Outcome, i32> {
        if changes.len() > MAX_LIST || out.len() > MAX_LIST {
            return Err(EINVAL);
        }
        if kflags & !abi::KEVENT_FLAG_ACCEPT != 0 {
            self.note_unsupported(Unsupported::KeventFlag);
            return Err(ENOTSUP);
        }
        let (kq, never_wait) = self.target(call, kflags)?;
        let r = self.kevent_on(
            files, ports, kq, never_wait, call, kflags, changes, out, now, wake,
        );
        self.reap(kq);
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn kevent_on(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        kq: u8,
        never_wait: bool,
        call: Call,
        kflags: u32,
        changes: &[Kev],
        out: &mut [Kev],
        now: u64,
        wake: &mut dyn FnMut(Wake),
    ) -> Result<Outcome, i32> {
        let mut nout = 0;
        for c in changes {
            let r = self.apply(files, &*ports, kq, c, now, wake);
            if r.is_err() || c.flags & abi::EV_RECEIPT != 0 {
                let Some(slot) = out.get_mut(nout) else {
                    r?;
                    continue;
                };
                *slot = error_entry(c, r.err().unwrap_or(0));
                nout += 1;
            }
        }
        if nout > 0 || out.is_empty() || kflags & abi::KEVENT_FLAG_ERROR_EVENTS != 0 {
            return Ok(Outcome::Done(nout));
        }
        if never_wait {
            return Ok(Outcome::Done(self.serve(files, ports, kq, out, wake)));
        }
        let n = self.collect(files, ports, kq, out);
        let timeout = if kflags & abi::KEVENT_FLAG_IMMEDIATE != 0 {
            Some(0)
        } else {
            match call {
                Call::Kevent64 { timeout, .. } => timeout,
                _ => None,
            }
        };
        if n > 0 || timeout == Some(0) {
            return Ok(Outcome::Done(n));
        }
        let slot = self.waiters.iter().position(|w| !w.live).ok_or(ENOMEM)?;
        let seq = self.next_seq();
        let w = &mut self.waiters[slot];
        w.gen = w.gen.wrapping_add(1);
        w.kq = kq;
        w.nevents = out.len();
        w.deadline = timeout.map(|t| now.saturating_add(t));
        w.seq = seq;
        w.gone = None;
        w.live = true;
        Ok(Outcome::Block(WaitId {
            slot: slot as u16,
            gen: w.gen,
        }))
    }

    /// Collect as the servicer of a workq kqueue or workloop: the request is
    /// consumed, and re-posted if events are left.
    fn serve(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        kq: u8,
        out: &mut [Kev],
        wake: &mut dyn FnMut(Wake),
    ) -> usize {
        if let Some(q) = self.kqs[kq as usize].as_mut() {
            q.requested = false;
        }
        let n = self.collect(files, ports, kq, out);
        if self.has_active(kq) {
            self.notify(kq, wake);
        }
        n
    }

    /// The upcall path: a workqueue thread started for a thread request asks
    /// for `t`'s events. ENOENT if `t` does not exist.
    pub fn service(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        t: Target,
        out: &mut [Kev],
        wake: &mut dyn FnMut(Wake),
    ) -> Result<usize, i32> {
        if matches!(t, Target::Fd(_)) {
            return Err(EINVAL);
        }
        let kq = self.kq_of(t).ok_or(ENOENT)?;
        let n = self.serve(files, ports, kq, out, wake);
        self.reap(kq);
        Ok(n)
    }

    fn waiter(&self, id: WaitId) -> Option<usize> {
        let i = id.slot as usize;
        let w = self.waiters.get(i)?;
        (w.live && w.gen == id.gen).then_some(i)
    }

    /// Block order of a live wait, for tracing.
    pub fn block_seq(&self, id: WaitId) -> Option<u64> {
        self.waiter(id).map(|i| self.waiters[i].seq)
    }

    /// Continue a blocked call. `out` has the call's event buffer length.
    pub fn resume(
        &mut self,
        files: &dyn Files,
        ports: &mut dyn Ports,
        id: WaitId,
        out: &mut [Kev],
        now: u64,
    ) -> Result<Outcome, i32> {
        let i = self.waiter(id).ok_or(EINVAL)?;
        let w = self.waiters[i];
        if let Some(e) = w.gone {
            self.waiters[i].live = false;
            return Err(e);
        }
        let m = w.nevents.min(out.len());
        let n = self.collect(files, ports, w.kq, &mut out[..m]);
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

    /// Forget a wait whose thread was canceled. Returns whether it was live.
    pub fn cancel(&mut self, id: WaitId) -> bool {
        match self.waiter(id) {
            Some(i) => {
                self.waiters[i].live = false;
                true
            }
            None => false,
        }
    }

    /// Process teardown.
    pub fn reset(&mut self) {
        let (n, d) = (self.numer, self.denom);
        *self = Self::new(n, d);
    }

    pub fn check(&self) -> Result<(), &'static str> {
        for (i, k) in self.knotes.iter().enumerate() {
            let Some(k) = k else { continue };
            let Some(q) = self.kqs.get(k.kq as usize).copied().flatten() else {
                return Err("knote on a dead kqueue");
            };
            if k.queued.is_some() && !k.enabled {
                return Err("disabled knote queued");
            }
            if self.find(k.kq, k.ident, k.filter, k.specific()) != Some(i) {
                return Err("duplicate knote");
            }
            if k.queued.is_some() && !matches!(q.target, Target::Fd(_)) && !q.requested {
                return Err("active knote on a workq/workloop without a thread request");
            }
        }
        for w in self.waiters.iter().filter(|w| w.live) {
            let alive =
                matches!(self.kqs[w.kq as usize], Some(q) if matches!(q.target, Target::Fd(_)));
            if !alive && w.gone.is_none() {
                return Err("waiter on a dead kqueue without an error");
            }
        }
        if self.stats.stale != 0 {
            return Err("stale knote: a close or port hook was missed");
        }
        Ok(())
    }
}
