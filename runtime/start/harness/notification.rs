//! Delayed SEND_POSSIBLE watches include dead-name notification. C05
//! has no MACH_SEND_NOTIFY arming operation. The service space holds a
//! genuine send-once right until cancellation, replacement or delivery.
use super::Ports;
use tirol_mach::{abi::*, msg, Ipc, TaskId};
use tirol_machvm::abi::{KERN_INVALID_ARGUMENT, KERN_NO_SPACE};

#[derive(Clone, Copy)]
struct Watch {
    task: TaskId,
    owner: TaskId,
    name: u32,
    once: u32,
}

pub(super) struct Watches([Option<Watch>; 8]);
impl Watches {
    pub(super) const EMPTY: Self = Self([None; 8]);

    pub(super) fn teardown(&mut self, task: TaskId) {
        // Both spaces, including every held send-once right, die together.
        for slot in &mut self.0 {
            if slot.is_some_and(|w| w.task == task) {
                *slot = None;
            }
        }
    }

    pub(super) fn flags(&self, task: TaskId, name: u32) -> u32 {
        self.0
            .iter()
            .flatten()
            .find(|w| w.task == task && w.name == name)
            .map_or(0, |_| 0x80000000)
    }
}

#[no_mangle]
pub extern "C" fn c05_request_notification(
    ports: &mut Ports,
    a: &[u64; 7],
    previous: &mut u32,
) -> u32 {
    let Some((owner, _, task)) = ports.thread else {
        return KERN_INVALID_ARGUMENT;
    };
    let ipc = &mut ports.ipc;
    let [caller, name, id, sync, notify, disp, _] = a.map(|v| v as u32);
    if ipc.task_of_name(task, caller) != Some(task)
        || !matches!((id, sync), (66, 0) | (72, 0..=1))
        || (notify == 0 && disp != MOVE_SEND_ONCE as u32)
        || (notify != 0 && disp != MAKE_SEND_ONCE as u32)
    {
        return KERN_INVALID_ARGUMENT;
    }
    let kind = match ipc.port_type(task, name) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if kind != 1 << 16 && !(kind == 1 << 20 && id == 72 && sync == 1 && notify != 0) {
        return KERN_INVALID_RIGHT;
    }
    let slots = &mut ports.watches.0;
    let old = slots
        .iter()
        .position(|s| s.is_some_and(|w| w.task == task && w.name == name));
    *previous = 0;
    if old.is_none() && notify == 0 {
        return 0;
    }
    let Some(index) = old.or_else(|| slots.iter().position(Option::is_none)) else {
        return KERN_NO_SPACE;
    };
    let mut next = None;
    if notify != 0 {
        if ipc.queued(task, notify).is_none() {
            return KERN_INVALID_RIGHT;
        }
        let Some(once) = ipc.transfer_once(task, notify, owner, true) else {
            return KERN_NO_SPACE;
        };
        next = Some(Watch {
            task,
            owner,
            name,
            once,
        });
    }
    if let Some(w) = slots[index] {
        let Some(right) = ipc.transfer_once(owner, w.once, task, false) else {
            if let Some(w) = next {
                ipc.deallocate(owner, w.once);
            }
            return KERN_NO_SPACE;
        };
        *previous = right;
    }
    slots[index] = next;
    KERN_SUCCESS
}

fn deliver(ipc: &mut Ipc, watch: Watch) -> bool {
    let Watch {
        task,
        owner,
        name,
        once,
        ..
    } = watch;
    if ipc.port_type(owner, once) != Ok(1 << 18) {
        ipc.deallocate(owner, once);
        return true;
    }
    let id = match ipc.port_type(task, name) {
        Ok(k) if k == 1 << 20 => 72u32,
        Err(KERN_INVALID_NAME) => 65,
        _ => return false,
    };
    let mut data = [0u8; 36];
    for (word, value) in
        data.chunks_exact_mut(4)
            .zip([MOVE_SEND_ONCE as u32, 36, once, 0, 0, id, 0, 1, name])
    {
        word.copy_from_slice(&value.to_le_bytes());
    }
    // A dead-name notification carries a reference in addition to the
    // caller's existing references. Roll back while a full queue drains.
    if id == 72 && ipc.mod_refs(task, name, RIGHT_DEAD_NAME, 1) != 0 {
        return false;
    }
    let sent = ipc
        .send_audited(owner, &msg::parse_send(&data).unwrap(), [0; 8])
        .is_ok();
    if !sent && id == 72 {
        ipc.deallocate(task, name);
    }
    sent
}

// Single EL1 dispatcher. Check for transitions before returning to EL0,
// including exits, receive-right destruction and dropping a final send ref.
#[no_mangle]
pub extern "C" fn c05_flush_notifications(ports: &mut Ports) {
    for slot in &mut ports.watches.0 {
        if slot.is_some_and(|watch| deliver(&mut ports.ipc, watch)) {
            *slot = None;
        }
    }
}
