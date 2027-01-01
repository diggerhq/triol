//! Synchronous task and host RPC for the single-CPU C05 harness. Routine numbers and
//! argument order from runtime/libsystem_kernel/facts/xnu-l04.json.
use crate::Ports;
use tirol_mach::{abi::*, msg::parse_send, MsgErr};
use tirol_machvm::abi as vm;
use tirol_mig::wire::{MIG_BAD_ARGUMENTS, MIG_BAD_ID, NDR, REPLY_ID_DELTA};

fn word(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

fn wide(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

// The harness provides the reserved arena and its live level-three entries.
// Validate every argument before returning any pages to install.
fn anonymous(data: &[u8], base: u64, pages: &[u64; 1024]) -> Result<(u64, u64), u32> {
    let size = wide(data, 16);
    let flags = word(data, 32);
    let current = word(data, 48);
    let maximum = word(data, 52);
    if wide(data, 24) != 0
        || flags & !vm::VM_FLAGS_ALIAS_MASK != vm::VM_FLAGS_ANYWHERE
        || wide(data, 36) != 0
        || word(data, 44) != 0
        || current != vm::VM_PROT_DEFAULT
        || !matches!(maximum, vm::VM_PROT_DEFAULT | vm::VM_PROT_ALL)
        || word(data, 56) != vm::VM_INHERIT_DEFAULT
    {
        return Err(vm::KERN_NOT_SUPPORTED);
    }
    if size == 0 {
        return Err(vm::KERN_INVALID_ARGUMENT);
    }
    let bytes = size.checked_add(0x3fff).ok_or(vm::KERN_INVALID_ARGUMENT)? & !0x3fff;
    // K02 find_space searches from the truncated hint, then from the
    // bottom. Only the first half of this L3 table belongs to the arena.
    let hint = wide(data, 8).saturating_sub(base) >> 14;
    for start in [hint as usize, 0] {
        let mut run = 0;
        for (index, entry) in pages.iter().enumerate().skip(start) {
            run = if entry & 1 == 0 { run + 0x4000 } else { 0 };
            if run == bytes {
                return Ok(((((index + 1) as u64) << 14) - bytes, bytes));
            }
        }
    }
    Err(vm::KERN_NO_SPACE)
}

// The caller provides a private kernel copy and verifies both user ranges
// before dispatch. No queued traffic can race this direct send-once reply.
#[no_mangle]
pub extern "C" fn c05_rpc(
    ports: &Ports,
    buf: &mut [u8; 100],
    args: &[u64; 7],
    base: u64,
    pages: &[u64; 1024],
    out: &mut [u64; 3],
) -> u32 {
    let Some((_, _, task)) = ports.thread else {
        return SEND_INVALID_DEST;
    };
    let len = args[2] as u32 as usize;
    let Some(bytes) = buf.get(..len) else {
        return SEND_TOO_LARGE;
    };
    let m = match parse_send(bytes) {
        Ok(v) => v,
        Err(MsgErr::Ret(e)) => return e,
        Err(_) => return SEND_INVALID_HEADER,
    };
    let destination_ok = if m.id == 200 {
        ports.host_refs != 0 && m.remote == ports.host_send
    } else {
        ports.ipc.task_of_name(task, m.remote) == Some(task)
    };
    if m.remote_disp != COPY_SEND || !destination_ok {
        return SEND_INVALID_DEST;
    }
    if m.local_disp != MAKE_SEND_ONCE
        || m.local != args[4] as u32
        || ports.ipc.queued(task, m.local) != Some(0)
    {
        return SEND_INVALID_REPLY;
    }
    if m.voucher != 0 {
        return SEND_INVALID_VOUCHER;
    }
    let d = &m.data;
    enum Reply {
        Mapping(u64, u64),
        NoBootstrap,
        PriorityInfo,
    }
    let result = match m.id {
        4811 if m.complex
            && m.ndesc == 1
            && m.len == 60
            && d[..8] == NDR
            && m.desc[0].name == PORT_NULL
            && m.desc[0].disp == COPY_SEND =>
        {
            anonymous(d, base, pages).map(|(offset, len)| Reply::Mapping(offset, len))
        }
        3409 if !m.complex && m.len == 12 && d[..8] == NDR => {
            // TASK_BOOTSTRAP_PORT is unset in this single-task harness.
            match word(d, 8) {
                4 => Ok(Reply::NoBootstrap),
                _ => Err(vm::KERN_NOT_SUPPORTED),
            }
        }
        200 if !m.complex && m.len == 16 && d[..8] == NDR => match (word(d, 8), word(d, 12)) {
            (5, 0..=7) => Err(vm::KERN_FAILURE),
            (5, _) => Ok(Reply::PriorityInfo),
            _ => Err(vm::KERN_NOT_SUPPORTED),
        },
        200 | 4811 | 3409 => Err(MIG_BAD_ARGUMENTS as u32),
        _ => Err(MIG_BAD_ID as u32),
    };
    let (size, flags) = match result {
        Ok(Reply::PriorityInfo) => (72, 0),
        Ok(Reply::NoBootstrap) => (48, BITS_COMPLEX),
        Ok(Reply::Mapping(..)) => (44, 0),
        Err(_) => (36, 0),
    };
    if (args[3] as u32 as usize) < size + TRAILER_SIZE {
        return RCV_TOO_LARGE;
    }
    buf.fill(0);
    buf[0..4].copy_from_slice(&(flags | ((PORT_SEND_ONCE as u32) << 8)).to_le_bytes());
    buf[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    buf[12..16].copy_from_slice(&m.local.to_le_bytes());
    buf[20..24].copy_from_slice(&m.id.wrapping_add(REPLY_ID_DELTA).to_le_bytes());
    let (offset, bytes) = match result {
        Ok(Reply::PriorityInfo) => {
            // HOST_PRIORITY_INFO ABI levels, independent of run queue policy.
            // Kernel, system, server, user, depressed, idle, minimum, maximum.
            let levels = [80u32, 80, 64, 31, 0, 0, 0, 79];
            buf[24..32].copy_from_slice(&NDR);
            buf[36..40].copy_from_slice(&(levels.len() as u32).to_le_bytes());
            for (dst, level) in buf[40..72].chunks_exact_mut(4).zip(levels) {
                dst.copy_from_slice(&level.to_le_bytes());
            }
            (0, 0)
        }
        Ok(Reply::NoBootstrap) => {
            // One null port descriptor, then NDR. No send right is created.
            buf[24..28].copy_from_slice(&1u32.to_le_bytes());
            buf[38] = PORT_SEND;
            buf[40..48].copy_from_slice(&NDR);
            (0, 0)
        }
        Ok(Reply::Mapping(offset, len)) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[36..44].copy_from_slice(&(base + offset).to_le_bytes());
            (offset, len)
        }
        Err(code) => {
            buf[24..32].copy_from_slice(&NDR);
            buf[32..36].copy_from_slice(&code.to_le_bytes());
            (0, 0)
        }
    };
    buf[size + 4..size + 8].copy_from_slice(&(TRAILER_SIZE as u32).to_le_bytes());
    *out = [(size + TRAILER_SIZE) as u64, bytes, offset];
    MSG_SUCCESS
}
