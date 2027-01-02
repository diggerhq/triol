//! Single-child profile. One shared F04 queue pool, separate user and
//! EL1 service spaces for each process. Only the bootstrap right crosses fork.
use super::{Ports, Service};
use tirol_mach::{abi::*, msg, MsgErr, TaskId};

pub(super) struct Local {
    runloop: super::runloop::Names,
    thread: Option<(TaskId, u32, TaskId)>,
    host: Service,
    clock: Service,
    semaphores: [(Service, i32); 8],
    bootstrap: u32,
    service_job: bool,
    task_name: u32,
    token: [u32; 8],
}

impl Local {
    pub(super) const EMPTY: Self = Self {
        runloop: [None; tirol_mach::MAX_NAMES],
        thread: None,
        host: Service::EMPTY,
        clock: Service::EMPTY,
        semaphores: [(Service::EMPTY, 0); 8],
        bootstrap: 0,
        service_job: false,
        task_name: 0,
        token: [0; 8],
    };

    pub(super) fn swap(&mut self, ports: &mut Ports) {
        use core::mem::swap;
        swap(&mut self.runloop, &mut ports.runloop);
        swap(&mut self.thread, &mut ports.thread);
        swap(&mut self.host, &mut ports.host);
        swap(&mut self.clock, &mut ports.clock);
        swap(&mut self.semaphores, &mut ports.semaphores);
        swap(&mut self.service_job, &mut ports.service_job);
        swap(&mut self.bootstrap, &mut ports.bootstrap);
        swap(&mut self.task_name, &mut ports.task_name);
        // The C scheduler switches PID/version only after saving this space.
        if self.thread.is_some() {
            self.token = current_audit();
        }
    }

    pub(super) fn peer(&self) -> Option<Peer> {
        Some(Peer {
            owner: self.thread?.0,
            receive: self.task_name,
            token: self.token,
        })
    }

    pub(super) fn destroy(&mut self, ports: &mut Ports) {
        let ipc = &mut ports.ipc;
        if let Some((owner, _, task)) = self.thread {
            ports.watches.teardown(task);
            ipc.destroy_task(task);
            ipc.destroy_task(owner);
            if let Some(registry) = &mut ports.registry {
                registry.reap(ipc);
            }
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

pub(super) fn current_audit() -> [u32; 8] {
    let mut words = [0; 8];
    // SAFETY: C writes exactly eight words and retains no pointer.
    unsafe { c05_task_audit(words.as_mut_ptr()) };
    words
}

pub(super) struct Peer {
    owner: TaskId,
    receive: u32,
    token: [u32; 8],
}

impl Ports {
    fn peers(&self) -> impl Iterator<Item = Peer> {
        let current = self.thread.map(|(owner, _, _)| Peer {
            owner,
            receive: self.task_name,
            token: current_audit(),
        });
        current
            .into_iter()
            .chain(super::child::suspended_peers().into_iter().flatten())
    }

    pub(super) fn named_audit(&self, name: u32) -> Option<[u32; 8]> {
        let task = self.thread?.2;
        self.peers()
            .find(|p| self.ipc.sends_to(task, name, p.owner, p.receive))
            .map(|p| p.token)
    }
}

// The single-child profile has one immutable user. Issue a send right to
// an EL1-held name endpoint, never to the target's control port.
#[no_mangle]
pub extern "C" fn c05_task_name(ports: &mut Ports, caller: u32, pid: i32, out: &mut u32) -> u32 {
    use tirol_machvm::abi::{KERN_FAILURE, KERN_RESOURCE_SHORTAGE};
    *out = PORT_NULL;
    let Some((_, _, task)) = ports.thread else {
        return KERN_FAILURE;
    };
    if pid <= 0 || ports.ipc.task_of_name(task, caller) != Some(task) {
        return KERN_FAILURE;
    }
    let me = current_audit();
    let Some(peer) = ports
        .peers()
        .find(|p| p.token[5] == pid as u32 && p.token[1] == me[1] && p.token[3] == me[3])
    else {
        return KERN_FAILURE;
    };
    let Some(name) = ports.ipc.insert_send(peer.owner, peer.receive, task) else {
        return KERN_RESOURCE_SHORTAGE;
    };
    *out = name;
    KERN_SUCCESS
}

// Attempt one delivery. C owns timed receive scheduling and retries
// the trap in the original address space. No borrowed buffers survive.
#[no_mangle]
pub extern "C" fn c05_delivery(ports: &mut Ports, args: &[u64; 7], wake: &mut u64) -> u32 {
    const SEND: u32 = SEND_MSG | SEND_TIMEOUT;
    const POLL: u32 = RCV_MSG | RCV_TIMEOUT;
    const AUDIT: u32 = POLL | (3 << 24);
    const LARGE: u32 = POLL | 4;
    const AUDIT_LARGE: u32 = AUDIT | 4;
    const CF_WAIT: u32 = 0x07000806;
    const CF_POLL: u32 = CF_WAIT | RCV_TIMEOUT;
    let options = args[1] as u32;
    let timeout = args[5] as u32;
    if (options != CF_WAIT
        && timeout != 0
        && (!matches!(options, SEND | LARGE | AUDIT_LARGE | AUDIT | CF_POLL) || timeout > 1500))
        || args[6] as u32 != 0
    {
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
            let token = current_audit();
            // SAFETY: C validates the EL0 range and copies at most
            // MAX_SEND bytes into this exclusive stack buffer.
            unsafe {
                if c05_copyin(args[0], buf.as_mut_ptr(), size) != 0 {
                    return SEND_INVALID_DATA;
                }
            }
            msg::parse_send(&buf[..size]).and_then(|m| {
                // Darling LSDMachProtocol.h. A sender can already hold a target
                // or bridge right. Reserve this wire ID on every guest port
                // until we can authorize automation for a specific target.
                const LSD_MACH_MSGID_EVENT: i32 = 0x4c53_4401;
                if m.id == LSD_MACH_MSGID_EVENT {
                    return Err(MsgErr::Ret(SEND_INVALID_DEST));
                }
                // Do not move receive rights or consume cached service names.
                if ports.named_audit(m.remote).is_some()
                    || ports
                        .registry
                        .as_ref()
                        .is_some_and(|r| r.owns(&ports.ipc, task, m.remote))
                {
                    return Err(MsgErr::Ret(SEND_INVALID_DEST));
                }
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
        POLL | AUDIT | LARGE | AUDIT_LARGE | CF_WAIT | CF_POLL if args[2] as u32 == 0 => {
            let av = matches!(options, CF_WAIT | CF_POLL);
            // Re-resolve the caller's membership after every timed handoff.
            // EL0 is stopped until F04 completes or rolls back this copyout.
            let target = args[4] as u32;
            let mut members = [0; tirol_mach::MAX_NAMES];
            let count = if ports.ipc.queued(task, target).is_some() {
                members[0] = target;
                1
            } else if let Ok(n) = ports.ipc.set_members(task, target, &mut members) {
                n
            } else {
                return RCV_INVALID_NAME;
            };
            let members = &members[..count];
            let capacity = args[3] as u32;
            let Some(name) = members
                .iter()
                .copied()
                .find(|&port| ports.ipc.queued(task, port).is_some_and(|depth| depth != 0))
            else {
                let now = super::runloop::ticks();
                let Some((when, port, timer)) =
                    super::runloop::try_timer(&mut ports.runloop, members, now)
                else {
                    return RCV_TIMED_OUT;
                };
                if when > now {
                    *wake = when;
                    return RCV_TIMED_OUT;
                }
                let trailer = if av {
                    68
                } else if matches!(options, AUDIT | AUDIT_LARGE) {
                    52
                } else {
                    8
                };
                let rc = timer.deliver(port, args[0], capacity, trailer);
                if rc == RCV_TOO_LARGE && options & 4 != 0 {
                    return large_error(args[0], capacity, 48);
                }
                return rc;
            };
            let context = guard(&ports.runloop, name);
            let mut write = |bytes: &[u8]| {
                if av {
                    return write_av(args[0], bytes, context);
                }
                // SAFETY: synchronous copy into a checked guest range.
                unsafe { c05_copyout(args[0], bytes.as_ptr(), bytes.len()) == 0 }
            };
            if av || matches!(options, LARGE | AUDIT_LARGE) {
                let mut required = 0u32;
                let rc = if options == LARGE {
                    ports
                        .ipc
                        .receive_large(task, name, capacity, &mut required, &mut write)
                } else {
                    ports.ipc.receive_audited_large(
                        task,
                        name,
                        if av {
                            capacity.saturating_sub(16)
                        } else {
                            capacity
                        },
                        &mut required,
                        &mut write,
                    )
                };
                if matches!(rc, Err(MsgErr::Ret(RCV_TOO_LARGE))) {
                    return large_error(args[0], capacity, required);
                }
                rc
            } else if options == AUDIT {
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

fn large_error(dst: u64, capacity: u32, required: u32) -> u32 {
    if capacity >= 16 {
        let Some(addr) = dst.checked_add(4) else {
            return RCV_INVALID_DATA;
        };
        // SAFETY: C checks the size word before writing.
        if unsafe { c05_copyout(addr, required.to_le_bytes().as_ptr(), 4) } != 0 {
            return RCV_INVALID_DATA;
        }
    }
    RCV_TOO_LARGE
}

pub(super) fn guard(names: &super::runloop::Names, name: u32) -> u64 {
    names
        .iter()
        .flatten()
        .find_map(|&(n, kind)| match kind {
            super::runloop::Kind::Guarded(context) if n == name => Some(context),
            _ => None,
        })
        .unwrap_or(0)
}

pub(super) fn write_av(dst: u64, bytes: &[u8], context: u64) -> bool {
    // ARM64 packed format-0 trailer extends audit with context, policy and label.
    let mut buf = [0u8; msg::MAX_SEND + 68];
    let off = bytes.len() - 52;
    buf[..bytes.len()].copy_from_slice(bytes);
    buf[off + 4..off + 8].copy_from_slice(&68u32.to_le_bytes());
    buf[off + 52..off + 60].copy_from_slice(&context.to_le_bytes());
    // SAFETY: C checks the entire guest range synchronously.
    unsafe { c05_copyout(dst, buf.as_ptr(), off + 68) == 0 }
}
