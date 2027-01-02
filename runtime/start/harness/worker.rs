//! Opt-in C05 scheduler for one main thread and one detached worker.
//! EL0 is stopped and interrupts masked for the entire handoff.
use super::{Files, Guest};
use crate::Ports;
use tirol_pthread::abi::sys::{BSDTHREAD_CREATE, BSDTHREAD_TERMINATE, THREAD_SELFID};
use tirol_pthread::env::{Ports as ThreadPorts, Threads, Tid, Vm};
use tirol_pthread::process::{Env, Outcome};
use tirol_pthread::threads::{F03Threads, Next};
use tirol_traps::TrapFrame;

pub struct Pair {
    threads: F03Threads<2>,
    main: Tid,
    main_receive: u32,
    worker_receive: Option<u32>,
    // The inactive thread's B08 image and writable TLS register.
    fp: [u64; 66],
    tls: u64,
}

struct Rights<'a> {
    ports: &'a mut Ports,
    receive: &'a mut Option<u32>,
}

impl ThreadPorts for Rights<'_> {
    fn thread_port(&mut self, _: Tid) -> Option<u32> {
        let (owner, _, task) = self.ports.thread?;
        if self.receive.is_some() {
            return None;
        }
        let ipc = &mut self.ports.ipc;
        let receive = ipc.alloc_receive(owner)?;
        let Some(send) = ipc.insert_send(owner, receive, task) else {
            ipc.destroy_name(owner, receive);
            return None;
        };
        *self.receive = Some(receive);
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

struct Arena;
impl Vm for Arena {
    fn map_stack(&mut self, _: u64, _: u64) -> Option<u64> {
        // Only PTHREAD_START_CUSTOM is supported.
        None
    }
    fn unmap(&mut self, addr: u64, len: u64) -> bool {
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

// C05 vectors store PC, status, SP in that order after the GPRs.
// A07 uses SP, PC, status instead. Never cast between the two layouts.
#[no_mangle]
pub extern "C" fn c05_reschedule(
    files: &mut Files,
    ports: &mut Ports,
    raw: &mut [u64; 34],
    fp: &mut [u64; 66],
    tls: &mut [u64; 2],
) {
    let local = &mut files.unix;
    let nr = raw[16];
    let dispatch = matches!(nr, BSDTHREAD_CREATE | BSDTHREAD_TERMINATE | THREAD_SELFID);
    if !dispatch && local.pair.is_none() {
        return;
    }
    let mut frame = TrapFrame::new_user(raw[31], raw[33]);
    frame.spsr_el1 = raw[32];
    frame.x.copy_from_slice(&raw[..31]);
    let (owner, receive, _) = ports.thread.unwrap();
    let pair = local.pair.get_or_insert_with(|| {
        let mut threads = F03Threads::new();
        let main = threads.adopt_main(frame);
        Pair {
            threads,
            main,
            main_receive: receive,
            worker_receive: None,
            fp: [0; 66],
            tls: 0,
        }
    });
    let threads = &mut pair.threads;
    let current = threads.current();
    threads.set_tpidrro(current, tls[0]);
    let mut exited = false;
    if dispatch {
        if nr == BSDTHREAD_CREATE && invalid_stack(raw[2], raw[3]) {
            frame.x[0] = 14;
            frame.spsr_el1 |= 1 << 29;
        } else if nr == BSDTHREAD_TERMINATE && current == pair.main {
            frame.x[0] = 78;
            frame.spsr_el1 |= 1 << 29;
        } else {
            let mut rights = Rights {
                ports,
                receive: &mut pair.worker_receive,
            };
            let mut env = Env {
                threads,
                ports: &mut rights,
                mem: &mut Guest,
                vm: &mut Arena,
            };
            match local.pthread.dispatch(&mut env, &mut frame) {
                Outcome::ThreadExit => exited = true,
                Outcome::Resume | Outcome::Unsupported(_) => (),
                _ => unreachable!("only create, terminate and selfid"),
            }
        }
    }
    if !exited {
        *threads.frame_mut(current) = frame;
        threads.preempt();
    }
    let Next::Run(next) = threads.schedule() else {
        unreachable!("main stays runnable")
    };
    // A failed TSD copy may discard a worker before its first instruction.
    if threads.live() == 1 {
        if let Some(port) = pair.worker_receive.take() {
            ports.ipc.destroy_name(owner, port);
        }
    }
    if current != next {
        core::mem::swap(&mut pair.fp, fp);
        core::mem::swap(&mut pair.tls, &mut tls[1]);
        if exited {
            pair.fp.fill(0);
            pair.tls = 0;
        }
        ports.thread.as_mut().unwrap().1 = if next == pair.main {
            pair.main_receive
        } else {
            pair.worker_receive.unwrap()
        };
    }
    tls[0] = threads.tpidrro(next);
    let saved = threads.frame_mut(next);
    raw[..31].copy_from_slice(&saved.x);
    raw[31] = saved.elr_el1;
    raw[32] = saved.spsr_el1;
    raw[33] = saved.sp_el0;
}
