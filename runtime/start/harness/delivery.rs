//! Single-child profile. One shared F04 queue pool, separate user and
//! EL1 service spaces for each process. Only the bootstrap right crosses fork.
use super::{Ports, Service};
use tirol_mach::{abi::*, msg, Ipc, MsgErr, TaskId};

pub(super) struct Local {
    thread: Option<(TaskId, u32, TaskId)>,
    host: Service,
    clock: Service,
    semaphores: [(Service, i32); 8],
    bootstrap: u32,
}

impl Local {
    pub(super) const EMPTY: Self = Self {
        thread: None,
        host: Service::EMPTY,
        clock: Service::EMPTY,
        semaphores: [(Service::EMPTY, 0); 8],
        bootstrap: 0,
    };

    pub(super) fn swap(&mut self, ports: &mut Ports) {
        use core::mem::swap;
        swap(&mut self.thread, &mut ports.thread);
        swap(&mut self.host, &mut ports.host);
        swap(&mut self.clock, &mut ports.clock);
        swap(&mut self.semaphores, &mut ports.semaphores);
        swap(&mut self.bootstrap, &mut ports.bootstrap);
    }

    pub(super) fn destroy(&mut self, ipc: &mut Ipc) {
        if let Some((owner, _, task)) = self.thread {
            ipc.destroy_task(task);
            ipc.destroy_task(owner);
        }
        *self = Self::EMPTY;
    }
}

impl Ports {
    // On success, leave the old process in saved. On failure, restore it.
    pub(super) fn replace_space(&mut self, saved: &mut Local) -> u32 {
        saved.swap(self);
        let send = super::c05_thread_init(self);
        if let (Some((source, _, _)), Some((owner, _, _))) = (saved.thread, self.thread) {
            if saved.bootstrap != PORT_NULL {
                self.bootstrap = self
                    .ipc
                    .insert_send(source, saved.bootstrap, owner)
                    .unwrap_or(PORT_DEAD);
            }
        }
        if send == 0 {
            saved.swap(self);
        }
        send
    }

    pub(super) fn set_bootstrap(&mut self, name: u32) -> Result<(), u32> {
        let (owner, _, task) = self.thread.unwrap();
        let next = if name == PORT_NULL {
            PORT_NULL
        } else {
            // COPY_SEND cannot manufacture a send right from a bare receiver.
            if self.ipc.mod_refs(task, name, RIGHT_SEND, 0) != KERN_SUCCESS {
                return Err(KERN_INVALID_RIGHT);
            }
            self.ipc
                .insert_send(task, name, owner)
                .ok_or(KERN_INVALID_RIGHT)?
        };
        if self.bootstrap != PORT_NULL && self.bootstrap != PORT_DEAD {
            self.ipc.deallocate(owner, self.bootstrap);
        }
        self.bootstrap = next;
        Ok(())
    }

    pub(super) fn get_bootstrap(&mut self) -> Result<u32, u32> {
        let (owner, _, task) = self.thread.unwrap();
        if self.bootstrap == PORT_NULL || self.bootstrap == PORT_DEAD {
            return Ok(self.bootstrap);
        }
        if self.ipc.mod_refs(owner, self.bootstrap, RIGHT_DEAD_NAME, 0) == KERN_SUCCESS {
            return Ok(PORT_DEAD);
        }
        self.ipc
            .insert_send(owner, self.bootstrap, task)
            .ok_or(tirol_machvm::abi::KERN_RESOURCE_SHORTAGE)
    }
}

extern "C" {
    fn c05_copyin(src: u64, dst: *mut u8, len: usize) -> u32;
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
    fn c05_task_audit(words: *mut u32);
}

// The only supported waits are zero-timeout polls. No user pointers survive
// the synchronous trap. The existing combined send/receive path handles MIG.
#[no_mangle]
pub extern "C" fn c05_delivery(ports: &mut Ports, args: &[u64; 7]) -> u32 {
    const SEND: u32 = SEND_MSG | SEND_TIMEOUT;
    const POLL: u32 = RCV_MSG | RCV_TIMEOUT;
    const AUDIT: u32 = POLL | (3 << 24);
    let options = args[1] as u32;
    if args[5] as u32 != 0 || args[6] as u32 != 0 {
        return SEND_INVALID_HEADER;
    }
    let Some((_, _, task)) = ports.thread else {
        return SEND_INVALID_DEST;
    };
    let result = match options {
        SEND => {
            let size = match msg::check_send_size(args[2] as u32) {
                Ok(n) => n,
                Err(e) => return e,
            };
            let mut buf = [0; msg::MAX_SEND];
            let mut token = [0; 8];
            // SAFETY: C validates the EL0 range. Both outputs fit these
            // exclusive stack buffers and are never retained by C.
            unsafe {
                if c05_copyin(args[0], buf.as_mut_ptr(), size) != 0 {
                    return SEND_INVALID_DATA;
                }
                c05_task_audit(token.as_mut_ptr());
            }
            msg::parse_send(&buf[..size]).and_then(|m| {
                // Do not move receive rights or consume cached service names.
                if !matches!(m.remote_disp, COPY_SEND | MOVE_SEND_ONCE)
                    || !matches!(m.local_disp, 0 | MAKE_SEND_ONCE)
                    || m.desc[..m.ndesc as usize]
                        .iter()
                        .any(|d| !matches!(d.disp, COPY_SEND | MAKE_SEND))
                {
                    return Err(MsgErr::Ret(SEND_INVALID_HEADER));
                }
                ports.ipc.send_audited(task, &m, token)
            })
        }
        POLL | AUDIT if args[2] as u32 == 0 => {
            let mut write = |bytes: &[u8]| {
                // SAFETY: C checks the whole EL0 range and copies synchronously.
                unsafe { c05_copyout(args[0], bytes.as_ptr(), bytes.len()) == 0 }
            };
            let name = args[4] as u32;
            let capacity = args[3] as u32;
            if options == AUDIT {
                ports.ipc.receive_audited(task, name, capacity, &mut write)
            } else {
                ports.ipc.receive(task, name, capacity, &mut write)
            }
        }
        _ => return SEND_INVALID_HEADER,
    };
    match result {
        Ok(()) => MSG_SUCCESS,
        Err(MsgErr::Ret(e)) => e,
        Err(MsgErr::Wait(_)) if options == SEND => SEND_TIMED_OUT,
        Err(MsgErr::Wait(_)) => RCV_TIMED_OUT,
        Err(MsgErr::Unsupported(_)) => SEND_INVALID_HEADER,
    }
}
