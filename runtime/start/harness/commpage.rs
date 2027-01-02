//! C05 EL1 bridges to the kernel commpage builder and Mach port space.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(feature = "display")] extern crate alloc;
#[cfg(feature = "display")] mod arena;
#[cfg(feature = "display")] mod display;
#[cfg(feature = "display")] mod scanout;

use tirol_commpage::{caps, layout, page};
use tirol_mach::{Ipc, TaskId};
#[cfg(feature = "ext2")]
mod disk;
mod files;
#[cfg(feature = "child-kqueue")]
mod child_queue;
#[cfg(any(feature = "unix", feature = "child-worker"))]
mod pthread;
#[cfg(feature = "child-worker")]
mod child_worker;
mod rpc;
#[cfg(feature = "single-child")]
mod delivery;
#[cfg(feature = "single-child")]
mod registry;
#[cfg(feature = "single-child")]
mod notification;
#[cfg(any(feature = "unix", feature = "single-child"))]
mod runloop;
#[cfg(feature = "unix")]
mod unix;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

// Called once by kmain with disjoint, zeroed, aligned BSS frames and a
// six-word register snapshot. QEMU virt runs one CPU with 512 MiB of RAM.
#[no_mangle]
pub extern "C" fn c05_commpage(
    regs: &[u64; 6],
    rw: &mut [u8; layout::AREA],
    ro: &mut [u8; layout::AREA],
    bases: &mut [u64; 2],
) -> u32 {
    let [isar0, isar1, pfr0, mmfr2, mmfr0, ctr] = *regs;
    let facts = page::Facts {
        id: caps::IdRegs {
            isar0,
            isar1,
            pfr0,
            mmfr2,
        },
        mmfr0,
        ctr,
        ncpu: 1,
        memsize: 512 << 20,
    };
    let Ok(pages) = page::build(&facts, &page::TimeInit::default()) else {
        return 0;
    };
    *rw = pages.rw;
    *ro = pages.ro;
    *bases = [layout::RW_BASE, layout::RO_BASE];
    1
}

// EL1 owns this state for a single boot. The C entry point passes its
// opaque address exclusively during boot and synchronous traps on one CPU.
#[derive(Clone, Copy)]
struct Service {
    receive: u32,
    send: u32,
    refs: u32,
}

impl Service {
    const EMPTY: Self = Self {
        receive: 0,
        send: 0,
        refs: 0,
    };
    fn issue(&mut self, ipc: &mut Ipc, owner: TaskId, task: TaskId) -> Option<u32> {
        if self.receive == 0 {
            self.receive = ipc.alloc_receive(owner)?;
        }
        self.send = ipc.insert_send(owner, self.receive, task)?;
        self.refs = (self.refs + 1).min(tirol_mach::abi::UREFS_MAX);
        Some(self.send)
    }
    fn release(&mut self, name: u32) {
        if self.send == name && self.refs != 0 {
            self.refs -= 1;
            if self.refs == 0 {
                self.send = 0;
            }
        }
    }
}

pub struct Ports {
    #[cfg(any(feature = "unix", feature = "single-child"))]
    runloop: runloop::Names,
    ipc: Ipc,
    #[cfg(feature = "single-child")]
    bootstrap: u32,
    #[cfg(feature = "single-child")]
    registry: Option<registry::Registry>,
    #[cfg(feature = "single-child")]
    watches: notification::Watches,
    #[cfg(feature = "single-child")]
    service_job: bool,
    #[cfg(feature = "single-child")]
    task_name: u32,
    thread: Option<(TaskId, u32, TaskId)>,
    host: Service,
    clock: Service,
    semaphores: [(Service, i32); 8],
}

#[no_mangle]
pub static mut C05_PORTS: Ports = EMPTY_PORTS;
const EMPTY_PORTS: Ports = Ports {
    #[cfg(any(feature = "unix", feature = "single-child"))]
    runloop: [None; tirol_mach::MAX_NAMES],
    ipc: Ipc::new(),
    #[cfg(feature = "single-child")]
    bootstrap: 0,
    #[cfg(feature = "single-child")]
    registry: None,
    #[cfg(feature = "single-child")]
    watches: notification::Watches::EMPTY,
    #[cfg(feature = "single-child")]
    service_job: false,
    #[cfg(feature = "single-child")]
    task_name: 0,
    thread: None,
    host: Service::EMPTY,
    clock: Service::EMPTY,
    semaphores: [(Service::EMPTY, 0); 8],
};

#[no_mangle]
pub extern "C" fn c05_thread_init(ports: &mut Ports) -> u32 {
    if ports.thread.is_some() {
        return 0;
    }
    let ipc = &mut ports.ipc;
    let Some(owner) = ipc.create_task() else {
        return 0;
    };
    let Some(task) = ipc.create_task() else {
        ipc.destroy_task(owner);
        return 0;
    };
    let mut allocate = || {
        let receive = ipc.alloc_receive(owner)?;
        let send = ipc.insert_send(owner, receive, task)?;
        let host = ipc.alloc_receive(owner)?;
        Some((receive, send, host))
    };
    let Some((receive, send, host)) = allocate() else {
        ipc.destroy_task(task);
        ipc.destroy_task(owner);
        return 0;
    };
    #[cfg(feature = "single-child")]
    {
        let Some(name) = ipc.alloc_receive(owner) else {
            ipc.destroy_task(task);
            ipc.destroy_task(owner);
            return 0;
        };
        ports.task_name = name;
    }
    ports.host.receive = host;
    ports.thread = Some((owner, receive, task));
    send
}

#[no_mangle]
pub extern "C" fn c05_self_trap(
    ports: &mut Ports,
    selector: i64,
    x0: u32,
    x1: u32,
    x2: u32,
    x3: u32,
    allocated: &mut u32,
) -> u32 {
    use tirol_mach::abi::SEND_INVALID_DEST;
    let Some((owner, receive, task)) = ports.thread else {
        return 0;
    };
    let ipc = &mut ports.ipc;
    match selector {
        -26 => ipc.alloc_receive(task).unwrap_or(0),
        -27 => ipc.insert_send(owner, receive, task).unwrap_or(0),
        -28 => ipc.task_self(task).unwrap_or(0),
        -29 => ports.host.issue(ipc, owner, task).unwrap_or(0),
        -16 if ipc.task_of_name(task, x0) == Some(task) => {
            use tirol_mach::abi::{RIGHT_PORT_SET, RIGHT_RECEIVE};
            let name = match x1 {
                RIGHT_RECEIVE => ipc.alloc_receive(task),
                RIGHT_PORT_SET => ipc.alloc_set(task),
                _ => return tirol_machvm::abi::KERN_NOT_SUPPORTED,
            };
            let Some(name) = name else {
                return tirol_machvm::abi::KERN_NO_SPACE;
            };
            *allocated = name;
            0
        }
        #[cfg(feature = "single-child")]
        -76 if ipc.task_of_name(task, x0) == Some(task) => match ipc.port_type(task, x1) {
            Ok(bits) => {
                *allocated = bits | ports.watches.flags(task, x1);
                0
            }
            Err(error) => error,
        },
        #[cfg(feature = "single-child")]
        -19 if ipc.task_of_name(task, x0) == Some(task)
            && x2 == tirol_mach::abi::RIGHT_RECEIVE && x3 == u32::MAX =>
        {
            if ports.runloop.iter().flatten().any(|(name, _)| *name == x1) {
                return tirol_mach::abi::KERN_INVALID_RIGHT;
            }
            ipc.mod_refs(task, x1, x2, -1)
        }
        -21 if ipc.task_of_name(task, x0) == Some(task) => {
            if x1 != x2 || x3 != u32::from(tirol_mach::abi::MAKE_SEND) {
                return tirol_machvm::abi::KERN_NOT_SUPPORTED;
            }
            ipc.make_send_local(task, x1)
        }
        -22 | -23 if ipc.task_of_name(task, x0) == Some(task) => {
            ipc.change_member(task, x1, x2, selector == -22)
        }
        -18 if ipc.task_of_name(task, x0) == Some(task) => {
            let result = ipc.deallocate(task, x1);
            if result == 0 {
                ports.host.release(x1);
                ports.clock.release(x1);
                for (service, _) in &mut ports.semaphores {
                    service.release(x1);
                }
            }
            result
        }
        -33 | -36 => {
            use tirol_machvm::abi::*;
            let Some((_, count)) = ports
                .semaphores
                .iter_mut()
                .find(|(s, _)| x0 != 0 && s.send == x0)
            else {
                return KERN_INVALID_ARGUMENT;
            };
            if selector == -33 {
                let Some(next) = count.checked_add(1) else {
                    return KERN_RESOURCE_SHORTAGE;
                };
                *count = next;
            } else if *count > 0 {
                *count -= 1;
            } else {
                // No second thread can wake this caller.
                return KERN_NOT_SUPPORTED;
            }
            0
        }
        _ => SEND_INVALID_DEST,
    }
}

struct Random;
impl tirol_commpage::entropy::Source for Random {
    fn next(&mut self) -> Option<u64> {
        let (value, valid): (u64, u64);
        // SAFETY: K10 only invokes this on a CPU advertising FEAT_RNG.
        // RNDR sets Z on failure. Only the two outputs and flags change.
        unsafe {
            core::arch::asm!("mrs {}, S3_3_C2_C4_0", "cset {}, ne",
                out(reg) value, out(reg) valid, options(nomem, nostack));
        }
        (valid != 0).then_some(value)
    }
}

#[no_mangle]
pub extern "C" fn c05_entropy(isar0: u64, size: usize, out: &mut [u8; 256]) -> u32 {
    use tirol_commpage::{entropy, Fail};
    let present = caps::IdRegs {
        isar0,
        ..Default::default()
    }
    .has(caps::Feat::Rng);
    match entropy::getentropy(&mut Random, present, size, |bytes| {
        out[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }) {
        Ok(()) => 0,
        Err(Fail::Errno(e) | Fail::Unsupported { errno: e, .. }) => e as u32,
    }
}

// One private F01 table per QEMU boot. EL1 lends it exclusively to each
// synchronous trap. No descriptor or backing node survives power-off.
pub struct Files {
    #[cfg(feature = "child-kqueue")]
    queues: child_queue::Queues,
    #[cfg(feature = "child-worker")]
    workers: child_worker::Local,
    #[cfg(feature = "unix")]
    unix: unix::Local,
    #[cfg(feature = "ext2")]
    disk: Option<tirol_virt_disk::Disk>,
    fs: tirol_vfs::Vfs,
    proc: Option<tirol_vfs::Proc>,
}

#[no_mangle]
pub static mut C05_FILES: Files = Files {
    #[cfg(feature = "child-kqueue")]
    queues: child_queue::new(),
    #[cfg(feature = "child-worker")]
    workers: child_worker::Local::EMPTY,
    #[cfg(feature = "unix")]
    unix: unix::Local::new(),
    #[cfg(feature = "ext2")]
    disk: None,
    fs: tirol_vfs::Vfs::new(),
    proc: None,
};

impl Files {
    fn task(&mut self) -> (&mut tirol_vfs::Vfs, &mut tirol_vfs::Proc) {
        let proc = self.proc.get_or_insert_with(|| self.fs.new_proc());
        (&mut self.fs, proc)
    }
}

#[no_mangle]
pub extern "C" fn c05_close(files: &mut Files, fd: i32) -> u32 {
    let (fs, proc) = files.task();
    match fs.close(proc, fd) {
        Ok(()) => 0,
        Err(tirol_vfs::Error::Errno(e)) => e.code() as u32,
        Err(_) => 78,
    }
}

#[no_mangle]
pub extern "C" fn c05_output(files: &mut Files, fd: i32) -> u32 {
    matches!(files.task().1.slot(fd), tirol_vfs::Slot::Console(1 | 2)) as u32
}

#[cfg(feature = "single-child")]
mod child {
    use super::*;
    use core::ptr;
    use delivery::Local;

    static mut PARENT: Option<tirol_vfs::Proc> = None;
    static mut SNAPSHOT: Local = Local::EMPTY;
    // Only exec banks may run workers. The shell and pre-exec fork
    // have no worker state. Parked exec slots rotate with their IPC spaces.
    #[cfg(feature = "child-worker")]
    static mut PARKED_WORKERS: child_worker::Local = child_worker::Local::EMPTY;
    static mut PARKED: Option<tirol_vfs::Proc> = None;
    static mut SAVED_PORTS: Local = Local::EMPTY;

    #[cfg(feature = "child-worker")]
    static mut SECOND_WORKERS: child_worker::Local = child_worker::Local::EMPTY;
    static mut SECOND_PROC: Option<tirol_vfs::Proc> = None;
    static mut SECOND_PORTS: Local = Local::EMPTY;

    #[no_mangle]
    pub extern "C" fn c05_rotate_parked() {
        // SAFETY: Only the EL1 scheduler rotates parked contexts, with
        // both corresponding register frames stopped and no live borrows.
        unsafe {
            #[cfg(feature = "child-worker")]
            ptr::swap(ptr::addr_of_mut!(PARKED_WORKERS), ptr::addr_of_mut!(SECOND_WORKERS));
            ptr::swap(ptr::addr_of_mut!(PARKED), ptr::addr_of_mut!(SECOND_PROC));
            ptr::swap(ptr::addr_of_mut!(SAVED_PORTS), ptr::addr_of_mut!(SECOND_PORTS));
        }
    }

    pub(super) fn suspended_peers() -> [Option<delivery::Peer>; 3] {
        // SAFETY: Only called in an EL0 trap, never during a switch. The
        // single EL1 dispatcher copies these values without retaining aliases.
        unsafe {
            [
                (*ptr::addr_of!(SNAPSHOT)).peer(),
                (*ptr::addr_of!(SAVED_PORTS)).peer(),
                (*ptr::addr_of!(SECOND_PORTS)).peer(),
            ]
        }
    }

    #[no_mangle]
    pub extern "C" fn c05_blocking_pipe(files: &mut Files, fd: i32) -> u64 {
        use tirol_vfs::consts::{F_GETFL, O_NONBLOCK};
        let (fs, p) = files.task();
        if fs.is_pipe(p, fd)
            && fs
                .fcntl(p, fd, F_GETFL, 0)
                .is_ok_and(|v| v & u64::from(O_NONBLOCK) == 0)
        {
            return fs.fstat(p, fd).map_or(0, |st| st.ino);
        }
        0
    }

    #[no_mangle]
    pub extern "C" fn c05_park(files: &mut Files, ports: &mut Ports) {
        // SAFETY: one EL1 dispatcher. Transfer the running writer into the
        // empty slot without closing its endpoints, then restore the shell.
        unsafe {
            #[cfg(feature = "child-worker")]
            ptr::swap(&mut files.workers, ptr::addr_of_mut!(PARKED_WORKERS));
            ptr::addr_of_mut!(PARKED).write(files.proc.take());
            (*ptr::addr_of_mut!(SAVED_PORTS)).swap(ports);
            files.proc = ptr::replace(ptr::addr_of_mut!(PARENT), None);
            (*ptr::addr_of_mut!(SNAPSHOT)).swap(ports);
        }
    }

    #[cfg(feature = "child-worker")]
    #[no_mangle]
    pub extern "C" fn c05_kill_waiter(files: &mut Files, ports: &mut Ports, pid: i32) -> u32 {
        // SAFETY: the sole EL1 dispatcher selected a stopped child by PID.
        // No borrowed worker or file state crosses a scheduler transition.
        unsafe {
            let workers = &mut *ptr::addr_of_mut!(PARKED_WORKERS);
            if !workers.pair.as_mut().is_some_and(|pair| pair.signals.terminate(pid)) {
                return 0;
            }
            *workers = child_worker::Local::EMPTY;
            let mut proc = (*ptr::addr_of_mut!(PARKED)).take().unwrap();
            files.fs.exit_proc(&mut proc);
            (*ptr::addr_of_mut!(SAVED_PORTS)).destroy(ports);
        }
        1
    }

    #[cfg(feature = "child-worker")]
    fn reset_workers(files: &mut Files) {
        #[cfg(feature = "child-kqueue")]
        if let Some((_, call)) = files.workers.pair.as_mut().and_then(|p| p.event.take()) {
            files.queues.cancel(call.pending.id);
        }
        files.workers = child_worker::Local::EMPTY;
    }

    #[no_mangle]
    pub extern "C" fn c05_exchange(files: &mut Files, ports: &mut Ports, exiting: u32) {
        if exiting != 0 {
            let (fs, proc) = files.task();
            fs.exit_proc(proc);
            files.proc = None;
        }
        // SAFETY: only after c05_park initialized both slots, while EL0 is stopped.
        unsafe {
            #[cfg(feature = "child-worker")]
            {
                if exiting != 0 {
                    reset_workers(files);
                }
                ptr::swap(&mut files.workers, ptr::addr_of_mut!(PARKED_WORKERS));
                files.workers.recheck_peer = u8::MAX;
            }
            ptr::swap(&mut files.proc, ptr::addr_of_mut!(PARKED));
            let other = &mut *ptr::addr_of_mut!(SAVED_PORTS);
            other.swap(ports);
            if exiting != 0 {
                other.destroy(ports);
            }
        }
    }

    // Only the service names switch. Never copy or roll back the IPC pool.
    #[no_mangle]
    pub extern "C" fn c05_suspend(files: &mut Files, ports: &mut Ports) -> u32 {
        let (fs, proc) = files.task();
        let Ok(mut child) = fs.fork_proc(proc) else {
            return 23;
        };
        // SAFETY: Called once per fork with exclusive access to all state.
        unsafe {
            if ports.replace_space(&mut *ptr::addr_of_mut!(SNAPSHOT)) == 0 {
                fs.exit_proc(&mut child);
                return 35;
            }
            ptr::addr_of_mut!(PARENT).write(files.proc.replace(child));
        }
        0
    }

    #[no_mangle]
    pub extern "C" fn c05_exec(files: &mut Files, ports: &mut Ports, catalog_id: u32) -> u32 {
        let mut previous = Local::EMPTY;
        let port = ports.replace_space(&mut previous);
        if port != 0 {
            previous.destroy(ports);
            #[cfg(feature = "child-worker")]
            {
                reset_workers(files);
            }
            // The first trusted exec catalog entry owns this declaration.
            ports.service_job = catalog_id == 1;
            let (fs, proc) = files.task();
            fs.close_on_exec(proc);
        }
        port
    }

    #[no_mangle]
    pub extern "C" fn c05_resume(files: &mut Files, ports: &mut Ports) {
        let (fs, proc) = files.task();
        fs.exit_proc(proc);
        #[cfg(feature = "child-worker")]
        {
            reset_workers(files);
        }
        // SAFETY: A successful suspend precedes each resume. No other
        // threads can observe the transition or access the saved values.
        unsafe {
            files.proc = ptr::replace(ptr::addr_of_mut!(PARENT), None);
            let parent = &mut *ptr::addr_of_mut!(SNAPSHOT);
            parent.swap(ports);
            parent.destroy(ports);
        }
    }
}
