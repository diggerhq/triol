//! Kernel threads for the X01 guest on F03's scheduler (`kernel/threads`).
//!
//! F03's [`Scheduler`] holds the thread table, run queue, ulock wait/wake,
//! join and the release ledger; this module only saves and loads the
//! registers it names. Threads run at EL1 on the softfloat target, so a
//! switch moves the AAPCS64 callee-saved integer registers (x19..x30) and
//! sp; there are no FP/SIMD or TLS registers to move, and no timer, so a
//! thread runs until it blocks or exits (the scheduler's quantum is never
//! ticked). One vCPU, IRQs masked: nothing else touches the table.

use alloc::boxed::Box;
use core::arch::global_asm;
use core::cell::{Cell, UnsafeCell};

use tirol_threads::sched::{Call, Delivery, Error, ExitStatus, Pick, Resources, Scheduler, Tid};

/// Registers a switch saves: x19..x30 (x29 frame pointer, x30 return
/// address), then sp.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Regs {
    x: [u64; 12],
    sp: u64,
}

const SLOTS: usize = 4;
const QUANTUM: u32 = 1;

// x01_switch(save, load): store the callee-saved registers and sp into
// `save`, load them from `load`, return into the loaded thread.
// x01_thread_start: a new thread's first return lands here with its entry
// in x19 and argument in x20.
global_asm!(
    ".global x01_switch",
    "x01_switch:",
    "stp x19, x20, [x0, #0]",
    "stp x21, x22, [x0, #16]",
    "stp x23, x24, [x0, #32]",
    "stp x25, x26, [x0, #48]",
    "stp x27, x28, [x0, #64]",
    "stp x29, x30, [x0, #80]",
    "mov x9, sp",
    "str x9, [x0, #96]",
    "ldp x19, x20, [x1, #0]",
    "ldp x21, x22, [x1, #16]",
    "ldp x23, x24, [x1, #32]",
    "ldp x25, x26, [x1, #48]",
    "ldp x27, x28, [x1, #64]",
    "ldp x29, x30, [x1, #80]",
    "ldr x9, [x1, #96]",
    "mov sp, x9",
    "ret",
    ".global x01_thread_start",
    "x01_thread_start:",
    "mov x0, x20",
    "blr x19",
    "brk #0",
);

extern "C" {
    fn x01_switch(save: *mut Regs, load: *const Regs);
    fn x01_thread_start();
}

/// How the thread run ended, as seen from the boot context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    ProcessExit,
    Deadlock,
}

struct Kernel {
    sched: Option<Scheduler<Regs, SLOTS>>,
    /// The boot context, resumed when no thread can run.
    boot: Regs,
    /// Where an exiting thread's registers go (never loaded again).
    dead: Regs,
    end: Option<End>,
    spawned: usize,
}

struct Global(UnsafeCell<Kernel>);
// SAFETY: one vCPU, IRQs masked, and threads switch only inside this module.
unsafe impl Sync for Global {}

static K: Global = Global(UnsafeCell::new(Kernel {
    sched: None,
    boot: Regs { x: [0; 12], sp: 0 },
    dead: Regs { x: [0; 12], sp: 0 },
    end: None,
    spawned: 0,
}));

fn k() -> *mut Kernel {
    K.0.get()
}

fn sched() -> &'static mut Scheduler<Regs, SLOTS> {
    // SAFETY: see `Global`; the reference never outlives a switch.
    unsafe {
        (*k())
            .sched
            .get_or_insert_with(|| Scheduler::new(Regs::default(), QUANTUM))
    }
}

/// Creates a runnable thread that calls `entry(arg)` on its own stack.
pub fn spawn(
    entry: extern "C" fn(usize) -> !,
    arg: usize,
    stack_bytes: usize,
) -> Result<Tid, Error> {
    let stack: &'static mut [u8] = Box::leak(alloc::vec![0u8; stack_bytes].into_boxed_slice());
    let base = stack.as_mut_ptr() as u64;
    let top = (base + stack_bytes as u64) & !15;
    let mut r = Regs::default();
    r.x[0] = entry as usize as u64;
    r.x[1] = arg as u64;
    r.x[11] = x01_thread_start as usize as u64;
    r.sp = top;
    let tid = sched().spawn(
        r,
        Resources {
            stack: base,
            tls: 0,
        },
    )?;
    // SAFETY: see `Global`.
    unsafe { (*k()).spawned += 1 };
    Ok(tid)
}

/// Runs the spawned threads until the process exits or deadlocks.
pub fn run() -> End {
    reschedule_from(true);
    // SAFETY: see `Global`.
    unsafe { (*k()).end.take() }.unwrap_or(End::Deadlock)
}

/// Acts on `pick` after a scheduler operation. `boot`: called from the boot
/// context, which is saved and resumed when no thread can run.
fn reschedule_from(boot: bool) {
    let kp = k();
    let s = sched();
    let (save, load): (*mut Regs, *const Regs) = match s.pick() {
        Pick::Same(_) => return,
        Pick::Switch { save, load } => {
            let save = match (boot, save) {
                (true, _) => unsafe { &raw mut (*kp).boot },
                (false, Some(slot)) => s.ctx_mut(slot) as *mut Regs,
                // The current thread exited: its registers are not kept.
                (false, None) => unsafe { &raw mut (*kp).dead },
            };
            (save, s.ctx(load) as *const Regs)
        }
        p @ (Pick::ProcessExit | Pick::Deadlock) => {
            // SAFETY: see `Global`.
            unsafe {
                (*kp).end = Some(if p == Pick::ProcessExit {
                    End::ProcessExit
                } else {
                    End::Deadlock
                });
            }
            if boot {
                return;
            }
            (unsafe { &raw mut (*kp).dead }, unsafe {
                &raw const (*kp).boot
            })
        }
    };
    // SAFETY: both point into the static kernel; `load` holds registers
    // saved by x01_switch or built by `spawn`.
    unsafe { x01_switch(save, load) }
}

/// Blocks the current thread on `addr` while `*addr == expected`
/// (`__ulock_wait`). Returns once woken, or at once if the value changed.
pub fn wait(addr: &Cell<u32>, expected: u32) -> Result<(), Error> {
    let s = sched();
    let slot = s.current_slot().ok_or(Error::NoCurrent)?;
    // With IRQs masked on one vCPU, the compare and the block are one step.
    match s.ulock_wait(addr.as_ptr() as u64, addr.get() == expected) {
        Ok(Call::Blocked) => {
            reschedule_from(false);
            match sched().take_delivery(slot) {
                Some(Ok(Delivery::Woken)) | None => Ok(()),
                Some(Ok(d)) => panic!("unexpected delivery {d:?}"),
                Some(Err(e)) => Err(e),
            }
        }
        Ok(Call::Done(_)) | Err(Error::Again) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Wakes every thread waiting on `addr` (`__ulock_wake` with ALL).
pub fn wake(addr: &Cell<u32>) -> usize {
    sched().ulock_wake(addr.as_ptr() as u64, true)
}

/// Waits for `tid` to exit and returns its status.
pub fn join(tid: Tid) -> Result<ExitStatus, Error> {
    let s = sched();
    let slot = s.current_slot().ok_or(Error::NoCurrent)?;
    match s.join(tid)? {
        Call::Done(Delivery::Joined(st)) => Ok(st),
        Call::Done(d) => panic!("unexpected delivery {d:?}"),
        Call::Blocked => {
            reschedule_from(false);
            match sched().take_delivery(slot) {
                Some(Ok(Delivery::Joined(st))) => Ok(st),
                Some(Err(e)) => Err(e),
                d => panic!("unexpected delivery {d:?}"),
            }
        }
    }
}

/// Ends the current thread.
pub fn exit(value: u64) -> ! {
    let _ = sched().exit(ExitStatus::Value(value));
    reschedule_from(false);
    unreachable!("exited thread resumed")
}

/// Ledger after [`run`]: (threads spawned, switches, slots reaped by
/// teardown, resource records released, records still held). Drains the
/// release queue.
pub fn finish() -> (usize, u64, usize, usize, usize) {
    let s = sched();
    let reaped = s.teardown();
    let mut released = 0;
    while s.take_released().is_some() {
        released += 1;
    }
    // SAFETY: see `Global`.
    let spawned = unsafe { (*k()).spawned };
    (spawned, s.switches, reaped, released, s.held_resources())
}
