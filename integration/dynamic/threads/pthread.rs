//! Cooperative C06-1 guest adapter. Checked user copies follow #370.
//! K01 owns the wait queues and writes wake results into saved A07 frames.
use super::{AddressSpace, Mach, Phys, RefCell, TrapFrame, PAGE, SLOTS};
use tirol_pthread::{
    env::{Fault, Ports, Threads, UserMem, Vm},
    process::{Env, Outcome, Process},
    stubs::ports::StubPorts,
    threads::F03Threads,
};
use tirol_traps::frame::SPSR_C;

struct Copies<'a>(&'a AddressSpace<SLOTS>, &'a RefCell<Mach>);

impl Copies<'_> {
    fn read<const N: usize>(&self, va: u64) -> Result<[u8; N], Fault> {
        let mut bytes = [0; N];
        self.0
            .copy_in(&Phys(self.1), va, &mut bytes)
            .map_err(|_| Fault)?;
        Ok(bytes)
    }

    fn write(&self, va: u64, bytes: &[u8]) -> Result<(), Fault> {
        self.0
            .copy_out(&mut Phys(self.1), va, bytes)
            .map_err(|_| Fault)
    }
}

impl UserMem for Copies<'_> {
    fn read_u32(&self, va: u64) -> Result<u32, Fault> {
        self.read(va).map(u32::from_le_bytes)
    }
    fn read_u64(&self, va: u64) -> Result<u64, Fault> {
        self.read(va).map(u64::from_le_bytes)
    }
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), Fault> {
        self.write(va, &v.to_le_bytes())
    }
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), Fault> {
        self.write(va, &v.to_le_bytes())
    }
}

use super::{fp, traps, Backend, Callbacks, FpState};
use core::arch::asm;
use tirol_memory::Perm;
use tirol_pthread::{
    abi::{errno, pth, sys},
    threads::Next,
};

const WORKERS: usize = 2;
const N: usize = WORKERS + 1;
const BASE: u64 = 0xD_0000_0000;
const SIZE: u64 = pth::PTH_DEFAULT_STACKSIZE + 2 * PAGE;
const WQ: u64 = BASE + WORKERS as u64 * SIZE;
const WQ_SIZE: u64 = SIZE + PAGE;

// B07 exposes the space read-only after launch. Reserve the bounded stack
// pool before handing it over, keeping one unmapped page below each stack.
pub(super) fn prepare(space: &mut AddressSpace<SLOTS>, be: &mut impl Backend) {
    for (base, len) in [(BASE, SIZE), (BASE + SIZE, SIZE), (WQ, WQ_SIZE)] {
        space.map_guard(base, PAGE).unwrap();
        be.map_zeroed(space, base + PAGE, len - PAGE, Perm::RW, Perm::RW)
            .unwrap();
    }
}

#[derive(Default)]
struct Pool {
    // Per mapping: stack (including guard) and pthread_t have separate lifetimes.
    live: [(bool, bool); WORKERS],
    workq: bool,
    failed: bool,
}

impl Pool {
    fn acquire(&mut self, mem: &Copies) -> Option<u64> {
        let i = self.live.iter().position(|p| *p == (false, false))?;
        let base = BASE + i as u64 * SIZE;
        clear(mem, base, SIZE)?;
        self.live[i] = (true, true);
        Some(base)
    }
}

fn clear(mem: &Copies, base: u64, len: u64) -> Option<()> {
    for offset in (PAGE..len).step_by(1024) {
        mem.write(base + offset, &[0; 1024]).ok()?;
    }
    Some(())
}

struct Stacks<'a>(&'a mut Pool, Copies<'a>);
impl Vm for Stacks<'_> {
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64> {
        if len != WQ_SIZE
            || !(PAGE..2 * PAGE).contains(&guard)
            || self.0.workq
            || clear(&self.1, WQ, len).is_none()
        {
            self.0.failed = true;
            return None;
        }
        self.0.workq = true;
        Some(WQ)
    }
    fn unmap(&mut self, va: u64, len: u64) -> bool {
        if va == WQ && len == WQ_SIZE {
            return core::mem::take(&mut self.0.workq);
        }
        for (i, (stack, region)) in self.0.live.iter_mut().enumerate() {
            let base = BASE + i as u64 * SIZE;
            if va == base && len == SIZE && *stack && *region {
                *stack = false;
                *region = false;
                return true;
            }
            if va == base && len == SIZE - PAGE {
                return core::mem::take(stack);
            }
            if va == base + SIZE - PAGE && len == PAGE {
                return core::mem::take(region);
            }
        }
        false
    }
    fn page_size(&self) -> u64 {
        PAGE
    }
}

#[derive(Clone, Copy)]
struct Extra {
    fp: FpState,
    tls: u64,
}
const INITIAL: Extra = Extra {
    fp: FpState::INITIAL,
    tls: 0,
};

pub(super) struct State {
    process: Process,
    threads: F03Threads<N>,
    ports: StubPorts<N>,
    pool: Pool,
    extra: [Extra; N],
    switched: Option<(Option<usize>, usize)>,
}

// F03 v0 encodes the slot in the low byte. Reinitialize on detached exit.
fn slot(tid: u64) -> usize {
    tid as u8 as usize
}

// Use B08's exclusive saved register file, never alias the outer FP static.
fn svc(frame: &mut TrapFrame, imm: u16) -> super::Outcome {
    let mut file = FpState::INITIAL;
    // SAFETY: single vCPU in an EL1 callback, FPEN enabled by start_task.
    unsafe {
        fp::preserve(&mut file, |file| {
            let result = super::serve_svc(frame, imm);
            let state = &mut super::running().pthread;
            if let Some((old, new)) = state.switched.take() {
                if let Some(live) = old {
                    state.extra[live].fp = *file;
                }
                *file = state.extra[new].fp;
            }
            result
        })
    }
}

impl State {
    pub fn new(frame: TrapFrame) -> Self {
        let mut threads = F03Threads::new();
        threads.adopt_main(frame);
        if !cfg!(feature = "neg-no-fp") {
            traps::set_supervisor(&Callbacks {
                user_svc: svc,
                user_fault: super::user_fault,
                kernel_panic: super::kernel_panic,
            });
        }
        Self {
            process: Process::new(1),
            threads,
            ports: StubPorts::default(),
            pool: Pool::default(),
            extra: [INITIAL; N],
            switched: None,
        }
    }

    pub fn dispatch(
        &mut self,
        frame: &mut TrapFrame,
        space: &AddressSpace<SLOTS>,
        machine: &RefCell<Mach>,
    ) -> Outcome {
        let me = self.threads.current();
        let mut mem = Copies(space, machine);
        let mut vm = Stacks(&mut self.pool, Copies(space, machine));
        let result = match frame.x[16] {
            sys::BSDTHREAD_CREATE
                if frame.x[2] == 0
                    || frame.x[2] % 16 != 0
                    || !matches!(
                        space.probe(frame.x[2] - 16, super::Access::Write),
                        super::Probe::Mapped { .. }
                    ) =>
            {
                Err(errno::ENOMEM)
            }
            nr if nr == (-27_i64) as u64 => Ok(self.ports.thread_port(me).unwrap_or(0) as u64),
            197 if frame.x[..6] == [0, SIZE, 3, 0x1002, u64::MAX, 0]
                && self.process.registration().is_some() =>
            {
                vm.0.acquire(&mem).ok_or(errno::ENOMEM)
            }
            73 if frame.x[0] < WQ && vm.unmap(frame.x[0], frame.x[1]) => Ok(0),
            _ => {
                let result = self.process.dispatch(
                    &mut Env {
                        threads: &mut self.threads,
                        ports: &mut self.ports,
                        mem: &mut mem,
                        vm: &mut vm,
                    },
                    frame,
                );
                if core::mem::take(&mut vm.0.failed) {
                    frame.x[0] = errno::ENOSYS;
                    frame.spsr_el1 |= SPSR_C;
                    return Outcome::Unsupported("workq_stack");
                }
                return match result {
                    Outcome::Blocked | Outcome::ThreadExit => self.switch(frame, me, result),
                    _ => result,
                };
            }
        };
        match result {
            Ok(value) => {
                frame.x[0] = value;
                frame.spsr_el1 &= !SPSR_C;
            }
            Err(code) => {
                frame.x[0] = code;
                frame.spsr_el1 |= SPSR_C;
            }
        }
        Outcome::Resume
    }

    fn switch(&mut self, frame: &mut TrapFrame, me: u64, stop: Outcome) -> Outcome {
        let old = slot(me);
        if stop == Outcome::Blocked {
            *self.threads.frame_mut(me) = *frame;
            let ro: u64;
            // SAFETY: the outgoing EL0 registers belong to this vCPU.
            unsafe {
                asm!(
                    "mrs {}, tpidrro_el0", "mrs {}, tpidr_el0",
                    out(reg) ro, out(reg) self.extra[old].tls,
                    options(nostack, nomem)
                );
            }
            self.threads.set_tpidrro(me, ro);
        } else {
            self.ports.thread_ended(me);
            self.extra[old] = INITIAL;
        }
        match self.threads.schedule() {
            Next::Empty => Outcome::ThreadExit,
            Next::AllBlocked => Outcome::Blocked,
            Next::Run(tid) => {
                let new = slot(tid);
                *frame = *self.threads.frame_mut(tid);
                self.switched = Some(((stop == Outcome::Blocked).then_some(old), new));
                // SAFETY: interrupts masked through the return to this EL0 context.
                unsafe {
                    asm!(
                        "msr tpidrro_el0, {}", "msr tpidr_el0, {}", "isb",
                        in(reg) self.threads.tpidrro(tid), in(reg) self.extra[new].tls,
                        options(nostack, nomem)
                    );
                }
                Outcome::Resume
            }
        }
    }
}
