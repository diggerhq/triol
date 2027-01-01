//! C05 EL1 bridges to the kernel commpage builder and Mach port space.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]

use tirol_commpage::{caps, layout, page};
use tirol_mach::{Ipc, TaskId};
mod rpc;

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
pub struct Ports {
    ipc: Ipc,
    thread: Option<(TaskId, u32, TaskId)>,
    host_receive: u32,
    host_send: u32,
    host_refs: u32,
}

#[no_mangle]
pub static mut C05_PORTS: Ports = Ports {
    ipc: Ipc::new(),
    thread: None,
    host_receive: 0,
    host_send: 0,
    host_refs: 0,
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
        return 0;
    };
    // The sole initial thread has a dedicated receive right held by EL1.
    let Some(receive) = ipc.alloc_receive(owner) else {
        return 0;
    };
    let Some(send) = ipc.insert_send(owner, receive, task) else {
        return 0;
    };
    let Some(host) = ipc.alloc_receive(owner) else {
        return 0;
    };
    ports.host_receive = host;
    ports.thread = Some((owner, receive, task));
    send
}

#[no_mangle]
pub extern "C" fn c05_self_trap(ports: &mut Ports, selector: i64, x0: u32, x1: u32) -> u32 {
    use tirol_mach::abi::SEND_INVALID_DEST;
    let Some((owner, receive, task)) = ports.thread else {
        return 0;
    };
    let ipc = &mut ports.ipc;
    match selector {
        -26 => ipc.alloc_receive(task).unwrap_or(0),
        -27 => ipc.insert_send(owner, receive, task).unwrap_or(0),
        -28 => ipc.task_self(task).unwrap_or(0),
        // The synchronous harness permits no right transfers. Only host_self
        // and port_deallocate change the host send name's user references.
        -29 => {
            let Some(name) = ipc.insert_send(owner, ports.host_receive, task) else {
                return 0;
            };
            ports.host_send = name;
            ports.host_refs = (ports.host_refs + 1).min(tirol_mach::abi::UREFS_MAX);
            name
        }
        -18 if ipc.task_of_name(task, x0) == Some(task) => {
            let result = ipc.deallocate(task, x1);
            if result == 0 && x1 == ports.host_send && ports.host_refs > 0 {
                ports.host_refs -= 1;
                if ports.host_refs == 0 {
                    ports.host_send = 0;
                }
            }
            result
        }
        _ => SEND_INVALID_DEST,
    }
}
