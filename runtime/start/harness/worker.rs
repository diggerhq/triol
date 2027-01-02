//! Opt-in C05 scheduler for bounded per-task threads.
//! EL0 is stopped and interrupts masked for the entire handoff.
#[cfg(feature = "child-worker")]
use super::ticks;
use super::{Files, Guest};
#[cfg(feature = "worker")]
use crate::runloop::ticks;
use crate::Ports;
use tirol_machvm::abi::KERN_INVALID_ARGUMENT;
use tirol_pthread::abi::errno::{EINVAL, ENOSYS, ETIMEDOUT};
use tirol_pthread::abi::sys::{BSDTHREAD_CREATE, BSDTHREAD_TERMINATE, WORKQ_KERNRETURN};
use tirol_pthread::env::{Ports as ThreadPorts, Threads, Tid, Vm};
use tirol_pthread::process::{Env, Outcome};
use tirol_pthread::threads::{F03Threads, Next};
use tirol_traps::TrapFrame;

// The standalone profile retains its original two-thread limit. A child
// can keep its workqueue worker parked while running a detached pthread.
const SLOTS: usize = if cfg!(feature = "child-dispatch") {
    4 // Main, detached pthread, event manager and one callback.
} else if cfg!(feature = "child-worker") {
    3
} else {
    2
};

// Extra workers may occupy slot 3 or reuse a retired main slot. Allocate
// their public IDs independently of slot and generation in this profile.
#[cfg(feature = "child-dispatch")]
static NEXT_SECONDARY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1 << 63);

fn slot(tid: Tid) -> usize {
    tid as u8 as usize // F03 packs the slot below the generation.
}

const WAIT_UNTIL: u64 = (-90i64) as u64;

const MUTEXWAIT: u64 = 301;
const MUTEXDROP: u64 = 302;
const CVBROAD: u64 = 303;
const CVWAIT: u64 = 305;
const PSHARED: u64 = 0x10;
const NOTIFY: u32 = 0x1000;
const FIRSTFIT: u32 = 0x80;
const POLICY_MASK: u32 = 0x1c0;
const MUTEX_OPTIONS: u32 = PSHARED as u32 | NOTIFY | POLICY_MASK;
const INC: u32 = 0x100;
const COUNT: u32 = 0xffff_ff00;

pub(super) fn frequency() -> u64 {
    let hz: u64;
    // SAFETY: EL1 reads the boot counter frequency, in ticks per second.
    unsafe { core::arch::asm!("mrs {}, cntfrq_el0", out(reg) hz, options(nostack, nomem)) };
    hz
}

fn result(frame: &mut TrapFrame, value: Result<u64, u64>) {
    match value {
        Ok(v) => {
            frame.x[0] = v;
            frame.spsr_el1 &= !tirol_traps::frame::SPSR_C;
        }
        Err(e) => {
            frame.x[0] = e;
            frame.spsr_el1 |= tirol_traps::frame::SPSR_C;
        }
    }
}

impl Pair {
    #[cfg(all(feature = "child-worker", feature = "child-kqueue"))]
    pub(crate) fn defer_event(&mut self, call: crate::child_queue::Blocked) -> bool {
        if self.retry.is_some() || self.event.is_some() {
            return false;
        }
        let tid = self.threads.current();
        self.event = Some((tid, call));
        self.retry = Some(tid);
        true
    }

    #[cfg(all(feature = "child-worker", feature = "child-kqueue"))]
    pub(crate) fn take_event(&mut self) -> Option<crate::child_queue::Blocked> {
        let (tid, p) = self.event?;
        if tid != self.threads.current() {
            return None;
        }
        self.event = None;
        Some(p)
    }

    #[cfg(feature = "worker")]
    pub(super) fn defer_queue(&mut self, pending: tirol_kevent_ext::calls::Pending) -> bool {
        let tid = self.threads.current();
        if tid == self.main || self.mutex.is_some() || self.queue.is_some() {
            return false;
        }
        self.queue = Some((tid, pending));
        true
    }

    // First-fit libpthread retries its user-space acquire after the wake.
    // The ticket consumed by the unlock must be the one held by our peer.
    fn drop_mutex(&mut self, address: u64, l: u32, u: u32, flags: u32) -> Result<u64, u64> {
        let Some((tid, key, ticket)) = self.mutex else {
            return Err(ENOSYS);
        };
        if flags & MUTEX_OPTIONS != (FIRSTFIT | NOTIFY)
            || key != address
            || l & COUNT != ticket
            || u != ticket
        {
            return Err(ENOSYS);
        }
        self.mutex = None;
        result(self.threads.frame_mut(tid), Ok(u64::from(ticket | 3)));
        assert!(self.threads.unpark(tid));
        Ok(0)
    }

    fn mutex_call(&mut self, frame: &TrapFrame) -> Result<u64, u64> {
        let x = &frame.x;
        let (address, l, u, flags) = (x[0], x[1] as u32, x[2] as u32, x[4] as u32);
        if x[16] == MUTEXDROP {
            return self.drop_mutex(address, l, u, flags);
        }
        if flags & MUTEX_OPTIONS != FIRSTFIT || self.mutex.is_some() || self.threads.live() != 2 {
            return Err(ENOSYS);
        }
        let ticket = l & COUNT;
        if address == 0
            || address >= 1 << 47
            || address & 3 != 0
            || l & 2 == 0
            || ticket.wrapping_sub(u) != INC
        {
            return Err(EINVAL);
        }
        self.mutex = Some((self.threads.current(), address, ticket));
        self.threads.park_current();
        // If the owner exits without dropping, interrupt rather than
        // granting the lock or leaving a thread parked with no peer.
        Err(tirol_pthread::abi::errno::EINTR)
    }

    // Only a private condition with one outstanding ticket. A contended
    // mutex drop and parking the waiter share one scheduler transition.
    fn condition(&mut self, frame: &TrapFrame) -> Result<u64, u64> {
        let x = &frame.x;
        let address = x[0];
        let ticket = x[1] as u32 & COUNT;
        let completed = (x[1] >> 32) as u32 & COUNT;
        let slot = slot(self.threads.current());
        if x[16] == CVBROAD {
            let Some(peer) = self
                .conditions
                .iter()
                .position(|c| *c == Some((address, ticket)))
            else {
                return Err(ENOSYS);
            };
            if x[3] != 0 || x[4] != 0 || ticket.wrapping_sub(completed) != INC || x[2] as u32 != INC
            {
                return Err(ENOSYS);
            }
            let (tid, deadline) = self.waits[peer].unwrap();
            if ticks() >= deadline {
                return Err(ENOSYS);
            }
            self.waits[peer] = None;
            self.conditions[peer] = None;
            result(self.threads.frame_mut(tid), Ok(0));
            assert!(self.threads.unpark(tid));
            // The broadcaster advances S once and marks the queue cleared.
            return Ok(INC as u64 | 1);
        }
        if x[5] & PSHARED != 0 || (x[3] == 0 && (x[4] != 0 || x[5] & u64::from(NOTIFY) != 0)) {
            return Err(ENOSYS);
        }
        if address == 0
            || address >= 1 << 47
            || address & 3 != 0
            || ticket.wrapping_sub(completed) != INC
        {
            return Err(EINVAL);
        }
        let ns = x[7] & 0x3fff_ffff;
        if ns >= 1_000_000_000 || (x[6] as i64) < 0 {
            return Err(EINVAL);
        }
        if x[6] != 0 || ns == 0 || self.conditions.iter().flatten().any(|c| c.0 == address) {
            return Err(ENOSYS);
        }
        if x[3] != 0 {
            self.drop_mutex(x[3], x[4] as u32, (x[4] >> 32) as u32, x[5] as u32)?;
        }
        let delta = (ns * frequency()).div_ceil(1_000_000_000);
        self.waits[slot] = Some((self.threads.current(), ticks().saturating_add(delta)));
        self.conditions[slot] = Some((address, ticket));
        self.threads.park_current();
        // Preload ETIMEDOUT | ECVCLEARED. A matching broadcast replaces
        // this result before unparking, so only one participant updates S.
        Err(ETIMEDOUT | 0x100)
    }
}

#[cfg(feature = "child-worker")]
#[no_mangle]
pub extern "C" fn c05_retry_peer(files: &mut Files, deadline: u64) -> u32 {
    let local = &mut files.workers;
    let Some(pair) = &local.pair else { return 0 };
    // After another process ran, either receive might now have a message.
    // Probe both once, then let the earlier deadline govern process parking.
    let current = slot(pair.threads.current());
    local.recheck_peer &= !(1 << current);
    u32::from(pair.saved.iter().enumerate().any(|(i, saved)| {
        saved.tid.is_some_and(|tid| {
            i != current
                && pair.threads.state(tid) == tirol_pthread::threads::St::Runnable
                && (local.recheck_peer & (1 << i) != 0 || saved.deadline < deadline)
        })
    }))
}

// Only defer operations whose original SVC arguments can be retried.
// A provider with consumed changes must retain its pending state itself.
#[cfg(feature = "child-worker")]
#[no_mangle]
pub extern "C" fn c05_defer_retry(files: &mut Files) -> u32 {
    let Some(pair) = &mut files.workers.pair else {
        return 0;
    };
    let tid = pair.threads.current();
    if pair.detached != Some(tid) || pair.retry.is_some() {
        return 0;
    }
    pair.retry = Some(tid);
    1
}

#[derive(Clone, Copy)]
struct Saved {
    #[cfg(feature = "child-dispatch")]
    public_tid: u64,
    tid: Option<Tid>,
    receive: u32,
    fp: [u64; 66],
    tls: u64,
    #[cfg(feature = "child-worker")]
    deadline: u64,
}
impl Saved {
    const EMPTY: Self = Self {
        #[cfg(feature = "child-dispatch")]
        public_tid: 0,
        tid: None,
        receive: 0,
        fp: [0; 66],
        tls: 0,
        #[cfg(feature = "child-worker")]
        deadline: 0,
    };
}

#[cfg(feature = "child-worker")]
#[path = "child_signals.rs"]
mod signals;

pub struct Pair {
    #[cfg(feature = "child-worker")]
    pub(crate) signals: signals::Signals,
    #[cfg(feature = "child-worker")]
    retry: Option<Tid>,
    #[cfg(all(feature = "child-worker", feature = "child-kqueue"))]
    pub(crate) event: Option<(Tid, crate::child_queue::Blocked)>,
    queue: Option<(Tid, tirol_kevent_ext::calls::Pending)>,
    mutex: Option<(Tid, u64, u32)>,
    conditions: [Option<(u64, u32)>; SLOTS],
    waits: [Option<(Tid, u64)>; SLOTS],
    threads: F03Threads<SLOTS>,
    main: Tid,
    detached: Option<Tid>,
    saved: [Saved; SLOTS],
}

struct Rights<'a> {
    ports: &'a mut Ports,
    created: Option<(Tid, u32)>,
}

impl ThreadPorts for Rights<'_> {
    fn thread_port(&mut self, tid: Tid) -> Option<u32> {
        let (owner, _, task) = self.ports.thread?;
        if self.created.is_some() {
            return None;
        }
        let ipc = &mut self.ports.ipc;
        let receive = ipc.alloc_receive(owner)?;
        let Some(send) = ipc.insert_send(owner, receive, task) else {
            ipc.destroy_name(owner, receive);
            return None;
        };
        self.created = Some((tid, receive));
        Some(send)
    }
    fn deallocate(&mut self, name: u32) -> bool {
        let (_, _, task) = self.ports.thread.unwrap();
        self.ports.ipc.deallocate(task, name) == 0
    }
    fn port_thread(&self, _: u32) -> Option<Tid> {
        // No targeted wakes are routed through this adapter.
        None
    }
}

fn invalid_stack(sp: u64, pthread: u64) -> bool {
    extern "C" {
        fn c05_stack_valid(sp: u64) -> i32;
    }
    // Leave room for all registered TSD offsets without address wrap.
    // SAFETY: the C helper checks EL0 permission without retaining references.
    pthread >= (1 << 47) || unsafe { c05_stack_valid(sp) == 0 }
}

#[cfg(feature = "child-worker")]
fn main_stack(addr: u64, size: u64, sp: u64, commit: bool) -> bool {
    extern "C" {
        fn c05_child_main_stack(addr: u64, size: u64, sp: u64, commit: i32) -> i32;
    }
    // SAFETY: the C mapper checks the active bank and every page before
    // changing any leaf. EL0 cannot run between validation and K01 unmap.
    unsafe { c05_child_main_stack(addr, size, sp, commit.into()) != 0 }
}

struct Arena {
    #[cfg(feature = "child-worker")]
    main_sp: Option<u64>,
    workq: bool,
}
impl Vm for Arena {
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64> {
        if !self.workq {
            return None;
        }
        extern "C" {
            fn c05_workq_stack(len: u64, guard: u64) -> u64;
        }
        // SAFETY: C owns the arena and returns a guest VA or zero.
        let base = unsafe { c05_workq_stack(len, guard) };
        (base != 0).then_some(base)
    }
    fn unmap(&mut self, addr: u64, len: u64) -> bool {
        #[cfg(feature = "child-worker")]
        if let Some(sp) = self.main_sp {
            return main_stack(addr, len, sp, true);
        }
        extern "C" {
            fn c05_release_stack(addr: u64, len: u64) -> i32;
        }
        // SAFETY: the C arena checks the range and owns the mappings.
        unsafe { c05_release_stack(addr, len) == 0 }
    }
    fn page_size(&self) -> u64 {
        16384
    }
}

// EL0 is stopped. No peer can appear between this check and a bounded
// synchronous wait in the same trap.
#[no_mangle]
pub extern "C" fn c05_has_peer(files: &Files) -> u32 {
    #[cfg(feature = "worker")]
    let local = &files.unix;
    #[cfg(feature = "child-worker")]
    let local = &files.workers;
    u32::from(
        local
            .pair
            .as_ref()
            .is_some_and(|p| p.threads.live() > 1 + local.pthread.wq.idle()),
    )
}

// C05 vectors store PC, status, SP in that order after the GPRs.
// A07 uses SP, PC, status instead. Never cast between the two layouts.
#[no_mangle]
pub extern "C" fn c05_reschedule(
    files: &mut Files,
    ports: &mut Ports,
    raw: &mut [u64; 34],
    fp: &mut [u64; 66],
    tls: &mut [u64; 2],
    routed: u32,
) -> u32 {
    #[cfg(feature = "worker")]
    let local = &mut files.unix;
    #[cfg(feature = "child-worker")]
    let local = &mut files.workers;
    let nr = raw[16];
    // The C vector selects operations before serve() overwrites x0.
    let dispatch = routed != 0;
    let request = dispatch && nr == WORKQ_KERNRETURN && raw[0] == 0x20;
    if !dispatch && local.pair.is_none() {
        return 0;
    }
    let mut frame = TrapFrame::new_user(raw[31], raw[33]);
    frame.spsr_el1 = raw[32];
    frame.x.copy_from_slice(&raw[..31]);
    let (owner, receive, task) = ports.thread.unwrap();
    let pair = local.pair.get_or_insert_with(|| {
        let mut threads = F03Threads::new();
        let main = threads.adopt_main(frame);
        let mut saved = [Saved::EMPTY; SLOTS];
        saved[slot(main)].tid = Some(main);
        saved[slot(main)].receive = receive;
        Pair {
            #[cfg(feature = "child-worker")]
            retry: None,
            #[cfg(all(feature = "child-worker", feature = "child-kqueue"))]
            event: None,
            #[cfg(feature = "child-worker")]
            signals: signals::Signals::new(main),
            queue: None,
            mutex: None,
            waits: [None; SLOTS],
            conditions: [None; SLOTS],
            threads,
            main,
            detached: None,
            saved,
        }
    });
    let psynch = matches!(nr, MUTEXWAIT | MUTEXDROP | CVBROAD | CVWAIT);
    if matches!(nr, MUTEXWAIT | MUTEXDROP) {
        let outcome = if local.pthread.wq.idle() != 0 || pair.queue.is_some() {
            Err(ENOSYS)
        } else {
            pair.mutex_call(&frame)
        };
        result(&mut frame, outcome);
    } else if psynch {
        let outcome = pair.condition(&frame);
        result(&mut frame, outcome);
    }
    let threads = &mut pair.threads;
    let current = threads.current();
    threads.set_tpidrro(current, tls[0]);
    let mut exited = false;
    let mut parked = false;
    #[cfg(feature = "child-worker")]
    let signal_call = dispatch && matches!(nr, 329 | 410);
    #[cfg(feature = "worker")]
    let signal_call = false;
    if signal_call {
        #[cfg(feature = "child-worker")]
        if nr == 329 {
            result(&mut frame, pair.signals.mask(current, raw));
        } else if pair.detached == Some(current) {
            pair.signals.suspend(current, raw[0] as u32);
            threads.park_current();
        } else {
            result(&mut frame, Err(ENOSYS));
        }
    } else if nr == WAIT_UNTIL {
        let deadline = frame.x[0];
        let now = ticks();
        let hz = frequency();
        frame.x[0] = 0;
        if deadline.saturating_sub(now) > hz {
            frame.x[0] = KERN_INVALID_ARGUMENT as u64;
        } else if deadline > now {
            pair.waits[slot(current)] = Some((current, deadline));
            threads.park_current();
        }
    } else if dispatch && !psynch {
        #[cfg(feature = "child-worker")]
        let retiring_main = nr == BSDTHREAD_TERMINATE
            && current == pair.main
            && pair.detached.is_some()
            && main_stack(raw[0], raw[1], raw[33], false);
        #[cfg(feature = "worker")]
        let retiring_main = false;
        if nr == BSDTHREAD_CREATE && invalid_stack(raw[2], raw[3]) {
            frame.x[0] = 14;
            frame.spsr_el1 |= 1 << 29;
        } else if nr == BSDTHREAD_CREATE && pair.detached.is_some() {
            result(&mut frame, Err(tirol_pthread::abi::errno::ENOMEM));
        } else if retiring_main && !ports.ipc.sends_to(task, raw[2] as u32, owner, receive) {
            result(&mut frame, Err(EINVAL));
        } else if nr == BSDTHREAD_TERMINATE && !retiring_main && pair.detached != Some(current) {
            frame.x[0] = 78;
            frame.spsr_el1 |= 1 << 29;
        } else if request
            && (raw[2] != 1
                || raw[1] != 0
                || local.pthread.registration().is_none_or(|r| r.wqthread == 0))
        {
            result(&mut frame, Err(EINVAL));
        } else if request
            && !cfg!(feature = "child-dispatch")
            && threads.live() == 2
            && local.pthread.wq.idle() == 0
        {
            result(&mut frame, Err(tirol_pthread::abi::errno::ENOMEM));
        } else {
            let mut rights = Rights {
                ports,
                created: None,
            };
            let mut env = Env {
                threads,
                ports: &mut rights,
                mem: &mut Guest,
                vm: &mut Arena {
                    workq: request,
                    #[cfg(feature = "child-worker")]
                    main_sp: retiring_main.then_some(raw[33]),
                },
            };
            match local.pthread.dispatch(&mut env, &mut frame) {
                Outcome::ThreadExit => exited = true,
                Outcome::Resume | Outcome::Unsupported(_) => (),
                Outcome::Blocked => parked = true,
                _ => unreachable!("unexpected worker operation"),
            }
            // K01 queues an unfulfilled request. C05 has no asynchronous
            // allocator. Report failure if no worker could take this request.
            if request && local.pthread.wq.pending != 0 {
                local.pthread.wq.pending = 0;
                result(&mut frame, Err(tirol_pthread::abi::errno::ENOMEM));
            }
            if let Some((tid, receive)) = rights.created {
                // K01 discards a fresh pthread if writing its TSD failed.
                // Release only its right, even when another worker is live.
                if frame.spsr_el1 & tirol_traps::frame::SPSR_C != 0 {
                    rights.ports.ipc.destroy_name(owner, receive);
                } else {
                    #[cfg(feature = "child-worker")]
                    pair.signals.create(tid, current);
                    pair.saved[slot(tid)] = Saved {
                        #[cfg(feature = "child-dispatch")]
                        public_tid: NEXT_SECONDARY
                            .fetch_add(1, core::sync::atomic::Ordering::Relaxed),
                        tid: Some(tid),
                        receive,
                        ..Saved::EMPTY
                    };
                    if nr == BSDTHREAD_CREATE {
                        pair.detached = Some(tid);
                    }
                }
            }
        }
    }
    #[cfg(feature = "child-worker")]
    if dispatch && nr == tirol_pthread::abi::sys::THREAD_SELFID {
        extern "C" {
            fn c05_task_audit(out: *mut u32);
        }
        let mut audit = [0u32; 8];
        // SAFETY: EL1 copies the current process identity into eight words.
        unsafe {
            c05_task_audit(audit.as_mut_ptr());
        }
        let pid = u64::from(audit[5]);
        frame.x[0] = if current == pair.main {
            (1 << 32) | pid
        } else {
            #[cfg(feature = "child-dispatch")]
            {
                pair.saved[slot(current)].public_tid
            }
            #[cfg(not(feature = "child-dispatch"))]
            {
                // Original two secondary slots reserve high word 1 for main.
                let namespace = if slot(current) == 1 {
                    pid | (1 << 31)
                } else if pid == 1 {
                    0
                } else {
                    pid
                };
                (namespace << 32) | (current >> 8)
            }
        };
    }
    #[cfg(feature = "child-worker")]
    if let Some(waiter) = pair.retry {
        if waiter == current {
            threads.park_current();
        } else if !exited && !parked {
            // A local peer made a syscall. Recheck the original operation,
            // without treating the scheduling point itself as success.
            pair.retry = None;
            threads.frame_mut(waiter).elr_el1 -= 4;
            assert!(threads.unpark(waiter));
        }
    }
    if exited || parked {
        if let Some((tid, _, _)) = pair.mutex.take() {
            assert!(threads.unpark(tid));
        }
    } else {
        #[cfg(feature = "worker")]
        if pair.queue.is_some_and(|(tid, _)| tid == current) {
            threads.park_current();
        }
        *threads.frame_mut(current) = frame;
    }
    // A parked workqueue has no remaining requester once all ordinary
    // pthreads are gone. A running worker must first finish its upcall.
    if (exited || parked) && threads.live() == local.pthread.wq.idle() {
        return 1;
    }
    #[cfg(feature = "child-worker")]
    let mut handoff = 0;
    #[cfg(feature = "worker")]
    let handoff = 0;
    let next = loop {
        // Resume K04's original waiter, never apply the changelist twice.
        #[cfg(feature = "worker")]
        if let Some((tid, pending)) = pair.queue {
            if let Some(value) = super::queue::resume(&mut local.queues, pending) {
                pair.queue = None;
                result(threads.frame_mut(tid), value);
                assert!(threads.unpark(tid));
            }
        }
        let now = ticks();
        for (slot, wait) in pair.waits.iter_mut().enumerate() {
            if let Some((tid, deadline)) = *wait {
                if deadline <= now {
                    assert!(threads.unpark(tid));
                    *wait = None;
                    pair.conditions[slot] = None;
                }
            }
        }
        // Queue newly runnable peers before yielding the current thread.
        if !exited && !parked {
            threads.preempt();
        }
        match threads.schedule() {
            Next::Run(next) => break next,
            Next::Empty => unreachable!("last thread handled before scheduling"),
            Next::AllBlocked => {
                // No runnable peer. Spin only until the earliest bounded wait.
                let Some(first) = pair.waits.iter().flatten().map(|w| w.1).min() else {
                    #[cfg(feature = "child-worker")]
                    if let Some(tid) = pair.retry.take() {
                        // Load the live waiter's frame, even if main just
                        // exited. C can exchange tasks only after we return.
                        assert!(threads.unpark(tid));
                        handoff = 2;
                        continue;
                    }
                    #[cfg(feature = "worker")]
                    if let Some((tid, pending)) = pair.queue.take() {
                        local.queues.cancel(pending.id);
                        result(
                            threads.frame_mut(tid),
                            Err(tirol_pthread::abi::errno::EAGAIN),
                        );
                        assert!(threads.unpark(tid));
                        continue;
                    }
                    // No owner can drop the outstanding private mutex.
                    if let Some((tid, _, _)) = pair.mutex.take() {
                        assert!(threads.unpark(tid));
                        continue;
                    }
                    #[cfg(feature = "child-worker")]
                    if let Some(tid) = pair.signals.waiter {
                        // Transfer the stopped frame to C without making the
                        // waiter runnable or replaying the mask installation.
                        handoff = 3;
                        break tid;
                    }
                    unreachable!("every non-idle parked thread has a wait record");
                };
                // If main is asleep and the worker is polling, check its
                // timers as well, bounded by main's sleep deadline.
                #[cfg(feature = "worker")]
                if pair.queue.is_some() {
                    core::hint::spin_loop();
                    continue;
                }
                while ticks() < first {
                    core::hint::spin_loop();
                }
            }
        }
    };
    if current != next {
        let from = slot(current);
        let to = slot(next);
        #[cfg(feature = "child-worker")]
        {
            extern "C" {
                fn c05_swap_receive(next: u64) -> u64;
            }
            // SAFETY: EL0 is stopped throughout this frame switch.
            pair.saved[from].deadline = unsafe { c05_swap_receive(pair.saved[to].deadline) };
        }
        if exited {
            #[cfg(feature = "child-worker")]
            pair.signals.exit(current);
            ports.ipc.destroy_name(owner, pair.saved[from].receive);
            pair.saved[from] = Saved::EMPTY;
            if pair.detached == Some(current) {
                pair.detached = None;
            }
        } else {
            pair.saved[from].fp = *fp;
            pair.saved[from].tls = tls[1];
        }
        *fp = pair.saved[to].fp;
        tls[1] = pair.saved[to].tls;
        ports.thread.as_mut().unwrap().1 = pair.saved[to].receive;
    }
    tls[0] = threads.tpidrro(next);
    let saved = threads.frame_mut(next);
    raw[..31].copy_from_slice(&saved.x);
    raw[31] = saved.elr_el1;
    raw[32] = saved.spsr_el1;
    raw[33] = saved.sp_el0;
    handoff
}
