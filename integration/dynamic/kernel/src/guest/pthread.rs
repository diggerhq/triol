//! One K01 process per C06 launch. There is one runnable EL0 context.
//! No second thread slot or dynamically allocated workqueue stack yet.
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

struct FixedSpace {
    stack_requested: bool,
}
impl Vm for FixedSpace {
    fn map_stack(&mut self, _: u64, _: u64) -> Option<u64> {
        self.stack_requested = true;
        None
    }
    fn unmap(&mut self, _: u64, _: u64) -> bool {
        false
    }
    fn page_size(&self) -> u64 {
        PAGE
    }
}

pub(super) struct State {
    process: Process,
    threads: F03Threads<1>,
    ports: StubPorts<1>,
}

impl State {
    pub fn new(frame: TrapFrame) -> Self {
        let mut threads = F03Threads::new();
        threads.adopt_main(frame);
        Self {
            process: Process::new(1),
            threads,
            ports: StubPorts::default(),
        }
    }

    pub fn dispatch(
        &mut self,
        frame: &mut TrapFrame,
        space: &AddressSpace<SLOTS>,
        machine: &RefCell<Mach>,
    ) -> Outcome {
        // XNU thread_self_trap returns a send right, not the BSD thread ID.
        if frame.x[16] == (-27_i64) as u64 {
            frame.x[0] = self.ports.thread_port(self.threads.current()).unwrap_or(0) as u64;
            frame.spsr_el1 &= !SPSR_C;
            return Outcome::Resume;
        }
        // K01 owns the selector table, including 366's feature mask and copyout.
        // NotMine leaves the frame intact for the other syscall families.
        let mut vm = FixedSpace {
            stack_requested: false,
        };
        let result = self.process.dispatch(
            &mut Env {
                threads: &mut self.threads,
                ports: &mut self.ports,
                mem: &mut Copies(space, machine),
                vm: &mut vm,
            },
            frame,
        );
        // K01 queues the request even when stack allocation fails. With no
        // other runnable context C06 can never drain that queue.
        if vm.stack_requested {
            frame.x[0] = tirol_pthread::abi::errno::ENOSYS;
            frame.spsr_el1 |= SPSR_C;
            return Outcome::Unsupported("workq_stack");
        }
        result
    }
}
